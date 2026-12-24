//! Compares trusses with loads on their nodes, wherever those come from, and chooses the areas
//! of their ties. Runs the trusses of `concreteSections`; those of `concrete_design` take their
//! loads from strips.
use super::concrete_choice::every;
use super::*;
use crate::concrete_sections::{within, Options};
use crate::concrete_trusses::{sides, Shape, ShapeBar, TrussInput};
use crate::input::Object;
use engine_design::struts::{NodeForce, Truss};

/// A truss with one area for each tie and the sides of its nodes.
pub(super) struct Fitted {
    pub shape: Shape,
    truss: Truss,
    choice: Vec<usize>,
    /// Whether it resists all the loads that chose the areas; true if there was no choice.
    pub enough: bool,
    /// Steel of its ties with the lengths of the first shape, m³.
    pub volume: f64,
}

/// Forces on the nodes that act together.
pub(super) struct Load {
    pub nodes: Vec<NodeForce>,
    /// Share of the strength that other forces already use.
    pub taken: f64,
}

/// What a load asks of a truss.
pub(super) struct Usage {
    /// Demand over strength, with what other forces use.
    pub share: f64,
    forces: Vec<f64>,
    faces: Vec<f64>,
}

/// Trusses of `concreteSections`: one record for each demand.
pub(super) fn alone(
    e: &input::Execution,
    options: &Options,
    cancel: &CancelToken,
) -> Result<Vec<Value>, Failure> {
    let mut found = Vec::new();
    for Object(input) in &options.trusses {
        let shapes = input.shapes(e)?;
        let loads = |shape: &Shape| -> Result<Vec<Load>, Failure> {
            let load = |Object(d): &Object<crate::concrete_trusses::DemandInput>| {
                let nodes = shape.demand(d)?;
                Ok(Load { nodes, taken: 0.0 })
            };
            input.demands.iter().map(load).collect()
        };
        let place = |id: &str| within(format!("In truss {}, demand {id}", input.id));
        let fitted = fit(&shapes, loads, cancel)?;
        let all = loads(&fitted.shape)?;
        let fitted = trim(input, e, fitted, &all, cancel)?;
        for (Object(demand), load) in input.demands.iter().zip(all) {
            cancel.check()?;
            let usage = fitted.usage(&load).map_err(place(&demand.id))?;
            let mut record = json!({"truss": input.id, "from": demand.id});
            fitted.write(&usage, &mut record);
            found.push(record);
        }
    }
    Ok(found)
}

/// Takes the areas with least steel, and with them the least nodes at the faces, that resist
/// every load. If none does, the largest ones.
///
/// The steel is compared with the lengths of the first shape, because real bars go from face
/// to face: larger nodes would only seem to save it.
pub(super) fn fit(
    shapes: &[Shape],
    loads: impl Fn(&Shape) -> Result<Vec<Load>, Failure>,
    cancel: &CancelToken,
) -> Result<Fitted, Failure> {
    let first = &shapes[0];
    let with = |shape: &Shape, choice: Vec<usize>| -> Result<Fitted, EngineError> {
        Ok(Fitted {
            truss: shape.truss(&choice)?,
            shape: shape.clone(),
            enough: true,
            volume: first.steel(&choice),
            choice,
        })
    };
    if !first.chooses() {
        return Ok(with(first, vec![0; first.ties.len()])?);
    }
    let mut choices = vec![vec![]];
    for tie in &first.ties {
        // The areas of a tie without bars make no difference.
        let count = if tie.length > 0.0 { tie.areas.len() } else { 1 };
        let grow = |taken: Vec<usize>| {
            (0..count).map(move |area| {
                let mut taken = taken.clone();
                taken.push(area);
                taken
            })
        };
        choices = choices.into_iter().flat_map(grow).collect();
    }
    choices.sort_by(|a, b| first.steel(a).total_cmp(&first.steel(b)));
    /// Loads of a shape, the one that failed last, and the choices that did not resist.
    type Tried = (Vec<Load>, usize, Vec<Vec<usize>>);
    let mut tried: Vec<Option<Tried>> = shapes.iter().map(|_| None).collect();
    for choice in &choices {
        for (shape, tried) in shapes.iter().zip(&mut tried) {
            cancel.check()?;
            if !shape.fits(choice) {
                continue;
            }
            let (loads, last, short) = match tried {
                Some(tried) => tried,
                None => tried.insert((loads(shape)?, 0, vec![])),
            };
            // Less steel in every tie than a truss that does not resist.
            let less = |other: &Vec<usize>| choice.iter().zip(other).all(|(a, b)| a <= b);
            if short.iter().any(less) {
                continue;
            }
            let fitted = with(shape, choice.clone())?;
            if fitted.resists(loads, last)? {
                return Ok(fitted);
            }
            if short.is_empty() {
                // If the most steel that fits does not resist, no other does.
                let largest = with(shape, shape.largest())?;
                if !largest.resists(loads, last)? {
                    short.push(largest.choice);
                }
            }
            short.push(fitted.choice);
        }
    }
    let largest = choices.pop().unwrap_or_default();
    Ok(Fitted {
        enough: false,
        ..with(&shapes[shapes.len() - 1], largest)?
    })
}

/// Makes the sides of the nodes less, one by one, while the truss resists.
pub(super) fn trim(
    input: &TrussInput,
    e: &input::Execution,
    mut fitted: Fitted,
    loads: &[Load],
    cancel: &CancelToken,
) -> Result<Fitted, Failure> {
    let Some(mut taken) = fitted.shape.sides.clone().filter(|_| fitted.enough) else {
        return Ok(fitted);
    };
    let mut last = 0;
    for place in 0..taken.free() {
        for side in sides(*taken.free_side(place)) {
            cancel.check()?;
            let mut less = taken.clone();
            *less.free_side(place) = side;
            let shape = input.resized(e, less.clone())?;
            if !shape.fits(&fitted.choice) {
                continue;
            }
            let trimmed = Fitted {
                truss: shape.truss(&fitted.choice)?,
                shape,
                choice: fitted.choice.clone(),
                ..fitted
            };
            if trimmed.resists(loads, &mut last)? {
                (fitted, taken) = (trimmed, less);
                break;
            }
        }
    }
    Ok(fitted)
}

impl Fitted {
    /// Whether it resists every load, starting with the one that failed `last`.
    pub fn resists(&self, loads: &[Load], last: &mut usize) -> Result<bool, EngineError> {
        every(loads, last, |load| {
            Ok(load.taken <= 1.0 && self.usage(load)?.share <= 1.0)
        })
    }

    /// Demand over strength, with the forces of the bars and nodes under the demand.
    pub fn usage(&self, Load { nodes, taken }: &Load) -> Result<Usage, EngineError> {
        if nodes.iter().flat_map(|(_, f)| f).all(|v| *v == 0.0) {
            return Ok(Usage {
                share: *taken,
                forces: vec![0.0; self.shape.bars.len()],
                faces: vec![0.0; self.shape.names.len()],
            });
        }
        // Without fixed loads there is always a solution, if only that of no load.
        let strength = self.truss.strength(&[], nodes)?;
        let strength = strength.filter(|s| s.factor > 1e-9).ok_or_else(|| {
            let text = "no forces in its bars balance the loads: it needs more bars or supports, or bars that work in both senses.";
            EngineError::new("ENG-E-0007", text)
        })?;
        let part = |values: Vec<f64>| values.iter().map(|v| v / strength.factor).collect();
        Ok(Usage {
            share: taken + 1.0 / strength.factor,
            forces: part(strength.forces),
            faces: part(strength.faces),
        })
    }

    /// Adds to a record the bars, nodes, and chosen areas.
    pub fn write(&self, usage: &Usage, record: &mut Value) {
        let shape = &self.shape;
        let bar = |(bar, force): (&ShapeBar, &f64)| {
            let strength = if *force < 0.0 {
                bar.compression
            } else {
                shape.tension(bar, &self.choice)
            };
            let share = if *force == 0.0 {
                0.0
            } else {
                force.abs() / strength
            };
            let mut record = json!({"id": bar.id, "force": force, "utilization": share});
            if shape.drawn {
                record["nodes"] = json!(bar.nodes.map(|n| &shape.names[n]));
            }
            record
        };
        record["utilization"] = json!(usage.share);
        record["bars"] = shape.bars.iter().zip(&usage.forces).map(bar).collect();
        if shape.has_faces() {
            let node = |(n, share): (usize, &f64)| {
                let mut record = json!({"id": shape.names[n], "utilization": share});
                if shape.drawn {
                    record["at"] = json!(shape.points[n]);
                    record["size"] = json!(shape.size(n));
                }
                record
            };
            record["nodes"] = usage.faces.iter().enumerate().map(node).collect();
        }
        if shape.chooses() {
            let ties = shape.ties.iter().zip(&self.choice);
            let tie = |(tie, taken): (&crate::concrete_trusses::Tie, &usize)| {
                let (option, area) = tie.areas[*taken];
                json!({"id": tie.id, "option": option, "area": area})
            };
            let ties: Vec<_> = ties.filter(|(t, _)| t.length > 0.0).map(tie).collect();
            record["chosen"] = json!({"ties": ties, "volume": shape.steel(&self.choice),
                "enough": self.enough});
        }
    }
}
