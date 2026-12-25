//! Gives the ends of the members the stiffness of their joints, and repeats the analysis until
//! both agree.
//!
//! Each round solves the structure with a stiffness `k` at every end, takes the moment `M` of
//! the end, and so the rotation `M/k` of the joint, and then the moment of the joint at that
//! rotation over it. Starting from the initial stiffness, the values of one joint whose curve
//! bends down only fall, so they reach the stiffest solution. Unlike the rotation under the
//! moment, this also exists when the joint yields.
use super::connection_design::{located, states};
use super::*;
use crate::connection_design::{starts, Check, Options};
use crate::input::Object;
use engine_connections::components::Joint;

/// Stiffness of a semi-rigid end once the search is over.
pub(super) struct Settled {
    pub check: String,
    /// `semi_rigid` of the results.
    pub record: Value,
    pub warnings: Vec<String>,
}

/// A joint with its end, while the search goes on.
struct End<'a> {
    check: &'a Check,
    /// Toward positive and negative moments.
    joints: [Joint; 2],
    member: usize,
    start: bool,
    initial: f64,
    stiffness: f64,
}

/// What an analysis says of an end.
struct Round {
    stiffness: f64,
    /// Case, moment, and rotation that set it; the first case if none turns the joint.
    cause: (usize, f64, f64),
}

/// Whether an input asks for it, before reading it.
pub(super) fn wanted(input: &Value) -> bool {
    let checks = input["connection_design"]["checks"].as_array();
    let mut checks = checks.into_iter().flatten();
    checks.any(|c| c["semi_rigid"].as_array().is_some_and(|s| !s.is_empty()))
}

/// Leaves in `execution` the stiffness of its semi-rigid ends. `solve_model` adds the results of a
/// model to a document.
pub(super) fn settle(
    source: Option<Value>,
    execution: &mut input::Execution,
    cancel: &CancelToken,
    solve_model: &mut dyn FnMut(&mut input::Execution, &mut Value) -> Result<(), Failure>,
) -> Result<Vec<Settled>, Failure> {
    let (Some(source), Some(options)) = (source, &execution.connection_design) else {
        return Ok(vec![]);
    };
    let mut ends = ends(execution, options)?;
    let limits = options.iteration();
    let mut round = 1;
    let settled = loop {
        cancel.check()?;
        let mut trial = input::decode(source.clone())?;
        put(&ends, &mut trial);
        let mut document = empty_document();
        document["methods"] = json!(trial.methods);
        solve_model(&mut trial, &mut document)?;
        let mut found = Vec::with_capacity(ends.len());
        for end in &ends {
            let place = |failure| located(failure, &end.check.id);
            found.push(end.turn(&trial, options, &document).map_err(place)?);
        }
        let changes = ends.iter().zip(&found);
        let changes: Vec<_> = changes
            .map(|(end, own)| (own.stiffness - end.stiffness).abs() / own.stiffness)
            .collect();
        let close = changes.iter().all(|c| *c <= limits.tolerance);
        if close || round == limits.max_iterations {
            let all = ends.iter().zip(found).zip(changes);
            let all = all.map(|((end, own), change)| {
                end.settled(&own, change, round, limits.tolerance)
                    .map_err(|e| located(e.into(), &end.check.id))
            });
            break all.collect::<Result<Vec<_>, Failure>>()?;
        }
        for (end, own) in ends.iter_mut().zip(found) {
            end.stiffness = own.stiffness;
        }
        round += 1;
    };
    let places: Vec<_> = ends
        .iter()
        .map(|e| (e.member, e.start, e.stiffness))
        .collect();
    for (member, start, stiffness) in places {
        execution.elements[member].springs[usize::from(!start)].mz = Some(stiffness);
    }
    Ok(settled)
}

fn put(ends: &[End<'_>], execution: &mut input::Execution) {
    for end in ends {
        let springs = &mut execution.elements[end.member].springs;
        springs[usize::from(!end.start)].mz = Some(end.stiffness);
    }
}

fn ends<'a>(e: &input::Execution, options: &'a Options) -> Result<Vec<End<'a>>, Failure> {
    let pieces = Options::read(options.pieces.clone())?;
    let mut found = Vec::new();
    for Object(check) in &options.checks {
        let (false, Some(member)) = (check.semi_rigid.is_empty(), check.member) else {
            continue;
        };
        let place = |error: EngineError| located(error.into(), &check.id);
        let own = pieces.joints.iter().find(|Object(j)| j.id == check.piece);
        let Object(own) =
            own.ok_or_else(|| place(EngineError::new("ENG-E-0003", "its joint is missing.")))?;
        let joints = [
            own.joint(false).map_err(place)?,
            own.joint(true).map_err(place)?,
        ];
        // A joint can have rows for only one direction.
        let initial = joints.iter().filter_map(|j| j.initial_stiffness().ok());
        let initial = initial.reduce(f64::min).ok_or_else(|| {
            place(EngineError::new(
                "ENG-E-0010",
                "the joint takes no moment in any direction.",
            ))
        })?;
        let (member, start) = starts(e, member, check.node).map_err(place)?;
        found.push(End {
            check,
            joints,
            member,
            start,
            initial,
            stiffness: initial,
        });
    }
    Ok(found)
}

impl End<'_> {
    /// The least stiffness of the joint at the rotations of its cases.
    fn turn(
        &self,
        e: &input::Execution,
        options: &Options,
        document: &Value,
    ) -> Result<Round, Failure> {
        let names = &self.check.semi_rigid;
        let (all, _) = states(e, options, self.check, names, document)?;
        let moments = all
            .iter()
            .map(|s| (s.from, s.action["moment"].as_f64().unwrap_or(0.0)));
        let moments: Vec<_> = moments.collect();
        let largest = moments.iter().fold(0.0, |m: f64, (_, v)| m.max(v.abs()));
        let mut round = Round {
            stiffness: self.initial,
            cause: (0, 0.0, 0.0),
        };
        for (from, moment) in moments {
            // Rounding does not turn a joint against its rows.
            if moment.abs() <= 1e-9 * largest {
                continue;
            }
            let rotation = moment / self.stiffness;
            let own = self.joints[usize::from(moment < 0.0)].secant_stiffness(rotation.abs());
            let own = own.map_err(|_| {
                EngineError::new(
                    "ENG-E-0010",
                    format!(
                        "`semi_rigid`: the joint has no rows against the moment of {}, {moment} N·m. Give them, or leave that case out.",
                        names[from]
                    ),
                )
            })?;
            if round.cause.1 == 0.0 || own < round.stiffness {
                round = Round {
                    stiffness: own,
                    cause: (from, moment, rotation),
                };
            }
        }
        Ok(round)
    }

    fn settled(
        &self,
        own: &Round,
        change: f64,
        iterations: usize,
        tolerance: f64,
    ) -> Result<Settled, EngineError> {
        let id = &self.check.id;
        let (from, moment, rotation) = own.cause;
        let mut record = json!({"stiffness": self.stiffness, "initial": self.initial,
            "from": self.check.semi_rigid[from], "moment": moment, "rotation": rotation,
            "change": change, "iterations": iterations});
        let mut warnings = Vec::new();
        if change > tolerance {
            warnings.push(format!(
                "connection_design: check {id}: after {iterations} analyses, the stiffness of the end, {} N·m/rad, is not that of its joint, {}.",
                self.stiffness, own.stiffness
            ));
        }
        let joint = &self.joints[usize::from(moment < 0.0)];
        if let Some(most) = joint.rotation_capacity(0.0)? {
            record["rotation_capacity"] = json!(most);
            if rotation.abs() > most * (1.0 + 1e-9) {
                warnings.push(format!(
                    "connection_design: check {id}: the joint turns {} rad, and breaks at {most}.",
                    rotation.abs()
                ));
            }
        }
        Ok(Settled {
            check: id.clone(),
            record,
            warnings,
        })
    }
}
