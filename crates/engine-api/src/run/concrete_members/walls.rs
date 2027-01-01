//! Walls of `concrete_design`: the forces of a group at both levels of each story, from the
//! axes and the point of the results to those of its section.
use super::forces::{between, mixes, number, pair_extremes, results};
use super::*;
use crate::concrete_line::dot;
use crate::concrete_walls::{Panel, Wall};
use engine_core::math;
use engine_design::section::SectionStrength;

/// Places between floors where slenderness is compared, besides both levels.
const BETWEEN: [f64; 3] = [0.25, 0.5, 0.75];

/// The walls, one record per story, and what nothing in them resists.
pub(super) fn execute(
    e: &input::Execution,
    options: &Options,
    cancel: &CancelToken,
    document: &Value,
    unchecked: &mut Vec<Unchecked>,
) -> Result<Vec<Value>, Failure> {
    let mut found = Vec::new();
    if options.walls.is_empty() {
        return Ok(found);
    }
    let stories = crate::stories::build(e)?;
    for Object(wall) in &options.walls {
        let asked = wall.asked(options.section(&wall.section)?);
        let panels = wall.panels(e, &stories)?;
        let mut all = Vec::with_capacity(panels.len());
        for panel in &panels {
            cancel.check()?;
            all.push(demands(wall, panel, document)?);
        }
        let chosen = reinforce(options, &asked, &all, cancel)?;
        // The compressed zone goes with the strength without reduction factors.
        let strength = chosen.parts.strength.as_ref();
        let whole = strength.map(SectionStrength::unreduced).transpose()?;
        for (panel, demands) in panels.iter().zip(&all) {
            cancel.check()?;
            let mut record =
                json!({"group": wall.group, "story": panel.story, "section": wall.section});
            let place = format!("group {}, story {}", wall.group, panel.story);
            compare(&place, &mut record, &asked, &chosen, demands)?;
            if let Some(whole) = &whole {
                gross(whole, &demands.strength).write(&mut record, "gross_compression");
                if !wall.sway.is_empty() {
                    record["sway"] = json!(compressed(wall, whole, &demands.strength)?);
                }
            }
            unchecked.extend(left_out(place, &asked, &record, demands));
            found.push(record);
        }
    }
    Ok(found)
}

fn demands<'a>(wall: &'a Wall, panel: &Panel, document: &Value) -> Result<Demands<'a>, Failure> {
    let mut strength = Vec::new();
    for name in &wall.strength {
        let mut found = cuts(wall, panel, name, document, false)?;
        if let Some(Object(input)) = &wall.slenderness {
            found = inside(found, panel.height);
            let place = format!("In group {}, story {}, {name}", wall.group, panel.story);
            slenderness::bend(input, panel.height, &mut found).map_err(within(place))?;
        }
        for f in &mut found {
            f.shear = f.shear.map(|v| v * wall.shear_factor.unwrap_or(1.0));
        }
        pair_extremes(&mut found);
        strength.extend(found);
    }
    let mut service = Vec::new();
    for name in &wall.service {
        service.extend(cuts(wall, panel, name, document, false)?);
    }
    Ok(Demands { strength, service })
}

/// Adds the places between both levels of each extreme.
///
/// The states of a spectrum change along a line between the levels, in each mode, so those
/// inside are between the states of both: all of them count, which is on the safe side.
fn inside(found: Vec<Forces<'_>>, height: f64) -> Vec<Forces<'_>> {
    let mut all = Vec::with_capacity(found.len() / 2 * (2 + BETWEEN.len()));
    let mut levels = found.into_iter();
    while let (Some(bottom), Some(top)) = (levels.next(), levels.next()) {
        let middle = BETWEEN.map(|share| Forces {
            from: bottom.from,
            side: bottom.side,
            position: share,
            bending: if bottom.side.is_some() {
                bottom.bending.iter().chain(&top.bending).copied().collect()
            } else {
                vec![between(&bottom, &top, share, height)]
            },
            shear: [0, 1].map(|i| bottom.shear[i] + share * (top.shear[i] - bottom.shear[i])),
            torsion: bottom.torsion + share * (top.torsion - bottom.torsion),
            largest: [0.0; 3],
            tendons: vec![],
            beside: Beside::Same,
            infills: vec![],
        });
        all.push(bottom);
        all.extend(middle);
        all.push(top);
    }
    all
}

/// Forces at the lower level, x/L 0, and the upper one, x/L 1. With `apart`, the rows of a
/// spectrum are every mix of its extremes, and not those that act together.
pub(in crate::run) fn cuts<'a>(
    wall: &Wall,
    panel: &Panel,
    name: &'a str,
    document: &Value,
    apart: bool,
) -> Result<Vec<Forces<'a>>, Failure> {
    let extremes = results(document, name)?;
    let local = |v: [f64; 3]| panel.axes.map(|axis| dot(v, axis));
    let [y, z] = wall.axes()?.map(local);
    let mut found = Vec::with_capacity(2 * extremes.len());
    for &(case, side) in &extremes {
        let of = |other: Option<&str>| extremes.iter().find(|(_, s)| *s == other);
        // The opposite extreme bounds a force that the axes of the wall turn around.
        let opposite = match side {
            Some("maximum") => of(Some("minimum")),
            Some(_) => of(Some("maximum")),
            None => None,
        };
        let opposite = opposite.map_or(case, |(case, _)| *case);
        for (level, position) in [("bottom", 0.0), ("top", 1.0)] {
            let own = group(wall, panel, case)?;
            let opposite = group(wall, panel, opposite)?;
            let other = &opposite[level];
            let point = &group(wall, panel, document)?[format!("{level}_point")];
            let at = [0, 1].map(|i| number(&point[i]));
            let arm = wall
                .origin
                .map_or([0.0; 3], |o| local([at[0] - o[0], at[1] - o[1], 0.0]));
            let sum = |factors: [f64; 6]| -> f64 {
                let terms = factors.iter().enumerate().filter(|(_, c)| **c != 0.0);
                terms
                    .map(|(i, c)| c * number(if *c > 0.0 { &own[level][i] } else { &other[i] }))
                    .sum()
            };
            let shear = |v: [f64; 3]| sum([v[0], v[1], 0.0, 0.0, 0.0, 0.0]);
            // From the vertical force and the moments about both axes at the centroid.
            let turn = |[axial, mx, my]: [f64; 3]| {
                let moment = [mx + arm[1] * axial, my - arm[0] * axial, 0.0];
                [axial, dot(moment, y), dot(moment, z)]
            };
            let rows = |of: &Value| -> Vec<[f64; 3]> {
                let rows = of["concurrent"][level].as_array().into_iter().flatten();
                rows.map(|row| [0, 1, 2].map(|i| number(&row[i]))).collect()
            };
            let mut together = rows(own);
            if apart && side.is_some() {
                together = mixes(&together, &rows(opposite));
            }
            let mut bending: Vec<_> = together.into_iter().map(turn).collect();
            if bending.is_empty() {
                bending.push(turn([2, 3, 4].map(|i| number(&own[level][i]))));
            }
            found.push(Forces {
                from: name,
                side,
                position,
                bending,
                shear: [shear(y), shear(z)],
                torsion: sum([-arm[1], arm[0], 0.0, 0.0, 0.0, 1.0]),
                largest: [0.0; 3],
                tendons: vec![],
                beside: Beside::Same,
                infills: vec![],
            });
        }
    }
    Ok(found)
}

/// Entry of the group in a list of stories: that of a case, or that of the document.
fn group<'d>(wall: &Wall, panel: &Panel, owner: &'d Value) -> Result<&'d Value, EngineError> {
    let entry = |list: &'d Value, id: &str| -> Option<&'d Value> {
        list.as_array()?.iter().find(|item| item["id"] == *id)
    };
    entry(&owner["stories"], &panel.story)
        .and_then(|story| entry(&story["groups"], &wall.group))
        .ok_or_else(|| {
            let message = format!(
                "The results have no forces of group {} in story {}.",
                wall.group, panel.story
            );
            EngineError::new("ENG-E-0012", message)
        })
}

/// Largest compression of the gross section if it stayed elastic.
fn gross(whole: &SectionStrength, strength: &[Forces<'_>]) -> Worst {
    let mut worst = Worst::default();
    let shape = whole.section().shape();
    for f in strength {
        for force in &f.bending {
            let stress = (-shape.elastic_stresses(*force)[0]).max(0.0);
            worst.add(stress, || {
                let mut place = place(f);
                place["force"] = json!(force);
                place["stress"] = json!(stress);
                place
            });
        }
    }
    worst
}

/// Deepest compressed zone toward each direction and back, with the axial force of every case.
fn compressed(
    wall: &Wall,
    whole: &SectionStrength,
    strength: &[Forces<'_>],
) -> Result<Vec<Value>, Failure> {
    let mut found = Vec::with_capacity(2 * wall.sway.len());
    for direction in &wall.sway {
        for sense in [1.0, -1.0] {
            // Adding zero turns −0 into 0.
            let toward = direction.map(|v| sense * v + 0.0);
            let angle = wall.angle(toward)?;
            let (across, along) = (math::sin(angle), math::cos(angle));
            let height = whole.height(angle);
            let mut worst = Worst::default();
            for f in strength {
                for &[axial, ..] in &f.bending {
                    let point = whole.strength_toward(axial, angle)?;
                    let [depth, moment] = match &point {
                        Some(p) => [
                            whole.compression_depth(p),
                            along * p.force[2] - across * p.force[1],
                        ],
                        // Beyond its strength, all or nothing is compressed.
                        None => [if axial < 0.0 { height } else { 0.0 }, 0.0],
                    };
                    worst.add(depth, || {
                        let mut place = place(f);
                        place["toward"] = json!(toward);
                        place["axial"] = json!(axial);
                        place["depth"] = json!(depth);
                        place["length"] = json!(height);
                        place["moment"] = json!(moment);
                        place
                    });
                }
            }
            found.extend(worst.0.map(|(_, record)| record));
        }
    }
    Ok(found)
}
