//! Pieces of `connections` that take the forces of others, against hand calculations and against
//! the same document with the forces copied; see `provenance/ENG-CNX-004.md`.
use engine_api::{run, CancelToken, Status};
use serde_json::{json, Value};

fn run_lists(lists: Value) -> (bool, Value) {
    let mut input: Value =
        serde_json::from_str(include_str!("../fixtures/input/valid/connections.json")).unwrap();
    input["analyses"][0]["options"] = lists;
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let fine = matches!(outcome.status, Status::Ok | Status::Warning);
    (fine, serde_json::from_str(&outcome.document).unwrap())
}

#[track_caller]
fn solved(mut lists: Value) -> Value {
    lists["all_limits"] = json!(true);
    let (fine, mut document) = run_lists(lists);
    assert!(fine, "{document}");
    document["connections"].take()
}

#[track_caller]
fn refused(lists: Value) -> String {
    let (fine, document) = run_lists(lists);
    assert!(!fine, "{document}");
    document["diagnostics"].to_string()
}

fn number(value: &Value) -> f64 {
    value
        .as_f64()
        .unwrap_or_else(|| panic!("no number: {value}"))
}

#[track_caller]
fn near(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1e-6), "{a} is not {b}");
}

fn bolts(id: &str) -> Value {
    json!({"id": id, "method": "elastic", "bolts": [{"diameter": 0.02,
        "points": [[0.05, 0.1], [0.05, 0], [0.05, -0.1]], "strength": {"shear": 150e3, "tension": 200e3}}]})
}

fn hinge(sends: Value) -> Value {
    json!({"id": "beam", "distance": 0.4, "clear_span": 8, "column": 0.2,
        "hinge": {"modulus": 2e-3, "stress": 345e6, "factor": 1.2}, "sends": sends,
        "actions": [{"id": "sway", "load": 30e3}]})
}

fn flanges(sends: Value) -> Value {
    json!({"id": "flanges", "sharing": "flanges", "sends": sends, "section": {"depth": 0.5,
        "widths": [0.2, 0.2], "flanges": [0.02, 0.02], "web": 0.01}})
}

/// Every type of piece that can take a force.
fn takers() -> Value {
    let bolt =
        json!({"arm": 0.04, "edge": 0.05, "thickness": 0.02, "stress": 300e6, "backed": true});
    let with = |mut own: Value, id: &str| {
        own["id"] = json!(id);
        own
    };
    json!({
        "groups": [bolts("web bolts"), bolts("leg 1"), bolts("leg 2")],
        "ties": [{"id": "tie", "area": 4e-3, "stress": 300e6}],
        "sections": [{"id": "section", "slabs": [[-0.23, 0.23, 0.01]], "web": 0.01,
            "gross": {"normal_stress": 300e6, "shear_stress": 180e6, "interaction": 2}}],
        "web_forces": [{"id": "column web", "web": {"thickness": 0.02, "bearing": 0.02,
            "yielding": {"depth": 0.04, "slope": 2.5, "stress": 345e6}}}],
        "end_plates": [{"id": "end plate", "width": 0.25, "gage": 0.12, "flange": [0.46, 0.48],
            "outer": 0.53, "inner": [0.41], "thickness": 0.03, "stress": 300e6}],
        "column_flanges": [{"id": "column flange", "width": 0.3, "gage": 0.12,
            "rows": [0.55, 0.45], "thickness": 0.02, "stress": 300e6}],
        "joints": [{"id": "joint", "rows": [
            {"height": 0.24, "side": "tension",
                "components": [{"stiffness": 1e9, "strength": 5e6}]},
            {"height": -0.24, "side": "compression",
                "components": [{"stiffness": 1e9, "strength": 5e6}]},
            {"height": 0.24, "side": "compression",
                "components": [{"stiffness": 1e9, "strength": 5e6}]},
            {"height": -0.24, "side": "tension",
                "components": [{"stiffness": 1e9, "strength": 5e6}]}]}],
        "shear_plates": [{"id": "shear plate", "hinge": [0.06, 0], "groups": ["leg 1"]}],
        "double_angles": [{"id": "angles", "web_group": "leg 1", "support_group": "leg 2"}],
        "block_shears": [{"id": "block", "plate": {"size": [0.3, 0.2], "thickness": 0.02},
            "holes": [{"points": [[0.1, 0.05], [0.1, -0.05]], "hole": 0.022}],
            "direction": [1, 0], "tension": 400e6, "shear_net": 240e6, "shear_gross": 180e6}],
        "held_bolts": [with(bolt, "bolt")],
    })
}

/// Where each one goes: the sway pulls the top flange at one side and the bottom one at the
/// other.
#[test]
fn a_hinge_goes_through_the_flanges_to_the_column() {
    let mut lists = takers();
    lists["beam_hinges"] = json!([hinge(json!([
        {"part": "with_gravity", "to": ["flanges"]}]))]);
    lists["splices"] = json!([flanges(json!([
        {"part": "top", "to": ["tie", "column web"]},
        {"part": "bottom", "to": ["column web"], "factor": 0.5},
        {"part": "web", "to": ["web bolts"]}]))]);
    let found = solved(lists);
    // By hand: the hinge, the span between hinges, and the couple of the flanges.
    let moment = 1.2 * 345e6 * 2e-3;
    let shear = 2.0 * moment / 7.2 + 30e3 * 3.6;
    let face = moment + 0.4 * shear + 30e3 * 0.4 * 0.4 / 2.0;
    let flange = face / 0.48;
    let splice = &found["splices"][0]["actions"][0];
    assert_eq!(splice["piece"], "beam");
    assert_eq!(splice["part"], "with_gravity");
    assert_eq!(splice["action"], "sway");
    near(number(&splice["top"]), flange);
    near(number(&splice["bottom"]), -flange);
    near(number(&splice["web"]["shear"]), shear + 30e3 * 0.4);
    let tie = &found["ties"][0]["actions"][0];
    let used = flange / (4e-3 * 300e6);
    near(number(&tie["governing"]["utilization"]), used);
    let web = &found["web_forces"][0]["actions"];
    near(number(&web[0]["force"]), flange);
    near(number(&web[1]["force"]), -0.5 * flange);
    assert_eq!(web[1]["part"], "bottom");
    let bolt = &found["groups"][0]["actions"][0];
    assert_eq!(bolt["piece"], "flanges");
    let down: f64 = (0..3).map(|i| number(&bolt["bolts"][i][1])).sum();
    near(down, -(shear + 30e3 * 0.4));
    // The worst comes back to who sent it, also through the splice.
    let pieces = [&found["splices"][0], &found["beam_hinges"][0], &found];
    let most = pieces.map(|p| number(&p["governing"]["utilization"]));
    assert!(most[0] >= used && most == [most[0]; 3], "{most:?}");
    assert_eq!(
        pieces[0]["governing"]["piece"],
        pieces[1]["governing"]["piece"]
    );
    let row = &found["beam_hinges"][0]["actions"][0];
    near(number(&row["governing"]["utilization"]), most[0]);
}

/// The same document with the forces written by hand has the same rows.
#[test]
fn a_sent_force_is_the_same_as_a_copied_one() {
    let all = [
        "web bolts",
        "tie",
        "section",
        "column web",
        "end plate",
        "column flange",
        "joint",
        "shear plate",
        "angles",
        "block",
        "bolt",
    ];
    let mut lists = takers();
    lists["beam_hinges"] = json!([hinge(json!([{"part": "with_gravity", "to": all},
        {"part": "against_gravity", "to": all}]))]);
    let mut section = flanges(json!([{"part": "top", "to": all}]));
    section["sharing"] = json!("elastic");
    section["actions"] = json!([{"id": "pull", "axial": 300e3, "moment": 100e3}]);
    lists["splices"] = json!([section]);
    let sent = solved(lists);
    let sides = &sent["beam_hinges"][0]["actions"][0];
    let side = |name: &str, sign: f64| {
        let of = |key: &str| sign * number(&sides[name][key]);
        [0.0, of("face_shear"), of("face_moment")]
    };
    let top = number(&sent["splices"][0]["actions"][0]["top"]);
    let loads = [
        side("with_gravity", 1.0),
        side("against_gravity", -1.0),
        [top, 0.0, 0.0],
    ];
    let own = |list: &str, [n, v, m]: [f64; 3]| match list {
        "groups" => json!({"force": [n, -v, 0], "moment": [0, 0, -m]}),
        "sections" => json!({"axial": n, "shear": v, "moment": m}),
        "joints" => json!({"axial": n, "moment": m}),
        "end_plates" | "column_flanges" => json!({"moment": m.max(0.0)}),
        "shear_plates" | "double_angles" => json!({"force": [n, -v]}),
        "held_bolts" => json!({"force": n.max(0.0)}),
        _ => json!({"force": n}),
    };
    let mut copied = takers();
    let ids = ["sway", "sway 2", "pull"];
    for (list, pieces) in copied.as_object_mut().unwrap() {
        let mine = |p: &&mut Value| all.iter().any(|id| p["id"] == *id);
        for piece in pieces.as_array_mut().unwrap().iter_mut().filter(mine) {
            let actions = loads.iter().zip(ids).map(|(load, id)| {
                let mut action = own(list, *load);
                action["id"] = json!(id);
                action
            });
            piece["actions"] = actions.collect();
        }
    }
    let copied = solved(copied);
    let mut compared = 0;
    for list in takers().as_object().unwrap().keys() {
        for (a, b) in sent[list]
            .as_array()
            .unwrap()
            .iter()
            .zip(copied[list].as_array().unwrap())
        {
            for (k, (a, b)) in a["actions"]
                .as_array()
                .unwrap()
                .iter()
                .zip(b["actions"].as_array().unwrap())
                .enumerate()
            {
                let (mut a, mut b) = (a.clone(), b.clone());
                if ["leg 1", "leg 2"].iter().all(|leg| a["piece"] != *leg) && list != "groups" {
                    assert_eq!(a["piece"], if k < 2 { "beam" } else { "flanges" }, "{list}");
                }
                for row in [&mut a, &mut b] {
                    let row = row.as_object_mut().unwrap();
                    for key in ["piece", "part", "left_out", "action"] {
                        row.remove(key);
                    }
                    if let Some(limit) = row.get_mut("governing") {
                        limit["action"] = json!("");
                    }
                }
                assert_eq!(a, b, "{list} {k}");
                compared += 1;
            }
        }
    }
    assert_eq!(
        compared,
        11 * 3 + 3 * 3,
        "every piece and the groups of two of them"
    );
}

/// A piece says what it does not take, and the results of the input itself have no origin.
#[test]
fn a_piece_says_what_it_leaves_out() {
    let mut lists = takers();
    lists["beam_hinges"] = json!([hinge(json!([{"part": "against_gravity", "factor": -1,
        "to": ["end plate", "tie", "section"]}]))]);
    lists["ties"][0]["actions"] = json!([{"id": "sway", "force": 1e3}]);
    let found = solved(lists);
    let side = &found["beam_hinges"][0]["actions"][0]["against_gravity"];
    let [shear, moment] = ["face_shear", "face_moment"].map(|k| number(&side[k]));
    let plate = &found["end_plates"][0]["actions"][0];
    assert_eq!(
        plate["left_out"],
        json!({"axial": 0.0, "shear": shear, "moment": 0.0})
    );
    let ties = &found["ties"][0]["actions"];
    assert!(ties[0].get("piece").is_none() && ties[0].get("left_out").is_none());
    assert_eq!(
        ties[1]["left_out"],
        json!({"axial": 0.0, "shear": shear, "moment": moment})
    );
    let section = &found["sections"][0]["actions"][0];
    assert!(section.get("left_out").is_none());
    near(number(&section["moment"]), moment);
}

#[test]
fn a_panel_takes_the_moments_of_two_hinges() {
    let panel = |more: Value| {
        let mut own = json!({"id": "zone", "width": 0.4, "height": 0.5, "thickness": 0.02,
            "shear_modulus": 80e9, "yield_stress": 345e6, "beams": ["beam", "beam"],
            "actions": [{"id": "sway", "moments": [10e3, 0], "column_shear": 50e3}]});
        for (key, value) in more.as_object().unwrap() {
            own[key] = value.clone();
        }
        json!({"beam_hinges": [hinge(json!([]))], "panels": [own]})
    };
    let found = solved(panel(json!({})));
    let sides = &found["beam_hinges"][0]["actions"][0];
    let sum = ["with_gravity", "against_gravity"].map(|s| number(&sides[s]["face_moment"]));
    let shear = (sum[0] + sum[1] + 10e3) / 0.5 - 50e3;
    near(
        number(&found["panels"][0]["actions"][0]["shear"]).abs(),
        shear,
    );
    let text = refused(panel(json!({"beams": ["none"]})));
    assert!(text.contains("beam hinge none is missing"), "{text}");
}

#[test]
fn mistakes_in_what_a_piece_sends_say_what_to_change() {
    let with = |sends: Value| {
        let mut lists = takers();
        let mut other = flanges(json!([]));
        other["id"] = json!("other");
        let mut own = flanges(sends);
        own["actions"] = json!([{"id": "pull", "axial": 300e3}]);
        lists["splices"] = json!([own, other]);
        lists["beam_hinges"] = json!([hinge(json!([]))]);
        lists
    };
    for (sends, says) in [
        (
            json!([{"part": "top", "to": ["none"]}]),
            "piece none is missing",
        ),
        (
            json!([{"part": "top", "to": ["other"]}]),
            "cannot send to another one",
        ),
        (
            json!([{"part": "top", "to": ["beam"]}]),
            "takes no force of `sends`",
        ),
        (
            json!([{"part": "top", "to": ["tie"], "factor": 0}]),
            "other than 0",
        ),
    ] {
        let text = refused(with(sends));
        assert!(text.contains(says), "{text}");
        assert!(text.contains("splice flanges"), "{text}");
    }
}

/// In a structure, the pieces that a splice loads come with it, and with their own groups.
#[test]
fn a_splice_of_a_structure_brings_who_takes_its_forces() {
    let text = include_str!("../fixtures/input/valid/connection-design.json");
    let mut input: Value = serde_json::from_str(text).unwrap();
    let names = ["1.4D", "1.2D+1.6W", "0.9D-1.6W"];
    let more = takers();
    let pieces = &mut input["connection_design"]["pieces"];
    pieces["all_limits"] = json!(true);
    pieces["ties"] = more["ties"].clone();
    pieces["shear_plates"] = more["shear_plates"].clone();
    let groups = pieces["groups"].as_array_mut().unwrap();
    groups.extend(["leg 1", "near", "far"].map(bolts));
    pieces["shear_plates"][0]["through"] = json!({"faces": [0, -0.3], "groups": ["near", "far"]});
    pieces["splices"] = json!([flanges(json!([{"part": "top", "to": ["tie"]},
        {"part": "web", "to": ["shear plate"]}]))]);
    input["connection_design"]["checks"] = json!([{"id": "own", "piece": "flanges", "node": 4,
        "member": 3, "strength": names}]);
    let solve = |input: &Value| -> Value {
        let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
        let fine = matches!(outcome.status, Status::Ok | Status::Warning);
        assert!(fine, "{}", outcome.document);
        serde_json::from_str(&outcome.document).unwrap()
    };
    let document = solve(&input);
    let check = &document["connection_design"][0];
    let own = &document["connections"]["splices"][0]["actions"][0];
    let tie = &document["connections"]["ties"][0]["actions"][0];
    assert_eq!(tie["piece"], "flanges");
    near(
        number(&tie["limits"][0]["demand"]),
        number(&own["top"]).abs(),
    );
    let mut used = vec![(tie, "tie")];
    for (group, id) in document["connections"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| ["leg 1", "near", "far"].map(|id| (g, id)))
        .filter(|(g, id)| g["id"] == *id)
    {
        assert_eq!(group["actions"][0]["piece"], "shear plate");
        used.push((&group["actions"][0], id));
    }
    assert_eq!(used.len(), 4);
    let of = |row: &Value| number(&row["governing"]["utilization"]);
    used.sort_by(|a, b| of(b.0).total_cmp(&of(a.0)));
    near(number(&check["governing"]["utilization"]), of(used[0].0));
    assert_eq!(check["governing"]["piece"], used[0].1);
    let listed = check["limits"].as_array().unwrap();
    for piece in ["tie", "leg 1", "near", "far"] {
        for name in names {
            assert!(
                listed
                    .iter()
                    .any(|l| l["piece"] == piece && l["from"] == name),
                "{piece}"
            );
        }
    }
    // A panel that waits for hinges has none in a structure.
    input["connection_design"]["pieces"] = json!({"beam_hinges": [hinge(json!([]))], "panels": [
        {"id": "flanges", "width": 0.4, "height": 0.5, "thickness": 0.02, "shear_modulus": 80e9,
            "yield_stress": 345e6, "beams": ["beam"]}]});
    input["connection_design"]["pieces"]["beam_hinges"][0]["actions"] = json!([]);
    input["connection_design"]["checks"] = json!([{"id": "own", "piece": "flanges", "node": 2,
        "beams": [3], "strength": names}]);
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert!(
        outcome.document.contains("the method `connections`"),
        "{}",
        outcome.document
    );
}

/// A member in I under all six forces, with bolts in both flanges and in the web: the forces of
/// every bolt balance those of the member.
#[test]
fn a_splice_balances_the_six_forces_of_a_member() {
    let flange = |id: &str| {
        json!({"id": id, "method": "elastic", "bolts": [{"diameter": 0.02,
            "grid": {"count": [3, 2], "spacing": [0.07, 0.11], "center": [0.12, 0]},
            "strength": {"shear": 150e3}}]})
    };
    // Flanges that differ, so that nothing cancels: x along the member, y up, z to the right.
    let (depth, tops, lows) = (0.42, [0.22, 0.018], [0.16, 0.012]);
    let own = json!({"id": "splice", "sharing": "elastic", "lateral": true, "web_group": "web",
        "section": {"depth": depth, "widths": [tops[0], lows[0]], "flanges": [tops[1], lows[1]],
            "web": 0.01},
        "sends": [{"part": "top", "to": ["top"]}, {"part": "bottom", "to": ["bottom"]}],
        "actions": [{"id": "all", "axial": 200e3, "shear": 90e3, "moment": 70e3,
            "lateral_shear": 25e3, "lateral_moment": 6e3, "torsion": 3e3}]});
    let found = solved(
        json!({"groups": [flange("top"), flange("bottom"), bolts("web")],
        "splices": [own]}),
    );
    let row = &found["splices"][0]["actions"][0];
    let areas = [tops[0] * tops[1], lows[0] * lows[1]];
    let heights = [(depth - tops[1]) / 2.0, (lows[1] - depth) / 2.0];
    let clear = depth - tops[1] - lows[1];
    let middle = (lows[1] - tops[1]) / 2.0;
    let center = (areas[0] * heights[0] + areas[1] * heights[1] + 0.01 * clear * middle)
        / (areas[0] + areas[1] + 0.01 * clear);
    // Place and force of each bolt in space, with the plane of each group seen from above or from
    // the right side: the y of a flange goes along −z.
    let mut force = [0.0; 3];
    let mut moment = [0.0; 3];
    for (i, id) in ["top", "bottom", "web"].into_iter().enumerate() {
        let groups = found["groups"].as_array().unwrap();
        let group = groups.iter().find(|g| g["id"] == id).unwrap();
        let forces = group["actions"][0]["bolts"].as_array().unwrap();
        for (k, bolt) in forces.iter().enumerate() {
            let [u, v] = [number(&bolt[0]), number(&bolt[1])];
            let (at, f) = if i < 2 {
                let (column, line) = (k % 3, k / 3);
                let across = 0.11 * (line as f64 - 0.5);
                let x = 0.12 + 0.07 * (column as f64 - 1.0);
                ([x, heights[i] - center, -across], [u, 0.0, -v])
            } else {
                (
                    [0.05, middle - center + 0.1 * (1.0 - k as f64), 0.0],
                    [u, v, 0.0],
                )
            };
            for a in 0..3 {
                let (b, c) = ((a + 1) % 3, (a + 2) % 3);
                force[a] += f[a];
                moment[a] += at[b] * f[c] - at[c] * f[b];
            }
        }
    }
    let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-4, "{a} is not {b}");
    close(force[0], 200e3);
    close(force[1], -90e3);
    close(force[2], 25e3);
    close(moment[0], 3e3);
    // A moment that pulls −z turns against y, and one that pulls the top, against z.
    close(moment[1], -6e3);
    close(moment[2], -70e3);
    // The flanges share the moment about the web by their inertias, t b³/12.
    let inertia = |[b, t]: [f64; 2]| t * b * b * b;
    let share = inertia(tops) / (inertia(tops) + inertia(lows));
    near(number(&row["flanges"][0]["moment"]), 6e3 * share);
    near(number(&row["flanges"][0]["axial"]), number(&row["top"]));
}

/// An I of equal flanges: half of the shear each, and the torsion as a couple. The plates of a
/// flange are a section with the three forces, and the ends that touch press at one edge.
#[test]
fn a_flange_plate_and_the_contact_see_the_weak_axis() {
    let lists = |more: Value| {
        let mut own = flanges(json!([{"part": "top", "to": ["plate"]}]));
        own["sharing"] = json!("elastic");
        own["lateral"] = json!(true);
        own["actions"] = json!([{"id": "push", "axial": -500e3, "lateral_shear": 40e3,
            "lateral_moment": -12e3, "torsion": 4.8e3}]);
        for (key, value) in more.as_object().unwrap() {
            own[key] = value.clone();
        }
        json!({"splices": [own], "sections": [{"id": "plate", "slabs": [[-0.1, 0.1, 0.025]],
            "web": 0.025, "gross": {"normal_stress": 300e6, "shear_stress": 180e6}}]})
    };
    let contact = json!({"contact": {"stress": 400e6, "share": 0.4}});
    let found = solved(lists(contact));
    let area = 2.0 * 0.004 + 0.46 * 0.01;
    let top = -500e3 * 0.004 / area;
    let row = &found["sections"][0]["actions"][0];
    near(number(&row["axial"]), 0.4 * top);
    near(number(&row["shear"]), 20e3 + 4.8e3 / 0.48);
    near(number(&row["moment"]), -6e3);
    let limits = found["splices"][0]["actions"][0]["limits"]
        .as_array()
        .unwrap();
    let edge = 6.0 * 6e3 / (0.02 * 0.2 * 0.2);
    near(number(&limits[0]["demand"]), 500e3 / area + edge);
    let normal = 0.4 * -top / (0.2 * 0.025) + 6.0 * 6e3 / (0.025 * 0.04);
    near(number(&row["limits"][1]["demand"]), normal);
    let text = refused(lists(json!({"lateral": false})));
    assert!(text.contains("need `lateral`"), "{text}");
    let text = refused(lists(json!({"flange_strengths": [1e6, 1e6]})));
    assert!(text.contains("also send `top` and `bottom`"), "{text}");
}

/// The end of a member of a structure in space gives all six forces to a splice that asks.
#[test]
fn a_splice_of_a_structure_takes_the_weak_axis_when_it_asks() {
    let text = include_str!("../fixtures/input/valid/connection-design.json");
    let mut input: Value = serde_json::from_str(text).unwrap();
    let mut own = flanges(json!([{"part": "top", "to": ["plate"]},
        {"part": "bottom", "to": ["plate"]}]));
    let names = ["1.4D", "1.2D+1.6W", "0.9D-1.6W"];
    let solve = |input: &Value| -> Value {
        let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
        let fine = matches!(outcome.status, Status::Ok | Status::Warning);
        assert!(fine, "{}", outcome.document);
        serde_json::from_str(&outcome.document).unwrap()
    };
    input["connection_design"]["checks"] = json!([{"id": "own", "piece": "flanges", "node": 2,
        "member": 3, "strength": names}]);
    let more = json!([{"id": "plate", "slabs": [[-0.1, 0.1, 0.025]], "web": 0.025,
        "gross": {"normal_stress": 300e6, "shear_stress": 180e6}}]);
    input["connection_design"]["pieces"]["sections"] = more;
    input["connection_design"]["pieces"]["splices"] = json!([own]);
    let left = solve(&input)["connection_design"][0]["left_out"].take();
    let largest = ["force", "moment"].map(|k| [0, 1, 2].map(|i| number(&left[k][i])));
    assert!(largest[0][2] > 0.0 && largest[1][1] > 0.0, "{left}");
    own["lateral"] = json!(true);
    input["connection_design"]["pieces"]["splices"] = json!([own]);
    let document = solve(&input);
    let check = &document["connection_design"][0];
    assert!(check.get("left_out").is_none(), "{check}");
    let state = &check["governing"];
    let of = |key: &str, i: usize| number(&state[key][i]);
    let row = &document["connections"]["splices"][0]["actions"][0];
    let sum = |key: &str| [0, 1].map(|i| number(&row["flanges"][i][key]));
    let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} is not {b}");
    let shears = sum("shear");
    close(shears[0] + shears[1], of("force", 2));
    close(0.24 * (shears[0] - shears[1]), of("moment", 0));
    let moments = sum("moment");
    close(moments[0] + moments[1], -of("moment", 1));
}
