# golden/ — Phase-0 oracle data (SPEC section 0)

Every Rust kernel and every port gets a golden test against the data here.
`manifest.json` carries sha256 for every file plus gate status; regenerate with
the commands listed in it. Verified upstream pins:

| Asset | Pin |
| --- | --- |
| aniterm v3.2 weights | `aniterm_v32.safetensors`, 1,802,952 B, sha256 `708ca378…87544f` (HF `cheese-cakee/aniterm@v3.2`) |
| Unlimited-SVG | HF `baidu/Unlimited-SVG`, 3,336,106,240 BF16 params, MIT (weights NOT needed in this dir) |
| Qwen-SVG samples | OSS assets referenced by QwenLM/Qwen-SVG README (fetched 2026-12-12) |
| CodeAudio reference JS | extracted from the sample SVGs, executed under node+linkedom |

## Layout
- `input/` — 53-image deterministic corpus (50 synthetic, 3 real), `corpus.json`
- `glyph/` — aniterm v3.2 reference: exact Oklab solver patch (5x5 cells, all
  739 glyphs), per-module activations (frames 0 and 6), final cells for 12
  frames at 45x160, ideal-terminal render, `sequence.json` (determinism PASS,
  weights sha, policy).
- `codeaudio/` — reference-JS PCM for both sample profiles (h512, h1024) plus
  the Python port cross-check: **bit-exact (max |diff| = 0.0 over 190,550
  samples)**. `codeaudio.json` has per-file stats.
- `raster/` — cairosvg reference renders of the 5 sample SVGs at widths 480
  and 1024. cairosvg 2.8.2; anti-aliasing differs from tiny-skia (see SPEC).
- `usvg/` — output of `oracle/usvg_golden.py`. Requires a host with the
  6.67 GB BF16 checkpoint resident (>= 24 GB RAM or any BF16 GPU); this
  sandbox cannot run it (4.1 GB RAM) — see REPORT-P0.md. Until it runs on a
  big machine, the usvg gate reads NOT_RUN_IN_SANDBOX.

## Gates
- glyph determinism: double-run byte equality (single torch thread) — PASS
- codeaudio: JS double-run determinism + Python-vs-JS bit-exactness — PASS
- raster: renderer version pinned, files hashed — PASS
- usvg: greedy decode double-run token equality — pending big-machine run
