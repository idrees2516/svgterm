//! §2.8 membw microbenchmark: achieved read/write/copy bandwidth at several
//! working-set sizes. Roofline check: report achieved GB/s per decode step
//! against these numbers.

use std::hint::black_box;
use std::time::Instant;

#[derive(Debug, Clone, Copy)]
pub struct Point {
    pub bytes: usize,
    pub read_gbps: f64,
    pub write_gbps: f64,
    pub copy_gbps: f64,
}

pub const DEFAULT_SIZES: &[usize] = &[64 << 10, 1 << 20, 8 << 20, 64 << 20, 256 << 20];

fn best_of<F: FnMut()>(mut f: F, iters: usize) -> f64 {
    let mut best = f64::INFINITY;
    for _ in 0..iters {
        let t = Instant::now();
        f();
        let dt = t.elapsed().as_secs_f64();
        if dt < best {
            best = dt;
        }
    }
    best
}

fn read_bw(buf: &[u64], iters: usize) -> f64 {
    let n = buf.len();
    let bytes = (n * 8) as f64;
    let secs = best_of(
        || {
            let mut acc = 0u64;
            for i in 0..n {
                acc = acc.wrapping_add(black_box(unsafe { *buf.get_unchecked(i) }));
            }
            black_box(acc);
        },
        iters,
    );
    bytes / secs / 1e9
}

fn write_bw(buf: &mut [u64], iters: usize) -> f64 {
    let n = buf.len();
    let bytes = (n * 8) as f64;
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let secs = best_of(
        || {
            seed = seed.wrapping_add(1);
            for i in 0..n {
                unsafe {
                    *buf.get_unchecked_mut(i) = (i as u64).wrapping_add(seed);
                }
            }
            black_box(buf.as_ptr());
        },
        iters,
    );
    bytes / secs / 1e9
}

fn copy_bw(src: &[u64], dst: &mut [u64], iters: usize) -> f64 {
    debug_assert_eq!(src.len(), dst.len());
    let n = src.len();
    let bytes = (n * 8) as f64; // one-way; copy moves bytes twice, report one-way
    let secs = best_of(
        || {
            for i in 0..n {
                unsafe {
                    *dst.get_unchecked_mut(i) = *src.get_unchecked(i);
                }
            }
            black_box(dst.as_ptr());
        },
        iters,
    );
    bytes / secs / 1e9
}

pub fn run(sizes: &[usize], iters: usize) -> Vec<Point> {
    let mut out = Vec::with_capacity(sizes.len());
    for &sz in sizes {
        let words = sz / 8;
        let mut a: Vec<u64> = vec![0x5555_5555_5555_5555; words];
        let mut b: Vec<u64> = vec![0; words];
        let r = read_bw(&a, iters);
        let w = write_bw(&mut a, iters);
        let c = copy_bw(&a, &mut b, iters);
        out.push(Point {
            bytes: sz,
            read_gbps: r,
            write_gbps: w,
            copy_gbps: c,
        });
        a.clear();
        b.clear();
    }
    out
}

/// Canonical JSON fragment (no deps: hand-rolled).
pub fn to_json(points: &[Point]) -> String {
    let mut s = String::from("{\"membw\":[");
    for (i, p) in points.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            "{{\"bytes\":{},\"read_gbps\":{:.3},\"write_gbps\":{:.3},\"copy_gbps\":{:.3}}}",
            p.bytes, p.read_gbps, p.write_gbps, p.copy_gbps
        ));
    }
    s.push_str("]}");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        let pts = run(&[64 << 10, 1 << 20], 3);
        assert_eq!(pts.len(), 2);
        for p in &pts {
            assert!(p.read_gbps > 0.5, "{p:?}"); // 0.5 GB/s absolute floor for CI sanity
            assert!(p.write_gbps > 0.5);
            assert!(p.copy_gbps > 0.5);
        }
        assert!(!to_json(&pts).is_empty());
    }
}
