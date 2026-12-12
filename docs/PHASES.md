# Phase gates — status

The mission brief defines the overall scope (four parts: player, native
generator, instant vectorizer, connectors), the fusion optimizations
OPT-F1..F7 and gates P0–P8. This file tracks the repository against them,
with evidence. The Phase 0 substrate audit is root
[SPEC.md](../SPEC.md); its exit report is [REPORT-P0.md](../REPORT-P0.md).

## What is DONE, with evidence

### Phase 0 — verified substrate (prior session)

| Gate | Evidence |
| --- | --- |
| Upstream facts verified from source (Unlimited-SVG architecture + param count 3,336,106,240 via safetensors header; aniterm weights pinned sha256; Qwen-SVG CodeAudio reference decoded) | SPEC.md §1–3, REPORT-P0.md |
| CodeAudio Python port **bit-exact** vs reference JS (190,550 samples, max diff 0.0) | `oracle/codeaudio_reference.py`, `golden/codeaudio/*.f32` |
| Glyph oracle determinism (double-run byte equality, torch threads=1) | `oracle/glyph_golden.py`, `golden/glyph/*` |
| Raster reference renders (cairosvg 2.8.2, 480/1024 px) | `oracle/raster_golden.py`, `golden/raster/*` |
| Golden manifest verified by Rust | `svgterm golden verify` → 89/89 OK (CI-enforced) |
| Dialect tables + streaming validator (OPT-F7) | `svgterm-grammar`, corpus acceptance measured in SPEC.md §4 |
| Arena scene graph (OPT-F6) | `svgterm-arena` (NodeId(u32), SoA, patch ops) |
| CPU kernels: scalar references + dispatch scaffold + membw | `svgterm-kernel`, `svgterm bench --report` |
| Budget arithmetic (encoder FLOPs, decode rooflines) | SPEC.md §6, `oracle/budget.py` |
| Workspace tests | REPORT-P0.md (19 tests at exit; now folded into the 125-test workspace suite) |

### Session pipeline (this session)

| Gate | Evidence |
| --- | --- |
| P1-equivalent: terminal core (grid, incremental VT parser, cast model, themes) | 38 unit tests: movements, SGR 16/256/RGB, autowrap, scroll, ED/EL, ICH/DCH, alt screen, CJK width, chunk-split UTF-8/CSI |
| P2-equivalent: player → animated SVG | 16 tests + browser verification (headless Chromium: colors, timeline progression, `<title>`); output validates against the dialect |
| Connectors: asciinema v1/v2, ttyrec, typescript | 20 tests incl. endian autodetect, UTF-8 reassembly across records, sibling `.timing` pickup |
| Native generator: `Engine` trait, PCG32, 5 templates | 12 tests: determinism per seed, monotonic timestamps, `--format cast` |
| Instant vectorizer: text/ANSI → SVG, 3 timing modes | 7 tests: ANSI color resolution, auto-sizing by visible width |
| Fusion optimizations measurable | merge-window unit tests + 34% size reduction on `sysmon.cast` (docs/BENCHMARKS.md) |
| CLI + integration | 13 end-to-end tests: render/gen/vectorize/info/themes/validate, honest `--engine ai` error |
| Unified CLI | Phase-0 subcommands (`bench`, `golden verify`, `validate`) absorbed into `svgterm`; behavior identical |

## NOT DONE (and not hidden)

| Item | Status |
| --- | --- |
| **Neural native generator** (Unlimited-SVG on CPU) | Phase 3+: needs int8/AVX2 GEMM kernels (svgterm-kernel currently ships scalar references + dispatch scaffold), KV cache, constrained decoding over the grammar. Architecture and rooflines verified in SPEC.md §1, §6. |
| **Neural instant vectorizer** (image → SVG) | Blocked on the same kernels; vision tower is the measured bottleneck (~1,915 GFLOP at 1024² input). `oracle/usvg_golden.py` ready; needs ≥24 GB RAM host (gate NOT_RUN_IN_SANDBOX). |
| **aniterm glyph player port** | GlyphNetV3 + Oklab solver math fully verified (SPEC.md §2), goldens captured; Rust cascade not started. |
| Grammar Phase 3 emitters (automaton, GBNF, JSON Schema) | Tables + validator only. |
| CSS @keyframes / WAAPI export in the player | SMIL only. |
| VT parser: DECSTBM scroll regions, charsets, combining marks | Documented omissions. |
| Tracer / serve / MCP (`play`, `trace`, `serve`, `mcp` commands) | Phase 6–7 per the mission; `prompts/README.md` holds the phase-7 plan. |

## Phase-numbering note

The exact P1–P8 gate wording lives in the mission brief (not reproduced
here). Where this file says "P n-equivalent", the work satisfies the
obvious intent of the gate (core terminal model, player, generator,
vectorizer) and the evidence column is what actually verifiable. Anything
not listed as DONE should be treated as not done.
