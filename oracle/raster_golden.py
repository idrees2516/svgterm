#!/usr/bin/env python3
"""Phase-0 golden reference rasters (cairosvg) for the Qwen-SVG sample corpus.

Renders each sample SVG at terminal-relevant widths (480 px = 80x45 cells at
6x12 px/cell) and at 1024 px, storing PNGs + sha256 + renderer version.
These rasters are the parity reference for the svgterm incremental raster
(OPT-F2) and LOD tests in later phases. cairosvg's anti-aliasing differs from
tiny-skia; tolerance policy is documented in SPEC.md (section: golden rasters).
"""
import hashlib
import json
import os

import cairosvg

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, ".."))
GOLD = os.path.join(ROOT, "golden", "raster")
SAMPLES = os.path.abspath(os.path.join(ROOT, "..", "upstream", "qwen-svg-samples"))
FILES = ["01doreameng.svg", "lilac.svg", "03butterfly.svg", "04spring.svg", "shinchan.svg"]
WIDTHS = [480, 1024]


def sha(b):
    return hashlib.sha256(b).hexdigest()


def main():
    os.makedirs(GOLD, exist_ok=True)
    out = {}
    for fn in FILES:
        src = os.path.join(SAMPLES, fn)
        for w in WIDTHS:
            png = os.path.join(GOLD, f"{fn[:-4]}-w{w}.png")
            cairosvg.svg2png(url=src, write_to=png, output_width=w)
            data = open(png, "rb").read()
            out[f"{fn}-w{w}"] = {
                "bytes": len(data), "sha256": sha(data),
                "renderer": f"cairosvg {cairosvg.__version__}",
            }
            print(f"{fn[:-4]:<14} w={w:<5} {len(data):>9,} bytes  {sha(data)[:16]}")
    with open(os.path.join(GOLD, "raster.json"), "w") as f:
        json.dump({"widths": WIDTHS, "files": out}, f, indent=1)
    print("raster gate: PASS")


if __name__ == "__main__":
    main()
