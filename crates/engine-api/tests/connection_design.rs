//! `connection_design` against `connections` with the forces copied by hand from the results,
//! and against the equilibrium of the joints; see `provenance/ENG-CNX-002.md`.
use engine_api::{run, validate, CancelToken, Status};
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../fixtures/input/valid/connection-design.json");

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

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

fn three(value: &Value) -> [f64; 3] {
    [0, 1, 2].map(|i| number(&value[i]))
}

fn near(a: f64, b: f64, size: f64) {
    assert!((a - b).abs() <= 1e-9 * size, "{a} is not {b}");
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|k| a[(k + 1) % 3] * b[(k + 2) % 3] - a[(k + 2) % 3] * b[(k + 1) % 3])
}

/// Results of a case or combination.
fn case<'a>(document: &'a Value, name: &str) -> &'a Value {
    let mut all = list(&document["cases"]).iter();
    if let Some(case) = all.find(|c| c["case"] == name) {
        return case;
    }
    let mut all = list(&document["combinations"]).iter();
    &all.find(|c| c["id"] == name).unwrap()["results"]
}

/// `[N, Vy, Vz, T, My, Mz]` of the first or last station of a member.
fn section(case: &Value, member: u32, last: bool) -> [f64; 6] {
    let mut all = list(&case["members"]).iter();
    let stations = list(&all.find(|m| m["id"] == member).unwrap()["stations"]);
    let station = if last {
        stations.last()
    } else {
        stations.first()
    };
    let forces = &station.unwrap()["forces_local"];
    [0, 1, 2, 3, 4, 5].map(|i| number(&forces[i]))
}

/// The worst of one piece of `connections` with some actions, and the group sent to.
fn by_hand(input: &Value, kind: &str, piece: &str, actions: Vec<Value>) -> Value {
    let mut pieces = input["connection_design"]["pieces"].clone();
    for (list, all) in pieces.as_object_mut().unwrap() {
        for own in all.as_array_mut().unwrap() {
            let mine = list == kind && own["id"] == piece;
            own["actions"] = json!(if mine { actions.clone() } else { vec![] });
        }
    }
    let input = json!({"schema": "engine-input/1", "units": "SI",
        "model": {"axes": "Z-up", "nodes": [], "members": [], "sections": [], "laws": [],
            "supports": [], "masses": []},
        "cases": [], "combinations": [],
        "analyses": [{"method": "connections", "options": pieces}],
        "options": {"allow_experimental": true}});
    let document = solved(&input);
    let mut all = list(&document["connections"][kind]).iter();
    all.find(|p| p["id"] == piece).unwrap()["governing"].clone()
}

/// What each kind takes from the section of the member at its face, written out for each end.
#[test]
fn a_joined_connection_is_the_same_one_with_its_forces_copied() {
    let input = parse(FIXTURE);
    // Second order and histories go through the same door.
    let mut second = input.clone();
    second["analyses"] = json!([{"method": "pDeltaCombinations", "options": {"tolerance": 1e-10,
        "max_iterations": 60}}]);
    for input in [input, second] {
        let document = solved(&input);
        let names = ["1.4D", "1.2D+1.6W", "0.9D-1.6W"];
        let of = |check: &str| {
            let mut all = list(&document["connection_design"]).iter();
            all.find(|c| c["id"] == check).unwrap()
        };
        let compare = |check: &str, kind: &str, read: &dyn Fn(&Value) -> Value| {
            let actions = names.iter().map(|name| {
                let mut action = read(case(&document, name));
                action["id"] = json!(name);
                action
            });
            let hand = by_hand(
                &input,
                kind,
                of(check)["piece"].as_str().unwrap(),
                actions.collect(),
            );
            let found = &of(check)["governing"];
            near(
                number(&found["utilization"]),
                number(&hand["utilization"]),
                1.0,
            );
            assert_eq!(found["from"], hand["action"], "{check}");
            for key in ["limit", "index", "piece"] {
                assert_eq!(found[key], hand[key], "{check} {key}");
            }
            assert!(number(&found["utilization"]) > 0.0, "{check}");
        };
        // The beam starts at node 2: its section pulls the joint as it is.
        compare("beam at 2", "joints", &|c| {
            let [n, .., mz] = section(c, 3, false);
            json!({"axial": n, "moment": -mz})
        });
        // The cantilever ends there: everything changes its sign, and x and z point back.
        compare("cantilever", "joints", &|c| {
            let [n, .., mz] = section(c, 5, true);
            json!({"axial": n, "moment": -mz})
        });
        compare("bracket at 4", "groups", &|c| {
            let [n, vy, vz, t, my, mz] = section(c, 3, true);
            // Its center is 0.12 m into the beam.
            json!({"force": [n, -vy, vz], "moment": [t, -my + 0.12 * vz, mz + 0.12 * vy]})
        });
        compare("splice at 4", "splices", &|c| {
            let [n, vy, .., mz] = section(c, 3, true);
            json!({"axial": n, "shear": vy, "moment": -mz})
        });
        compare("base 1", "base_plates", &|c| {
            let [n, .., my, mz] = section(c, 1, false);
            // x of the plate goes along minus local z.
            json!({"force": [0, 0, n], "moment": [-mz, my, 0]})
        });
        compare("base 5", "base_plates", &|c| {
            let mut nodes = list(&c["nodes"]).iter();
            let r = &nodes.find(|n| n["id"] == 5).unwrap()["reactions"];
            json!({"force": [0, 0, -number(&r[2])],
                "moment": [-number(&r[3]), -number(&r[4]), 0]})
        });
        compare(
            "brace",
            "gussets",
            &|c| json!({"force": section(c, 6, false)[0]}),
        );
        compare(
            "brace plate",
            "block_shears",
            &|c| json!({"force": section(c, 6, false)[0].max(0.0)}),
        );
        compare("panel 2", "panels", &|c| {
            // About the normal of the frame: the right beam starts at the joint, the left one ends.
            let moments = [section(c, 3, false)[5], -section(c, 5, true)[5]];
            // Local y of the columns goes along the beams: the upper one pushes the joint along
            // it, and the lower one the other way.
            let shear = (section(c, 2, false)[1] + section(c, 1, true)[1]) / 2.0;
            json!({"moments": moments, "column_shear": shear})
        });
        // Shear and torsion of the beam are left for another piece.
        let left = &of("beam at 2")["left_out"];
        let largest = names.map(|n| section(case(&document, n), 3, false)[1].abs());
        near(
            number(&left["force"][1]),
            largest.into_iter().fold(0.0, f64::max),
            1e6,
        );
        assert_eq!(left["force"][0], json!(0.0));
        // Only what governs stays in the detail.
        let joints = &document["connections"]["joints"][0]["actions"];
        let kept: Vec<_> = list(joints).iter().map(|a| &a["action"]).collect();
        // The wind turns the beam over, and this joint has bolts only at the top.
        assert_eq!(kept[1], "beam at 2/1.2D+1.6W/unstable");
        assert_eq!(kept.len(), 3);
        let unstable = &of("beam at 2")["unstable"];
        assert!(unstable["from"] == "1.2D+1.6W" && number(&unstable["moment"][2]) > 0.0);
        assert_eq!(document["connections"]["governing"]["utilization"], {
            let used = list(&document["connection_design"]).iter();
            let used = used.filter_map(|c| c["governing"]["utilization"].as_f64());
            json!(used.fold(0.0, f64::max))
        });
    }
}

/// A base plate with a lug, anchors in concrete, and the welds of both takes the whole reaction
/// and the whole section, with the shear and the torsion.
#[test]
fn a_base_with_anchors_in_concrete_takes_the_shear() {
    let mut input = parse(FIXTURE);
    let example = parse(include_str!(
        "../fixtures/input/valid/base-plate-anchorage.json"
    ));
    let options = &example["analyses"][0]["options"];
    let mut base = options["base_plates"][0].clone();
    base.as_object_mut().unwrap().remove("actions");
    input["connection_design"]["pieces"] =
        json!({"base_plates": [base], "groups": options["groups"]});
    let names = ["1.4D", "1.2D+1.6W", "0.9D-1.6W"];
    input["connection_design"]["checks"] = json!([
        {"id": "section", "piece": "column base", "node": 1, "member": 1, "strength": names},
        {"id": "reaction", "piece": "column base", "node": 5, "strength": names}]);
    let document = solved(&input);
    let forces: [&dyn Fn(&Value) -> Value; 2] = [
        &|c| {
            let [n, vy, vz, t, my, mz] = section(c, 1, false);
            json!({"force": [-vz, vy, n], "moment": [-mz, my, t]})
        },
        &|c| {
            let mut nodes = list(&c["nodes"]).iter();
            let r = &nodes.find(|n| n["id"] == 5).unwrap()["reactions"];
            let r = [0, 1, 2, 3, 4, 5].map(|i| -number(&r[i]));
            json!({"force": [r[0], r[1], r[2]], "moment": [r[3], r[4], r[5]]})
        },
    ];
    for (check, read) in list(&document["connection_design"]).iter().zip(forces) {
        let actions = names.iter().map(|name| {
            let mut action = read(case(&document, name));
            action["id"] = json!(name);
            action
        });
        let hand = by_hand(&input, "base_plates", "column base", actions.collect());
        let found = &check["governing"];
        near(
            number(&found["utilization"]),
            number(&hand["utilization"]),
            1.0,
        );
        assert_eq!(
            (&found["from"], &found["limit"]),
            (&hand["action"], &hand["limit"])
        );
        assert!(check.get("left_out").is_none(), "{check}");
    }
    // Without anchors in shear, the torsion is for another piece.
    let own = &mut input["connection_design"]["pieces"]["base_plates"][0];
    own["anchors"][0].as_object_mut().unwrap().remove("shear");
    own.as_object_mut().unwrap().remove("anchorage");
    own["lugs"].as_array_mut().unwrap().clear();
    let document = solved(&input);
    let left = document["connection_design"].as_array().unwrap().iter();
    for left in left.filter_map(|c| c.get("left_out")) {
        assert_eq!(left["force"], json!([0.0, 0.0, 0.0]));
        assert!(number(&left["moment"][2]) > 0.0);
    }
}

/// The forces that the members give to the joint, moved from their faces to the node, balance
/// the load on it: the signs and the axes of both ends are right in a frame turned in the plan.
#[test]
fn the_actions_on_a_joint_balance_its_load() {
    let mut input = parse(FIXTURE);
    input["connection_design"]["pieces"] = json!({"groups": [{"id": "all", "method": "elastic",
        "bolts": [{"grid": {"count": [2, 2], "spacing": [0.1, 0.1]}, "diameter": 0.02,
            "strength": {"shear": 1e5, "tension": 1e5}}]}]});
    // Members at node 4, with the arm from the node to the face and the local axes.
    let along = [0.6, 0.8, 0.0];
    let side = [0.8, -0.6, 0.0];
    let up = [0.0, 0.0, 1.0];
    let members = [
        (3, [-0.09, -0.12, 0.0], [along, up, side]),
        (4, [0.0, 0.0, -0.25], [up, along, [-0.8, 0.6, 0.0]]),
    ];
    let checks = members.map(|(id, ..)| {
        json!({"id": id.to_string(), "piece": "all", "node": 4, "member": id,
            "axes": {"x": [1, 0, 0], "y": [0, 1, 0]}, "strength": ["wind"]})
    });
    input["connection_design"]["checks"] = json!(checks);
    let document = solved(&input);
    let (mut force, mut moment) = ([0.0; 3], [0.0; 3]);
    for (check, (_, arm, axes)) in list(&document["connection_design"]).iter().zip(members) {
        let own = &check["governing"];
        let global = |v: [f64; 3]| {
            [0, 1, 2].map(|k| axes[0][k] * v[0] + axes[1][k] * v[1] + axes[2][k] * v[2])
        };
        let (f, m) = (global(three(&own["force"])), global(three(&own["moment"])));
        let turned = cross(arm, f);
        for k in 0..3 {
            force[k] += f[k];
            moment[k] += m[k] + turned[k];
        }
    }
    // The members give to the joint what the wind puts on it, with the opposite sign.
    for (k, load) in [9e3, -4e3, 12e3].into_iter().enumerate() {
        near(force[k], -load, 1e5);
        near(moment[k], 0.0, 1e5);
    }
}

/// Every state that a spectrum leaves possible, one by one: the three rows of each side with
/// both extremes of the shears and the torsion.
#[test]
fn a_spectrum_takes_every_state_that_can_act_at_once() {
    let mut input = parse(FIXTURE);
    let mass = |id: &str, node: u32, value: f64| {
        let values = ["Ux", "Uy", "Uz"].map(|dof| json!({"dof": dof, "value": value}));
        json!({"id": id, "node": node, "values": values})
    };
    input["model"]["masses"] = json!([mass("m3", 3, 6e3), mass("m4", 4, 9e3)]);
    input["combinations"] = json!([]);
    let spectrum = json!([{"pairs": [[0.0, 3.0], [0.1, 7.5], [0.5, 7.5], [1.0, 3.75],
        [4.0, 0.5]], "units": "periodSecondsAccelerationMetersPerSecondSquared",
        "damping": 0.05, "interpolation": "linear", "extrapolation": "error"}]);
    input["analyses"] = json!([{"method": "responseSpectrum", "options": {"mode_count": 4,
        "mass_kind": "lumped", "modal_combination": "cqc", "directional_combination": "srss",
        "directional_factors": [1.0, 1.0],
        "directions": [
            {"direction": [1.0, 0.0, 0.0], "residual_acceleration": 3.0, "spectra": spectrum},
            {"direction": [0.0, 1.0, 0.0], "residual_acceleration": 3.0, "spectra": spectrum}],
        "combinations": [
            {"id": "D+E", "static_loads": [{"case": "dead", "factor": 1.2}], "spectrum_factor": 1.0},
            {"id": "0.9D+E", "static_loads": [{"case": "dead", "factor": 0.9}],
                "spectrum_factor": 1.0}]}}]);
    let names = json!(["D+E", "0.9D+E"]);
    let check = |id: &str, piece: &str, extra: Value| {
        let mut check = json!({"id": id, "piece": piece, "strength": names});
        for (key, value) in extra.as_object().unwrap() {
            check[key] = value.clone();
        }
        check
    };
    input["connection_design"]["checks"] = json!([
        check(
            "group",
            "bracket",
            json!({"node": 4, "member": 3, "view": "side"})
        ),
        check("base", "pinned base", json!({"node": 1, "member": 1}))
    ]);
    let document = solved(&input);
    let mut group = Vec::new();
    let mut base = Vec::new();
    for combination in list(&document["seismic_combinations"]) {
        let name = combination["id"].as_str().unwrap();
        let both = ["maximum", "minimum"].map(|side| &combination[side]);
        let station = |c: &Value, member: u32, last: bool| {
            let mut all = list(&c["members"]).iter();
            let stations = all.find(|m| m["id"] == member).unwrap();
            let stations = list(&stations["stations"]);
            stations[if last { stations.len() - 1 } else { 0 }].clone()
        };
        for own in both {
            for k in 0..3 {
                let row = three(&station(own, 1, false)["concurrent"][k]);
                base.push(json!({"id": format!("{name} {}", base.len()),
                    "force": [0, 0, row[0]], "moment": [-row[2], row[1], 0]}));
                let row = three(&station(own, 3, true)["concurrent"][k]);
                for (a, b, c) in (0..8).map(|i| (i & 1, i >> 1 & 1, i >> 2 & 1)) {
                    let shear = |side: usize, place: usize| {
                        number(&station(both[side], 3, true)["forces_local"][place])
                    };
                    let (vy, vz, t) = (shear(a, 1), shear(b, 2), shear(c, 3));
                    group.push(json!({"id": format!("{name} {}", group.len()),
                        "force": [row[0], -vy, vz], "moment": [t, -row[1], row[2]]}));
                }
            }
        }
    }
    for (index, (kind, piece, actions)) in [
        ("groups", "bracket", group),
        ("base_plates", "pinned base", base),
    ]
    .into_iter()
    .enumerate()
    {
        let hand = by_hand(&input, kind, piece, actions);
        let found = &document["connection_design"][index]["governing"];
        near(
            number(&found["utilization"]),
            number(&hand["utilization"]),
            1.0,
        );
        let from = found["from"].as_str().unwrap();
        assert!(
            hand["action"]
                .as_str()
                .unwrap()
                .starts_with(&format!("{from} ")),
            "{hand}"
        );
    }
}

/// The peaks of a history act at once; its extremes do not.
#[test]
fn a_history_uses_its_peaks() {
    let mut input = parse(include_str!("../fixtures/input/valid/time-history.json"));
    let pieces = &parse(FIXTURE)["connection_design"]["pieces"]["base_plates"];
    let node = input["model"]["supports"][0]["node"].clone();
    input["connection_design"] = json!({"pieces": {"base_plates": pieces}, "checks": [
        {"id": "base", "piece": "pinned base", "node": node, "strength": ["peak1"]}]});
    input["options"]["allow_experimental"] = json!(true);
    let document = solved(&input);
    let mut nodes = list(&case(&document, "peak1")["nodes"]).iter();
    let r = &nodes.find(|n| n["id"] == node).unwrap()["reactions"];
    let found = &document["connection_design"][0];
    let state = [&found["governing"], &found["unstable"]]
        .into_iter()
        .find(|s| s.is_object())
        .unwrap();
    assert_eq!(state["from"], "peak1");
    for k in 0..3 {
        near(number(&state["force"][k]), -number(&r[k]), 1e5);
        near(number(&state["moment"][k]), -number(&r[k + 3]), 1e5);
    }
    input["connection_design"]["checks"][0]["strength"] = json!(["maximum"]);
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert!(outcome.document.contains("do not act together"));
}

#[test]
fn mistakes_say_where_they_are() {
    let rejected = |change: &dyn Fn(&mut Value), code: &str, text: &str| {
        let mut input = parse(FIXTURE);
        change(&mut input);
        let report = format!("{:?}", validate(&input.to_string()));
        assert!(report.contains(code) && report.contains(text), "{report}");
    };
    let set = |i: usize, key: &'static str, value: Value| {
        move |d: &mut Value| d["connection_design"]["checks"][i][key] = value.clone()
    };
    rejected(
        &set(0, "piece", json!("none")),
        "ENG-E-0003",
        "check beam at 2: piece none",
    );
    rejected(
        &set(0, "member", json!(4)),
        "ENG-E-0010",
        "does not reach node 2",
    );
    rejected(&set(0, "strength", json!(["snow"])), "ENG-E-0003", "snow");
    rejected(
        &set(0, "beams", json!([3])),
        "ENG-E-0010",
        "only for a panel",
    );
    rejected(
        &|d| {
            let checks = d["connection_design"]["checks"].as_array_mut().unwrap();
            checks[2].as_object_mut().unwrap().remove("view");
        },
        "ENG-E-0003",
        "any plane",
    );
    rejected(&set(5, "node", json!(4)), "ENG-E-0010", "has no support");
    rejected(&set(9, "share", json!(1.5)), "ENG-E-0010", "`share`");
    rejected(
        &|d| {
            let piece = &mut d["connection_design"]["pieces"]["tees"][0];
            piece["actions"] = json!([{"id": "a", "force": 1.0}]);
        },
        "ENG-E-0010",
        "come from the analysis",
    );
    rejected(
        &|d| d["options"] = json!({}),
        "ENG-E-0013",
        "connection_design",
    );
}

/// The lists for the limits of steel joints take their forces with the same signs as the rest.
#[test]
fn sections_flanges_ties_and_webs_take_the_forces_of_a_member() {
    let mut input = parse(FIXTURE);
    let web = json!({"thickness": 0.01, "bearing": 0.02,
        "yielding": {"depth": 0.03, "slope": 2.5, "stress": 300e6}});
    for (list, piece) in [
        (
            "sections",
            json!({"id": "plate", "slabs": [[-0.15, 0.15, 0.012]], "web": 0.012,
                "eccentricity": 0.1,
                "gross": {"normal_stress": 225e6, "shear_stress": 135e6, "interaction": 2}}),
        ),
        (
            "column_flanges",
            json!({"id": "flange", "width": 0.3, "gage": 0.12, "rows": [0.55, 0.45],
                "thickness": 0.02, "stress": 300e6}),
        ),
        (
            "ties",
            json!({"id": "tie", "area": 3e-3, "stress": 225e6,
                "parts": [{"width": 0.2, "thickness": 0.015}]}),
        ),
        ("web_forces", json!({"id": "web", "web": web})),
    ] {
        input["connection_design"]["pieces"][list] = json!([piece]);
    }
    let names = ["1.4D", "1.2D+1.6W", "0.9D-1.6W"];
    let check = |piece: &str, node: u32, member: u32| json!({"id": piece, "piece": piece, "node": node, "member": member, "strength": names});
    input["connection_design"]["checks"] = json!([
        check("plate", 4, 3),
        check("flange", 2, 3),
        check("tie", 5, 6),
        check("web", 2, 3)
    ]);
    let document = solved(&input);
    type Read = fn(&Value) -> Value;
    let reads: [(&str, &str, Read); 4] = [
        ("sections", "plate", |c| {
            let [n, vy, .., mz] = section(c, 3, true);
            json!({"axial": n, "shear": vy, "moment": -mz})
        }),
        (
            "column_flanges",
            "flange",
            |c| json!({"moment": (-section(c, 3, false)[5]).max(0.0)}),
        ),
        ("ties", "tie", |c| json!({"force": section(c, 6, false)[0]})),
        (
            "web_forces",
            "web",
            |c| json!({"force": section(c, 3, false)[0]}),
        ),
    ];
    for (i, (kind, piece, read)) in reads.into_iter().enumerate() {
        let actions = names.map(|name| {
            let mut action = read(case(&document, name));
            action["id"] = json!(name);
            action
        });
        let hand = by_hand(&input, kind, piece, actions.to_vec());
        let found = &document["connection_design"][i]["governing"];
        near(
            number(&found["utilization"]),
            number(&hand["utilization"]),
            1.0,
        );
        assert!(number(&found["utilization"]) > 0.0, "{piece}");
        assert_eq!(found["from"], hand["action"], "{piece}");
        assert_eq!(found["limit"], hand["limit"], "{piece}");
    }
    // A joint of two members does not take the forces of one.
    input["connection_design"]["pieces"]["column_beams"] = json!([{"id": "J", "ratio": 1,
        "columns": [{"modulus": 4e-3, "area": 0.03, "stress": 345e6}]}]);
    input["connection_design"]["checks"] = json!([check("J", 2, 3)]);
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let text = parse(&outcome.document)["diagnostics"].to_string();
    assert!(text.contains("the method `connections`"), "{text}");
}
