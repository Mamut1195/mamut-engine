//! Responses that are a sum of static ones, each with a coefficient per step.
//!
//! The steps are instants of a history, or positions of a moving load. `Responses` holds
//! the value of every static pattern in every response of the model, and [`Superposition`]
//! adds the coefficients.

use crate::cuts::Cuts;
use crate::finite;
use crate::patterns::{self, responses, resultant};
use crate::results::{station_extremes, CaseResults, MemberRecovery, SurfaceRecovery};
use crate::static_state::StaticState;
use engine_assembly::LinearSystem;
use engine_core::{EResult, EngineError, EntityRef, MemberId, NodeId, Real};
use engine_linalg::LinAlgBackend;
use std::sync::Arc;

// Steps of a block: short against the periods that matter, so that its range is narrow.
const BLOCK: usize = 32;

fn invalid(message: &str) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Superposition: {message}"))
}

/// Response of the whole model to a static load that acts on its members too.
pub(crate) struct LoadedPattern<'a> {
    pub results: &'a CaseResults,
    /// Force on the ground, global `[X, Y, Z]`.
    pub base: [Real; 3],
}

impl<'a> LoadedPattern<'a> {
    pub fn of(state: &'a StaticState) -> Self {
        Self {
            results: &state.results,
            base: state.base,
        }
    }
}

/// Elements and cuts of the model where the responses are read.
///
/// `members` and `surfaces` are all the elements of the system, without loads: those of a
/// load case come with its [`StaticState`].
#[derive(Clone, Copy)]
pub struct ModelParts<'a> {
    /// Every member.
    pub members: &'a [MemberRecovery<'a>],
    /// Every wall and slab element.
    pub surfaces: &'a [SurfaceRecovery<'a>],
    /// Stories and strips.
    pub cuts: &'a Cuts,
}

/// Value of every response for each unit pattern, plus a constant state.
#[derive(Clone, Debug)]
pub(crate) struct Responses {
    /// Its values are those of the constant state.
    shape: CaseResults,
    /// One row per response, in the order of [`patterns::responses`].
    rows: Vec<Real>,
    columns: usize,
    constant: Vec<Real>,
    /// Force on the ground of each pattern.
    resultants: Vec<[Real; 3]>,
    base: [Real; 3],
}

impl Responses {
    /// Columns: first the `elastic` patterns, as free displacements and global force, and
    /// then the `loaded` ones. The members are read at the sections of those states.
    pub fn recover<'a, B: LinAlgBackend>(
        system: &LinearSystem<B>,
        elastic: impl ExactSizeIterator<Item = (&'a [Real], &'a [Real])> + Clone,
        loaded: &[LoadedPattern<'_>],
        state: Option<&LoadedPattern<'_>>,
        model: ModelParts<'_>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Self> {
        let columns = elastic.len() + loaded.len();
        let read = |case: &CaseResults| {
            let mut values = Vec::new();
            responses(&mut case.clone(), |value| values.push(*value));
            values
        };
        let mut found = None;
        if elastic.len() > 0 {
            let (members, surfaces, cuts) = (model.members, model.surfaces, model.cuts);
            let forces = elastic.clone();
            found = Some(patterns::recover(
                system, forces, members, surfaces, cuts, check,
            )?);
        }
        let mut resultants = elastic
            .clone()
            .map(|(_, force)| resultant(system, force))
            .collect::<EResult<Vec<_>>>()?;
        resultants.extend(loaded.iter().map(|l| l.base));
        let mut shape = match (state, &found, loaded.first()) {
            (Some(state), _, _) => state.results.clone(),
            (_, Some((shape, _)), _) => shape.clone(),
            (_, _, Some(first)) => first.results.clone(),
            _ => return Err(invalid("there are no responses.")),
        };
        if state.is_none() {
            responses(&mut shape, |value| *value = 0.0);
        }
        let constant = read(&shape);
        let mut rows = found.map(|(_, rows)| rows).unwrap_or_default();
        if rows.len() != constant.len() * elastic.len() {
            return Err(invalid("the static state belongs to another model."));
        }
        if !loaded.is_empty() {
            let mut wider = vec![0.0; constant.len() * columns];
            let old = elastic.len();
            if old > 0 {
                let targets = wider.chunks_exact_mut(columns);
                for (target, source) in targets.zip(rows.chunks_exact(old)) {
                    target[..old].copy_from_slice(source);
                }
            }
            for (column, pattern) in loaded.iter().enumerate() {
                check()?;
                let values = read(pattern.results);
                if values.len() != constant.len() {
                    return Err(invalid(
                        "the static states have other sections; solve all of them together.",
                    ));
                }
                let slots = wider.iter_mut().skip(old + column).step_by(columns);
                for (slot, value) in slots.zip(values) {
                    *slot = value;
                }
            }
            rows = wider;
        }
        Ok(Self {
            shape,
            rows,
            columns,
            constant,
            resultants,
            base: state.map_or([0.0; 3], |s| s.base),
        })
    }

    /// Number of patterns.
    pub fn columns(&self) -> usize {
        self.columns
    }

    /// Every response: its value for each pattern, and the constant one.
    pub fn rows(&self) -> impl Iterator<Item = (&[Real], Real)> {
        let rows = self.rows.chunks_exact(self.columns.max(1));
        rows.zip(self.constant.iter().copied())
    }

    /// A result for every response from its values for each pattern, where `zero` is the one
    /// of a response without any. Many forces are zero, or the same as in the previous
    /// section of the member, and are not computed again.
    pub fn each<T: Copy>(
        &self,
        zero: T,
        mut result: impl FnMut(&[Real]) -> T,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Vec<T>> {
        let mut found = Vec::with_capacity(self.constant.len());
        for (i, (row, _)) in self.rows().enumerate() {
            if i % 32 == 0 {
                check()?;
            }
            found.push(if row.iter().all(|v| *v == 0.0) {
                zero
            } else if i >= 6 && row == self.row(i - 6).0 {
                found[i - 6]
            } else {
                result(row)
            });
        }
        Ok(found)
    }

    pub fn row(&self, index: usize) -> (&[Real], Real) {
        let row = &self.rows[index * self.columns..][..self.columns];
        (row, self.constant[index])
    }

    /// Force on the ground of each pattern along one axis, and the constant one.
    pub fn base(&self, axis: usize) -> (Vec<Real>, Real) {
        let values = self.resultants.iter().map(|r| r[axis]).collect();
        (values, self.base[axis])
    }

    /// The model with these values, and the extremes of its members.
    pub fn case(&self, name: &str, values: impl IntoIterator<Item = Real>) -> EResult<CaseResults> {
        let mut case = patterns::fill(&self.shape, name, values)?;
        for member in &mut case.members {
            member.extremes = station_extremes(&member.stations)?;
        }
        Ok(case)
    }

    /// First of the six displacements of a node; its six reactions follow them.
    pub fn node(&self, node: NodeId) -> EResult<usize> {
        // Each node has 6 displacements and 6 reactions, before anything else.
        let index = self.shape.nodes.iter().position(|n| n.id == node);
        Ok(12 * index.ok_or_else(|| missing(EntityRef::Node(node)))?)
    }

    /// Where the end actions of a member start, and how many there are. The six values of
    /// each station follow them.
    pub fn member(&self, member: MemberId) -> EResult<(usize, usize)> {
        let mut first = 12 * self.shape.nodes.len();
        for m in &self.shape.members {
            let count = m.end_forces_local.len();
            if m.id == member {
                return Ok((first, count));
            }
            first += count + 6 * m.stations.len();
        }
        Err(missing(EntityRef::Member(member)))
    }

    /// Where the six values of the station nearest to `position` start.
    pub fn station(&self, member: MemberId, position: Real) -> EResult<usize> {
        finite(&[position])?;
        let (first, count) = self.member(member)?;
        let stations = self.shape.members.iter().find(|m| m.id == member);
        let stations = stations.map_or(&[][..], |m| &m.stations);
        let distance = |i: usize| (stations[i].position - position).abs();
        let nearest = (0..stations.len()).min_by(|&a, &b| distance(a).total_cmp(&distance(b)));
        let nearest = nearest.ok_or_else(|| missing(EntityRef::Member(member)))?;
        Ok(first + count + 6 * nearest)
    }
}

/// Adds `Σ_j values[j] series[j][t]` over a block of steps.
pub(crate) fn accumulate(sum: &mut [Real], first: usize, values: &[Real], series: &[&[Real]]) {
    // Four series per pass touch the sum once; the order of the additions is the same.
    for (v, group) in values.chunks_exact(4).zip(series.chunks_exact(4)) {
        let [p, q, r, s] = [0, 1, 2, 3].map(|j| &group[j][first..first + sum.len()]);
        for (i, sum) in sum.iter_mut().enumerate() {
            *sum = *sum + v[0] * p[i] + v[1] * q[i] + v[2] * r[i] + v[3] * s[i];
        }
    }
    let done = values.len() - values.len() % 4;
    for (value, series) in values[done..].iter().zip(&series[done..]) {
        for (sum, c) in sum.iter_mut().zip(&series[first..]) {
            *sum += value * c;
        }
    }
}

/// Coefficients in time with their range in each block of steps.
///
/// The ranges bound a response in a block without computing it: most blocks cannot hold
/// its extremes.
struct Search<'a> {
    series: Vec<&'a [Real]>,
    /// Greatest and least coefficient of each block, by series.
    ranges: Vec<[Vec<Real>; 2]>,
    /// Greatest magnitude of each series.
    peaks: Vec<Real>,
    bounds: [Vec<Real>; 2],
}

impl<'a> Search<'a> {
    fn new(series: Vec<&'a [Real]>) -> Self {
        let peaks = series
            .iter()
            .map(|values| greatest(values).abs().max(least(values).abs()))
            .collect();
        let ranges = series
            .iter()
            .map(|values| {
                let blocks = values.chunks(BLOCK);
                [
                    blocks.clone().map(greatest).collect(),
                    blocks.map(least).collect(),
                ]
            })
            .collect();
        Self {
            series,
            ranges,
            peaks,
            bounds: [vec![], vec![]],
        }
    }

    /// Greatest and least value of `Σ_j row[j] series[j][t]`.
    fn extremes(&mut self, row: &[Real]) -> [Real; 2] {
        let steps = self.series.first().map_or(0, |s| s.len());
        let blocks = steps.div_ceil(BLOCK);
        let [upper, lower] = &mut self.bounds;
        for bound in [&mut *upper, &mut *lower] {
            bound.clear();
            bound.resize(blocks, 0.0);
        }
        for (value, [high, low]) in row.iter().zip(&self.ranges) {
            let (high, low) = if *value < 0.0 {
                (low, high)
            } else {
                (high, low)
            };
            for (bound, c) in upper.iter_mut().zip(high) {
                *bound += value * c;
            }
            for (bound, c) in lower.iter_mut().zip(low) {
                *bound += value * c;
            }
        }
        // Rounding of the bounds and of the response itself.
        let sizes = row.iter().zip(&self.peaks).map(|(v, peak)| v.abs() * peak);
        let slack = 4.0 * row.len() as Real * Real::EPSILON * sizes.sum::<Real>();
        let (mut max, mut min) = (Real::NEG_INFINITY, Real::INFINITY);
        let mut visit = |block: usize| {
            let first = block * BLOCK;
            let mut buffer = [0.0; BLOCK];
            let sum = &mut buffer[..BLOCK.min(steps - first)];
            accumulate(sum, first, row, &self.series);
            max = max.max(greatest(sum));
            min = min.min(least(sum));
            [max, min]
        };
        // The most promising blocks first: they discard the others.
        let [high, low] = [greatest(upper), least(lower)];
        let start = upper.iter().position(|&v| v == high).unwrap_or(0);
        visit(start);
        let start = lower.iter().position(|&v| v == low).unwrap_or(0);
        let mut found = visit(start);
        for (block, (upper, lower)) in upper.iter().zip(&*lower).enumerate() {
            if upper + slack > found[0] || lower - slack < found[1] {
                found = visit(block);
            }
        }
        found
    }
}

fn greatest(values: &[Real]) -> Real {
    extreme(values, Real::NEG_INFINITY, |a, b| if b > a { b } else { a })
}

fn least(values: &[Real]) -> Real {
    extreme(values, Real::INFINITY, |a, b| if b < a { b } else { a })
}

/// Reduction in four lanes, which the compiler can vectorize.
fn extreme(values: &[Real], start: Real, pick: impl Fn(Real, Real) -> Real) -> Real {
    let mut lanes = [start; 4];
    let groups = values.chunks_exact(4);
    let rest = groups.remainder().iter();
    for group in groups {
        for (lane, value) in lanes.iter_mut().zip(group) {
            *lane = pick(*lane, *value);
        }
    }
    rest.chain(&lanes).fold(start, |a, &b| pick(a, b))
}

/// Responses of the whole model in every step, as a sum of static ones.
///
/// All of them include the constant state, if there is one.
#[derive(Clone, Debug)]
pub struct Superposition<'a> {
    pub(crate) responses: Arc<Responses>,
    /// One series per pattern, with `(steps − 1) · divisions + 1` values.
    pub(crate) coefficients: Vec<&'a [Real]>,
    pub(crate) steps: usize,
    pub(crate) divisions: usize,
}

impl Superposition<'_> {
    /// Names of the cases that [`Self::extremes`] returns.
    pub const NAMES: [&'static str; 2] = ["maximum", "minimum"];

    /// Number of steps.
    pub fn steps(&self) -> usize {
        self.steps
    }

    /// `Σ_j values[j]` by the coefficients, at the steps.
    pub(crate) fn series(&self, values: &[Real]) -> EResult<Vec<Real>> {
        let mut sum = vec![0.0; (self.steps - 1) * self.divisions + 1];
        accumulate(&mut sum, 0, values, &self.coefficients);
        finite(&sum)?;
        Ok(sum.into_iter().step_by(self.divisions).collect())
    }

    /// Greatest and least value of every response over all the steps, in that order.
    ///
    /// Each value has its own step: the values of a case do not act together.
    ///
    /// # Errors
    ///
    /// ENG-E-0008 for nonfinite values, and those of `check`.
    pub fn extremes(&self, check: &mut dyn FnMut() -> EResult<()>) -> EResult<[CaseResults; 2]> {
        let mut search = Search::new(self.coefficients.clone());
        let extremes = |row: &[Real]| search.extremes(row);
        let found = self.responses.each([0.0; 2], extremes, check)?;
        let side = |i: usize| {
            let rows = self.responses.rows();
            let values = found
                .iter()
                .zip(rows)
                .map(|(f, (_, constant))| f[i] + constant);
            self.responses.case(Self::NAMES[i], values)
        };
        Ok([side(0)?, side(1)?])
    }

    /// Every response in a step: values that act together.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 if there is no such step; ENG-E-0008 for nonfinite values.
    pub fn at(&self, name: &str, step: usize) -> EResult<CaseResults> {
        if step >= self.steps {
            return Err(invalid("there is no such step."));
        }
        let coefficients: Vec<_> = self
            .coefficients
            .iter()
            .map(|c| c[step * self.divisions])
            .collect();
        let values = self.responses.rows().map(|(row, constant)| {
            let moving: Real = row.iter().zip(&coefficients).map(|(a, b)| a * b).sum();
            moving + constant
        });
        self.responses.case(name, values)
    }

    /// Force on the ground in each step, global `[X, Y, Z]`, N.
    ///
    /// # Errors
    ///
    /// ENG-E-0008 for nonfinite values.
    pub fn base_shear(&self) -> EResult<Vec<[Real; 3]>> {
        let mut result = vec![[0.0; 3]; self.steps];
        for axis in 0..3 {
            let (values, constant) = self.responses.base(axis);
            for (row, value) in result.iter_mut().zip(self.series(&values)?) {
                row[axis] = constant + value;
            }
        }
        Ok(result)
    }

    /// Step with the greatest base force along a global direction, without the constant
    /// state, and that force, N, without sign. With a zero force, the first step.
    ///
    /// # Errors
    ///
    /// ENG-E-0008 for nonfinite values.
    pub fn peak_step(&self, direction: [Real; 3]) -> EResult<(usize, Real)> {
        let [x, y, z] = [0, 1, 2].map(|axis| self.responses.base(axis).0);
        let d = direction;
        let values: Vec<_> = (0..x.len())
            .map(|i| x[i] * d[0] + y[i] * d[1] + z[i] * d[2])
            .collect();
        let mut peak = (0, 0.0);
        for (step, value) in self.series(&values)?.into_iter().enumerate() {
            if value.abs() > peak.1 {
                peak = (step, value.abs());
            }
        }
        Ok(peak)
    }

    /// Displacements of a node in each step relative to the ground,
    /// `[Ux, Uy, Uz, Rx, Ry, Rz]`, in m and rad.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the node does not exist.
    pub fn displacements(&self, node: NodeId) -> EResult<Vec<[Real; 6]>> {
        self.six(self.responses.node(node)?)
    }

    /// Reactions of a node in each step, `[Fx, Fy, Fz, Mx, My, Mz]`, in N and N·m.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the node does not exist.
    pub fn reactions(&self, node: NodeId) -> EResult<Vec<[Real; 6]>> {
        self.six(self.responses.node(node)? + 6)
    }

    /// `[N, Vy, Vz, T, My, Mz]` in each step at the section of a member that was read
    /// nearest to `position`, x/L.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the member does not exist.
    pub fn section_forces(&self, member: MemberId, position: Real) -> EResult<Vec<[Real; 6]>> {
        self.six(self.responses.station(member, position)?)
    }

    /// Local end actions of a member in each step, as in `MemberResult::end_forces_local`.
    /// The values of a step act together.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the member does not exist.
    pub fn end_forces(&self, member: MemberId) -> EResult<Vec<Vec<Real>>> {
        let (first, count) = self.responses.member(member)?;
        let mut result = vec![Vec::with_capacity(count); self.steps];
        for k in 0..count {
            for (row, value) in result.iter_mut().zip(self.response(first + k)?) {
                row.push(value);
            }
        }
        Ok(result)
    }

    fn six(&self, first: usize) -> EResult<Vec<[Real; 6]>> {
        let mut result = vec![[0.0; 6]; self.steps];
        for k in 0..6 {
            for (row, value) in result.iter_mut().zip(self.response(first + k)?) {
                row[k] = value;
            }
        }
        Ok(result)
    }

    /// One response in the steps, by its position in [`patterns::responses`].
    fn response(&self, index: usize) -> EResult<Vec<Real>> {
        let (row, constant) = self.responses.row(index);
        let mut values = self.series(row)?;
        for value in &mut values {
            *value += constant;
        }
        finite(&values)?;
        Ok(values)
    }
}

fn missing(entity: EntityRef) -> EngineError {
    let mut error = EngineError::new(
        "ENG-E-0003",
        "Superposition: a requested node or member does not exist.",
    );
    error.entities.push(entity);
    error
}
