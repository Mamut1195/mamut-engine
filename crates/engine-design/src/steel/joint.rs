//! What the joints of a rolled profile add to its torsion constant.
//!
//! At a joint the biggest circle that fits in the metal adds `α·D⁴` to the sum of `b·t³/3` of
//! the plates (El Darwish and Johnston, 1965). The fits of α were checked against finite
//! differences of the Saint-Venant equation: the torsion constant of the joint and its plates
//! is within 2 % up to a fillet of one flange thickness, and 2.5 % up to one and a half.
//! Beyond what was checked, the nearest checked proportion is used, or nothing is added.
use super::midline::FREE_END;
use engine_core::math;
use engine_core::Real;
use std::f64::consts::PI;

/// Largest fillet over the thickness of the flange.
const FILLET: Real = 1.5;

/// Tee: a stem that ends at the middle of a flange.
pub(super) fn tee(flange: Real, stem: Real, fillet: Real) -> Real {
    let ratio = (stem / flange).min(1.5);
    if ratio < 0.25 {
        return 0.0;
    }
    let (stem, fillet) = (ratio * flange, fillet.min(FILLET * flange));
    let round = fillet / flange;
    let share =
        -0.042 + 0.2204 * ratio + 0.1355 * round - 0.0865 * ratio * round - 0.0725 * ratio * ratio;
    let depth = flange + fillet;
    let circle = (depth * depth + stem * (fillet + stem / 4.0)) / (2.0 * fillet + flange);
    share.max(0.0) * math::powi(circle, 4)
}

/// Corner of two plates, with the square that they share, which no plate counts yet.
pub(super) fn corner(a: Real, b: Real, fillet: Real) -> Real {
    let (thick, thin) = (a.max(b), a.min(b));
    // The square belongs to the thicker plate, which ends there.
    let square = thin * math::powi(thick, 3) / 3.0 - FREE_END * math::powi(thick, 4);
    let ratio = thin / thick;
    if ratio < 0.25 {
        return square;
    }
    let fillet = fillet.min(FILLET * thick);
    let round = fillet / thick;
    let share =
        -0.0908 + 0.2621 * ratio + 0.1231 * round - 0.0752 * ratio * round - 0.0945 * ratio * ratio;
    let side = |t: Real| 2.0 * fillet + t;
    let circle = 2.0 * (3.0 * fillet + thin + thick - math::sqrt(2.0 * side(thin) * side(thick)));
    square + share.max(0.0) * math::powi(circle, 4)
}

/// Terms of the series of a solid rectangle; the last ones are below rounding.
const TERMS: usize = 200;

/// Torsion constant, m⁴, and warping constant, m⁶, of a solid rectangle with `long ≥ short`,
/// from the series of Saint-Venant for its warping.
pub(super) fn rectangle(long: Real, short: Real) -> [Real; 2] {
    let (mut lost, mut warping) = (0.0, 0.0);
    for n in (1..2 * TERMS).step_by(2).map(|n| n as Real) {
        let k = n * PI / short;
        let bent = math::tanh(k * long / 2.0);
        lost += bent / math::powi(n, 5);
        // The warping yz of a thin wall and what the free ends take from it, term by term.
        let size = 4.0 * short / (n * n * PI * PI);
        let own = math::powi(long, 3) / 12.0;
        let both = long / k - 2.0 * bent / (k * k);
        let ends = bent / k - long / 2.0 * (1.0 - bent * bent);
        warping += short / 2.0 * size * size * (own - 4.0 / k * both + 4.0 / (k * k) * ends);
    }
    let thin = long * math::powi(short, 3) / 3.0;
    let torsion = thin * (1.0 - 192.0 / math::powi(PI, 5) * short / long * lost);
    [torsion, warping]
}
