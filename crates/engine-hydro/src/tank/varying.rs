//! Cylindrical wall of any thickness along its height, solved numerically.
//!
//! The four first-order equations of the wall in displacement, rotation, moment and shear are
//! integrated over short elements by Runge-Kutta of order 4. Each element gives its end forces
//! from its end displacements, and equilibrium at the nodes is a system of 2×2 blocks. Moment
//! and shear are continuous where the thickness jumps, as they must be.
use super::wall::{Temperature, Wall, WallForces};
use super::Edge;
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};
use engine_geo::earth_pressure::Distribution;

/// Longest element over the decay length `1/β` of its thinnest point.
const ELEMENT: Real = 0.2;
/// Runge-Kutta steps in an element.
const STEPS: usize = 16;
/// Largest number of elements; a wall far thinner than any real one would pass it.
const MAX_ELEMENTS: Real = 1e5;

type Block = [[Real; 2]; 2];
type Pair = [Real; 2];
/// Displacement, rotation, moment and shear.
type State = [Real; 4];

/// Part of the wall where thickness and pressure are linear.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Element {
    top: Real,
    length: Real,
    thickness: Pair,
    pressure: Pair,
}

/// Solution of a wall of any thickness, from [`Wall::solve_varying`].
#[derive(Clone, Debug, PartialEq)]
pub struct VaryingWall {
    wall: Wall,
    temperature: Temperature,
    elements: Vec<Element>,
    /// At the top of each element.
    states: Vec<State>,
}

impl Wall {
    /// Numerical solution for a thickness linear by pieces, given as `[depth, thickness]`, m,
    /// from the top (depth 0) to the base. Two points with the same depth make a step. The
    /// middle of the thickness stays at the same radius.
    ///
    /// Against [`Self::solve_uniform`] its error is below 1e-8 of the largest value.
    ///
    /// # Errors
    /// Those of [`Self::solve_uniform`], and `ENG-E-0010` for thickness points that are not in
    /// order of depth, or do not go from the top to the base.
    pub fn solve_varying(
        &self,
        thickness: &[[Real; 2]],
        pressure: Option<&Distribution>,
        temperature: Temperature,
    ) -> EResult<VaryingWall> {
        self.check()?;
        Self::check_temperature(&temperature)?;
        let elements = self.elements(thickness, pressure)?;
        let spans: Vec<Span> = elements
            .iter()
            .map(|e| self.span(e, &temperature))
            .collect::<EResult<_>>()?;
        let nodes = self.displacements(&spans)?;
        let states = spans
            .iter()
            .zip(nodes.windows(2))
            .map(|(s, u)| {
                let f = add(mul_vec(s.start[0], u[0]), mul_vec(s.start[1], u[1]));
                let f = add(f, s.start_load);
                [u[0][0], u[0][1], f[0], f[1]]
            })
            .collect();
        Ok(VaryingWall {
            wall: *self,
            temperature,
            elements,
            states,
        })
    }

    fn elements(
        &self,
        thickness: &[[Real; 2]],
        pressure: Option<&Distribution>,
    ) -> EResult<Vec<Element>> {
        let tolerance = 1e-9 * self.height;
        for &[depth, t] in thickness {
            finite(depth, "depth of a thickness (m)")?;
            self.check_thickness(t)?;
        }
        let ends = match (thickness.first(), thickness.last()) {
            (Some(first), Some(last)) if thickness.len() > 1 => {
                first[0].abs() <= tolerance && (last[0] - self.height).abs() <= tolerance
            }
            _ => false,
        };
        if !ends || thickness.windows(2).any(|p| p[1][0] < p[0][0]) {
            return Err(invalid(
                "Tank wall: give the thickness as [depth, thickness] from the top (depth 0) to the \
                 base, in order of depth.",
            ));
        }
        let pieces = self.pieces(pressure)?;
        let mut cuts: Vec<Real> = thickness.iter().map(|p| p[0]).collect();
        cuts.extend(pieces.iter().flat_map(|s| [s.top, s.bottom]));
        cuts.extend([0.0, self.height]);
        cuts.retain(|&c| (0.0..=self.height).contains(&c));
        cuts.sort_by(Real::total_cmp);
        cuts.dedup_by(|b, a| *b - *a <= tolerance);
        let mut elements = Vec::new();
        for c in cuts.windows(2) {
            let middle = (c[0] + c[1]) / 2.0;
            let line = |x: Real, a: [Real; 2], b: [Real; 2]| {
                a[1] + (b[1] - a[1]) * ((x - a[0]) / (b[0] - a[0]))
            };
            let t = thickness
                .windows(2)
                .find(|p| p[0][0] <= middle && middle < p[1][0])
                .map(|p| c_pair(c, |x| line(x, p[0], p[1])))
                .ok_or_else(|| invalid("Tank wall: the thickness has a gap; add a point."))?;
            let p = pieces
                .iter()
                .find(|s| s.top <= middle && middle < s.bottom)
                .map_or([0.0; 2], |s| {
                    c_pair(c, |x| line(x, [s.top, s.at_top], [s.bottom, s.at_bottom]))
                });
            let thin = t[0].min(t[1]);
            let beta = math::sqrt(math::sqrt(self.rings(thin) / (4.0 * self.bending(thin))));
            let length = c[1] - c[0];
            let count = (beta * length / ELEMENT).ceil().max(1.0);
            if count > MAX_ELEMENTS {
                return Err(invalid(
                    "Tank wall: it is too thin for its height; check the units of the thickness.",
                ));
            }
            for i in 0..count as usize {
                let (a, b) = (i as Real / count, (i + 1) as Real / count);
                let part = |v: Pair| [v[0] + (v[1] - v[0]) * a, v[0] + (v[1] - v[0]) * b];
                elements.push(Element {
                    top: c[0] + length * a,
                    length: length / count,
                    thickness: part(t),
                    pressure: part(p),
                });
            }
        }
        Ok(elements)
    }

    /// State after a part of an element, from 0 to 1, with the loads times `load`.
    fn advance(
        &self,
        e: &Element,
        temperature: &Temperature,
        mut y: State,
        part: Real,
        load: Real,
    ) -> State {
        let slope = |x: Real, y: State| -> State {
            let t = e.thickness[0] + (e.thickness[1] - e.thickness[0]) * x;
            let p = e.pressure[0] + (e.pressure[1] - e.pressure[0]) * x;
            let warm = self.young * t * self.expansion * temperature.mean / self.radius;
            [
                y[1],
                load * self.thermal_curvature(t, temperature) - y[2] / self.bending(t),
                -y[3],
                load * (p + warm) - self.rings(t) * y[0],
            ]
        };
        let h = part / STEPS as Real;
        let dx = h * e.length;
        let step = |y: State, k: State, f: Real| -> State {
            let mut z = y;
            for (a, b) in z.iter_mut().zip(k) {
                *a += f * b;
            }
            z
        };
        for i in 0..STEPS {
            let x = i as Real * h;
            let k1 = slope(x, y);
            let k2 = slope(x + h / 2.0, step(y, k1, dx / 2.0));
            let k3 = slope(x + h / 2.0, step(y, k2, dx / 2.0));
            let k4 = slope(x + h, step(y, k3, dx));
            for j in 0..4 {
                y[j] += dx / 6.0 * (k1[j] + 2.0 * (k2[j] + k3[j]) + k4[j]);
            }
        }
        y
    }

    /// Forces at the ends of an element from the displacements there.
    fn span(&self, e: &Element, temperature: &Temperature) -> EResult<Span> {
        let mut columns = [[0.0; 4]; 4];
        for (i, column) in columns.iter_mut().enumerate() {
            let mut unit = [0.0; 4];
            unit[i] = 1.0;
            *column = self.advance(e, temperature, unit, 1.0, 0.0);
        }
        let g = self.advance(e, temperature, [0.0; 4], 1.0, 1.0);
        let block = |r: usize, c: usize| -> Block {
            [
                [columns[c][r], columns[c + 1][r]],
                [columns[c][r + 1], columns[c + 1][r + 1]],
            ]
        };
        let (uu, uf, fu, ff) = (block(0, 0), block(0, 2), block(2, 0), block(2, 2));
        let inverse = invert(uf)?;
        let start = [negative(mul(inverse, uu)), inverse];
        let start_load = mul_vec(inverse, [-g[0], -g[1]]);
        Ok(Span {
            start,
            start_load,
            end: [plus(fu, mul(ff, start[0])), mul(ff, start[1])],
            end_load: add(mul_vec(ff, start_load), [g[2], g[3]]),
        })
    }

    /// Displacement and rotation of the nodes: block elimination from the top.
    fn displacements(&self, spans: &[Span]) -> EResult<Vec<Pair>> {
        let n = spans.len();
        // Row i: lower·u(i−1) + middle·u(i) + upper·u(i+1) = right, from the balance of forces.
        let mut upper: Vec<Block> = Vec::with_capacity(n + 1);
        let mut right: Vec<Pair> = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let above = i.checked_sub(1).map(|j| &spans[j]);
            let below = spans.get(i);
            let zero = [[0.0; 2]; 2];
            let mut lower = above.map_or(zero, |s| s.end[0]);
            let mut middle = above.map_or(zero, |s| s.end[1]);
            let mut over = zero;
            let mut load = above.map_or([0.0; 2], |s| [-s.end_load[0], -s.end_load[1]]);
            if let Some(s) = below {
                middle = plus(middle, negative(s.start[0]));
                over = negative(s.start[1]);
                load = add(load, s.start_load);
            }
            let edge = match i {
                0 => self.top,
                _ if i == n => self.base,
                _ => Edge::Free,
            };
            // A held displacement replaces the balance of the force that holds it: the shear is
            // the second row and works with the displacement, the moment with the rotation.
            if edge != Edge::Free {
                (lower[1], middle[1], over[1], load[1]) = ([0.0; 2], [1.0, 0.0], [0.0; 2], 0.0);
            }
            if let Edge::Elastic { rotation } = edge {
                middle[0][1] -= rotation;
            }
            if edge == Edge::Fixed {
                (lower[0], middle[0], over[0], load[0]) = ([0.0; 2], [0.0, 1.0], [0.0; 2], 0.0);
            }
            if let (Some(&u), Some(&r)) = (upper.last(), right.last()) {
                middle = plus(middle, negative(mul(lower, u)));
                let known = mul_vec(lower, r);
                load = [load[0] - known[0], load[1] - known[1]];
            }
            let inverse = invert(middle)?;
            upper.push(mul(inverse, over));
            right.push(mul_vec(inverse, load));
        }
        for i in (0..n).rev() {
            let known = mul_vec(upper[i], right[i + 1]);
            right[i] = [right[i][0] - known[0], right[i][1] - known[1]];
        }
        Ok(right)
    }
}

impl VaryingWall {
    /// Displacement and forces at a depth below the top, m. Where the thickness jumps, the ring
    /// force is that of the part below.
    ///
    /// # Errors
    /// `ENG-E-0008` for a value that is not finite, and `ENG-E-0010` for a depth outside the
    /// wall.
    pub fn at(&self, depth: Real) -> EResult<WallForces> {
        let depth = self.wall.check_depth(depth)?;
        let i = self
            .elements
            .partition_point(|e| e.top <= depth)
            .saturating_sub(1);
        let e = &self.elements[i];
        let part = ((depth - e.top) / e.length).clamp(0.0, 1.0);
        let state = self
            .wall
            .advance(e, &self.temperature, self.states[i], part, 1.0);
        let t = e.thickness[0] + (e.thickness[1] - e.thickness[0]) * part;
        self.wall.forces(t, state, &self.temperature)
    }
}

/// `f = start[0]·u₀ + start[1]·u₁ + start_load` at the top of an element, and the same at its
/// base, with `f` the moment and the shear.
struct Span {
    start: [Block; 2],
    start_load: Pair,
    end: [Block; 2],
    end_load: Pair,
}

fn c_pair(ends: &[Real], f: impl Fn(Real) -> Real) -> Pair {
    [f(ends[0]), f(ends[1])]
}

fn add(a: Pair, b: Pair) -> Pair {
    [a[0] + b[0], a[1] + b[1]]
}

fn plus(a: Block, b: Block) -> Block {
    [add(a[0], b[0]), add(a[1], b[1])]
}

fn negative(a: Block) -> Block {
    a.map(|row| row.map(|v| -v))
}

fn mul_vec(a: Block, x: Pair) -> Pair {
    a.map(|row| row[0] * x[0] + row[1] * x[1])
}

fn mul(a: Block, b: Block) -> Block {
    a.map(|row| {
        [
            row[0] * b[0][0] + row[1] * b[1][0],
            row[0] * b[0][1] + row[1] * b[1][1],
        ]
    })
}

fn invert(a: Block) -> EResult<Block> {
    let det = a[0][0] * a[1][1] - a[0][1] * a[1][0];
    if det == 0.0 || !det.is_finite() {
        return Err(invalid(
            "Tank wall: the system has no solution; check the thickness, the modulus and their \
             units.",
        ));
    }
    Ok([
        [a[1][1] / det, -a[0][1] / det],
        [-a[1][0] / det, a[0][0] / det],
    ])
}
