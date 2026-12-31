//! What a section is made of: concrete zones and bars, each with its material.
use super::joined::{strain, Joined};
use super::local::{Local, SlenderWalls, WallCheck};
use super::material::{Concrete, Steel};
use super::shape::{Bar, Shape};
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Concrete zones and reinforcement. Strength and service state are computed from it.
///
/// ```
/// use engine_design::section::*;
/// let cover = Concrete::parabola(20e6, 0.002, 2.0)?;
/// let core = Concrete::parabola(26e6, 0.004, 2.0)?;
/// let section = Section::new(Shape::rectangle(0.4, 0.6)?, cover)
///     .with_region(Shape::rectangle(0.3, 0.5)?, core)?
///     .with_bars(Bar::rectangle(0.4, 0.6, 0.06, 2, 2, 5e-4)?, Steel::elastic_plastic(200e9, 420e6)?)?;
/// assert_eq!(section.bars().count(), 4);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Section {
    /// The outline first, and then the zones that replace part of its concrete.
    pub(super) zones: Vec<(Shape, Concrete)>,
    pub(super) steels: Vec<Steel>,
    pub(super) bars: Vec<Placed>,
    /// Profiles and concrete cast later.
    pub(super) joined: Vec<Joined>,
}

/// Bar with the index of its steel and the concrete it takes the place of.
#[derive(Clone, Copy, Debug)]
pub(super) struct Placed {
    pub bar: Bar,
    pub steel: usize,
    pub host: Host,
    /// Strain when the plane of the section is zero.
    pub initial: Real,
    /// Stress of steel without bond, which the section does not change.
    pub fixed: Option<Real>,
}

/// Concrete around a bar.
#[derive(Clone, Copy, Debug)]
pub(super) enum Host {
    /// Index of a zone.
    Zone(usize),
    /// Index of a joined part.
    Joined(usize),
}

impl Section {
    /// Section of one concrete, still without bars.
    pub fn new(shape: Shape, concrete: Concrete) -> Self {
        Self {
            zones: vec![(shape, concrete)],
            steels: Vec::new(),
            bars: Vec::new(),
            joined: Vec::new(),
        }
    }

    /// Puts another concrete in part of the section, such as a confined core or a topping.
    ///
    /// # Errors
    /// `ENG-E-0010` when the region leaves the outline, covers a hole, or overlaps another.
    pub fn with_region(mut self, shape: Shape, concrete: Concrete) -> EResult<Self> {
        if !self.zones[0].0.holds(&shape) {
            return Err(invalid(
                "A region must be inside the outline and cannot cover a hole.",
            ));
        }
        if self.zones[1..]
            .iter()
            .any(|(other, _)| other.overlaps(&shape))
        {
            return Err(invalid("The regions of a section cannot overlap."));
        }
        self.zones.push((shape, concrete));
        self.settle()?;
        Ok(self)
    }

    /// Adds bars of one steel; call it again for bars of another.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or a bar outside the concrete.
    pub fn with_bars(self, bars: Vec<Bar>, steel: Steel) -> EResult<Self> {
        self.with_steel(bars, steel, [0.0; 3], None)
    }

    /// Adds steel with bond that already has a strain when the section has none, such as a
    /// tendon. `initial` is that at the origin, κy, and κz: a tendon has `[ε, 0, 0]`, with the
    /// strain that [`Steel::strain_at`] gives for its stress.
    ///
    /// # Errors
    /// As [`Self::with_bars`].
    pub fn with_tendons(self, bars: Vec<Bar>, steel: Steel, initial: [Real; 3]) -> EResult<Self> {
        for value in initial {
            finite(value, "initial strain")?;
        }
        self.with_steel(bars, steel, initial, None)
    }

    /// Adds tendons without bond: their `stress`, Pa, does not depend on the section.
    ///
    /// # Errors
    /// As [`Self::with_bars`].
    pub fn with_unbonded(self, bars: Vec<Bar>, stress: Real) -> EResult<Self> {
        positive(stress, "tendon stress (Pa)")?;
        // The curve is not used.
        let steel = Steel::elastic_plastic(1.0, stress)?;
        self.with_steel(bars, steel, [0.0; 3], Some(stress))
    }

    /// Adds structural steel, inside the concrete or beside it. `initial` is its strain at the
    /// origin, κy, and κz when the strains of the section are zero, as in a beam that carried
    /// the wet slab.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values that are not finite, or a shape that crosses
    /// the outline, a region, a bar, or another profile.
    pub fn with_profile(self, shape: Shape, steel: &Steel, initial: [Real; 3]) -> EResult<Self> {
        self.with_joined(Joined::profile(shape, steel, initial))
    }

    /// Adds concrete beside the outline with a strain of its own, such as a slab cast on a
    /// beam that already works: `initial` is the opposite of the strains of the section then,
    /// less what the concrete would shrink alone. It needs a curve, not a stress block, here
    /// and in the outline.
    ///
    /// # Errors
    /// As [`Self::with_profile`].
    pub fn with_addition(
        self,
        shape: Shape,
        concrete: Concrete,
        initial: [Real; 3],
    ) -> EResult<Self> {
        self.with_joined(Joined::concrete(shape, concrete, initial))
    }

    /// Limits the axial force that the last profile or addition takes from the rest to what its
    /// connection resists, N: beyond it the part slips and keeps the curvature. Only for
    /// strength, with connectors that keep their force while they slip.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a force that is not finite and positive, or without
    /// a part.
    pub fn with_connection(mut self, force: Real) -> EResult<Self> {
        positive(force, "connection force (N)")?;
        let last = self.joined.last_mut();
        let last =
            last.ok_or_else(|| invalid("A connection needs a profile or an addition before it."))?;
        last.connection = Some(force);
        Ok(self)
    }

    /// Lets walls of the last profile buckle: in strength, what buckles of each one does not
    /// work. The modulus of the steel is the start of its curve.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, a wall that is not of the
    /// profile, or without a profile.
    pub fn with_slender_walls(mut self, walls: &SlenderWalls) -> EResult<Self> {
        let last = self.joined.last_mut().filter(|part| part.steel);
        let last = last.ok_or_else(|| invalid("Walls that buckle need a profile before them."))?;
        last.local = Some(Local::new(walls, last.shape(), last.curve())?);
        Ok(self)
    }

    /// Walls of all the profiles that are compressed with some strains of the section.
    pub(super) fn walls(&self, strains: [Real; 3], buckled: bool) -> Vec<WallCheck> {
        let profiles = self.joined.iter().filter(|part| part.steel).enumerate();
        let each = profiles.flat_map(|(i, part)| {
            let mut walls = part.walls(strains, buckled);
            walls.iter_mut().for_each(|wall| wall.place[0] = i);
            walls
        });
        each.collect()
    }

    fn with_joined(mut self, part: Joined) -> EResult<Self> {
        for value in part.initial {
            finite(value, "initial strain")?;
        }
        if self
            .joined
            .iter()
            .any(|other| other.shape().overlaps(part.shape()))
        {
            return Err(invalid(
                "The profiles and additions of a section cannot overlap.",
            ));
        }
        self.joined.push(part);
        self.settle()?;
        Ok(self)
    }

    /// Finds the concrete that each bar and profile takes the place of.
    fn settle(&mut self) -> EResult<()> {
        for i in 0..self.joined.len() {
            let shape = self.joined[i].shape();
            let mut within = None;
            for (z, (zone, _)) in self.zones.iter().enumerate() {
                if zone.overlaps(shape) {
                    if !self.joined[i].steel || !zone.holds(shape) {
                        return Err(invalid(
                            "A profile must be all inside or all outside the outline and each region, and an addition, outside.",
                        ));
                    }
                    within = Some(z);
                }
            }
            self.joined[i].within = within;
        }
        for i in 0..self.bars.len() {
            let host = self.host([self.bars[i].bar.y, self.bars[i].bar.z]);
            self.bars[i].host = host.ok_or_else(|| {
                invalid(format!(
                    "Bar {i} is outside the concrete, in a hole, or in a profile."
                ))
            })?;
        }
        Ok(())
    }

    fn with_steel(
        mut self,
        bars: Vec<Bar>,
        steel: Steel,
        initial: [Real; 3],
        fixed: Option<Real>,
    ) -> EResult<Self> {
        for bar in bars {
            positive(bar.area, "bar area (m²)")?;
            finite(bar.y, "bar y (m)")?;
            finite(bar.z, "bar z (m)")?;
            let host = self.host([bar.y, bar.z]).ok_or_else(|| {
                invalid(format!(
                    "Bar {} is outside the concrete or in a hole.",
                    self.bars.len()
                ))
            })?;
            self.bars.push(Placed {
                bar,
                steel: self.steels.len(),
                host,
                initial: strain(initial, [bar.y, bar.z]),
                fixed,
            });
        }
        self.steels.push(steel);
        Ok(self)
    }

    /// The same section with the origin at the centroid of its outline, where the analysis
    /// puts the axis of the member.
    pub fn centered(mut self) -> Self {
        let [y, z] = self.zones[0].0.properties().centroid;
        for (shape, _) in &mut self.zones {
            shape.shift([-y, -z]);
        }
        for part in &mut self.joined {
            part.shift([-y, -z]);
        }
        for placed in &mut self.bars {
            placed.bar.y -= y;
            placed.bar.z -= z;
        }
        self
    }

    /// The concrete outline.
    pub fn shape(&self) -> &Shape {
        &self.zones[0].0
    }

    /// Height of the middle between the lowest and the highest point of its outline.
    pub fn middle(&self) -> Real {
        let heights = || self.shape().edges().map(|(a, _)| a[1]);
        let low = heights().fold(Real::INFINITY, Real::min);
        let high = heights().fold(Real::NEG_INFINITY, Real::max);
        (low + high) / 2.0
    }

    /// The bars, in the order given.
    pub fn bars(&self) -> impl ExactSizeIterator<Item = Bar> + '_ {
        self.bars.iter().map(|placed| placed.bar)
    }

    /// Whether something in it resists tension.
    pub fn has_steel(&self) -> bool {
        !self.bars.is_empty() || self.joined.iter().any(|part| part.steel)
    }

    pub(super) fn checked(self) -> EResult<Self> {
        if !self.has_steel() {
            return Err(invalid("The section needs at least one bar or profile."));
        }
        let block = |c: &Concrete| c.as_block().is_some();
        let later = |part: &Joined| !part.steel;
        if self.joined.iter().any(later)
            && (self.zones.iter().any(|(_, c)| block(c))
                || self.joined.iter().any(|part| block(part.curve())))
        {
            return Err(invalid(
                "A section with concrete cast later needs curves of stress against strain: a block depends on one neutral axis.",
            ));
        }
        Ok(self)
    }

    /// Corners of every zone, each with the zones whose concrete reaches it.
    pub(super) fn corners(&self, size: Real) -> Vec<([Real; 2], usize)> {
        let mut found = Vec::new();
        for (point, _) in self.zones.iter().flat_map(|(shape, _)| shape.edges()) {
            for i in 0..16 {
                let angle = (i as Real + 0.5) * std::f64::consts::PI / 8.0;
                let near = [
                    point[0] + 1e-7 * size * math::cos(angle),
                    point[1] + 1e-7 * size * math::sin(angle),
                ];
                if self.zones[0].0.contains(near) {
                    let zone = self.zone_at(near);
                    if !found.contains(&(point, zone)) {
                        found.push((point, zone));
                    }
                }
            }
        }
        found
    }

    /// Concrete around a point.
    fn host(&self, point: [Real; 2]) -> Option<Host> {
        let holds = |part: &Joined| part.shape().contains(point);
        match self.joined.iter().position(holds) {
            Some(i) if self.joined[i].steel => None,
            Some(i) => Some(Host::Joined(i)),
            None if self.zones[0].0.contains(point) => Some(Host::Zone(self.zone_at(point))),
            None => None,
        }
    }

    /// Curve of the concrete around a bar, and the strain that it has of its own there.
    pub(super) fn around(&self, placed: &Placed) -> (&Concrete, Real) {
        match placed.host {
            Host::Zone(i) => (&self.zones[i].1, 0.0),
            Host::Joined(i) => {
                let part = &self.joined[i];
                (
                    part.curve(),
                    strain(part.initial, [placed.bar.y, placed.bar.z]),
                )
            }
        }
    }

    /// Stress of a bar where the section has a `strain`.
    pub(super) fn bar_stress(&self, placed: &Placed, strain: Real) -> Real {
        let bonded = || self.steels[placed.steel].stress(strain + placed.initial);
        placed.fixed.unwrap_or_else(bonded)
    }

    /// Zone of a point of the outline.
    fn zone_at(&self, point: [Real; 2]) -> usize {
        let inside = |(shape, _): &(Shape, Concrete)| shape.contains(point);
        self.zones[1..].iter().position(inside).map_or(0, |i| i + 1)
    }
}
