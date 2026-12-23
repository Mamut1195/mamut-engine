//! Greatest value of every response of the model, combined after recovering each mode.

use super::combination::{Coupled, Row};
use super::{residual, AccidentalTorsion, Excitation, FloorTorsion, SpectrumResults};
use crate::patterns::{self, multiply, resultant};
use crate::results::{station_extremes, CaseResults, MemberRecovery, SurfaceRecovery};
use crate::stories::Stories;
use engine_assembly::LinearSystem;
use engine_core::{EResult, Real};
use engine_linalg::LinAlgBackend;

/// Greatest values for one direction, or for all of them.
///
/// They have no sign and do not act together: the earthquake reaches each of them, positive
/// and negative, at a different instant.
#[derive(Clone, Debug, PartialEq)]
pub struct SpectrumEnvelope {
    /// Nodes, members, surfaces, and stories. The minimum along a member is minus its
    /// maximum. The drift of a line is that of each mode combined, not a difference of
    /// combined displacements.
    pub results: CaseResults,
    /// Force on the ground along each global axis, N.
    pub base_force: [Real; 3],
    /// For each member and station, `[i][j]` is the value of `j` when `i` is greatest, with
    /// `[N, My, Mz]` in both. The signs of a row can only change all together.
    pub concurrent: Vec<Vec<[[Real; 3]; 3]>>,
    /// Accidental torsion of each story, already in the other values. Empty in the directions
    /// without it and in the combination.
    pub torsion: Vec<FloorTorsion>,
}

/// Components of a station that a section resists together.
const BIAXIAL: [usize; 3] = [0, 4, 5];

impl SpectrumResults {
    /// Recovers every mode and combines each value: one envelope per direction, without its
    /// factor, and last the combination of all of them.
    ///
    /// `members` and `surfaces` have no loads and are all the elements of the system.
    /// `torsions` is empty or has the accidental torsion of each direction, which needs
    /// stories. [`super::SpectrumResponse`] does not have it: its resultant is null.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 with imposed displacements or an accidental torsion without stories in D3,
    /// horizontal directions, or valid options; otherwise those of the static solution and of
    /// [`CaseResults::recover`].
    pub fn recover<B: LinAlgBackend>(
        &self,
        system: &mut LinearSystem<B>,
        members: &[MemberRecovery<'_>],
        surfaces: &[SurfaceRecovery<'_>],
        stories: &Stories,
        torsions: &[AccidentalTorsion],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Vec<SpectrumEnvelope>> {
        residual::reject_imposed(system)?;
        let mass = system.global_mass(self.options.mass_kind);
        let forces = self.modal.modes.iter();
        let forces = forces
            .map(|mode| multiply(mass, &mode.global_shape))
            .collect::<EResult<_>>()?;
        // Solved again: the forces of a mode balance its shape only as far as it converged.
        let factor = system.factorize_free()?;
        let modes = residual::solve(system, factor.as_ref(), forces, check)?;
        let torsions = self.torsions(system, factor.as_ref(), &modes, torsions, stories, check)?;
        drop(factor);
        let turned = torsions.iter().flat_map(|t| &t.patterns);
        let all = Vec::from_iter(modes.iter().chain(&self.residuals).chain(turned));
        // The columns after these are the torsion of each direction.
        let dynamic = modes.len() + self.residuals.len();
        let (shape, rows) = patterns::recover(
            system,
            all.iter().map(|p| (&p.free[..], &p.force[..])),
            members,
            surfaces,
            stories,
            check,
        )?;
        let columns = all.len();
        let bases = all
            .iter()
            .map(|p| resultant(system, &p.force))
            .collect::<EResult<Vec<_>>>()?;
        let mut values = Vec::with_capacity(rows.len() / columns);
        for (i, row) in rows.chunks_exact(columns).enumerate() {
            if i % 32 == 0 {
                check()?;
            }
            let mut combined = self.combiner.combine(&self.rows(&row[..dynamic]))?;
            if torsions.is_some() {
                self.combiner.add_static(&mut combined, &row[dynamic..])?;
            }
            values.push(combined);
        }
        let mut base = Vec::with_capacity(3);
        for axis in 0..3 {
            // The torsion has no resultant.
            let row: Vec<_> = bases[..dynamic].iter().map(|b| b[axis]).collect();
            base.push(self.combiner.combine(&self.rows(&row))?);
        }
        let concurrent = self.concurrent(&shape, &rows, (dynamic, columns), check)?;
        let mut envelopes = Vec::with_capacity(self.directions.len() + 1);
        for d in 0..=self.directions.len() {
            let mut results = patterns::fill(&shape, "", values.iter().map(|v| v[d]))?;
            for member in &mut results.members {
                member.extremes = station_extremes(&member.stations)?;
                for extremes in &mut member.extremes {
                    extremes.min = extremes.max;
                    extremes.min.value = -extremes.max.value;
                }
            }
            envelopes.push(SpectrumEnvelope {
                results,
                base_force: [base[0][d], base[1][d], base[2][d]],
                concurrent: concurrent
                    .iter()
                    .map(|stations| stations.iter().map(|s| s[d]).collect())
                    .collect(),
                torsion: torsions
                    .as_ref()
                    .and_then(|t| t.floors.get(d).cloned())
                    .unwrap_or_default(),
            });
        }
        Ok(envelopes)
    }

    /// The rows of the combination of a response, from its values for the unit patterns.
    fn rows(&self, values: &[Real]) -> Vec<Row> {
        let (modes, residuals) = values.split_at(self.modal.modes.len());
        let row = |source: &Excitation| {
            source.row(modes, residuals.get(source.axis).copied().unwrap_or(0.0))
        };
        self.sources.iter().map(row).collect()
    }

    /// By member and station, the matrices of each direction and of the combination.
    fn concurrent(
        &self,
        shape: &CaseResults,
        rows: &[Real],
        (dynamic, columns): (usize, usize),
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Vec<Vec<Vec<Coupled>>>> {
        // The order of `patterns::responses`: nodes with 12 values, then members.
        let mut first = 12 * shape.nodes.len();
        let mut result = Vec::with_capacity(shape.members.len());
        for member in &shape.members {
            check()?;
            first += member.end_forces_local.len();
            let mut stations = Vec::with_capacity(member.stations.len());
            for _ in &member.stations {
                let row = |k: usize| &rows[(first + k) * columns..][..columns];
                let response = |k: usize| self.rows(&row(k)[..dynamic]);
                let mut matrices = self.combiner.concurrent(&BIAXIAL.map(response))?;
                if dynamic < columns {
                    let statics: Vec<_> = (dynamic..columns)
                        .map(|column| BIAXIAL.map(|k| row(k)[column]))
                        .collect();
                    self.combiner.add_static_concurrent(&mut matrices, &statics);
                }
                stations.push(matrices);
                first += 6;
            }
            result.push(stations);
        }
        Ok(result)
    }
}
