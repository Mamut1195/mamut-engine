//! Gives the ends of the members the stiffness of their joints, and repeats the analysis until
//! both agree.
//!
//! Each round solves the structure with a stiffness `k` at every end, takes the moment `M` of
//! the end, and so the rotation `M/k` of the joint, and then the moment of the joint at that
//! rotation over it. Starting from the initial stiffness, the values of one joint whose curve
//! bends down only fall, so they reach the stiffest solution. Unlike the rotation under the
//! moment, this also exists when the joint yields.
//!
//! With `axial`, the curve is that of the axial force of each case, and with `opposite`, the panel
//! of the column turns with the moments of both beams. Either can turn a joint against its moment,
//! or give it a moment before it turns. No spring does that, so these searches end in an error
//! where the others warn.
use super::connection_design::{located, states};
use super::*;
use crate::connection_design::{starts, Check, Options};
use crate::connections::{Joint, Sheared};
use crate::input::Object;

/// Stiffness over the initial one from which a joint does not turn.
const RIGID: f64 = 1e6;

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
    piece: &'a Joint,
    /// Toward positive and negative moments.
    joints: [Sheared; 2],
    member: usize,
    start: bool,
    initial: f64,
    stiffness: f64,
    /// Flexibility of the round before, and how far that of the joint was from it.
    before: Option<[f64; 2]>,
}

/// What to do when no spring stands for a joint.
const INSTEAD: &str = "Put the joint in the model as bars and springs, or leave that case out.";

/// What an analysis says of an end.
struct Round {
    stiffness: f64,
    /// What sets it; the first case if none turns the joint.
    cause: Cause,
}

#[derive(Clone, Copy, Default)]
struct Cause {
    /// Place of the case.
    from: usize,
    moment: f64,
    rotation: f64,
    /// Zero if it does not count.
    axial: f64,
    /// Of the panel, with a beam at the other side.
    ratio: Option<f64>,
}

fn rejected(cause: String) -> EngineError {
    EngineError::new("ENG-E-0010", cause)
}

fn wrong(cause: String) -> Failure {
    rejected(cause).into()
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
    let pieces = Options::read(options.pieces.clone())?;
    let mut ends = ends(execution, options, &pieces)?;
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
            end.follow(own.stiffness);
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

fn ends<'a>(
    e: &input::Execution,
    options: &'a Options,
    pieces: &'a crate::connections::Options,
) -> Result<Vec<End<'a>>, Failure> {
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
            own.sheared(false, None).map_err(place)?,
            own.sheared(true, None).map_err(place)?,
        ];
        // A joint can have rows for only one direction.
        let initial = joints
            .iter()
            .filter_map(|j| j.rows.initial_stiffness().ok());
        let initial = initial.reduce(f64::min).ok_or_else(|| {
            place(EngineError::new(
                "ENG-E-0010",
                "the joint takes no moment in any direction.",
            ))
        })?;
        let (member, start) = starts(e, member, check.node).map_err(place)?;
        found.push(End {
            check,
            piece: own,
            joints,
            member,
            start,
            initial,
            stiffness: initial,
            before: None,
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
        let all = all.iter().map(|s| Cause {
            from: s.from,
            moment: s.action["moment"].as_f64().unwrap_or(0.0),
            axial: match s.action["axial"].as_f64() {
                Some(axial) if self.check.axial => axial,
                _ => 0.0,
            },
            ratio: s.action["shear_ratio"].as_f64(),
            ..Cause::default()
        });
        let all: Vec<_> = all.collect();
        let largest = all.iter().fold(0.0, |m: f64, s| m.max(s.moment.abs()));
        let mut round = Round {
            stiffness: self.initial,
            cause: Cause::default(),
        };
        let mut idle = None;
        for state in all {
            let Cause { moment, axial, .. } = state;
            let name = &names[state.from];
            // Rounding does not turn a joint against its rows.
            let still = moment.abs() <= 1e-9 * largest;
            if still && axial == 0.0 {
                continue;
            }
            let joint = self.joint(&state)?;
            let rows = joint.rows.initial_stiffness();
            if rows.is_err() && !still {
                return Err(wrong(format!(
                    "`semi_rigid`: the joint has no rows against the moment of {name}, {moment} N·m. Give them, or leave that case out."
                )));
            }
            if axial != 0.0 {
                let [push, pull] = joint.rows.axial_range();
                let strength = if (push..=pull).contains(&axial) {
                    joint.rows.strength(axial)?
                } else {
                    0.0
                };
                if strength <= 0.0 {
                    return Err(wrong(format!(
                        "`semi_rigid`: the axial force of {name}, {axial} N, alone uses up the joint."
                    )));
                }
                if still {
                    if joint.rows.at(0.0, axial)?.moment.abs() > 1e-9 * strength {
                        idle = Some(name);
                    }
                    continue;
                }
            }
            let rotation = moment / self.stiffness;
            // The rows also turn what the other beam takes back.
            let turned = rotation.abs() + joint.back * moment.abs();
            let own = if axial == 0.0 {
                joint.rows.secant_stiffness(turned)?
            } else {
                // The axial force can turn the rows back at first: then it turns more.
                let own = joint.rows.at(turned, axial)?.moment / turned;
                own.max(0.1 * self.stiffness)
            };
            let own = (own * (turned / rotation.abs())).min(RIGID * self.initial);
            if round.cause.moment == 0.0 || own < round.stiffness {
                round = Round {
                    stiffness: own,
                    cause: Cause { rotation, ..state },
                };
            }
        }
        if let (true, Some(name)) = (round.cause.moment == 0.0, idle) {
            return Err(wrong(format!(
                "`semi_rigid`: in {name} the axial force gives the joint a moment that the member does not have, and no stiffness does that. {INSTEAD}"
            )));
        }
        Ok(round)
    }

    /// Whether more than its moment turns the joint.
    fn coupled(&self) -> bool {
        self.check.axial || self.check.opposite.is_some()
    }

    /// Takes the stiffness for the next analysis from that of the joint in this one. An axial
    /// force, or another beam on the panel, can make it go back and forth without end: there, a
    /// secant through the last two rounds finds it.
    fn follow(&mut self, own: f64) {
        if !self.coupled() {
            self.stiffness = own;
            return;
        }
        let flexibility = 1.0 / self.stiffness;
        let gap = 1.0 / own - flexibility;
        let share = self.before.map(|[x, g]| (flexibility - x) / (g - gap));
        let share = share.filter(|s| s.is_finite() && *s > 0.0).unwrap_or(1.0);
        self.before = Some([flexibility, gap]);
        let next = flexibility + share * gap;
        self.stiffness = 1.0 / next.clamp(0.1 * flexibility, 10.0 * flexibility);
    }

    /// The joint toward the moment of a state.
    fn joint(&self, state: &Cause) -> Result<Sheared, EngineError> {
        let turned = state.moment < 0.0;
        match state.ratio {
            None => Ok(self.joints[usize::from(turned)].clone()),
            ratio => self.piece.sheared(turned, ratio),
        }
    }

    /// Rejects what a spring cannot stand for.
    fn stands(&self, own: &Round, change: f64, tolerance: f64) -> Result<(), EngineError> {
        let Cause {
            from,
            moment,
            axial,
            ratio,
            ..
        } = own.cause;
        let name = &self.check.semi_rigid[from];
        if own.stiffness >= RIGID * self.initial {
            return Err(rejected(format!(
                "`semi_rigid`: in {name} the joint takes its moment, {moment} N·m, without turning toward it, and no stiffness does that. {INSTEAD}"
            )));
        }
        if change > tolerance {
            return Err(rejected(format!(
                "`semi_rigid`: the search ended in {name} with a stiffness that is not that of the joint, {} and {} N·m/rad. Give more `max_iterations`; if it goes on, the joint turns against its moment. {INSTEAD}",
                self.stiffness, own.stiffness
            )));
        }
        if ratio.is_some_and(|r| r < 0.0) {
            let turned = moment < 0.0;
            let whole = self.joint(&own.cause)?.rows.strength(axial)?;
            let rest = self.piece.sheared(turned, Some(0.0))?;
            let limited = whole < rest.rows.strength(axial)? * (1.0 - 1e-9);
            if limited && moment.abs() >= whole * (1.0 - 1e-4) {
                return Err(rejected(format!(
                    "`semi_rigid`: in {name} the panel yields under the other beam, and then this one does not set its rotation. {INSTEAD}"
                )));
            }
        }
        Ok(())
    }

    fn settled(
        &self,
        own: &Round,
        change: f64,
        iterations: usize,
        tolerance: f64,
    ) -> Result<Settled, EngineError> {
        let id = &self.check.id;
        if self.coupled() {
            self.stands(own, change, tolerance)?;
        }
        let Cause {
            from,
            moment,
            rotation,
            axial,
            ratio,
        } = own.cause;
        let mut record = json!({"stiffness": self.stiffness, "initial": self.initial,
            "from": self.check.semi_rigid[from], "moment": moment, "rotation": rotation,
            "change": change, "iterations": iterations});
        if self.check.axial {
            record["axial"] = json!(axial);
        }
        if let Some(ratio) = ratio {
            record["shear_ratio"] = json!(ratio);
        }
        let mut warnings = Vec::new();
        if change > tolerance {
            warnings.push(format!(
                "connection_design: check {id}: after {iterations} analyses, the stiffness of the end, {} N·m/rad, is not that of its joint, {}.",
                self.stiffness, own.stiffness
            ));
        }
        let joint = self.joint(&own.cause)?;
        if let Some(most) = joint.rows.rotation_capacity(axial)? {
            let most = joint.seen(most, axial)?;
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
