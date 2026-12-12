# Benchmarks

All numbers below are **real measurements** produced by committed
scripts on the reference environment. They are indicative, not a
promise: run the scripts on your own machine.

## Reference environment

- CPU: 2-core Intel Xeon (containerized sandbox VM), AVX2 + AVX-VNNI +
  AVX512-VNNI + F16C, 4.1 GiB RAM
- rustc 1.100.1, release profile (thin LTO, codegen-units=1)
- Date: 2026-12-12

## Session pipeline (`scripts/bench.sh`, best of 3)

| Scenario | Events | Output size | Elements | Time (best of 3) |
| --- | --- | --- | --- | --- |
| `render examples/demo.cast` | 9 | 3,174 B | 12 | 1 ms |
| `render benches/rust-build.cast` | 30 | 8,163 B | 28 | 1 ms |
| `render benches/http-server.cast` | 45 | 11,982 B | 41 | 1 ms |
| `render benches/sysmon.cast` | 84 | 47,985 B | 175 | 2 ms |
| `render benches/sysmon.cast --merge-window 0` | 84 | 73,048 B | 257 | 2 ms |
| `gen rust-build` + render | 30 | 8,163 B | 28 | 1 ms |
| `gen matrix` + render (stress) | 1,680 | 393 KB | 1,720 | 18 ms |

## The merge-window effect (fusion optimization)

`benches/sysmon.cast` is a full-screen system monitor that repaints every
~200 ms, with the clear and the repaint in separate output events — the
pattern real htop/vim recordings produce. The reappearance merge window
(default 120 ms) collapses each redraw cycle into single elements:

| | Size | Elements |
| --- | --- | --- |
| merge window ON (default) | 47,985 B | 175 |
| merge window OFF (`--merge-window 0`) | 73,048 B | 257 |
| **reduction** | **34.3%** | **32%** |

Render *time* is unaffected (~2 ms either way): the optimization trades a
few microseconds of bookkeeping for a third of the bytes.

## Methodology notes (honesty)

- `scripts/bench.sh` is committed; every number above can be regenerated
  with `./scripts/bench.sh` after `cargo build --release`.
- Bench inputs (`benches/*.cast`) are committed and generated
  deterministically by `svgterm gen <template> --seed <n> --format cast`.
- Wall-clock includes process start; the figures are therefore upper
  bounds on library latency.
- No SIMD, no unsafe code, no rayon in the session pipeline:
  single-threaded, safe Rust.
- Phase 0 measurements (memory bandwidth, encoder FLOPs, decode
  rooflines) live in root [SPEC.md §6](../SPEC.md) and
  [docs/CPU_INFERENCE.md](CPU_INFERENCE.md); they are produced by
  `svgterm bench --report` + `oracle/budget.py`.
- If you benchmark on other hardware, append your environment here in a
  pull request rather than editing existing rows.
