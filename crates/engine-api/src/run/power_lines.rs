//! Runs `powerLines`: strings each line, hangs it in each state, and keeps the worst of each.
use super::concrete_members::Worst;
use super::*;
use crate::analysis_input::Analysis;
use crate::concrete_sections::within;
use crate::input::Object;
use crate::power_lines::{Line, Strung};
use engine_core::EResult;
use engine_elements_cable::line::{HungSpan, SectionState, Weather};

pub(crate) fn budget(_: &input::Execution) -> usize {
    4
}

pub(crate) fn execute(
    e: &input::Execution,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
    document: &mut Value,
    total: usize,
) -> Result<(), Failure> {
    let Some(Analysis::PowerLines {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent line dispatch.").into());
    };
    let mut found = Vec::with_capacity(options.lines.len());
    for Object(line) in &options.lines {
        let place = within(format!("In line {}", line.id));
        let sections = line.strung(options).map_err(&place)?;
        let mut record = json!({"line": line.id});
        let told = sections.iter().map(|s| strung(line, s));
        record["sections"] = json!(told.collect::<EResult<Vec<_>>>().map_err(&place)?);
        let mut worst = Extremes {
            strength: line.conductor(options).map_err(&place)?.strength,
            ..Extremes::default()
        };
        let mut states = Vec::with_capacity(line.states.len());
        for Object(state) in &line.states {
            cancel.check()?;
            let within_state = within(format!("state {}", state.id));
            let weathers = line
                .weathers(options, state)
                .map_err(&within_state)
                .map_err(&place)?;
            let hung = hang(line, &sections, &weathers, &state.id, &mut worst);
            states.push(hung.map_err(&within_state).map_err(&place)?);
        }
        record["states"] = json!(states);
        worst.tension.write(&mut record, "worst_tension");
        worst.sag.write(&mut record, "worst_sag");
        worst.swing.write(&mut record, "worst_swing");
        found.push(record);
    }
    step(cancel, progress, "powerLines", total - 1, total)?;
    document["power_lines"] = json!(found);
    Ok(())
}

/// Over all the states of a line.
#[derive(Default)]
struct Extremes {
    strength: Option<f64>,
    tension: Worst,
    sag: Worst,
    swing: Worst,
}

fn strung(line: &Line, strung: &Strung<'_>) -> EResult<Value> {
    let (first, last) = (*strung.towers.start(), *strung.towers.end());
    let mut out = json!({
        "towers": [line.towers[first].0.id, line.towers[last].0.id],
        "ruling_span": strung.section.ruling_span()?,
        "tension": strung.tension,
        "unstressed_lengths": strung.section.unstressed_lengths(),
    });
    if let Some(weather) = strung.governs {
        out["governs"] = json!(weather);
    }
    Ok(out)
}

fn hang(
    line: &Line,
    sections: &[Strung<'_>],
    weathers: &[Option<Weather>],
    state: &str,
    worst: &mut Extremes,
) -> EResult<Value> {
    let mut spans = Vec::with_capacity(weathers.len());
    // Pull of the conductor on the anchored towers, and what the strings give on the others.
    let mut towers: Vec<Value> = line
        .towers
        .iter()
        .map(|t| json!({"tower": t.0.id}))
        .collect();
    let mut pulls = vec![[0.0; 3]; line.towers.len()];
    for strung in sections {
        let (first, last) = (*strung.towers.start(), *strung.towers.end());
        let hung = strung.section.hang(&mut Backend, &weathers[first..last])?;
        let clamp = |i: usize| match i.checked_sub(first + 1) {
            Some(string) if i < last => hung.strings[string].clamp,
            _ => line.towers[i].0.position,
        };
        for (i, span) in hung.spans.iter().enumerate() {
            let Some(span) = span else { continue };
            let i = first + i;
            let [start, end] = span.curve.end_tensions();
            for axis in 0..3 {
                if i == first {
                    pulls[i][axis] += start[axis];
                }
                if i + 1 == last {
                    pulls[i + 1][axis] -= end[axis];
                }
            }
            let ends = [&line.towers[i].0.id, &line.towers[i + 1].0.id];
            spans.push(tell(line, span, clamp(i), ends, state, worst)?);
        }
        strings(&hung, first, state, &mut towers, worst);
    }
    for (i, (tower, pull)) in towers.iter_mut().zip(pulls).enumerate() {
        if tower.get("force").is_none() {
            tower["force"] = json!(pull);
            tower["clamp"] = json!(line.towers[i].0.position);
        }
    }
    Ok(json!({"state": state, "spans": spans, "towers": towers}))
}

fn strings(
    hung: &SectionState,
    first: usize,
    state: &str,
    towers: &mut [Value],
    worst: &mut Extremes,
) {
    for (string, tower) in hung.strings.iter().zip(&mut towers[first + 1..]) {
        tower["force"] = json!(string.force_on_tower);
        tower["clamp"] = json!(string.clamp);
        tower["swing"] = json!(string.swing);
        worst.swing.add(
            string.swing,
            || json!({"swing": string.swing, "from": state, "tower": tower["tower"]}),
        );
    }
}

fn tell(
    line: &Line,
    span: &HungSpan,
    start: [f64; 3],
    towers: [&String; 2],
    state: &str,
    worst: &mut Extremes,
) -> EResult<Value> {
    let place =
        |from_start: [f64; 3]| -> [f64; 3] { std::array::from_fn(|i| start[i] + from_start[i]) };
    let mut out = json!({
        "towers": towers,
        "tension": span.tension,
        "sag": span.sag,
        "support_tensions": span.support_tensions,
        "swing": span.swing,
        "length": span.curve.stretched_length(),
        "lowest": place(span.curve.lowest().position),
    });
    let points = line.curve_points;
    if points > 0 {
        let at = |i: usize| {
            let point = span.curve.point(i as f64 / (points - 1) as f64)?;
            Ok(place(point.position))
        };
        out["points"] = json!((0..points).map(at).collect::<EResult<Vec<_>>>()?);
    }
    let most = span.support_tensions[0].max(span.support_tensions[1]);
    worst.tension.add(most, || {
        let mut at = json!({"tension": most, "from": state, "towers": towers});
        if let Some(strength) = worst.strength {
            at["utilization"] = json!(most / strength);
        }
        at
    });
    worst.sag.add(
        span.sag,
        || json!({"sag": span.sag, "from": state, "towers": towers}),
    );
    Ok(out)
}
