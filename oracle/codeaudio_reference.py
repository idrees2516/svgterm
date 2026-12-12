#!/usr/bin/env python3
"""Reference port of the Qwen-SVG CodeAudio decoder (urn:audio-mdct).

Ported line-for-line from the reference JavaScript shipped inside the Qwen-SVG
sample SVGs (upstream/qwen-svg-samples/*.decoder0.js), including:

  * profile validation  mdct-r{16000|24000}-h{hop}-q9-legacybg, hop in
    {128,192,256,384,512,576,768,1024,1152,1536}
  * frame addressing: 'at' must land exactly on the hop grid (big-int check)
  * main layer: <g> segments (at % 16 == 0), gainDb in [-200,60];
    <cosine> rows t in [start, start+16), strictly increasing, gain in [-200,60];
    bins runs 'idx:q,q,...' with <=16 values, span capped by
    [hop/16, hop/4, hop/2, hop], q in [-9,9]
  * decode: a = sgn(q) * 10**(g/20) * (|q|/9)**2        (paper Eq. 3)
  * background: 11 bands, Hz edges [0,150,300,500,800,1200,1800,2500,3500,
    4700,6200, rate/2] -> bin ceil(hz*2*hop/rate - 0.5) clamped to [0, hop];
    knots 'time:dB' (dB in [-120,10]), first at frame 0, last at frameCount-1;
    piecewise-linear in dB; amplitude 0 when dB <= -100 else
    noiseGain * 10**(dB/20) * sqrt(3)
  * noise RNG: xorshift32, seed 73421, consumed ONLY for bins whose main
    coefficient is zero, band-major then bin-ascending order;
    value = (seed >>> 0)/2**31 - 1
  * windowed cosine basis: w[j] = sin(pi*(j+0.5)/(2*hop));
    psi[k][j] = w[j] * cos(pi*(k+0.5)/hop * (j + 0.5 + hop/2))
    (computed with the same three-term Chebyshev recurrence as the JS)
  * overlap-add in float32 with the same per-element rounding as
    Math.fround, contributions applied k-ascending
  * trim one leading hop; peak limiting at 0.99 with per-element f32 rounding

Everything is float64 except the mix buffer and final samples, which are
float32 to mirror the reference exactly.
"""
import math
import re
import xml.etree.ElementTree as ET

import numpy as np

AUDIO_NS = "urn:audio-mdct"
SVG_NS = "http://www.w3.org/2000/svg"
HOPS = {128, 192, 256, 384, 512, 576, 768, 1024, 1152, 1536}
BAND_HZ = [0, 150, 300, 500, 800, 1200, 1800, 2500, 3500, 4700, 6200]


class AudioSVGError(ValueError):
    pass


def _int(value, lo, hi):
    if value is None or not re.match(r"^-?(?:0|[1-9]\d*)$", str(value)):
        raise AudioSVGError(f"bad integer {value!r}")
    n = int(value)
    if not (lo <= n <= hi):
        raise AudioSVGError(f"integer out of range: {n}")
    return n


def _frame(value, rate, hop, frame_count):
    if not re.match(r"^(?:0|[1-9]\d*)(?:\.\d{1,7})?s$", value or ""):
        raise AudioSVGError(f"bad timestamp {value!r}")
    whole, _, frac = value[:-1].partition(".")
    divisor = 10 ** len(frac)
    numerator = (int(whole) * divisor + int(frac or 0)) * rate
    step = divisor * hop
    result, rem = divmod(numerator, step)
    if rem or result >= frame_count:
        raise AudioSVGError(f"timestamp {value!r} outside hop grid")
    return result


def _band_edges(rate, hop):
    hz_list = BAND_HZ + [rate / 2]
    return [max(0, min(hop, math.ceil(hz * 2 * hop / rate - 0.5))) for hz in hz_list]


def extract_audio_input(svg_text):
    """Mirror how each reference decoder variant builds the synthesizeAudio()
    input from the outer SVG document:
      * doraemon variant: textContent of <metadata id="av-export-audio"> (CDATA text)
      * shinchan variant: '<svg xmlns=...>' + XMLSerializer(first <g> child) + '</svg>'
    """
    root = ET.fromstring(svg_text)
    if root.tag != f"{{{SVG_NS}}}svg":
        raise AudioSVGError("root is not an SVG")
    for el in root.iter():
        if el.get("id") == "av-export-audio" and el.tag == f"{{{SVG_NS}}}metadata":
            if el.text:
                return el.text
    for child in root:
        if child.tag == f"{{{SVG_NS}}}g":
            return ('<svg xmlns="http://www.w3.org/2000/svg">'
                    + ET.tostring(child, encoding="unicode") + "</svg>")
    raise AudioSVGError("no audio input found in document")


def parse_audio_svg(svg_text):
    try:
        root = ET.fromstring(svg_text)
    except ET.ParseError as e:
        raise AudioSVGError(f"malformed SVG: {e}")
    if root.tag != f"{{{SVG_NS}}}svg":
        raise AudioSVGError("root is not an SVG")
    tracks = [e for e in root.iter() if e.tag == f"{{{AUDIO_NS}}}audio"]
    if len(tracks) != 1:
        raise AudioSVGError("expected exactly one audio track")
    track = tracks[0]
    rate = _int(track.get("rate"), 16000, 24000)
    length = _int(track.get("samples"), 1, 1_440_000)
    seconds = track.get("duration") or ""
    profile = track.get("profile") or ""
    m = re.match(r"^mdct-r(?:16000|24000)-h(\d+)-q9-legacybg$", profile)
    hop = int(m.group(1)) if m and m.group(1).isdigit() else None
    if hop is None or hop not in HOPS:
        raise AudioSVGError(f"unsupported hop {hop!r}")
    try:
        noise_gain = float(track.get("noiseGain"))
    except (TypeError, ValueError):
        raise AudioSVGError("bad noiseGain")
    peak = track.get("peak")
    try:
        peak_limit = float(peak)
    except (TypeError, ValueError):
        raise AudioSVGError("bad peak")
    if rate not in (16000, 24000) or not profile.startswith(f"mdct-r{rate}-"):
        raise AudioSVGError("profile/rate mismatch")
    if not re.match(r"^(?:0|[1-9]\d*)(?:\.\d+)?s$", seconds):
        raise AudioSVGError("bad duration")
    if abs(float(seconds[:-1]) * rate - length) > 0.002:   # JS parseFloat("4.4s") == 4.4
        raise AudioSVGError("duration/samples mismatch")
    if not (0 <= noise_gain <= 2) or peak_limit not in (0.0, 0.99):
        raise AudioSVGError("bad noiseGain/peak")

    frame_count = math.ceil(length / hop) + 1
    bins = [0] * (frame_count * hop)          # int32 semantics
    gains = [0] * frame_count

    kids = [e for e in track if isinstance(e.tag, str)]
    if len(kids) != 2:
        raise AudioSVGError("audio must have exactly two layers")
    main, background = kids
    if main.get("id") != "mdct-main" or main.tag != f"{{{AUDIO_NS}}}g":
        raise AudioSVGError("missing mdct-main layer")
    if background.get("id") != "stochastic-background" or background.tag != f"{{{AUDIO_NS}}}g":
        raise AudioSVGError("missing stochastic-background layer")

    bin_edges = [hop // 16, hop // 4, hop // 2, hop]
    prior_start = -1
    prior_frame = -1
    for segment in main:
        if segment.tag != f"{{{AUDIO_NS}}}g":
            raise AudioSVGError("bad main segment")
        start = _frame(segment.get("at"), rate, hop, frame_count)
        base = _int(segment.get("gainDb"), -200, 60)
        if start % 16 or start <= prior_start:
            raise AudioSVGError("bad segment start")
        prior_start = start
        for row in segment:
            if row.tag != f"{{{AUDIO_NS}}}cosine":
                raise AudioSVGError("bad cosine row")
            t = _frame(row.get("at"), rate, hop, frame_count)
            off = _int(row.get("gainOffsetDb"), -260, 260)
            gain = base + off
            if not (start <= t < start + 16) or t <= prior_frame:
                raise AudioSVGError("bad cosine frame")
            if not (-200 <= gain <= 60):
                raise AudioSVGError("bad gain")
            prior_frame = t
            gains[t] = gain
            next_bin = 0
            for chunk in (row.get("bins") or "").split(" "):
                if not re.match(r"^\d+:-?\d+(?:,-?\d+)*$", chunk):
                    raise AudioSVGError(f"bad bin run {chunk!r}")
                idx_s, _, enc = chunk.partition(":")
                first = _int(idx_s, next_bin, hop - 1)
                values = enc.split(",")
                next_bin = first + len(values)
                cap = next((e for e in bin_edges if e > first), None)
                if len(values) > 16 or (cap is not None and next_bin > cap):
                    raise AudioSVGError("bin span too long")
                for off_i, v in enumerate(values):
                    bins[t * hop + first + off_i] = _int(v, -9, 9)

    edges = _band_edges(rate, hop)
    bands = [e for e in background if isinstance(e.tag, str)]
    if len(bands) != len(edges) - 1:
        raise AudioSVGError("band count mismatch")
    noise = []
    for i, band in enumerate(bands):
        if band.tag != f"{{{AUDIO_NS}}}band":
            raise AudioSVGError("bad band")
        if _int(band.get("lo"), 0, hop) != edges[i] or _int(band.get("hi"), 0, hop) != edges[i + 1]:
            raise AudioSVGError("band edges mismatch")
        knots = []
        for pair in (band.get("knots") or "").split(" "):
            at, _, gain_s = pair.partition(":")
            if not gain_s:
                raise AudioSVGError("bad knot")
            knots.append((_frame(at, rate, hop, frame_count), _int(gain_s, -120, 10)))
        if knots[0][0] != 0 or knots[-1][0] != frame_count - 1:
            raise AudioSVGError("knots do not span the track")
        if any(knots[i][0] <= knots[i - 1][0] for i in range(1, len(knots))):
            raise AudioSVGError("knots not strictly increasing")
        table = [0.0] * frame_count
        k = 0
        for t in range(frame_count):
            while k < len(knots) - 2 and t > knots[k + 1][0]:
                k += 1
            (start_t, low) = knots[k]
            (end_t, high) = knots[k + 1]
            table[t] = low + (high - low) * (t - start_t) / (end_t - start_t)
        noise.append(table)

    return {
        "rate": rate, "length": length, "hop": hop, "frame_count": frame_count,
        "bins": bins, "gains": gains, "edges": edges, "noise": noise,
        "noise_gain": noise_gain, "peak_limit": peak_limit,
    }


def synthesize(svg_text):
    p = parse_audio_svg(svg_text)
    rate, length, hop = p["rate"], p["length"], p["hop"]
    frame_count = p["frame_count"]
    bins, gains, edges = p["bins"], p["gains"], p["edges"]
    noise, noise_gain, peak_limit = p["noise"], p["noise_gain"], p["peak_limit"]

    width = 2 * hop
    window = [math.sin(math.pi * (j + 0.5) / width) for j in range(width)]
    bases = []
    for k in range(hop):
        omega = math.pi * (k + 0.5) / hop
        step = 2 * math.cos(omega)
        current = math.cos(omega * (0.5 + hop / 2))
        nxt = math.cos(omega * (1.5 + hop / 2))
        row = [0.0] * width
        for j in range(width):
            row[j] = current * window[j]
            later = step * nxt - current
            current = nxt
            nxt = later
        bases.append(row)
    bases_np = [np.asarray(r, dtype=np.float64) for r in bases]

    mix = np.zeros(length + 3 * hop, dtype=np.float32)   # float32 mix, like the JS
    amplitudes = np.zeros(hop, dtype=np.float64)
    seed = 73421

    def xorshift(s):
        s ^= (s << 13) & 0xFFFFFFFF
        s &= 0xFFFFFFFF
        s ^= s >> 17
        s ^= (s << 5) & 0xFFFFFFFF
        return s & 0xFFFFFFFF

    for t in range(frame_count):
        offset = t * hop
        scale = math.pow(10, gains[t] / 20)
        qv = np.asarray(bins[offset:offset + hop], dtype=np.int64)
        # a = sgn(q) * 10^(g/20) * (|q|/9)^2  -- JS Math.sign semantics; q==0 -> 0
        amplitudes[:] = np.sign(qv) * scale * (np.abs(qv) / 9.0) ** 2
        for b in range(len(noise)):
            gain_db = noise[b][t]
            amplitude = 0.0 if gain_db <= -100 else noise_gain * math.pow(10, gain_db / 20) * math.sqrt(3)
            lo, hi = edges[b], edges[b + 1]
            for k in range(lo, hi):
                if bins[offset + k]:
                    continue
                seed = xorshift(seed)
                amplitudes[k] = amplitude * (seed / 2147483648 - 1)
        for k in range(hop):
            amp = amplitudes[k]
            if amp == 0.0:
                continue
            view = mix[offset:offset + width]      # numpy basic slice: a view
            # per-element f32 rounding of (f32 + f64), applied k-ascending --
            # matches Math.fround(mix[..] + amp * basis[j])
            view[:] = (view.astype(np.float64) + amp * bases_np[k]).astype(np.float32)
    samples = mix[hop:hop + length].copy()
    peak = float(np.abs(samples).max())
    if not math.isfinite(peak):
        raise AudioSVGError("non-finite synthesis")
    if peak_limit and peak > peak_limit:
        samples = (samples.astype(np.float64) * (peak_limit / peak)).astype(np.float32)
    return samples, rate, length / rate


def _f32(x):
    """Round a float64 to float32 exactly like Math.fround."""
    import struct
    return struct.unpack("<f", struct.pack("<f", x))[0]


if __name__ == "__main__":
    import sys
    text = open(sys.argv[1], encoding="utf-8").read()
    samples, rate, dur = synthesize(extract_audio_input(text))
    print(f"{len(samples)} samples @ {rate} Hz, {dur:.6f}s, "
          f"peak={max(abs(s) for s in samples):.6f}")
