//! Water, surcharges, anchors and the tension crack.
use super::{finite, friction_angle, invalid, not_negative, positive, Point};
use engine_core::math;
use engine_core::{EResult, Real};

/// How the water line gives the pore pressure below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaterPressure {
    /// The line is piezometric: the head is the vertical distance to it. Exact for still water,
    /// and safe under a phreatic line that goes down toward the toe.
    Piezometric,
    /// The line is a phreatic surface with flow parallel to it: the head is that distance times
    /// `cos²` of the inclination of the line above the point.
    ParallelFlow,
}

/// Groundwater, and the water that stands on the ground where the line is above the surface.
///
/// Standing water pushes on the surface of the ground, vertical faces included. There is no
/// suction above the line.
#[derive(Clone, Debug, PartialEq)]
pub struct Water {
    /// Water line, with increasing `x`, from side to side of the ground or beyond.
    pub line: Vec<Point>,
    /// Unit weight, N/m³.
    pub unit_weight: Real,
    /// Pore pressure below the line.
    pub pressure: WaterPressure,
}

impl Water {
    /// Checks the data against the sides of the ground.
    pub(super) fn check(&self, range: [Real; 2], tolerance: Real) -> EResult<()> {
        positive(self.unit_weight, "unit weight of the water (N/m³)")?;
        for p in &self.line {
            finite(p[0], "x of the water line (m)")?;
            finite(p[1], "y of the water line (m)")?;
        }
        let covers = match (self.line.first(), self.line.last()) {
            (Some(a), Some(b)) => a[0] <= range[0] + tolerance && b[0] >= range[1] - tolerance,
            _ => false,
        };
        if !covers || self.line.windows(2).any(|p| p[1][0] <= p[0][0]) {
            return Err(invalid(format!(
                "give the water line with increasing x, from {} m or less to {} m or more.",
                range[0], range[1]
            )));
        }
        Ok(())
    }

    /// Level and slope of the line at `x`; the ends extend it.
    pub(super) fn at(&self, x: Real) -> (Real, Real) {
        let last = self.line.len() - 1;
        let i = self.line.partition_point(|p| p[0] <= x).clamp(1, last);
        let (p, q) = (self.line[i - 1], self.line[i]);
        let slope = (q[1] - p[1]) / (q[0] - p[0]);
        (p[1] + slope * (x - p[0]), slope)
    }

    /// Pore pressure at a point below the line, never negative.
    pub(super) fn pore_pressure(&self, x: Real, y: Real) -> Real {
        let (level, slope) = self.at(x);
        let head = match self.pressure {
            WaterPressure::Piezometric => level - y,
            WaterPressure::ParallelFlow => (level - y) / (1.0 + slope * slope),
        };
        self.unit_weight * head.max(0.0)
    }
}

/// Vertical load on the surface, uniform per metre of horizontal width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surcharge {
    /// Left end, m.
    pub from: Real,
    /// Right end, m.
    pub to: Real,
    /// Downward pressure, Pa, not negative.
    pub pressure: Real,
}

impl Surcharge {
    /// Checks the data against the sides of the ground.
    pub(super) fn check(&self, range: [Real; 2]) -> EResult<()> {
        finite(self.from, "left end of a surcharge (m)")?;
        finite(self.to, "right end of a surcharge (m)")?;
        not_negative(self.pressure, "surcharge (Pa)")?;
        if self.to <= self.from {
            return Err(invalid(
                "a surcharge must end to the right of where it starts.",
            ));
        }
        if self.to <= range[0] || self.from >= range[1] {
            return Err(invalid(format!(
                "the surcharge from {} m to {} m is off the ground, which goes from {} m to {} m.",
                self.from, self.to, range[0], range[1]
            )));
        }
        Ok(())
    }
}

/// How the force of an anchor enters the equilibrium.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// The whole force acts, whatever the factor of safety: a prestressed anchor.
    Active,
    /// The force is divided by the factor of safety, like the strength of the soil: a nail or an
    /// anchor that only pulls when the ground moves.
    Passive,
}

/// Grouted length at the far end of an anchor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bond {
    /// Length, m, measured from the end back.
    pub length: Real,
    /// Pull-out resistance per metre of bond, N/m per metre of slope.
    pub resistance: Real,
}

/// Anchor or nail that crosses the slip surface.
///
/// It pulls from its head toward its end, with the force applied where it crosses the slip
/// surface. It does nothing if its head is not in the mass or its end is not beyond the surface.
///
/// There it gives the least of three: its tendon; the bond beyond the surface, which would pull
/// out; and its head with the bond before the surface, from which the mass would slip off. They
/// make the usual envelope of a nail: up from its head, level, and down to its end. A layer of
/// geogrid is an anchor too, bonded along its whole length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    /// Point where it holds the mass.
    pub head: Point,
    /// Far end.
    pub end: Point,
    /// Force of the tendon, N/m, not negative: that of one anchor over their spacing.
    pub force: Real,
    /// Limits the force to the bond beyond the slip surface; `None` if the end holds it all.
    pub bond: Option<Bond>,
    /// What its head and the facing hold, N/m, not negative; `None` if they hold it all.
    pub head_strength: Option<Real>,
    /// How the force enters the equilibrium.
    pub action: Action,
}

impl Anchor {
    pub(super) fn length(&self) -> Real {
        math::hypot(self.end[0] - self.head[0], self.end[1] - self.head[1])
    }

    pub(super) fn check(&self) -> EResult<()> {
        for v in self.head.into_iter().chain(self.end) {
            finite(v, "coordinate of an anchor (m)")?;
        }
        positive(self.length(), "length of an anchor (m)")?;
        not_negative(self.force, "force of an anchor (N/m)")?;
        if let Some(head) = self.head_strength {
            not_negative(head, "strength of the head of an anchor (N/m)")?;
        }
        if let Some(bond) = self.bond {
            positive(bond.length, "bond length of an anchor (m)")?;
            not_negative(bond.resistance, "bond resistance of an anchor (N/m²)")?;
            if bond.length > self.length() * (1.0 + 1e-9) {
                return Err(invalid("the bond of an anchor is longer than the anchor."));
            }
        }
        Ok(())
    }

    /// Force it can give when `beyond` metres lie past the slip surface, and what limits it.
    pub(super) fn available(&self, beyond: Real) -> (Real, Limit) {
        let held = |b: Bond| b.resistance * beyond.min(b.length);
        let before = |b: Bond| b.resistance * (b.length - beyond).max(0.0);
        let mut least = (self.force, Limit::Tendon);
        let bond = self.bond.map(|b| (held(b), Limit::Pullout));
        let head = self.head_strength;
        let head = head.map(|h| (h + self.bond.map_or(0.0, before), Limit::Head));
        for other in [bond, head].into_iter().flatten() {
            if other.0 < least.0 {
                least = other;
            }
        }
        least
    }
}

/// What limits the force of an [`Anchor`] at a slip surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    /// It breaks.
    Tendon,
    /// The bond beyond the surface pulls out.
    Pullout,
    /// The mass slips off the head and the bond before the surface.
    Head,
}

/// Force of an [`Anchor`] that crosses a slip surface, before the factor of safety.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    /// Place of the anchor in [`Slope::anchors`](super::Slope::anchors).
    pub anchor: usize,
    /// N/m.
    pub force: Real,
    /// What limits it.
    pub limit: Limit,
    /// Length past the slip surface, m.
    pub beyond: Real,
}

/// Vertical crack that ends the slip surface uphill, where the ground above it is this deep.
/// Uphill of the crack nothing holds or pushes the mass, except the water in the crack.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crack {
    /// Depth, m.
    pub depth: Real,
    /// Height of the water in it, from its bottom, m, between zero and the depth.
    pub water: Real,
    /// Unit weight of that water, N/m³.
    pub water_unit_weight: Real,
}

impl Crack {
    pub(super) fn check(&self) -> EResult<()> {
        positive(self.depth, "depth of the crack (m)")?;
        not_negative(
            self.water_unit_weight,
            "unit weight of the water in the crack (N/m³)",
        )?;
        if not_negative(self.water, "height of the water in the crack (m)")? > self.depth {
            return Err(invalid("the water in the crack is deeper than the crack."));
        }
        Ok(())
    }
}

/// Depth, m, to which cohesion holds the ground up in the active state of Rankine, with the
/// strength reduced by a factor of safety: `2·cd/(γ·tan(45° − φd/2))`, `cd = c/F`,
/// `tan φd = tan φ/F`. A usual depth for a [`Crack`]; the critical one gives the lowest factor.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a negative cohesion, a
/// friction angle outside `[0, π/2)`, or a unit weight or factor that is not positive.
pub fn rankine_crack_depth(
    cohesion: Real,
    angle: Real,
    unit_weight: Real,
    factor: Real,
) -> EResult<Real> {
    let c = not_negative(cohesion, "cohesion (Pa)")? / positive(factor, "factor of safety")?;
    let phi = math::atan(math::tan(friction_angle(angle)?) / factor);
    let gamma = positive(unit_weight, "unit weight (N/m³)")?;
    finite(
        2.0 * c / (gamma * math::tan(std::f64::consts::FRAC_PI_4 - phi / 2.0)),
        "depth of the crack (m)",
    )
}
