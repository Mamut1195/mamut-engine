//! Slabs of `concrete_design`: the moments that the bars of each face need at every point of
//! their shells, and what the bars of two sections resist.
use super::forces::{number, results, Extremes};
use super::*;
use crate::concrete_slabs::{Panel, Slab};
use engine_core::math;
use engine_design::slab::{FaceMoments, Moments};
use std::f64::consts::FRAC_PI_2;

const FACES: [&str; 2] = ["bottom", "top"];
const DIRECTIONS: [&str; 2] = ["along", "across"];

/// Point of a shell in a case.
#[derive(Clone, Copy)]
struct Point<'a> {
    from: &'a str,
    shell: u32,
    position: [f64; 2],
}

impl Point<'_> {
    fn record(&self) -> Value {
        json!({"from": self.from, "shell": self.shell, "position": self.position})
    }
}

/// Position in a shell and its `[Nx, Ny, Nxy, Mx, My, Mxy]`.
type Resultants = ([f64; 2], [f64; 6]);

/// Largest value and its point.
type Most<'a> = Option<(f64, Point<'a>)>;

fn take<'a>(most: &mut Most<'a>, value: f64, point: Point<'a>) {
    if value > most.map_or(0.0, |(v, _)| v) {
        *most = Some((value, point));
    }
}

/// One record per slab.
pub(super) fn execute(
    e: &input::Execution,
    options: &Options,
    cancel: &CancelToken,
    document: &Value,
) -> Result<Vec<Value>, Failure> {
    let mut found = Vec::with_capacity(options.slabs.len());
    for Object(slab) in &options.slabs {
        found.push(compare_slab(e, options, slab, cancel, document)?);
    }
    Ok(found)
}

fn compare_slab(
    e: &input::Execution,
    options: &Options,
    slab: &Slab,
    cancel: &CancelToken,
    document: &Value,
) -> Result<Value, Failure> {
    let panels = slab.panels(e)?;
    let mut cases = Vec::with_capacity(slab.strength.len());
    for name in &slab.strength {
        cases.push((name.as_str(), results(document, name)?));
    }
    // By face and direction, and the pull in the plane.
    let mut needed: [[Most<'_>; 2]; 2] = [[None; 2]; 2];
    let mut tension: Most<'_> = None;
    let mut size = 0.0_f64;
    visit(
        e,
        slab,
        &panels,
        &cases,
        cancel,
        |panel, point, moments, pull| {
            let needs = faces(panel.mesh.required(moments)?);
            for (most, need) in needed.iter_mut().flatten().zip(needs.into_iter().flatten()) {
                take(most, need, point);
            }
            take(&mut tension, pull, point);
            size = [moments.x, moments.y, moments.xy]
                .iter()
                .fold(size, |m, v| m.max(v.abs()));
            Ok(())
        },
    )?;
    let least = ROUNDING * size;
    let need = |face: usize, i: usize| {
        let value = needed[face][i].map_or(0.0, |(v, _)| v);
        if value > least {
            value
        } else {
            0.0
        }
    };
    let mut record = json!({"slab": slab.id});
    let mut resisted = None;
    if let Some(sections) = slab.sections(options)? {
        let mut all = [[0.0; 2]; 2];
        for (i, section) in sections.into_iter().enumerate() {
            let fits = |parts: &Built| {
                let r = strengths(parts)?;
                Ok((0..2).all(|face| r[face] >= need(face, i)))
            };
            let chosen = choose(options, section, cancel, |_| Ok(true), fits)?;
            let r = strengths(&chosen.parts)?;
            for face in 0..2 {
                if r[face] == 0.0 && need(face, i) > 0.0 {
                    let text = format!(
                        "slab {}: section {} resists nothing with its {} face stretched.",
                        slab.id, section.id, FACES[face]
                    );
                    return Err(EngineError::new("ENG-E-0010", text).into());
                }
                all[face][i] = r[face];
            }
            if let Some(options) = chosen.record {
                record["chosen"][DIRECTIONS[i]] = options;
            }
        }
        resisted = Some(all);
    }
    let entry = |value: f64, face: usize, i: usize, point: Point<'_>| {
        let mut entry = point.record();
        entry["face"] = json!(FACES[face]);
        entry["direction"] = json!(DIRECTIONS[i]);
        entry["moment"] = json!(value);
        if let Some(r) = resisted {
            entry["resisted"] = json!(r[face][i]);
        }
        entry
    };
    let mut required = Vec::with_capacity(4);
    for (face, row) in needed.iter().enumerate() {
        for (i, most) in row.iter().enumerate() {
            if let Some((value, point)) = most.filter(|(v, _)| *v > least) {
                required.push(entry(value, face, i, point));
            }
        }
    }
    record["required"] = json!(required);
    if let Some((pull, point)) = tension.filter(|(v, _)| *v > least) {
        record["tension"] = point.record();
        record["tension"]["force"] = json!(pull);
    }
    let Some(r) = resisted else {
        return Ok(record);
    };
    let bars = FaceMoments {
        positive: r[0],
        negative: r[1],
    };
    let mut worst: Option<(f64, Point<'_>, [f64; 3])> = None;
    visit(
        e,
        slab,
        &panels,
        &cases,
        cancel,
        |panel, point, moments, _| {
            let share = match panel.mesh.utilization(moments, bars)? {
                Some(share) => share,
                // Only rounding asks for bars that are not there.
                None => {
                    let needs = faces(panel.mesh.required(moments)?);
                    let pairs = needs.iter().flatten().zip(r.iter().flatten());
                    let shares = pairs.filter(|(_, r)| **r > 0.0).map(|(need, r)| need / r);
                    shares.fold(0.0, f64::max)
                }
            };
            if worst.is_none_or(|(most, ..)| share > most) {
                worst = Some((share, point, panel.along(moments)));
            }
            Ok(())
        },
    )?;
    if let Some((share, point, moments)) = worst {
        record["strength"] = point.record();
        record["strength"]["utilization"] = json!(share);
        record["strength"]["moments"] = json!(moments);
    }
    Ok(record)
}

/// By face and direction, as [`FACES`] and [`DIRECTIONS`].
fn faces(m: FaceMoments) -> [[f64; 2]; 2] {
    [m.positive, m.negative]
}

/// Moments per width that a section resists without axial force: with the bottom face in
/// tension, and with the top one.
fn strengths(parts: &Built) -> Result<[f64; 2], EngineError> {
    let Some(strength) = &parts.strength else {
        return Ok([0.0; 2]);
    };
    let width = strength.height(0.0);
    let toward = |angle: f64| -> Result<f64, EngineError> {
        let point = strength.strength_toward(0.0, angle)?;
        // The moment that compresses the +z face is negative about y.
        let moment = point.map_or(0.0, |p| -angle.signum() * p.force[1]);
        Ok(moment.max(0.0) / width)
    };
    Ok([toward(FRAC_PI_2)?, toward(-FRAC_PI_2)?])
}

/// Calls `each` with the moments that stretch the bottom face and the largest tension in the
/// plane, at every point and in every case.
///
/// The extremes of a spectrum do not act together: every combination of them counts. The
/// moments that some bars resist are a convex set, so those between resist too.
fn visit<'a>(
    e: &input::Execution,
    slab: &Slab,
    panels: &[Panel],
    cases: &[(&'a str, Extremes<'_>)],
    cancel: &CancelToken,
    mut each: impl FnMut(&Panel, Point<'a>, Moments, f64) -> Result<(), EngineError>,
) -> Result<(), Failure> {
    let count = if slab.centers { 1 } else { 5 };
    for (from, extremes) in cases {
        cancel.check()?;
        for panel in panels {
            let shell = e.shells[panel.index].id;
            let points = |case: &Value| -> Result<Vec<Resultants>, EngineError> {
                let row = &case["shells"][panel.index];
                let points = row["points"].as_array().filter(|_| row["id"] == shell);
                let points = points.ok_or_else(|| {
                    let text = format!("The results have no forces of shell {shell}.");
                    EngineError::new("ENG-E-0012", text)
                })?;
                let read = |p: &Value| {
                    let at = [0, 1].map(|i| number(&p["position"][i]));
                    (at, [0, 1, 2, 3, 4, 5].map(|i| number(&p["resultants"][i])))
                };
                Ok(points.iter().take(count).map(read).collect())
            };
            let [first, rest @ ..] = extremes.as_slice() else {
                continue;
            };
            let most = points(first.0)?;
            let least = rest.first().map(|(case, _)| points(case)).transpose()?;
            for (i, &(position, high)) in most.iter().enumerate() {
                let low = least.as_ref().map_or(high, |l| l[i].1);
                let pull = principal([0, 1, 2].map(|k| {
                    if k == 2 {
                        high[k].abs().max(low[k].abs())
                    } else {
                        high[k].max(low[k])
                    }
                }));
                let point = Point {
                    from,
                    shell,
                    position,
                };
                let vertices = if least.is_some() { 8 } else { 1 };
                for v in 0..vertices {
                    let pick = |k: usize| {
                        if v >> k & 1 == 0 {
                            high[3 + k]
                        } else {
                            low[3 + k]
                        }
                    };
                    let moments = panel.moments([pick(0), pick(1), pick(2)]);
                    each(panel, point, moments, pull)?;
                }
            }
        }
    }
    Ok(())
}

/// Largest principal value of `[x, y, xy]`.
fn principal([x, y, xy]: [f64; 3]) -> f64 {
    (x + y) / 2.0 + math::hypot((x - y) / 2.0, xy)
}
