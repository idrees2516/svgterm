//! Deterministic PCG32 random number generator (no external deps).

/// A small, fast, seedable RNG (PCG-XSH-RR 64/32). Deterministic across
/// platforms, which makes generated sessions reproducible from a seed.
pub(crate) struct Rng {
    state: u64,
    inc: u64,
}

impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        let mut r = Rng {
            state: seed.wrapping_mul(0x853c_49e6_748f_ea9b).max(1),
            inc: (seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1).max(1),
        };
        let _ = r.next_u32(); // warm up
        r
    }

    pub(crate) fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(6364136223846793005).wrapping_add(self.inc);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        xorshifted.rotate_right(rot)
    }

    /// Uniform in `[0, n)` (n > 0), 0 when n == 0.
    pub(crate) fn below(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        ((self.next_u32() as u64 * n as u64) >> 32) as u32
    }

    /// Uniform f64 in `[lo, hi)`.
    pub(crate) fn range_f64(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (self.below(1_000_000) as f64 / 1_000_000.0) * (hi - lo)
    }

    pub(crate) fn pick<'a, T>(&mut self, s: &'a [T]) -> &'a T {
        &s[self.below(s.len() as u32) as usize]
    }

    pub(crate) fn chance(&mut self, pct: u32) -> bool {
        self.below(100) < pct
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_per_seed() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..100 {
            assert_eq!(a.next_u32(), b.next_u32());
        }
    }

    #[test]
    fn seeds_diverge() {
        let mut a = Rng::new(1);
        let mut b = Rng::new(2);
        let da: u32 = (0..10).map(|_| a.next_u32()).fold(0, u32::wrapping_add);
        let db: u32 = (0..10).map(|_| b.next_u32()).fold(0, u32::wrapping_add);
        assert_ne!(da, db);
    }

    #[test]
    fn below_bounds() {
        let mut r = Rng::new(7);
        assert_eq!(r.below(0), 0);
        assert_eq!(r.below(1), 0);
        for _ in 0..1000 {
            assert!(r.below(10) < 10);
        }
    }

    #[test]
    fn range_bounds() {
        let mut r = Rng::new(9);
        for _ in 0..1000 {
            let v = r.range_f64(1.5, 2.5);
            assert!((1.5..2.5).contains(&v));
        }
    }
}
