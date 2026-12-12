# CPU inference engine — design and measured rooflines

**Status: design + verified substrate. No model, no weights, no
neural inference code ships with svgterm.** The `--features ai` build
compiles a stub that returns `Unsupported`. What *is* real: the
architecture audit of the target model, the CPU kernels' scalar
references, the memory-bandwidth measurements, and the roofline
arithmetic below. Sources: root [SPEC.md](../SPEC.md) (verified
2026-12-12), `oracle/budget.py`, `svgterm bench --report`.

## Why an AI engine at all

- **Unlimited-SVG** (Baidu) proves image → structured SVG with >10k
  output tokens works — and its architecture is fully audited in
  SPEC.md §1: DeepSeek-V2-style decoder (MHA, 12 layers, 64 routed / 6
  active / 2 shared experts), 3,336,106,240 parameters total, **408.6M
  active per token** (+165.5M lm_head). Vision: SAM ViT-B → CLIP-L →
  projector, 16× token compression.
- **Qwen-SVG** proves SVG-as-code is a viable shared representation
  (CodeImage/CodeVideo/CodeAudio), and Phase 0 extracted its audio
  format bit-exactly.

svgterm's constraint is stricter: **CPU-only, no runtime downloads, no
GPU**. Hence the procedural engine covers the "generate a session" case
deterministically in microseconds, and the neural path is scoped
honestly.

## Measured rooflines (this host: 2-core Xeon, AVX2+VNNI)

### Memory bandwidth (`svgterm bench`, best of 5)

| bytes | read | write | copy |
| --- | --- | --- | --- |
| 64 KiB | 21.58 GB/s | 60.07 GB/s | 47.01 GB/s |
| 1 MiB | 21.47 | 58.29 | 28.81 |
| 8 MiB | 16.26 | 22.88 | 14.29 |
| 64 MiB | 16.49 | 27.73 | 14.32 |
| 256 MiB | 14.66 | 12.45 | 13.43 |

### Decode ceiling (full lm_head read, Q8, this host)

| ctx | GB/token | ceiling |
| --- | --- | --- |
| 4k | 0.700 | ≈ 20.9 tok/s |
| 8k | 0.826 | ≈ 17.8 tok/s |
| 11k | 0.912 | ≈ 16.1 tok/s |

With Q4: 29.6 / 23.6 / 20.7 tok/s. With OPT-M1 (lm_head row-gather over
the allowed SVG tokens) the 165 MB head read collapses to the selected
rows. These are single-read-stream upper bounds `[ESTIMATE]`, not
predictions.

### Vision tower (DeepEncoder FLOPs)

512² → 424 GFLOP; 1024² → 1,915; 2048² → 11,448. At ~20 GFLOP/s
effective on this host: ~21 s @512, ~95 s @1024. **The vision tower is
the latency bottleneck** — OPT-F4 preview and the on-disk feature cache
are mandatory, and on 2-core hosts the neural generator is a
progressive-canvas path, never a 60 fps raster path.

### KV cache

MHA, 12 layers × 10 heads × 128 dims × 2 (K+V) = **30,720 B per token**
at int8. At ctx 11k a decode step reads ≈338 MB — int8 KV and
flash-style split attention are requirements, not options.

## What the trait already provides

```rust
pub trait Engine: std::fmt::Debug {
    fn name(&self) -> &'static str;
    fn describe(&self) -> String;          // honest capability text
    fn generate(&self, prompt: &Prompt) -> Result<Session>;
}
```

`ProceduralEngine` implements it today (deterministic, 5 templates). A
neural engine must:

1. Be deterministic for a given prompt (pin decoding; document residual
   nondeterminism).
2. Return a `Session` — terminal events, not raw SVG — so the player
   stays the single rendering path (fusion rule: generation composes
   with playback, themes and the diff tracker).
3. Enforce the same safety limits (`MAX_EVENTS`, grid caps) and the
   dialect (see below).

## Architecture (when someone builds it)

```
prompt ──► tokenizer ──► int8-quantized DeepSeek-V2-style decoder
                            │  blocked GEMM via svgterm-kernel dispatch
                            │  (scalar references exist; AVX2/VNNI next)
                            │  int8 KV cache, flash-style split
                            ▼
                     sampled token stream
                            │
                            ▼
             grammar-constrained decoding (svgterm-grammar)
             — byte-level automaton + token masks (Phase 3 emitter)
                            ▼
                        Session ──► svgterm-player ──► SVG
```

Key decisions already made:

- **Constrained decoding against `svgterm-grammar`** — the model
  proposes tokens; the grammar's automaton masks them. Invalid output is
  impossible by construction, which is how the safety rules scale to
  model output.
- **Scene assembly through `svgterm-arena`** (OPT-F6) — patch ops, never
  string concatenation; XML exists only on export.
- **Quantization:** int8 blocked GEMM (Q8_0-style), Q4 for embedding and
  large MLP layers. Resident memory target ≤ 400 MB for a 0.1–0.3B
  active-parameter decoder; the audited Unlimited-SVG model at 3.34B
  total / 409M active needs Q4 + mmap and is a batch/offline path on
  CPU, not realtime.
- **Runtime:** pure Rust kernels behind `svgterm-kernel`'s dispatch
  table (no external BLAS); optional `ort` integration behind the `ai`
  feature if an ONNX path is wanted.
- **Weights:** never bundled; explicit user-supplied download with
  pinned sha256 (same policy as `golden/manifest.tsv`).

## Checklist

- [x] `Engine` trait + registry (`engine_by_name`)
- [x] Procedural engine (deterministic, 5 templates)
- [x] `ai` feature stub that refuses to generate
- [x] Verified architecture + rooflines (SPEC.md §1, §6; this file)
- [x] Scalar kernel references + dispatch scaffold (svgterm-kernel)
- [x] Dialect tables + validator (svgterm-grammar)
- [x] Arena scene graph with patch ops (svgterm-arena)
- [ ] AVX2/VNNI int8 GEMM kernels
- [ ] KV cache (paged, int8)
- [ ] Grammar automaton + token-mask compiler (Phase 3)
- [ ] Constrained decoding loop
- [ ] Weight download/pinning flow
- [ ] Neural benchmarks (honest ones, once the above exist)

If you implement parts of this list, update this checklist and
docs/PHASES.md in the same pull request.
