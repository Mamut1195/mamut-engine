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
    for stations in [0, 1, 1002] {
        let set = |i: &mut Value| i["load_envelopes"][0]["stations"] = json!(stations);
        rejected(&set, "ENG-E-0010", "from 2 to 1001");
    }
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

/// Loads of the beam of [`portal`]: uniform, a force at 0.37, and one that grows from 0.2 to 0.8,
/// all of them upwards, N and m.
const SPAN: f64 = 8.0;
const EVEN: f64 = -18e3;
const FORCE: f64 = -40e3;
const GROWS: [f64; 2] = [-5e3, 30e3];

fn portal() -> Structure {
    let mut s = Structure::plane();
    s.allow_experimental();
    s.material("c", &[("E", 30e9)]);
    s.section("s", &[("A", 0.12), ("I", 1.6e-3)]);
    s.node(1, [0.0; 3]).node(2, [0.0, 4.0, 0.0]);
    s.node(3, [SPAN, 4.0, 0.0]).node(4, [SPAN, 0.0, 0.0]);
    s.fixed(1).fixed(4);
    for (id, ends) in [(1, [1, 2]), (2, [2, 3]), (3, [4, 3])] {
        s.member(id, ends, "s", "c");
    }
    s.uniform_load("even", 2, [0.0, EVEN, 0.0]);
    s.point_load("force", 2, 0.37, [0.0, FORCE, 0.0, 0.0, 0.0, 0.0]);
    let [a, b] = GROWS.map(|q| [0.0, q, 0.0]);
    s.trapezoidal_load("grows", 2, [0.2, 0.8], a, b);
    s.node_load("wind", 2, [70e3, 0.0, 0.0, 0.0, 0.0, 0.0]);
    s
}

/// `[V, M]` that the loads of a case add at `x`, by statics.
fn added(case: &str, x: f64) -> [f64; 2] {
    let (from, to) = (0.2 * SPAN, 0.8 * SPAN);
    let [a, b] = GROWS;
    // Force of the loads before `x`, and its moment about it.
    let [sum, moment] = match case {
        "even" => [EVEN * x, EVEN * x * x / 2.0],
        "force" if x > 0.37 * SPAN => [FORCE, FORCE * (x - 0.37 * SPAN)],
        "grows" if x > from => {
            let d = x.min(to) - from;
            let end = a + (b - a) * d / (to - from);
            let sum = (a + end) / 2.0 * d;
            let inside = d * d * (2.0 * a + end) / 6.0;
            [sum, inside + sum * (x - from - d)]
        }
        _ => [0.0; 2],
    };
    [-sum, moment]
}

/// The curves and peaks of many combinations against statics from the end of the beam, at any
/// place.
#[test]
fn an_envelope_has_the_true_peaks_and_the_places_asked_for() {
    let factors = [
        [1.4, 0.0, 0.0, 0.0],
        [1.2, 1.6, 0.0, 0.8],
        [1.2, 0.3, -1.6, -0.8],
        [0.9, 0.0, 1.0, 1.6],
        [0.9, 1.0, -2.5, -1.6],
    ];
    let loads = ["even", "force", "grows", "wind"];
    let mut s = portal();
    let mut names = vec!["grows".to_string()];
    let mut all = vec![[0.0, 0.0, 1.0, 0.0]];
    for (i, factors) in factors.iter().enumerate() {
        let terms: Vec<_> = loads.iter().copied().zip(*factors).collect();
        s.combination(&format!("U{i}"), &terms);
        names.push(format!("U{i}"));
        all.push(*factors);
    }
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    let plain = s.static_linear().unwrap();
    s.load_envelope_curve("curve", &names, 33);
    s.load_envelope("common", &names);
    let found = s.static_linear().unwrap();
    // The cases do not grow with it.
    assert_eq!(found.cases, plain.cases);
    let start = |case: &str| {
        let case = plain.case(case).unwrap();
        let station = &case.members[1].stations[0];
        [station.forces[0], station.forces[1], station.forces[5]]
    };
    let starts = loads.map(start);
    // `[N, V, M]` of each name at x/L; the next `f64` after the force is past it.
    let states = |place: f64| -> Vec<[f64; 3]> {
        let past = place > 0.37 && place < 0.3700001;
        let x = if past {
            0.37 * SPAN + 1e-12
        } else {
            place * SPAN
        };
        let each = all.iter().map(|factors| {
            let mut sum = [0.0; 3];
            for ((case, factor), [n, v, m]) in loads.iter().zip(factors).zip(starts) {
                let [dv, dm] = added(case, x);
                let own = [n, v + dv, m - v * x + dm];
                for (sum, own) in sum.iter_mut().zip(own) {
                    *sum += factor * own;
                }
            }
            sum
        });
        each.collect()
    };
    let size = [1e5, 1e5, 3e5];
    let fields = [0, 1, 5];
    let curve = &found.load_envelopes[0].members[1];
    let common = &found.load_envelopes[1].members[1];
    // The 33 places, and both sides of the force.
    let after = f64::from_bits(0.37_f64.to_bits() + 1);
    let mut places: Vec<_> = (0..33).map(|k| f64::from(k) / 32.0).collect();
    places.extend([0.37, after]);
    places.sort_by(f64::total_cmp);
    let own: Vec<_> = curve.stations.iter().map(|s| s.position).collect();
    assert_eq!(own, places);
    // The other member of the frame has only the even places.
    assert_eq!(found.load_envelopes[0].members[0].stations.len(), 33);
    assert!(common.stations.len() < 33);
    for station in &curve.stations {
        let states = states(station.position);
        for (i, field) in fields.into_iter().enumerate() {
            let most = states.iter().map(|s| s[i]).fold(f64::MIN, f64::max);
            let least = states.iter().map(|s| s[i]).fold(f64::MAX, f64::min);
            let own = [&station.maximum, &station.minimum].map(|s| s.value(field).unwrap());
            for (own, expected) in own.iter().zip([most, least]) {
                assert!((own - expected).abs() < 1e-9 * size[i], "{own} {expected}");
            }
        }
    }
    // The peaks are not at those places. A fine walk never passes them, and almost reaches them.
    let steps = 20_000;
    let walk: Vec<_> = (0..=steps)
        .map(|k| states(f64::from(k) / f64::from(steps)))
        .collect();
    for (i, field) in fields.into_iter().enumerate() {
        for (side, sign) in [
            (&curve.extremes.maximum, 1.0),
            (&curve.extremes.minimum, -1.0),
        ] {
            let values = walk.iter().flatten().map(|s| sign * s[i]);
            let most = values.fold(f64::MIN, f64::max);
            let own = sign * side.value(field).unwrap();
            assert!(own >= most - 1e-9 * size[i], "{field} {own} {most}");
            // V jumps at the force and is steep: one step of the walk.
            let near = [1e-9, 1e-4, 1e-7][i] * size[i];
            assert!(own <= most + near, "{field} {own} {most}");
        }
    }
    assert_eq!(curve.extremes, common.extremes);
    // What a line between the sections that the cases share would lose here.
    let seen = common.stations.iter().map(|s| s.maximum.value(5).unwrap());
    let lost = curve.extremes.maximum.value(5).unwrap() - seen.fold(f64::MIN, f64::max);
    assert!(lost > 200.0, "{lost}");
}

/// The earthquake moves the greatest moment of a loaded beam between sections. Its own moments
/// are straight in each mode, so their combination squared is a parabola.
#[test]
fn an_envelope_finds_the_peaks_with_a_spectrum() {
    let mut s = Structure::space();
    s.allow_experimental();
    s.material("c", &[("E", 30e9), ("G", 12e9)]);
    let square = [("A", 0.16), ("Iy", 2.1e-3), ("Iz", 2.1e-3), ("J", 3.6e-3)];
    s.section("s", &square);
    for (id, x, z) in [(1, 0.0, 0.0), (2, 0.0, 4.0), (3, 7.0, 4.0), (4, 7.0, 0.0)] {
        s.node(id, [x, 0.0, z]);
    }
    s.node(5, [0.0, 0.0, 7.0]);
    s.fixed(1).fixed(4);
    for (id, ends) in [(1, [1, 2]), (2, [2, 3]), (3, [4, 3]), (4, [2, 5])] {
        s.member(id, ends, "s", "c");
    }
    for (node, mass) in [(2, 3e4), (3, 1e4), (5, 2e4)] {
        s.mass(node, [mass, mass, mass, 0.0, 0.0, 0.0]);
    }
    s.uniform_load("dead", 2, [0.0, 0.0, -30e3]);
    let table = json!({"pairs": [[0.0, 2.0], [9.0, 2.0]], "damping": 0.05,
        "units": "periodSecondsAccelerationMetersPerSecondSquared",
        "interpolation": "linear", "extrapolation": "error"});
    let loads = json!([{"case": "dead", "factor": 1.0}]);
    let options = json!({"mode_count": 6, "mass_kind": "lumped", "modal_combination": "cqc",
        "directional_combination": "srss", "directional_factors": [1.0],
        "directions": [{"direction": [1.0, 0.0, 0.0], "spectra": [table]}],
        "combinations": [
            {"id": "still", "static_loads": loads, "spectrum_factor": 0.0},
            {"id": "shaken", "static_loads": loads, "spectrum_factor": 1.0}]});
    let run = |s: &Structure| {
        s.run(json!({"method": "responseSpectrum", "options": options}))
            .unwrap()
    };
    let plain = {
        let mut s = s.clone();
        s.load_envelope("all", &["shaken", "still"]);
        run(&s)
    };
    s.load_envelope_curve("all", &["shaken", "still"], 9);
    let found = run(&s);
    let at = |stations: &[engine_api::Station], x: f64| {
        let same = |s: &&engine_api::Station| (s.position - x).abs() < 1e-12;
        stations.iter().find(same).unwrap().forces[4]
    };
    let still = &found.seismic_combinations[0].maximum.members[1].stations;
    let quake = &found.envelopes.last().unwrap().members[1].stations;
    let parabola = |[a, m, b]: [f64; 3], x: f64| {
        a * (1.0 - x) * (1.0 - 2.0 * x) + 4.0 * m * x * (1.0 - x) + b * x * (2.0 * x - 1.0)
    };
    let loads = [0.0, 0.5, 1.0].map(|x| at(still, x));
    let squares = [0.0, 0.5, 1.0].map(|x| at(quake, x) * at(quake, x));
    let steps = 100_000;
    let own = &found.load_envelopes[0].members[1];
    assert_eq!(own.stations.len(), 9);
    for (side, before, sign) in [
        (
            &own.extremes.maximum,
            &plain.load_envelopes[0].members[1].extremes.maximum,
            1.0,
        ),
        (
            &own.extremes.minimum,
            &plain.load_envelopes[0].members[1].extremes.minimum,
            -1.0,
        ),
    ] {
        let mut most = f64::MIN;
        for k in 0..=steps {
            let x = f64::from(k) / f64::from(steps);
            let quake = engine_core::math::sqrt(parabola(squares, x).max(0.0));
            most = most.max(sign * parabola(loads, x) + quake);
        }
        let value = sign * side.value(4).unwrap();
        assert!((value - most).abs() < 1e-6 * most, "{value} {most}");
        assert!(sign * before.value(4).unwrap() <= value);
    }
    let inside = [&own.extremes.maximum, &own.extremes.minimum].map(|s| s.at[4]);
    assert!(inside.iter().any(|x| *x > 0.0 && *x < 1.0), "{inside:?}");
}

/// The other analyses read their cases at those places, so the curve is theirs.
#[test]
fn every_analysis_reads_the_places_asked_for() {
    let examples = [
        (
            "p-delta",
            include_str!("../fixtures/input/valid/p-delta.json"),
        ),
        (
            "p-delta-combinations",
            include_str!("../fixtures/input/valid/p-delta-combinations.json"),
        ),
        ("spectrum", SPECTRUM),
        (
            "stages",
            include_str!("../fixtures/input/valid/staged-ties.json"),
        ),
        (
            "second order",
            include_str!("../fixtures/input/valid/staged-second-order.json"),
        ),
        (
            "history",
            include_str!("../fixtures/input/valid/time-forces.json"),
        ),
        (
            "motion",
            include_str!("../fixtures/input/valid/time-history.json"),
        ),
        (
            "harmonic",
            include_str!("../fixtures/input/valid/harmonic.json"),
        ),
        (
            "moving",
            include_str!("../fixtures/input/valid/moving-loads.json"),
        ),
        ("raft", include_str!("../fixtures/input/valid/raft.json")),
        (
            "pushover",
            include_str!("../fixtures/input/valid/pushover-building.json"),
        ),
        (
            "nonlinear",
            include_str!("../fixtures/input/valid/nonlinear-history.json"),
        ),
    ];
    let mut with_members = 0;
    for (what, text) in examples {
        let mut input = parse(text);
        input["options"]["allow_experimental"] = json!(true);
        input.as_object_mut().unwrap().remove("load_envelopes");
        let jumps = what == "p-delta";
        if jumps {
            input["cases"][0]["member_point_loads"] = json!([{"member": 7, "position": 0.37,
                "force": [0.0, -1.0, 0.0], "moment": [0.0, 0.0, 0.0]}]);
        }
        let plain = solved(&input);
        let names = |key: &str, id: &str| -> Vec<Value> {
            let all = plain[key].as_array().into_iter().flatten();
            all.map(|c| c[id].clone()).collect()
        };
        let mut all = names("combinations", "id");
        all.extend(names("seismic_combinations", "id"));
        // The extremes in time do not act together.
        let act = |c: &Value| {
            let name = c.as_str().unwrap();
            !["maximum", "minimum"].contains(&name) && !name.ends_with("maximum")
        };
        all.extend(names("cases", "case").into_iter().filter(act));
        let mut done = false;
        for name in &all {
            input["load_envelopes"] = json!([{"id": "e", "of": [name], "stations": 7}]);
            let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
            let document = parse(&outcome.document);
            if !matches!(outcome.status, Status::Ok | Status::Warning) {
                // An extreme over the crossings of a load.
                assert_eq!(what, "moving", "{}", document["diagnostics"]);
                continue;
            }
            done = true;
            for member in list(&document["load_envelopes"][0]["members"]) {
                with_members += 1;
                let places: Vec<_> = list(&member["stations"])
                    .iter()
                    .map(|s| s["position"].as_f64().unwrap())
                    .collect();
                let mut expected: Vec<_> = (0..7).map(|k| f64::from(k) / 6.0).collect();
                if jumps {
                    expected.extend([0.37, f64::from_bits(0.37_f64.to_bits() + 1)]);
                    expected.sort_by(f64::total_cmp);
                }
                assert_eq!(places, expected, "{what}");
            }
            break;
        }
        assert!(done, "{what}");
    }
    assert!(with_members > 20);
}
