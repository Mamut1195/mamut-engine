//! Integrals over the height of a section made of strips and thin sheets.
//!
//! The transverse shear stiffness is the one that stores the energy of the shear stresses in
//! equilibrium with the bending stresses, as in the formula of Jourawski for beams. It gives
//! 5/6 of the thickness for a homogeneous plate.
use super::{AreaMass, FreeStrain, Plane, Section, Stiffness};
use crate::{invalid, matrices::solve};
use engine_core::math;
use engine_core::{EResult, Real};

/// Part of the height with the same material. Strips may overlap: their stiffness adds up.
#[derive(Clone, Copy, Debug)]
pub(super) struct Strip {
    pub from: Real,
    pub to: Real,
    /// Stresses for strains in the plane, Pa.
    pub plane: Plane,
    /// Stresses for the transverse shear strains `[γx, γy]`, Pa.
    pub shear: [[Real; 2]; 2],
    /// Stress held back per kelvin, Pa/K.
    pub thermal: [Real; 3],
    pub density: Real,
}

/// Thin sheet at one height, with its own small bending stiffness.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sheet {
    pub at: Real,
    /// Forces for strains, N/m.
    pub membrane: Plane,
    /// Moments for curvatures about its own centroid, N·m.
    pub bending: Plane,
    /// Force held back per kelvin, N/m/K.
    pub thermal: [Real; 3],
    pub mass: Real,
}

#[derive(Clone, Debug)]
pub(super) struct Profile {
    strips: Vec<Strip>,
    sheets: Vec<Sheet>,
    /// Strains and curvatures for unit forces and moments.
    flexibility: [[Real; 6]; 6],
}

/// 3-point Gauss rule on `[0, 1]`: exact up to degree 5.
const GAUSS: [(Real, Real); 3] = [
    (0.112_701_665_379_258_31, 5.0 / 18.0),
    (0.5, 8.0 / 18.0),
    (0.887_298_334_620_741_7, 5.0 / 18.0),
];

fn times(m: &Plane, v: [Real; 3]) -> [Real; 3] {
    m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}

impl Profile {
    /// `twist` is a twisting stiffness that the strips do not have, N·m.
    pub fn new(strips: Vec<Strip>, sheets: Vec<Sheet>, twist: Real) -> EResult<(Self, Section)> {
        let mut d = [[0.0; 6]; 6];
        let mut mass = AreaMass::default();
        let mut add = |at: [usize; 2], m: &Plane, factor: Real| {
            for i in 0..3 {
                for j in 0..3 {
                    d[at[0] + i][at[1] + j] += m[i][j] * factor;
                }
            }
        };
        for s in &strips {
            let height = s.to - s.from;
            let middle = (s.from + s.to) / 2.0;
            let second = height * middle * middle + height * height * height / 12.0;
            add([0, 0], &s.plane, height);
            add([0, 3], &s.plane, height * middle);
            add([3, 0], &s.plane, height * middle);
            add([3, 3], &s.plane, second);
            mass.total += s.density * height;
            mass.first_moment += s.density * height * middle;
            mass.second_moment += s.density * second;
        }
        for s in &sheets {
            add([0, 0], &s.membrane, 1.0);
            add([0, 3], &s.membrane, s.at);
            add([3, 0], &s.membrane, s.at);
            add([3, 3], &s.membrane, s.at * s.at);
            add([3, 3], &s.bending, 1.0);
            mass.total += s.mass;
            mass.first_moment += s.mass * s.at;
            mass.second_moment += s.mass * s.at * s.at;
        }
        d[5][5] += twist;
        let unit = std::array::from_fn(|i| std::array::from_fn(|j| Real::from(i == j)));
        let profile = Self {
            strips,
            sheets,
            flexibility: solve(d, unit)?,
        };
        let block = |row: usize, col: usize| {
            std::array::from_fn(|i| std::array::from_fn(|j| d[row + i][col + j]))
        };
        let stiffness = Stiffness {
            membrane: block(0, 0),
            coupling: without_rounding(block(0, 3), &block(0, 0), &block(3, 3)),
            bending: block(3, 3),
            shear: profile.shear_stiffness()?,
        };
        let section = Section::from_stiffness(&stiffness, mass)?;
        Ok((profile, section))
    }

    /// Transverse shear flow `[τx, τy]` at a height for unit `Vx` and `Vy`, by columns.
    ///
    /// Each shear is the slope of its own bending moment and the other resultants do not
    /// change, which is what happens in a plate that bends into a cylinder along either axis.
    /// A sheet counts from its own height on.
    pub fn flow(&self, z: Real) -> [[Real; 2]; 2] {
        let mut flow = [[0.0; 2]; 2];
        for (column, moment) in [3, 4].into_iter().enumerate() {
            let strain: [Real; 6] = self.flexibility.map(|row| row[moment]);
            let (membrane, curvature) = (
                [strain[0], strain[1], strain[2]],
                [strain[3], strain[4], strain[5]],
            );
            let mut force = [0.0; 3];
            for s in self.strips.iter().filter(|s| s.from < z) {
                let to = s.to.min(z);
                let (height, middle) = (to - s.from, (to + s.from) / 2.0);
                let mean = std::array::from_fn(|i| height * (membrane[i] + middle * curvature[i]));
                for (sum, v) in force.iter_mut().zip(times(&s.plane, mean)) {
                    *sum += v;
                }
            }
            for s in self.sheets.iter().filter(|s| s.at <= z) {
                let strain = std::array::from_fn(|i| membrane[i] + s.at * curvature[i]);
                for (sum, v) in force.iter_mut().zip(times(&s.membrane, strain)) {
                    *sum += v;
                }
            }
            // The slope of σx and τxy along x, or of τxy and σy along y.
            let [along, across] = if column == 0 {
                [force[0], force[2]]
            } else {
                [force[2], force[1]]
            };
            flow[0][column] = -along;
            flow[1][column] = -across;
        }
        flow
    }

    fn shear_stiffness(&self) -> EResult<[[Real; 2]; 2]> {
        let mut heights: Vec<Real> = self
            .strips
            .iter()
            .flat_map(|s| [s.from, s.to])
            .chain(self.sheets.iter().map(|s| s.at))
            .collect();
        heights.sort_by(Real::total_cmp);
        heights.dedup();
        // A flow this small is rounding: the largest one is about 1.5 over the height.
        let whole = heights
            .last()
            .zip(heights.first())
            .map_or(0.0, |(b, a)| b - a);
        let nothing = 1e-9 / whole;
        let mut flexibility = [[0.0; 2]; 2];
        for pair in heights.windows(2) {
            let (from, height) = (pair[0], pair[1] - pair[0]);
            let middle = from + height / 2.0;
            let mut shear = [[0.0; 2]; 2];
            for s in self
                .strips
                .iter()
                .filter(|s| s.from < middle && middle < s.to)
            {
                for (sum, v) in shear.iter_mut().flatten().zip(s.shear.as_flattened()) {
                    *sum += v;
                }
            }
            for (x, weight) in GAUSS {
                let flow = self.flow(from + x * height);
                let strain = shear_strain(&shear, &flow, nothing)?;
                for i in 0..2 {
                    for j in 0..2 {
                        flexibility[i][j] += weight
                            * height
                            * (flow[0][i] * strain[0][j] + flow[1][i] * strain[1][j]);
                    }
                }
            }
        }
        let mean = (flexibility[0][1] + flexibility[1][0]) / 2.0;
        let [a, d] = [flexibility[0][0], flexibility[1][1]];
        let determinant = a * d - mean * mean;
        if !(a > 0.0 && d > 0.0 && determinant > 0.0) {
            return Err(invalid(
                "Section: it has no transverse shear stiffness; check the shear moduli.",
            ));
        }
        Ok([
            [d / determinant, -mean / determinant],
            [-mean / determinant, a / determinant],
        ])
    }

    /// Free strains for the rise of temperature at each height, K, linear inside each strip.
    pub fn free_strain(&self, temperature: impl Fn(Real) -> Real) -> FreeStrain {
        let mut held = [0.0; 6];
        let mut add = |z: Real, thermal: &[Real; 3], amount: Real| {
            for i in 0..3 {
                held[i] += thermal[i] * amount;
                held[3 + i] += thermal[i] * amount * z;
            }
        };
        for s in &self.strips {
            for (x, weight) in GAUSS {
                let z = s.from + x * (s.to - s.from);
                add(z, &s.thermal, temperature(z) * weight * (s.to - s.from));
            }
        }
        for s in &self.sheets {
            add(s.at, &s.thermal, temperature(s.at));
        }
        FreeStrain::of(self.strains(held))
    }

    /// `[εx, εy, γxy, κx, κy, κxy]` for forces and moments.
    pub fn strains(&self, forces: [Real; 6]) -> [Real; 6] {
        self.flexibility
            .map(|row| row.iter().zip(&forces).map(|(a, b)| a * b).sum())
    }
}

/// Shear strains for the two columns of a flow. A direction where nothing resists shear takes
/// none, and it is an error if the flow has some there.
fn shear_strain(
    shear: &[[Real; 2]; 2],
    flow: &[[Real; 2]; 2],
    nothing: Real,
) -> EResult<[[Real; 2]; 2]> {
    let [[a, b], [c, d]] = *shear;
    if a > 0.0 && d > 0.0 {
        let determinant = a * d - b * c;
        return Ok([
            std::array::from_fn(|k| (d * flow[0][k] - b * flow[1][k]) / determinant),
            std::array::from_fn(|k| (a * flow[1][k] - c * flow[0][k]) / determinant),
        ]);
    }
    let mut out = [[0.0; 2]; 2];
    for (i, modulus) in [a, d].into_iter().enumerate() {
        for k in 0..2 {
            if modulus > 0.0 {
                out[i][k] = flow[i][k] / modulus;
            } else if flow[i][k].abs() > nothing {
                return Err(invalid(
                    "Section: something that bends is joined to the rest through a height \
                     without shear stiffness.",
                ));
            }
        }
    }
    Ok(out)
}

/// A symmetric arrangement leaves a coupling of rounding size: it is zero.
fn without_rounding(mut coupling: Plane, membrane: &Plane, bending: &Plane) -> Plane {
    let size = |m: &Plane| {
        m.as_flattened()
            .iter()
            .fold(0.0, |a: Real, v| a.max(v.abs()))
    };
    let limit = 1e-14 * math::sqrt(size(membrane) * size(bending));
    if size(&coupling) <= limit {
        coupling = [[0.0; 3]; 3];
    }
    coupling
}
