//! What a section is made of: concrete zones and bars, each with its material.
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
}

/// Bar with the indices of its steel and of the zone it takes the place of.
#[derive(Clone, Copy, Debug)]
pub(super) struct Placed {
    pub bar: Bar,
    pub steel: usize,
    pub zone: usize,
}

impl Section {
    /// Section of one concrete, still without bars.
    pub fn new(shape: Shape, concrete: Concrete) -> Self {
        Self {
            zones: vec![(shape, concrete)],
            steels: Vec::new(),
            bars: Vec::new(),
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
        for i in 0..self.bars.len() {
            self.bars[i].zone = self.zone_at([self.bars[i].bar.y, self.bars[i].bar.z]);
        }
        Ok(self)
    }

    /// Adds bars of one steel; call it again for bars of another.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or a bar outside the concrete.
    pub fn with_bars(mut self, bars: Vec<Bar>, steel: Steel) -> EResult<Self> {
        for bar in bars {
            positive(bar.area, "bar area (m²)")?;
            finite(bar.y, "bar y (m)")?;
            finite(bar.z, "bar z (m)")?;
            if !self.zones[0].0.contains([bar.y, bar.z]) {
                return Err(invalid(format!(
                    "Bar {} is outside the concrete or in a hole.",
                    self.bars.len()
                )));
            }
            self.bars.push(Placed {
                bar,
                steel: self.steels.len(),
                zone: self.zone_at([bar.y, bar.z]),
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

    /// The bars, in the order given.
    pub fn bars(&self) -> impl ExactSizeIterator<Item = Bar> + '_ {
        self.bars.iter().map(|placed| placed.bar)
    }

    pub(super) fn checked(self) -> EResult<Self> {
        if self.bars.is_empty() {
            return Err(invalid("The section needs at least one bar."));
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

    /// Zone of a point of the outline.
    fn zone_at(&self, point: [Real; 2]) -> usize {
        let inside = |(shape, _): &(Shape, Concrete)| shape.contains(point);
        self.zones[1..].iter().position(inside).map_or(0, |i| i + 1)
    }
}
