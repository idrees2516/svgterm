#!/usr/bin/env python3
"""Deterministic 50-image golden corpus for the Unlimited-SVG oracle (Phase 0).

Categories (10 each): icons, line art, diagrams, text-heavy, photo-like.
All images are generated deterministically from fixed seeds (no network, no
external datasets) so the corpus is byte-reproducible on any machine; the two
real Qwen-SVG PNG renders and the Baidu logo are appended as extra entries
(they are the only non-synthetic members and are pinned by sha256).

Output: golden/input/<name>.png + golden/input/corpus.json (with sha256, size,
category, generator params).
"""
import hashlib
import json
import os
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.abspath(os.path.join(HERE, "..", "golden", "input"))
UP = os.path.abspath(os.path.join(HERE, "..", "..", "upstream"))

RNG = np.random.default_rng(20261212)  # fixed corpus seed


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def canvas(w, h):
    img = Image.new("RGB", (w, h), (255, 255, 255))
    return img, ImageDraw.Draw(img)


def save(img, name, cat, note, manifest):
    path = os.path.join(OUT, name + ".png")
    img.save(path, optimize=True)
    manifest.append({
        "name": name, "file": name + ".png", "category": cat, "note": note,
        "size": list(img.size), "sha256": sha256(path),
    })


def icon(idx):
    # Flat geometric icons on white; distinct palettes/shapes.
    w, h = (512, 512) if idx % 2 == 0 else (448, 576)
    img, d = canvas(w, h)
    pal = [(231, 76, 60), (46, 134, 193), (39, 174, 96), (241, 196, 15),
           (142, 68, 173), (52, 73, 94), (230, 126, 34), (26, 188, 156),
           (214, 69, 65), (93, 109, 126)][idx % 10]
    cx, cy = w // 2, h // 2
    if idx % 3 == 0:
        d.ellipse([cx - 160, cy - 160, cx + 160, cy + 160], fill=pal)
        d.ellipse([cx - 80, cy - 80, cx + 80, cy + 80], fill=(255, 255, 255))
    elif idx % 3 == 1:
        d.polygon([(cx, cy - 170), (cx + 170, cy + 120), (cx - 170, cy + 120)], fill=pal)
        d.rectangle([cx - 60, cy - 10, cx + 60, cy + 110], fill=(255, 255, 255))
    else:
        d.rounded_rectangle([cx - 150, cy - 150, cx + 150, cy + 150], radius=48, fill=pal)
        for k in range(4):
            d.line([cx - 120 + 60 * k, cy - 150, cx - 120 + 60 * k, cy], fill=(255, 255, 255), width=14)
    return img


def line_art(idx):
    w, h = 640, 480
    img, d = canvas(w, h)
    ink = (20, 20, 30)
    n = 6 + idx
    pts = RNG.uniform(40, w - 40, size=(n, 2)).astype(int)
    pts[:, 1] = np.clip(pts[:, 1], 40, h - 40)
    if idx % 2 == 0:
        for i in range(n - 1):
            d.line([tuple(pts[i]), tuple(pts[i + 1])], fill=ink, width=3)
    else:
        for i in range(n - 1):
            d.arc([min(pts[i][0], pts[i + 1][0]) - 30, min(pts[i][1], pts[i + 1][1]) - 60,
                   max(pts[i][0], pts[i + 1][0]) + 30, max(pts[i][1], pts[i + 1][1]) + 60], 20, 160, fill=ink, width=3)
    d.ellipse([10, 10, 30, 30], outline=ink, width=2)
    d.ellipse([w - 30, h - 30, w - 10, h - 10], outline=ink, width=2)
    return img


def diagram(idx):
    w, h = 800, 600
    img, d = canvas(w, h)
    ink = (30, 30, 40)
    boxes = [(60, 60, 240, 140), (300, 220, 520, 300), (560, 60, 740, 140),
             (300, 400, 520, 480), (60, 300, 240, 380)]
    for b in boxes[: 3 + idx % 3]:
        d.rectangle(b, outline=ink, width=3)
        d.line([b[0] + 10, b[1] + 10, b[2] - 10, b[3] - 10], fill=(200, 200, 210), width=1)
    arrows = [((240, 100), (560, 100)), ((520, 260), (300, 260)), ((300, 140), (300, 220)),
              ((240, 340), (300, 400)), ((520, 300), (560, 140))]
    for (x0, y0), (x1, y1) in arrows[: 2 + idx % 4]:
        d.line([(x0, y0), (x1, y1)], fill=(180, 40, 40), width=3)
        d.polygon([(x1, y1), (x1 - 12, y1 - 6 - 6 * (y1 < y0)), (x1 - 12, y1 + 6 + 6 * (y1 > y0))], fill=(180, 40, 40))
    try:
        f = ImageFont.load_default(20)
        d.text((70, 70), f"node-{idx}", fill=ink, font=f)
        d.text((310, 230), "process", fill=ink, font=f)
    except TypeError:
        d.text((70, 70), f"node-{idx}", fill=ink)
    return img


def text_heavy(idx):
    w, h = 900, 700 if idx % 2 else 540
    img, d = canvas(w, h)
    ink = (10, 10, 10)
    try:
        f = ImageFont.load_default(18)
    except TypeError:
        f = None
    words = ["vector", "terminal", "glyph", "cascade", "budget", "kernel", "arena",
             "grammar", "digest", "patch", "canvas", "tracing", "quantize", "Oklab"]
    para = " ".join(RNG.choice(words, 12)) + "."
    lines = [f"{i:02d} {para} {para}" for i in range(28)]
    y = 16
    for i, line in enumerate(lines[: (h - 32) // 22]):
        if f:
            d.text((16, y), line[: (w - 32) // 9], fill=ink, font=f)
        else:
            d.text((16, y), line[: (w - 32) // 9], fill=ink)
        y += 22
        if i % 7 == 6:
            y += 10
    return img


def photo_like(idx):
    # Smooth gradients + structured noise + soft shapes: stands in for photos.
    w, h = (768, 512) if idx % 2 == 0 else (512, 768)
    yy, xx = np.mgrid[0:h, 0:w]
    base = np.stack([
        40 + 180 * (xx / w) * (0.4 + 0.6 * np.sin(yy / h * 3.1 + idx)),
        60 + 150 * (yy / h) * (0.5 + 0.5 * np.cos(xx / w * 2.7 + idx * 0.7)),
        90 + 120 * np.sin(xx / w * np.pi) * np.cos(yy / h * np.pi + idx * 0.3),
    ], axis=-1)
    blobs = np.zeros((h, w), dtype=np.float32)
    for b in range(5):
        bx, by = RNG.uniform(0.15, 0.85) * w, RNG.uniform(0.15, 0.85) * h
        r = RNG.uniform(40, 160)
        blobs += np.exp(-(((xx - bx) ** 2 + (yy - by) ** 2) / (2 * r * r))) * RNG.uniform(0.4, 1.0)
    img_arr = np.clip(base * (0.55 + 0.65 * blobs[..., None]), 0, 255).astype(np.uint8)
    return Image.fromarray(img_arr).filter(ImageFilter.GaussianBlur(2.2))


def main():
    os.makedirs(OUT, exist_ok=True)
    manifest = []
    for i in range(10):
        save(icon(i), f"icon-{i:02d}", "icon", "flat geometric", manifest)
    for i in range(10):
        save(line_art(i), f"lineart-{i:02d}", "line-art", "polyline/arc strokes", manifest)
    for i in range(10):
        save(diagram(i), f"diagram-{i:02d}", "diagram", "boxes+arrows", manifest)
    for i in range(10):
        save(text_heavy(i), f"textheavy-{i:02d}", "text-heavy", "dense paragraph lines", manifest)
    for i in range(10):
        save(photo_like(i), f"photoish-{i:02d}", "photo-like", "gradient+noise blobs", manifest)
    extras = [
        (os.path.join(UP, "qwen-svg-samples", "02lilac.png"), "real-lilac", "photo", "Qwen-SVG lilac render"),
        (os.path.join(UP, "qwen-svg-samples", "04spring.png"), "real-spring", "text/calligraphy", "Qwen-SVG spring render"),
        (os.path.join(UP, "Unlimited-SVG", "assets", "unlimited-logo.jpg"), "real-usvg-logo", "logo", "Unlimited-SVG logo"),
    ]
    for src, name, cat, note in extras:
        if not os.path.exists(src):
            print(f"WARN: missing {src}", file=sys.stderr)
            continue
        dst = os.path.join(OUT, name + ".png")
        Image.open(src).convert("RGB").save(dst, optimize=True)
        manifest.append({"name": name, "file": name + ".png", "category": cat, "note": note,
                         "size": list(Image.open(dst).size), "sha256": sha256(dst)})
    meta = {
        "generator": "oracle/make_corpus.py",
        "seed": 20261212,
        "numpy": np.__version__,
        "count": len(manifest),
        "images": sorted(manifest, key=lambda m: m["name"]),
    }
    with open(os.path.join(OUT, "corpus.json"), "w") as f:
        json.dump(meta, f, indent=1)
    print(f"corpus: {len(manifest)} images -> {OUT}")
    by = {}
    for m in manifest:
        by[m["category"]] = by.get(m["category"], 0) + 1
    print("by category:", by)


if __name__ == "__main__":
    main()
