//! SI reference geometry, without arbitrary transverse orientation.
use crate::{finite, invalid};
use engine_contracts::ElementCtx;
use engine_core::math;
use engine_core::{Dim, EResult, EngineError, Real};

pub(crate) struct Geometry {
    pub axes: usize,
    pub length: Real,
    pub d: [Real; 3],
}
impl Geometry {
    pub fn new(dim: Dim, ctx: &ElementCtx<'_>) -> EResult<Self> {
        if ctx.dim != dim || ctx.coords.len() != 2 {
            return Err(invalid(
                "Truss: incompatible dimension or coordinate count.",
            ));
        }
        for p in ctx.coords {
            for &x in p {
                finite(x, "Coordinate (m)")?;
            }
            if dim == Dim::D2 && p[2] != 0.0 {
                return Err(invalid("D2 requires Z=0."));
            }
        }
        let axes = if dim == Dim::D2 { 2 } else { 3 };
        let mut d = [0.0; 3];
        let mut length: Real = 0.0;
        for (axis, value) in d.iter_mut().enumerate().take(axes) {
            *value = finite(
                ctx.coords[1][axis] - ctx.coords[0][axis],
                "Coordinate difference (m)",
            )?;
            length = math::hypot(length, *value);
        }
        finite(length, "Length (m)")?;
        if length <= 1e-12 {
            return Err(EngineError::new("ENG-E-0005", "Truss: L≤1e-12 m."));
        }
        for value in &mut d {
            *value /= length;
        }
        Ok(Self { axes, length, d })
    }
    /// Local y and z, for the bending of the own weight. In space they are those of a frame
    /// with orientation Z, or X if the bar is vertical; a weight along −Z bends about y.
    pub fn transverse(&self) -> [[Real; 3]; 2] {
        let [dx, dy, dz] = self.d;
        if self.axes == 2 {
            return [[-dy, dx, 0.0], [0.0, 0.0, 1.0]];
        }
        let vertical = dx.abs() <= 1e-3 * dz.abs() && dy.abs() <= 1e-3 * dz.abs();
        // Reference × x, normalized.
        let (y, norm) = if vertical {
            ([0.0, -dz, dy], math::hypot(dz, dy))
        } else {
            ([-dy, dx, 0.0], math::hypot(dx, dy))
        };
        let y = y.map(|v| v / norm);
        let z = [
            dy * y[2] - dz * y[1],
            dz * y[0] - dx * y[2],
            dx * y[1] - dy * y[0],
        ];
        [y, z]
    }
    pub fn b(&self) -> Vec<Real> {
        self.d[..self.axes]
            .iter()
            .map(|d| -d)
            .chain(self.d[..self.axes].iter().copied())
            .collect()
    }
}
