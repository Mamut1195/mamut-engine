//! What anchors in tension tear out: cones, heads, sides, and bond.
use super::area::{self, SAME};
use super::{Anchorage, Body, Check, Concrete, Limit, Quantity};
use crate::model::Point;
use crate::{invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Cone of an anchor: `coefficient × strengthˢ × depthᵉ`, over a square of `2 spread depth`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Breakout {
    /// Of the power law, for N, Pa, and m.
    pub coefficient: Real,
    /// Exponent of the depth.
    pub depth_exponent: Real,
    /// From the anchor to the edge of its cone at the surface, over the depth.
    pub spread: Real,
    /// Factor of an edge that touches the anchor. It grows to 1 where the cone ends.
    pub edge_factor: Real,
    /// Of cracked or uncracked concrete.
    pub cracking_factor: Real,
    /// Any other factor, as those of safety and of light concrete.
    pub factor: Real,
    /// Distance from an edge that avoids splitting, m. Nearer, the strength falls in proportion,
    /// down to where the cone meets the edge.
    pub splitting_distance: Option<Real>,
    /// With three or more edges inside the cone, take the least depth whose cone reaches the
    /// farthest of them and the next anchor. Beside four edges it gives more strength, and
    /// beside three it can give less.
    pub narrow: bool,
}

/// Head of an anchor, or its slip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pullout {
    /// Strength of one anchor, N, as from an approval.
    Force(Real),
    /// Pressure under a head: `area × coefficient × strength × factor`.
    Bearing {
        /// Of the head, less the rod, m².
        area: Real,
        /// Pressure over the strength of the concrete.
        coefficient: Real,
        /// Every other factor.
        factor: Real,
    },
}

/// Burst of the side: `coefficient × strengthˢ × distanceᵉ × bearing_areaᵃ` for one anchor far
/// from corners, over a square of `2 spread distance` on the side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blowout {
    /// Of the head, less the rod, m².
    pub bearing_area: Real,
    /// Of the power law, for N, Pa, and m.
    pub coefficient: Real,
    /// Exponent of the distance to the side.
    pub distance_exponent: Real,
    /// Exponent of the bearing area.
    pub area_exponent: Real,
    /// Half the width of the body over the distance to the side.
    pub spread: Real,
    /// Factor of a corner that touches the anchor. It grows to 1 where the body ends.
    pub edge_factor: Real,
    /// Whether corners, the surface, and the bottom also cut the area of the body.
    pub clipped: bool,
    /// Of cracked or uncracked concrete.
    pub cracking_factor: Real,
    /// Any other factor.
    pub factor: Real,
    /// Depth over distance from which the side can burst. `None` always compares it.
    pub depth_ratio: Option<Real>,
}

/// Bond of an anchor: `stress × π diameter × depth`, over a square of `2 distance`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bond {
    /// Bond stress, Pa.
    pub stress: Real,
    /// Of the anchor, m.
    pub diameter: Real,
    /// From the anchor to where its bond disturbs no other, m.
    pub distance: Real,
    /// Factor of an edge that touches the anchor. It grows to 1 at `distance`.
    pub edge_factor: Real,
    /// Any other factor.
    pub factor: Real,
    /// As in [`Breakout`].
    pub splitting_distance: Option<Real>,
}

/// Factor that goes from `least` at an edge to 1 at a distance.
pub(super) fn edge_factor(least: Real, near: Real, distance: Real) -> Real {
    least + (1.0 - least) * (near / distance).min(1.0)
}

pub(super) fn check_edge_factor(value: Real) -> EResult<()> {
    if not_negative(value, "edge factor")? > 1.0 {
        return Err(invalid("The edge factor goes from 0 to 1."));
    }
    Ok(())
}

impl Breakout {
    pub(super) fn check(&self) -> EResult<()> {
        positive(self.coefficient, "coefficient of the breakout")?;
        not_negative(self.depth_exponent, "exponent of the depth")?;
        positive(self.spread, "spread of the cone")?;
        check_edge_factor(self.edge_factor)?;
        positive(self.cracking_factor, "cracking factor")?;
        positive(self.factor, "factor of the breakout")?;
        if let Some(distance) = self.splitting_distance {
            positive(distance, "distance that avoids splitting (m)")?;
        }
        Ok(())
    }

    /// Depth of the cone of a group.
    fn depth(&self, outline: &[Point], at: &[Point], depth: Real) -> Real {
        if !self.narrow {
            return depth;
        }
        let directions = [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]];
        let distances = directions.map(|d| {
            let exits = at.iter().map(|p| crate::polygon::exit(outline, *p, d));
            exits.fold(Real::INFINITY, Real::min)
        });
        let near = distances.iter().filter(|c| **c < self.spread * depth);
        if near.clone().count() < 3 {
            return depth;
        }
        let gap = |k: usize| area::widest_gap(at.iter().map(|p| p[k]).collect());
        let needed = near.fold(0.0, |m: Real, c| m.max(*c));
        (needed.max(gap(0) / 2.0).max(gap(1) / 2.0) / self.spread).min(depth)
    }
}

impl Pullout {
    /// Strength of one anchor in concrete of a strength, Pa.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values that are not positive.
    pub fn strength(&self, concrete: Real) -> EResult<Real> {
        match *self {
            Self::Force(force) => positive(force, "pullout strength (N)"),
            Self::Bearing {
                area,
                coefficient,
                factor,
            } => Ok(positive(area, "bearing area of the head (m²)")?
                * positive(coefficient, "coefficient of the pullout")?
                * positive(factor, "factor of the pullout")?
                * concrete),
        }
    }
}

impl Bond {
    pub(super) fn check(&self) -> EResult<()> {
        positive(self.stress, "bond stress (Pa)")?;
        positive(self.diameter, "anchor diameter (m)")?;
        positive(self.distance, "distance of the bond (m)")?;
        check_edge_factor(self.edge_factor)?;
        positive(self.factor, "factor of the bond")?;
        if let Some(distance) = self.splitting_distance {
            positive(distance, "distance that avoids splitting (m)")?;
        }
        Ok(())
    }
}

impl Blowout {
    pub(super) fn check(&self) -> EResult<()> {
        positive(self.bearing_area, "bearing area of the head (m²)")?;
        positive(self.coefficient, "coefficient of the side blowout")?;
        not_negative(self.distance_exponent, "exponent of the distance")?;
        not_negative(self.area_exponent, "exponent of the area")?;
        positive(self.spread, "spread of the side blowout")?;
        check_edge_factor(self.edge_factor)?;
        positive(self.cracking_factor, "cracking factor")?;
        positive(self.factor, "factor of the side blowout")?;
        if let Some(ratio) = self.depth_ratio {
            not_negative(ratio, "depth ratio of the side blowout")?;
        }
        Ok(())
    }

    /// Every side near deep anchors in tension.
    fn checks(
        &self,
        concrete: &Concrete,
        depth: Real,
        at: &[Point],
        tensions: &[Real],
    ) -> Vec<Check> {
        let outline = concrete.block.outline();
        let mut found = Vec::new();
        for (index, side) in area::sides(outline).iter().enumerate() {
            let near = pulled(tensions).into_iter().filter(|i| {
                let [_, distance] = side.view(at[*i]);
                let deep = self.depth_ratio.is_none_or(|r| depth > r * distance);
                deep && side.faces(at[*i], self.spread)
            });
            let near: Vec<usize> = near.collect();
            for (distance, row) in rows(&near, |i| side.view(at[i])[1]) {
                let half = self.spread * distance;
                let height = if self.clipped {
                    half.min(depth) + half.min(concrete.block.thickness() - depth)
                } else {
                    2.0 * half
                };
                let single = self.coefficient
                    * concrete.tearing()
                    * math::powf(distance, self.distance_exponent)
                    * math::powf(self.bearing_area, self.area_exponent)
                    * self.cracking_factor
                    * self.factor;
                let place = |i: usize| side.view(at[i])[0];
                for mut anchors in bodies(&row, &place, half) {
                    let points: Vec<Point> = anchors.iter().map(|i| at[*i]).collect();
                    let along = side.body(outline, &points, distance, self.spread);
                    let whole = place(anchors[anchors.len() - 1]) - place(anchors[0]) + 2.0 * half;
                    let width = if self.clipped { along.width } else { whole };
                    let corner = along.beyond[0].min(along.beyond[1]);
                    let demand: Real = anchors.iter().map(|i| tensions[*i]).sum();
                    let offset = offset(&anchors, &anchors, &place, &|i| tensions[i]);
                    let body = Body {
                        area: width * height,
                        full_area: 4.0 * half * half,
                        single,
                        reach: distance,
                        eccentricity: [offset, 0.0],
                        eccentricity_factor: 1.0 / (1.0 + offset / half),
                        edge_factor: edge_factor(self.edge_factor, corner, half),
                        splitting_factor: 1.0,
                        thickness_factor: 1.0,
                    };
                    anchors.sort_unstable();
                    let check = Check::of_body(Limit::SideBlowout, Some(index), demand, body);
                    found.push(check.with(anchors));
                }
            }
        }
        found
    }
}

/// Places of the anchors with force. What rounding leaves is nothing.
pub(super) fn pulled(forces: &[Real]) -> Vec<usize> {
    let most = forces.iter().fold(0.0, |m: Real, f| m.max(*f));
    let own = |i: &usize| forces[*i] > SAME * most;
    (0..forces.len()).filter(own).collect()
}

/// Anchors at the same distance, from the nearest.
pub(super) fn rows(anchors: &[usize], distance: impl Fn(usize) -> Real) -> Vec<(Real, Vec<usize>)> {
    let mut all: Vec<_> = anchors.iter().map(|i| (distance(*i), *i)).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut found: Vec<(Real, Vec<usize>)> = Vec::new();
    for (distance, i) in all {
        match found.last_mut() {
            Some((own, row)) if distance - *own <= 1e3 * SAME * *own => row.push(i),
            _ => found.push((distance, vec![i])),
        }
    }
    found
}

/// Anchors of a row whose bodies overlap along an edge, from one end to the other.
pub(super) fn bodies(row: &[usize], place: &dyn Fn(usize) -> Real, half: Real) -> Vec<Vec<usize>> {
    let mut row = row.to_vec();
    row.sort_by(|a, b| place(*a).total_cmp(&place(*b)));
    let mut found: Vec<Vec<usize>> = Vec::new();
    for i in row {
        match found.last_mut() {
            Some(own) if place(i) - place(own[own.len() - 1]) < 2.0 * half => own.push(i),
            _ => found.push(vec![i]),
        }
    }
    found
}

/// Distance along a line from the middle of the anchors that resist to the resultant of those
/// that load them.
pub(super) fn offset(
    resisting: &[usize],
    loading: &[usize],
    place: &dyn Fn(usize) -> Real,
    force: &dyn Fn(usize) -> Real,
) -> Real {
    // From one of them, so that a common place adds no rounding.
    let from = place(resisting[0]);
    let middle: Real = resisting.iter().map(|i| place(*i) - from).sum();
    let middle = middle / resisting.len() as Real;
    let total: Real = loading.iter().map(|i| force(*i)).sum();
    let resultant: Real = loading.iter().map(|i| force(*i) * (place(*i) - from)).sum();
    (resultant / total - middle).abs()
}

/// A body of the surface: its safety factor, its anchors, the sum of their forces, and itself.
type Cone = (Real, Vec<usize>, Real, Body);

impl Anchorage {
    pub(super) fn in_tension(&self, at: &[Point], tensions: &[Real]) -> Vec<Check> {
        let mut found = Vec::new();
        let bars = self.reinforcement.as_ref();
        let breakouts = if bars.is_some_and(|own| own.tension.is_some()) {
            vec![]
        } else {
            self.breakouts(at, tensions)
        };
        for (i, cones) in [breakouts, self.bonds(at, tensions)]
            .into_iter()
            .enumerate()
        {
            let limit = [Limit::BreakoutTension, Limit::Bond][i];
            found.extend(cones.into_iter().map(|(_, anchors, demand, body)| {
                Check::of_body(limit, None, demand, body).with(anchors)
            }));
        }
        let strength = self.pullout.map(|p| p.strength(self.concrete.strength));
        if let Some(Ok(strength)) = strength {
            found.extend(
                pulled(tensions).into_iter().map(|i| {
                    Check::new(Limit::Pullout, i, Quantity::Force, [tensions[i], strength])
                }),
            );
        }
        if let Some(blowout) = &self.blowout {
            found.extend(blowout.checks(&self.concrete, self.depth, at, tensions));
        }
        found
    }

    /// Cones and bond of some forces.
    pub(super) fn cones(&self, at: &[Point], forces: &[Real]) -> Vec<Cone> {
        let mut found = self.breakouts(at, forces);
        found.extend(self.bonds(at, forces));
        found
    }

    fn breakouts(&self, at: &[Point], forces: &[Real]) -> Vec<Cone> {
        let Some(own) = &self.breakout else {
            return vec![];
        };
        let outline = self.concrete.block.outline();
        let groups = groups(at, forces, own.spread * self.depth);
        let cone = |group: Vec<usize>| {
            let places: Vec<Point> = group.iter().map(|i| at[*i]).collect();
            let depth = own.depth(outline, &places, self.depth);
            let single = own.coefficient
                * self.concrete.tearing()
                * math::powf(depth, own.depth_exponent)
                * own.cracking_factor
                * own.factor;
            let half = own.spread * depth;
            let edges = [own.edge_factor, own.splitting_distance.unwrap_or(0.0)];
            let (demand, mut body) = square(outline, &group, at, forces, half, edges);
            (body.single, body.reach) = (single, depth);
            (own.factor, group, demand, body)
        };
        groups.into_iter().map(cone).collect()
    }

    fn bonds(&self, at: &[Point], forces: &[Real]) -> Vec<Cone> {
        let Some(own) = &self.bond else {
            return vec![];
        };
        let outline = self.concrete.block.outline();
        let single = own.stress * PI * own.diameter * self.depth * own.factor;
        let edges = [own.edge_factor, own.splitting_distance.unwrap_or(0.0)];
        let bond = |group: Vec<usize>| {
            let (demand, mut body) = square(outline, &group, at, forces, own.distance, edges);
            (body.single, body.reach) = (single, self.depth);
            (own.factor, group, demand, body)
        };
        let groups = groups(at, forces, own.distance);
        groups.into_iter().map(bond).collect()
    }
}

/// Anchors with force whose squares overlap.
fn groups(at: &[Point], forces: &[Real], half: Real) -> Vec<Vec<usize>> {
    let own = pulled(forces);
    let places: Vec<Point> = own.iter().map(|i| at[*i]).collect();
    let groups = area::clusters(&places, half).into_iter();
    groups
        .map(|group| group.into_iter().map(|i| own[i]).collect())
        .collect()
}

/// Sum of the forces of a group, and its body on the surface, without the strength of one
/// anchor. `edges` are the factor at an edge and the distance that avoids splitting.
fn square(
    outline: &[Point],
    group: &[usize],
    at: &[Point],
    forces: &[Real],
    half: Real,
    edges: [Real; 2],
) -> (Real, Body) {
    let places: Vec<Point> = group.iter().map(|i| at[*i]).collect();
    let force = |i: usize| forces[i];
    let eccentricity = [0, 1].map(|k| offset(group, group, &|i| at[i][k], &force));
    let near = places.iter().map(|p| area::edge_distance(outline, *p));
    let near = near.fold(Real::INFINITY, Real::min);
    let splitting = if near < edges[1] {
        (near.max(half) / edges[1]).min(1.0)
    } else {
        1.0
    };
    let factor = |e: Real| 1.0 / (1.0 + e / half);
    let body = Body {
        area: area::covered(outline, &places, half),
        full_area: 4.0 * half * half,
        single: 0.0,
        reach: 0.0,
        eccentricity,
        eccentricity_factor: factor(eccentricity[0]) * factor(eccentricity[1]),
        edge_factor: edge_factor(edges[0], near, half),
        splitting_factor: splitting,
        thickness_factor: 1.0,
    };
    (group.iter().map(|i| forces[*i]).sum(), body)
}
