//! Second variation N ∫ v′² dx; original derivation with Hermite shapes.
use crate::{
    finite,
    geometry::{multiply, Geometry},
    loads::Loads,
    release,
    span::{axial_on_deflection, LocalLoad},
    stiffness, EulerFrame2D, Matrix,
};
use engine_contracts::{ElementOutput, GeometricOutput, MemberLoad, StationResult};
use engine_core::{EResult, Real};

const BENDING: [usize; 4] = [1, 2, 4, 5];

/// Axial force of the reference state: N(0) and the span loads that make it vary.
pub(crate) struct Reference {
    n: Real,
    phi: Real,
    loads: Vec<LocalLoad>,
}

impl Reference {
    pub fn new(
        beam: &EulerFrame2D,
        g: &Geometry,
        u: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Self> {
        let phi = beam.shear_ratio(g.length)?;
        let mut n = stiffness::axial(beam, g, &g.local_vector(u)?)?;
        let mut varying = Vec::new();
        if !loads.is_empty() {
            let loads = Loads::new(g, loads)?;
            // N(0) = −(K u − f)_i: the span loads act on the first section too.
            n = finite(n + loads.vector(g.length, beam)?[0], "N at end i (N)")?;
            varying.push(LocalLoad::along(loads.uniform[0]));
            varying.extend(loads.others);
        }
        Ok(Self {
            n,
            phi,
            loads: varying,
        })
    }

    /// Kg in local axes, with the releases condensed.
    pub fn stiffness(&self, beam: &EulerFrame2D, g: &Geometry) -> EResult<Matrix> {
        let mut kg = local_matrix(g.length, self.n, self.phi)?;
        add_varying(&mut kg, &self.loads, g.length, self.phi)?;
        release::project(&kg, &beam.releases.transform(g.length, self.phi)?)
    }

    /// End actions Kg u and, from their equilibrium, M = −M_i + V_i x + ∫N v′.
    pub fn output(
        &self,
        beam: &EulerFrame2D,
        g: &Geometry,
        u: &[Real; 6],
        stations: &[Real],
    ) -> EResult<GeometricOutput> {
        let ends = multiply(&self.stiffness(beam, g)?, u)?;
        let d = multiply(&beam.releases.transform(g.length, self.phi)?, u)?;
        let d = BENDING.map(|i| d[i]);
        let mut out = Vec::with_capacity(stations.len());
        let mut inclined_axial = Vec::with_capacity(stations.len());
        for &position in stations {
            let [inclined, moment] =
                axial_on_deflection(g.length, self.phi, self.n, &self.loads, d, position)?;
            let m = finite(
                -ends[2] + ends[1] * (position * g.length) + moment,
                "Station Mz of Kg",
            )?;
            out.push(StationResult {
                position,
                forces_local: [0.0, -ends[1], 0.0, 0.0, 0.0, m],
            });
            inclined_axial.push([inclined, 0.0]);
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

fn local_matrix(l: Real, n: Real, phi: Real) -> EResult<Matrix> {
    // Slopes of the deflections with shear ratio Φ; Hermite when Φ = 0.
    let n = n / (1.0 + phi) / (1.0 + phi);
    let a = finite((n / l) / 30.0, "N/(30L)")?;
    let b = finite(n / 30.0, "N/30")?;
    let c = finite(b * l, "NL/30")?;
    let side = 36.0 + 60.0 * phi + 30.0 * phi * phi;
    let near = 4.0 + 5.0 * phi + 2.5 * phi * phi;
    let far = 1.0 + 5.0 * phi + 2.5 * phi * phi;
    let block = [
        [side * a, 3.0 * b, -side * a, 3.0 * b],
        [3.0 * b, near * c, -3.0 * b, -far * c],
        [-side * a, -3.0 * b, side * a, -3.0 * b],
        [3.0 * b, -far * c, -3.0 * b, near * c],
    ];
    let mut m = [[0.0; 6]; 6];
    for (i, &r) in BENDING.iter().enumerate() {
        for (j, &s) in BENDING.iter().enumerate() {
            m[r][s] = finite(block[i][j], "Kg")?;
        }
    }
    Ok(m)
}

/// Adds the part of N(x) that the span loads make vary; `local_matrix` has N(0).
fn add_varying(m: &mut Matrix, loads: &[LocalLoad], l: Real, phi: Real) -> EResult<()> {
    for load in loads {
        let block = load.axial_stiffness(l, phi)?;
        for (i, &r) in BENDING.iter().enumerate() {
            for (j, &s) in BENDING.iter().enumerate() {
                m[r][s] = finite(m[r][s] + block[i][j], "Kg of span loads")?;
            }
        }
    }
    Ok(())
}
