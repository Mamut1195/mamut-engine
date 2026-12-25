//! `powerLines` against the closed catenary and balances by hand; see `provenance/ENG-ELM-013.md`.
use engine_api::{run, validate, CancelToken, Status, Structure, UnitSystem};
use engine_core::math;
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../fixtures/input/valid/power-lines.json");
const EA: f64 = 3.2e7;
const WEIGHT: f64 = 15.97;

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn outcome(input: &Value, status: Status) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert_eq!(outcome.status, status, "{}", outcome.document);
    serde_json::from_str(&outcome.document).unwrap()
}

fn close(actual: &Value, expected: f64, tolerance: f64) {
    let value = actual.as_f64().unwrap_or_else(|| panic!("{actual}"));
    assert!(
        (value - expected).abs() <= tolerance,
        "{value} is not {expected}"
    );
}

/// Chord of a level elastic catenary with the horizontal tension `h`.
fn chord(length: f64, load: f64, h: f64) -> f64 {
    h * length / EA + 2.0 * h / load * math::asinh(load * length / (2.0 * h))
}

#[test]
fn a_level_span_changes_its_state_as_the_closed_catenary() {
    let mut input = fixture();
    let options = &mut input["analyses"][0]["options"];
    options["lines"] = json!([{"id": "one", "conductor": "drake",
        "towers": [{"id": "A", "position": [0, 0, 10]}, {"id": "B", "position": [300, 0, 10]}],
        "stringing": {"weather": "calm", "tension": 28000},
        "states": [{"id": "calm", "weather": "calm"}, {"id": "hot", "weather": "hot"},
            {"id": "icy", "weather": "icy"}]}]);
    let line = &outcome(&input, Status::Ok)["power_lines"][0];
    let cold = line["sections"][0]["unstressed_lengths"][0]
        .as_f64()
        .unwrap();
    close(&line["sections"][0]["ruling_span"], 300.0, 1e-9);
    // Ice of 15 mm around 28.14 mm, and wind on 58.14 mm.
    let ice = std::f64::consts::PI * 0.015 * 0.04314 * 8950.0;
    let wind = 350.0 * 0.05814;
    for (i, (temperature, creep, down, side)) in [
        (15.0, 0.0, WEIGHT, 0.0),
        (75.0, 2e-4, WEIGHT, 0.0),
        (-5.0, 0.0, WEIGHT + ice, wind),
    ]
    .into_iter()
    .enumerate()
    {
        let span = &line["states"][i]["spans"][0];
        let h = span["tension"].as_f64().unwrap();
        let free = (1.0 + 1.89e-5 * temperature) * (1.0 + creep);
        let load = math::hypot(down, side) / free;
        assert!((chord(cold * free, load, h) - 300.0).abs() < 1e-8, "{i}");
        close(&span["swing"], math::atan2(side, down), 1e-12);
        let end = math::hypot(h, load * cold * free / 2.0);
        close(&span["support_tensions"][1], end, 1e-6);
    }
    close(&line["states"][0]["spans"][0]["tension"], 28e3, 1e-5);
    let worst = &line["worst_tension"];
    assert_eq!(worst["from"], "icy");
    let most = worst["tension"].as_f64().unwrap();
    close(&worst["utilization"], most / 1.4e5, 1e-12);
    assert_eq!(line["worst_sag"]["towers"], json!(["A", "B"]));
    assert!(line.get("worst_swing").is_none());
}

/// The line of the fixture: two sections, strings, ice in one span, and a broken one.
#[test]
fn towers_hold_the_whole_line() {
    let line = &outcome(&fixture(), Status::Ok)["power_lines"][0];
    let sections = line["sections"].as_array().unwrap();
    assert_eq!(sections[0]["towers"], json!(["T1", "T4"]));
    assert_eq!(sections[1]["towers"], json!(["T4", "T5"]));
    let lengths = |section: &Value| -> f64 {
        let lengths = section["unstressed_lengths"].as_array().unwrap();
        lengths.iter().map(|l| l.as_f64().unwrap()).sum()
    };
    let force = |state: usize, axis: usize| -> f64 {
        let towers = line["states"][state]["towers"].as_array().unwrap();
        towers
            .iter()
            .map(|t| t["force"][axis].as_f64().unwrap())
            .sum()
    };
    // Without wind the towers only hold the weight, in the state that is hot too.
    let weight = WEIGHT * (lengths(&sections[0]) + lengths(&sections[1])) + 2.0 * 900.0;
    for state in [0, 1] {
        for (axis, total) in [0.0, 0.0, -weight].into_iter().enumerate() {
            assert!((force(state, axis) - total).abs() < 1e-2, "{state} {axis}");
        }
    }
    // T4 is pulled by the conductor of each side.
    let calm = &line["states"][0];
    let spans = calm["spans"].as_array().unwrap();
    let anchored = &calm["towers"][3];
    assert!(anchored.get("swing").is_none());
    let unit = |a: [f64; 2], b: [f64; 2]| {
        let l = math::hypot(b[0] - a[0], b[1] - a[1]);
        [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
    };
    let at = |tower: usize| {
        let clamp = &calm["towers"][tower]["clamp"];
        [0, 1].map(|i| clamp[i].as_f64().unwrap())
    };
    let (before, after) = (unit(at(3), at(2)), unit(at(3), at(4)));
    for axis in 0..2 {
        let pull = spans[2]["tension"].as_f64().unwrap() * before[axis]
            + spans[3]["tension"].as_f64().unwrap() * after[axis];
        close(&anchored["force"][axis], pull, 1e-2);
    }
    // The points go from clamp to clamp.
    for (span, i) in spans.iter().zip(0..) {
        for (end, tower) in [(0, i), (2, i + 1)] {
            for axis in 0..3 {
                let clamp = calm["towers"][tower]["clamp"][axis].as_f64().unwrap();
                close(&span["points"][end][axis], clamp, 1e-6);
            }
        }
    }
    let broken = &line["states"][3];
    assert_eq!(broken["spans"].as_array().unwrap().len(), 3);
    assert_eq!(broken["towers"][0]["force"], json!([0.0, 0.0, 0.0]));
    assert_eq!(line["worst_swing"]["from"], "broken");
    assert_eq!(line["worst_swing"]["tower"], "T2");
}

/// In kN and m.
#[test]
fn units_of_the_facade() {
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.allow_experimental();
    let found = s.run(fixture()["analyses"][0].take()).unwrap();
    let si = outcome(&fixture(), Status::Ok);
    let same = |actual: f64, size: f64, value: &Value| {
        close(value, actual * size, 1e-12 * (actual * size).abs());
    };
    let (line, plain) = (&found.power_lines[0], &si["power_lines"][0]);
    same(
        line.sections[0].tension,
        1e3,
        &plain["sections"][0]["tension"],
    );
    let (state, plain_state) = (&line.states[2], &plain["states"][2]);
    let (span, plain_span) = (&state.spans[1], &plain_state["spans"][1]);
    same(
        span.support_tensions[0],
        1e3,
        &plain_span["support_tensions"][0],
    );
    same(span.sag, 1.0, &plain_span["sag"]);
    same(span.lowest[2], 1.0, &plain_span["lowest"][2]);
    same(
        state.towers[1].force[1],
        1e3,
        &plain_state["towers"][1]["force"][1],
    );
    let worst = line.worst_tension.as_ref().unwrap();
    same(worst.tension, 1e3, &plain["worst_tension"]["tension"]);
}

#[test]
fn errors_name_the_line_and_the_field() {
    let (invalid, missing) = ("ENG-E-0010", "ENG-E-0003");
    for (path, value, code, words) in [
        (
            "/weathers/3/ice_weight",
            Value::Null,
            missing,
            "weather icy: `ice_thickness` needs `ice_weight`",
        ),
        (
            "/lines/0/conductor",
            json!("dove"),
            missing,
            "line valley: conductor dove is missing",
        ),
        (
            "/lines/0/towers/0/string",
            json!({"length": 2, "weight": 900}),
            invalid,
            "take `string` out of tower T1",
        ),
        (
            "/lines/0/stringing/tension",
            json!(28e3),
            invalid,
            "`stringing` needs `tension` or `limits`, and not both",
        ),
        (
            "/lines/0/stringing/limits/1/support_tension",
            json!(2000),
            invalid,
            "stringing from T1 to T4: Span: the conductor weighs too much",
        ),
        (
            "/lines/0/states/3/spans/0/tower",
            json!("T5"),
            invalid,
            "state broken: span from tower T5: no span begins at the last tower",
        ),
        ("/lines/0/curve_points", json!(1), invalid, "`curve_points`"),
    ] {
        let mut input = fixture();
        let (parent, key) = path.rsplit_once('/').unwrap();
        let options = &mut input["analyses"][0]["options"];
        let parent = options.pointer_mut(parent).unwrap();
        if value.is_null() {
            parent.as_object_mut().unwrap().remove(key);
        } else {
            parent[key] = value;
        }
        assert!(outcome(&input, Status::Invalid)
            .get("power_lines")
            .is_none());
        let report = validate(&input.to_string()).unwrap();
        assert_eq!(report[0].code, code, "{report:?}");
        assert!(report[0].cause.contains(words), "{report:?}\nno {words}");
    }
}
