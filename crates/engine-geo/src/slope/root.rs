//! First root of a function that starts negative. `None` from a function means that the point is
//! past a pole, which counts as positive; a pole is not a root, so check the function there.
use engine_core::Real;

const EXPANSIONS: usize = 60;
const STEPS: usize = 200;
/// Relative width of the bracket at which a root is found.
const TOLERANCE: Real = 1e-14;
/// Smallest root: below it the function was negative at zero only by rounding.
const SMALLEST: Real = 1e-6;
/// Relative distance from a guess at which its root is looked for.
const NEAR: Real = 0.02;

/// Smallest `q` in `(0, limit)` found where `f` goes from negative to positive, starting with
/// the step `first`. `limit` may be infinite.
///
/// The bracket is reached from below, so with several roots it is the first one, unless two of
/// them lie within one step.
pub(super) fn first(
    f: &mut impl FnMut(Real) -> Option<Real>,
    first: Real,
    limit: Real,
) -> Option<Real> {
    let mut a = 0.0;
    let mut fa = f(a).filter(|v| v.is_finite() && *v < 0.0)?;
    let mut b = first.min(0.5 * limit);
    for _ in 0..EXPANSIONS {
        let fb = f(b);
        match fb {
            Some(value) if value < 0.0 => {
                (a, fa) = (b, value);
                b = if limit.is_finite() {
                    0.5 * (b + limit)
                } else {
                    2.0 * b
                };
            }
            _ => return Some(inside(f, [a, fa], b, fb)).filter(|q| *q > SMALLEST),
        }
    }
    None
}

/// Root next to `guess`, the root of a function that differs little; the first one if it is not
/// there.
pub(super) fn near(
    f: &mut impl FnMut(Real) -> Option<Real>,
    guess: Real,
    limit: Real,
) -> Option<Real> {
    let (a, b) = (guess * (1.0 - NEAR), guess * (1.0 + NEAR));
    if b < limit {
        if let (Some(fa), Some(fb)) = (f(a), f(b)) {
            if fa < 0.0 && fb >= 0.0 {
                return Some(inside(f, [a, fa], b, Some(fb)));
            }
        }
    }
    first(f, 1.0, limit)
}

/// Secant kept inside the bracket (Illinois), with a bisection when it does not halve it.
fn inside(
    f: &mut impl FnMut(Real) -> Option<Real>,
    [mut a, mut fa]: [Real; 2],
    mut b: Real,
    fb: Option<Real>,
) -> Real {
    let mut fb = fb.filter(|v| v.is_finite());
    for _ in 0..STEPS {
        let width = b - a;
        if width <= TOLERANCE * b || fb == Some(0.0) {
            break;
        }
        let secant = fb.map(|fb| b - fb * width / (fb - fa));
        if let Some(c) = secant.filter(|c| *c > a && *c < b) {
            match f(c) {
                Some(v) if v < 0.0 => {
                    (a, fa) = (c, v);
                    fb = fb.map(|v| 0.5 * v);
                }
                v => {
                    b = c;
                    fb = v.filter(|v| v.is_finite());
                    fa *= 0.5;
                }
            }
            if b - a <= 0.5 * width || fb == Some(0.0) {
                continue;
            }
        }
        let c = 0.5 * (a + b);
        match f(c) {
            Some(v) if v < 0.0 => (a, fa) = (c, v),
            v => {
                b = c;
                fb = v.filter(|v| v.is_finite());
            }
        }
    }
    b
}
