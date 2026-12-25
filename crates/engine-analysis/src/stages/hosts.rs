//! Tendons inside members and slabs: the forces of each chord on the part that holds it.
use super::invalid;
use super::parts::{Body, Fixed, Part};
use super::second_order::{along_member, along_surface};
use crate::cuts::cross;
use engine_contracts::MemberLoad;
use engine_core::math;
use engine_core::{EResult, MemberId, Real};
use engine_linalg::DMat;
use engine_loads::tendon::Relaxation;

/// Straight piece of a tendon inside one part.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    /// Part that holds it.
    pub part: MemberId,
    /// Both ends, global coordinates, m. In a member, between its ends; in a surface element,
    /// over it.
    pub ends: [[Real; 3]; 2],
    /// Force after stressing, from [`engine_loads::tendon::stress`], or before the transfer of
    /// a pretensioned tendon, N.
    pub force: Real,
}

/// Prestressing tendon, stressed in one stage.
#[derive(Clone, Debug, PartialEq)]
pub struct Tendon {
    /// Name, for messages.
    pub id: String,
    /// From one anchorage to the other.
    pub segments: Vec<Segment>,
    /// Area of the steel, m².
    pub area: Real,
    /// Its modulus, Pa.
    pub modulus: Real,
    /// Whether each chord strains with the concrete around it once it is stressed. Without
    /// bond, the change of force is one for the whole length.
    pub bonded: bool,
    /// Whether it was stressed against something else and its force passes to the structure in
    /// the stage: the shortening of that instant takes some of it away.
    pub pretensioned: bool,
    /// Loss at constant strain; none does not relax.
    pub relaxation: Option<Relaxation>,
}

/// Where the ends of a segment push on its part. A point at the very end of a member would
/// be a load on the node, beyond its releases.
pub(super) const END: Real = 1e-9;

/// Segment ready for the analysis: what a unit force does.
pub(super) struct Placed {
    /// Position of the part.
    pub part: usize,
    pub length: Real,
    /// Loads of a unit tension on the part.
    pub loads: Vec<MemberLoad>,
    /// The same as nodal forces. With the opposite sign, they are how much the segment
    /// stretches for a unit displacement of each node.
    pub nodal: Vec<Real>,
    /// What the segment adds to the second order of its part.
    pub bend: Bending,
}

/// A tendon inside a part keeps its place in the section, so its tension stiffens the
/// deflection as much as the compression that it causes softens it.
pub(super) enum Bending {
    /// Not followed.
    None,
    /// Displacements of a member with a unit tension along the segment and nothing elsewhere.
    Member(Vec<Real>),
    /// Geometric stiffness of a unit tension along a chord over a surface.
    Surface(DMat),
}

pub(super) fn minus(a: [Real; 3], b: [Real; 3]) -> [Real; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(super) fn dot(a: [Real; 3], b: [Real; 3]) -> Real {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Tendon {
    pub(super) fn check(&self) -> EResult<()> {
        crate::finite(&[self.area, self.modulus])?;
        if self.area <= 0.0 || self.modulus <= 0.0 || self.segments.is_empty() {
            return Err(invalid(format!(
                "tendon {} needs segments and a positive area and modulus.",
                self.id
            )));
        }
        if let Some(relaxation) = &self.relaxation {
            relaxation.check()?;
        }
        for s in &self.segments {
            crate::finite(&[s.force])?;
            crate::finite(s.ends.as_flattened())?;
        }
        Ok(())
    }

    pub(super) fn place(
        &self,
        parts: &[Part<'_>],
        fixed: &[Fixed],
        second_order: bool,
    ) -> EResult<Vec<Placed>> {
        let place = |s: &Segment| -> EResult<Placed> {
            let index = parts.iter().position(|p| p.id == s.part).ok_or_else(|| {
                let id = s.part.0;
                invalid(format!("part {id} of tendon {} does not exist.", self.id))
            })?;
            let (part, fixed) = (&parts[index], &fixed[index]);
            let along = minus(s.ends[1], s.ends[0]);
            let length = math::hypot(math::hypot(along[0], along[1]), along[2]);
            if length <= 0.0 {
                return Err(invalid(format!(
                    "tendon {} has a segment without length.",
                    self.id
                )));
            }
            let pull = along.map(|v| v / length);
            let mut loads = Vec::new();
            for (point, sign) in s.ends.into_iter().zip([1.0, -1.0]) {
                let force = pull.map(|v| sign * v);
                loads.push(part.push(fixed, point, force, &self.id)?);
            }
            if let [MemberLoad::SurfaceNodal { forces: a }, MemberLoad::SurfaceNodal { forces: b }] =
                loads.as_slice()
            {
                let sum = a
                    .iter()
                    .zip(b)
                    .map(|(a, b)| [0, 1, 2, 3, 4, 5].map(|i| a[i] + b[i]));
                loads = vec![MemberLoad::SurfaceNodal {
                    forces: sum.collect(),
                }];
            }
            let ctx = part.ctx(&fixed.coords);
            let mut nodal = vec![0.0; fixed.location.len()];
            for load in &loads {
                for (sum, v) in nodal.iter_mut().zip(part.body.load_vector(&ctx, load)?) {
                    *sum += v;
                }
            }
            let bend = match part.body {
                _ if !second_order => Bending::None,
                Body::Member(e) => Bending::Member(along_member(part, e, fixed, &loads)?),
                Body::Surface(e) => {
                    let middle = [0, 1, 2].map(|i| (s.ends[0][i] + s.ends[1][i]) / 2.0);
                    let points = [s.ends[0], middle, s.ends[1]];
                    let found: Option<Vec<_>> = points
                        .map(|p| shares(&fixed.coords, p))
                        .into_iter()
                        .collect();
                    let found = found.ok_or_else(|| {
                        invalid(format!(
                            "tendon {} has a segment out of shell {}: cut it at the sides.",
                            self.id, s.part.0
                        ))
                    })?;
                    Bending::Surface(along_surface(&found, length, e.dofs_per_node())?)
                }
            };
            Ok(Placed {
                part: index,
                length,
                loads,
                nodal,
                bend,
            })
        };
        self.segments.iter().map(place).collect()
    }
}

impl Part<'_> {
    /// Load of a force at a point near the axis or the surface of the part.
    fn push(
        &self,
        fixed: &Fixed,
        point: [Real; 3],
        force: [Real; 3],
        tendon: &str,
    ) -> EResult<MemberLoad> {
        let id = self.id.0;
        match self.body {
            Body::Member(e) => {
                let span = e.span(&self.ctx(&fixed.coords))?;
                let [a, b] = span[..] else {
                    return Err(invalid(format!(
                        "tendon {tendon}: part {id} is not a member."
                    )));
                };
                if e.kind().starts_with("truss") || !e.kind().starts_with("frame") {
                    return Err(invalid(format!(
                        "tendon {tendon}: part {id} does not bend, so it cannot hold a tendon."
                    )));
                }
                let axis = minus(b, a);
                let position = dot(minus(point, a), axis) / dot(axis, axis);
                if !(-1e-6..=1.0 + 1e-6).contains(&position) {
                    return Err(invalid(format!(
                        "tendon {tendon} has a segment beyond the ends of member {id}: cut it there."
                    )));
                }
                let position = position.clamp(END, 1.0 - END);
                let arm = minus(point, [0, 1, 2].map(|i| a[i] + position * axis[i]));
                Ok(MemberLoad::Point {
                    position,
                    force,
                    moment: cross(arm, force),
                })
            }
            Body::Surface(_) => {
                let shares = shares(&fixed.coords, point).ok_or_else(|| {
                    invalid(format!(
                        "tendon {tendon} has a segment out of shell {id}: cut it at the sides."
                    ))
                })?;
                let mut base = [0.0; 3];
                for (share, node) in shares.iter().zip(&fixed.coords) {
                    for i in 0..3 {
                        base[i] += share * node[i];
                    }
                }
                let moment = cross(minus(point, base), force);
                let forces = shares.iter().map(|s| {
                    let [f, m] = [force, moment].map(|v| v.map(|c| c * s));
                    [f[0], f[1], f[2], m[0], m[1], m[2]]
                });
                Ok(MemberLoad::SurfaceNodal {
                    forces: forces.collect(),
                })
            }
        }
    }
}

/// Share of each corner of a triangle or quadrilateral in a point over it: linear in the
/// triangle, bilinear in the other. None if the point is outside.
fn shares(corners: &[[Real; 3]], point: [Real; 3]) -> Option<Vec<Real>> {
    let near = |v: Real| (-1e-6..=1.0 + 1e-6).contains(&v);
    let corner = |r: Real, s: Real| match corners.len() {
        3 => vec![1.0 - r - s, r, s],
        _ => vec![(1.0 - r) * (1.0 - s), r * (1.0 - s), r * s, (1.0 - r) * s],
    };
    let rates = |r: Real, s: Real| match corners.len() {
        3 => [vec![-1.0, 1.0, 0.0], vec![-1.0, 0.0, 1.0]],
        _ => [vec![s - 1.0, 1.0 - s, s, -s], vec![r - 1.0, -r, r, 1.0 - r]],
    };
    let sum = |shares: &[Real]| {
        let mut p = [0.0; 3];
        for (share, c) in shares.iter().zip(corners) {
            for i in 0..3 {
                p[i] += share * c[i];
            }
        }
        p
    };
    if !matches!(corners.len(), 3 | 4) {
        return None;
    }
    // The distance to the point is normal to the surface at its foot.
    let (mut r, mut s) = (0.4, 0.4);
    for _ in 0..50 {
        let left = minus(point, sum(&corner(r, s)));
        let [a, b] = rates(r, s).map(|rate| sum(&rate));
        let (aa, ab, bb) = (dot(a, a), dot(a, b), dot(b, b));
        let (fa, fb) = (dot(a, left), dot(b, left));
        let det = aa * bb - ab * ab;
        if det <= 0.0 {
            return None;
        }
        let step = [(bb * fa - ab * fb) / det, (aa * fb - ab * fa) / det];
        (r, s) = (r + step[0], s + step[1]);
        if step[0].abs().max(step[1].abs()) < 1e-13 {
            break;
        }
    }
    let shares = corner(r, s);
    shares.iter().all(|v| near(*v)).then_some(shares)
}
