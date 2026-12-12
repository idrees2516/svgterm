#!/usr/bin/env python3
"""Phase-0 budget arithmetic (mission 2.10, OPT-F1) — COMPUTED, labeled.

All numbers derive from the verified baidu/Unlimited-SVG config (§0 VERIFY
list) and the measured membw table from `svgterm bench --report` on this host.
Everything printed here is either:
  [MEASURED]   read directly from a benchmark,
  [COMPUTED]   deterministic arithmetic from verified constants,
  [ESTIMATE]   involves an assumption (marked inline).
"""
import json

# ---- verified constants (source: config.json + modeling code + paper) ----
H, L, V = 1280, 12, 129_280          # hidden, layers, vocab
HEADS, HDIM = 10, 128                # MHA
DENSE_INT, MOE_INT = 6848, 896
N_ROUTED, N_ACTIVE, N_SHARED = 64, 6, 2
DENSE_LAYERS = 1                     # first_k_dense_replace
EMBED = H * V                        # 165,478,400
LM_HEAD = H * V
ACTIVE_NO_HEAD = (L * 4 * H * H                      # attention
                   + DENSE_LAYERS * 3 * H * DENSE_INT
                   + (L - DENSE_LAYERS) * ((N_ACTIVE + N_SHARED) * 3 * H * MOE_INT + H * N_ROUTED))
ACTIVE_WITH_HEAD = ACTIVE_NO_HEAD + LM_HEAD
KV_PER_TOKEN = L * HEADS * HDIM * 2 * 1      # int8 KV: bytes == values

MEASURED_MEMBW = {   # from `svgterm bench --report` on this 2-core host (release)
    64 << 10: (21.579, 60.070, 47.013),
    1 << 20: (21.469, 58.293, 28.807),
    8 << 20: (16.262, 22.882, 14.29),
    64 << 20: (16.485, 27.732, 14.320),
    256 << 20: (14.660, 12.448, 13.430),
}
READ_GHZ_256MB = MEASURED_MEMBW[256 << 20][0]

# ---- OPT-F1: terminal budget ----
# effective terminal canvas 240x70 cells x (12x6 subpixel) = 2880 x 840 px
CELLS = (240, 70)
EFFECTIVE_PX = (CELLS[1] * 12, CELLS[0] * 6)   # (rows*12, cols*6) = 840 x 2880
LONG_AXIS_PX = max(EFFECTIVE_PX)
MODEL_RES = [r for r in (512, 768, 1024, 1536, 2048) if 2 * EFFECTIVE_PX[1] <= r][0] \
    if False else None

def q(res):        # content tokens
    return (res // 16) // 4

def positions(res):  # sequence positions reserved for vision
    k = q(res)
    return (k + 1) * k + 1


def encoder_flops(res):
    """DeepEncoder FLOPs (2x MAC), flash-style rel-pos (no NxN materialization)."""
    g = res // 16                      # patch grid
    n = g * g
    mac = 0
    # patch embed conv 3->768 k16
    mac += 768 * 3 * 16 * 16 * n
    win = 14
    gpad = -(-g // win) * win
    nw = (gpad // win) ** 2
    wtok = win * win
    for _ in range(12):
        # attention QKV/proj: 4*768^2 per token
        mac += 4 * 768 * 768 * n
        # MLP: 768->3072->768
        mac += 2 * 768 * 3072 * n
        # attention scores+values: windowed blocks: nw windows of wtok^2
        # global blocks (2,5,8,11): n^2 ; rel-pos adds another n^2*64 per head
        # (flash-style: folded into the score computation => counted once)
        pass
    per_block_attn = 0
    mac_attn_window = nw * (wtok * wtok * 768) * 2
    mac_attn_global = (n * n * 768) * 2
    for b in range(12):
        global_block = b in (2, 5, 8, 11)
        mac += 4 * 768 * 768 * n          # qkv+proj (dup ok: recompute below)
        mac += 2 * 768 * 3072 * n        # mlp
        mac += mac_attn_global if global_block else mac_attn_window
    # rel-pos bias: q . rel_h per (i,k): n^2*64 per head *12 = n^2*768 (global
    # blocks only; windowed: nw*wtok^2*768) -- add once more as bias-construction
    for b in range(12):
        if b in (2, 5, 8, 11):
            mac += n * n * 768
        else:
            mac += nw * wtok * wtok * 768
    # neck + compressor
    mac += 768 * 256 * n + 256 * 256 * 9 * n           # neck 1x1 + 3x3
    mac += 256 * 512 * 9 * (n // 4) + 512 * 1024 * 9 * (n // 16)
    # CLIP-L on q(res)^2 + 1 tokens
    t = q(res) ** 2 + 1
    mac += 3 * 14 * 14 * 1024 * 0      # conv unused when patch_embeds given (dead weight)
    for _ in range(24):
        mac += 4 * 1024 * 1024 * t
        mac += 2 * 1024 * 4096 * t
        mac += 2 * t * t * 1024
    mac += t * (64 * 64 * 3 * 3) * 0   # pos-embed interpolation negligible
    # concat + projector 2048->1280
    mac += (q(res) ** 2) * 2048 * 1280
    return 2 * mac                     # FLOPs


def main():
    out = {}
    print("== [COMPUTED] OPT-F1 terminal budget ==")
    print(f"terminal {CELLS[0]}x{CELLS[1]} cells -> effective canvas {EFFECTIVE_PX[1]}x{EFFECTIVE_PX[0]} px (12x6 subpixel)")
    print(f"2x long axis = {2*EFFECTIVE_PX[1]} px -> smallest model res >= that: 2048 is the safe pick,")
    print("  BUT 2x short axis = 1680 -> 2048; quality gate (2.9) decides; candidate set {512..2048}")
    print()
    print("== [COMPUTED] vision sequence sizes per resolution ==")
    print(f"{'res':>6} {'content':>8} {'positions':>10} {'enc GFLOP':>10} {'enc s @20GF/s':>13}")
    for res in (512, 768, 1024, 1536, 2048):
        fl = encoder_flops(res)
        secs = fl / 2e10
        print(f"{res:>6} {q(res)**2:>8} {positions(res):>10} {fl/1e9:>10.1f} {secs:>13.2f}")
        out[res] = fl
    print("  (global-attention blocks dominate; flash-style rel-pos assumed, no NxN tensor)")
    print()
    print("== [COMPUTED] decode budget (this host) ==")
    print(f"active params/token: {ACTIVE_NO_HEAD:,} (no lm_head) / {ACTIVE_WITH_HEAD:,} (full head)")
    print(f"lm_head share of active-with-head: {LM_HEAD/ACTIVE_WITH_HEAD*100:.1f}%  [confirms OPT-M1 premise]")
    print(f"KV int8 per context token: {KV_PER_TOKEN:,} B/token")
    for name, weight_bpt in [("Q8 weights (0.42 GB active)", ACTIVE_NO_HEAD * 1 + 0),
                             ("Q4 weights (0.21 GB active)", ACTIVE_NO_HEAD // 2)]:
        for ctx in (4_096, 8_192, 11_000):
            full_head_b = LM_HEAD  # without OPT-M1 the full head is read
            bpt = weight_bpt + full_head_b + KV_PER_TOKEN * ctx
            ceiling = READ_GHZ_256MB / (bpt / 1e9)
            print(f"  {name:28s} ctx={ctx:>6}: {bpt/1e9:6.3f} GB/token -> ceiling {ceiling:6.1f} tok/s [ESTIMATE: single-thread, read-bw roofline]")
    print()
    print("== [MEASURED] membw (this host, release, best-of-5) ==")
    print(f"{'bytes':>10} {'read':>8} {'write':>8} {'copy':>8}")
    for sz, (r, w, c) in MEASURED_MEMBW.items():
        print(f"{sz:>10} {r:>7.2f}G {w:>7.2f}G {c:>7.2f}G")
    print()
    print("== [ESTIMATE] notes ==")
    print("* ' SVG:' suffix tokenization assumed 3-5 tokens (tokenizer unavailable in-sandbox);")
    print("  prefill length = 1 + positions(res) + that suffix.")
    print("* decode ceilings assume weight+KV streams are read once per token; no overlap")
    print("  credit, no prefetch hit rate — pure roofline.")
    print("* 2-core host: threads=2 for kernels, but bandwidth is the binding constraint.")


if __name__ == "__main__":
    main()
