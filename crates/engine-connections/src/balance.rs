//! What the forces of several pieces leave without balance at a node.
use crate::finite;
use engine_core::{EResult, Real};

/// Force and moment that a piece brings to a node, at a point in space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Brought {
    /// Along x, y, and z, N.
    pub force: [Real; 3],
    /// About axes parallel to x, y, and z through `at`, N·m.
    pub moment: [Real; 3],
    /// Point where it acts, from the node, m.
    pub at: [Real; 3],
}

/// Sum of some forces and moments, about the node.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite.
pub fn resultant(all: &[Brought]) -> EResult<Brought> {
    let mut sum = Brought::default();
    for own in all {
        for (values, name) in [
            (own.force, "force (N)"),
            (own.moment, "moment (N·m)"),
            (own.at, "point of a force (m)"),
        ] {
            for value in values {
                finite(value, name)?;
            }
        }
        let ([x, y, z], [fx, fy, fz]) = (own.at, own.force);
        let arm = [y * fz - z * fy, z * fx - x * fz, x * fy - y * fx];
        sum.force = [0, 1, 2].map(|i| sum.force[i] + own.force[i]);
        sum.moment = [0, 1, 2].map(|i| sum.moment[i] + own.moment[i] + arm[i]);
    }
    Ok(sum)
}
