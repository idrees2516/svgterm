#!/usr/bin/env python3
"""Build golden/manifest.json: sha256 of every golden file + gate status.

Run AFTER the individual generators. Also emits a compact gate summary.
"""
import hashlib
import json
import os

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, ".."))
GOLD = os.path.join(ROOT, "golden")


def sha(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def main():
    files = []
    for dirpath, _, names in os.walk(GOLD):
        for n in sorted(names):
            if n in ("manifest.json",):
                continue
            p = os.path.join(dirpath, n)
            rel = os.path.relpath(p, GOLD)
            if n.endswith(".png") or n.endswith(".npy") or n.endswith(".f32") or n.endswith(".npz"):
                files.append({"file": rel, "sha256": sha(p), "bytes": os.path.getsize(p)})
            elif n.endswith(".json") or n.endswith(".svg"):
                files.append({"file": rel, "sha256": sha(p), "bytes": os.path.getsize(p)})
    gates = {}
    seq = os.path.join(GOLD, "glyph", "sequence.json")
    if os.path.exists(seq):
        s = json.load(open(seq))
        gates["glyph_determinism"] = s["determinism_gate"]
    ca = os.path.join(GOLD, "codeaudio", "codeaudio.json")
    if os.path.exists(ca):
        c = json.load(open(ca))
        gates["codeaudio_js_reference"] = "PASS" if all(
            v["js_deterministic"] and v["python_deterministic"] and v["py_vs_js_max_abs_diff"] < 1e-9
            for v in c.values()) else "FAIL"
        gates["codeaudio_bitexact"] = sum(v["py_vs_js_bitexact_samples"] for v in c.values()) / sum(
            v["samples"] for v in c.values())
    us = os.path.join(GOLD, "usvg", "manifest.json")
    if os.path.exists(us):
        m = json.load(open(us))
        gates["usvg_determinism"] = m.get("determinism_gate", "PENDING")
    else:
        gates["usvg_determinism"] = "NOT_RUN_IN_SANDBOX (needs >=24GB host; see REPORT-P0.md)"
    manifest = {
        "spec": "svgterm golden manifest v1",
        "files": sorted(files, key=lambda x: x["file"]),
        "gates": gates,
        "regenerate": [
            "python3 oracle/make_corpus.py",
            "python3 oracle/glyph_golden.py",
            "python3 oracle/codeaudio_golden.py",
            "python3 oracle/raster_golden.py",
            "python3 oracle/usvg_golden.py   # big machine only",
            "python3 oracle/make_manifest.py",
        ],
    }
    with open(os.path.join(GOLD, "manifest.json"), "w") as f:
        json.dump(manifest, f, indent=1)
    # dependency-free TSV for the Rust verifier (svgterm-golden)
    with open(os.path.join(GOLD, "manifest.tsv"), "w") as f:
        for x in sorted(files, key=lambda x: x["file"]):
            f.write(f"{x['sha256']}\t{x['file']}\n")
    total = sum(x["bytes"] for x in files)
    print(f"golden manifest: {len(files)} files, {total/1e6:.2f} MB")
    for k, v in gates.items():
        print(f"  gate {k}: {v}")


if __name__ == "__main__":
    main()
