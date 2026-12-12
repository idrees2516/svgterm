# Session pipeline specification

> This document covers the **session pipeline** (connectors, generator,
> vectorizer, player) built on top of the Phase 0 substrate. The verified
> neural-substrate facts live in the root [SPEC.md](../SPEC.md), which is
> authoritative for Phase 0; the mission brief defines the overall scope,
> fusion optimizations OPT-F1..F7 and phase gates (see
> [PHASES.md](PHASES.md) for the current status of each).

## Goals

1. **Animated terminal sessions as a single self-contained SVG file.**
   SMIL only — no JavaScript, no external assets, no network fetches.
   The output must pass svgterm's own dialect validator
   (`svgterm validate`); this is enforced in CI.
2. **CPU-only.** The full session-pipeline dependency tree is `serde`,
   `serde_json`, `unicode-width`. No ML runtime in the default build.
3. **Realtime where possible.** Typical recordings render in
   single-digit milliseconds; generation is instant.
4. **Honesty above marketing.** Capability reports reflect the compiled
   binary; benchmarks are measured and reproducible; limitations are
   documented; unimplemented designs say so loudly.

## Non-goals (session pipeline)

- Video export (GIF/MP4/WebM) — the SVG is the product.
- Full xterm compatibility — the supported VT subset is listed and
  tested in `svgterm-core/src/vt.rs`; scroll regions, character sets and
  mouse reporting are deferred (documented in PHASES.md).
- Recording. svgterm renders and generates; use `asciinema rec` or
  `script` to produce inputs.
- A GUI. CLI + library crates.

## Fusion optimizations (pipeline portion)

"Anything that can be precomputed, combined, or vectorized must be":

1. **Run merging** — consecutive same-styled cells become one `<text>`;
   invisible spans are elided; trailing invisible whitespace trimmed.
2. **Diff-based element lifetimes** instead of per-frame snapshots.
3. **Reappearance merge window** — runs that vanish and reappear within
   `--merge-window` seconds (full-screen redraws split across output
   events) are one element, not three. Measured: 34% smaller SVGs on the
   sysmon benchmark.
4. **Cursor path compression** — discrete `x`/`y`/`visibility`
   animations over deduplicated change points, plus an independent
   blink animation.
5. **Palette deduplication** — themes are static tables + the standard
   xterm-256 table; colors resolve once at emit time.

The remaining OPT-F items (feature cache, preview, arena patch ops,
grammar-constrained decoding) belong to the neural phases; see the root
SPEC.md and docs/CPU_INFERENCE.md.

## Safety rules

See docs/SAFETY.md. Summary: input size cap (64 MiB), event cap (200k),
element cap (100k), parser buffer caps, grid dimension caps, SVG escaping
of all text content, dialect validation of our own output, no scripts, no
external references, no network access in the tool.

## Methodology

- Test-first where it matters: the VT parser, diff tracker, format
  parsers and emitter carry unit suites; the CLI has end-to-end
  integration tests (125 tests workspace-wide at time of writing; CI
  runs them on every push).
- Benchmarks are scripts (`scripts/bench.sh`) checked into the repo with
  the environment documented; numbers in docs come from real runs.
- Phase gates carry evidence or say NOT DONE (docs/PHASES.md).

## Honesty rules

1. Never claim an unimplemented capability. `svgterm info` is generated
   from compile-time facts.
2. Never invent a benchmark. Every number cites the script that produced
   it and the machine class it ran on.
3. Fail loudly with actionable messages (limits suggest `--static`,
   unknown engines point at the design doc).
4. The AI engine refuses to run without weights, even when compiled in.
