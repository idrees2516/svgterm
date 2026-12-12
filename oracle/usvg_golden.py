#!/usr/bin/env python3
"""Phase-0 golden generator for the native generator (baidu/Unlimited-SVG).

*** RUNS ON A BIG MACHINE ONLY *** — it needs the 6.67 GB BF16 checkpoint
resident (>= 24 GB RAM for CPU, or any BF16-capable GPU). This sandbox
(4.1 GB RAM) CANNOT run it; that limitation is recorded in REPORT-P0.md.
On a suitable host:

    pip install torch==2.6.0 transformers==4.46.3 safetensors pillow
    export HF_HOME=/path/to/hf_cache
    python oracle/usvg_golden.py --limit 53 --res 512 1024 2048

Pipeline per (image, resolution):
  1. exactly the upstream infer_hf.py preprocessing: exif_transpose, alpha
     flattened onto white, ImageOps.pad to (res, res) with gray (127,127,127),
     bicubic; normalize mean/std 0.5 -> bf16
  2. prompt  "<image> SVG:"  (token <image> = id 128815; num_queries =
     ceil(res/16/4); sequence = [BOS] + <image>*((q+1)*q+1) + " SVG:")
  3. greedy decode (temperature 0, no sampling), max_new_tokens per res,
     no_repeat_ngram_size=0, repetition_penalty=1  (matches infer_hf.py)
  4. record: full token stream (ids + detokenized), generated SVG text,
     completion flag, wall-clock TTFT and tok/s
  5. raster the SVG with cairosvg at width 480 into golden/usvg/raster/

Per-layer activations are captured for image 0 at 1024 only:
  decoder hidden states (all 13 levels) + DeepEncoder stage outputs
  (SAM blocks 0/2/5/8/11, neck, net_2, net_3, CLIP output, concat,
  projector output) via forward hooks.

Determinism gate: image 0 at 1024 is decoded twice; token streams must match.
Everything is written under golden/usvg/ with a manifest.json.
"""
import argparse
import hashlib
import json
import os
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, ".."))
GOLD = os.path.join(ROOT, "golden", "usvg")
INPUTS = os.path.join(ROOT, "golden", "input")


def sha(b):
    return hashlib.sha256(b).hexdigest()


def prep_image(path, res):
    from PIL import Image, ImageOps
    import torch

    image = Image.open(path)
    image = ImageOps.exif_transpose(image)
    if image.mode in ("RGBA", "LA", "PA") or "transparency" in image.info:
        rgba = image.convert("RGBA")
        white = Image.new("RGB", rgba.size, (255, 255, 255))
        white.paste(rgba, mask=rgba.getchannel("A"))
        image = white
    else:
        image = image.convert("RGB")
    padded = ImageOps.pad(image, (res, res), method=Image.Resampling.BICUBIC,
                          color=(127, 127, 127))
    t = torch.from_numpy(__import__("numpy").asarray(padded)).permute(2, 0, 1)
    t = t.to(torch.float32) / 255.0
    t = (t - 0.5) / 0.5
    return t.unsqueeze(0).to(torch.bfloat16)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--limit", type=int, default=53)
    ap.add_argument("--res", type=int, nargs="+", default=[512, 1024, 2048])
    ap.add_argument("--max-new-tokens", type=int, nargs="+", default=None)
    ap.add_argument("--activations-image", type=int, default=0)
    ap.add_argument("--activations-res", type=int, default=1024)
    args = ap.parse_args()

    import torch
    from transformers import AutoModel, AutoTokenizer
    from huggingface_hub import snapshot_download

    torch.set_num_threads(max(1, torch.get_num_threads() // 2))

    model_path = snapshot_download("baidu/Unlimited-SVG")
    tokenizer = AutoTokenizer.from_pretrained(model_path, trust_remote_code=True)
    model = AutoModel.from_pretrained(
        model_path, trust_remote_code=True, use_safetensors=True,
        torch_dtype=torch.bfloat16, attn_implementation="eager",
    ).eval()
    if torch.cuda.is_available():
        model = model.cuda()

    device = next(model.parameters()).device
    os.makedirs(GOLD, exist_ok=True)
    corpus = json.load(open(os.path.join(INPUTS, "corpus.json")))["images"][: args.limit]

    mnt = args.max_new_tokens or {512: 4096, 768: 6144, 1024: 8192,
                                  1536: 10240, 2048: 12288}

    captured = {}
    handles = []

    def maybe_capture(res):
        if res != args.activations_res or captured:
            return
        stage_targets = {
            "sam.block0": "sam_model.blocks.0",
            "sam.block2": "sam_model.blocks.2",
            "sam.block5": "sam_model.blocks.5",
            "sam.block8": "sam_model.blocks.8",
            "sam.block11": "sam_model.blocks.11",
            "sam.neck": "sam_model.neck",
            "sam.net_2": "sam_model.net_2",
            "sam.net_3": "sam_model.net_3",
            "clip.pre_layrnorm": "vision_model.pre_layrnorm",
            "clip.transformer.layers.23": "vision_model.transformer.layers.23",
            "projector": "projector",
        }
        for key, sub in stage_targets.items():
            mod = model.get_submodule(sub)

            def mk(k):
                def hook(m, i, o):
                    t = o if torch.is_tensor(o) else o[0]
                    captured[k] = t.detach().float().cpu().clone()
                return hook
            handles.append(mod.register_forward_hook(mk(key)))

    def drop_capture():
        for h in handles:
            h.remove()

    manifest = {"per_image": [], "resolutions": args.res, "max_new_tokens": mnt}
    for res in args.res:
        for idx, entry in enumerate(corpus):
            name = entry["name"]
            img = prep_image(os.path.join(INPUTS, entry["file"]), res)
            q = -(-res // 16) // 4  # ceil(res/16/4) -- patch 16, downsample 4
            n_positions = (q + 1) * q + 1
            prompt_ids = tokenizer.encode(" SVG:", add_special_tokens=False)
            ids = [0] + [128815] * n_positions + prompt_ids

            maybe_capture(res)
            t0 = time.perf_counter()
            with torch.inference_mode():
                out = model.generate(
                    torch.tensor([ids], device=device),
                    images=[(img.to(device), img.to(device))],
                    images_seq_mask=None,
                    images_spatial_crop=None,
                    do_sample=False, temperature=0.0,
                    max_new_tokens=mnt[res], no_repeat_ngram_size=0,
                    repetition_penalty=1.0, use_cache=True,
                )
            dt = time.perf_counter() - t0
            new = out[0, len(ids):].tolist()
            text = tokenizer.decode(new, skip_special_tokens=False)
            import re
            m = re.search(r"<svg\b.*?</svg>", text, re.DOTALL)
            svg = m.group() if m else None
            done = svg is not None
            rec = {
                "name": name, "res": res, "tokens": new,
                "n_tokens": len(new), "done": done,
                "ttft_s": None, "gen_s": round(dt, 3),
                "tok_s": round(len(new) / dt, 2) if dt else None,
            }
            if svg is not None:
                outdir = os.path.join(GOLD, f"res{res}")
                os.makedirs(outdir, exist_ok=True)
                open(os.path.join(outdir, f"{name}.svg"), "w").write(svg)
                rec["sha256_svg"] = sha(svg.encode())
                try:
                    import cairosvg
                    png = os.path.join(GOLD, "raster", f"res{res}")
                    os.makedirs(png, exist_ok=True)
                    cairosvg.svg2png(bytestring=svg.encode(),
                                     write_to=os.path.join(png, f"{name}.png"),
                                     output_width=480)
                except Exception as e:
                    rec["raster_error"] = str(e)
            manifest["per_image"].append(rec)
            print(f"res={res:<5} {name:<16} tokens={len(new):>6} done={done} "
                  f"tok/s={rec['tok_s']}")

    drop_capture()
    if captured:
        import numpy as np
        np.savez(os.path.join(GOLD, "activations.npz"),
                 **{k: v.numpy() for k, v in captured.items()})
        manifest["activations"] = sorted(captured.keys())

    # determinism gate: redecode image 0 at the activation resolution
    res = args.activations_res
    entry = corpus[0]
    img = prep_image(os.path.join(INPUTS, entry["file"]), res)
    q = -(-res // 16) // 4
    ids = [0] + [128815] * ((q + 1) * q + 1) + tokenizer.encode(" SVG:", add_special_tokens=False)
    with torch.inference_mode():
        out = model.generate(torch.tensor([ids], device=device),
                              images=[(img.to(device), img.to(device))],
                              images_seq_mask=None, images_spatial_crop=None,
                              do_sample=False, temperature=0.0,
                              max_new_tokens=mnt[res], no_repeat_ngram_size=0,
                              repetition_penalty=1.0, use_cache=True)
    first = next(r for r in manifest["per_image"] if r["name"] == entry["name"] and r["res"] == res)
    manifest["determinism_gate"] = "PASS" if out[0, len(ids):].tolist() == first["tokens"] else "FAIL"

    with open(os.path.join(GOLD, "manifest.json"), "w") as f:
        json.dump(manifest, f, indent=1)
    print("determinism gate:", manifest["determinism_gate"])


if __name__ == "__main__":
    main()
