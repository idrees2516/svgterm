#!/usr/bin/env python3
"""Phase-0 golden generator for CodeAudio (part A / section 4.4).

For each Qwen-SVG sample that carries an <audio> track:
  1. run the REAL reference JS under Node+linkedom  -> golden/codeaudio/<n>.f32
  2. run the Python port (oracle/codeaudio_reference.py)
  3. cross-validate (max abs diff must be < 1e-9; bit-exactness is not
     expected across JS engines/libm, and is not required)
  4. run each twice; both engines must be self-deterministic

Produces golden/codeaudio/<name>.f32 (+ .json with sha256 and diff stats).
"""
import hashlib
import json
import os
import subprocess
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, ".."))
GOLD = os.path.join(ROOT, "golden", "codeaudio")
SAMPLES = os.path.abspath(os.path.join(ROOT, "..", "upstream", "qwen-svg-samples"))

sys.path.insert(0, HERE)
import codeaudio_reference as car  # noqa: E402


def sha(b):
    return hashlib.sha256(b).hexdigest()


def run_js(svg, js, prefix):
    out = subprocess.run(
        ["node", os.path.join(HERE, "js_harness.js"), svg, js, prefix],
        capture_output=True, text=True, timeout=120,
        env={**os.environ, "LINKEDOM_PATH": HERE})
    if out.returncode != 0:
        raise RuntimeError(f"js harness failed: {out.stderr[-800:]}")
    return prefix


def read_f32(p):
    return np.fromfile(p, dtype=np.float32)


def main():
    os.makedirs(GOLD, exist_ok=True)
    jobs = [
        ("qwen-h512-doreamon", "01doreameng.svg", "01doreameng.decoder0.js"),
        ("qwen-h1024-shinchan", "shinchan.svg", "shinchan.decoder0.js"),
    ]
    report = {}
    for name, svg, js in jobs:
        svg_p = os.path.join(SAMPLES, svg)
        js_p = os.path.join(SAMPLES, js)
        js_out = os.path.join(GOLD, f"{name}.js.tmp")
        py_out = os.path.join(GOLD, f"{name}.py.tmp")
        run_js(svg_p, js_p, js_out)
        samples, rate, dur = car.synthesize(car.extract_audio_input(open(svg_p, encoding="utf-8").read()))
        py = np.asarray(samples, dtype=np.float32)
        py.tofile(py_out + ".f32")

        # determinism: second JS run + second Python run
        run_js(svg_p, js_p, js_out + "2")
        s2, _, _ = car.synthesize(car.extract_audio_input(open(svg_p, encoding="utf-8").read()))
        py2 = np.asarray(s2, dtype=np.float32)

        js_a = read_f32(js_out + ".f32")
        js_b = read_f32(js_out + "2.f32")
        js_det = np.array_equal(js_a, js_b)
        py_det = np.array_equal(py, py2)
        diff = np.abs(js_a.astype(np.float64) - py.astype(np.float64))
        max_diff = float(diff.max())
        exact = int((js_a == py).sum())
        assert js_a.shape == py.shape, (js_a.shape, py.shape)

        final = os.path.join(GOLD, f"{name}.f32")
        js_a.tofile(final)
        report[name] = {
            "source_svg": svg,
            "reference": "Qwen-SVG sample decoder JS under node+linkedom",
            "samples": int(js_a.size), "rate": rate, "duration": dur,
            "sha256_f32": sha(open(final, "rb").read()),
            "sha256_python_port": sha(open(py_out + ".f32", "rb").read()),
            "js_deterministic": js_det, "python_deterministic": py_det,
            "py_vs_js_max_abs_diff": max_diff,
            "py_vs_js_bitexact_samples": exact,
            "py_vs_js_bitexact_ratio": exact / js_a.size,
        }
        for tmp in (js_out + ".f32", js_out + "2.f32", py_out + ".f32"):
            os.remove(tmp)
        print(f"{name}: {js_a.size} samples @ {rate}Hz | js_det={js_det} py_det={py_det} "
              f"| py-vs-js max|diff|={max_diff:.3e} bitexact={exact}/{js_a.size}")

    with open(os.path.join(GOLD, "codeaudio.json"), "w") as f:
        json.dump(report, f, indent=1)
    bad = [k for k, v in report.items()
           if not (v["js_deterministic"] and v["python_deterministic"]
                   and v["py_vs_js_max_abs_diff"] < 1e-9)]
    print("codeaudio gate:", "PASS" if not bad else f"FAIL {bad}")


if __name__ == "__main__":
    main()
