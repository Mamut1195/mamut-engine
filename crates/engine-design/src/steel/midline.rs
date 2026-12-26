//! Thin walls as lines: how they join, how they warp, and where the shear center is.
use super::pencil::Pencil;
use super::region::{between, cross, dot, minus, Point};
use crate::invalid;
use engine_core::math;
use engine_core::{EResult, Real};

/// Loss of the torsion constant at each free end of a plate, over t⁴: the solution of
/// Saint-Venant for a long rectangle, `(32/π⁵)·Σ 1/n⁵` for odd n.
pub(super) const FREE_END: Real = 0.105_043_9;

/// Flat rectangular plate, by the line through the middle of its thickness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plate {
    /// One end `[y, z]`, m.
    pub from: [Real; 2],
    /// The other end, m.
    pub to: [Real; 2],
    /// Thickness, m.
    pub thickness: Real,
}

impl Plate {
    pub(crate) fn length(&self) -> Real {
        distance(self.from, self.to)
    }

    /// Unit vector from one end to the other.
    pub(super) fn direction(&self) -> Point {
        let length = self.length();
        minus(self.to, self.from).map(|v| v / length)
    }

    /// Stretch between two shares of the way from one end to the other.
    pub(crate) fn part(&self, from: Real, to: Real) -> Self {
        Self {
            from: between(self.from, self.to, from),
            to: between(self.from, self.to, to),
            ..*self
        }
    }

    pub(crate) fn corners(&self) -> Vec<Point> {
        let [y, z] = self.direction().map(|v| v * self.thickness / 2.0);
        let side = |p: Point, sign: Real| [p[0] - sign * z, p[1] + sign * y];
        vec![
            side(self.from, 1.0),
            side(self.from, -1.0),
            side(self.to, -1.0),
            side(self.to, 1.0),
        ]
    }
}

pub(super) fn distance(a: Point, b: Point) -> Real {
    math::hypot(b[0] - a[0], b[1] - a[1])
}

/// Straight wall between two nodes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Wall {
    pub ends: [usize; 2],
    pub thickness: Real,
    pub plate: usize,
    /// Clear part between other walls and their fillets, from the first node, m. `None` in the
    /// chords of an arc.
    pub flat: Option<[Real; 2]>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Midline {
    pub nodes: Vec<Point>,
    pub walls: Vec<Wall>,
}

/// What torsion does to the midline.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Torsion {
    pub shear_center: Point,
    /// Saint-Venant constant, m⁴, and the part of it due to flow around cells.
    pub constant: Real,
    pub cells: Real,
    /// Shear flow in each wall for a unit of `G θ'`, m²: zero outside the cells.
    pub flows: Vec<Real>,
    /// Vlasov constant, m⁶.
    pub warping: Real,
    /// Plastic torsion over the shear yield stress without cells, m³.
    pub plastic: Real,
}

impl Midline {
    /// Joins plates whose ends touch the face or the end of another. `fillet` only shortens
    /// the flat parts.
    pub fn of_plates(plates: &[Plate], fillet: Real) -> EResult<Self> {
        let size = plates.iter().map(Plate::length).fold(0.0, Real::max);
        let near = 1e-6 * size;
        // Places of each plate where there is a node, with the clearance that the other needs.
        let mut places: Vec<Vec<(Real, Real)>> = vec![Vec::new(); plates.len()];
        let mut ends: Vec<[Real; 2]> = plates.iter().map(|p| [0.0, p.length()]).collect();
        for (i, plate) in plates.iter().enumerate() {
            let d = plate.direction();
            for (j, other) in plates.iter().enumerate() {
                if i == j {
                    continue;
                }
                let e = other.direction();
                let sine = cross(d, e);
                for (k, end) in [plate.from, plate.to].into_iter().enumerate() {
                    if sine.abs() < 1e-6 {
                        if distance(end, other.from).min(distance(end, other.to)) <= near {
                            places[i].push((ends[i][k], 0.0));
                        }
                        continue;
                    }
                    let gap = minus(other.from, end);
                    // Where both lines meet: from this end, and along the other plate.
                    let ahead = cross(gap, e) / sine;
                    let along = cross(gap, d) / sine;
                    let slant = dot(d, e).abs() / sine.abs();
                    let half = |a: &Plate, b: &Plate| {
                        a.thickness / 2.0 / sine.abs() + b.thickness / 2.0 * slant + near
                    };
                    let (reach, stub) = (half(other, plate), half(plate, other));
                    let length = other.length();
                    if ahead.abs() > reach || along < -stub || along > length + stub {
                        continue;
                    }
                    let own = if k == 0 {
                        ahead
                    } else {
                        plate.length() + ahead
                    };
                    ends[i][k] = own;
                    places[i].push((own, reach - near + fillet));
                    // What sticks out past the joint by less than a thickness is the corner.
                    if along <= stub {
                        ends[j][0] = along;
                    } else if along >= length - stub {
                        ends[j][1] = along;
                    }
                    places[j].push((along, stub - near + fillet));
                }
            }
        }
        let mut line = Self {
            nodes: Vec::new(),
            walls: Vec::new(),
        };
        for (i, plate) in plates.iter().enumerate() {
            let mut stops = places[i].clone();
            stops.extend(ends[i].map(|x| (x, 0.0)));
            stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut joined: Vec<(Real, Real)> = Vec::new();
            for (x, clear) in stops {
                match joined.last_mut() {
                    Some(last) if x - last.0 <= 2.0 * near => last.1 = last.1.max(clear),
                    _ => joined.push((x, clear)),
                }
            }
            for pair in joined.windows(2) {
                let ([a, clear_a], [b, clear_b]) = (pair[0].into(), pair[1].into());
                let length = b - a;
                let node = |line: &mut Self, x: Real| {
                    let d = plate.direction();
                    line.node(
                        [plate.from[0] + x * d[0], plate.from[1] + x * d[1]],
                        4.0 * near,
                    )
                };
                let ends = [node(&mut line, a), node(&mut line, b)];
                let flat = [clear_a, length - clear_b];
                line.walls.push(Wall {
                    ends,
                    thickness: plate.thickness,
                    plate: i,
                    flat: (flat[1] > flat[0]).then_some(flat),
                });
            }
        }
        line.connected()
    }

    /// The node at a place, new if there was none.
    fn node(&mut self, at: Point, near: Real) -> usize {
        let found = self.nodes.iter().position(|p| distance(*p, at) <= near);
        found.unwrap_or_else(|| {
            self.nodes.push(at);
            self.nodes.len() - 1
        })
    }

    fn connected(self) -> EResult<Self> {
        let mut seen = vec![false; self.nodes.len()];
        seen[0] = true;
        for _ in 0..self.nodes.len() {
            for wall in &self.walls {
                let any = wall.ends.iter().any(|n| seen[*n]);
                wall.ends.iter().for_each(|n| seen[*n] |= any);
            }
        }
        if seen.contains(&false) {
            return Err(invalid(
                "The plates of a profile are not joined: an end of each one has to touch the face or the end of another. Give plates that lie face to face as one thicker plate.",
            ));
        }
        Ok(self)
    }

    pub fn ends(&self, wall: &Wall) -> [Point; 2] {
        wall.ends.map(|n| self.nodes[n])
    }

    pub fn length(&self, wall: &Wall) -> Real {
        let [a, b] = self.ends(wall);
        distance(a, b)
    }

    /// Whether a node belongs to a single wall.
    pub fn free(&self, node: usize) -> bool {
        self.walls.iter().filter(|w| w.ends.contains(&node)).count() == 1
    }

    /// Warping without shear strain in open walls and with a constant flow around each cell.
    ///
    /// `lengths` are the real ones of the plates, without the overlap of the joints.
    pub fn torsion(&self, lengths: &[Real]) -> EResult<Torsion> {
        let count = self.nodes.len();
        let mut mass = 0.0;
        let mut center = [0.0; 2];
        for wall in &self.walls {
            let area = self.length(wall) * wall.thickness;
            let middle = {
                let [a, b] = self.ends(wall);
                between(a, b, 0.5)
            };
            mass += area;
            center = [center[0] + area * middle[0], center[1] + area * middle[1]];
        }
        let center = center.map(|v| v / mass);
        let nodes: Vec<_> = self.nodes.iter().map(|p| minus(*p, center)).collect();
        // Shear strain of the midline per unit of twist: w' + r, with r the lever arm.
        let arm = |wall: &Wall| {
            let [a, b] = wall.ends.map(|n| nodes[n]);
            cross(a, b) / distance(a, b)
        };
        // Its energy is least; the warping of the first node is zero.
        let mut system = Pencil::new(count - 1, count);
        let mut right = vec![0.0; count - 1];
        for wall in &self.walls {
            let per_length = wall.thickness / self.length(wall);
            for (n, sign) in wall.ends.into_iter().zip([-1.0, 1.0]) {
                if n == 0 {
                    continue;
                }
                right[n - 1] -= sign * wall.thickness * arm(wall);
                for (m, other) in wall.ends.into_iter().zip([-1.0, 1.0]) {
                    if m > 0 {
                        system.add_stiffness(n - 1, m - 1, sign * other * per_length);
                    }
                }
            }
        }
        let mut warp = vec![0.0];
        warp.extend(system.solve_stiffness(right));
        let whole: Real = self.walls.iter().map(|w| self.length(w)).sum();
        let flows: Vec<_> = self
            .walls
            .iter()
            .map(|wall| {
                let [a, b] = wall.ends;
                let strain = (warp[b] - warp[a]) / self.length(wall) + arm(wall);
                // Rounding must not make a cell of an open profile.
                if strain.abs() < 1e-9 * whole {
                    0.0
                } else {
                    wall.thickness * strain
                }
            })
            .collect();
        let integrate = |f: &dyn Fn(usize) -> Real, g: &dyn Fn(usize) -> Real| -> Real {
            let part = |wall: &Wall| {
                let [a, b] = wall.ends;
                let (fa, fb, ga, gb) = (f(a), f(b), g(a), g(b));
                self.length(wall) * wall.thickness / 6.0
                    * (2.0 * (fa * ga + fb * gb) + fa * gb + fb * ga)
            };
            self.walls.iter().map(part).sum()
        };
        // Moving the pole adds a plane to the warping; at the shear center it has no moments.
        let (y, z) = (|n: usize| nodes[n][0], |n: usize| nodes[n][1]);
        let w = |n: usize| warp[n];
        let (yy, zz, yz) = (integrate(&y, &y), integrate(&z, &z), integrate(&y, &z));
        let (wy, wz) = (integrate(&w, &y), integrate(&w, &z));
        let det = yy * zz - yz * yz;
        let pole = if det <= 1e-12 * (yy + zz) * (yy + zz) {
            // All in one line.
            [0.0; 2]
        } else {
            [(wy * yz - wz * yy) / det, (wy * zz - wz * yz) / det]
        };
        let turned = |n: usize| warp[n] + pole[0] * nodes[n][1] - pole[1] * nodes[n][0];
        let mean = integrate(&turned, &|_| 1.0) / mass;
        let about = |n: usize| turned(n) - mean;
        let mut warping = integrate(&about, &about);
        let (mut cells, mut plates, mut plastic) = (0.0, 0.0, 0.0);
        for (wall, flow) in self.walls.iter().zip(&flows) {
            cells += flow * arm(wall) * self.length(wall);
            let t = wall.thickness;
            if *flow == 0.0 {
                // Warping across the thickness, which is all there is in an angle or a tee.
                let [a, b] = wall.ends.map(|n| minus(nodes[n], pole));
                let along = minus(b, a).map(|v| v / self.length(wall));
                let (from, to) = (dot(a, along), dot(b, along));
                warping += t * t * t / 36.0 * (to * to * to - from * from * from);
            }
            for node in wall.ends {
                if self.free(node) {
                    plates -= FREE_END * t * t * t * t;
                    plastic -= t * t * t / 12.0;
                }
            }
        }
        let mut thickness = vec![0.0; lengths.len()];
        for wall in &self.walls {
            thickness[wall.plate] = wall.thickness;
        }
        for (length, t) in lengths.iter().zip(thickness) {
            plates += length * t * t * t / 3.0;
            plastic += length * t * t / 2.0;
        }
        Ok(Torsion {
            shear_center: [pole[0] + center[0], pole[1] + center[1]],
            constant: plates + cells,
            cells,
            flows,
            warping,
            plastic,
        })
    }
}
