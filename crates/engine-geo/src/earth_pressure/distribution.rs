//! Pressure along the height of a wall and what it does at a section.
use super::{finite, invalid, not_negative};
use engine_core::{EResult, Real};

/// Relative rounding allowed between a depth and the end of a distribution.
pub(crate) const DEPTH_TOLERANCE: Real = 1e-9;

/// What acts on a wall above a depth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    /// Force, N/m.
    pub force: Real,
    /// Moment of that force about the depth of the cut, N·m/m: each force times its height
    /// above the cut.
    pub moment: Real,
}

impl Cut {
    /// Nothing acts.
    pub const ZERO: Self = Self {
        force: 0.0,
        moment: 0.0,
    };

    /// Height of the resultant above the cut, m; `None` without a force.
    pub fn arm(&self) -> Option<Real> {
        (self.force != 0.0).then(|| self.moment / self.force)
    }
}

/// Something that pushes on a wall along its height.
pub trait Thrust {
    /// Force above a depth, m, and its moment there.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a negative depth or one
    /// that the thrust does not reach.
    fn above(&self, depth: Real) -> EResult<Cut>;
}

/// Force at one depth, such as a seismic increment whose place the caller chooses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointForce {
    /// Force, N/m.
    pub force: Real,
    /// Its depth, m, not negative. It is above every cut at this depth or deeper.
    pub depth: Real,
}

impl Thrust for PointForce {
    fn above(&self, depth: Real) -> EResult<Cut> {
        let force = finite(self.force, "force (N/m)")?;
        let place = not_negative(self.depth, "depth of the force (m)")?;
        if not_negative(depth, "depth of the cut (m)")? < place {
            return Ok(Cut::ZERO);
        }
        Ok(Cut {
            force,
            moment: finite(force * (depth - place), "moment (N·m/m)")?,
        })
    }
}

/// Part of a [`Distribution`] where the pressure is linear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    /// Upper depth, m.
    pub top: Real,
    /// Lower depth, m, below `top`.
    pub bottom: Real,
    /// Pressure at `top`, Pa, just below it if the pressure jumps there.
    pub at_top: Real,
    /// Pressure at `bottom`, Pa, just above it.
    pub at_bottom: Real,
}

/// Pressure linear by pieces, with jumps where the pieces do not meet. It can be negative, as
/// for the water of the other side.
#[derive(Clone, Debug, PartialEq)]
pub struct Distribution {
    segments: Vec<Segment>,
}

impl Distribution {
    /// Segments in order of depth; there is no pressure in a gap between them.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for no segments, a segment
    /// without height or above the surface, or one that overlaps the previous one.
    pub fn new(segments: Vec<Segment>) -> EResult<Self> {
        if segments.is_empty() {
            return Err(invalid("Earth pressure: give at least one segment."));
        }
        let mut end = 0.0;
        for s in &segments {
            finite(s.at_top, "pressure (Pa)")?;
            finite(s.at_bottom, "pressure (Pa)")?;
            finite(s.bottom, "bottom of a segment (m)")?;
            if finite(s.top, "top of a segment (m)")? < end || s.bottom <= s.top {
                return Err(invalid(
                    "Earth pressure: give the segments from the surface down, each with its \
                     bottom below its top and without overlaps.",
                ));
            }
            end = s.bottom;
        }
        Ok(Self { segments })
    }

    /// One straight line from the surface down to `height`, m.
    ///
    /// # Errors
    /// Those of [`Self::new`].
    pub fn linear(height: Real, at_top: Real, at_bottom: Real) -> EResult<Self> {
        Self::new(vec![Segment {
            top: 0.0,
            bottom: height,
            at_top,
            at_bottom,
        }])
    }

    /// One straight line from the surface down to `height`, m, with this resultant, N/m, at
    /// `arm`, m, above the lowest point. A triangle has it at a third of the height, and an even
    /// pressure, at half.
    ///
    /// # Errors
    /// Those of [`Self::new`], and `ENG-E-0010` for an arm outside the middle third of the
    /// height, where a line would change its sign.
    pub fn with_resultant(height: Real, force: Real, arm: Real) -> EResult<Self> {
        finite(force, "force (N/m)")?;
        let share = finite(arm / height, "height of the resultant")?;
        let within = 1.0 / 3.0 - DEPTH_TOLERANCE..=2.0 / 3.0 + DEPTH_TOLERANCE;
        if !within.contains(&share) {
            return Err(invalid(
                "Earth pressure: the resultant must be between one and two thirds of the height.",
            ));
        }
        let mean = force / height;
        Self::linear(
            height,
            2.0 * mean * (3.0 * share - 1.0),
            2.0 * mean * (2.0 - 3.0 * share),
        )
    }

    /// The pieces, from the surface down.
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// Depth of the lowest point, m.
    pub fn height(&self) -> Real {
        self.segments.last().map_or(0.0, |s| s.bottom)
    }

    /// The whole force and its moment about the lowest point; [`Cut::arm`] gives where it acts.
    ///
    /// # Errors
    /// `ENG-E-0008` if they overflow.
    pub fn resultant(&self) -> EResult<Cut> {
        self.above(self.height())
    }
}

impl Thrust for Distribution {
    /// A depth below the last segment is an error, so that ground that ends above the foot of
    /// the wall is not taken as pushing nothing there.
    fn above(&self, depth: Real) -> EResult<Cut> {
        let height = self.height();
        if not_negative(depth, "depth of the cut (m)")? > height * (1.0 + DEPTH_TOLERANCE) {
            return Err(invalid(format!(
                "Earth pressure: the pressure ends at {height} m and the cut is at {depth} m; \
                 extend the layers or add a segment."
            )));
        }
        let mut cut = Cut::ZERO;
        for s in self.segments.iter().take_while(|s| s.top < depth) {
            let bottom = s.bottom.min(depth);
            let h = bottom - s.top;
            let end = s.at_top + (s.at_bottom - s.at_top) * (h / (s.bottom - s.top));
            let force = (s.at_top + end) / 2.0 * h;
            cut.force += force;
            cut.moment += (2.0 * s.at_top + end) / 6.0 * h * h + force * (depth - bottom);
        }
        finite(cut.force, "force (N/m)")?;
        finite(cut.moment, "moment (N·m/m)")?;
        Ok(cut)
    }
}
