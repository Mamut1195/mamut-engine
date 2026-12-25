//! `load_envelopes` against a walk over the results of every case and combination, one by one;
//! see `provenance/ENG-ANL-022.md`.
use engine_api::{run, validate, CancelToken, Dof, PreparedLinear, Status, Structure, UnitSystem};
use serde_json::{json, Value};

const BUILDING: &str = include_str!("../fixtures/input/valid/load-envelopes.json");
const RAFT: &str = include_str!("../fixtures/input/valid/shell-raft.json");
const SPECTRUM: &str = include_str!("../fixtures/input/valid/spectrum-gravity.json");

fn parse(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn solved(input: &Value) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let document = parse(&outcome.document);
    let fine = matches!(outcome.status, Status::Ok | Status::Warning);
    assert!(fine, "{:?} {}", outcome.status, document["diagnostics"]);
    document
}

fn list(value: &Value) -> &Vec<Value> {
    value.as_array().unwrap()
}

fn numbers(value: &Value) -> Vec<f64> {
    list(value).iter().map(|v| v.as_f64().unwrap()).collect()
}

/// A row of a case, with its name and place.
type State<'a> = (&'a str, f64, Vec<f64>);

/// Compares both sides of an envelope with the states that act in some moment.
fn check(found: &Value, states: &[State<'_>], what: &str) {
    for (side, sign) in [("maximum", 1.0), ("minimum", -1.0)] {
        let found = &found[side];
        assert_eq!(list(&found["rows"]).len(), states[0].2.len(), "{what}");
        for i in 0..states[0].2.len() {
            let mut worst = &states[0];
            for state in states {
                if sign * state.2[i] > sign * worst.2[i] {
                    worst = state;
                }
            }
            assert_eq!(found["rows"][i], json!(worst.2), "{what} {side} {i}");
            assert_eq!(found["from"][i], worst.0, "{what} {side} {i}");
            if !found["at"].is_null() {
                assert_eq!(found["at"][i], json!(worst.1), "{what} {side} {i}");
            }
        }
    }
}

/// Greatest and least of a record that already has both in each case.
fn check_range(found: &Value, cases: &[(&str, &Value)], key: &str) {
    for (side, sign) in [("max", 1.0), ("min", -1.0)] {
        let value = |case: &Value| case[side][key].as_f64().unwrap();
        let mut worst = &cases[0];
        for case in cases {
            if sign * value(case.1) > sign * value(worst.1) {
                worst = case;
            }
        }
        let mut expected = worst.1[side].clone();
        expected["from"] = json!(worst.0);
        assert_eq!(found[side], expected);
    }
}

/// Results of each name of an envelope, in its order.
fn cases<'a>(document: &'a Value, envelope: &'a Value) -> Vec<(&'a str, &'a Value)> {
    let find = |name: &'a Value| {
        let name = name.as_str().unwrap();
        let mut all = list(&document["cases"]).iter();
        if let Some(case) = all.find(|c| c["case"] == name) {
            return (name, case);
        }
        let mut all = list(&document["combinations"]).iter();
        (name, &all.find(|c| c["id"] == name).unwrap()["results"])
    };
    list(&envelope["of"]).iter().map(find).collect()
}

fn walk(document: &Value, envelope: &Value) {
    let cases = cases(document, envelope);
    let rows = |read: &dyn Fn(&Value) -> Value| -> Vec<State<'_>> {
        cases
            .iter()
            .map(|(name, c)| (*name, 0.0, numbers(&read(c))))
            .collect()
    };
    let same = |key: &str| {
        let own = envelope[key].as_array().map_or(0, Vec::len);
        assert_eq!(own, cases[0].1[key].as_array().map_or(0, Vec::len), "{key}");
        own
    };
    for i in 0..same("nodes") {
        for key in ["displacements", "reactions"] {
            check(
                &envelope["nodes"][i][key],
                &rows(&|c| c["nodes"][i][key].clone()),
                key,
            );
        }
    }
    for kind in ["members", "strips"] {
        for i in 0..same(kind) {
            let own = &envelope[kind][i];
            let mut all = Vec::new();
            for (name, case) in &cases {
                for s in list(&case[kind][i]["stations"]) {
                    let place = s["position"].as_f64().unwrap();
                    all.push((*name, place, numbers(&s["forces_local"])));
                }
            }
            check(&own["extremes"], &all, kind);
            // Two stations share a place where a cut inside a strip has two sides.
            let mut before = Value::Null;
            let mut side = 0;
            for station in list(&own["stations"]) {
                side = if station["position"] == before {
                    side + 1
                } else {
                    0
                };
                before = station["position"].clone();
                let here = |c: &Value| {
                    let all = list(&c[kind][i]["stations"]).iter();
                    let mut here = all.filter(|s| s["position"] == station["position"]);
                    here.nth(side).unwrap()["forces_local"].clone()
                };
                check(station, &rows(&here), kind);
            }
            assert!(list(&own["stations"]).len() >= 2);
        }
    }
    for i in 0..same("shells") {
        for (p, point) in list(&envelope["shells"][i]["points"]).iter().enumerate() {
            let read = |c: &Value| c["shells"][i]["points"][p]["resultants"].clone();
            check(&point["resultants"], &rows(&read), "shell");
        }
    }
    for i in 0..same("stories") {
        let own = &envelope["stories"][i];
        for level in ["bottom", "top"] {
            check(
                &own[level],
                &rows(&|c| c["stories"][i][level].clone()),
                level,
            );
            for (g, group) in list(&own["groups"]).iter().enumerate() {
                let read = |c: &Value| c["stories"][i]["groups"][g][level].clone();
                check(&group[level], &rows(&read), "group");
            }
        }
        for key in ["drift_x", "drift_y"] {
            let own_cases: Vec<_> = cases
                .iter()
                .map(|(name, c)| (*name, &c["stories"][i][key]))
                .collect();
            check_range(&own[key], &own_cases, "value");
        }
    }
    for i in 0..same("ground") {
        let own = &envelope["ground"][i];
        check(
            &own["force"],
            &rows(&|c| c["ground"][i]["force"].clone()),
            "ground",
        );
        let own_cases: Vec<_> = cases.iter().map(|(n, c)| (*n, &c["ground"][i])).collect();
        check_range(&own["pressure"], &own_cases, "pressure");
    }
}

#[test]
fn every_response_is_that_of_the_worst_case_and_its_whole_row() {
    let document = solved(&parse(BUILDING));
    let envelopes = list(&document["load_envelopes"]);
    assert_eq!(envelopes.len(), 2);
    for envelope in envelopes {
        walk(&document, envelope);
    }
    // More than one combination governs, and at some place both senses of the wind do.
    let shell = &envelopes[0]["shells"][0]["points"][0]["resultants"];
    assert_ne!(shell["maximum"]["from"], shell["minimum"]["from"]);
    for kind in ["shells", "stories", "strips"] {
        assert!(!list(&envelopes[0][kind]).is_empty(), "{kind}");
    }
}

#[test]
fn ground_and_slabs_under_wind_in_both_senses() {
    let mut input = parse(RAFT);
    let term = |case: &str, factor: f64| json!({"case": case, "factor": factor});
    input["combinations"] = json!([
        {"id": "a", "terms": [term("dead", 1.2), term("wind", 1.6)]},
        {"id": "b", "terms": [term("dead", 0.9), term("wind", -1.6)]},
        {"id": "c", "terms": [term("dead", 1.4)]}]);
    input["options"]["allow_experimental"] = json!(true);
    input["load_envelopes"] = json!([{"id": "all", "of": ["c", "a", "b", "wind"]}]);
    let document = solved(&input);
    walk(&document, &document["load_envelopes"][0]);
    let pressure = &document["load_envelopes"][0]["ground"][0]["pressure"];
    assert_ne!(pressure["max"]["from"], pressure["min"]["from"]);
}

/// With a spectrum, a row only has what the spectrum says that acts at once, with its signs.
#[test]
fn a_spectrum_leaves_empty_what_it_does_not_know() {
    let mut input = parse(SPECTRUM);
    input["options"]["allow_experimental"] = json!(true);
    let ids: Vec<_> = list(&input["analyses"][0]["options"]["combinations"])
        .iter()
        .map(|c| c["id"].clone())
        .collect();
    input["load_envelopes"] = json!([{"id": "all", "of": ids}]);
    let document = solved(&input);
    let envelope = &document["load_envelopes"][0];
    let all = list(&document["seismic_combinations"]);
    // Every place of the row and where `concurrent` has it.
    let compare = |found: &Value, read: &dyn Fn(&Value) -> (Value, Value), cut: [usize; 3]| {
        for (side, sign) in [("maximum", 1.0), ("minimum", -1.0)] {
            for i in 0..6 {
                let mut worst: Option<(f64, &Value, Value)> = None;
                for c in all {
                    let (values, concurrent) = read(&c[side]);
                    let value = values[i].as_f64().unwrap();
                    if worst.as_ref().is_none_or(|w| sign * value > sign * w.0) {
                        worst = Some((value, &c["id"], concurrent));
                    }
                }
                let (value, id, concurrent) = worst.unwrap();
                assert_eq!(found[side]["from"][i], *id);
                let mut row = vec![Value::Null; 6];
                if let Some(k) = cut.iter().position(|place| *place == i) {
                    for (j, place) in cut.iter().enumerate() {
                        row[*place] = concurrent[k][j].clone();
                    }
                }
                row[i] = json!(value);
                assert_eq!(found[side]["rows"][i], json!(row));
            }
        }
    };
    for (m, member) in list(&envelope["members"]).iter().enumerate() {
        for (s, station) in list(&member["stations"]).iter().enumerate() {
            let read = |c: &Value| {
                let own = &c["members"][m]["stations"][s];
                (own["forces_local"].clone(), own["concurrent"].clone())
            };
            compare(station, &read, [0, 4, 5]);
        }
    }
    for (i, story) in list(&envelope["stories"]).iter().enumerate() {
        for level in ["bottom", "top"] {
            let read = |c: &Value| {
                let own = &c["stories"][i];
                (own[level].clone(), own["concurrent"][level].clone())
            };
            compare(&story[level], &read, [2, 3, 4]);
        }
        let drift = |side: &str, end: &str| {
            let of = all
                .iter()
                .map(|c| &c[side]["stories"][i]["drift_x"][end]["value"]);
            of.map(|v| v.as_f64().unwrap()).collect::<Vec<_>>()
        };
        let most = drift("maximum", "max").into_iter().fold(f64::MIN, f64::max);
        let least = drift("minimum", "min").into_iter().fold(f64::MAX, f64::min);
        assert_eq!(story["drift_x"]["max"]["value"], json!(most));
        assert_eq!(story["drift_x"]["min"]["value"], json!(least));
        assert!(least < 0.0 && most > 0.0);
    }
}

/// A plane beam by hand, in kN and m: `q L²/8` in the middle and `q L/2` at the ends, against a
/// load upwards.
#[test]
fn typed_results_follow_the_units() {
    let mut s = Structure::plane().with_units(UnitSystem::KilonewtonMeter);
    s.allow_experimental();
    s.material("steel", &[("E", 210e6)]);
    s.section("beam", &[("A", 1e-2), ("I", 1e-4)]);
    s.node(1, [0.0, 0.0, 0.0]).node(2, [6.0, 0.0, 0.0]);
    s.member(1, [1, 2], "beam", "steel");
    s.support(1, &[Dof::Ux, Dof::Uy]).support(2, &[Dof::Uy]);
    s.uniform_load("down", 1, [0.0, -10.0, 0.0]);
    s.uniform_load("up", 1, [0.0, 4.0, 0.0]);
    s.load_envelope("all", &["up", "down"]);
    let results = s.static_linear().unwrap();
    let envelope = &results.load_envelopes[0];
    let extremes = &envelope.members[0].extremes;
    let near = |a: Option<f64>, b: f64| assert!((a.unwrap() - b).abs() < 1e-9, "{a:?} {b}");
    // The moment that bends the beam downwards is positive.
    near(extremes.maximum.value(5), 45.0);
    near(extremes.minimum.value(5), -18.0);
    assert_eq!(extremes.maximum.from[5], "down");
    assert_eq!(extremes.minimum.from[5], "up");
    near(Some(extremes.maximum.at[5]), 0.5);
    near(extremes.maximum.rows[5][1], 0.0);
    near(envelope.nodes[0].reactions.maximum.value(1), 30.0);
    near(envelope.nodes[0].reactions.minimum.value(1), -12.0);
    let turn = 10.0 * 216.0 / (24.0 * 210e6 * 1e-4);
    near(envelope.nodes[0].displacements.minimum.value(5), -turn);
    near(envelope.nodes[1].displacements.maximum.value(5), turn);
}

#[test]
fn mistakes_say_where_they_are() {
    let rejected = |change: &dyn Fn(&mut Value), code: &str, text: &str| {
        let mut input = parse(BUILDING);
        change(&mut input);
        let report = format!("{:?}", validate(&input.to_string()));
        assert!(report.contains(code) && report.contains(text), "{report}");
    };
    let of = |names: Value| move |i: &mut Value| i["load_envelopes"][0]["of"] = names.clone();
    rejected(&of(json!(["U1", "U9"])), "ENG-E-0003", "U9");
    rejected(&of(json!([])), "ENG-E-0010", "strength");
    rejected(&of(json!(["U1", "U1"])), "ENG-E", "U1");
    rejected(
        &|i| i["load_envelopes"][1]["id"] = json!("strength"),
        "ENG-E",
        "strength",
    );
    rejected(
        &|i| i["options"] = json!({}),
        "ENG-E-0013",
        "load_envelopes",
    );
    let mut input = parse(BUILDING);
    input["combinations"] = json!([]);
    input["load_envelopes"] = json!([{"id": "a", "of": ["D"]}]);
    let failure = PreparedLinear::prepare(&input.to_string(), &CancelToken::new()).unwrap_err();
    assert!(failure.to_string().contains("load_envelopes"), "{failure}");
}
