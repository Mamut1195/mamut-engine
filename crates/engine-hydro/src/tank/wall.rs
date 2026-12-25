//! Cylindrical wall under pressure that only changes with depth: exact solution for a constant
//! thickness.
//!
//! A vertical strip of the wall bends as a beam on the elastic foundation that the rings give:
//! `D·w'''' + (E·t/R²)·w = p`, with `D = E·t³/12(1 − ν²)`. The solution here is that of an
//! endless wall for each step and each change of slope of the pressure, in closed form, plus
//! four functions that decay from the two edges. Nothing grows with the height, so tall walls
//! lose no digits.
use crate::{finite, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use engine_geo::earth_pressure::{Distribution, Segment};

/// Relative rounding allowed between a depth and the height of the wall.
const DEPTH_TOLERANCE: Real = 1e-9;

/// Cylindrical wall. Its thickness goes apart, to [`Wall::solve_uniform`] or
/// [`Wall::solve_varying`]. Depths go down from its top.
///
/// Thin shell with small displacements; the thickness should be well below the radius. The
/// vertical force of the wall is not counted, and it changes the ring force only by `ν` times
/// itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wall {
    /// Radius of the middle of the thickness, m.
    pub radius: Real,
    /// Height, m.
    pub height: Real,
    /// Young's modulus, Pa.
    pub young: Real,
    /// Poisson's ratio, in `[0, 0.5)`.
    pub poisson: Real,
    /// Coefficient of thermal expansion, 1/K.
    pub expansion: Real,
    /// Upper edge.
    pub top: Edge,
    /// Lower edge.
    pub base: Edge,
}

/// How an edge of the wall is held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    /// Open top, or a base that slides on its foundation.
    Free,
    /// It turns but does not move.
    Hinged,
    /// It neither turns nor moves.
    Fixed,
    /// It does not move, and what holds it turns as a spring: between hinged and fixed.
    Elastic {
        /// Moment per metre that turns it 1 rad, N·m/(m·rad).
        rotation: Real,
    },
}

impl Edge {
    fn check(self) -> EResult<()> {
        if let Self::Elastic { rotation } = self {
            not_negative(
                rotation,
                "stiffness of the edge against rotation (N·m/m/rad)",
            )?;
        }
        Ok(())
    }
}

/// Change of temperature, K, the same at every depth.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Temperature {
    /// Rise at the middle of the thickness since the wall was free of stress.
    pub mean: Real,
    /// Inner face minus outer face, linear through the thickness.
    pub inner_minus_outer: Real,
}

/// Displacement and forces of the wall at a depth, per metre of its other direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallForces {
    /// Radial displacement, m, positive outward.
    pub displacement: Real,
    /// Its derivative along the depth, rad.
    pub rotation: Real,
    /// Ring force, N/m, positive in tension.
    pub hoop: Real,
    /// Vertical bending moment, N·m/m, positive with tension on the outer face.
    pub moment: Real,
    /// Bending moment of the ring, N·m/m, with the same sign.
    pub hoop_moment: Real,
    /// Shear, N/m, positive when what is above is pushed outward. At the base it is the inward
    /// force that the foundation gives.
    pub shear: Real,
}

/// Pressure of a liquid from its surface down to the base of the wall, for [`Wall`] or a panel
/// of [`Cells`](super::Cells). `surface` and `height` are depths from the top of the wall, m, and
/// `unit_weight` is in N/m³.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a surface above the wall or
/// not above its base, or a unit weight that is not positive.
pub fn hydrostatic(surface: Real, height: Real, unit_weight: Real) -> EResult<Distribution> {
    not_negative(
        surface,
        "depth of the liquid surface below the top of the wall (m)",
    )?;
    positive(unit_weight, "unit weight of the liquid (N/m³)")?;
    if finite(height, "height of the wall (m)")? <= surface {
        return Err(invalid(
            "Tank wall: the surface of the liquid must be above the base; leave out the pressure \
             of an empty tank.",
        ));
    }
    Distribution::new(vec![Segment {
        top: surface,
        bottom: height,
        at_top: 0.0,
        at_bottom: unit_weight * (height - surface),
    }])
}

impl Wall {
    pub(super) fn check(&self) -> EResult<()> {
        positive(self.radius, "radius of the wall (m)")?;
        positive(self.height, "height of the wall (m)")?;
        positive(self.young, "Young's modulus (Pa)")?;
        not_negative(self.expansion, "coefficient of thermal expansion (1/K)")?;
        self.top.check()?;
        self.base.check()?;
        if not_negative(self.poisson, "Poisson's ratio")? >= 0.5 {
            return Err(invalid("Tank wall: Poisson's ratio must be below 0.5."));
        }
        Ok(())
    }

    pub(super) fn check_thickness(&self, thickness: Real) -> EResult<Real> {
        if positive(thickness, "thickness of the wall (m)")? >= self.radius {
            return Err(invalid(
                "Tank wall: the thickness must be below the radius; this is a thin shell.",
            ));
        }
        Ok(thickness)
    }

    /// Bending stiffness `D`, N·m.
    pub(super) fn bending(&self, t: Real) -> Real {
        self.young * t * t * t / (12.0 * (1.0 - self.poisson * self.poisson))
    }

    /// Stiffness of the rings, Pa/m.
    pub(super) fn rings(&self, t: Real) -> Real {
        self.young * t / (self.radius * self.radius)
    }

    /// Curvature that a free strip and ring take from the temperature through the thickness.
    pub(super) fn thermal_curvature(&self, t: Real, temperature: &Temperature) -> Real {
        (1.0 + self.poisson) * self.expansion * temperature.inner_minus_outer / t
    }

    pub(super) fn check_temperature(temperature: &Temperature) -> EResult<()> {
        finite(temperature.mean, "mean change of temperature (K)")?;
        finite(
            temperature.inner_minus_outer,
            "temperature of the inner face minus the outer (K)",
        )?;
        Ok(())
    }

    /// The pressure on the wall, cut at its base.
    pub(super) fn pieces(&self, pressure: Option<&Distribution>) -> EResult<Vec<Segment>> {
        let Some(pressure) = pressure else {
            return Ok(Vec::new());
        };
        if pressure.height() < self.height * (1.0 - DEPTH_TOLERANCE) {
            return Err(invalid(format!(
                "Tank wall: the pressure ends at {} m and the wall at {} m; extend it, with zeros \
                 if nothing pushes there.",
                pressure.height(),
                self.height
            )));
        }
        Ok(pressure
            .segments()
            .iter()
            .filter(|s| s.top < self.height)
            .map(|s| {
                if s.bottom <= self.height {
                    return *s;
                }
                let part = (self.height - s.top) / (s.bottom - s.top);
                Segment {
                    bottom: self.height,
                    at_bottom: s.at_top + (s.at_bottom - s.at_top) * part,
                    ..*s
                }
            })
            .collect())
    }

    pub(super) fn check_depth(&self, depth: Real) -> EResult<Real> {
        if not_negative(depth, "depth (m)")? > self.height * (1.0 + DEPTH_TOLERANCE) {
            return Err(invalid(format!(
                "Tank wall: the depth {depth} m is below the base, at {} m.",
                self.height
            )));
        }
        Ok(depth.min(self.height))
    }

    /// Exact solution for a constant thickness, m. The pressure, Pa, is positive outward, and
    /// goes by its depth below the top of the wall; it must reach the base.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for sizes or a modulus that
    /// are not positive, a thickness not below the radius, Poisson's ratio outside `[0, 0.5)`,
    /// negative expansion, or a pressure that ends above the base.
    pub fn solve_uniform(
        &self,
        thickness: Real,
        pressure: Option<&Distribution>,
        temperature: Temperature,
    ) -> EResult<UniformWall> {
        self.check()?;
        self.check_thickness(thickness)?;
        Self::check_temperature(&temperature)?;
        let (bending, rings) = (self.bending(thickness), self.rings(thickness));
        let beta = math::sqrt(math::sqrt(rings / (4.0 * bending)));
        let mut sources = Vec::new();
        for s in self.pieces(pressure)? {
            let slope = (s.at_bottom - s.at_top) / (s.bottom - s.top);
            sources.push(Source {
                depth: s.top,
                step: s.at_top / rings,
                slope: slope / rings,
            });
            sources.push(Source {
                depth: s.bottom,
                step: -s.at_bottom / rings,
                slope: -slope / rings,
            });
        }
        let mut solution = UniformWall {
            wall: *self,
            thickness,
            bending,
            beta,
            temperature,
            thermal_curvature: self.thermal_curvature(thickness, &temperature),
            expansion: self.expansion * self.radius * temperature.mean,
            sources,
            edges: [0.0; 4],
        };
        solution.meet_edges()?;
        Ok(solution)
    }
}

/// A step and a change of slope of `p·R²/(E·t)` at a depth.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Source {
    depth: Real,
    step: Real,
    slope: Real,
}

/// Exact solution of a wall of constant thickness, from [`Wall::solve_uniform`].
#[derive(Clone, Debug, PartialEq)]
pub struct UniformWall {
    wall: Wall,
    thickness: Real,
    bending: Real,
    beta: Real,
    temperature: Temperature,
    thermal_curvature: Real,
    expansion: Real,
    sources: Vec<Source>,
    /// Factors of `e^-u·cos u` and `e^-u·sin u` from the top, and then from the base.
    edges: [Real; 4],
}

/// `w`, `w'/β`, `w''/β²` and `w'''/β³`.
type Derivatives = [Real; 4];

/// `e^-u·(a·cos u + b·sin u)` and its derivatives in `u ≥ 0`.
fn decay(u: Real, mut a: Real, mut b: Real) -> Derivatives {
    let (sin, cos) = math::sin_cos(u);
    let e = math::exp(-u);
    let mut d = [0.0; 4];
    for value in &mut d {
        *value = e * (a * cos + b * sin);
        (a, b) = (b - a, -a - b);
    }
    d
}

impl UniformWall {
    /// Derivatives without the functions of the edges.
    fn endless(&self, depth: Real) -> Derivatives {
        let mut d = [self.expansion, 0.0, 0.0, 0.0];
        for s in &self.sources {
            let x = depth - s.depth;
            let side = if x >= 0.0 { 1.0 } else { -1.0 };
            let u = self.beta * x.abs();
            if x >= 0.0 {
                d[0] += s.step + s.slope * x;
                d[1] += s.slope / self.beta;
            }
            // Odd part from the step, even part from the change of slope.
            let odd = decay(u, -s.step / 2.0, 0.0);
            let a = s.slope / (4.0 * self.beta);
            let even = decay(u, a, -a);
            let mut sign = 1.0;
            for i in 0..4 {
                d[i] += sign * (side * odd[i] + even[i]);
                sign *= side;
            }
        }
        d
    }

    /// Derivatives of the four functions of the edges.
    fn edge_functions(&self, depth: Real) -> [Derivatives; 4] {
        let top = self.beta * depth;
        let base = self.beta * (self.wall.height - depth);
        let mirror = |d: Derivatives| [d[0], -d[1], d[2], -d[3]];
        [
            decay(top, 1.0, 0.0),
            decay(top, 0.0, 1.0),
            mirror(decay(base, 1.0, 0.0)),
            mirror(decay(base, 0.0, 1.0)),
        ]
    }

    /// Finds the factors that meet the two conditions of each edge.
    fn meet_edges(&mut self) -> EResult<()> {
        let mut rows = [[0.0; 5]; 4];
        for (i, (edge, depth)) in [(self.wall.top, 0.0), (self.wall.base, self.wall.height)]
            .into_iter()
            .enumerate()
        {
            let endless = self.endless(depth);
            let functions = self.edge_functions(depth);
            // The moment is zero where the curvature is the thermal one.
            let curvature = self.thermal_curvature / (self.beta * self.beta);
            // Each one is a sum of the four derivatives that must have a value. The spring gives
            // M = k·w' at the base and −k·w' at the top.
            let unit = |order: usize| {
                let mut factors = [0.0; 4];
                factors[order] = 1.0;
                factors
            };
            let conditions = match edge {
                Edge::Free => [(unit(2), curvature), (unit(3), 0.0)],
                Edge::Hinged => [(unit(0), 0.0), (unit(2), curvature)],
                Edge::Fixed => [(unit(0), 0.0), (unit(1), 0.0)],
                Edge::Elastic { rotation } => {
                    // Over the larger stiffness, so that a very stiff spring is a fixed edge.
                    let own = self.bending * self.beta;
                    let sum = own + rotation;
                    let turn = rotation / sum * if i == 0 { -1.0 } else { 1.0 };
                    let bend = own / sum;
                    [(unit(0), 0.0), ([0.0, turn, bend, 0.0], bend * curvature)]
                }
            };
            let sum = |factors: &[Real; 4], d: &Derivatives| -> Real {
                factors.iter().zip(d).map(|(f, d)| f * d).sum()
            };
            for (j, (factors, value)) in conditions.into_iter().enumerate() {
                let row = &mut rows[2 * i + j];
                for (cell, function) in row.iter_mut().zip(&functions) {
                    *cell = sum(&factors, function);
                }
                row[4] = value - sum(&factors, &endless);
            }
        }
        self.edges = solve(rows)?;
        Ok(())
    }

    /// Displacement and forces at a depth below the top, m.
    ///
    /// # Errors
    /// `ENG-E-0008` for a value that is not finite, and `ENG-E-0010` for a depth outside the
    /// wall.
    pub fn at(&self, depth: Real) -> EResult<WallForces> {
        let depth = self.wall.check_depth(depth)?;
        let mut d = self.endless(depth);
        for (function, factor) in self.edge_functions(depth).iter().zip(self.edges) {
            for (sum, value) in d.iter_mut().zip(function) {
                *sum += factor * value;
            }
        }
        // What the conditions make zero, without the rounding of the sum.
        for (edge, at) in [(self.wall.top, 0.0), (self.wall.base, self.wall.height)] {
            if depth == at && edge != Edge::Free {
                d[0] = 0.0;
                if edge == Edge::Fixed {
                    d[1] = 0.0;
                }
            }
        }
        let b = self.beta;
        let state = [
            d[0],
            d[1] * b,
            self.bending * (self.thermal_curvature - d[2] * b * b),
            self.bending * d[3] * b * b * b,
        ];
        self.wall.forces(self.thickness, state, &self.temperature)
    }
}

impl Wall {
    /// Forces from the displacement, the rotation, the moment and the shear.
    pub(super) fn forces(
        &self,
        t: Real,
        [displacement, rotation, moment, shear]: [Real; 4],
        temperature: &Temperature,
    ) -> EResult<WallForces> {
        let thermal = self.bending(t) * self.thermal_curvature(t, temperature);
        let strain = displacement / self.radius - self.expansion * temperature.mean;
        Ok(WallForces {
            displacement: finite(displacement, "displacement (m)")?,
            rotation: finite(rotation, "rotation (rad)")?,
            hoop: finite(self.young * t * strain, "ring force (N/m)")?,
            moment: finite(moment, "moment (N·m/m)")?,
            hoop_moment: finite(
                self.poisson * moment + (1.0 - self.poisson) * thermal,
                "ring moment (N·m/m)",
            )?,
            shear: finite(shear, "shear (N/m)")?,
        })
    }
}

/// Gauss elimination with row pivoting.
fn solve(mut m: [[Real; 5]; 4]) -> EResult<[Real; 4]> {
    for k in 0..4 {
        let pivot = (k..4).fold(k, |p, i| if m[i][k].abs() > m[p][k].abs() { i } else { p });
        m.swap(k, pivot);
        let row = m[k];
        if row[k] == 0.0 || !row[k].is_finite() {
            return Err(invalid(
                "Tank wall: it is too short for its radius and thickness to be solved as a shell; \
                 treat it as a ring.",
            ));
        }
        for other in m.iter_mut().skip(k + 1) {
            let f = other[k] / row[k];
            for (cell, value) in other.iter_mut().zip(row) {
                *cell -= f * value;
            }
        }
    }
    let mut x = [0.0; 4];
    for k in (0..4).rev() {
        let known: Real = (k + 1..4).map(|j| m[k][j] * x[j]).sum();
        x[k] = (m[k][4] - known) / m[k][k];
    }
    Ok(x)
}
