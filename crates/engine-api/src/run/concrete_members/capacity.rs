//! Shear of members and joints of `concrete_design` when the members around have yielded.
use super::forces::{forces, Forces};
use super::*;
use crate::concrete_capacity::{free, hinges, resists, Direction, Joint, Side, Sway};
use crate::concrete_line::{line, section_at};
use crate::concrete_sections::Input;
use engine_core::math;
use engine_design::capacity::{joint_shear, sway_shear, Hinge, Yielded};
use engine_design::section::SectionStrength;

/// Both senses in which a structure sways.
const SENSES: [f64; 2] = [1.0, -1.0];

/// `built` has the section of each check, in order. Gives the shears and the joints.
pub(super) fn execute(
    e: &input::Execution,
    options: &Options,
    built: &[Built],
    pushes: &Pushes<'_>,
    cancel: &CancelToken,
    document: &Value,
) -> Result<[Vec<Value>; 2], Failure> {
    let (mut shears, mut joints) = (vec![], vec![]);
    for Object(sway) in &options.capacity_shears {
        cancel.check()?;
        shears.extend(sheared((e, options), built, pushes, sway, document)?);
    }
    if options.joints.is_empty() {
        return Ok([shears, joints]);
    }
    let mut whole = Vec::with_capacity(built.len());
    for parts in built {
        let strength = parts.strength.as_ref();
        whole.push(strength.map(SectionStrength::unreduced).transpose()?);
    }
    for Object(joint) in &options.joints {
        cancel.check()?;
        let mut around = Vec::new();
        for side in joint.sides(e)? {
            let at = |has: fn(&Input) -> bool| section_at(options, side.id, side.position(), has);
            let strength = at(resists).and_then(|i| whole[i].as_ref());
            let strength = strength.ok_or_else(|| lost(side.id))?;
            let hinge = at(hinges).and_then(|i| built[i].hinge.as_ref());
            around.push(Around {
                side,
                strength,
                hinge,
            });
        }
        for Object(direction) in &joint.directions {
            joints.push(held(e, joint, direction, &around, document)?);
        }
    }
    Ok([shears, joints])
}

fn lost(member: u32) -> EngineError {
    let message = format!("Validation missed a section of member {member}.");
    EngineError::new("ENG-E-0012", message)
}

fn crushed(member: u32, name: &str) -> EngineError {
    let message =
        format!("The section of member {member} forms no hinge with its axial force in {name}.");
    EngineError::new("ENG-E-0007", message)
}

/// Largest use of the shear strength along a row of members, if any.
fn sheared(
    (e, options): (&input::Execution, &Options),
    built: &[Built],
    pushes: &Pushes<'_>,
    sway: &Sway,
    document: &Value,
) -> Result<Option<Value>, Failure> {
    let row = line(e, &sway.members)?;
    let (moment, shear) = (sway.axis.moment(), sway.axis.shear());
    let mut worst = Worst::default();
    let mut every = Vec::new();
    for name in &sway.strength {
        let mut places = Vec::with_capacity(row.places.len());
        for place in &row.places {
            places.push((
                place,
                forces(document, name, Bar::Member(place.id, place.index))?,
            ));
        }
        let first = places.first().and_then(|(p, f)| Some((p, f.first()?)));
        let last = places.last().and_then(|(p, f)| Some((p, f.last()?)));
        let (Some(first), Some(last)) = (first, last) else {
            return Err(lost(row.places.first().map_or(0, |p| p.id)).into());
        };
        // Without the moments at the ends, what is left is a simply supported member.
        if sway.hinge_moments {
            for (end, (place, f)) in [first, last].into_iter().enumerate() {
                if free(e, place.index, end) {
                    continue;
                }
                let hinge = section_at(options, place.id, end as f64, hinges);
                let hinge = hinge.and_then(|i| built[i].hinge.as_ref());
                let hinge = hinge.ok_or_else(|| lost(place.id))?;
                let mut held = [0.0; 2];
                for (moment_of, sense) in held.iter_mut().zip([-1.0, 1.0]) {
                    let mut direction = [0.0; 2];
                    direction[moment] = sense;
                    let yielded = hinge.at(f.bending[0][0], direction)?;
                    let yielded = yielded.ok_or_else(|| crushed(place.id, name))?;
                    *moment_of = sense * yielded.moment;
                }
                every.push(json!({"from": name, "member": place.id, "end": end,
                    "axial": f.bending[0][0], "moments": held}));
            }
        }
        // Shear of the loads in a simply supported member, in each state of the infills.
        let slope = |f: &Forces<'_>| f.moment(moment);
        let mut loaded = Vec::new();
        for state in pushes.states(&sway.members, document, name, true)? {
            let mut each = Vec::with_capacity(places.len());
            for (place, stations) in &places {
                let mut stations = stations.clone();
                state.add(place.id, &mut stations)?;
                each.push((*place, stations));
            }
            let first = each.first().and_then(|(_, f)| f.first());
            let last = each.last().and_then(|(_, f)| f.last());
            let change = last.map_or(0.0, |f| slope(f)[0]) - first.map_or(0.0, |f| slope(f)[0]);
            let tilt = change / row.length;
            for (place, stations) in each {
                let simple = stations
                    .into_iter()
                    .map(|f| (place, slope(&f)[1] - tilt, f));
                loaded.extend(simple);
            }
        }
        for sense in SENSES {
            let mut held = [0.0; 2];
            for (end, (place, f)) in [first, last].into_iter().enumerate() {
                if free(e, place.index, end) {
                    continue;
                }
                let hinge = section_at(options, place.id, end as f64, hinges);
                let hinge = hinge.and_then(|i| built[i].hinge.as_ref());
                let hinge = hinge.ok_or_else(|| lost(place.id))?;
                let mut direction = [0.0; 2];
                // Both ends turn the same way, so the member bends in double curvature.
                direction[moment] = if end == 0 { sense } else { -sense };
                let yielded = hinge.at(f.bending[0][0], direction)?;
                held[end] = yielded.ok_or_else(|| crushed(place.id, name))?.moment;
            }
            let swayed = -sense * sway_shear(held, row.length)?;
            for (place, simple, f) in &loaded {
                // The slope of the moment is Vz about y and −Vy about z.
                let sign = if shear == 1 { 1.0 } else { -1.0 };
                let mut both = [0.0; 2];
                both[shear] = sign * (simple + swayed);
                let torsion = if sway.torsion { f.torsion } else { 0.0 };
                // Where two sections meet, either can be the one that fails.
                for (Object(check), parts) in options.members.iter().zip(built) {
                    let [from, to] = check.range.unwrap_or([0.0, 1.0]);
                    let covers = from <= f.position && f.position <= to;
                    let Some(resistance) = parts.shear.as_ref().filter(|p| {
                        covers
                            && check.members.contains(&place.id)
                            && p.unresisted([1.0; 2], 0.0)[shear] == 0.0
                            && p.unresisted([0.0; 2], torsion)[2] == 0.0
                    }) else {
                        continue;
                    };
                    let used = resistance.usage(both, torsion)?;
                    let plain = resistance.plain_usage(both, torsion).unwrap_or(0.0);
                    let share = used.stirrups.max(used.struts).max(plain);
                    worst.add(share, || {
                        let mut record = json!({"id": sway.id, "from": name,
                                "member": place.id, "section": check.section,
                                "position": f.position, "length": row.length, "hinges": held,
                                "loads": sign * simple, "shear": both[shear],
                                "stirrups": used.stirrups, "struts": used.struts,
                                "plain": plain, "utilization": share});
                        if sway.torsion {
                            record["torsion"] = json!(torsion);
                        }
                        infills::write(&mut record, &f.infills);
                        record
                    });
                }
            }
        }
    }
    Ok(worst.0.map(|(_, mut record)| {
        if sway.hinge_moments {
            record["hinge_moments"] = json!(every);
        }
        record
    }))
}

/// Member around a joint, with its section there.
struct Around<'a> {
    side: Side,
    strength: &'a SectionStrength,
    hinge: Option<&'a Hinge>,
}

impl Around<'_> {
    /// Axial forces that can reach the joint in a case.
    fn axials(&self, name: &str, document: &Value) -> Result<Vec<f64>, Failure> {
        let found = forces(document, name, Bar::Member(self.side.id, self.side.index))?;
        // A pair of maxima has both of its ends in each half.
        let place = self.side.position();
        let there = |f: &&Forces<'_>| f.position == place;
        let rows = found.iter().filter(there);
        let axials: Vec<f64> = rows
            .flat_map(|f| f.bending.iter().map(|row| row[0]))
            .collect();
        if axials.is_empty() {
            return Err(lost(self.side.id).into());
        }
        Ok(axials)
    }
}

/// Least ratio of columns to beams, and the largest shear of a joint, in one direction.
fn held(
    e: &input::Execution,
    joint: &Joint,
    direction: &Direction,
    around: &[Around<'_>],
    document: &Value,
) -> Result<Value, Failure> {
    let turn = joint.turn(e, direction)?;
    let heights = around.iter().filter(|a| a.side.column);
    let heights: Vec<f64> = heights.map(|a| a.side.length).collect();
    let (mut weakest, mut sheared) = (Worst::default(), Worst::default());
    for name in &joint.strength {
        let mut axials = Vec::with_capacity(around.len());
        for a in around {
            axials.push(a.axials(name, document)?);
        }
        for sense in SENSES {
            let [mut columns, mut beams] = [0.0; 2];
            let mut yielded = Vec::new();
            for (a, axials) in around.iter().zip(&axials) {
                // The columns turn the joint against the beams.
                let sense = if a.side.column { -sense } else { sense };
                let Some((bending, share)) = a.side.bending(turn.map(|c| sense * c)) else {
                    continue;
                };
                let mut resisted = Vec::with_capacity(axials.len());
                for &axial in axials {
                    let point = a.strength.moment_strength(axial, bending)?;
                    // Without strength to its axial force it holds no joint.
                    let moment = point.map_or(0.0, |p| math::hypot(p.force[1], p.force[2]));
                    resisted.push(share * moment);
                }
                // The axial forces of the maxima of a spectrum do not act together: each
                // member takes the worst of its own.
                if a.side.column {
                    columns += resisted.iter().copied().fold(f64::INFINITY, f64::min);
                    continue;
                }
                beams += resisted.iter().copied().fold(0.0, f64::max);
                if direction.shear_strength.is_none() {
                    continue;
                }
                let hinge = a.hinge.ok_or_else(|| lost(a.side.id))?;
                let mut most: Option<Yielded> = None;
                for &axial in axials {
                    let y = hinge.at(axial, bending)?;
                    let y = y.ok_or_else(|| crushed(a.side.id, name))?;
                    let old = most.unwrap_or(y);
                    most = Some(Yielded {
                        moment: old.moment.min(y.moment),
                        tension: old.tension.max(y.tension),
                        compression: old.compression.max(y.compression),
                    });
                }
                yielded.extend(most.map(|y| Yielded {
                    moment: share * y.moment,
                    tension: share * y.tension,
                    compression: share * y.compression,
                }));
            }
            if beams > 0.0 {
                let ratio = columns / beams;
                weakest.add(
                    -ratio,
                    || json!({"from": name, "columns": columns, "beams": beams, "ratio": ratio}),
                );
            }
            if let (Some(strength), false) = (direction.shear_strength, yielded.is_empty()) {
                let shear = joint_shear(&yielded, &heights)?;
                let share = shear.total / strength;
                sheared.add(share, || {
                    json!({"from": name, "chords": shear.chords, "columns": shear.columns,
                        "shear": shear.total, "utilization": share})
                });
            }
        }
    }
    let mut record = json!({"node": joint.node, "toward": direction.toward});
    weakest.write(&mut record, "strength");
    sheared.write(&mut record, "shear");
    Ok(record)
}
