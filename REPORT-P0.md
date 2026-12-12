# svgterm — Phase 0 exit report (2026-12-12)

Scope of Phase 0 (per mission §8): SPEC.md, oracle, goldens. Everything below
is either measured or explicitly labeled.

## 1. Gates

| gate | result | evidence |
| --- | --- | --- |
| all §0 VERIFY items resolved from source | PASS | SPEC.md §1–3; every number read from config.json / modeling code / safetensors header / reference JS |
| exact param count | PASS | 3,336,106,240 (BF16, 2,710 tensors) via header Range-fetch — matches the mission's figure exactly |
| aniterm weights pinned | PASS | 1,802,952 B, sha256 `708ca378…87544f` (upstream pin) |
| CodeAudio reference decoded from real JS | PASS | node+linkedom executes the sample-embedded decoder; Python port **bit-exact** (190,550 samples, max diff 0.0) |
| glyph oracle determinism | PASS | double-run byte equality (torch threads=1); 12 frames @45×160 + activations + solver patch |
| raster oracle | PASS | cairosvg 2.8.2, 5 samples × {480, 1024}px |
| golden manifest verified by Rust | PASS | `svgterm golden verify` → 89/89 OK (SHA-256, dependency-free impl) |
| workspace `cargo test` | PASS | 19 tests, 10 suites, 0 failures (arena 4, golden 3, grammar 7, kernel 5) |
| usvg model goldens | **NOT RUN IN SANDBOX** | 4.1 GiB RAM < 6.67 GB checkpoint; script ready for a ≥24 GB host |

## 2. Benchmark table (this host)

Intel Xeon, 2 cores, AVX2+AVX-VNNI+AVX512-VNNI+F16C, 4.1 GiB RAM, Rust 1.100.1.

membw (release, best-of-5, `svgterm bench --report`):

| bytes | read GB/s | write GB/s | copy GB/s |
| --- | --- | --- | --- |
| 64 KiB | 21.58 | 60.07 | 47.01 |
| 1 MiB | 21.47 | 58.29 | 28.81 |
| 8 MiB | 16.26 | 22.88 | 14.29 |
| 64 MiB | 16.49 | 27.73 | 14.32 |
| 256 MiB | 14.66 | 12.45 | 13.43 |

Computed budgets (oracle/budget.py): DeepEncoder FLOPs 424 / 1,003 / 1,915 /
5,186 / 11,448 GFLOP at 512/768/1024/1536/2048; decode ceilings (Q8, full
lm_head) 20.9 / 17.8 / 16.1 tok/s at ctx 4k/8k/11k (roofline, not a
prediction). Active params/token 408.6 M (no head) / 574.1 M (full head);
lm_head = 28.8% of active-with-head. KV int8 = 30,720 B/context-token.

## 3. What was cut or unverified

1. **Unlimited-SVG goldens** (activations, token streams, rasters) — cannot run
   in this sandbox; the oracle script, prompt contract, and hook set are ready
   and documented (`oracle/usvg_golden.py`). This is the only open gate.
2. **SVG-term raster parity vs tiny-skia** — reference rasters are cairosvg;
   tiny-skia AA differs; tolerance policy defined in SPEC §7; measured in P4.
3. **SIMD kernels** — by phase plan (P1), not cut: the scalar references,
   dispatch scaffold, quantization, and f16 conversion are in and tested.
4. **`' SVG:'` tokenization** — 3–5 tokens assumed (ESTIMATE); resolved
   exactly on the first host that can load the tokenizer.
5. **License for svgterm code** — TBD (noted in SPEC §9).

## 4. Verified-fact corrections to the mission brief

- Router normalization: `norm_topk_prob=false`, scaling 1.0, scoring softmax,
  topk greedy — routed weights are un-normalized softmax scores (mission asked
  to VERIFY; this is the answer).
- MHA confirmed (not MLA); tie_word_embeddings=false (untied 165 M head);
  rope θ=10000 unscaled over the full 128-dim head.
- The `qk_rope_head_dim: 0` config entries are inert on the MHA path.
- DeepEncoder details: SAM window 14, rel-pos decomposed (sine), global at
  blocks 2/5/8/11, MLP ratio 4 (3072), neck+16× compressor, CLIP-L consumes
  SAM features as patch embeds; per-token [CLIP;SAM]=2048 → linear 1280.
- aniterm: "739-glyph vocabulary" = the `full` tier (Cascadia Mono ≥2404.23);
  tiers 16/76/306/739 exist; v3.2 = 370,430 trainable params.
- Qwen-SVG motion in real artifacts: CSS `@keyframes` incl. `d:path()` morphing
  (SMIL `<animateTransform>` in the paper) — both in dialect.
- CodeAudio: full numeric contract extracted from the reference JS (see SPEC
  §3.1) — including the fround float32 accumulation order and xorshift32 seed.

## 5. Next phase (P1) entry criteria

CPU decoder (Q8) parity on text-only prompts: AVX2/VNNI GEMV/GEMM kernels
behind the existing dispatch table, repacked weights, per-layer goldens from
the P0 oracle (pending the big-machine run for USVG; aniterm/codeaudio goldens
are already available), scalar-reference parity for every kernel, roofline
report vs the membw table above.
