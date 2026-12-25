//! The ground with shear stiffness beyond the border of a slab.
//!
//! There its surface follows `G ∇²w = k w` and dies away from the slab as `e^(−λn)`, with
//! `λ = √(k/G)`.
use super::{add_square, mirrored, no_loads, no_stations, not_negative, DOFS};
use crate::geometry::{dot, norm, unit};
use crate::{finite, invalid, size};
use engine_contracts::{Element, ElementCtx, ElementOutput, ElementResponse, MassKind, MemberLoad};
use engine_core::math;
use engine_core::{ContractId, Dof, EResult, Real};
use engine_linalg::DMat;
use std::f64::consts::PI;

/// Ground beyond a straight side of the border, with two nodes.
///
/// It is the energy of the strip outside the side, `½∫[√(kG) w² + G/(2λ) w,s²] ds`: the first
/// two terms of the exact response of a half plane to a side that waves. It pushes and pulls,
/// and needs ground that goes on for a few times `1/λ` without other loads: not the inside of
/// a small opening nor the gap between two slabs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoilEdge {
    normal: [Real; 2],
    shear: Real,
    direction: [Real; 3],
}

/// Ground beyond a corner of the border, with one node.
///
/// The strips of [`SoilEdge`] leave a wedge out at a convex corner and overlap at a concave
/// one. The difference is `C G w²/2`, with
///
/// `C(ψ) = ∫₀^∞ 4 sinh(ψx) / [sinh(πx) cosh((π + ψ)x)] dx`
///
/// for a border that turns an angle `ψ`: 0.602 at a square corner, −4/π at a square inner
/// one, and ψ/2 for the small turns of a curved border. It is exact for a slab that settles
/// evenly. The usual 3/4 of Vlasov for a square corner is the energy of an assumed surface,
/// and it is higher.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoilCorner {
    /// `C G`, N/m.
    stiffness: Real,
    /// `C`.
    factor: Real,
    direction: [Real; 3],
}

fn direction(normal: [Real; 3]) -> EResult<[Real; 3]> {
    finite(&normal)?;
    if norm(normal) <= 1e-12 {
        return Err(invalid(
            "Soil: give the normal of the slab, a direction that is not zero.",
        ));
    }
    Ok(unit(normal))
}

impl SoilEdge {
    /// Moduli `k` at both ends, N/m³, and shear stiffness `G` of the ground, N/m. `normal` is
    /// any vector along the normal of the slab, global axes.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for moduli that are not
    /// positive or a zero normal.
    pub fn new(modulus: [Real; 2], shear: Real, normal: [Real; 3]) -> EResult<Self> {
        finite(&modulus)?;
        finite(&[shear])?;
        if modulus.iter().any(|k| *k <= 0.0) || shear <= 0.0 {
            return Err(invalid(
                "Soil: ground beyond the slab needs a positive modulus and shear stiffness.",
            ));
        }
        Ok(Self {
            normal: modulus,
            shear,
            direction: direction(normal)?,
        })
    }

    fn length(&self, ctx: &ElementCtx<'_>) -> EResult<Real> {
        let &[a, b] = ctx.coords else {
            return Err(invalid("Soil: an edge has two nodes."));
        };
        finite(&[a, b].concat())?;
        let length = norm(std::array::from_fn(|i| b[i] - a[i]));
        if length <= 1e-12 {
            return Err(engine_core::EngineError::new(
                "ENG-E-0005",
                "Soil: the two nodes of an edge coincide.",
            ));
        }
        Ok(length)
    }

    /// Weight, shape of the second node, and modulus at three Gauss points.
    fn points(&self) -> [(Real, Real, Real); 3] {
        [
            (5.0 / 18.0, 0.112_701_665_379_258_31),
            (8.0 / 18.0, 0.5),
            (5.0 / 18.0, 0.887_298_334_620_741_7),
        ]
        .map(|(weight, x)| {
            let k = (1.0 - x) * self.normal[0] + x * self.normal[1];
            (weight, x, k)
        })
    }

    /// `[∫w² dA, ∫|∇w|² dA]` over the strip outside, to the same order as its energy; see
    /// [`SoilBed::field`](super::SoilBed::field).
    ///
    /// # Errors
    /// As `Element::respond`.
    pub fn field(&self, ctx: &ElementCtx<'_>, u_e: &[Real]) -> EResult<[Real; 2]> {
        size(u_e, 12)?;
        let length = self.length(ctx)?;
        let [a, b] = [0, 6].map(|at| dot(self.direction, [u_e[at], u_e[at + 1], u_e[at + 2]]));
        let slope = (b - a) / length;
        let mut out = [0.0; 2];
        for (weight, x, k) in self.points() {
            let (w, decay) = ((1.0 - x) * a + x * b, math::sqrt(k / self.shear));
            // Derivatives of twice the energy with respect to k and to G.
            let wave = slope * slope / (4.0 * decay);
            out[0] += weight * length * (w * w / (2.0 * decay) - wave / (decay * decay));
            out[1] += weight * length * (decay * w * w / 2.0 + 3.0 * wave);
        }
        finite(&out)?;
        Ok(out)
    }
}

impl SoilCorner {
    /// Shear stiffness `G`, N/m, and angle that the border turns at the node, rad, positive
    /// at a convex corner: π/2 at the corners of a rectangle. `normal` is as in
    /// [`SoilEdge::new`].
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for a shear stiffness that is
    /// not positive, a zero normal, or a turn outside `[−0.9 π, π]`.
    pub fn new(shear: Real, turn: Real, normal: [Real; 3]) -> EResult<Self> {
        finite(&[shear, turn])?;
        not_negative(&[shear], "the shear stiffness")?;
        if shear == 0.0 || !(-0.9 * PI..=PI).contains(&turn) {
            return Err(invalid(
                "Soil: a corner needs a positive shear stiffness and a turn from -0.9π to π rad.",
            ));
        }
        let factor = wedge(turn);
        Ok(Self {
            stiffness: factor * shear,
            factor,
            direction: direction(normal)?,
        })
    }

    /// `C` for its angle.
    pub fn factor(&self) -> Real {
        self.factor
    }

    /// `[∫w² dA, ∫|∇w|² dA]` that the corner adds; see [`SoilBed::field`](super::SoilBed::field).
    /// The first one is zero: `C G w²` does not depend on `k`, whose derivative it is.
    ///
    /// # Errors
    /// As `Element::respond`.
    pub fn field(&self, u_e: &[Real]) -> EResult<[Real; 2]> {
        size(u_e, 6)?;
        let w = dot(self.direction, [u_e[0], u_e[1], u_e[2]]);
        Ok([0.0, self.factor * w * w])
    }
}

/// The integral `C(ψ)`. The integrand is even and has no pole within 1/4 of the real axis, so
/// the rule of equal steps gives every digit with steps of 1/25.
fn wedge(turn: Real) -> Real {
    const STEP: Real = 0.04;
    let decay = if turn < 0.0 {
        2.0 * (PI + turn)
    } else {
        2.0 * PI
    };
    let steps = (40.0 / (decay * STEP)).ceil() as usize;
    let tail: Real = (1..=steps)
        .map(|i| {
            let x = i as Real * STEP;
            4.0 * math::sinh(turn * x) / (math::sinh(PI * x) * math::cosh((PI + turn) * x))
        })
        .sum();
    STEP * (2.0 * turn / PI + tail)
}

/// What both share: linear response to the displacement along the normal.
macro_rules! linear_ground {
    ($type:ty, $kind:literal, $nodes:literal) => {
        impl Element for $type {
            fn kind(&self) -> &'static str {
                $kind
            }
            fn contract(&self) -> ContractId {
                ContractId::new("element", 1, 0)
            }
            fn n_nodes(&self) -> usize {
                $nodes
            }
            fn dofs_per_node(&self) -> &'static [Dof] {
                &DOFS
            }
            fn respond(
                &self,
                ctx: &ElementCtx<'_>,
                u_e: &[Real],
                committed: &[Real],
            ) -> EResult<ElementResponse> {
                size(committed, 0)?;
                size(u_e, 6 * $nodes)?;
                let tangent = self.matrix(ctx)?;
                let rows = tangent.values().chunks_exact(u_e.len());
                let internal_force: Vec<Real> =
                    rows.map(|row| crate::matrices::dot(row, u_e)).collect();
                finite(&internal_force)?;
                Ok(ElementResponse {
                    internal_force,
                    tangent,
                    trial_state: vec![],
                })
            }
            fn mass(&self, ctx: &ElementCtx<'_>, _kind: MassKind) -> EResult<Option<DMat>> {
                self.matrix(ctx).map(|_| None)
            }
            fn geometric_stiffness(
                &self,
                ctx: &ElementCtx<'_>,
                u_e: &[Real],
                committed: &[Real],
            ) -> EResult<Option<DMat>> {
                size(committed, 0)?;
                size(u_e, 6 * $nodes)?;
                self.matrix(ctx).map(|_| None)
            }
            fn load_vector(&self, _: &ElementCtx<'_>, _: &MemberLoad) -> EResult<Vec<Real>> {
                Err(no_loads())
            }
            fn recover(
                &self,
                _: &ElementCtx<'_>,
                _: &[Real],
                _: &[Real],
                _: &[MemberLoad],
                _: &[Real],
            ) -> EResult<ElementOutput> {
                Err(no_stations())
            }
        }
    };
}

linear_ground!(SoilEdge, "soil.edge", 2);
linear_ground!(SoilCorner, "soil.corner", 1);

impl SoilEdge {
    fn matrix(&self, ctx: &ElementCtx<'_>) -> EResult<DMat> {
        let length = self.length(ctx)?;
        let mut k = vec![0.0; 144];
        let row = |a: Real, b: Real| {
            let mut row = [0.0; 12];
            for (axis, d) in self.direction.into_iter().enumerate() {
                row[axis] = a * d;
                row[6 + axis] = b * d;
            }
            row
        };
        for (weight, x, modulus) in self.points() {
            let force = math::sqrt(modulus * self.shear);
            add_square(&mut k, &row(1.0 - x, x), weight * length * force);
            let along = self.shear * math::sqrt(self.shear / modulus) / 2.0;
            let slope = 1.0 / length;
            add_square(&mut k, &row(-slope, slope), weight * length * along);
        }
        mirrored(k, 12)
    }
}

impl SoilCorner {
    fn matrix(&self, ctx: &ElementCtx<'_>) -> EResult<DMat> {
        let [node] = ctx.coords else {
            return Err(invalid("Soil: a corner has one node."));
        };
        finite(node)?;
        let mut row = [0.0; 6];
        row[..3].copy_from_slice(&self.direction);
        let mut k = vec![0.0; 36];
        add_square(&mut k, &row, self.stiffness);
        mirrored(k, 6)
    }
}
