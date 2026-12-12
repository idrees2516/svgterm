#!/usr/bin/env python3
"""Phase-0 golden generator for the terminal glyph encoder (aniterm v3.2 reference).

Runs the UNMODIFIED upstream aniterm GlyphNetV3 (v3.2 weights, CPU, 1 thread)
on a deterministic 12-frame sequence at 45x160 cells (540x960 px) and dumps:

  golden/glyph/solver_patch.npz    exact Oklab least-squares solver outputs for a
                                   fixed 5x5 cell patch (all 739 glyphs) -- the
                                   golden for the tier-3 closed-form cascade.
  golden/glyph/act_f{00,06}.npz    per-module activations for frames 0 and 6
                                   (pixel_enc, cell_proj, pre/post blocks, U-Net,
                                   Flow2x, DWConvGRU, rerank heads, colour MLP).
  golden/glyph/cells_f{00..11}.npz final chosen cells (glyph ids + uint8 fg/bg)
                                   for every frame, including the hold policy.
  golden/glyph/sequence.json       hashes, policy parameters, frame sources.

Determinism gate: the whole sequence is run twice; the second run must produce
byte-identical arrays (checked here, recorded in sequence.json).
torch.set_num_threads(1) is enforced so results do not depend on the host's
core count.
"""
import hashlib
import json
import os
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, ".."))
UP = os.path.join(ROOT, "..", "upstream")
GOLD = os.path.join(ROOT, "golden", "glyph")

sys.path.insert(0, os.path.join(UP, "aniterm"))  # import the in-place repo package
os.environ.setdefault("ANITERM_OFFLINE", "1")

import torch  # noqa: E402

torch.set_num_threads(1)

from aniterm.net import load_net  # noqa: E402
from aniterm.soft_render import to_blocks  # noqa: E402
from aniterm.oklab import srgb_to_oklab  # noqa: E402
from aniterm.cells import render  # noqa: E402
from PIL import Image  # noqa: E402

ROWS, COLS = 45, 160
FRAME_SOURCES = [
    "photoish-00", "icon-00", "diagram-00", "textheavy-00", "real-lilac",
    "photoish-03", "icon-04", "diagram-04", "textheavy-04", "real-spring",
    "lineart-00", "photoish-06",
]


def sha(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def npz_digest(path) -> str:
    import zipfile
    h = hashlib.sha256()
    with zipfile.ZipFile(path) as z:
        for name in sorted(z.namelist()):
            h.update(name.encode())
            h.update(z.read(name))
    return h.hexdigest()


def frame_image(name, rows, cols):
    path = os.path.join(ROOT, "golden", "input", name + ".png")
    img = Image.open(path).convert("RGB")
    img = img.resize((cols * 6, rows * 12), Image.Resampling.BICUBIC)
    return np.asarray(img, dtype=np.float32) / 255.0


def main():
    os.makedirs(GOLD, exist_ok=True)
    weights = os.path.join(ROOT, "..", "upstream", "aniterm-weights", "aniterm_v32.safetensors")
    net = load_net(weights, device="cpu").eval()
    n_params = sum(p.numel() for p in net.parameters())
    n_all = n_params + sum(b.numel() for b in net.buffers())
    print(f"net: {type(net).__name__} params={n_params:,} (+buffers={n_all - n_params:,})")

    frames = [frame_image(n, ROWS, COLS) for n in FRAME_SOURCES]

    # ---- exact solver golden on a fixed 5x5 patch (frame 0, centred) ----
    f0 = torch.from_numpy(frames[0])[None]
    blocks = to_blocks(f0)
    lab = srgb_to_oklab(blocks)
    r0, c0 = ROWS // 2 - 2, COLS // 2 - 2
    patch = lab[0, r0:r0 + 5, c0:c0 + 5]              # (5,5,72,3)
    masks = net.masks.float()                          # (739,72)
    a = (masks * masks).sum(1)
    b_ = (masks * (1.0 - masks)).sum(1)
    c = ((1.0 - masks) ** 2).sum(1)
    det = a * c - b_ * b_
    valid = det > 1e-6
    safe = torch.where(valid, det, torch.ones_like(det))
    mu = patch.mean(2, keepdim=True)                   # (5,5,1,3)
    centered = patch - mu
    s1 = torch.einsum("gp,srpc->srgc", masks, centered)
    w_fg = torch.where(valid, (c + b_) / safe, torch.zeros_like(det))
    w_bg = torch.where(valid, -(a + b_) / safe, torch.zeros_like(det))
    fg = mu + w_fg[None, None, None, :, None] * s1
    bg = mu + w_bg[None, None, None, :, None] * s1
    energy = (centered ** 2).sum((2, 3))[..., None]
    explained = (s1 * (fg - mu - (bg - mu))).sum(-1)
    errors = (energy - explained).clamp(min=0) / 72.0
    np.savez(
        os.path.join(GOLD, "solver_patch.npz"),
        patch_lab=patch.numpy(), masks=masks.numpy(),
        a=a.numpy(), b=b_.numpy(), c=c.numpy(), det=det.numpy(),
        fg=fg.numpy(), bg=bg.numpy(), errors=errors.numpy(),
        rows_slice=[r0, r0 + 5], cols_slice=[c0, c0 + 5],
    )
    print("solver_patch.npz written")

    # ---- hooked sequence run (twice for the determinism gate) ----
    hook_targets = [
        "pixel_enc", "cell_proj", "pre_blocks.0", "unet_down", "flow",
        "gru", "unet_blocks.0", "unet_blocks.3", "unet_up", "post_blocks.0",
        "rerank_cell", "rerank_out", "err_mod_head", "keep_head", "hold_head",
        "colour_mlp",
    ]

    def run_sequence(record_frames=(0, 6)):
        captured = {n: {} for n in hook_targets}
        handles = []

        def mk_hook(name):
            def hook(mod, inp, out):
                if not hasattr(mod, "__svgterm_seen__"):
                    mod.__svgterm_seen__ = 0
                mod.__svgterm_seen__ += 1
                step = mod.__svgterm_seen__
                key = f"step{step:03d}"
                t = out if torch.is_tensor(out) else out[0]
                captured[name][key] = t.detach().cpu().clone()
            return hook

        for name in hook_targets:
            mod = net.get_submodule(name)
            handles.append(mod.register_forward_hook(mk_hook(name)))

        from aniterm.net import NetRenderer
        renderer = NetRenderer(net, lam=0.0, keep_bias=0.0, fast_fallback=False)
        cells_out = []
        states = []
        for i, fr in enumerate(frames):
            cells = renderer(np.asarray(fr * 255.0, dtype=np.uint8))
            cells_out.append(cells)
            states.append(renderer.state.detach().cpu().clone())
        for h in handles:
            h.remove()
        for mod in [net.get_submodule(n) for n in hook_targets]:
            if hasattr(mod, "__svgterm_seen__"):
                del mod.__svgterm_seen__
        return captured, cells_out, states

    print("running sequence (pass 1)...")
    cap1, cells1, states1 = run_sequence()
    print("running sequence (pass 2)...")
    cap2, cells2, states2 = run_sequence()

    det_ok = True
    for i, (c1, c2) in enumerate(zip(cells1, cells2)):
        if not (np.array_equal(c1.glyph, c2.glyph) and np.array_equal(c1.fg, c2.fg)
                and np.array_equal(c1.bg, c2.bg)):
            det_ok = False
            print(f"DETERMINISM FAIL at frame {i}")
    for name in hook_targets:
        for key in cap1[name]:
            if key in cap2[name]:
                if not torch.equal(cap1[name][key], cap2[name][key]):
                    det_ok = False
                    print(f"DETERMINISM FAIL at {name}.{key}")
    for i, (s1_, s2_) in enumerate(zip(states1, states2)):
        if not torch.equal(s1_, s2_):
            det_ok = False
            print(f"DETERMINISM FAIL at state {i}")
    print("determinism gate:", "PASS" if det_ok else "FAIL")

    # save per-frame cells + chosen activations
    digests = {}
    for i, c in enumerate(cells1):
        p = os.path.join(GOLD, f"cells_f{i:02d}.npz")
        np.savez(p, glyph=c.glyph.astype(np.int64), fg=c.fg, bg=c.bg)
        digests[f"cells_f{i:02d}"] = npz_digest(p)
    for fi in (0, 6):
        arrays = {}
        for name in hook_targets:
            # each module is invoked exactly once per frame in document order
            step = fi + 1
            key = f"step{step:03d}"
            if key in cap1[name]:
                arrays[name.replace(".", "_")] = cap1[name][key].numpy()
        arrays["recurrent_state_after"] = states1[fi].numpy()
        p = os.path.join(GOLD, f"act_f{fi:02d}.npz")
        np.savez(p, **arrays)
        digests[f"act_f{fi:02d}"] = npz_digest(p)

    # reference render of final cells (ideal-terminal formula) for frame 11
    shown = render(cells1[-1])
    np.save(os.path.join(GOLD, "shown_f11.npy"), shown)
    digests["shown_f11"] = sha(open(os.path.join(GOLD, "shown_f11.npy"), "rb").read())

    # per-cell FLOP accounting (computed, labelled as computed in the report)
    W = COLS
    flops = {
        "pixel_enc_conv1_mac_per_cell": 32 * 9 * 3 * 3 * (4 * 2) // (4 * 2),
        "note": "see SPEC.md section aniterm for the full table",
    }
    meta = {
        "net": "GlyphNetV3 (aniterm v3.2, upstream unmodified)",
        "weights_sha256": sha(open(weights, "rb").read()),
        "params_trainable": n_params,
        "params_with_buffers": n_all,
        "grid": [ROWS, COLS],
        "pixel_grid": [ROWS * 12, COLS * 6],
        "frame_sources": FRAME_SOURCES,
        "policy": {"lam": 0.0, "keep_bias": 0.0, "fast_fallback": False,
                   "hold": "keep previous cells where hold>0", "age": "incremented on hold"},
        "torch_threads": 1,
        "torch_version": torch.__version__,
        "determinism_gate": "PASS" if det_ok else "FAIL",
        "digests": digests,
    }
    with open(os.path.join(GOLD, "sequence.json"), "w") as f:
        json.dump(meta, f, indent=1)
    print(json.dumps({k: v for k, v in meta.items() if k != "digests"}, indent=1))


if __name__ == "__main__":
    main()
