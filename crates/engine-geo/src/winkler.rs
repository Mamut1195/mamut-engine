//! Bilateral linear Winkler foundation (1867); classical context: Hetényi (1946).
//! Original derivation in provenance/ENG-GEO-002.md; k in N/m², reaction k·v in N/m.
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

fn finite(v: Real) -> EResult<Real> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            "Winkler: non-finite input or result.",
        ))
    }
}
/// Validates finite distributed stiffness k≥0 (N/m²).
/// ENG-E-0010 for negative k; ENG-E-0008 for NaN/infinity.
pub fn validate(k: Real) -> EResult<()> {
    finite(k)?;
    if k < 0.0 {
        return Err(EngineError::new(
            "ENG-E-0010",
            "Winkler: k must be nonnegative (N/m²).",
        ));
    }
    Ok(())
}
fn length(l: Real) -> EResult<()> {
    finite(l)?;
    if l <= 1e-12 {
        return Err(EngineError::new(
            "ENG-E-0005",
            "Winkler: L must exceed 1e-12 m.",
        ));
    }
    Ok(())
}
/// ∫ k NᵀN dx in `[v_i,v′_i,v_j,v′_j]`, with cubic Hermite interpolation.
/// Symmetric positive definite if k>0; zero if k=0. L in m.
/// Errors for k as in [`validate`], ENG-E-0005 for L≤1e-12,
/// ENG-E-0008 for nonfinite values/overflow and ENG-E-0010 for underflow.
pub fn matrix(k: Real, l: Real) -> EResult<[[Real; 4]; 4]> {
    validate(k)?;
    length(l)?;
    if k == 0.0 {
        return Ok([[0.0; 4]; 4]);
    }
    let a = finite(k * (l / 420.0))?;
    let b = finite(a * l)?;
    let c = finite(b * l)?;
    if a == 0.0 || b == 0.0 || c == 0.0 {
        return Err(EngineError::new(
            "ENG-E-0010",
            "Winkler: positive coefficient underflow.",
        ));
    }
    let out = [
        [156.0 * a, 22.0 * b, 54.0 * a, -13.0 * b],
        [22.0 * b, 4.0 * c, 13.0 * b, -3.0 * c],
        [54.0 * a, 13.0 * b, 156.0 * a, -22.0 * b],
        [-13.0 * b, -3.0 * c, -22.0 * b, 4.0 * c],
    ];
    for row in out {
        for v in row {
            finite(v)?;
        }
    }
    Ok(out)
}
/// Integrals `[∫₀ˣ k v(s) ds, ∫₀ˣ (x−s) k v(s) ds]`, N and N·m.
/// d=`[v_i,v′_i,v_j,v′_j]` in m/rad; position x/L in `[0,1]`.
/// Soil force on the beam is −k v; these integrals use k v.
/// ENG-E-0010 for position outside the span; other errors as in [`matrix`].
pub fn integrals(k: Real, l: Real, d: [Real; 4], position: Real) -> EResult<[Real; 2]> {
    validate(k)?;
    length(l)?;
    finite(position)?;
    for v in d {
        finite(v)?;
    }
    if !(0.0..=1.0).contains(&position) {
        return Err(EngineError::new(
            "ENG-E-0010",
            "Winkler: position is outside [0,1].",
        ));
    }
    if k == 0.0 {
        return Ok([0.0; 2]);
    }
    let a = cubic(l, d)?;
    let mut force = 0.0;
    let mut moment = 0.0;
    let mut power = position;
    for (j, value) in a.into_iter().enumerate() {
        let n = (j + 1) as Real;
        force = finite(force + value * power / n)?;
        moment = finite(moment + value * power * position / (n * (n + 1.0)))?;
        power *= position;
    }
    let kl = finite(k * l)?;
    Ok([finite(kl * force)?, finite(finite(kl * l)? * moment)?])
}

/// Parts `[a, b]` of the length, in order and from 0 to 1, where the deflection does not come off
/// the ground: `v ≥ 0`, with d as in [`integrals`]. All of it at rest; none if it lifts whole.
/// Together with [`partial_matrix`] and [`partial_integrals`], ground that only pushes: the
/// pressure is zero where a part ends, so the force is that matrix times d, and the matrix is
/// also its derivative. Derivation in provenance/ENG-GEO-021.md.
pub fn pressed(l: Real, d: [Real; 4]) -> EResult<Vec<[Real; 2]>> {
    length(l)?;
    let a = cubic(l, d)?;
    let at = |t: Real| a[0] + t * (a[1] + t * (a[2] + t * a[3]));
    // Between its turns the cubic crosses zero once at most.
    let mut cuts = vec![0.0];
    cuts.extend(turns(a).into_iter().filter(|t| *t > 0.0 && *t < 1.0));
    cuts.push(1.0);
    let mut ends = vec![0.0];
    for pair in cuts.windows(2) {
        let [mut low, mut high] = [pair[0], pair[1]];
        let first = at(low) >= 0.0;
        if first == (at(high) >= 0.0) {
            continue;
        }
        loop {
            let middle = 0.5 * (low + high);
            if middle <= low || middle >= high {
                break;
            }
            if (at(middle) >= 0.0) == first {
                low = middle;
            } else {
                high = middle;
            }
        }
        ends.push(low);
    }
    ends.push(1.0);
    let mut parts: Vec<[Real; 2]> = Vec::with_capacity(2);
    for pair in ends.windows(2).filter(|p| p[1] > p[0]) {
        if at(0.5 * (pair[0] + pair[1])) >= 0.0 {
            match parts.last_mut() {
                Some(last) if last[1] == pair[0] => last[1] = pair[1],
                _ => parts.push([pair[0], pair[1]]),
            }
        }
    }
    Ok(parts)
}

/// Coefficients of the deflection in powers of x/L.
fn cubic(l: Real, d: [Real; 4]) -> EResult<[Real; 4]> {
    let b = finite(l * d[1])?;
    let c = finite(l * d[3])?;
    Ok([
        finite(d[0])?,
        b,
        finite(-3.0 * d[0] - 2.0 * b + 3.0 * d[2] - c)?,
        finite(2.0 * d[0] + b - 2.0 * d[2] + c)?,
    ])
}

/// Where the cubic turns, in order.
fn turns([_, a, b, c]: [Real; 4]) -> Vec<Real> {
    // a + 2 b t + 3 c t² = 0, without subtracting close numbers.
    let inside = b * b - 3.0 * a * c;
    if inside <= 0.0 {
        return vec![];
    }
    let root = math::sqrt(inside);
    let q = 0.0 - (b + if b < 0.0 { -root } else { root });
    let all = [(q, 3.0 * c), (a, q)].into_iter();
    let all = all.filter(|(_, below)| *below != 0.0);
    let mut found: Vec<Real> = all.map(|(above, below)| above / below).collect();
    found.retain(|t| t.is_finite());
    found.sort_by(Real::total_cmp);
    found
}

/// [`matrix`] of the ground under some parts of the length, as those of [`pressed`].
pub fn partial_matrix(k: Real, l: Real, parts: &[[Real; 2]]) -> EResult<[[Real; 4]; 4]> {
    if parts == [[0.0, 1.0]] {
        return matrix(k, l);
    }
    validate(k)?;
    length(l)?;
    // Four points of Gauss are exact for the sixth degree of the products.
    const POINTS: [[Real; 2]; 4] = [
        [-0.861_136_311_594_052_6, 0.347_854_845_137_453_85],
        [-0.339_981_043_584_856_26, 0.652_145_154_862_546_1],
        [0.339_981_043_584_856_26, 0.652_145_154_862_546_1],
        [0.861_136_311_594_052_6, 0.347_854_845_137_453_85],
    ];
    let mut out = [[0.0; 4]; 4];
    for [from, to] in parts {
        let half = 0.5 * (to - from);
        for [place, weight] in POINTS {
            let t = from + half * (1.0 + place);
            let (square, cube) = (t * t, t * t * t);
            let shape = [
                1.0 - 3.0 * square + 2.0 * cube,
                l * (t - 2.0 * square + cube),
                3.0 * square - 2.0 * cube,
                l * (cube - square),
            ];
            for i in 0..4 {
                for j in 0..4 {
                    // In this order both halves of the matrix are equal to the last digit.
                    out[i][j] = finite(out[i][j] + shape[i] * shape[j] * (k * l * half * weight))?;
                }
            }
        }
    }
    Ok(out)
}

/// [`integrals`] of the ground under some parts of the length.
pub fn partial_integrals(
    k: Real,
    l: Real,
    d: [Real; 4],
    parts: &[[Real; 2]],
    position: Real,
) -> EResult<[Real; 2]> {
    if parts == [[0.0, 1.0]] {
        return integrals(k, l, d, position);
    }
    let mut out = [0.0; 2];
    for [from, to] in parts.iter().filter(|p| p[0] < position) {
        let to = to.min(position);
        for (end, sign) in [(to, 1.0), (*from, -1.0)] {
            let [force, moment] = integrals(k, l, d, end)?;
            out[0] = finite(out[0] + sign * force)?;
            out[1] = finite(out[1] + sign * (moment + force * l * (position - end)))?;
        }
    }
    Ok(out)
}
