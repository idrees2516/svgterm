#!/usr/bin/env bash
# Reproducible micro-benchmarks. Run from the repository root after
# `cargo build --release`. Numbers are indicative, not marketing: they
# depend on the machine (see docs/BENCHMARKS.md for reference results).
set -euo pipefail
BIN=${BIN:-target/release/svgterm}
cd "$(dirname "$0")/.."

best_of_3_ms() {
    local best=999999
    for _ in 1 2 3; do
        local s e
        s=$(date +%s%N)
        "$@" > /dev/null
        e=$(date +%s%N)
        local ms=$(( (e - s) / 1000000 ))
        if (( ms < best )); then best=$ms; fi
    done
    echo "$best"
}

echo "== svgterm micro-benchmarks (best of 3, ms) =="

ms=$(best_of_3_ms "$BIN" render examples/demo.cast --stdout)
echo "render examples/demo.cast (9 events):        ${ms} ms"

ms=$(best_of_3_ms "$BIN" render benches/rust-build.cast --stdout)
echo "render benches/rust-build.cast (30 events):  ${ms} ms"

ms=$(best_of_3_ms "$BIN" render benches/http-server.cast --stdout)
echo "render benches/http-server.cast (45 events): ${ms} ms"

ms=$(best_of_3_ms "$BIN" render benches/sysmon.cast --stdout)
echo "render benches/sysmon.cast (60 events):      ${ms} ms"

ms=$(best_of_3_ms "$BIN" render benches/sysmon.cast --merge-window 0 --stdout)
echo "render sysmon.cast, merge window OFF:        ${ms} ms"

ms=$(best_of_3_ms "$BIN" gen rust-build --seed 1 --stdout)
echo "gen rust-build + render (svg):               ${ms} ms"

ms=$(best_of_3_ms "$BIN" gen matrix --seed 1 --stdout)
echo "gen matrix + render (stress, 120 frames):    ${ms} ms"

"$BIN" render benches/sysmon.cast --stdout > /tmp/bench_sysmon.svg
"$BIN" render benches/sysmon.cast --merge-window 0 --stdout > /tmp/bench_sysmon_nomerge.svg
with_merge=$(wc -c < /tmp/bench_sysmon.svg)
without=$(wc -c < /tmp/bench_sysmon_nomerge.svg)
echo "sysmon svg size with merge window:    $with_merge bytes"
echo "sysmon svg size without merge window: $without bytes"
