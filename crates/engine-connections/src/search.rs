//! Small numerical tools: a system of three unknowns and minima without derivatives.
use engine_core::Real;

/// Solves a system of three unknowns with partial pivoting; `None` if it is singular.
pub(crate) fn solve(k: [[Real; 3]; 3], b: [Real; 3]) -> Option<[Real; 3]> {
    let mut a = [0, 1, 2].map(|i| [k[i][0], k[i][1], k[i][2], b[i]]);
    for i in 0..3 {
        let pivot = (i..3).max_by(|p, q| a[*p][i].abs().total_cmp(&a[*q][i].abs()))?;
        a.swap(i, pivot);
        if a[i][i] == 0.0 {
            return None;
        }
        for r in i + 1..3 {
            let ratio = a[r][i] / a[i][i];
            let row = a[i];
            for (value, above) in a[r].iter_mut().zip(row) {
                *value -= ratio * above;
            }
        }
    }
    let mut x = [0.0; 3];
    for i in (0..3).rev() {
        let known: Real = (i + 1..3).map(|j| a[i][j] * x[j]).sum();
        x[i] = (a[i][3] - known) / a[i][i];
    }
    Some(x)
}

/// Two unit vectors perpendicular to a unit vector and to each other.
pub(crate) fn across(n: [Real; 3]) -> [[Real; 3]; 2] {
    let least = (0..3).fold(0, |m, i| if n[i].abs() < n[m].abs() { i } else { m });
    let mut axis = [0.0; 3];
    axis[least] = 1.0;
    let cross = |a: [Real; 3], b: [Real; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let first = cross(n, axis);
    let length = norm(first);
    let first = first.map(|v| v / length);
    [first, cross(n, first)]
}

pub(crate) fn dot(a: [Real; 3], b: [Real; 3]) -> Real {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn norm(a: [Real; 3]) -> Real {
    engine_core::math::sqrt(dot(a, a))
}

const GOLDEN: Real = 0.618_033_988_749_894_9;

/// Least value of a convex function of one variable, and where it is. The interval around
/// zero grows until it holds the minimum. A function that tends to a value gives that value;
/// `None` if it decreases without end.
pub(crate) fn least_convex(mut f: impl FnMut(Real) -> Real) -> Option<[Real; 2]> {
    let (mut low, mut high) = (-1.0, 1.0);
    let middle = f(0.0);
    for end in [&mut low, &mut high] {
        let (mut near, mut far) = (f(*end / 2.0), f(*end));
        while far < middle.min(near) {
            if end.abs() > 1e12 {
                // Without end, it falls twice as much at twice the distance.
                return (far >= 1.5 * near.min(0.0)).then_some([*end, far]);
            }
            *end *= 2.0;
            (near, far) = (far, f(*end));
        }
    }
    let mut a = high - GOLDEN * (high - low);
    let mut b = low + GOLDEN * (high - low);
    let (mut fa, mut fb) = (f(a), f(b));
    let mut best = if fa < fb { [a, fa] } else { [b, fb] };
    for _ in 0..90 {
        if fa <= fb {
            (high, b, fb) = (b, a, fa);
            a = high - GOLDEN * (high - low);
            fa = f(a);
        } else {
            (low, a, fa) = (a, b, fb);
            b = low + GOLDEN * (high - low);
            fb = f(b);
        }
        for [x, y] in [[a, fa], [b, fb]] {
            if y < best[1] {
                best = [x, y];
            }
        }
        if high - low <= 1e-15 * (low.abs() + high.abs()) {
            break;
        }
    }
    Some(best)
}
