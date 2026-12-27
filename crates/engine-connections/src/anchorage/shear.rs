//! Edges that anchors or lugs in shear break toward the free face of the concrete.
use super::area::{self, Side, SAME};
use super::tension::{bodies, check_edge_factor, edge_factor, offset, pulled, rows};
use super::{Body, Check, Concrete, Limit};
use crate::model::Point;
use crate::{invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Strength of one anchor far from corners in a thick member, N:
/// `coefficient × strengthˢ × distanceᵉ × lengthˡ × diameterᵈ`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeLaw {
    /// Of the power law, for N, Pa, and m.
    pub coefficient: Real,
    /// Exponent of the distance to the edge.
    pub distance_exponent: Real,
    /// Exponent of [`EdgeBreakout::length`].
    pub length_exponent: Real,
    /// Exponent of [`EdgeBreakout::diameter`].
    pub diameter_exponent: Real,
}

/// Breakout of an edge. Its body is a half pyramid from each anchor to the face, over
/// `2 spread distance` of width and `spread distance` of depth.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeBreakout {
    /// Laws of one anchor: the least governs.
    pub laws: Vec<EdgeLaw>,
    /// Of the anchor that bears on the concrete, m, if a law uses it.
    pub length: Option<Real>,
    /// Of the anchor, m, if a law uses it.
    pub diameter: Option<Real>,
    /// Half the width of the body over the distance to the edge.
    pub spread: Real,
    /// Factor of a corner that touches the anchor. It grows to 1 where the body ends.
    pub edge_factor: Real,
    /// Exponent of `spread × distance / thickness`, the factor of a thin member.
    pub thickness_exponent: Real,
    /// Strength against a force along the edge over that against one toward it.
    pub parallel_factor: Real,
    /// Of cracked or uncracked concrete.
    pub cracking_factor: Real,
    /// Any other factor.
    pub factor: Real,
    /// With both corners and the bottom inside the body, take the least distance whose body
    /// reaches the farthest of them and the next anchor. It gives more strength.
    pub narrow: bool,
}

/// Which rows of anchors break an edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rows {
    /// Each row, with its own shear and that of the anchors in front of it.
    Each,
    /// The row nearest to the edge, with all the shear.
    Nearest,
}

/// What pushes a body out of a side.
struct Push<'a> {
    side: &'a Side,
    /// Places of what pushes: each anchor, or the ends of a lug.
    points: Vec<Point>,
    /// From them to the side, m.
    distance: Real,
    /// Width, m, and depth, m, of the lug that pushes; zero for anchors. Its area does not tear.
    face: [Real; 2],
}

/// Edge of the concrete and a load on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    /// Toward the edge, N; away from it counts as zero.
    pub toward: Real,
    /// Along the edge, N.
    pub parallel: Real,
}

impl EdgeBreakout {
    pub(super) fn check(&self) -> EResult<()> {
        if self.laws.is_empty() {
            return Err(invalid(
                "Give at least one law for the breakout of an edge.",
            ));
        }
        for law in &self.laws {
            positive(law.coefficient, "coefficient of the edge breakout")?;
            not_negative(law.distance_exponent, "exponent of the distance")?;
            for (exponent, size, name) in [
                (law.length_exponent, self.length, "length"),
                (law.diameter_exponent, self.diameter, "diameter"),
            ] {
                crate::finite(exponent, "exponent of the edge breakout")?;
                if exponent != 0.0 && size.is_none() {
                    return Err(invalid(format!(
                        "A law of the edge breakout uses the {name} of the anchor; give it."
                    )));
                }
            }
        }
        for size in [self.length, self.diameter].into_iter().flatten() {
            positive(size, "length or diameter of the anchor (m)")?;
        }
        positive(self.spread, "spread of the edge breakout")?;
        check_edge_factor(self.edge_factor)?;
        not_negative(self.thickness_exponent, "exponent of the thickness")?;
        positive(self.parallel_factor, "factor of a parallel force")?;
        positive(self.cracking_factor, "cracking factor")?;
        positive(self.factor, "factor of the edge breakout").map(|_| ())
    }

    /// Part of a load that counts on an edge: the one toward it and the one along it, as sides
    /// of a right angle.
    pub fn demand(&self, load: Edge) -> Real {
        math::hypot(load.toward.max(0.0), load.parallel / self.parallel_factor)
    }

    fn single(&self, concrete: &Concrete, distance: Real) -> Real {
        let power = |size: Option<Real>, e: Real| size.map_or(1.0, |v| math::powf(v, e));
        let laws = self.laws.iter().map(|law| {
            law.coefficient
                * math::powf(distance, law.distance_exponent)
                * power(self.length, law.length_exponent)
                * power(self.diameter, law.diameter_exponent)
        });
        laws.fold(Real::INFINITY, Real::min)
            * concrete.tearing()
            * self.cracking_factor
            * self.factor
    }

    /// Body that a push tears out, without eccentricity.
    fn body(&self, concrete: &Concrete, push: &Push<'_>) -> Body {
        let (outline, thickness) = (concrete.block.outline(), concrete.block.thickness());
        let [face, base] = push.face;
        let along = |distance: Real| {
            let along = push.side.body(outline, &push.points, distance, self.spread);
            // Between the ends of a lug there is concrete, however wide it is.
            let width = if face > 0.0 {
                face + along.beyond[0] + along.beyond[1]
            } else {
                along.width
            };
            (width, along.beyond)
        };
        let mut distance = push.distance;
        let (mut width, mut beyond) = along(distance);
        let near = |c: Real| c < self.spread * distance;
        if self.narrow && near(beyond[0]) && near(beyond[1]) && near(thickness - base) {
            let gap = if face > 0.0 {
                0.0
            } else {
                area::widest_gap(push.points.iter().map(|p| push.side.view(*p)[0]).collect())
            };
            let needed = beyond[0]
                .max(beyond[1])
                .max(thickness - base)
                .max(gap / 2.0);
            distance = distance.min(needed / self.spread);
            (width, beyond) = along(distance);
        }
        let half = self.spread * distance;
        Body {
            area: width * (base + half).min(thickness) - face * base,
            full_area: 2.0 * half * half,
            single: self.single(concrete, distance),
            reach: distance,
            eccentricity: [0.0; 2],
            eccentricity_factor: 1.0,
            edge_factor: edge_factor(self.edge_factor, beyond[0].min(beyond[1]), half),
            splitting_factor: 1.0,
            thickness_factor: math::powf((half / thickness).max(1.0), self.thickness_exponent),
        }
    }

    /// Every row of anchors with shear, at every side that it pushes.
    pub(super) fn of_anchors(
        &self,
        concrete: &Concrete,
        at: &[Point],
        shears: &[Point],
        choice: Rows,
    ) -> Vec<Check> {
        let sizes: Vec<Real> = shears.iter().map(|v| math::hypot(v[0], v[1])).collect();
        let loaded = pulled(&sizes);
        let most = sizes.iter().fold(0.0, |m: Real, v| m.max(*v));
        let mut found = Vec::new();
        for (index, side) in area::sides(concrete.block.outline()).iter().enumerate() {
            let demand = |i: usize| self.demand(side.load(shears[i]));
            let place = |i: usize| side.view(at[i])[0];
            let distance = |i: usize| side.view(at[i])[1];
            let faced = loaded.iter().copied();
            let faced: Vec<usize> = faced.filter(|i| side.faces(at[*i], self.spread)).collect();
            let mut rows = rows(&faced, distance);
            if choice == Rows::Nearest {
                rows.truncate(1);
            }
            for (reach, row) in rows {
                let half = self.spread * reach;
                let groups = bodies(&row, &place, half);
                for (own, mut anchors) in groups.iter().cloned().enumerate() {
                    let ends = [anchors[0], anchors[anchors.len() - 1]].map(place);
                    let pushes = |i: &usize| match choice {
                        // Those inside the body, up to the row.
                        Rows::Each => {
                            distance(*i) <= reach * (1.0 + 1e3 * SAME)
                                && place(*i) > ends[0] - half
                                && place(*i) < ends[1] + half
                        }
                        // Those whose nearest anchor of the row is in this body.
                        Rows::Nearest => nearest(&groups, &place, place(*i)) == own,
                    };
                    let loading: Vec<usize> = loaded.iter().copied().filter(pushes).collect();
                    let total: Real = loading.iter().map(|i| demand(*i)).sum();
                    // What rounding leaves of a shear away from the side is nothing.
                    if total <= SAME * most {
                        continue;
                    }
                    let points: Vec<Point> = anchors.iter().map(|i| at[*i]).collect();
                    let push = Push {
                        side,
                        points,
                        distance: reach,
                        face: [0.0; 2],
                    };
                    let mut body = self.body(concrete, &push);
                    let offset = offset(&anchors, &loading, &place, &demand);
                    body.eccentricity = [offset, 0.0];
                    body.eccentricity_factor = 1.0 / (1.0 + offset / (self.spread * body.reach));
                    anchors.sort_unstable();
                    let check = Check::of_body(Limit::BreakoutShear, Some(index), total, body);
                    found.push(check.with(anchors));
                }
            }
        }
        found
    }

    /// Every side that a lug pushes, from the corners of its plan and the depth of concrete that
    /// it presses. The index of each check is that of the side.
    pub(super) fn of_lug(
        &self,
        concrete: &Concrete,
        corners: &[Point; 4],
        depth: Real,
        force: Point,
    ) -> Vec<Check> {
        let mut found = Vec::new();
        let size = math::hypot(force[0], force[1]);
        for (index, side) in area::sides(concrete.block.outline()).iter().enumerate() {
            let demand = self.demand(side.load(force));
            let views = corners.map(|p| side.view(p));
            let distance = views.iter().fold(Real::INFINITY, |m, v| m.min(v[1]));
            let faced = corners.iter().any(|p| side.faces(*p, self.spread));
            if demand <= SAME * size || !faced {
                continue;
            }
            let ends = views
                .iter()
                .fold([Real::INFINITY, Real::NEG_INFINITY], |e, v| {
                    [e[0].min(v[0]), e[1].max(v[0])]
                });
            // Its shadow on the side, at the distance of the nearest corner.
            let points = ends.map(|place| side.point(place, distance)).to_vec();
            let push = Push {
                side,
                points,
                distance,
                face: [ends[1] - ends[0], depth],
            };
            let body = self.body(concrete, &push);
            found.push(Check::of_body(
                Limit::LugBreakout,
                Some(index),
                demand,
                body,
            ));
        }
        found
    }
}

/// Which of some groups along a line is nearest to a place.
fn nearest(groups: &[Vec<usize>], place: &dyn Fn(usize) -> Real, at: Real) -> usize {
    let gap = |group: &Vec<usize>| {
        let gaps = group.iter().map(|i| (place(*i) - at).abs());
        gaps.fold(Real::INFINITY, Real::min)
    };
    let gaps: Vec<Real> = groups.iter().map(gap).collect();
    (1..gaps.len()).fold(0, |best, i| if gaps[i] < gaps[best] { i } else { best })
}
