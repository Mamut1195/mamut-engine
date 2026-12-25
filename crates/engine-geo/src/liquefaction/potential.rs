//! Liquefaction potential index of Iwasaki.
use super::{finite, invalid, positive};
use engine_core::{EResult, Real};

/// Depth where the index stops counting, m.
const DEEPEST: Real = 20.0;

/// Layer with one factor of safety.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PotentialLayer {
    /// Upper depth, m.
    pub top: Real,
    /// Lower depth, m, below `top`.
    pub bottom: Real,
    /// Factor of safety, as [`Assessment::factor`](super::Assessment::factor) gives it: `None`
    /// does not liquefy.
    pub factor: Option<Real>,
}

/// Liquefaction potential index of Iwasaki, from 0 to 100: the integral over the upper 20 m of
/// `(1 − F)·(10 − z/2)` where the factor of safety `F` is under 1.
///
/// It tells how much the surface may be damaged, not how much it moves. Its usual classes were
/// set with another correlation, so they shift with the one used here. Depths without a layer,
/// such as the soil above the water table, count as not liquefied.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for layers out of order, or with
/// a thickness or factor that is not positive.
pub fn potential_index(layers: &[PotentialLayer]) -> EResult<Real> {
    let (mut index, mut end) = (0.0, 0.0);
    for layer in layers {
        finite(layer.bottom, "bottom of a layer (m)")?;
        if finite(layer.top, "top of a layer (m)")? < end || layer.bottom <= layer.top {
            return Err(invalid(
                "give the layers from the surface down, each with its bottom below its top and \
                 without overlaps.",
            ));
        }
        end = layer.bottom;
        let Some(factor) = layer.factor else { continue };
        let lack = 1.0 - positive(factor, "factor of safety")?;
        let bottom = layer.bottom.min(DEEPEST);
        if lack > 0.0 && layer.top < bottom {
            index += lack * (bottom - layer.top) * (10.0 - (layer.top + bottom) / 4.0);
        }
    }
    Ok(index)
}
