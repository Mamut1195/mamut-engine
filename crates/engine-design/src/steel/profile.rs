//! Profiles from their dimensions.
use super::joint;
use super::midline::{distance, Midline, Plate, Torsion, Wall};
use super::properties::Properties;
use super::region::{between, cross, dot, minus, Point, Region};
use super::shear_area::ShearAreas;
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Chords that stand for a quarter of a circle in a fillet or a bend.
const QUARTER: usize = 12;
/// Sides that stand for a round tube.
const TUBE_SIDES: usize = 64;

/// Width and thickness of a flange, m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flange {
    /// Width along z, m.
    pub width: Real,
    /// Thickness along y, m.
    pub thickness: Real,
}

/// Flat part of a wall, between the fillets or bends at its ends. It is what buckles locally.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flat {
    /// Both ends `[y, z]`, m, in the middle of the thickness.
    pub ends: [[Real; 2]; 2],
    /// Thickness, m.
    pub thickness: Real,
    /// Whether another wall holds each end.
    pub held: [bool; 2],
    /// Buckling coefficient for the largest compression of the flat, if it is not that of
    /// [`super::PlateField`] with simply supported edges.
    pub coefficient: Option<Real>,
}

impl Flat {
    /// Width, m.
    pub fn width(&self) -> Real {
        distance(self.ends[0], self.ends[1])
    }
}

/// Steel profile made of thin walls. `y` is the height and `z` the width.
///
/// Areas and moments of area are those of the solid plates with their fillets. The shear
/// center, warping, and torsion are those of thin walls along the middle of the thickness;
/// in rolled shapes the torsion constant counts the joints and their fillets too.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub(super) regions: Vec<Region>,
    pub(super) line: Midline,
    pub(super) torsion: Torsion,
    /// Diameter over thickness of a round tube, which has no flat walls.
    pub(super) round: Option<Real>,
    properties: Properties,
}

impl Profile {
    /// Profile of plates, as [`Plate`]s that do not overlap. A plate joins another when one of
    /// its ends touches it; a web goes from face to face of the flanges, not to their middle.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, or plates that overlap or are
    /// not joined.
    pub fn plates(plates: &[Plate]) -> EResult<Self> {
        Self::welded(plates, 0.0, &[])
    }

    /// Doubly or singly symmetric I with the middle of its height at the origin. `fillet` is
    /// the radius between web and flanges, or zero.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for dimensions out of range.
    pub fn i_section(
        height: Real,
        top: Flange,
        bottom: Flange,
        web: Real,
        fillet: Real,
    ) -> EResult<Self> {
        let half = positive(height, "height (m)")? / 2.0;
        let (high, low) = (half - top.thickness, bottom.thickness - half);
        let flange = |y: Real, f: Flange| Plate {
            from: [y, -f.width / 2.0],
            to: [y, f.width / 2.0],
            thickness: f.thickness,
        };
        let plates = [
            flange(half - top.thickness / 2.0, top),
            flange(bottom.thickness / 2.0 - half, bottom),
            wall([low, 0.0], [high, 0.0], web),
        ];
        let corners = [-1.0, 1.0].map(|s| {
            let z = s * web / 2.0;
            [
                ([low, z], [1.0, 0.0], [0.0, s], 2),
                ([high, z], [-1.0, 0.0], [0.0, s], 2),
            ]
        });
        room(high - low, 2.0 * fillet)?;
        room(top.width.min(bottom.width), web + 2.0 * fillet)?;
        let joints = [top, bottom].map(|f| joint::tee(f.thickness, web, fillet));
        let profile = Self::welded(&plates, fillet, corners.as_flattened())?;
        Ok(profile.with_joints(joints[0] + joints[1]))
    }

    /// Channel with flanges of constant thickness toward +z and the outer face of its web at
    /// z = 0; the middle of its height is at the origin.
    ///
    /// # Errors
    /// As [`Self::i_section`].
    pub fn channel(height: Real, flange: Flange, web: Real, fillet: Real) -> EResult<Self> {
        let half = positive(height, "height (m)")? / 2.0;
        let (t, inner) = (flange.thickness, half - flange.thickness);
        let plates = [
            wall([half - t / 2.0, web], [half - t / 2.0, flange.width], t),
            wall([t / 2.0 - half, web], [t / 2.0 - half, flange.width], t),
            wall([-half, web / 2.0], [half, web / 2.0], web),
        ];
        room(2.0 * inner, 2.0 * fillet)?;
        room(flange.width, web + fillet)?;
        let corners = [
            ([inner, web], [-1.0, 0.0], [0.0, 1.0], 2),
            ([-inner, web], [1.0, 0.0], [0.0, 1.0], 2),
        ];
        // The web already counts both corners.
        let joint = joint::corner(t, web, fillet) - t * math::powi(web, 3) / 3.0;
        Ok(Self::welded(&plates, fillet, &corners)?.with_joints(2.0 * joint))
    }

    /// Angle with its outer corner at the origin and its legs along +y and +z.
    ///
    /// # Errors
    /// As [`Self::i_section`].
    pub fn angle(height: Real, width: Real, thickness: Real, fillet: Real) -> EResult<Self> {
        let t = thickness;
        let plates = [
            wall([0.0, t / 2.0], [height, t / 2.0], t),
            wall([t / 2.0, t], [t / 2.0, width], t),
        ];
        room(height.min(width), t + fillet)?;
        let corners = [([t, t], [1.0, 0.0], [0.0, 1.0], 0)];
        // The first leg already counts the corner.
        let joint = joint::corner(t, t, fillet) - math::powi(t, 4) / 3.0;
        Ok(Self::welded(&plates, fillet, &corners)?.with_joints(joint))
    }

    /// Tee with its flange on top and the end of its stem at y = 0.
    ///
    /// # Errors
    /// As [`Self::i_section`].
    pub fn tee(height: Real, flange: Flange, stem: Real, fillet: Real) -> EResult<Self> {
        let inner = height - flange.thickness;
        let (y, z) = (height - flange.thickness / 2.0, flange.width / 2.0);
        let plates = [
            wall([y, -z], [y, z], flange.thickness),
            wall([0.0, 0.0], [inner, 0.0], stem),
        ];
        room(inner, fillet)?;
        room(flange.width, stem + 2.0 * fillet)?;
        let corners = [-1.0, 1.0].map(|s| {
            let corner = [inner, s * stem / 2.0];
            (corner, [-1.0, 0.0], [0.0, s], 1)
        });
        let joint = joint::tee(flange.thickness, stem, fillet);
        Ok(Self::welded(&plates, fillet, &corners)?.with_joints(joint))
    }

    /// Welded rectangular box centered at the origin: two flanges of the whole width, and two
    /// webs between them. For a tube with round corners see [`Self::bent`].
    ///
    /// # Errors
    /// As [`Self::i_section`].
    pub fn box_section(height: Real, width: Real, web: Real, flange: Real) -> EResult<Self> {
        let (y, z) = (height / 2.0 - flange, width / 2.0);
        room(2.0 * y, 0.0)?;
        room(width, 2.0 * web)?;
        let middle = y + flange / 2.0;
        Self::plates(&[
            wall([middle, -z], [middle, z], flange),
            wall([-middle, -z], [-middle, z], flange),
            wall([-y, web / 2.0 - z], [y, web / 2.0 - z], web),
            wall([-y, z - web / 2.0], [y, z - web / 2.0], web),
        ])
    }

    /// Solid rectangle centered at the origin, of any proportions. Its torsion constant and its
    /// warping are those of Saint-Venant, not those of a thin wall.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for dimensions out of range.
    pub fn rectangle(height: Real, width: Real) -> EResult<Self> {
        let (y, z) = (
            positive(height, "height (m)")? / 2.0,
            positive(width, "width (m)")? / 2.0,
        );
        let plate = if height >= width {
            wall([-y, 0.0], [y, 0.0], width)
        } else {
            wall([0.0, -z], [0.0, z], height)
        };
        let mut profile = Self::plates(&[plate])?;
        let solid = joint::rectangle(height.max(width), height.min(width));
        [profile.properties.torsion, profile.properties.warping] = solid;
        Ok(profile)
    }

    /// Round tube centered at the origin.
    ///
    /// # Errors
    /// As [`Self::i_section`].
    pub fn tube(diameter: Real, thickness: Real) -> EResult<Self> {
        let outer = positive(diameter, "diameter (m)")? / 2.0;
        let inner = outer - positive(thickness, "thickness (m)")?;
        room(inner, 0.0)?;
        // Polygons with the area of their circles.
        let step = 2.0 * PI / TUBE_SIDES as Real;
        let scale = math::sqrt(step / math::sin(step));
        let place = |radius: Real, i: usize| {
            let angle = (i as Real + 0.5) * step;
            [
                scale * radius * math::cos(angle),
                scale * radius * math::sin(angle),
            ]
        };
        let sides = 0..TUBE_SIDES;
        let nodes: Vec<_> = sides
            .clone()
            .map(|i| place((outer + inner) / 2.0, i))
            .collect();
        let walls = sides
            .clone()
            .map(|i| Wall {
                ends: [i, (i + 1) % TUBE_SIDES],
                thickness,
                plate: i,
                flat: None,
            })
            .collect();
        let regions = sides
            .map(|i| {
                let corners = vec![
                    place(inner, i),
                    place(outer, i),
                    place(outer, i + 1),
                    place(inner, i + 1),
                ];
                Region::new(corners, i)
            })
            .collect();
        let mut profile = Self::assemble(regions, Midline { nodes, walls })?;
        profile.properties.torsion = PI / 2.0 * (math::powi(outer, 4) - math::powi(inner, 4));
        profile.properties.warping = 0.0;
        profile.round = Some(diameter / thickness);
        Ok(profile)
    }

    /// Sheet bent along a line through the middle of its thickness: lipped channels, zeds,
    /// hats, and, when `closed`, rolled tubes. The `points` are the corners before bending and
    /// `radius` that of the middle of the thickness at every bend, or zero.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, a radius below half the thickness
    /// that is not zero, or bends that do not fit.
    pub fn bent(
        points: &[[Real; 2]],
        thickness: Real,
        radius: Real,
        closed: bool,
    ) -> EResult<Self> {
        positive(thickness, "thickness (m)")?;
        for value in points.iter().flatten() {
            finite(*value, "coordinate (m)")?;
        }
        if finite(radius, "bend radius (m)")? != 0.0 && radius < thickness / 2.0 {
            return Err(invalid(
                "The bend radius goes to the middle of the thickness: zero, or at least half of it.",
            ));
        }
        let count = points.len();
        if count < if closed { 3 } else { 2 } {
            return Err(invalid(
                "A bent profile needs two points, or three when closed.",
            ));
        }
        // Nodes, and whether the wall after each one is flat.
        let mut nodes: Vec<(Point, bool)> = Vec::new();
        let mut used = vec![0.0; count];
        for i in 0..count {
            if !closed && (i == 0 || i + 1 == count) {
                nodes.push((points[i], true));
                continue;
            }
            let [before, at, after] = [i + count - 1, i, i + 1].map(|k| points[k % count]);
            let unit = |to: Point| {
                let length = distance(at, to);
                minus(to, at).map(|v| v / length)
            };
            let (d, e) = (unit(before), unit(after));
            let bend = PI - math::acos(dot(d, e).clamp(-1.0, 1.0));
            if !bend.is_finite() || bend > PI - 0.05 {
                return Err(invalid(
                    "Consecutive points of a bent profile cannot coincide or fold back.",
                ));
            }
            let tangent = radius * math::tan(bend / 2.0);
            used[i] = tangent.max(thickness / 2.0 * math::tan(bend / 2.0));
            if radius == 0.0 || bend < 1e-9 {
                nodes.push((at, true));
                continue;
            }
            let chords = (bend / (PI / 2.0) * QUARTER as Real - 1e-6).ceil().max(1.0) as usize;
            let start = [at[0] + tangent * d[0], at[1] + tangent * d[1]];
            let sign = cross(minus(at, before), minus(after, at)).signum();
            // Out of the center of the bend, at its start.
            let out = [-sign * d[1] * radius, sign * d[0] * radius].map(|v| -v);
            let out = if dot(out, e) > 0.0 {
                out.map(|v| -v)
            } else {
                out
            };
            let center = minus(start, out);
            for k in 0..=chords {
                let angle = sign * bend * k as Real / chords as Real;
                let (s, c) = (math::sin(angle), math::cos(angle));
                nodes.push((
                    [
                        center[0] + c * out[0] - s * out[1],
                        center[1] + s * out[0] + c * out[1],
                    ],
                    k == chords,
                ));
            }
        }
        for i in 0..if closed { count } else { count - 1 } {
            let next = (i + 1) % count;
            room(distance(points[i], points[next]), used[i] + used[next])?;
        }
        let total = nodes.len();
        let place = |i: usize| nodes[i % total].0;
        let walls: Vec<_> = (0..if closed { total } else { total - 1 })
            .map(|i| Wall {
                ends: [i, (i + 1) % total],
                thickness,
                plate: i,
                flat: nodes[i].1.then(|| [0.0, distance(place(i), place(i + 1))]),
            })
            .collect();
        // Mitered corners: what one side gains the other loses, so the area is length times
        // thickness.
        let offset = |i: usize| {
            let ahead = (closed || i + 1 < total).then(|| direction(place(i), place(i + 1)));
            let behind = (closed || i > 0).then(|| direction(place(i + total - 1), place(i)));
            let a = ahead.or(behind).unwrap_or([1.0, 0.0]);
            let b = behind.unwrap_or(a);
            let share = thickness / 2.0 / (1.0 + dot(a, b));
            [-share * (a[1] + b[1]), share * (a[0] + b[0])]
        };
        let regions = walls
            .iter()
            .map(|wall| {
                let [i, j] = wall.ends;
                let side = |n: usize, sign: Real| {
                    let (p, o) = (place(n), offset(n));
                    [p[0] + sign * o[0], p[1] + sign * o[1]]
                };
                let corners = vec![side(i, 1.0), side(i, -1.0), side(j, -1.0), side(j, 1.0)];
                Region::new(corners, wall.plate)
            })
            .collect();
        let line = Midline {
            nodes: nodes.iter().map(|n| n.0).collect(),
            walls,
        };
        Self::assemble(regions, line)
    }

    /// Plates and the fillets at some corners, each with its two directions along the faces
    /// and the plate that takes its shear.
    fn welded(
        plates: &[Plate],
        fillet: Real,
        corners: &[(Point, Point, Point, usize)],
    ) -> EResult<Self> {
        if plates.is_empty() {
            return Err(invalid("A profile needs at least one plate."));
        }
        for plate in plates {
            positive(plate.thickness, "plate thickness (m)")?;
            for value in plate.from.into_iter().chain(plate.to) {
                finite(value, "plate coordinate (m)")?;
            }
            positive(plate.length(), "plate length (m)")?;
        }
        if finite(fillet, "fillet radius (m)")? < 0.0 {
            return Err(invalid("The fillet radius cannot be negative."));
        }
        for (i, plate) in plates.iter().enumerate() {
            if plates[..i].iter().any(|other| overlap(plate, other)) {
                return Err(invalid(
                    "The plates of a profile cannot overlap: end each one at the face of the other.",
                ));
            }
        }
        let mut regions: Vec<_> = plates
            .iter()
            .enumerate()
            .map(|(i, plate)| Region::new(plate.corners(), i))
            .collect();
        if fillet > 0.0 {
            regions.extend(corners.iter().map(|(corner, d, e, plate)| {
                let step = PI / 2.0 / QUARTER as Real;
                let radius = fillet * math::sqrt(step / math::sin(step));
                let mut points = vec![*corner];
                points.extend((0..=QUARTER).map(|i| {
                    let angle = i as Real * step;
                    let (a, b) = (
                        fillet - radius * math::sin(angle),
                        fillet - radius * math::cos(angle),
                    );
                    [0, 1].map(|k| corner[k] + a * d[k] + b * e[k])
                }));
                Region::new(points, *plate)
            }));
        }
        Self::assemble(regions, Midline::of_plates(plates, fillet)?)
    }

    fn with_joints(mut self, torsion: Real) -> Self {
        self.properties.torsion += torsion;
        self
    }

    fn assemble(regions: Vec<Region>, line: Midline) -> EResult<Self> {
        let count = line.walls.iter().map(|w| w.plate + 1).max().unwrap_or(0);
        let mut lengths = vec![0.0; count];
        for region in regions.iter().take(count) {
            // Clear length of a plate, from its area.
            let area = super::region::integral(&region.points, 0, |_| [1.0])[0];
            let wall = line.walls.iter().find(|w| w.plate == region.plate);
            lengths[region.plate] = wall.map_or(0.0, |w| area / w.thickness);
        }
        let torsion = line.torsion(&lengths)?;
        let properties = Properties::of(&regions, &torsion)?;
        Ok(Self {
            regions,
            line,
            torsion,
            round: None,
            properties,
        })
    }

    /// Properties of the whole profile.
    pub fn properties(&self) -> &Properties {
        &self.properties
    }

    /// Areas that deform in shear when the profile bends, by the energy of its flows along the
    /// middle of the walls, without the fillets. In a solid rectangle they are 5/6 of its area.
    pub fn shear_areas(&self) -> ShearAreas {
        self.line.shear_areas(self.properties.gross.angle)
    }

    /// Flat parts of its walls, in the order of the plates.
    pub fn flats(&self) -> Vec<Flat> {
        let of_wall = |wall: &Wall| {
            let [from, to] = wall.flat?;
            let ([a, b], length) = (self.line.ends(wall), self.line.length(wall));
            Some(Flat {
                ends: [between(a, b, from / length), between(a, b, to / length)],
                thickness: wall.thickness,
                held: wall.ends.map(|n| !self.line.free(n)),
                coefficient: None,
            })
        };
        self.line.walls.iter().filter_map(of_wall).collect()
    }
}

fn wall(from: Point, to: Point, thickness: Real) -> Plate {
    Plate {
        from,
        to,
        thickness,
    }
}

fn direction(a: Point, b: Point) -> Point {
    let length = distance(a, b);
    minus(b, a).map(|v| v / length)
}

fn room(available: Real, needed: Real) -> EResult<()> {
    finite(available, "profile dimension (m)")?;
    finite(needed, "profile dimension (m)")?;
    if available <= needed {
        return Err(invalid(format!(
            "The dimensions of the profile do not fit: {available} m have to be more than {needed} m."
        )));
    }
    Ok(())
}

/// Whether two plates share more than a touch: no side of either separates them.
fn overlap(a: &Plate, b: &Plate) -> bool {
    let (p, q) = (a.corners(), b.corners());
    let near = 1e-6 * a.length().max(b.length());
    let axes = [a, b].map(|plate| {
        let d = plate.direction();
        [d, [-d[1], d[0]]]
    });
    axes.as_flattened().iter().all(|axis| {
        let range = |points: &[Point]| {
            points
                .iter()
                .fold([Real::INFINITY, Real::NEG_INFINITY], |r, p| {
                    let x = dot(*p, *axis);
                    [r[0].min(x), r[1].max(x)]
                })
        };
        let (r, s) = (range(&p), range(&q));
        r[1].min(s[1]) - r[0].max(s[0]) > near
    })
}
