//! Local buckling of the walls of a steel profile in a section.
//!
//! In every plane of strains, each wall has the stresses of its material at both ends. From
//! them come its critical stress and its slenderness, and the part of its compressed width
//! that has buckled does not work: the strength of the section already knows it, about any
//! axis and with any axial force.
use super::joined::strain;
use super::material::Concrete;
use super::shape::Shape;
use crate::steel::{excess, idle, Curve, Edge, Elasticity, Plate, PlateField, PlateStress, RINGS};
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Places of the table of coefficients.
const PLACES: usize = 20;
/// Least stress ratio of the table: the compressed part of the wall is then a tenth of it.
const RATIO: Real = -9.0;

/// Wall of a profile that can buckle by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct SlenderWall {
    /// Its form and supports.
    pub form: WallForm,
    /// Whether concrete touches one side, so that it can only buckle to the other.
    pub against: bool,
    /// What works of the compressed width of a flat wall, or of the stress of a round one, for
    /// `√(stress/critical stress)`.
    pub curve: Curve,
}

/// Form of a [`SlenderWall`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WallForm {
    /// Flat, by the middle of its thickness.
    Flat {
        /// The clear part between its supports.
        plate: Plate,
        /// How both ends are held.
        edges: [Edge; 2],
        /// Share of the working width that stays next to the most compressed end when both are
        /// held and the other end has no compression, from 0 to 1. It goes to a half as the
        /// compression of both ends becomes the same.
        near_share: Real,
    },
    /// Round tube.
    Round {
        /// `[y, z]`, m.
        center: [Real; 2],
        /// To the middle of the thickness, m.
        radius: Real,
        /// Thickness, m.
        thickness: Real,
    },
}

/// A wall when the section has some strains.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallCheck {
    /// Position among the profiles of the section, and of the wall in it.
    pub place: [usize; 2],
    /// Largest compression, Pa.
    pub stress: Real,
    /// Critical stress for that compression, Pa.
    pub critical: Real,
    /// Critical stress over `π²E/(12(1 − ν²))·(t/b)²` in a flat wall, and over
    /// `E t/(r √(3(1 − ν²)))` in a round one.
    pub coefficient: Real,
    /// `√(stress/critical)`.
    pub slenderness: Real,
    /// What works, from the curve; 1 is all.
    pub share: Real,
}

/// Walls of a profile with their buckling coefficients. They do not depend on the steel nor on
/// the size of the walls, and finding them is slow: keep this for all the sections with them.
#[derive(Clone, Debug)]
pub struct SlenderWalls {
    walls: Vec<(SlenderWall, Tables)>,
    poisson: Real,
}

/// Coefficients of a flat wall with its first and its second end more compressed.
type Tables = [Vec<Real>; 2];

/// Walls of a profile with their critical stresses.
#[derive(Clone, Debug)]
pub(super) struct Local {
    walls: Vec<Ready>,
}

#[derive(Clone, Debug)]
struct Ready {
    wall: SlenderWall,
    /// Critical stress of a coefficient of one, Pa.
    unit: Real,
    tables: Tables,
}

/// What does not work.
pub(super) enum Lost {
    Nothing,
    /// Part of a flat wall.
    Strip(Plate),
    /// Share of the compression of all the profile.
    Compression(Real),
}

/// Stress of the other end, over that of the most compressed one, at a place of the table.
/// The coefficient over `(2 − ratio)²` changes little along it, and without the correction of
/// [`excess`], which has corners, it is smooth.
fn ratio(place: usize) -> Real {
    let last = 1.0 / (2.0 - RATIO);
    2.0 - 1.0 / (last + (1.0 - last) * place as Real / PLACES as Real)
}

fn table(
    field: PlateField,
    material: Elasticity,
    against: bool,
    second: bool,
) -> EResult<Vec<Real>> {
    let mut found = Vec::with_capacity(PLACES + 1);
    for i in 0..=PLACES {
        let r = ratio(i);
        let edges = if second { [r, 1.0] } else { [1.0, r] };
        let buckling = if against {
            field.buckling_against(material, edges)?
        } else {
            field.buckling(material, PlateStress { edges, shear: 0.0 }, None)?
        };
        let mut k = buckling.map_or(Real::INFINITY, |b| b.coefficient);
        if against {
            k *= 1.0 + excess(field.edges, edges);
        }
        found.push(finite(k, "buckling coefficient")? / ((2.0 - r) * (2.0 - r)));
    }
    Ok(found)
}

/// Coefficient from a table, by parabolas.
fn read(table: &[Real], ratio: Real) -> Real {
    let last = 1.0 / (2.0 - RATIO);
    let place = ((1.0 / (2.0 - ratio) - last) / (1.0 - last) * PLACES as Real).max(0.0);
    let i = (place as usize).clamp(1, PLACES - 1);
    let x = place - i as Real;
    let [a, b, c] = [table[i - 1], table[i], table[i + 1]];
    let value = b + x * (c - a) / 2.0 + x * x * (a - 2.0 * b + c) / 2.0;
    value * (2.0 - ratio) * (2.0 - ratio)
}

impl SlenderWalls {
    /// Finds the coefficients. `poisson` is Poisson's ratio of the steel.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, a wall without any held edge, or
    /// with an elastic one, whose coefficient does depend on the steel.
    pub fn new(walls: Vec<SlenderWall>, poisson: Real) -> EResult<Self> {
        // Any modulus gives the same coefficients.
        let material = elasticity(1e11, poisson)?;
        let mut known: Vec<([Edge; 2], bool, Tables)> = Vec::new();
        let mut ready = Vec::with_capacity(walls.len());
        for wall in walls {
            wall.curve.reduction(0.0)?;
            let tables = match wall.form {
                WallForm::Round {
                    center,
                    radius,
                    thickness,
                } => {
                    finite(center[0], "center (m)")?;
                    finite(center[1], "center (m)")?;
                    positive(radius, "radius (m)")?;
                    if positive(thickness, "thickness (m)")? >= radius {
                        return Err(invalid("The thickness of a round wall is over its radius."));
                    }
                    [vec![], vec![]]
                }
                WallForm::Flat {
                    plate,
                    edges,
                    near_share,
                } => {
                    for value in plate.from.into_iter().chain(plate.to) {
                        finite(value, "end of a wall (m)")?;
                    }
                    positive(plate.length(), "wall width (m)")?;
                    positive(plate.thickness, "thickness (m)")?;
                    if !(0.0..=1.0).contains(&near_share) {
                        return Err(invalid("near_share goes from 0 to 1."));
                    }
                    if edges.iter().any(|e| matches!(e, Edge::Elastic(_))) {
                        return Err(invalid(
                            "The edges of a wall of a section are free, simple, or clamped.",
                        ));
                    }
                    let seen = known.iter().find(|k| k.0 == edges && k.1 == wall.against);
                    if let Some((_, _, tables)) = seen {
                        tables.clone()
                    } else {
                        let field = PlateField {
                            width: 1.0,
                            thickness: 0.01,
                            edges,
                        };
                        let first = table(field, material, wall.against, false)?;
                        let second = if edges[0] == edges[1] {
                            first.clone()
                        } else {
                            table(field, material, wall.against, true)?
                        };
                        let tables = [first, second];
                        known.push((edges, wall.against, tables.clone()));
                        tables
                    }
                }
            };
            ready.push((wall, tables));
        }
        Ok(Self {
            walls: ready,
            poisson,
        })
    }
}

fn elasticity(e: Real, poisson: Real) -> EResult<Elasticity> {
    let g = e / (2.0 * (1.0 + finite(poisson, "Poisson's ratio")?));
    Elasticity { e, g }.checked()
}

impl Local {
    pub fn new(walls: &SlenderWalls, shape: &Shape, curve: &Concrete) -> EResult<Self> {
        let e = positive(curve.tangent(0.0), "start of the curve of the steel (Pa)")?;
        let nu = walls.poisson;
        let material = elasticity(e, nu)?;
        let ready = |(wall, tables): &(SlenderWall, Tables)| {
            let unit = match wall.form {
                WallForm::Round {
                    radius, thickness, ..
                } => e * thickness / radius / math::sqrt(3.0 * (1.0 - nu * nu)),
                WallForm::Flat { plate, .. } => {
                    inside(shape, &plate)?;
                    material.plate_stress(plate.thickness / plate.length())
                }
            };
            Ok(Ready {
                wall: wall.clone(),
                unit,
                tables: tables.clone(),
            })
        };
        let walls = walls.walls.iter().map(ready).collect::<EResult<_>>()?;
        Ok(Self { walls })
    }

    pub fn shift(&mut self, [y, z]: [Real; 2]) {
        let moved = |p: [Real; 2]| [p[0] + y, p[1] + z];
        for ready in &mut self.walls {
            match &mut ready.wall.form {
                WallForm::Flat { plate, .. } => {
                    (plate.from, plate.to) = (moved(plate.from), moved(plate.to));
                }
                WallForm::Round { center, .. } => *center = moved(*center),
            }
        }
    }

    /// Each compressed wall for the strains of the profile, and what it loses.
    pub fn checks(&self, own: [Real; 3], curve: &Concrete) -> Vec<(WallCheck, Lost)> {
        let walls = self.walls.iter().enumerate();
        walls
            .filter_map(|(i, ready)| {
                let (mut check, lost) = ready.check(own, curve)?;
                check.place[1] = i;
                Some((check, lost))
            })
            .collect()
    }
}

/// Rejects a wall that is not steel of the profile.
fn inside(shape: &Shape, plate: &Plate) -> EResult<()> {
    let middle = [0, 1].map(|i| (plate.from[i] + plate.to[i]) / 2.0);
    let within = plate.corners().into_iter().all(|corner| {
        let near = [0, 1].map(|i| corner[i] + 1e-3 * (middle[i] - corner[i]));
        shape.contains(near)
    });
    if within && shape.contains(middle) {
        Ok(())
    } else {
        Err(invalid(
            "A wall that can buckle must be a part of its profile: give the middle line of its flat part and its thickness.",
        ))
    }
}

impl Ready {
    fn check(&self, own: [Real; 3], curve: &Concrete) -> Option<(WallCheck, Lost)> {
        let stress = |compression: Real| {
            if compression < 0.0 {
                -curve.stress(-compression, -compression)
            } else {
                curve.stress(compression, compression)
            }
        };
        let judged = |largest: Real, coefficient: Real| {
            let critical = coefficient * self.unit;
            let slenderness = math::sqrt(largest / critical);
            WallCheck {
                place: [0; 2],
                stress: largest,
                critical,
                coefficient,
                slenderness,
                // The curve was tried when the wall was made.
                share: self.wall.curve.reduction(slenderness).unwrap_or(0.0),
            }
        };
        match self.wall.form {
            WallForm::Round { center, radius, .. } => {
                let most = radius * math::hypot(own[1], own[2]) - strain(own, center);
                let largest = stress(most);
                if most <= 0.0 || largest <= 0.0 {
                    return None;
                }
                let check = judged(largest, if self.wall.against { RINGS } else { 1.0 });
                Some((check, Lost::Compression(1.0 - check.share)))
            }
            WallForm::Flat {
                plate,
                edges,
                near_share,
            } => {
                let ends = [plate.from, plate.to].map(|p| -strain(own, p));
                let first = ends[0] >= ends[1];
                let [most, other] = if first { ends } else { [ends[1], ends[0]] };
                let largest = stress(most);
                if most <= 0.0 || largest <= 0.0 {
                    return None;
                }
                let table = &self.tables[usize::from(!first)];
                let ratio = (stress(other) / largest).min(1.0);
                let mut coefficient = read(table, ratio);
                if self.wall.against {
                    let stresses = if first { [1.0, ratio] } else { [ratio, 1.0] };
                    coefficient /= 1.0 + excess(edges, stresses);
                }
                let check = judged(largest, coefficient);
                let held = edges.map(|e| e != Edge::Free);
                // With the same stress at both ends there is no nearest one: without this, a
                // small turn of the strains would move what works from one end to the other.
                let near = 0.5 + (near_share - 0.5) * (1.0 - ratio.max(0.0));
                let [from, to] = idle(held, ends, plate.length(), check.share, near);
                let length = plate.length();
                let lost = if to - from > 1e-9 * length {
                    Lost::Strip(plate.part(from / length, to / length))
                } else {
                    Lost::Nothing
                };
                Some((check, lost))
            }
        }
    }
}
