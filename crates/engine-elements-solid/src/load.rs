//! Loads on the faces of an element.
use crate::geometry::FacePoint;
use crate::{finite, invalid};
use engine_core::{EResult, Real};

/// Load on one face, per unit of area. Lists have one value for the whole face or one per
/// node of the face, in the order of [`crate::Cell::faces`]; between nodes they vary as
/// the displacements do.
#[derive(Clone, Debug, PartialEq)]
pub enum FaceLoad {
    /// Force per area in global directions, Pa.
    Traction(Vec<[Real; 3]>),
    /// Pressure in Pa, positive when it pushes the face inwards.
    Pressure(Vec<Real>),
    /// Pressure of still water, `unit_weight · (level − height)` below `level` and zero
    /// above, also when the level crosses the face. The height is Y in two dimensions and Z
    /// in three.
    Hydrostatic {
        /// Height of the water surface, m.
        level: Real,
        /// Weight per volume of the fluid, N/m³.
        unit_weight: Real,
    },
}

impl FaceLoad {
    pub(crate) fn check(&self, nodes: usize) -> EResult<()> {
        let len = match self {
            Self::Traction(values) => {
                finite(values.as_flattened(), "Traction")?;
                values.len()
            }
            Self::Pressure(values) => {
                finite(values, "Pressure")?;
                values.len()
            }
            Self::Hydrostatic { level, unit_weight } => {
                return finite(&[*level, *unit_weight], "Hydrostatic load")
            }
        };
        if len != 1 && len != nodes {
            return Err(invalid(format!(
                "Face load: give one value or one per node of the face ({nodes}), not {len}."
            )));
        }
        Ok(())
    }
    /// Force that acts on the part of the face that the point stands for, N.
    pub(crate) fn force(&self, point: &FacePoint, vertical: usize) -> [Real; 3] {
        let pressure = |p: Real| point.area.map(|a| -p * a);
        match self {
            Self::Traction(values) => {
                let size = point.size();
                std::array::from_fn(|k| {
                    let at = |i: usize| values[if values.len() == 1 { 0 } else { i }][k];
                    size * (0..point.n.len()).map(|i| point.n[i] * at(i)).sum::<Real>()
                })
            }
            Self::Pressure(values) => pressure(at_point(values, &point.n)),
            Self::Hydrostatic { level, unit_weight } => {
                pressure(unit_weight * (level - point.position[vertical]))
            }
        }
    }
}

/// Value at a point of a list with one value or one per node.
pub(crate) fn at_point(values: &[Real], n: &[Real]) -> Real {
    match values {
        [value] => *value,
        _ => values.iter().zip(n).map(|(v, n)| v * n).sum(),
    }
}
