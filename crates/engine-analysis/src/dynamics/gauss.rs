//! Quadrature over frequencies with narrow resonances.

use engine_core::math;
use engine_core::{EResult, Real};

const POINTS: [[Real; 2]; 4] = [
    [0.183_434_642_495_649_8, 0.362_683_783_378_362],
    [0.525_532_409_916_329, 0.313_706_645_877_887_3],
    [0.796_666_477_413_626_7, 0.222_381_034_453_374_5],
    [0.960_289_856_497_536_3, 0.101_228_536_290_376_3],
];

/// Visits the points and weights that integrate over the range of `breaks`, ascending.
///
/// `poles` has the place of each resonance and its half width, both in the unit of the
/// breaks. Each panel is half as long as its distance to the nearest one, so that Gauss's
/// rule converges alike near and far from them.
pub(super) fn integrate(
    breaks: &[Real],
    poles: &[[Real; 2]],
    mut visit: impl FnMut(Real, Real) -> EResult<()>,
) -> EResult<()> {
    for pair in breaks.windows(2) {
        let (mut start, end) = (pair[0], pair[1]);
        while start < end {
            let distances = poles.iter().map(|[f, b]| math::hypot(start - f, *b));
            let width = 0.5 * distances.fold(Real::INFINITY, Real::min);
            let mut stop = start + width;
            // The last panel is not a sliver.
            if stop >= end || end - stop < 0.1 * width {
                stop = end;
            }
            if stop <= start {
                stop = end;
            }
            let (middle, half) = (start + (stop - start) / 2.0, (stop - start) / 2.0);
            for [x, weight] in POINTS {
                visit(middle - half * x, weight * half)?;
                visit(middle + half * x, weight * half)?;
            }
            start = stop;
        }
    }
    Ok(())
}
