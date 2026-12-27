//! Areas of a thin-walled profile that deform in shear, by the energy of its shear flows.
//!
//! The bending of a profile changes along the member and pushes a flow along its walls. The
//! energy of that flow gives the area `As` of `γ = V / (G As)`, which a beam with shear
//! deformation needs. Open walls follow from equilibrium; in a cell, the flow is the one that
//! does not twist it, that of a force through the shear center.
use super::midline::Midline;
use super::pencil::Pencil;
use super::region::{between, dot, minus, Point};
use engine_core::math;
use engine_core::Real;

/// Areas that deform in shear, m².
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShearAreas {
    /// For a force along y and for one along z.
    pub along: [Real; 2],
    /// For the shear that goes with bending about the strong axis and about the weak one.
    pub principal: [Real; 2],
}

/// Points and weights of Gauss from 0 to 1, exact for the square of a quadratic flow.
const GAUSS: [[Real; 2]; 3] = [
    [0.112_701_665_379_258_31, 5.0 / 18.0],
    [0.5, 8.0 / 18.0],
    [0.887_298_334_620_741_7, 5.0 / 18.0],
];

/// Shear across a solid rectangle works over its thickness: 6/5 of the even one.
const ACROSS: Real = 6.0 / 5.0;

/// Flow in a wall for a unit force: at its start, and how the bending takes it away.
struct Flow {
    start: Real,
    /// Change of the longitudinal force of the wall, per length, at both ends.
    ends: [Real; 2],
}

impl Flow {
    fn at(&self, share: Real, length: Real) -> Real {
        let [a, b] = self.ends;
        self.start - length * share * (a + (b - a) * share / 2.0)
    }
}

impl Midline {
    /// `angle` is that of the weak axis, from y toward z.
    pub fn shear_areas(&self, angle: Real) -> ShearAreas {
        let compliance = self.shear_compliance();
        let along = |d: Point| {
            let row = compliance.map(|row| dot(row, d));
            1.0 / dot(row, d)
        };
        let (s, c) = (math::sin(angle), math::cos(angle));
        ShearAreas {
            along: [along([1.0, 0.0]), along([0.0, 1.0])],
            principal: [along([c, s]), along([-s, c])],
        }
    }

    /// `∫ qᵢ qⱼ / t ds` for unit forces along y and z, 1/m².
    fn shear_compliance(&self) -> [[Real; 2]; 2] {
        let mut area = 0.0;
        let mut first = [0.0; 2];
        for wall in &self.walls {
            let [a, b] = self.ends(wall);
            let part = self.length(wall) * wall.thickness;
            let middle = between(a, b, 0.5);
            area += part;
            first = [0, 1].map(|k| first[k] + part * middle[k]);
        }
        let center = first.map(|v| v / area);
        let nodes: Vec<Point> = self.nodes.iter().map(|p| minus(*p, center)).collect();
        let mut second = [[0.0; 2]; 2];
        for wall in &self.walls {
            let [a, b] = wall.ends.map(|n| nodes[n]);
            let part = self.length(wall) * wall.thickness / 6.0;
            for (i, row) in second.iter_mut().enumerate() {
                for (j, value) in row.iter_mut().enumerate() {
                    *value +=
                        part * (2.0 * (a[i] * a[j] + b[i] * b[j]) + a[i] * b[j] + b[i] * a[j]);
                }
            }
        }
        let [[yy, yz], [_, zz]] = second;
        let det = yy * zz - yz * yz;
        let whole = yy + zz;
        if det > 1e-12 * whole * whole {
            // Slope of the stresses over the section for a unit of change of each moment.
            let slopes = [[zz / det, -yz / det], [-yz / det, yy / det]];
            let flows = slopes.map(|slope| self.flows(&nodes, slope));
            return [0, 1].map(|i| [0, 1].map(|j| self.energy(&flows[i], &flows[j])));
        }
        // All the walls are in one line: across it, only the thickness works.
        let (s, c) = {
            let angle = math::atan2(2.0 * yz, yy - zz) / 2.0;
            (math::sin(angle), math::cos(angle))
        };
        let flow = self.flows(&nodes, [c / whole, s / whole]);
        let (line, across) = (self.energy(&flow, &flow), ACROSS / area);
        [
            [c * c * line + s * s * across, c * s * (line - across)],
            [c * s * (line - across), s * s * line + c * c * across],
        ]
    }

    /// Flows that balance stresses that change as `slope · r` along the member. They are the
    /// gradient of a potential, so that they twist no cell.
    fn flows(&self, nodes: &[Point], slope: Point) -> Vec<Flow> {
        let count = nodes.len();
        let mut system = Pencil::new(count - 1, count);
        let mut right = vec![0.0; count - 1];
        let mut known = Vec::with_capacity(self.walls.len());
        for wall in &self.walls {
            let length = self.length(wall);
            let ends = wall.ends.map(|n| wall.thickness * dot(slope, nodes[n]));
            // Mean flow taken away along the wall, and all of it at its end.
            let mean = length * (2.0 * ends[0] + ends[1]) / 6.0;
            let whole = length * (ends[0] + ends[1]) / 2.0;
            let per_length = wall.thickness / length;
            for (n, own, sign) in [
                (wall.ends[0], mean, -1.0),
                (wall.ends[1], whole - mean, 1.0),
            ] {
                if n == 0 {
                    continue;
                }
                right[n - 1] += own;
                for (m, other) in wall.ends.into_iter().zip([-1.0, 1.0]) {
                    if m > 0 {
                        system.add_stiffness(n - 1, m - 1, sign * other * per_length);
                    }
                }
            }
            known.push((ends, mean, per_length));
        }
        let mut potential = vec![0.0];
        potential.extend(system.solve_stiffness(right));
        let walls = self.walls.iter().zip(known);
        walls
            .map(|(wall, (ends, mean, per_length))| {
                let [a, b] = wall.ends;
                Flow {
                    start: per_length * (potential[b] - potential[a]) + mean,
                    ends,
                }
            })
            .collect()
    }

    fn energy(&self, one: &[Flow], other: &[Flow]) -> Real {
        let mut sum = 0.0;
        for (wall, (a, b)) in self.walls.iter().zip(one.iter().zip(other)) {
            let length = self.length(wall);
            for [share, weight] in GAUSS {
                sum += weight * length / wall.thickness * a.at(share, length) * b.at(share, length);
            }
        }
        sum
    }
}
