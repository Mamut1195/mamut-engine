//! Anchors in concrete: what their tensions and shears ask of the steel and of the concrete.
//!
//! [`crate::contact`] gives the tension of each anchor of a base plate and [`transfer`] shares
//! the shear among friction, lugs, and anchors. Here [`Anchorage`] compares those forces with
//! the bodies of concrete that they can tear out, [`steel`] with the rods, and [`lug`] with a
//! shear lug.
//!
//! Bodies are pyramids: from each anchor they spread `spread` for each unit of depth. Their
//! projected areas are exact for any place of the anchors and any outline of the concrete, with
//! overlaps, edges, corners, and thickness. Anchors whose bodies overlap work as a group, and its
//! eccentricity comes from the forces. Every empirical number is data of the caller: the
//! coefficients of a power law, the least edge factor, and the factor of safety. A coefficient
//! goes with forces in N, lengths in m, and stresses in Pa.
//!
//! ```
//! use engine_connections::anchorage::{Anchorage, Breakout, Concrete, Limit};
//! use engine_connections::Plate;
//! // One anchor 0.2 m deep, 0.1 m from an edge of a large block.
//! let block = Plate::new(vec![[-0.1, -2.0], [4.0, -2.0], [4.0, 2.0], [-0.1, 2.0]], 1.0)?;
//! let breakout = Breakout {
//!     coefficient: 316.0, depth_exponent: 1.5, spread: 1.5, edge_factor: 0.7,
//!     cracking_factor: 1.0, factor: 0.7, splitting_distance: None, narrow: false,
//! };
//! let concrete = Concrete { block, strength: 28e6, strength_exponent: 0.5 };
//! let anchorage = Anchorage { breakout: Some(breakout), ..Anchorage::new(concrete, 0.2) };
//! let checks = anchorage.checks(&[[0.0, 0.0]], &[40e3], &[[0.0, 0.0]])?;
//! assert_eq!(checks[0].limit, Limit::BreakoutTension);
//! let body = checks[0].body.unwrap();
//! assert!((body.area - (0.1 + 0.3) * 0.6).abs() < 1e-12);
//! assert!((body.edge_factor - (0.7 + 0.3 * 0.1 / 0.3)).abs() < 1e-12);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
mod area;
mod bars;
pub mod lug;
mod shear;
pub mod steel;
mod tension;
pub mod transfer;

pub use bars::{Reinforcement, ShearBars, Taken, TensionBars};
pub use shear::{Edge, EdgeBreakout, EdgeLaw, Rows};
pub use tension::{Blowout, Bond, Breakout, Pullout};

use crate::model::{Plate, Point};
use crate::shares::combined;
use crate::{finite, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// What a [`Check`] compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    /// Tension of a rod, with its prying.
    AnchorTension,
    /// Shear of a rod.
    AnchorShear,
    /// Bending of a rod by a shear away from the concrete.
    AnchorBending,
    /// Tension, bending, and shear of a rod at once.
    AnchorCombined,
    /// Cone that a group in tension tears out.
    BreakoutTension,
    /// Bearing of the head of an anchor, or its slip.
    Pullout,
    /// Side of the concrete that deep heads near an edge burst.
    SideBlowout,
    /// Bond of the group.
    Bond,
    /// Edge that a group in shear breaks.
    BreakoutShear,
    /// Cone that a group in shear pries out behind it.
    Pryout,
    /// Bars that take the tension in place of the cone. The index is that of the anchor, or that of
    /// the bar when the anchors share them.
    ReinforcementTension,
    /// Bars that take the shear in place of the edge. The index is that of their direction.
    ReinforcementShear,
    /// Tension and shear of the anchors at once.
    Interaction,
    /// Friction under the plate, when nothing else takes shear.
    Friction,
    /// Pressure of the concrete on a lug.
    LugBearing,
    /// Bending of a lug at the plate.
    LugBending,
    /// Shear of a lug.
    LugShear,
    /// Bending and shear of a lug at once.
    LugCombined,
    /// Edge that a lug breaks.
    LugBreakout,
}

/// Quantity of the demand and the strength of a [`Check`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quantity {
    /// N.
    Force,
    /// N·m.
    Moment,
    /// Without unit: the strength is 1.
    Ratio,
}

/// Body of concrete that a group tears out, and how its strength is made: `single × area /
/// full_area` times the four factors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// Projected area, m².
    pub area: Real,
    /// That of one anchor far from edges, m².
    pub full_area: Real,
    /// Strength of that anchor, N, with its cracking and safety factors.
    pub single: Real,
    /// Depth, or distance to the edge, that the strength uses, m.
    pub reach: Real,
    /// Distance from the center of the anchors to the resultant of their forces, m: along x and
    /// y, or along the edge and 0.
    pub eccentricity: Point,
    /// Of the eccentricity.
    pub eccentricity_factor: Real,
    /// Of an edge or corner.
    pub edge_factor: Real,
    /// Of splitting.
    pub splitting_factor: Real,
    /// Of a thin member.
    pub thickness_factor: Real,
}

impl Body {
    /// Strength of the body, N.
    pub fn strength(&self) -> Real {
        self.single * self.area / self.full_area
            * self.eccentricity_factor
            * self.edge_factor
            * self.splitting_factor
            * self.thickness_factor
    }
}

/// Demand and strength of one limit.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// What it compares.
    pub limit: Limit,
    /// Place of the anchor, of the side of the concrete, or of the lug.
    pub index: Option<usize>,
    /// Anchors of the group, by their places.
    pub anchors: Vec<usize>,
    /// Of the demand and the strength.
    pub quantity: Quantity,
    /// Force or moment that acts.
    pub demand: Real,
    /// That it resists.
    pub strength: Real,
    /// How the strength of a body is made.
    pub body: Option<Body>,
}

impl Check {
    pub(crate) fn new(limit: Limit, index: usize, quantity: Quantity, of: [Real; 2]) -> Self {
        Self {
            limit,
            index: Some(index),
            anchors: vec![],
            quantity,
            demand: of[0],
            strength: of[1],
            body: None,
        }
    }

    fn of_body(limit: Limit, index: Option<usize>, demand: Real, body: Body) -> Self {
        Self {
            limit,
            index,
            anchors: vec![],
            quantity: Quantity::Force,
            demand,
            strength: body.strength(),
            body: Some(body),
        }
    }

    fn with(mut self, anchors: Vec<usize>) -> Self {
        self.anchors = anchors;
        self
    }

    /// Demand over strength: up to 1 it resists.
    pub fn utilization(&self) -> Real {
        self.demand / self.strength
    }
}

/// The check that uses most of each limit, in the order in which the limits appear.
pub fn worst(checks: Vec<Check>) -> Vec<Check> {
    let mut found: Vec<Check> = Vec::new();
    for check in checks {
        match found.iter_mut().find(|c| c.limit == check.limit) {
            Some(own) if check.utilization() > own.utilization() => *own = check,
            Some(_) => {}
            None => found.push(check),
        }
    }
    found
}

/// Block that holds the anchors.
#[derive(Clone, Debug, PartialEq)]
pub struct Concrete {
    /// Its outline, in the axes of the plate, and its thickness.
    pub block: Plate,
    /// Compressive strength, Pa.
    pub strength: Real,
    /// Exponent of that strength in the laws that tear concrete: 0.5 is common.
    pub strength_exponent: Real,
}

impl Concrete {
    fn check(&self) -> EResult<()> {
        positive(self.strength, "concrete strength (Pa)")?;
        not_negative(self.strength_exponent, "exponent of the concrete strength").map(|_| ())
    }

    /// `strength ^ strength_exponent`.
    fn tearing(&self) -> Real {
        math::powf(self.strength, self.strength_exponent)
    }
}

/// Cone behind the anchors: `coefficient` times the cone in tension of the same anchors, without
/// the `factor` of that one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pryout {
    /// Shear over tension.
    pub coefficient: Real,
    /// Any other factor, as that of safety.
    pub factor: Real,
}

/// Use of tension and shear at once: `(tensionᵉ + shearᵉ) / limit`, to the power `1/e`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interaction {
    /// Exponent, at least 1.
    pub exponent: Real,
    /// Largest sum: 1 unless the code allows more.
    pub limit: Real,
    /// Share of a strength up to which it does not disturb the other one.
    pub ignored: Real,
}

impl Interaction {
    fn check(&self) -> EResult<()> {
        combined(&[1.0], self.exponent)?;
        if finite(self.limit, "limit of the interaction")? < 1.0 {
            return Err(invalid("The limit of the interaction is at least 1."));
        }
        not_negative(self.ignored, "share that the interaction ignores").map(|_| ())
    }

    /// The check of the largest share in tension and in shear; `None` if one is small.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn of(&self, tension: Real, shear: Real) -> EResult<Option<Check>> {
        self.check()?;
        if tension <= self.ignored || shear <= self.ignored {
            return Ok(None);
        }
        let used = combined(&[tension, shear], self.exponent)?;
        Ok(Some(Check {
            limit: Limit::Interaction,
            index: None,
            anchors: vec![],
            quantity: Quantity::Ratio,
            demand: used / math::powf(self.limit, 1.0 / self.exponent),
            strength: 1.0,
            body: None,
        }))
    }
}

/// Equal anchors in concrete. Only the limits that are given are compared.
#[derive(Clone, Debug, PartialEq)]
pub struct Anchorage {
    /// Where they are.
    pub concrete: Concrete,
    /// From the surface to what bears on the concrete, m.
    pub depth: Real,
    /// Cone in tension.
    pub breakout: Option<Breakout>,
    /// Head or slip of each anchor.
    pub pullout: Option<Pullout>,
    /// Burst of the side.
    pub blowout: Option<Blowout>,
    /// Bond.
    pub bond: Option<Bond>,
    /// Edge in shear, and the rows that break it.
    pub edge: Option<(EdgeBreakout, Rows)>,
    /// Cone in shear. It needs `breakout`, `bond`, or both.
    pub pryout: Option<Pryout>,
    /// Bars in place of concrete. With those in tension, `breakout` only serves `pryout`; those in
    /// shear leave to `edge` the shear that is not in their directions.
    pub reinforcement: Option<Reinforcement>,
}

impl Anchorage {
    /// Anchors without any limit yet.
    pub fn new(concrete: Concrete, depth: Real) -> Self {
        Self {
            concrete,
            depth,
            breakout: None,
            pullout: None,
            blowout: None,
            bond: None,
            edge: None,
            pryout: None,
            reinforcement: None,
        }
    }

    /// Checks the data for anchors at some places.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, an anchor out of the concrete or
    /// deeper than it, or a pryout without a cone or a bond.
    pub fn check(&self, at: &[Point]) -> EResult<()> {
        self.concrete.check()?;
        positive(self.depth, "depth of the anchors (m)")?;
        if self.depth > self.concrete.block.thickness() {
            return Err(invalid("The anchors are deeper than the concrete."));
        }
        for (i, p) in at.iter().enumerate() {
            if !self.concrete.block.contains(*p) {
                return Err(invalid(format!(
                    "Anchor {i} is outside the concrete; move it or enlarge the concrete."
                )));
            }
        }
        if let Some(own) = &self.breakout {
            own.check()?;
        }
        if let Some(own) = &self.pullout {
            own.strength(self.concrete.strength)?;
        }
        if let Some(own) = &self.blowout {
            own.check()?;
        }
        if let Some(own) = &self.bond {
            own.check()?;
        }
        if let Some((own, _)) = &self.edge {
            own.check()?;
        }
        if let Some(own) = &self.reinforcement {
            own.check(at)?;
        }
        if let Some(own) = &self.pryout {
            positive(own.coefficient, "coefficient of the pryout")?;
            positive(own.factor, "factor of the pryout")?;
            if self.breakout.is_none() && self.bond.is_none() {
                return Err(invalid(
                    "Pryout takes the cone of the anchors in tension; give their breakout or bond.",
                ));
            }
        }
        Ok(())
    }

    /// Every limit under the tension and the shear of each anchor, N, for every group, side, and
    /// anchor with force. [`worst`] keeps one of each.
    ///
    /// # Errors
    /// As [`Self::check`], and `ENG-E-0010` for lists of different lengths or a negative
    /// tension.
    pub fn checks(&self, at: &[Point], tensions: &[Real], shears: &[Point]) -> EResult<Vec<Check>> {
        self.check(at)?;
        if tensions.len() != at.len() || shears.len() != at.len() {
            return Err(invalid("Give one tension and one shear for each anchor."));
        }
        for tension in tensions {
            not_negative(*tension, "anchor tension (N)")?;
        }
        let mut sizes = Vec::with_capacity(shears.len());
        for shear in shears {
            let size = math::hypot(shear[0], shear[1]);
            sizes.push(finite(size, "anchor shear (N)")?);
        }
        let mut found = self.in_tension(at, tensions);
        let taken = self.reinforcement.as_ref();
        let taken = taken.map(|own| Ok((own, own.take(at, tensions, shears)?)));
        let taken = taken.transpose()?;
        let left = taken.as_ref().map_or(shears, |(_, taken)| &taken.left);
        if let Some((edge, rows)) = &self.edge {
            found.extend(edge.of_anchors(&self.concrete, at, left, *rows));
        }
        if let Some((own, taken)) = &taken {
            found.extend(own.checks(tensions, taken));
        }
        if let Some(pryout) = &self.pryout {
            let scale = |factor: Real| pryout.coefficient * pryout.factor / factor;
            let cones = self.cones(at, &sizes).into_iter();
            found.extend(cones.map(|(factor, anchors, demand, mut body)| {
                body.single *= scale(factor);
                Check::of_body(Limit::Pryout, None, demand, body).with(anchors)
            }));
        }
        Ok(found)
    }
}
