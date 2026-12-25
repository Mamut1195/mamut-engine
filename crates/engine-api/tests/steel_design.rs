//! `steel_design` against `steelMembers` with the same forces, and against sums worked from the
//! forces of the results; see `provenance/ENG-STL-001.md`.
use engine_api::{run, validate, CancelToken, Status};
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../fixtures/input/valid/steel-design.json");

fn parse(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn outcome(input: &Value, status: Status) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let document = parse(&outcome.document);
    // A structure can bring warnings of its own.
    let same =
        outcome.status == status || (status == Status::Ok && outcome.status == Status::Warning);
    assert!(same, "{:?} {}", outcome.status, document["diagnostics"]);
    document
}

/// Records of the same members without a structure.
fn alone(design: &Value, members: Value) -> Value {
    let mut input = parse(include_str!("../fixtures/input/valid/steel-members.json"));
    let options = &mut input["analyses"][0]["options"];
    for key in ["profiles", "steels", "rules"] {
        options[key] = design[key].clone();
    }
    options["members"] = members;
    outcome(&input, Status::Ok)["steel_members"].take()
}

/// Points of `steelMembers` with the forces of a member in one case.
fn points(member: &Value) -> Value {
    let stations = member["stations"].as_array().unwrap().iter();
    let point = |s: &Value| json!({"position": s["position"], "force": s["forces_local"]});
    json!(stations.map(point).collect::<Vec<_>>())
}

/// The same with more points between stations, under a uniform load along local y: the shear is
/// straight, and the moment about z, whose slope is minus the shear, a parabola.
fn curved(member: &Value, length: f64) -> Value {
    let all = points(member);
    let all = all.as_array().unwrap();
    let mut found = vec![all[0].clone()];
    for pair in all.windows(2) {
        let [a, b] = [&pair[0], &pair[1]];
        let step = (number(&b["position"]) - number(&a["position"])) * length;
        for k in 1..=8 {
            let t = f64::from(k) / 8.0;
            let line = |a: &Value, b: &Value| number(a) + t * (number(b) - number(a));
            let mut force: Vec<_> = (0..6)
                .map(|i| line(&a["force"][i], &b["force"][i]))
                .collect();
            let drop = number(&b["force"][1]) - number(&a["force"][1]);
            force[5] += drop * step / 2.0 * t * (1.0 - t);
            found.push(json!({"position": line(&a["position"], &b["position"]), "force": force}));
        }
    }
    json!(found)
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or_else(|| panic!("{value}"))
}

fn near(actual: &Value, expected: &Value, relative: f64) {
    let (actual, expected) = (number(actual), number(expected));
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected}"
    );
}

#[test]
fn a_frame_as_its_members_alone() {
    let input = parse(FIXTURE);
    let found = outcome(&input, Status::Ok);
    let design = &input["steel_design"];
    let members = found["steel_members"].as_array().unwrap();
    assert_eq!(found["steel_profiles"].as_array().unwrap().len(), 3);
    let results = found["combinations"].as_array().unwrap();
    let hand = |index: usize, group: usize, profile: &str, length: f64| {
        let load = |c: &Value| {
            let member = &c["results"]["members"][index];
            let points = match group {
                0 => points(member),
                _ => curved(member, length),
            };
            json!({"id": c["id"], "points": points})
        };
        let group = &design["members"][group];
        let loads: Vec<_> = results.iter().map(load).collect();
        json!({"id": "one", "profiles": [profile], "steel": group["steel"], "rules": group["rules"],
            "length": length, "buckling": group["buckling"], "loads": loads})
    };
    let columns = [&members[0], &members[1]];
    let profile = columns[0]["profile"].as_str().unwrap();
    assert_eq!(profile, columns[1]["profile"]);
    assert_eq!(columns[0]["enough"], true);
    for (index, column) in columns.into_iter().enumerate() {
        assert_eq!(column["member"], json!(index + 1));
        let same = alone(design, json!([hand(index, 0, profile, 4.0)]));
        assert_eq!(column["checks"], same[0]["checks"]);
    }
    // One of both columns needs that profile: a lighter one fails in some.
    let lighter = if profile == "I400" { "I300" } else { "I240" };
    let fails = (0..2).any(|index| {
        let one = alone(design, json!([hand(index, 0, lighter, 4.0)]));
        number(&one[0]["utilization"]) > 1.0
    });
    assert!(profile != "I240" && fails);
    // With supports, the diagram of a beam is a curve, which short straight lines come near.
    let same = alone(design, json!([hand(2, 1, "I400", 8.0)]));
    assert_eq!(members[2]["cause"], same[0]["cause"]);
    near(&members[2]["utilization"], &same[0]["utilization"], 2e-3);
}

/// Each row of forces that act together goes on its own, with the rest of its extreme.
#[test]
fn a_spectrum_uses_the_concurrent_forces() {
    let mut input = parse(include_str!(
        "../fixtures/input/valid/spectrum-gravity.json"
    ));
    let id = input["analyses"][0]["options"]["combinations"][0]["id"].clone();
    let member = input["model"]["members"][0]["id"].clone();
    let mut design = parse(FIXTURE)["steel_design"].take();
    // Without growth, the interaction is a sum of three ratios.
    design["rules"][1]
        .as_object_mut()
        .unwrap()
        .remove("amplification");
    design["members"] = json!([{"members": [member], "profiles": ["I400"], "steel": "S355",
        "rules": "material_factor", "strength": [id], "buckling": {"spans":
            [{"length_factors": {"strong": 1, "weak": 1, "twist": 1}}]}}]);
    input["steel_design"] = design;
    input["options"]["allow_experimental"] = json!(true);
    let d = outcome(&input, Status::Ok);
    let record = &d["steel_members"][0];
    let span = &record["spans"][0];
    let (mut joined, mut envelope) = (0.0_f64, 0.0_f64);
    for side in ["maximum", "minimum"] {
        let stations = d["seismic_combinations"][0][side]["members"][0]["stations"].clone();
        let stations = stations.as_array().unwrap();
        // Ratios of a row, without the sign: compression, and both moments.
        let ratios = |row: &Value| {
            let push = (-number(&row[0])).max(0.0) / number(&span["compression"]);
            let strong = number(&row[2]).abs() / number(&span["bending_strong"][0]);
            [
                push,
                strong,
                number(&row[1]).abs() / number(&span["bending_weak"][0]),
            ]
        };
        let most = |all: &mut dyn Iterator<Item = [f64; 3]>| {
            all.fold([0.0; 3], |m: [f64; 3], r| [0, 1, 2].map(|k| m[k].max(r[k])))
        };
        let rows = |s: &Value| -> Vec<[f64; 3]> {
            s["concurrent"]
                .as_array()
                .unwrap()
                .iter()
                .map(ratios)
                .collect()
        };
        let all = most(&mut stations.iter().flat_map(rows));
        envelope = envelope.max(all.iter().sum());
        for station in stations {
            let own = most(&mut rows(station).into_iter());
            for row in rows(station) {
                let sum = (0..3).map(|k| row[k] + all[k] - own[k]).sum();
                joined = joined.max(sum);
            }
        }
    }
    let check = record["checks"].as_array().unwrap().iter();
    let check = check.clone().find(|c| c["check"] == "interaction").unwrap();
    assert!(["maximum", "minimum"].contains(&check["side"].as_str().unwrap()));
    near(&check["utilization"], &json!(joined), 1e-9);
    assert!(joined < 0.999 * envelope, "{joined} {envelope}");
}

/// The peaks of a history act at once; its extremes do not.
#[test]
fn a_history_uses_its_peaks() {
    let mut input = parse(include_str!("../fixtures/input/valid/time-history.json"));
    let member = input["model"]["members"][0]["id"].clone();
    let mut design = parse(FIXTURE)["steel_design"].take();
    design["members"] = json!([{"members": [member], "profiles": ["I400"], "steel": "S355",
        "rules": "member_factor", "strength": ["peak1"], "buckling": {"spans":
            [{"length_factors": {"strong": 1, "weak": 1, "twist": 1}}]}}]);
    input["steel_design"] = design;
    input["options"]["allow_experimental"] = json!(true);
    let found = outcome(&input, Status::Ok);
    assert_eq!(found["steel_members"][0]["checks"][0]["from"], "peak1");
    input["steel_design"]["members"][0]["strength"] = json!(["maximum"]);
    let found = outcome(&input, Status::Invalid).to_string();
    assert!(found.contains("do not act together"), "{found}");
}

#[test]
fn mistakes_say_where_they_are() {
    let rejected = |change: &dyn Fn(&mut Value), code: &str, words: &str| {
        let mut input = parse(FIXTURE);
        change(&mut input);
        let report = validate(&input.to_string()).unwrap();
        assert_eq!(report[0].code, code, "{report:?}");
        assert!(report[0].cause.contains(words), "{}", report[0].cause);
        let status = match code {
            "ENG-E-0013" => Status::Unsupported,
            _ => Status::Invalid,
        };
        assert!(outcome(&input, status).get("steel_members").is_none());
    };
    let group = |i: usize, key: &'static str, value: Value| {
        move |d: &mut Value| d["steel_design"]["members"][i][key] = value.clone()
    };
    rejected(
        &group(0, "members", json!([1, 9])),
        "ENG-E-0003",
        "steel_design.members[0]: member 9 is missing",
    );
    rejected(
        &group(1, "strength", json!(["snow"])),
        "ENG-E-0003",
        "steel_design.members[1]: no case or combination is called snow",
    );
    rejected(
        &|d| d["options"] = json!({}),
        "ENG-E-0013",
        "allow_experimental",
    );
    let turn = |d: &mut Value| {
        let section = &mut d["model"]["sections"][1]["properties"];
        let (y, z) = (section[2]["value"].clone(), section[3]["value"].clone());
        (section[2]["value"], section[3]["value"]) = (z, y);
    };
    rejected(
        &turn,
        "ENG-E-0010",
        "member 3 is stiffer about one local axis and profile I400 about the other",
    );
    let second_order = |d: &mut Value| {
        d["analyses"] = json!([{"method": "pDeltaCombinations", "options":
            {"tolerance": 1e-8, "max_iterations": 30}}]);
    };
    rejected(&second_order, "ENG-E-0010", "`amplification`");
}

/// Every load alone, which leaves nothing out, against all at once, which stops as soon as a
/// load cannot be the worst. The answer is the same to the last digit.
#[test]
fn the_worst_of_many_loads_is_that_of_each_alone() {
    let mut input = parse(FIXTURE);
    let mut names = Vec::new();
    let mut combinations = Vec::new();
    for (i, (dead, wind)) in [
        (1.0, 0.0),
        (0.4, 1.5),
        (1.35, -0.6),
        (0.9, -1.5),
        (1.3, 0.8),
        (0.0, 1.0),
    ]
    .into_iter()
    .enumerate()
    {
        names.push(format!("c{i}"));
        combinations.push(
            json!({"id": names[i], "terms": [{"case": "dead", "factor": dead},
            {"case": "wind", "factor": wind}]}),
        );
    }
    input["combinations"] = json!(combinations);
    let groups = |input: &mut Value, strength: &[String]| {
        for group in input["steel_design"]["members"].as_array_mut().unwrap() {
            group["profiles"] = json!(["I400"]);
            group["strength"] = json!(strength);
            group["rules"] = json!("material_factor");
        }
        outcome(input, Status::Ok)["steel_members"].take()
    };
    let alone: Vec<_> = (0..names.len())
        .map(|i| groups(&mut input, &names[i..=i]))
        .collect();
    let all = groups(&mut input, &names);
    for (m, member) in all.as_array().unwrap().iter().enumerate() {
        for check in member["checks"].as_array().unwrap() {
            let same = |found: &&Value| found["check"] == check["check"];
            let of = |a: &Value| {
                a[m]["checks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(same)
                    .cloned()
            };
            let mut found: Vec<_> = alone.iter().filter_map(of).collect();
            // The first of the largest.
            found.sort_by(|a, b| number(&b["utilization"]).total_cmp(&number(&a["utilization"])));
            assert_eq!(*check, found[0], "member {m}");
        }
    }
}
