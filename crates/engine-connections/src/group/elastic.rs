//! Elastic method: a rigid part on springs.
use crate::model::{Action, Bolt, Motion, Point, Weld};
use crate::{invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Moment that a group cannot resist, relative to the action, that counts as zero.
const ZERO: Real = 1e-9;

/// Stiffness of a bolt, N/m, or of a weld per area of throat, N/m³.
///
/// In a group of equal connectors the forces do not depend on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stiffness {
    /// In any direction of the plane.
    pub shear: Real,
    /// Along z.
    pub axial: Real,
}

impl Stiffness {
    fn check(&self) -> EResult<()> {
        positive(self.shear, "shear stiffness")?;
        positive(self.axial, "axial stiffness").map(|_| ())
    }
}

/// Bolts and welds that join two rigid parts.
///
/// Bolts and welds in one group share the load by stiffness, which is only true while both are
/// elastic: at failure a weld breaks before most bolts slip into bearing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Elastic {
    bolts: Vec<(Point, Stiffness)>,
    /// Stiffness per length, N/m².
    welds: Vec<(Weld, Stiffness)>,
}

/// Elastic forces of a group.
#[derive(Clone, Debug, PartialEq)]
pub struct ElasticState {
    /// Movement of the loaded part relative to the other.
    pub motion: Motion,
    /// Force on each bolt, N, in order. Their sum is the action.
    pub bolts: Vec<[Real; 3]>,
    /// Force per length at both ends of each weld, N/m; it is linear between them.
    pub welds: Vec<[[Real; 3]; 2]>,
}

impl ElasticState {
    /// Index and `[shear, axial]` force of the bolt with most shear, N.
    pub fn most_sheared_bolt(&self) -> Option<(usize, [Real; 2])> {
        let shear = |f: &[Real; 3]| math::hypot(f[0], f[1]);
        let all = self.bolts.iter().enumerate();
        all.max_by(|a, b| shear(a.1).total_cmp(&shear(b.1)).then(b.0.cmp(&a.0)))
            .map(|(i, f)| (i, [shear(f), f[2]]))
    }

    /// Largest force per length in the welds, N/m, as the length of its vector.
    pub fn weld_peak(&self) -> Real {
        let ends = self.welds.iter().flatten();
        ends.fold(0.0, |m, f| m.max(crate::search::norm(*f)))
    }
}

impl Elastic {
    /// Group without connectors.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds bolts of equal stiffness.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn with_bolts(mut self, bolts: &[Bolt], stiffness: Stiffness) -> EResult<Self> {
        stiffness.check()?;
        for bolt in bolts {
            bolt.check()?;
            self.bolts.push((bolt.at, stiffness));
        }
        Ok(self)
    }

    /// Adds welds of equal stiffness per area of throat.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn with_welds(mut self, welds: &[Weld], stiffness: Stiffness) -> EResult<Self> {
        stiffness.check()?;
        for weld in welds {
            weld.check()?;
            let per_length = Stiffness {
                shear: stiffness.shear * weld.throat,
                axial: stiffness.axial * weld.throat,
            };
            self.welds.push((*weld, per_length));
        }
        Ok(self)
    }

    /// Springs equal to the group. Two points per weld integrate its stiffness exactly.
    fn springs(&self) -> impl Iterator<Item = (Point, Stiffness)> + '_ {
        let offset = 0.5 / math::sqrt(3.0);
        let welds = self.welds.iter().flat_map(move |(weld, k)| {
            let half = weld.length() / 2.0;
            let part = Stiffness {
                shear: k.shear * half,
                axial: k.axial * half,
            };
            [0.5 - offset, 0.5 + offset].map(|share| (weld.at(share), part))
        });
        self.bolts.iter().copied().chain(welds)
    }

    /// Stiffness matrix at the origin, for `[ux, uy, uz, rx, ry, rz]`, in N/m, N, and N·m.
    pub fn stiffness(&self) -> [[Real; 6]; 6] {
        let mut total = [[0.0; 6]; 6];
        for ([x, y], k) in self.springs() {
            let rows = [
                ([1.0, 0.0, 0.0, 0.0, 0.0, -y], k.shear),
                ([0.0, 1.0, 0.0, 0.0, 0.0, x], k.shear),
                ([0.0, 0.0, 1.0, y, -x, 0.0], k.axial),
            ];
            for (row, k) in rows {
                for i in 0..6 {
                    for j in 0..6 {
                        total[i][j] += k * row[i] * row[j];
                    }
                }
            }
        }
        total
    }

    /// Forces in every connector under an action.
    ///
    /// All of them resist tension and compression, so out of the plane the group turns about
    /// its own centroid.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a group without
    /// connectors or one that cannot resist the moment, as bolts in one line.
    pub fn solve(&self, action: &Action) -> EResult<ElasticState> {
        action.check()?;
        if self.bolts.is_empty() && self.welds.is_empty() {
            return Err(invalid("The group needs at least one bolt or weld."));
        }
        let size = self
            .springs()
            .fold(0.0, |m: Real, (p, _)| m.max(p[0].abs()).max(p[1].abs()));
        let load = math::hypot(action.force[0], action.force[1]).max(action.force[2].abs());
        let ignored = ZERO * crate::search::norm(action.moment).max(load * size);
        let motion = join(
            self.turn_in_plane(action, size, ignored)?,
            self.bend(action, size, ignored)?,
        );
        let force = |p: Point, k: &Stiffness| {
            let [x, y, z] = motion.at(p);
            [k.shear * x, k.shear * y, k.axial * z]
        };
        Ok(ElasticState {
            motion,
            bolts: self.bolts.iter().map(|(p, k)| force(*p, k)).collect(),
            welds: self
                .welds
                .iter()
                .map(|(w, k)| [force(w.from, k), force(w.to, k)])
                .collect(),
        })
    }

    /// Point through which a force along z does not turn the group, m.
    ///
    /// # Errors
    /// `ENG-E-0010` for a group without connectors.
    pub fn centroid(&self) -> EResult<Point> {
        if self.bolts.is_empty() && self.welds.is_empty() {
            return Err(invalid("The group needs at least one bolt or weld."));
        }
        Ok(self.center(|k| k.axial).1)
    }

    fn center(&self, weight: fn(&Stiffness) -> Real) -> (Real, Point) {
        let mut sum = [0.0; 3];
        for (p, k) in self.springs() {
            let k = weight(&k);
            sum[0] += k;
            sum[1] += k * p[0];
            sum[2] += k * p[1];
        }
        (sum[0], [sum[1] / sum[0], sum[2] / sum[0]])
    }

    fn turn_in_plane(&self, action: &Action, size: Real, ignored: Real) -> EResult<Motion> {
        let (total, center) = self.center(|k| k.shear);
        let polar: Real = self
            .springs()
            .map(|(p, k)| {
                let r = math::hypot(p[0] - center[0], p[1] - center[1]);
                k.shear * r * r
            })
            .sum();
        let action = action.about(center);
        let twist = action.moment[2];
        let turn = if polar > 1e-20 * total * size * size {
            twist / polar
        } else if twist.abs() <= ignored {
            0.0
        } else {
            return Err(invalid(
                "One point cannot resist a moment in the plane; add bolts or welds.",
            ));
        };
        let [ux, uy] = [action.force[0] / total, action.force[1] / total];
        Ok(Motion {
            translation: [ux + turn * center[1], uy - turn * center[0], 0.0],
            rotation: [0.0, 0.0, turn],
        })
    }

    fn bend(&self, action: &Action, size: Real, ignored: Real) -> EResult<Motion> {
        let (total, center) = self.center(|k| k.axial);
        let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
        for (p, k) in self.springs() {
            let [x, y] = [p[0] - center[0], p[1] - center[1]];
            xx += k.axial * x * x;
            yy += k.axial * y * y;
            xy += k.axial * x * y;
        }
        let action = action.about(center);
        // Principal axes of [[yy, −xy], [−xy, xx]], the stiffness for [rx, ry].
        let angle = math::atan2(-2.0 * xy, yy - xx) / 2.0;
        let (s, c) = math::sin_cos(angle);
        let mut turn = [0.0; 2];
        for axis in [[c, s], [-s, c]] {
            let moment = axis[0] * action.moment[0] + axis[1] * action.moment[1];
            let k = axis[0] * axis[0] * yy - 2.0 * axis[0] * axis[1] * xy + axis[1] * axis[1] * xx;
            if k > 1e-14 * total * size * size {
                turn = [0, 1].map(|i| turn[i] + axis[i] * moment / k);
            } else if moment.abs() > ignored {
                return Err(invalid(
                    "Bolts in one line cannot resist a moment about it; add bolts or welds.",
                ));
            }
        }
        let lift = action.force[2] / total;
        Ok(Motion {
            translation: [0.0, 0.0, lift - turn[0] * center[1] + turn[1] * center[0]],
            rotation: [turn[0], turn[1], 0.0],
        })
    }
}

fn join(a: Motion, b: Motion) -> Motion {
    Motion {
        translation: [0, 1, 2].map(|i| a.translation[i] + b.translation[i]),
        rotation: [0, 1, 2].map(|i| a.rotation[i] + b.rotation[i]),
    }
}
