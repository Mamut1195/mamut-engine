//! A footing on two layers: Meyerhof and Hanna (1978), and the projected area.
use super::{finite, invalid, Capacity, Case, Method, Soil};
use engine_core::math;
use engine_core::{EResult, Real};

/// Soil of the lower layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LowerSoil {
    /// Cohesion `c₂`, Pa.
    pub cohesion: Real,
    /// Friction angle `φ₂`, rad.
    pub friction_angle: Real,
    /// Effective unit weight `γ₂`, N/m³.
    pub unit_weight: Real,
}

/// Footing on a layer of thickness `H` over another that goes deep.
///
/// The load must be vertical, and the base and the ground level. Any [`Method`] gives the
/// capacity of each layer. Both layers use the depth `D` of the footing in their depth
/// factors, which is safe for a weak layer under a strong one; with `depth = 0` there are no
/// depth factors, as in the formulas of Meyerhof and Hanna.
///
/// The lower layer stops mattering at a certain thickness:
///
/// - strong over weak, by punching: at [`punching_limit`](Self::punching_limit);
/// - weak over strong: at the failure depth given to
///   [`weak_over_strong`](Self::weak_over_strong).
///
/// From there on, the capacity is that of the upper soil alone.
///
/// ```
/// use engine_geo::bearing::*;
/// let ground = TwoLayers {
///     case: Case {
///         footing: Footing {
///             width: 1.0, length: 1.5, full_width: 1.0, depth: 0.0,
///             base_tilt: 0.0, ground_slope: 0.0,
///         },
///         soil: Soil {
///             cohesion: 120e3, friction_angle: 0.0, unit_weight: 16.8e3,
///             overburden: 16.8e3, base_adhesion: 0.0,
///         },
///         load: Load { vertical: 300e3, along_width: 0.0, along_length: 0.0 },
///     },
///     thickness: 1.0,
///     lower: LowerSoil { cohesion: 48e3, friction_angle: 0.0, unit_weight: 16.2e3 },
/// };
/// let sides = Punching { coefficient: 0.0, adhesion: 108e3 };
/// let q = ground.punching(&Hansen, &sides)?.ultimate;
/// assert!((q - 656.4e3).abs() < 0.3e3);
/// assert!(ground.punching_limit(&Hansen, &sides)?.unwrap() > 1.0);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TwoLayers {
    /// Footing, load and upper soil. Its `unit_weight` must be the mean effective one
    /// between the base and the lower layer.
    pub case: Case,
    /// Thickness `H` of the upper layer below the base, m.
    pub thickness: Real,
    /// Soil below it.
    pub lower: LowerSoil,
}

/// Resistance on the sides of the block that punches through the upper layer.
///
/// Both values come from the caller: Meyerhof and Hanna give them as charts, against the
/// ratio of the capacities of the two layers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Punching {
    /// Punching shear coefficient `K_s`; only counts with friction in the upper soil.
    pub coefficient: Real,
    /// Adhesion `c_a` on the sides, Pa, from zero to the cohesion of the upper soil.
    pub adhesion: Real,
}

/// Capacity of a footing on two layers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayeredCapacity {
    /// Ultimate pressure at the base, on `B'·L'`, Pa.
    pub ultimate: Real,
    /// Capacity as if the upper soil had no end.
    pub upper: Capacity,
    /// Capacity of the lower soil used in the formula: at the top of that layer for a strong
    /// upper one, at the base of the footing for a weak one.
    pub lower: Capacity,
}

impl TwoLayers {
    /// Strong layer over a weak one: a block with vertical sides punches through it.
    ///
    /// `q_u = q_b + 2H(1 + B'/L')/B'·[c_a + (σ'_D + ½γ₁H)·K_s·tanφ₁] − γ₁H ≤ q_t`, where
    /// `q_b` is the capacity of the lower soil for the same footing under `σ'_D + γ₁H`, and
    /// `q_t` that of the upper soil.
    ///
    /// Errors: those of `method`; `ENG-E-0008` for non-finite data; `ENG-E-0010` for
    /// `H < 0`, a load that is not vertical, a tilted base or a slope, a negative `K_s`,
    /// `c_a` outside `[0, c₁]`, or a lower soil stronger than the upper one.
    pub fn punching(&self, method: &dyn Method, sides: &Punching) -> EResult<LayeredCapacity> {
        self.check_sides(sides)?;
        let (upper, _) = self.strong_over_weak(method)?;
        let lower = method.capacity(&self.lower_case(self.thickness))?;
        let (s, h) = (&self.case.soil, self.thickness);
        let friction = sides.coefficient * math::tan(s.friction_angle);
        let side = sides.adhesion + (s.overburden + 0.5 * s.unit_weight * h) * friction;
        let through = lower.ultimate + self.perimeter_over_area() * h * side - s.unit_weight * h;
        Ok(LayeredCapacity {
            ultimate: finite(through)?.min(upper.ultimate),
            upper,
            lower,
        })
    }

    /// Thickness of the upper layer, m, from which [`punching`](Self::punching) gives the
    /// capacity of the upper soil alone. `None` when no thickness is enough, because neither
    /// the sides nor the depth add resistance. It does not depend on `thickness`.
    ///
    /// Errors: as [`punching`](Self::punching).
    pub fn punching_limit(&self, method: &dyn Method, sides: &Punching) -> EResult<Option<Real>> {
        self.check_sides(sides)?;
        let (upper, bed) = self.strong_over_weak(method)?;
        let missing = upper.ultimate - bed.ultimate;
        if missing <= 0.0 {
            return Ok(Some(0.0));
        }
        // The capacity is a·H² + b·H + bed: q_b grows with H only in its overburden term.
        let (s, f) = (&self.case.soil, &bed.factors);
        let friction = sides.coefficient * math::tan(s.friction_angle);
        let around = self.perimeter_over_area();
        let per_overburden = f.bearing.overburden * f.shape.overburden * f.depth.overburden;
        let a = 0.5 * around * s.unit_weight * friction;
        let b = around * (sides.adhesion + s.overburden * friction)
            + s.unit_weight * (per_overburden - 1.0);
        let divisor = b + math::sqrt(b * b + 4.0 * a * missing);
        if divisor <= 0.0 {
            return Ok(None);
        }
        finite(2.0 * missing / divisor).map(Some)
    }

    /// Strong layer over a weak one, simple check: the load spreads 2 to 1 (vertical to
    /// horizontal) down to an area `(B' + H)·(L' + H)` on the lower layer.
    ///
    /// `q_u = σ'_D + (q_b − σ'_D − γ₁H)·(B' + H)(L' + H)/(B'L') ≤ q_t`, with `q_b` the
    /// capacity of the lower soil for that larger footing under `σ'_D + γ₁H`: only the
    /// pressure above that of the ground spreads.
    ///
    /// Errors: as [`punching`](Self::punching), without those of its sides. [`Terzaghi`]
    /// also rejects a larger footing that is neither a strip nor a square.
    ///
    /// [`Terzaghi`]: super::Terzaghi
    pub fn projected_area(&self, method: &dyn Method) -> EResult<LayeredCapacity> {
        let (upper, _) = self.strong_over_weak(method)?;
        let h = self.thickness;
        let mut case = self.lower_case(h);
        case.footing.width += h;
        case.footing.length += h;
        case.footing.full_width += h;
        let lower = method.capacity(&case)?;
        let (f, s) = (&self.case.footing, &self.case.soil);
        let spread = (1.0 + h / f.width) * (1.0 + h / f.length);
        let through = s.overburden + (lower.ultimate - case.soil.overburden) * spread;
        Ok(LayeredCapacity {
            ultimate: finite(through)?.min(upper.ultimate),
            upper,
            lower,
        })
    }

    /// Weak layer over a strong one: `q_u = q_t + (q_b − q_t)(1 − H/H_f)²`, and `q_t` from
    /// `H = H_f`. Both capacities are for the same footing on each soil, so the result lies
    /// between them.
    ///
    /// `failure_depth` is `H_f`, m: how deep the failure goes below the base in the upper soil
    /// alone. Meyerhof and Hanna suggest about `B` in loose sand or clay and `2B` in dense
    /// sand.
    ///
    /// Errors: those of `method`; `ENG-E-0008` for non-finite data; `ENG-E-0010` for
    /// `H < 0`, `H_f ≤ 0`, a load that is not vertical, a tilted base or a slope, or a lower
    /// soil weaker than the upper one.
    pub fn weak_over_strong(
        &self,
        method: &dyn Method,
        failure_depth: Real,
    ) -> EResult<LayeredCapacity> {
        finite(failure_depth)?;
        if failure_depth <= 0.0 {
            return Err(invalid("the failure depth must be positive (m)"));
        }
        let (upper, lower) = self.beds(method)?;
        if lower.ultimate < upper.ultimate {
            return Err(invalid(
                "the lower soil is weaker than the upper one; use punching or projected_area",
            ));
        }
        let rest = (1.0 - self.thickness / failure_depth).max(0.0);
        let ultimate = upper.ultimate + (lower.ultimate - upper.ultimate) * rest * rest;
        Ok(LayeredCapacity {
            ultimate,
            upper,
            lower,
        })
    }

    /// Capacities of the footing on each soil without end, `(upper, lower)`.
    fn beds(&self, method: &dyn Method) -> EResult<(Capacity, Capacity)> {
        finite(self.thickness)?;
        if self.thickness < 0.0 {
            return Err(invalid(
                "the thickness of the upper layer must be nonnegative (m)",
            ));
        }
        let (f, l) = (&self.case.footing, &self.case.load);
        if l.along_width != 0.0 || l.along_length != 0.0 {
            return Err(invalid(
                "the methods for two layers need a vertical load, without horizontal components",
            ));
        }
        if f.base_tilt != 0.0 || f.ground_slope != 0.0 {
            return Err(invalid(
                "the methods for two layers need a level base on level ground",
            ));
        }
        Ok((
            method.capacity(&self.case)?,
            method.capacity(&self.lower_case(0.0))?,
        ))
    }

    fn strong_over_weak(&self, method: &dyn Method) -> EResult<(Capacity, Capacity)> {
        let (upper, lower) = self.beds(method)?;
        if lower.ultimate > upper.ultimate {
            return Err(invalid(
                "the lower soil is stronger than the upper one; use weak_over_strong",
            ));
        }
        Ok((upper, lower))
    }

    fn check_sides(&self, sides: &Punching) -> EResult<()> {
        finite(sides.coefficient)?;
        finite(sides.adhesion)?;
        if sides.coefficient < 0.0 {
            return Err(invalid(
                "the punching shear coefficient must be nonnegative",
            ));
        }
        if sides.adhesion < 0.0 || sides.adhesion > self.case.soil.cohesion {
            return Err(invalid(
                "the adhesion on the sides must lie between zero and the cohesion of the \
                 upper soil (Pa)",
            ));
        }
        Ok(())
    }

    /// The same footing on the lower soil, under the weight of `buried` metres of the upper.
    fn lower_case(&self, buried: Real) -> Case {
        let s = &self.case.soil;
        Case {
            soil: Soil {
                cohesion: self.lower.cohesion,
                friction_angle: self.lower.friction_angle,
                unit_weight: self.lower.unit_weight,
                overburden: s.overburden + s.unit_weight * buried,
                base_adhesion: 0.0,
            },
            ..self.case
        }
    }

    /// Perimeter of the effective area over the area, 1/m.
    fn perimeter_over_area(&self) -> Real {
        let f = &self.case.footing;
        2.0 * (1.0 + f.width / f.length) / f.width
    }
}
