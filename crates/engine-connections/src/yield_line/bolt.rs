//! Plate held by one bolt between a yield line and a free edge.
use super::{least, Mechanism, Node, Pattern};
use crate::positive;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Bolt that pulls a plate away from a line where the plate is fixed, as a flange bolt does
/// from the web. The plate is long along that line.
///
/// `work × arm / 2` is the length of the equivalent T-stub flange that has the same strength
/// with hinges at the stem and at the bolt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldBolt {
    /// From the fixed line to the bolt, m.
    pub arm: Real,
    /// From the bolt to the free edge, m.
    pub edge: Real,
    /// Whether a support behind the plate stops its edge at the level of the bolt, so that
    /// the edge pries.
    pub backed: bool,
}

impl HeldBolt {
    /// Work of a fan of hinges all around the bolt, per unit of its movement: 4π, whatever its
    /// size. It is the pattern of a bolt far from edges. The force is the work times the
    /// plastic moment per width.
    pub fn fan() -> Real {
        4.0 * PI
    }

    /// Force that bends the plate, N, for a plastic moment per width, N·m/m, and whether the
    /// fan governs.
    ///
    /// # Errors
    /// As [`Self::straight`], and for a moment that is not positive.
    pub fn strength(&self, plastic_moment: Real) -> EResult<(Real, bool)> {
        positive(plastic_moment, "plastic moment per width (N·m/m)")?;
        let straight = self.straight()?.work;
        let fan = Self::fan();
        Ok((straight.min(fan) * plastic_moment, fan < straight))
    }

    /// Best pattern of straight lines from the fixed line to the free edge. The least of its
    /// work and of [`Self::fan`] governs.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for distances that are not positive.
    pub fn straight(&self) -> EResult<Pattern> {
        positive(self.arm, "distance from the fixed line to the bolt (m)")?;
        positive(self.edge, "distance from the bolt to the edge (m)")?;
        let long = self.arm + self.edge;
        let most = if self.backed {
            1.0
        } else {
            1.0 + self.edge / self.arm
        };
        let bounds = [
            [0.01 * self.arm, 6.0 * long],
            [0.01 * self.arm, 6.0 * long],
            [0.0, most],
        ];
        let (at, work) = least(&bounds, |p| self.mechanism(p).work())?;
        Ok(Pattern {
            work,
            mechanism: self.mechanism(&at),
        })
    }

    /// Pattern with its half length at the fixed line and at the edge, and the movement of the
    /// edge in front of the bolt.
    fn mechanism(&self, p: &[Real]) -> Mechanism {
        let (line, edge, lift) = (p[0], p[1], p[2]);
        let x = self.arm + self.edge;
        let node = |x: Real, y: Real, lift: Real| Node { at: [x, y], lift };
        Mechanism {
            nodes: vec![
                node(0.0, -line, 0.0),
                node(0.0, line, 0.0),
                node(self.arm, 0.0, 1.0),
                node(x, -edge, 0.0),
                node(x, edge, 0.0),
                node(x, 0.0, lift),
            ],
            pieces: vec![
                vec![0, 2, 1],
                vec![0, 3, 2],
                vec![3, 5, 2],
                vec![5, 4, 2],
                vec![4, 1, 2],
            ],
            fixed: vec![[0, 1], [0, 3], [1, 4]],
        }
    }
}
