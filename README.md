# svgterm

**A CPU-only terminal multimedia system: animated terminal sessions as
self-contained SVG, plus the verified substrate for neural image→SVG
generation on CPU.**

[![CI](https://github.com/idrees2516/svgterm/actions/workflows/ci.yml/badge.svg)](https://github.com/idrees2516/svgterm/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

svgterm has two layers:

1. **Session pipeline (works today, end to end).** Recordings
   (asciinema, ttyrec, typescript) — or sessions the built-in generator
   synthesizes — replay through a real VT100/xterm engine and render as a
   single SVG that animates with SMIL in any modern browser. No
   JavaScript, no external assets, no model weights. Typical sessions
   render in ~1–3 ms; `svgterm validate` proves the output conforms to
   the house dialect.
2. **Neural substrate (Phase 0, verified).** The grammar, scene arena,
   CPU kernels, golden data and oracle scripts the neural phases build
   on — with every upstream fact (model architecture, weight sizes,
   reference decoder behavior) verified against the actual sources. See
   [SPEC.md](SPEC.md) and [REPORT-P0.md](REPORT-P0.md).

```
$ cargo build --release
$ target/release/svgterm gen rust-build --window -o demo.svg
wrote demo.svg (8.0 KiB, 28 elements, 8.07s timeline)
$ target/release/svgterm validate demo.svg
OK demo.svg
```

## Quick start

```bash
cargo build --release
BIN=target/release/svgterm

# Render a recording (.cast / .ttyrec / .log+.timing)
$BIN render demo.cast --theme dracula --window -o demo.svg

# Generate a synthetic session (deterministic per seed)
$BIN gen sysmon --seed 3 -o sysmon.svg
$BIN gen git-graph --format cast -o graph.cast     # emit asciinema v2

# Vectorize plain text or ANSI logs (same VT engine; colors just work)
echo '$ cargo test' | $BIN vectorize - --typing per-char --stdout > typed.svg

# Prove the output is dialect-clean
$BIN validate demo.svg

# Phase 0 gates
$BIN golden verify          # 89/89 checksums OK
$BIN bench --report         # memory bandwidth + host features

# Honest capability report
$BIN info
```

## Architecture

```
                        ┌──────────────────────────────────────┐
                        │              svgterm CLI             │
                        └──┬────────┬────────┬───────┬────────┘
                           │        │        │       │
      ┌────────────────────▼─┐ ┌────▼─────┐ ┌▼──────┐┌▼───────────┐
      │  session pipeline    │ │ phase 0  │ │golden ││  oracle    │
      │  (this session)      │ │substrate │ │verify ││ (python/js)│
      ├──────────────────────┤ ├──────────┤ ├───────┤└────────────┘
      │ connectors: cast v1/2│ │ grammar  │ │ sha256│
      │   ttyrec BE/LE,      │ │ (OPT-F7) │ └───────┘
      │   typescript+timing  │ │ arena    │
      │ generator: Engine    │ │ (OPT-F6) │
      │   trait, procedural  │ │ kernel   │
      │ vectorizer: text/ANSI│ │ membw    │
      │ player: diff tracker │ └────┬─────┘
      │   + SMIL emitter     │      │ golden/ data
      └──────────┬───────────┘      │
                 │   Session model  │
                 ▼                  ▼
        ┌─────────────────┐  ┌──────────────────┐
        │   svgterm-core  │  │ svgterm-grammar  │
        │ grid / VT parser│  │ dialect tables + │
        │ cast / themes   │  │ streaming guard  │
        └────────┬────────┘  └──────────────────┘
                 ▼
        self-contained animated SVG (validates against the dialect)
```

## The session pipeline

| Part | Crate | What it does |
| --- | --- | --- |
| **Player** | `svgterm-player` | Replays events and emits one SVG element per *unique* text run with SMIL lifetime animations — never per-frame snapshots. Themes, cursor path animation, window chrome. |
| **Native generator** | `svgterm-generator` | `Engine` trait + deterministic seeded templates (`rust-build`, `git-graph`, `http-server`, `sysmon`, `matrix`). Emits SVG or asciinema v2 casts. The AI engine is a refusing stub (honesty rule). |
| **Instant vectorizer** | `svgterm-vectorizer` | Plain text / ANSI logs → static or animated SVG (`instant` / `per-line` / `per-char`). No AI, no tracing. |
| **Connectors** | `svgterm-connectors` | asciinema v1/v2, ttyrec (endianness autodetected, UTF-8 reassembled across records), typescript + timing (old `script -t` and util-linux formats). |

### Fusion optimizations (session pipeline)

- **Run merging** — same-styled adjacent cells → one `<text>`; invisible
  whitespace elided.
- **Diff-based lifetimes** — each element carries `born`/`died` opacity
  animations instead of duplicating full screens per event.
- **Reappearance merge window** — full-screen redraws that straddle
  events (htop/vim over ssh) resurrect the same element: **34% smaller
  SVGs** on the sysmon benchmark (measured,
  [docs/BENCHMARKS.md](docs/BENCHMARKS.md)).
- **Cursor path compression** — one rect, discrete `x`/`y`/`visibility`
  animations over deduplicated change points + independent blink.

## The neural substrate (Phase 0)

| Crate | Role |
| --- | --- |
| `svgterm-grammar` | OPT-F7: the SVG+CodeAudio dialect as data — element/attribute tables, hard caps, a streaming validator that guards every input path (no `<script>`, no external refs). Phase 3 compiles it to a byte-level automaton, GBNF and JSON Schema. |
| `svgterm-arena` | OPT-F6: one arena scene graph — `NodeId(u32)`, structure-of-arrays, id index over reachable nodes, patch ops; XML exists only on export. |
| `svgterm-kernel` | CPU kernels: audited scalar references (dot, i8 quantize/dequantize, f16), startup dispatch scaffold, and the membw microbenchmark. |
| `svgterm-golden` | Dependency-free SHA-256 (FIPS 180-4) + manifest verification for `golden/`. |
| `oracle/`, `golden/` | Python/JS oracle scripts and 89 golden files: glyph activations, CodeAudio bit-exact samples, raster renders, a 45-image corpus, manifests. |

Every upstream fact was verified against the real sources —
Unlimited-SVG's 3,336,106,240-parameter checkpoint (via safetensors
header range-fetch), aniterm's pinned weights (sha256), Qwen-SVG's
reference CodeAudio JS (our Python port is bit-exact: 190,550 samples,
max diff 0.0). The full audit trail is [SPEC.md](SPEC.md); the exit
report is [REPORT-P0.md](REPORT-P0.md).

## Performance (measured, not estimated)

2-core Intel Xeon sandbox VM, release build, best of 3 — reproduce with
`scripts/bench.sh`:

| Scenario | Events | Output | Time |
| --- | --- | --- | --- |
| render `demo.cast` | 9 | 3.2 KB, 12 elements | ~1 ms |
| render `rust-build.cast` | 30 | 8.2 KB, 28 elements | ~1 ms |
| render `sysmon.cast` (full-screen redraws) | 84 | 48.0 KB, 175 elements | ~2 ms |
| generate + render `matrix` (stress) | 1,680 | 393 KB, 1,720 elements | ~18 ms |

Decode rooflines and encoder FLOPs for the neural path are computed in
[SPEC.md §6](SPEC.md) and [docs/CPU_INFERENCE.md](docs/CPU_INFERENCE.md).

## Honesty policy

- `svgterm info` reports compiled capabilities, including what is absent.
  The AI engine is reported as a stub — because it is.
- Benchmarks cite the script that produced them and the machine class;
  no cherry-picking (see docs/BENCHMARKS.md).
- Phase gates carry evidence or say NOT DONE (docs/PHASES.md).
- The `ai` feature compiles a stub that **refuses to generate** rather
  than pretending to work.
- Golden gates that could not run in the sandbox are marked
  NOT_RUN_IN_SANDBOX, not silently skipped.

## Documentation

- [SPEC.md](SPEC.md) — Phase 0 verified substrate (authoritative)
- [REPORT-P0.md](REPORT-P0.md) — Phase 0 exit report
- [docs/PIPELINE.md](docs/PIPELINE.md) — session pipeline specification
- [docs/PHASES.md](docs/PHASES.md) — phase gates and current status
- [docs/CPU_INFERENCE.md](docs/CPU_INFERENCE.md) — CPU inference design + measured rooflines
- [docs/SAFETY.md](docs/SAFETY.md) — input limits, dialect caps, escaping
- [docs/BENCHMARKS.md](docs/BENCHMARKS.md) — measured numbers and methodology

## References

- [QwenLM/Qwen-SVG](https://github.com/QwenLM/Qwen-SVG) — SVG-as-code multimodal generation (format + paper verified in Phase 0)
- [arXiv 2612.15631](https://arxiv.org/abs/2612.15631v1) — Qwen-SVG: executable code as a shared representation
- [baidu/Unlimited-SVG](https://github.com/baidu/Unlimited-SVG) — image → structured SVG (architecture verified in Phase 0; target of the neural phases)
- [cheese-cakee/aniterm](https://github.com/cheese-cakee/aniterm) — neural terminal renderer (weights pinned, solver/GlyphNetV3 math verified)

## License

MIT for svgterm code. No upstream weights are redistributed
(see [SPEC.md §9](SPEC.md)).
