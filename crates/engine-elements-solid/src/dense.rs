//! Small dense systems inside an element or a patch.
use engine_core::Real;

/// Solves `A X = B` in place with partial pivoting; both row-major, `A` of order `n` and `B`
/// with `m` columns. False if `A` is singular to working precision.
pub(crate) fn solve(a: &mut [Real], n: usize, b: &mut [Real], m: usize) -> bool {
    let scale = a.iter().fold(0.0, |s: Real, v| s.max(v.abs()));
    for k in 0..n {
        let pivot = (k..n).fold(k, |best, i| {
            if a[i * n + k].abs() > a[best * n + k].abs() {
                i
            } else {
                best
            }
        });
        let size = a[pivot * n + k].abs();
        if size.is_nan() || size <= 1e-14 * scale {
            return false;
        }
        if pivot != k {
            for j in 0..n {
                a.swap(k * n + j, pivot * n + j);
            }
            for j in 0..m {
                b.swap(k * m + j, pivot * m + j);
            }
        }
        for i in k + 1..n {
            let factor = a[i * n + k] / a[k * n + k];
            if factor != 0.0 {
                for j in k..n {
                    a[i * n + j] -= factor * a[k * n + j];
                }
                for j in 0..m {
                    b[i * m + j] -= factor * b[k * m + j];
                }
            }
        }
    }
    for k in (0..n).rev() {
        for j in 0..m {
            let mut value = b[k * m + j];
            for i in k + 1..n {
                value -= a[k * n + i] * b[i * m + j];
            }
            b[k * m + j] = value / a[k * n + k];
        }
    }
    true
}
