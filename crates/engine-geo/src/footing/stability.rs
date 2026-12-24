//! Overturning about the edges of the convex hull, sliding, and uplift. Each check returns
//! demand and resistance; the caller factors the inputs and decides what margin is enough.
use super::{finite, invalid, Load, Plan, Point};
use engine_core::math;
use engine_core::{EResult, Real};

/// Moments of the actions about one edge of the convex hull, N·m, neither negative.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeMoments {
    /// First end of the edge; the plan is to its left, looking toward `to`.
    pub from: Point,
    /// Second end of the edge.
    pub to: Point,
    /// Sum of the moments of the actions that hold the footing down on this edge.
    pub resisting: Real,
    /// Sum of the moments of the actions that tip it outward over this edge.
    pub overturning: Real,
}

/// Friction at the base.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Friction {
    /// Coefficient μ, not negative.
    Coefficient(Real),
    /// Angle δ, rad, in `[0, π/2)`; μ = tan δ.
    Angle(Real),
}

/// Data of a sliding check, as the caller has factored them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlidingInput {
    /// Horizontal force on the base, `[Hx, Hy]`, N.
    pub horizontal: [Real; 2],
    /// Vertical force that presses the base, N, not negative.
    pub normal: Real,
    /// Friction at the base.
    pub friction: Friction,
    /// Adhesion, Pa, not negative.
    pub adhesion: Real,
    /// Area where adhesion acts, m², not negative: the contact or the effective area.
    pub adhesion_area: Real,
    /// Passive resistance in front of the footing, N, not negative; `None` without it.
    pub passive: Option<Real>,
}

/// Result of [`sliding`], N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sliding {
    /// Magnitude of the horizontal force.
    pub demand: Real,
    /// μ times the normal force.
    pub friction: Real,
    /// Adhesion times its area.
    pub adhesion: Real,
    /// Passive resistance, zero without it.
    pub passive: Real,
    /// Sum of friction, adhesion, and passive resistance.
    pub resistance: Real,
}

/// Result of [`Plan::uplift`], N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Uplift {
    /// Buoyancy plus the other upward forces.
    pub demand: Real,
    /// Water pressure at the base times the area of the plan.
    pub buoyancy: Real,
    /// Weight that holds the footing down.
    pub resistance: Real,
}

fn not_negative(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? < 0.0 {
        return Err(invalid(format!("Footing: {name} must not be negative.")));
    }
    Ok(value)
}

impl Plan {
    /// Moments of the actions about each edge of the convex hull, in the order of
    /// [`Plan::hull`]: the edge from vertex `i` to vertex `i + 1`. Here `n` may be negative, as
    /// for an upward force. An action adds its whole moment about the edge to `resisting` or to
    /// `overturning`, as its sign says, so give apart the parts that are factored apart (the
    /// weight, the vertical load of the column, its moment and horizontal force), already
    /// factored.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for no actions.
    pub fn overturning(&self, actions: &[Load]) -> EResult<Vec<EdgeMoments>> {
        if actions.is_empty() {
            return Err(invalid("Footing overturning: give at least one action."));
        }
        for action in actions {
            action.check()?;
        }
        let n = self.hull.len();
        let edges = (0..n).map(|i| {
            let (from, to) = (self.hull[i], self.hull[(i + 1) % n]);
            let length = math::hypot(to[0] - from[0], to[1] - from[1]);
            let t = [(to[0] - from[0]) / length, (to[1] - from[1]) / length];
            let (mut resisting, mut overturning) = (0.0, 0.0);
            for a in actions {
                // Distance of the point inside the edge, and moment about it, restoring positive.
                let inside = t[0] * (a.about[1] - from[1]) - t[1] * (a.about[0] - from[0]);
                let moment = a.n * inside - (t[0] * a.mx + t[1] * a.my);
                if moment >= 0.0 {
                    resisting += moment;
                } else {
                    overturning -= moment;
                }
            }
            EdgeMoments {
                from,
                to,
                resisting,
                overturning,
            }
        });
        let edges: Vec<EdgeMoments> = edges.collect();
        for e in &edges {
            finite(e.resisting, "resisting moment (N·m)")?;
            finite(e.overturning, "overturning moment (N·m)")?;
        }
        Ok(edges)
    }

    /// Weight against buoyancy on the base, `water_pressure` × area, plus other upward forces
    /// `pull` such as a column in tension. Assumes the water pushes on the whole plan at the
    /// level of the base.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for negative ones.
    pub fn uplift(&self, weight: Real, water_pressure: Real, pull: Real) -> EResult<Uplift> {
        let weight = not_negative(weight, "weight (N)")?;
        let water = not_negative(water_pressure, "water pressure at the base (Pa)")?;
        let pull = not_negative(pull, "upward force (N)")?;
        let buoyancy = finite(water * self.area, "buoyancy (N)")?;
        Ok(Uplift {
            demand: finite(buoyancy + pull, "uplift demand (N)")?,
            buoyancy,
            resistance: weight,
        })
    }
}

/// Horizontal force against friction, adhesion, and passive resistance at the base.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for negative values or a
/// friction angle outside `[0, π/2)`.
pub fn sliding(input: &SlidingInput) -> EResult<Sliding> {
    let [hx, hy] = input.horizontal;
    finite(hx, "horizontal force Hx (N)")?;
    finite(hy, "horizontal force Hy (N)")?;
    let normal = not_negative(input.normal, "normal force (N)")?;
    let mu = match input.friction {
        Friction::Coefficient(mu) => not_negative(mu, "friction coefficient")?,
        Friction::Angle(delta) => {
            let delta = not_negative(delta, "friction angle (rad)")?;
            if delta >= core::f64::consts::FRAC_PI_2 {
                return Err(invalid("Footing: the friction angle must be below π/2."));
            }
            math::tan(delta)
        }
    };
    let adhesion = not_negative(input.adhesion, "adhesion (Pa)")?
        * not_negative(input.adhesion_area, "adhesion area (m²)")?;
    let passive = match input.passive {
        Some(p) => not_negative(p, "passive resistance (N)")?,
        None => 0.0,
    };
    let friction = mu * normal;
    Ok(Sliding {
        demand: finite(math::hypot(hx, hy), "horizontal force (N)")?,
        friction: finite(friction, "friction (N)")?,
        adhesion: finite(adhesion, "adhesion force (N)")?,
        passive,
        resistance: finite(friction + adhesion + passive, "sliding resistance (N)")?,
    })
}
