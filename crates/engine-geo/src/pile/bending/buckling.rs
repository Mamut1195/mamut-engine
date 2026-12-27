//! Axial load that buckles a pile, partly out of the ground or whole in it.
//!
//! The ground is the linear one that gives the force of its curves at a displacement, the same at
//! every depth. The critical load is the least compression with which the stiffness of the pile and
//! that ground stops being positive definite. The compression is constant along the pile: the
//! friction that takes it away with depth only raises that load.
use super::{factorize, invalid, non_negative, positive, Linearization, Pile, Turn};
use engine_core::math;
use engine_core::{EResult, Real};

/// Buckling of a perfect elastic pile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Buckling {
    /// Critical load, N.
    pub load: Real,
    /// Length of the pinned column with the stiffness of the first span and the same critical
    /// load, m: `π·√(EI/load)`.
    pub effective_length: Real,
}

impl Pile<'_> {
    /// Critical load, whatever the compression of the pile.
    ///
    /// `held` says that the head cannot move sideways, as under a braced structure. Of `turn` only
    /// its kind counts, and the stiffness of a spring. `displacement`, m, is where the secant
    /// stiffness of the ground is taken: the larger, the softer the ground.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for a displacement that is not
    /// positive, a negative spring, or a ground that does not hold the pile even without load.
    pub fn buckling(&self, held: bool, turn: Turn, displacement: Real) -> EResult<Buckling> {
        positive(displacement, "displacement of the ground for buckling (m)")?;
        let spring = match turn {
            Turn::Spring(k) => non_negative(k, "rotational stiffness of the head (N·m/rad)")?,
            _ => 0.0,
        };
        let held = [held, matches!(turn, Turn::Slope(_))];
        let pieces = self.pieces();
        let size = 2 * (pieces.len() + 1);
        let moved: Vec<Real> = (0..size)
            .map(|i| if i % 2 == 0 { displacement } else { 0.0 })
            .collect();
        let stands = |load: Real| -> EResult<bool> {
            let matrix =
                self.with_compression(load)?
                    .matrix(&pieces, &moved, Linearization::Secant);
            Ok(factorize(&matrix, size, &held, spring).is_some())
        };
        if !stands(0.0)? {
            return Err(invalid(
                "the ground does not hold the pile; lengthen it, or take the ground at a smaller displacement.",
            ));
        }
        let length: Real = self.spans.iter().map(|s| s.length).sum();
        let stiffness = self.spans[0].stiffness;
        let (mut low, mut high) = (0.0, stiffness / (length * length));
        while stands(high)? {
            (low, high) = (high, 2.0 * high);
        }
        while high - low > 1e-12 * high {
            let middle = 0.5 * (low + high);
            if stands(middle)? {
                low = middle;
            } else {
                high = middle;
            }
        }
        // Even a pile that hardly stands has a load; under this, only rounding held it.
        let load = positive(low, "critical load (N)")?;
        Ok(Buckling {
            load,
            effective_length: std::f64::consts::PI * math::sqrt(stiffness / load),
        })
    }
}
