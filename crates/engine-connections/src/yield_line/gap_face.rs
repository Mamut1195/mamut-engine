//! Face of a tube between two branches with a gap, one that pushes and one that pulls.
use super::tube::TubeFace;
use super::{least, Mechanism, Node};
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::FRAC_PI_2;

/// Long face between two side walls with two rectangles on its middle line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GapFace {
    /// Distance between the yield lines at the walls, m.
    pub width: Real,
    /// Size of each rectangle across and along the tube, m.
    pub patches: [[Real; 2]; 2],
    /// Between the rectangles, along the tube, m.
    pub gap: Real,
}

impl GapFace {
    /// Number that multiplies two forces normal to the face, N, positive outward, when it yields,
    /// for a plastic moment per width, N·m/m; `None` without forces.
    ///
    /// The search moves both rectangles at once, with the face between them as a hinged strip,
    /// and each one alone.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or rectangles that do not fit
    /// between the walls.
    pub fn load_factor(&self, forces: [Real; 2], plastic_moment: Real) -> EResult<Option<Real>> {
        self.check()?;
        positive(plastic_moment, "plastic moment per width (N·m/m)")?;
        for force in forces {
            finite(force, "force on the face (N)")?;
        }
        let size = math::hypot(forces[0], forces[1]);
        if size == 0.0 {
            return Ok(None);
        }
        let [f1, f2] = forces.map(|f| f / size);
        let toward = math::atan2(f2, f1);
        let far = 3.0 * self.width;
        let [[_, a1], [_, a2]] = self.patches;
        let half = self.gap / 2.0;
        let small = 1e-3 * self.width;
        let edge = FRAC_PI_2 * (1.0 - 1e-6);
        let bounds = [
            [small, far],
            [small, far],
            [-half - a1 / 2.0, half + a2 / 2.0],
            [toward - edge, toward + edge],
        ];
        let work = |p: &[Real]| {
            let (sin, cos) = math::sin_cos(p[3]);
            // One half of the face, with half the load.
            Ok(2.0 * self.mechanism(p, [cos, sin]).work()? / (f1 * cos + f2 * sin))
        };
        let (_, mut best) = least(&bounds, work)?;
        for (patch, force) in self.patches.iter().zip([f1, f2]) {
            if force == 0.0 {
                continue;
            }
            let face = TubeFace {
                width: self.width,
                patch: *patch,
                offset: 0.0,
            };
            best = best.min(face.force_within(self.gap.min(far))? / force.abs());
        }
        Ok(Some(best * plastic_moment / size))
    }

    /// Checks the sizes without searching.
    ///
    /// # Errors
    /// As [`Self::load_factor`].
    pub fn check(&self) -> EResult<()> {
        positive(self.width, "width of the face (m)")?;
        positive(self.gap, "gap between the branches (m)")?;
        for [across, along] in self.patches {
            positive(along, "branch along the tube (m)")?;
            if positive(across, "branch across the tube (m)")? >= self.width {
                return Err(invalid("The branches must fit between the walls."));
            }
        }
        Ok(())
    }

    /// Half of the face, from its middle line to a wall. `p` has the distances of the hinges
    /// beyond both rectangles and the place at the wall where the folds of the gap meet.
    fn mechanism(&self, p: &[Real], [one, two]: [Real; 2]) -> Mechanism {
        let [[b1, a1], [b2, a2]] = self.patches;
        let (half, wall) = (self.gap / 2.0, self.width / 2.0);
        let node = |x: Real, y: Real, lift: Real| Node { at: [x, y], lift };
        let (start, end) = (-half - a1, half + a2);
        let nodes = vec![
            node(start, 0.0, one),
            node(-half, 0.0, one),
            node(-half, b1 / 2.0, one),
            node(start, b1 / 2.0, one),
            node(half, 0.0, two),
            node(end, 0.0, two),
            node(end, b2 / 2.0, two),
            node(half, b2 / 2.0, two),
            node(start - p[0], 0.0, 0.0),
            node(start - p[0], wall, 0.0),
            node(p[2], wall, 0.0),
            node(end + p[1], wall, 0.0),
            node(end + p[1], 0.0, 0.0),
        ];
        Mechanism {
            nodes,
            pieces: vec![
                vec![0, 1, 2, 3],
                vec![4, 5, 6, 7],
                vec![0, 3, 9, 8],
                vec![3, 2, 10, 9],
                vec![1, 4, 7, 2],
                vec![2, 7, 10],
                vec![7, 6, 11, 10],
                vec![5, 12, 11, 6],
            ],
            fixed: vec![[8, 9], [9, 10], [10, 11], [11, 12]],
        }
    }
}
