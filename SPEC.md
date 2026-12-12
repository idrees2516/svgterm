# svgterm — SPEC.md

**Phase 0 · 2026-12-12 · status: every upstream fact below was verified against
the actual repositories, configs, weights headers, and reference JS this day.**
Tags used throughout: `[MEASURED]` (from a benchmark run), `[COMPUTED]`
(deterministic arithmetic from verified constants), `[ESTIMATE]` (assumption,
marked inline), `[SRC]` (verified fact with its source).

Mission scope, non-goals, fusion optimizations OPT-F1..F7, and phase gates are
defined in the mission brief; this document records the **verified** substrate
those rest on. Oracle: `oracle/*.py`, data: `golden/` (see `golden/README.md`).

---

## 1. Upstream facts — baidu/Unlimited-SVG (part B)

Repo: `github.com/baidu/Unlimited-SVG` (MIT). Weights: HF `baidu/Unlimited-SVG`,
single `model-00001-of-000001.safetensors`, **6,672,212,480 B** (2 bytes/param).

`[SRC]` Verified via HTTP-Range fetch of the safetensors header (no weights
downloaded): 2,710 tensors, 100.00% BF16, **3,336,106,240 params** — byte-for-byte
the number in the mission brief. Per-module: language model 3,170,627,840 +
lm_head 165,478,400.

### 1.1 Decoder (config.json + modeling_deepseekv2.py)
| item | value | note |
| --- | --- | --- |
| architecture | `DeepseekV2ForCausalLM` (MHA variant) | `use_mla: false`, `"mha_eager": LlamaAttention` |
| hidden / layers / heads | 1280 / 12 / 10 (head dim 128) | plain **MHA**, `num_key_value_heads: 10` |
| dense layers | 1 (`first_k_dense_replace`), dense FFN 6848 | layers 1..11 are MoE |
| MoE | 64 routed / 6 active / 2 shared, expert FFN 896 | shared = dense, added after routed |
| router | `scoring_func=softmax` (f32), `topk_method=greedy` (top-6, unsorted), `norm_topk_prob=false`, `routed_scaling_factor=1.0`, `n_group=1` | routed weights are **un-normalized** softmax scores |
| vocab / embeddings | 129,280; untied (`tie_word_embeddings=false`) | lm_head 1280×129280 = 165,478,400 |
| RoPE | θ=10000, no scaling, per-head over full 128 dims | `qk_rope_head_dim=0` in config is inert on the MHA path |
| ctx | 32,768; bos=0, eos=1 | `<image>` token id = **128815** |
| tokenizer | `PreTrainedTokenizerFast`, no chat template | plain SFT format |

`[COMPUTED]` active params/token: **408,616,960** without lm_head,
**574,095,360** with full head; lm_head = **28.8%** of active-with-head — the
OPT-M1 premise ("~165M, ~30% of 0.5B") is confirmed.

### 1.2 Vision (deepencoder.py + tensor shapes)
`[SRC]` DeepEncoder = SAM ViT-B encoder → CLIP-L → concat → linear projector.
- SAM ViT-B: patch 16, embed 768, depth 12, heads 12, MLP 3072 (mlp_ratio 4),
  `use_rel_pos=true` (decomposed rel-pos, sine-windowed), `window_size=14`,
  global attention at blocks **2, 5, 8, 11**; neck 768→256 (1×1) + 256→256 (3×3)
  + LayerNorm2d; compressor `net_2` 256→512 (3×3 s2), `net_3` 512→1024 (3×3 s2)
  → **16× spatial token reduction**.
- CLIP-L-14-224 consumes SAM's output as patch embeds (`patch_embeds` argument;
  its own conv patch embed is dead weight in the checkpoint): class token +
  interpolated abs-pos, pre-LayerNorm, 24 blocks (16 heads × 64, FFN 4096,
  quick_gelu, biased QKV), no final projection beyond the trunk.
- Each vision token = `[CLIP 1024 ; SAM 1024] = 2048` → `projector` linear
  2048→1280; `image_newline` (1280) appended per row; `view_seperator` (1280)
  after the view.

### 1.3 Inference contract (infer_hf.py / modeling_unlimitedsvg.py)
`[SRC]` preprocessing: `exif_transpose` → alpha composited onto **white** →
`ImageOps.pad` to a **gray (127,127,127) res×res canvas**, bicubic →
`(x−0.5)/0.5` → BF16. Prompt `"<image> SVG:"`; sequence =
`[BOS] + <image>×positions(res) + tokens(" SVG:")` where
`q(res)=ceil(res/16)/4` and `positions(res)=(q+1)·q+1` (content + row
newlines + view separator). Greedy (`temperature=0`), `no_repeat_ngram_size=0`,
`repetition_penalty=1`, `max_new_tokens` up to 30,000 (README); reference
pipeline pins `transformers==4.46.3`.

`[COMPUTED]` positions per resolution: 512→73 (64 content), 768→157 (144),
1024→273 (256), 1536→601 (576), 2048→1057 (1024). At 2048 the decoder prompt is
~1,061 tokens.

### 1.4 Router + KV consequences
`[COMPUTED]` KV per context token (int8, MHA): **30,720 B** (12×10×128×2).
At ctx 11k a decode step reads ≈338 MB of KV — the mission's estimate holds;
int8 KV + flash-style split are mandatory, exactly as §2.5 states.

---

## 2. Upstream facts — aniterm (part A encoder)

`[SRC]` repo `cheese-cakee/aniterm`; weights pinned
`aniterm_v32.safetensors` (1,802,952 B = 1.72 MiB), sha256
`708ca378…87544f` (matches README's "1.72 MiB, 370k params"; measured
`GlyphNetV3 params=370,430 (+buffers=77,892)`).

- Glyph cell: **12×6 sub-pixels**, RGB; `masks [739, 72]` = fractional-alpha
  coverage rasterised from Cascadia Mono (full tier = 739 = 76 hand glyphs
  (64 sextants + 12 quadrants − 4 dups) + 663 mosaic glyphs; tiers blocks 16 /
  sextants 76 / octants 306 / full 739).
- Exact solver (Oklab): per glyph mask m (72 vals) — a=Σm², b=Σm(1−m),
  c=Σ(1−m)², det=ac−b²; per cell: μ (3), centered energy E, s1=Σ_k m·centered
  (3 channels); fg=μ+w_fg·s1 (w_fg=(c+b)/det), bg=μ−(a+b)/det·s1;
  errors=(E−(p/det)·Σ_ch s1²)/p — and **a+2b+c=p exactly** (p=72), which is why
  the errors-only path is a single GEMM `[3·cells]×[72]×[739]`.
- GlyphNetV3 (v3.2): pixel_enc Conv 9→32 (3×3, s3) + SiLU + Conv 32→64 (4×2,
  s(4,2)); cell_proj 70→64 (5 stats + λ); 1× ConvNeXtV2Block(64);
  U-Net: down 64→96 (k2 s2), Flow2x(96→32→3, warps state ±3 cells, conf
  gate), DWConvGRU(96), 4× ConvNeXtV2Block(96), up 96→64 + bilinear;
  1× post block(64); heads: nonlinear reranker (32-dim: rerank_cell/rerank_out,
  cand_h[739,32], w_rel/w_inv/w_prev) over top-32 + prev-glyph candidates;
  keep (bounded ≤6·σ), hold, err_mod(2); colour MLP (70→48→6) predicting
  bounded Oklab deltas (dL ±0.09, d/a/b ±0.055).
- Policy (`NetRenderer`, fast_fallback=false): argmax over cand_logits →
  `refine_colours` for the chosen glyph → `to_uint8`; where `hold>0` the
  previous cells are kept and `age` increments; `next_shown` is re-rendered
  with the quantized (u8) colors — closed-loop.
- Ideal terminal render: `blocks = rint(m·fg + (1−m)·bg)` — the exact model the
  solver optimizes; our Rust cascade must reproduce this formula bit-exactly
  (`golden/glyph/shown_f11.npy`).
`[COMPUTED]` per-cell net cost ≈ 156 kMAC + solver GEMM ≈ 160 kMAC ⇒ ~0.63
MFLOP/cell ⇒ 45×160 grid ≈ 4.5 GFLOP/frame (fp32); the GPU reference does
445/222/53.6 fps at 160×45/288×81/580×163 `[SRC README]`. Our cascade
(§4.2) runs the net only on hard cells, so the CPU budget is a fraction of
this; measured numbers land in Phase 4.

---

## 3. Upstream facts — Qwen-SVG (format only; no weights exist)

`[SRC]` repo ships README + 37 MB tech report (arXiv 2612.15631). Sample
assets fetched from the OSS URLs in the README (5 SVGs + 2 PNGs + 1 MP3).

### 3.1 CodeAudio (urn:audio-mdct) — extracted from the reference JS
- Profile `mdct-r{16000|24000}-h{hop}-q9-legacybg`; hop ∈ {128,192,256,384,
  512,576,768,1024,1152,1536}; rate 16000 or 24000; samples ≤ 1,440,000;
  `|duration·rate − samples| ≤ 0.002`; noiseGain ∈ [0,2]; peak ∈ {0, 0.99}.
- Structure: one `<audio>` with exactly two layers, `<g id="mdct-main">`
  (segments `at` ≡ 0 mod 16 frames, `gainDb` ∈ [−200,60]) containing
  `<cosine at gainOffsetDb bins>` rows (frame ∈ [start, start+16), strictly
  increasing; gain ∈ [−200,60]) and `<g id="stochastic-background">` with 11
  `<band lo hi knots>` (knots: time:dB, dB ∈ [−120,10], first frame 0, last
  frameCount−1, linear in dB).
- Band edges (Hz→bin, `bin=clamp(ceil(hz·2·hop/rate−0.5), 0, hop)`):
  0, 150, 300, 500, 800, 1200, 1800, 2500, 3500, 4700, 6200, rate/2.
- bin runs: `idx:q,q,…`, ≤16 values, nextBin capped by [hop/16, hop/4, hop/2,
  hop]; q ∈ [−9,9]; decode `â = sgn(q)·10^(g/20)·(|q|/9)²` (paper Eq. 3).
- Basis (paper Eq. 2 = reference JS): `ψ_{k}[j] = w[j]·cos(π(k+0.5)/hop·(j+0.5+hop/2))`,
  `w[j]=sin(π(j+0.5)/(2hop))`, computed by the same 3-term Chebyshev recurrence.
- Background: per band dB (0 if ≤−100 else `noiseGain·10^(dB/20)·√3`), fills
  bins with zero main coefficient; RNG xorshift32 (seed 73421, consumed
  band-major, bin-ascending, only for zero bins), value `(seed>>>0)/2³¹−1`.
- Overlap-add in **float32 with per-element `Math.fround` rounding**,
  k-ascending; trim one leading hop; peak-limit scale `0.99/max|s|` (fround).
`[MEASURED]` our Python port is **bit-exact** vs the real reference JS under
Node (both sample profiles; 190,550 samples, max|diff| = 0.0) — the golden for
the Rust §4.4 port is `golden/codeaudio/*.f32`.

### 3.2 Motion (CodeVideo) and the dialect
`[SRC]` The sample corpus uses CSS `@keyframes` inside `<style>`:
`transform: translate/rotate/scaleX`, `opacity`, and **`d:path('…')` morphing**;
timing `linear` and `steps(1,end)`; `animation: name dur timing count fill`,
`transform-origin`, `transform-box: view-box`. The paper also specifies
`<animateTransform>`; both are in the svgterm dialect (§5 patch ops use
animateTransform). Heavy structural usage: 150 `<clipPath>`, 94 `<use>` —
clip-path and use/refs are mandatory in the renderer and the grammar.
Element census across the corpus: path 530, g 162, clipPath 150, use 94,
stop 69, ellipse 23, linearGradient 20, circle 14, rect 5, radialGradient 3,
pattern 2, text 2, plus the CodeAudio namespace. The HTML player UI
(div/span/progress/foreignObject) is **deliberately out of dialect** (the
validator rejects it; the CodeAudio core stays valid).

---

## 4. svgterm dialect (OPT-F7 source of truth, Phase-0 portion)

`svgterm-grammar::ELEMENTS` is the single table (svg + audio namespaces;
global attrs: id/class/style/transform/clip-path/opacity/pointer-events +
`data-*` blanket + `xml:lang`). Caps (§6): elements 20,000; depth 32;
attrs/node 64; path d 8,192; text 4,096; style/metadata 32,768. Rejected:
`<script>` any namespace; DOCTYPE/ENTITY at document level; external refs
(`http(s)://`, `//`, `url(http…`); `filter`; url() without `#`; unsafe CSS
(expression/javascript/@import); audio elements outside `<audio>`.
`[MEASURED]` validator acceptance on the real corpus: lilac/03butterfly/
04spring OK; the two audio samples rejected on foreignObject/HTML UI — by
design. Phase 3 compiles the same table to the byte-level automaton + token
masks, GBNF, and JSON Schema.

## 5. Arena (OPT-F6, Phase-0 portion)

`svgterm-arena`: NodeId(u32), SoA (kind/parent/first_child/last_child/
next_sibling/text/depth + attrs), id index over tree-reachable nodes only
(detached subtrees drop out), patch ops (set/remove; append expands via the
parser), export to XML only at the edges. Caps shared with the grammar.

## 6. Budget arithmetic (§2.10 / OPT-F1) — computed in `oracle/budget.py`

Host (this sandbox, hardware class "8-core x86-64 AVX2" minus six cores):
Intel Xeon, 2 cores, AVX2 + AVX-VNNI + AVX512-VNNI + F16C; 4.1 GiB RAM.
`[MEASURED]` membw (release, best-of-5, `svgterm bench --report`):

| bytes | read | write | copy |
| --- | --- | --- | --- |
| 64 KiB | 21.58 GB/s | 60.07 GB/s | 47.01 GB/s |
| 1 MiB | 21.47 | 58.29 | 28.81 |
| 8 MiB | 16.26 | 22.88 | 14.29 |
| 64 MiB | 16.49 | 27.73 | 14.32 |
| 256 MiB | 14.66 | 12.45 | 13.43 |

`[COMPUTED]` DeepEncoder FLOPs (flash-style rel-pos, no N×N tensors):
512 → 424 GFLOP; 768 → 1,003; 1024 → 1,915; 1536 → 5,186; 2048 → **11,448**.
Global-attention blocks dominate; the mission's "multi-TFLOP at 2048²" is
confirmed. On this host at ~20 GFLOP/s effective, the encoder alone is
~21 s @512 and ~95 s @1024 — **the vision tower is the latency bottleneck**,
exactly as §2.6 states; OPT-F4 preview + the on-disk feature cache are not
optional, and 1024 is the default model input (256 content tokens; 273
positions). Honest consequence: on 2-core hosts the neural generator is a
progressive-canvas path (§9 definition), never a 60 fps raster path.

`[COMPUTED]` decode roofline (full lm_head read, no OPT-M1), Q8, this host:
ctx 4k → 0.700 GB/token → ceiling ≈ 20.9 tok/s; ctx 8k → 0.826 → 17.8;
ctx 11k → 0.912 → 16.1. Q4: 29.6 / 23.6 / 20.7. With OPT-M1 row-gather the
165 MB head read collapses to the allowed rows (tens in numeric states) —
measured in Phase 3. `[ESTIMATE]` ceilings assume single-read streams; treat
as upper bounds, not predictions.

## 7. Golden data and gates (Phase-0 exit)

`golden/manifest.json|tsv` (sha256 per file; verified by
`svgterm golden verify` → 89/89 OK). Gates:
- glyph determinism (double-run, torch threads=1): **PASS**
- codeaudio JS reference + Python port: **PASS, bit-exact (ratio 1.0)**
- raster reference renders (cairosvg 2.8.2, widths 480/1024): **PASS**
  (lilac@1024 is byte-identical to the Qwen team's own render)
- usvg model goldens: **NOT RUN IN SANDBOX** — needs the 6.67 GB BF16
  checkpoint resident (≥24 GB RAM or any BF16 GPU); script ready
  (`oracle/usvg_golden.py`), gate marked NOT_RUN_IN_SANDBOX in the manifest.

## 8. Honesty rules carried forward

Report measured numbers only; label estimates; per-component "realtime"
definitions per §9. On hardware classes where a target is unreachable, name
the bottleneck: on this 2-core class the bottleneck is DeepEncoder FLOPs
(vision) and decode read-bandwidth (lm_head without OPT-M1); the player and
tracer paths remain frame-budget candidates.

## 9. License notes

Upstream: Unlimited-SVG MIT; aniterm MIT (+ Cascadia Mono-derived masks under
SIL OFL 1.1 — the font binary is not redistributed); Qwen-SVG samples fetched
from their OSS links (format consumed only). svgterm itself: license TBD
(proposal: MIT for svgterm code; no upstream weights redistributed).
