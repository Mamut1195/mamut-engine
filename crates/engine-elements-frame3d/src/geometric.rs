//! N∫(v′²+w′²)dx, second variation of transverse elongation.
use crate::{
    finite,
    geometry::{multiply, Geometry},
    lateral,
    loads::Loads,
    release,
    stiffness::{self, block},
    EulerFrame3D, Matrix, PLANES,
};
use engine_contracts::{ElementOutput, GeometricOutput, MemberLoad, StationResult};
use engine_core::{EResult, Real};
use engine_elements_frame::span::{axial_on_deflection, LocalLoad};

/// Axial force of the reference state: N(0) and the span loads that make it vary.
pub(crate) struct Reference {
    n: Real,
    phi: [Real; 2],
    loads: Vec<LocalLoad>,
}

impl Reference {
    pub fn new(
        beam: &EulerFrame3D,
        g: &Geometry,
        u: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Self> {
        let phi = beam.shear_ratios(g.length)?;
        let mut n = stiffness::axial(beam, g, &g.local_vector(u)?)?;
        let mut varying = Vec::new();
        if !loads.is_empty() {
            let loads = Loads::new(g, loads)?;
            // N(0) = −(K u − f)_i: the span loads act on the first section too.
            let f = loads.vector(g.length, beam.rigidity(), phi)?;
            n = finite(n + f[0], "N at end i (N)")?;
            varying.push(LocalLoad::along(loads.uniform[0]));
            varying.extend(loads.others);
        }
        Ok(Self {
            n,
            phi,
            loads: varying,
        })
    }

    /// Pieces x/L in which N(x) does not change its expression.
    pub fn pieces(&self) -> Vec<[Real; 2]> {
        lateral::pieces(&self.loads)
    }

    /// N at x/L.
    pub fn axial(&self, l: Real, r: Real) -> EResult<Real> {
        let mut n = self.n;
        for load in &self.loads {
            n += load.before(l, r)?[0];
        }
        finite(n, "Axial force (N)")
    }

    /// Kg in local axes, with the releases condensed.
    pub fn stiffness(&self, beam: &EulerFrame3D, g: &Geometry) -> EResult<Matrix> {
        let mut kg = local_matrix(g.length, self.n, self.phi)?;
        add_varying(&mut kg, &self.loads, g.length, self.phi)?;
        release::project(&kg, &beam.releases.transform(g.length, self.phi)?)
    }

    /// End actions Kg u and, from their equilibrium, the moments of N on the deflections:
    /// Mz = −Mz_i + Vy_i x + ∫N v′ and My = −My_i − Vz_i x − ∫N w′.
    pub fn output(
        &self,
        beam: &EulerFrame3D,
        g: &Geometry,
        u: &[Real; 12],
        stations: &[Real],
    ) -> EResult<GeometricOutput> {
        let ends = multiply(&self.stiffness(beam, g)?, u)?;
        let d = multiply(&beam.releases.transform(g.length, self.phi)?, u)?;
        let mut out = Vec::with_capacity(stations.len());
        let mut inclined_axial = Vec::with_capacity(stations.len());
        for &position in stations {
            let x = position * g.length;
            let mut inclined = [0.0; 2];
            let mut moment = [0.0; 2];
            for (plane, ((ids, sign), phi)) in PLANES.into_iter().zip(self.phi).enumerate() {
                let d = [d[ids[0]], sign * d[ids[1]], d[ids[2]], sign * d[ids[3]]];
                let [slope, integral] =
                    axial_on_deflection(g.length, phi, self.n, &self.loads, d, position)?;
                inclined[plane] = slope;
                moment[plane] = finite(
                    -ends[ids[1]] + sign * (ends[ids[0]] * x + integral),
                    "Station moment of Kg",
                )?;
            }
            out.push(StationResult {
                position,
                forces_local: [0.0, -ends[1], -ends[2], 0.0, moment[1], moment[0]],
            });
            inclined_axial.push(inclined);
        }
        Ok(GeometricOutput {
            added: ElementOutput {
                end_forces_local: ends.to_vec(),
                stations: out,
            },
            inclined_axial,
        })
    }
}

fn local_matrix(l: Real, n: Real, phi: [Real; 2]) -> EResult<Matrix> {
    let mut m = [[0.0; 12]; 12];
    for ((ids, sign), phi) in PLANES.into_iter().zip(phi) {
        // Slopes of the deflections with shear ratio Φ; Hermite when Φ = 0.
        let n = n / (1.0 + phi) / (1.0 + phi);
        let a = finite((n / l) / 30.0, "N/(30L)")?;
        let b = finite(n / 30.0, "N/30")?;
        let c = finite(b * l, "NL/30")?;
        let side = 36.0 + 60.0 * phi + 30.0 * phi * phi;
        let near = 4.0 + 5.0 * phi + 2.5 * phi * phi;
        let far = 1.0 + 5.0 * phi + 2.5 * phi * phi;
        let bending = [
            [side * a, 3.0 * b, -side * a, 3.0 * b],
            [3.0 * b, near * c, -3.0 * b, -far * c],
            [-side * a, -3.0 * b, side * a, -3.0 * b],
            [3.0 * b, -far * c, -3.0 * b, near * c],
        ];
        block(&mut m, ids, sign, bending)?;
    }
    Ok(m)
}

/// Adds the part of N(x) that the span loads make vary; `local_matrix` has N(0).
fn add_varying(m: &mut Matrix, loads: &[LocalLoad], l: Real, phi: [Real; 2]) -> EResult<()> {
    for ((ids, sign), phi) in PLANES.into_iter().zip(phi) {
        let signs = [1.0, sign, 1.0, sign];
        for load in loads {
            let bending = load.axial_stiffness(l, phi)?;
            for (i, &r) in ids.iter().enumerate() {
                for (j, &s) in ids.iter().enumerate() {
                    let value = signs[i] * signs[j] * bending[i][j];
                    m[r][s] = finite(m[r][s] + value, "Kg of span loads")?;
                }
            }
        }
    }
    Ok(())
}
