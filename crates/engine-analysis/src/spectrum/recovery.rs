//! Greatest value of every response of the model, combined after recovering each mode.

use super::combination::{Combiner, Coupled, Row};
use super::{invalid, residual, AccidentalTorsion, Excitation, FloorTorsion, SpectrumResults};
use crate::cuts::Cuts;
use crate::finite;
use crate::patterns::{self, multiply, resultant};
use crate::results::{
    station_extremes, CaseResults, MemberRecovery, StationResult, SurfaceRecovery,
};
use crate::static_state::StaticState;
use engine_assembly::LinearSystem;
use engine_core::{EResult, Real};
use engine_linalg::LinAlgBackend;

/// Greatest values for one direction, or for all of them.
///
/// They have no sign and do not act together: the earthquake reaches each of them, positive
/// and negative, at a different instant.
#[derive(Clone, Debug, PartialEq)]
pub struct SpectrumEnvelope {
    /// Nodes, members, surfaces, stories, and strips. The minimum along a member is minus its
    /// maximum. The drift of a line is that of each mode combined, not a difference of
    /// combined displacements.
    pub results: CaseResults,
    /// Force on the ground along each global axis, N.
    pub base_force: [Real; 3],
    /// Forces that act together. The signs of a row can only change all together.
    pub concurrent: Concurrent,
    /// Accidental torsion of each story, already in the other values. Empty in the directions
    /// without it and in the combination.
    pub torsion: Vec<FloorTorsion>,
}

/// Axial force and moments that a section resists together: `[i][j]` is the value of `j` when
/// `i` is greatest, or least where the values say so.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Concurrent {
    /// By member and station, `[N, My, Mz]`.
    pub members: Vec<Vec<Coupled>>,
    /// By story, the whole story and then its groups, at the lower and upper levels:
    /// `[Fz, Mx, My]` in D3 and `[Fy, Mx, Mz]` in D2.
    pub cuts: Vec<Vec<[Coupled; 2]>>,
    /// By strip and station, `[N, My, Mz]`.
    pub strips: Vec<Vec<Coupled>>,
}

impl Concurrent {
    fn matrices(&self) -> impl Iterator<Item = &Coupled> {
        let members = self.members.iter().flatten();
        let cuts = self.cuts.iter().flatten().flatten();
        members.chain(cuts).chain(self.strips.iter().flatten())
    }

    fn matrices_mut(&mut self) -> impl Iterator<Item = &mut Coupled> {
        let members = self.members.iter_mut().flatten();
        let cuts = self.cuts.iter_mut().flatten().flatten();
        members.chain(cuts).chain(self.strips.iter_mut().flatten())
    }

    /// The matrices of a state whose values all act together: every row is the same.
    fn state(results: &CaseResults, axes: [usize; 3]) -> Self {
        let same = |values: &[Real; 6], at: [usize; 3]| [at.map(|k| values[k]); 3];
        let bar = |stations: &[StationResult]| {
            let stations = stations.iter();
            stations.map(|s| same(&s.forces_local, BIAXIAL)).collect()
        };
        Self {
            members: results.members.iter().map(|m| bar(&m.stations)).collect(),
            strips: results.strips.iter().map(|s| bar(&s.stations)).collect(),
            cuts: results
                .stories
                .iter()
                .map(|s| {
                    std::iter::once(&s.forces)
                        .chain(s.groups.iter().map(|(_, forces)| forces))
                        .map(|f| [&f.bottom, &f.top].map(|v| same(v, axes)))
                        .collect()
                })
                .collect(),
        }
    }
}

/// Greatest or least values of a static state together with an earthquake of either sign.
///
/// The values of `results` do not act together; those of a row of `concurrent` do.
#[derive(Clone, Debug, PartialEq)]
pub struct SeismicExtreme {
    /// Nodes, members, surfaces, stories, and strips, with their sign.
    pub results: CaseResults,
    /// Force on the ground along each global axis, N.
    pub base_force: [Real; 3],
    /// Row `i` holds the forces that act when the `i`-th one has the value in `results`.
    pub concurrent: Concurrent,
}

impl SpectrumEnvelope {
    /// The state plus and minus `factor` times these values: the greatest and the least of
    /// each response, in that order.
    ///
    /// The envelope was recovered at the sections of the state, with
    /// [`StaticState::at_sections`].
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for a negative factor or a state with other entities or sections;
    /// ENG-E-0008 for nonfinite values.
    pub fn with_static(
        &self,
        state: &StaticState,
        factor: Real,
        cuts: &Cuts,
    ) -> EResult<[SeismicExtreme; 2]> {
        finite(&[factor])?;
        if factor < 0.0 {
            return Err(invalid("The factor of the earthquake is not negative."));
        }
        if !matches(&self.results, &state.results) {
            return Err(invalid(
                "The static state has other entities or sections than the envelope.",
            ));
        }
        let read = |case: &CaseResults| {
            let mut values = Vec::new();
            patterns::responses(&mut case.clone(), |value| values.push(*value));
            values
        };
        let (constant, peaks) = (read(&state.results), read(&self.results));
        let together = Concurrent::state(&state.results, cut_axes(cuts));
        let side = |name: &str, sign: Real| -> EResult<SeismicExtreme> {
            let values = constant.iter().zip(&peaks);
            let values = values.map(|(c, p)| c + sign * factor * p);
            let mut results = patterns::fill(&state.results, name, values)?;
            for member in &mut results.members {
                member.extremes = station_extremes(&member.stations)?;
            }
            let mut concurrent = together.clone();
            for (sum, part) in concurrent.matrices_mut().zip(self.concurrent.matrices()) {
                for (sum, part) in sum.iter_mut().flatten().zip(part.iter().flatten()) {
                    *sum += sign * factor * part;
                }
                sum.iter().try_for_each(|row| finite(row))?;
            }
            let base = |i: usize| state.base[i] + sign * factor * self.base_force[i];
            Ok(SeismicExtreme {
                results,
                base_force: [base(0), base(1), base(2)],
                concurrent,
            })
        };
        Ok([side("maximum", 1.0)?, side("minimum", -1.0)?])
    }
}

/// Whether both cases have the same entities, sections, and points, in the same order.
fn matches(a: &CaseResults, b: &CaseResults) -> bool {
    let nodes = |c: &CaseResults| c.nodes.iter().map(|n| n.id).collect::<Vec<_>>();
    let members = |c: &CaseResults| {
        let member = |m: &crate::results::MemberResult| {
            let sections: Vec<_> = m.stations.iter().map(|s| s.position).collect();
            (m.id, m.end_forces_local.len(), sections)
        };
        c.members.iter().map(member).collect::<Vec<_>>()
    };
    let surfaces = |c: &CaseResults| {
        let surfaces = c.surfaces.iter().map(|s| (s.id, s.points.len()));
        surfaces.collect::<Vec<_>>()
    };
    nodes(a) == nodes(b)
        && members(a) == members(b)
        && surfaces(a) == surfaces(b)
        && a.stories.len() == b.stories.len()
        && a.stories.iter().zip(&b.stories).all(|(a, b)| a.matches(b))
        && a.strips.len() == b.strips.len()
        && a.strips.iter().zip(&b.strips).all(|(a, b)| a.matches(b))
        && a.beds.len() == b.beds.len()
        && a.beds.iter().zip(&b.beds).all(|(a, b)| a.matches(b))
}

/// Components of a station that a section resists together.
const BIAXIAL: [usize; 3] = [0, 4, 5];

/// Components of a cut that a wall resists together: along the height and both moments.
fn cut_axes(cuts: &Cuts) -> [usize; 3] {
    if cuts.stories.spatial() {
        [2, 3, 4]
    } else {
        [1, 3, 5]
    }
}

/// What [`SpectrumResults::recover`] gives.
#[derive(Clone, Debug, PartialEq)]
pub struct Recovered {
    /// One per direction, without its factor, and last the combination of all of them.
    pub envelopes: Vec<SpectrumEnvelope>,
    /// How the responses to the patterns add up.
    pub combination: Combination,
    /// With zeros.
    shape: CaseResults,
    /// One column per pattern, in the order of `patterns::responses`.
    rows: Vec<Real>,
}

impl Recovered {
    /// The responses of the model to each pattern whose values [`Combination`] takes, with their
    /// signs: the unit modes, the mass outside them, and the accidental torsion.
    ///
    /// # Errors
    ///
    /// ENG-E-0008 for nonfinite values.
    pub fn patterns(&self) -> impl Iterator<Item = EResult<CaseResults>> + '_ {
        let columns = self.combination.columns;
        (0..columns).map(move |column| {
            let own = self.rows.iter().skip(column).step_by(columns);
            patterns::fill(&self.shape, "", own.copied())
        })
    }
}

/// The modal and directional combination of a spectrum, for any linear function of the responses
/// of the model, from its value for each of [`Recovered::patterns`].
#[derive(Clone, Debug, PartialEq)]
pub struct Combination {
    combiner: Combiner,
    sources: Vec<Excitation>,
    modes: usize,
    /// Patterns before those of the torsion of each direction.
    dynamic: usize,
    columns: usize,
}

impl Combination {
    /// The rows of the combination of a response, from its values for the unit patterns.
    fn rows(&self, values: &[Real]) -> Vec<Row> {
        let (modes, residuals) = values[..self.dynamic].split_at(self.modes);
        let row = |source: &Excitation| {
            source.row(modes, residuals.get(source.axis).copied().unwrap_or(0.0))
        };
        self.sources.iter().map(row).collect()
    }

    /// Greatest value for each direction, without its factor, and for all of them.
    fn combine(&self, values: &[Real]) -> EResult<Vec<Real>> {
        let mut combined = self.combiner.combine(&self.rows(values))?;
        if self.dynamic < self.columns {
            self.combiner
                .add_static(&mut combined, &values[self.dynamic..])?;
        }
        Ok(combined)
    }

    /// One matrix per direction and for all of them, from the values of three responses.
    fn coupled(&self, values: [&[Real]; 3]) -> EResult<Vec<Coupled>> {
        let mut matrices = self.combiner.concurrent(&values.map(|v| self.rows(v)))?;
        if self.dynamic < self.columns {
            let statics: Vec<_> = (self.dynamic..self.columns)
                .map(|column| values.map(|v| v[column]))
                .collect();
            self.combiner.add_static_concurrent(&mut matrices, &statics);
        }
        Ok(matrices)
    }

    /// Greatest value of a response in all the directions together. The earthquake reaches it with
    /// both signs.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 without a value for each pattern, and ENG-E-0008 for nonfinite values.
    pub fn greatest(&self, values: &[Real]) -> EResult<Real> {
        self.check(values)?;
        Ok(self.combine(values)?.last().copied().unwrap_or(0.0))
    }

    /// Three responses when the first one has its greatest value.
    ///
    /// # Errors
    ///
    /// Those of [`Self::greatest`].
    pub fn together(&self, values: [&[Real]; 3]) -> EResult<[Real; 3]> {
        values.into_iter().try_for_each(|v| self.check(v))?;
        let found = self.coupled(values)?;
        Ok(found.last().map_or([0.0; 3], |matrix| matrix[0]))
    }

    fn check(&self, values: &[Real]) -> EResult<()> {
        if values.len() != self.columns {
            return Err(invalid("A response needs a value for each pattern."));
        }
        Ok(())
    }
}

impl SpectrumResults {
    /// Recovers every mode and combines each value.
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
        cuts: &Cuts,
        torsions: &[AccidentalTorsion],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Recovered> {
        residual::reject_imposed(system)?;
        let mass = system.global_mass(self.options.mass_kind);
        let forces = self.modal.modes.iter();
        let forces = forces
            .map(|mode| multiply(mass, &mode.global_shape))
            .collect::<EResult<_>>()?;
        // Solved again: the forces of a mode balance its shape only as far as it converged.
        let factor = system.factorize_free()?;
        let modes = residual::solve(system, factor.as_ref(), forces, check)?;
        let torsions = self.torsions(
            system,
            factor.as_ref(),
            &modes,
            torsions,
            &cuts.stories,
            check,
        )?;
        drop(factor);
        let turned = torsions.iter().flat_map(|t| &t.patterns);
        let all = Vec::from_iter(modes.iter().chain(&self.residuals).chain(turned));
        // The columns after these are the torsion of each direction.
        let combination = Combination {
            combiner: self.combiner.clone(),
            sources: self.sources.clone(),
            modes: modes.len(),
            dynamic: modes.len() + self.residuals.len(),
            columns: all.len(),
        };
        let (shape, rows) = patterns::recover(
            system,
            all.iter().map(|p| (&p.free[..], &p.force[..])),
            members,
            surfaces,
            cuts,
            check,
        )?;
        let bases = all
            .iter()
            .map(|p| resultant(system, &p.force))
            .collect::<EResult<Vec<_>>>()?;
        let mut values = Vec::with_capacity(rows.len() / combination.columns);
        for (i, row) in rows.chunks_exact(combination.columns).enumerate() {
            if i % 32 == 0 {
                check()?;
            }
            values.push(combination.combine(row)?);
        }
        let mut base = Vec::with_capacity(3);
        for axis in 0..3 {
            // The torsion has no resultant.
            let row: Vec<_> = bases.iter().map(|b| b[axis]).collect();
            base.push(self.combiner.combine(&combination.rows(&row))?);
        }
        let mut concurrent = self.concurrent(&shape, &rows, &combination, cut_axes(cuts), check)?;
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
                concurrent: std::mem::take(&mut concurrent[d]),
                torsion: torsions
                    .as_ref()
                    .and_then(|t| t.floors.get(d).cloned())
                    .unwrap_or_default(),
            });
        }
        Ok(Recovered {
            envelopes,
            combination,
            shape,
            rows,
        })
    }

    /// The matrices of each direction and, last, of the combination.
    fn concurrent(
        &self,
        shape: &CaseResults,
        rows: &[Real],
        combination: &Combination,
        axes: [usize; 3],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Vec<Concurrent>> {
        // One matrix per direction and combination, from the rows of three responses.
        let coupled = |rows_of: [usize; 3]| -> EResult<Vec<Coupled>> {
            let columns = combination.columns;
            combination.coupled(rows_of.map(|i| &rows[i * columns..][..columns]))
        };
        let mut result = vec![Concurrent::default(); self.directions.len() + 1];
        // The order of `patterns::responses`: nodes with 12 values, then members.
        let mut first = 12 * shape.nodes.len();
        for member in &shape.members {
            check()?;
            first += member.end_forces_local.len();
            result.iter_mut().for_each(|r| r.members.push(Vec::new()));
            for _ in &member.stations {
                let found = coupled(BIAXIAL.map(|k| first + k))?;
                for (result, matrix) in result.iter_mut().zip(found) {
                    result
                        .members
                        .last_mut()
                        .into_iter()
                        .for_each(|m| m.push(matrix));
                }
                first += 6;
            }
        }
        let points = shape.surfaces.iter().flat_map(|s| &s.points);
        first += points.map(|p| p.resultants.len()).sum::<usize>();
        for story in &shape.stories {
            check()?;
            first += story.drifts.iter().map(|d| d.ratio.len()).sum::<usize>();
            result.iter_mut().for_each(|r| r.cuts.push(Vec::new()));
            for _ in 0..=story.groups.len() {
                let bottom = coupled(axes.map(|k| first + k))?;
                let top = coupled(axes.map(|k| first + 6 + k))?;
                for (result, cut) in result.iter_mut().zip(bottom.into_iter().zip(top)) {
                    let cut = [cut.0, cut.1];
                    result.cuts.last_mut().into_iter().for_each(|c| c.push(cut));
                }
                first += 12;
            }
        }
        for strip in &shape.strips {
            check()?;
            result.iter_mut().for_each(|r| r.strips.push(Vec::new()));
            for _ in &strip.stations {
                let found = coupled(BIAXIAL.map(|k| first + k))?;
                for (result, matrix) in result.iter_mut().zip(found) {
                    result
                        .strips
                        .last_mut()
                        .into_iter()
                        .for_each(|s| s.push(matrix));
                }
                first += 6;
            }
        }
        Ok(result)
    }
}
