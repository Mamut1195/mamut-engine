//! Compares the sections of `concrete_design` with the forces of the finished analysis.
use super::concrete_sections::{point, section};
use super::*;
use crate::concrete_members::Check;
use crate::concrete_sections::{within, Built, Input, Options};
use crate::input::Object;
use std::collections::BTreeMap;

/// Forces of one member in one place that act together.
struct Forces<'a> {
    from: &'a str,
    side: Option<&'static str>,
    position: f64,
    /// `[N, My, Mz]`; a spectrum has several that go with the same shear.
    bending: Vec<[f64; 3]>,
    shear: [f64; 2],
    torsion: f64,
}

/// The largest of a value and its record.
#[derive(Default)]
struct Worst(Option<(f64, Value)>);

impl Worst {
    fn add(&mut self, value: f64, record: impl FnOnce() -> Value) {
        if self.0.as_ref().is_none_or(|(most, _)| value > *most) {
            self.0 = Some((value, record()));
        }
    }

    fn write(self, object: &mut Value, key: &str) {
        if let Some((_, record)) = self.0 {
            object[key] = record;
        }
    }
}

/// Adds `concrete_sections` and `concrete_members` to a document with the results.
pub(super) fn execute(
    options: &Options,
    cancel: &CancelToken,
    document: &mut Value,
) -> Result<(), Failure> {
    let mut built = Vec::with_capacity(options.sections.len());
    let mut sections = Vec::with_capacity(options.sections.len());
    for Object(input) in &options.sections {
        let parts = options.build(input)?;
        sections.push(section(input, &parts, cancel)?);
        built.push((input, parts));
    }
    let all = document["members"].as_array().into_iter().flatten();
    let index: BTreeMap<_, _> = all.zip(0..).map(|(m, i)| (m["id"].as_u64(), i)).collect();
    let mut found = Vec::new();
    for Object(check) in &options.members {
        // Validation found the section.
        for (input, parts) in built.iter().filter(|(s, _)| s.id == check.section) {
            for id in &check.members {
                cancel.check()?;
                let at = (*id, index[&Some(u64::from(*id))]);
                found.push(member(at, check, input, parts, document)?);
            }
        }
    }
    document["concrete_sections"] = json!(sections);
    document["concrete_members"] = json!(found);
    Ok(())
}

/// `at` is the id of the member and its position in the results.
fn member(
    at: (u32, usize),
    check: &Check,
    input: &Input,
    parts: &Built,
    document: &Value,
) -> Result<Value, Failure> {
    let (id, _) = at;
    let within_member =
        |f: &Forces<'_>| within(format!("Member {id}, {}, x/L {}", f.from, f.position));
    let mut result = json!({"member": id, "section": check.section});
    if let Some(range) = check.range {
        result["range"] = json!(range);
    }
    let (mut bending, mut stirrups, mut struts) = <(Worst, Worst, Worst)>::default();
    let mut unresisted = [0.0; 3];
    for name in &check.strength {
        for f in forces(document, name, at, check.range)? {
            let mut tension = 0.0;
            if let Some(shear) = &parts.shear {
                let used = shear.usage(f.shear, f.torsion).map_err(within_member(&f))?;
                let record = |share: f64| {
                    let mut place = place(&f);
                    place["utilization"] = json!(share);
                    place["shear"] = json!(f.shear);
                    place["torsion"] = json!(f.torsion);
                    place["longitudinal"] = json!(used.longitudinal);
                    place
                };
                stirrups.add(used.stirrups, || record(used.stirrups));
                struts.add(used.struts, || record(used.struts));
                let left = shear.unresisted(f.shear, f.torsion);
                for i in 0..3 {
                    unresisted[i] = left[i].max(unresisted[i]);
                }
                if check.shear_tension {
                    tension = used.longitudinal;
                }
            }
            if let Some(strength) = &parts.strength {
                for [axial, my, mz] in &f.bending {
                    let force = [axial + tension, *my, *mz];
                    let share = strength.utilization(force).map_err(within_member(&f))?;
                    bending.add(share, || {
                        let mut place = place(&f);
                        place["utilization"] = json!(share);
                        place["force"] = json!(force);
                        place
                    });
                }
            }
        }
    }
    if let (Some((_, record)), Some(strength)) = (&mut bending.0, &parts.strength) {
        let force = &record["force"];
        let force = [0, 1, 2].map(|i| force[i].as_f64().unwrap_or(0.0));
        if let Some(p) = strength.strength_along(force)? {
            record["resisted"] = point(&p);
        }
    }
    bending.write(&mut result, "strength");
    stirrups.write(&mut result, "stirrups");
    struts.write(&mut result, "struts");
    if parts.shear.is_some() && !check.strength.is_empty() {
        result["unresisted"] =
            json!({"shear": [unresisted[0], unresisted[1]], "torsion": unresisted[2]});
    }
    let (mut concrete, mut steel, mut cracks) = <(Worst, Worst, Worst)>::default();
    if let (Some(section), Some(Object(asked))) = (&parts.service, &input.service) {
        let bond = asked.bond();
        for name in &check.service {
            for f in forces(document, name, at, check.range)? {
                for force in &f.bending {
                    let state = section.service_state(*force).map_err(within_member(&f))?;
                    let record = |key: &str, value: f64| {
                        let mut place = place(&f);
                        place["force"] = json!(force);
                        place[key] = json!(value);
                        place
                    };
                    let most = state
                        .concrete_stress
                        .iter()
                        .fold(0.0, |m: f64, s| m.max(*s));
                    concrete.add(most, || record("stress", most));
                    let most = state.bars.iter().fold(0.0, |m: f64, b| m.max(b[1]));
                    steel.add(most, || record("stress", most));
                    let width = match (&asked.cracks, &bond) {
                        (Some(Object(c)), _) => Some(
                            state
                                .crack_width(c.spacing, c.stiffening)
                                .map_err(within_member(&f))?,
                        ),
                        (None, Some(bond)) => {
                            let found = section.cracks(&state, bond).map_err(within_member(&f))?;
                            found.map(|c| c.width)
                        }
                        (None, None) => None,
                    };
                    if let Some(width) = width {
                        let most = width.bar.max(width.face);
                        cracks.add(most, || record("width", most));
                    }
                }
            }
        }
    }
    concrete.write(&mut result, "concrete_stress");
    steel.write(&mut result, "steel_stress");
    cracks.write(&mut result, "crack_width");
    Ok(result)
}

fn place(f: &Forces<'_>) -> Value {
    let mut place = json!({"from": f.from, "position": f.position});
    if let Some(side) = f.side {
        place["side"] = json!(side);
    }
    place
}

/// Every place of a member in the case or combination called `name`.
fn forces<'a>(
    document: &Value,
    name: &'a str,
    (id, index): (u32, usize),
    range: Option<[f64; 2]>,
) -> Result<Vec<Forces<'a>>, Failure> {
    let list = |key: &str| document[key].as_array().into_iter().flatten();
    let cases = list("cases")
        .filter(|c| c["case"] == name)
        .map(|c| (c, None));
    let combined = list("combinations")
        .filter(|c| c["id"] == name)
        .map(|c| (&c["results"], None));
    let mut results: Vec<_> = cases.chain(combined).collect();
    let mut sources = results.len();
    for c in list("seismic_combinations").filter(|c| c["id"] == name) {
        sources += 1;
        results.push((&c["maximum"], Some("maximum")));
        results.push((&c["minimum"], Some("minimum")));
    }
    let method = &document["methods"][0];
    let apart = method == "timeHistory" && matches!(name, "maximum" | "minimum");
    if sources != 1 || apart {
        let why = if apart {
            "has extremes that do not act together; use peak1, peak2…"
        } else if sources == 0 {
            "is not in the results"
        } else {
            "names more than one case or combination"
        };
        let message = format!("concrete_design: {name} {why}.");
        return Err(EngineError::new("ENG-E-0003", message).into());
    }
    let number = |v: &Value| v.as_f64().unwrap_or(0.0);
    let mut found = Vec::new();
    for (case, side) in results {
        // Every list of members has the order of the model; some cases have none.
        let m = &case["members"][index];
        if m["id"] == id {
            for station in m["stations"].as_array().into_iter().flatten() {
                let position = number(&station["position"]);
                if range.is_some_and(|[from, to]| position < from || position > to) {
                    continue;
                }
                let f = [0, 1, 2, 3, 4, 5].map(|i| number(&station["forces_local"][i]));
                let rows = station["concurrent"].as_array().into_iter().flatten();
                let mut bending: Vec<_> =
                    rows.map(|row| [0, 1, 2].map(|i| number(&row[i]))).collect();
                if bending.is_empty() {
                    bending.push([f[0], f[4], f[5]]);
                }
                found.push(Forces {
                    from: name,
                    side,
                    position,
                    bending,
                    shear: [f[1], f[2]],
                    torsion: f[3],
                });
            }
        }
    }
    if found.is_empty() {
        let message = format!("concrete_design: {name} has no station of member {id} in range.");
        return Err(EngineError::new("ENG-E-0010", message).into());
    }
    Ok(found)
}
