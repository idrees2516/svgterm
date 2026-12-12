//! svgterm-kernel — Phase 0.
//!
//! Every SIMD kernel (Phase 1+) gets a scalar reference in this crate and a
//! golden test against oracle data. All `unsafe` will be confined to one
//! audited module (`simd`, Phase 1); the dispatch table is resolved once at
//! startup, never per call.

pub mod membw;

/// f32 dot product, sequential f32 accumulation (reference semantics that
/// SIMD variants must reproduce bit-for-bit or within documented tolerance).
pub fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
    debug_assert_eq!(a.len(), b.len());
    let mut acc = 0.0f32;
    for i in 0..a.len() {
        acc += a[i] * b[i];
    }
    acc
}

/// Calibration-free RTN quantization in 32-value blocks (§2.1): f32 -> i8
/// with one f32 scale per block (round to nearest, ties away from zero in the
/// dequant direction). Returns (i8 values, per-block scales).
pub fn quantize_i8_rtn_32(x: &[f32]) -> (Vec<i8>, Vec<f32>) {
    debug_assert!(x.len().is_multiple_of(32));
    let blocks = x.len() / 32;
    let mut q = vec![0i8; x.len()];
    let mut s = vec![0f32; blocks];
    for b in 0..blocks {
        let chunk = &x[b * 32..(b + 1) * 32];
        let amax = chunk.iter().fold(0f32, |m, v| m.max(v.abs()));
        let scale = if amax == 0.0 { 1.0 } else { amax / 127.0 };
        s[b] = scale;
        for (i, v) in chunk.iter().enumerate() {
            let n = (v / scale).round();
            q[b * 32 + i] = n.clamp(-127.0, 127.0) as i8;
        }
    }
    (q, s)
}

pub fn dequantize_i8_32(q: &[i8], s: &[f32]) -> Vec<f32> {
    debug_assert_eq!(q.len(), s.len() * 32);
    let mut out = vec![0f32; q.len()];
    for b in 0..s.len() {
        for i in 0..32 {
            out[b * 32 + i] = q[b * 32 + i] as f32 * s[b];
        }
    }
    out
}

/// f32 -> f16 (round to nearest even), bit-level. Mirrors F16C semantics
/// without the instruction; the Phase-1 kernel swaps in vcvtph2ps/vcvtps2ph.
pub fn f32_to_f16_bits(v: f32) -> u16 {
    let x = v.to_bits();
    let sign = ((x >> 16) & 0x8000) as u16;
    let exp = ((x >> 23) & 0xff) as i32;
    let man = x & 0x007f_ffff;
    if exp == 0xff {
        // inf / nan
        let m16 = if man == 0 { 0 } else { 0x0200 };
        return sign | 0x7c00 | m16;
    }
    let e = exp - 127;
    if e >= 16 {
        // overflow -> inf (f16 max exp is 15; 65504 is representable,
        // 65520..65535 round up to inf via the normal-path carry)
        return sign | 0x7c00;
    }
    if e >= -14 {
        // normal f16 (exponent field = e + 15)
        let m = man >> 13;
        let r = (man >> 12) & 1;
        let mut half = (((e + 15) as u32) << 10) | m;
        let sticky = man & 0xfff;
        // round to nearest even with sticky bits
        if r == 1 && (sticky != 0 || (half & 1) == 1) {
            half += 1;
        }
        let half = half as u16;
        // carry into exponent: 0x7bff+1 -> 0x7c00 (inf) — matches hardware
        return sign | half;
    }
    // subnormal f16: e in [-25, -15]. value = 1.f * 2^e with 1.f = full/2^31,
    // and m16 = value * 2^24 = full * 2^(e-7)  =>  shift sh = 7 - e in [22, 32]
    if e < -25 {
        return sign; // |v| < 2^-26 rounds to zero; [2^-25, 2^-24) handled below
    }
    let sh = (7 - e) as u32; // 22..=32
    let full = 0x8000_0000u64 | man as u64; // implicit 1 at bit 31
    let mut sub = (full >> sh) as u32;
    let rem = (full & ((1u64 << sh) - 1)) as u32;
    let halfway = (1u64 << (sh - 1)) as u32;
    if rem > halfway || (rem == halfway && (sub & 1) == 1) {
        sub += 1; // may carry into 0x0400 == 2^-14 (smallest normal) — correct encoding
    }
    sign | sub as u16
}

pub fn f16_bits_to_f32(h: u16) -> f32 {
    let sign = ((h & 0x8000) as u32) << 16;
    let exp = (h >> 10) & 0x1f;
    let man = (h & 0x03ff) as u32;
    let bits = match exp {
        0 => {
            if man == 0 {
                sign // +-0
            } else {
                // subnormal f16: value = man * 2^-24 — exactly representable in
                // f32 (man <= 1023, 10 mantissa bits), so the multiply is exact
                // and bit-deterministic.
                let v = (man as f32) * 2.0f32.powi(-24); // 2^-24, exact
                sign | v.to_bits()
            }
        }
        0x1f => sign | 0x7f80_0000 | (man << 13), // inf / nan
        _ => sign | (((exp as u32) + 112) << 23) | (man << 13),
    };
    f32::from_bits(bits)
}

/// Runtime feature set, queried once at startup (§2.2).
#[derive(Debug, Clone, Copy, Default)]
pub struct Features {
    pub avx2: bool,
    pub avx_vnni: bool,
    pub avx512_vnni: bool,
    pub f16c: bool,
    pub neon_dotprod: bool,
    pub neon_i8mm: bool,
}

pub fn detect_features() -> Features {
    let mut f = Features::default();
    #[cfg(target_arch = "x86_64")]
    {
        f.avx2 = std::arch::is_x86_feature_detected!("avx2");
        f.avx_vnni = std::arch::is_x86_feature_detected!("avxvnni");
        f.avx512_vnni = std::arch::is_x86_feature_detected!("avx512vnni");
        f.f16c = std::arch::is_x86_feature_detected!("f16c");
    }
    #[cfg(target_arch = "aarch64")]
    {
        f.neon_dotprod = std::arch::is_aarch64_feature_detected!("neon");
    }
    f
}

/// The function-pointer table (§2.2). Phase 0: every slot is the scalar
/// reference. Phase 1 fills the slots at startup — never per call.
#[derive(Clone, Copy)]
pub struct Dispatch {
    pub dot_f32: fn(&[f32], &[f32]) -> f32,
}

pub fn resolve_dispatch() -> Dispatch {
    Dispatch { dot_f32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_matches_naive() {
        let a: Vec<f32> = (0..255).map(|i| i as f32 * 0.25 - 31.0).collect();
        let b: Vec<f32> = (0..255).map(|i| (i as f32 * 0.5 - 63.0) * 0.01).collect();
        let want: f32 = a.iter().zip(&b).map(|(x, y)| x * y).sum();
        let d = resolve_dispatch();
        let got = (d.dot_f32)(&a, &b);
        assert!((got - want).abs() < 1e-3, "{got} vs {want}");
    }

    #[test]
    fn quant_rtn_roundtrip() {
        let mut x = Vec::with_capacity(320);
        let mut seed = 12345u64;
        for _ in 0..320 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let v = ((seed >> 33) as i64 as f32) / 1e9;
            x.push(v);
        }
        let (q, s) = quantize_i8_rtn_32(&x);
        let back = dequantize_i8_32(&q, &s);
        // RTN bound: |err| <= amax_block/127/2 + one f32 rounding
        let amax = x.iter().fold(0f32, |m, v| m.max(v.abs()));
        let bound = amax / 127.0 / 2.0 + 1e-12;
        for (o, r) in x.iter().zip(&back) {
            assert!((o - r).abs() <= bound, "{o} -> {r} (bound {bound})");
        }
    }

    #[test]
    fn f16_known_values() {
        // (input f32, expected f16 bits, expected back-conversion or None=inf)
        let cases: &[(f32, u16, Option<f32>)] = &[
            (0.0, 0x0000, Some(0.0)),
            (-0.0, 0x8000, Some(-0.0)),
            (1.0, 0x3c00, Some(1.0)),
            (0.5, 0x3800, Some(0.5)),
            (65504.0, 0x7bff, Some(65504.0)),
            (65520.0, 0x7c00, None), // rounds to inf
            (f32::INFINITY, 0x7c00, None),
            (2.0f32.powi(-24), 0x0001, Some(2.0f32.powi(-24))), // 2^-24
            (2.0f32.powi(-14), 0x0400, Some(2.0f32.powi(-14))), // 2^-14
            (9832.0f32 / 32768.0, 0x34cd, Some(9832.0f32 / 32768.0)), // f16(0.3)
            // RNE boundaries around 0x3c00/0x3c01:
            (1.0 + 2.0f32.powi(-11), 0x3c00, Some(1.0)), // tie -> even (down)
            (1.0 + 2.0f32.powi(-10), 0x3c01, Some(1.0 + 2.0f32.powi(-10))), // representable
            // exactly halfway between 0x3c01 and 0x3c02 -> RNE picks even 0x3c02,
            // so the back-conversion is 0x3c02's value, not the midpoint
            (
                1.0 + 2.0f32.powi(-10) + 2.0f32.powi(-11),
                0x3c02,
                Some(1.0 + 2.0f32.powi(-9)),
            ),
        ];
        for (v, want, back) in cases {
            let got = f32_to_f16_bits(*v);
            assert_eq!(got, *want, "{v}: {got:#06x} != {want:#06x}");
            let r = f16_bits_to_f32(got);
            match back {
                Some(w) => assert!(
                    (r - w).abs() <= 1e-9 * w.abs().max(1e-30),
                    "roundtrip {v} -> {r}"
                ),
                None => assert!(r.is_infinite(), "expected inf for {v}"),
            }
        }
        assert!(f16_bits_to_f32(f32_to_f16_bits(f32::NAN)).is_nan());
    }

    #[test]
    fn features_report() {
        let f = detect_features();
        println!("features: {f:?}");
        assert!(f.avx2, "this host must have AVX2 for the Phase-1 plan");
    }
}
