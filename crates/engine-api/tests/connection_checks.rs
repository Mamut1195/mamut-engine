//! Checks of `connections` on webs, plates, tubes, and hinges, against hand calculations; see
//! `provenance/ENG-CNX-003.md`.
use engine_api::{run, CancelToken, Status};
use engine_core::math;
use serde_json::{json, Value};

fn run_lists(lists: Value) -> (bool, Value) {
    let mut input: Value =
        serde_json::from_str(include_str!("../fixtures/input/valid/connections.json")).unwrap();
    input["analyses"][0]["options"] = lists;
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let fine = matches!(outcome.status, Status::Ok | Status::Warning);
    (fine, serde_json::from_str(&outcome.document).unwrap())
}

/// Runs some lists with every limit, and gives `connections`.
#[track_caller]
fn solved(mut lists: Value) -> Value {
    lists["all_limits"] = json!(true);
    let (fine, mut document) = run_lists(lists);
    assert!(fine, "{document}");
    document["connections"].take()
}

/// What the error of a wrong input says.
#[track_caller]
fn refused(lists: Value) -> String {
    let (fine, document) = run_lists(lists);
    assert!(!fine, "{document}");
    document["diagnostics"].to_string()
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1e-6), "{a} is not {b}");
}

/// Demand, strength, and unit of a limit of a row.
#[track_caller]
fn has(row: &Value, name: &str, [demand, strength]: [f64; 2], unit: &str) {
    let mut all = row["limits"].as_array().unwrap().iter();
    let found = all.find(|l| l["limit"] == name);
    let found = found.unwrap_or_else(|| panic!("no {name} in {row}"));
    near(found["demand"].as_f64().unwrap(), demand);
    near(found["strength"].as_f64().unwrap(), strength);
    assert_eq!(found["unit"], unit);
}

fn rule() -> Value {
    json!({"curve": {"kind": "points", "points": [[0, 0.5]]},
        "factors": {"yield_stress": 1, "stiffness": 1, "strength": 1}})
}

#[test]
fn a_flange_force_meets_the_web_the_flange_and_their_plates() {
    let web = json!({"thickness": 0.01, "bearing": 0.02,
        "yielding": {"depth": 0.03, "slope": 2.5, "stress": 300e6},
        "crippling": {"coefficient": 1, "slope": 0, "offset": 0, "exponent": 1, "flange": 0.01,
            "depth": 0.4, "modulus": 200e9, "stress": 200e6},
        "buckling": {"height": 0.4, "modulus": 200e9, "stress": 200e6, "coefficient": 20},
        "flange": {"strength": 320e3}});
    let mut helped = web.clone();
    helped["stiffeners"] = json!({"count": 2, "width": 0.1, "thickness": 0.012, "length": 0.3,
        "clip": 0.02, "stress": 250e6, "shear_stress": 150e6,
        "flange_weld": {"throat": 0.005, "strength": 200e6},
        "web_weld": {"throat": 0.004, "strength": 200e6},
        "buckling": {"strip": 0.25, "length": 0.3, "modulus": 200e9, "stress": 250e6,
            "rule": rule()}});
    let mut least = helped.clone();
    least["stiffeners"]["least"] = json!(500e3);
    let actions = json!([{"id": "push", "force": -400e3}, {"id": "pull", "force": 400e3},
        {"id": "turn", "force": 0, "moment": 1e3}]);
    let found = solved(json!({"web_forces": [
        {"id": "bare", "web": web, "actions": actions},
        {"id": "helped", "web": helped, "actions": actions},
        {"id": "least", "web": least, "actions": [{"id": "small", "force": 10e3}]}]}));
    let bare = &found["web_forces"][0];
    // 0.17 m of web; 1e-4 √(200e9·200e6) = 632 kN; 20·1e-6·√(4e19)/0.4 = 316 kN.
    let root = math::sqrt(4e19);
    let (yielding, crippling, buckling) = (510e3, 1e-4 * root, 20e-6 * root / 0.4);
    near(bare["yielding"].as_f64().unwrap(), yielding);
    let (push, pull) = (&bare["actions"][0], &bare["actions"][1]);
    has(push, "web_yielding", [400e3, yielding], "N");
    has(push, "web_crippling", [400e3, crippling], "N");
    has(push, "web_buckling", [400e3, buckling], "N");
    assert_eq!(push["governing"]["limit"], "web_buckling");
    has(pull, "flange_bending", [400e3, 320e3], "N");
    assert!(!pull["limits"].to_string().contains("crippling"));
    // 1 kN·m over 20 mm: 200 kN, that push one half and pull the other.
    let turn = &bare["actions"][2];
    has(turn, "web_buckling", [200e3, buckling], "N");
    has(turn, "flange_bending", [200e3, 320e3], "N");
    // The plates take what passes the weakest limit.
    let push = &found["web_forces"][1]["actions"][0];
    let rest = 400e3 - buckling;
    near(push["stiffener_force"].as_f64().unwrap(), rest);
    has(
        push,
        "stiffener_flange",
        [rest, 2.0 * 0.08 * 0.012 * 250e6],
        "N",
    );
    has(
        push,
        "stiffener_web",
        [rest, 2.0 * 0.26 * 0.012 * 150e6],
        "N",
    );
    has(push, "stiffener_flange_weld", [rest / 0.32, 1e6], "N/m");
    has(push, "stiffener_web_weld", [rest / 1.04, 0.8e6], "N/m");
    // The curve leaves one half of the yield load of 2·1200 + 2500 mm².
    has(
        push,
        "stiffener_buckling",
        [rest, 0.5 * 4900e-6 * 250e6],
        "N",
    );
    assert_eq!(push["governing"]["limit"], "stiffener_flange_weld");
    let pull = &found["web_forces"][1]["actions"][1];
    has(
        pull,
        "stiffener_flange",
        [80e3, 2.0 * 0.08 * 0.012 * 250e6],
        "N",
    );
    assert!(!pull["limits"].to_string().contains("stiffener_buckling"));
    let small = &found["web_forces"][2]["actions"][0];
    near(small["stiffener_force"].as_f64().unwrap(), 500e3);
}

#[test]
fn a_column_flange_is_stronger_with_a_plate() {
    let flange = json!({"id": "bare", "width": 0.3, "gage": 0.12, "rows": [0.55, 0.45],
        "thickness": 0.02, "stress": 300e6, "actions": [{"id": "sway", "moment": 100e3}]});
    let mut held = flange.clone();
    held["id"] = json!("held");
    held["stiffener"] = json!([0.49, 0.51]);
    let mut ends = held.clone();
    ends["id"] = json!("at the end");
    ends["end"] = json!(0.6);
    let found = solved(json!({"column_flanges": [flange, held, ends]}));
    let of = |i: usize| found["column_flanges"][i]["strength"].as_f64().unwrap();
    assert!(of(1) > 1.1 * of(0) && of(2) < of(1));
    let row = &found["column_flanges"][0]["actions"][0];
    has(row, "flange_bending", [100e3, of(0)], "N·m");
}

#[test]
fn mistakes_in_a_web_say_what_to_change() {
    let web = |more: Value| {
        let mut web = json!({"thickness": 0.01, "bearing": 0});
        for (key, value) in more.as_object().unwrap() {
            web[key] = value.clone();
        }
        json!({"web_forces": [{"id": "W", "web": web,
            "actions": [{"id": "a", "force": 1, "moment": 1}]}]})
    };
    let yielding = json!({"depth": 0.03, "slope": 2.5, "stress": 300e6});
    for (more, says) in [
        (json!({}), "something to compare"),
        (json!({"end": 0.1, "yielding": yielding}), "`end_zone`"),
        (json!({"yielding": yielding}), "`bearing` length"),
        (json!({"flange": {"coefficient": 6}}), "`flange` needs"),
        (
            json!({"buckling": {"height": 0.3, "modulus": 2e11, "stress": 3e8, "poisson": 0.3}}),
            "`poisson`, `width`, and `rule`",
        ),
    ] {
        let text = refused(web(more));
        assert!(
            text.contains(says) && text.contains("web force W"),
            "{text}"
        );
    }
}

#[test]
fn a_group_slips_and_breaks_the_metal_beside_its_welds() {
    let found = solved(json!({"groups": [
        {"id": "bolts", "method": "elastic",
            "bolts": [{"points": [[-0.05, 0], [0.05, 0]], "diameter": 0.02, "hole": 0.022,
                "slip": {"pretension": 142e3, "friction": 0.3, "surfaces": 1, "factor": 1.13,
                    "loss": 1}}],
            "plates": [{"size": [0.3, 0.2], "thickness": 0.01, "crushing": 1e9, "tearing": 5e8,
                "loaded": false, "slot": {"length": 0.05}}],
            "actions": [{"id": "a", "force": [60e3, 0, 40e3]}]},
        {"id": "welds", "method": "elastic",
            "welds": [{"path": [[0, -0.1], [0, 0.1]], "throat": 0.005, "strength": 220e6,
                "base": [{"thickness": 0.006, "strength": 180e6},
                    {"thickness": 0.01, "strength": 200e6}]}],
            "actions": [{"id": "a", "force": [0, 100e3, 0]}]}]}));
    let bolts = &found["groups"][0]["actions"][0];
    let strength = 1.13 * 0.3 * 142e3;
    has(bolts, "slip_shear", [30e3, strength], "N");
    has(bolts, "slip_tension", [20e3, 142e3], "N");
    has(bolts, "slip", [30e3 / strength + 20.0 / 142.0, 1.0], "1");
    // The first bolt has the other slot in front: 100 − 50 mm.
    has(bolts, "tearing", [30e3, 5e8 * 0.01 * 0.05], "N");
    let welds = &found["groups"][1]["actions"][0];
    has(welds, "weld", [500e3, 1.1e6], "N/m");
    has(welds, "base_metal", [500e3, 1.08e6], "N/m");
    assert_eq!(welds["governing"]["limit"], "base_metal");
    let parts = welds["limits"].as_array().unwrap().iter();
    let parts: Vec<_> = parts.filter_map(|l| l.get("plate")).collect();
    assert_eq!(parts, [0, 1]);
}

#[test]
fn a_whitmore_section_breaks_and_buckles() {
    let mut piece = json!({"id": "W", "direction": [-1, 0], "angle": 0,
        "plate": {"outline": [[0, 0], [0.6, 0], [0.6, 0.4], [0, 0.4]], "thickness": 0.01},
        "points": [[0.4, 0.15], [0.4, 0.25], [0.3, 0.15], [0.3, 0.25]], "stress": 250e6,
        "net": {"hole": 0.024, "stress": 300e6},
        "buckling": {"edges": [{"ends": [[0, 0], [0, 0.4]]}, {"ends": [[0, 0], [0.6, 0]]}],
            "lengths": "mean", "factor": 0.5, "modulus": 200e9, "stress": 250e6, "rule": rule()},
        "actions": [{"id": "pull", "force": 200e3}, {"id": "push", "force": -100e3}]});
    let found = solved(json!({"whitmore_sections": [piece]}));
    let own = &found["whitmore_sections"][0];
    near(own["free_length"].as_f64().unwrap(), 0.3);
    let (pull, push) = (&own["actions"][0], &own["actions"][1]);
    has(pull, "section", [200e3, 0.1 * 0.01 * 250e6], "N");
    has(
        pull,
        "net_section",
        [200e3, (0.1 - 0.048) * 0.01 * 300e6],
        "N",
    );
    has(push, "buckling", [100e3, 0.5 * 0.1 * 0.01 * 250e6], "N");
    assert_eq!(pull["governing"]["limit"], "net_section");
    assert_eq!(push["governing"]["limit"], "buckling");
    // λ of a strip of 10 mm over 150 mm.
    let slenderness =
        0.15 / (0.01 / math::sqrt(12.0)) * math::sqrt(250e6 / 200e9) / std::f64::consts::PI;
    near(
        own["buckling"]["slenderness"].as_f64().unwrap(),
        slenderness,
    );
    piece.as_object_mut().unwrap().remove("buckling");
    let text = refused(json!({"whitmore_sections": [piece]}));
    assert!(text.contains("only with `buckling`"), "{text}");
}

#[test]
fn a_gusset_compares_its_edges_and_the_webs_behind() {
    let face = |length: f64, more: Value| {
        let mut face = json!({"length": length, "thickness": 0.01, "normal_stress": 225e6,
            "shear_stress": 150e6, "interaction": 2});
        for (key, value) in more.as_object().unwrap() {
            face[key] = value.clone();
        }
        face
    };
    let web = |bearing: f64| {
        json!({"thickness": 0.009, "bearing": bearing,
            "yielding": {"depth": 0.03, "slope": 2.5, "stress": 345e6},
            "crippling": {"coefficient": 0.6, "slope": 3, "offset": 0, "exponent": 1.5,
                "flange": 0.015, "depth": 0.4, "modulus": 200e9, "stress": 345e6}})
    };
    let group = |id: &str| {
        json!({"id": id, "method": "elastic", "bolts": [{"points": [[0.15, 0]], "diameter": 0.02,
            "strength": {"shear": 1e6}}]})
    };
    let gusset = json!({"id": "G", "beam": 0.2, "column": 0.15, "along_beam": 0.25,
        "along_column": 0.2, "angle": 0.8, "end_group": "end",
        "beam_face": face(0.5, json!({})),
        "column_face": face(0.4, json!({"distribution": "plastic"})),
        "beam_web": web(0.5), "column_web": web(0.4),
        "actions": [{"id": "pull", "force": 500e3, "shift": 40e3},
            {"id": "with beam", "force": -500e3, "beam_shear": 60e3, "beam_axial": 25e3}]});
    let found = solved(json!({"groups": [group("end")], "gussets": [gusset]}));
    let rows = &found["gussets"][0]["actions"];
    let (row, push) = (&rows[0], &rows[1]);
    let of = |row: &Value, on: &str, k: usize| row[on]["force"][k].as_f64().unwrap();
    let moment = row["on_beam"]["moment"][2].as_f64().unwrap();
    near(moment, 40e3 * 0.25);
    let normal = of(row, "on_beam", 1).abs() / 0.005 + moment * 6.0 / (0.01 * 0.25);
    let shear = of(row, "on_beam", 0).abs() / 0.005;
    has(row, "beam_face_normal", [normal, 225e6], "Pa");
    has(row, "beam_face_shear", [shear, 150e6], "Pa");
    let used = math::hypot(normal / 225e6, shear / 150e6);
    has(row, "beam_face", [used, 1.0], "1");
    has(
        row,
        "column_face_normal",
        [of(row, "on_column", 0).abs() / 0.004, 225e6],
        "Pa",
    );
    // The web takes the worse half of the force and its moment over the whole length.
    let web = of(row, "on_beam", 1) + 4.0 * moment / 0.5;
    has(row, "web_yielding", [web, 0.65 * 0.009 * 345e6], "N");
    let pushed = push["limits"].as_array().unwrap().iter();
    let pushed: Vec<_> = pushed.filter(|l| l["limit"] == "web_crippling").collect();
    assert_eq!(
        (pushed.len(), &pushed[0]["index"], &pushed[1]["index"]),
        (2, &json!(0), &json!(1))
    );
    // What the beam brings adds to what the brace does, and its group takes it.
    let brace = found["groups"][0]["actions"][1]["bolts"][0].clone();
    near(brace[0].as_f64().unwrap(), of(push, "beam_on_column", 0));
    let alone = -of(row, "beam_on_column", 0);
    let shift_free = of(push, "beam_on_column", 0) - 25e3;
    near(shift_free, alone);
    near(
        of(push, "beam_on_column", 1) + 60e3,
        -(of(row, "beam_on_column", 1) + 40e3),
    );
}

#[test]
fn plates_and_coped_webs_lose_their_holes_and_buckle() {
    // The plate of the last section of a tab, with three holes, and a coped web.
    let net = json!({"holes": [[-0.087, -0.063, 0.01], [-0.012, 0.012, 0.01], [0.063, 0.087, 0.01]],
        "normal_stress": 300e6, "shear_stress": 180e6, "interaction": 2});
    let buckling = |edges: [&str; 2]| {
        json!({"length": 0.12, "thickness": 0.01, "edges": edges, "modulus": 200e9,
            "shear_modulus": 80e9, "stress": 250e6, "coefficient": 5,
            "rule": {"curve": {"kind": "exponential", "base": 0.658, "limit": 1.5,
                "elastic": 0.877},
                "factors": {"yield_stress": 1, "stiffness": 1, "strength": 0.9}}})
    };
    let found = solved(json!({
        "shear_plates": [{"id": "tab", "hinge": [0.1, 0],
            "sections": [{"at": [0.08, 0], "height": 0.3, "thickness": 0.01,
                "normal_stress": 225e6, "shear_stress": 150e6, "net": net,
                "buckling": buckling(["free", "free"])}],
            "actions": [{"id": "V", "force": [0, -120e3]}]}],
        "sections": [{"id": "cope", "slabs": [[0, 0.012, 0.18], [0.012, 0.3, 0.008]], "web": 0.008,
            "eccentricity": 0.15, "gross": {"normal_stress": 310e6, "shear_stress": 207e6},
            "buckling": {"length": 0.14, "range": [0.012, 0.3], "thickness": 0.008,
                "edges": ["free", "clamped"], "modulus": 200e9, "shear_modulus": 80e9,
                "stress": 345e6, "rule": rule()},
            "actions": [{"id": "V", "shear": -100e3}]}]}));
    let tab = &found["shear_plates"][0]["actions"][0];
    let cube = |v: f64| v * v * v;
    let inertia = 0.01 * (cube(0.3) - 3.0 * cube(0.024)) / 12.0 - 2.0 * 0.00024 * 0.005625;
    let moment = tab["sections"][0]["moment"].as_f64().unwrap().abs();
    near(moment, 120e3 * 0.02);
    has(
        tab,
        "net_section_normal",
        [moment * 0.15 / inertia, 300e6],
        "Pa",
    );
    has(
        tab,
        "net_section_shear",
        [120e3 / (0.01 * 0.228), 180e6],
        "Pa",
    );
    let buckled = tab["limits"].as_array().unwrap().iter();
    let buckled = buckled.filter(|l| l["limit"] == "buckling").count();
    assert_eq!(buckled, 1);
    let cope = &found["sections"][0];
    let row = &cope["actions"][0];
    near(row["moment"].as_f64().unwrap(), -15e3);
    near(cope["gross"]["shear_area"].as_f64().unwrap(), 0.008 * 0.3);
    has(row, "section_shear", [100e3 / 0.0024, 207e6], "Pa");
    // Sagging pushes the top, at the height of the web above the centroid.
    let centroid = cope["gross"]["centroid"].as_f64().unwrap();
    let inertia = cope["gross"]["inertia"].as_f64().unwrap();
    has(
        row,
        "section_normal",
        [15e3 * (0.3 - centroid) / inertia, 310e6],
        "Pa",
    );
    assert!(row["limits"].to_string().contains("buckling"));
}

#[test]
fn a_tie_has_a_net_area_and_a_lag() {
    let found = solved(json!({"ties": [
        {"id": "angles", "area": 3000e-6, "stress": 225e6, "net_stress": 300e6,
            "parts": [{"width": 0.1, "thickness": 0.01, "count": 2,
                "holes": [{"at": [0, 0.055], "size": 0.024}]}],
            "lag": {"eccentricity": 0.028, "length": 0.14},
            "actions": [{"id": "pull", "force": 400e3}]},
        {"id": "plate", "parts": [{"width": 0.2, "thickness": 0.016}], "stress": 225e6,
            "buckling": {"length": 0.065, "modulus": 200e9, "stress": 250e6, "rule": rule()},
            "actions": [{"id": "push", "force": -400e3}]},
        {"id": "tube", "area": 4000e-6, "net_stress": 300e6,
            "parts": [{"width": 0.013, "thickness": 0.009, "count": 2,
                "holes": [{"at": [0, 0.0065], "size": 0.0125}]}],
            "lag": {"tube": [0.1, 0.06], "length": 0.2},
            "actions": [{"id": "pull", "force": 400e3}]}]}));
    let of = |i: usize| &found["ties"][i];
    near(of(0)["net_area"].as_f64().unwrap(), 2520e-6);
    has(&of(0)["actions"][0], "gross_section", [400e3, 675e3], "N");
    has(
        &of(0)["actions"][0],
        "net_section",
        [400e3, 0.8 * 2520e-6 * 300e6],
        "N",
    );
    has(&of(1)["actions"][0], "gross_section", [400e3, 720e3], "N");
    has(&of(1)["actions"][0], "buckling", [400e3, 0.5 * 800e3], "N");
    let lag = 1.0 - 3900.0 / 160.0 / 200.0;
    near(of(2)["lag"].as_f64().unwrap(), lag);
    let strength = lag * (4000e-6 - 225e-6) * 300e6;
    has(&of(2)["actions"][0], "net_section", [400e3, strength], "N");
}

#[test]
fn a_block_can_have_slots_or_welds_and_a_splice_can_touch() {
    let plate = json!({"size": [0.4, 0.3], "thickness": 0.012});
    let block = |id: &str, more: Value| {
        let mut own = json!({"id": id, "plate": plate, "direction": [1, 0], "tension": 400e6,
            "shear_net": 240e6, "shear_gross": 150e6, "attached": [0, 2],
            "actions": [{"id": "a", "force": 100e3}]});
        for (key, value) in more.as_object().unwrap() {
            own[key] = value.clone();
        }
        own
    };
    let holes = json!([{"points": [[-0.05, 0.06], [-0.05, -0.06]], "hole": 0.022,
        "slot": {"length": 0.05}}]);
    let found = solved(json!({
        "block_shears": [block("welds", json!({"weld_ends": [[-0.05, 0.06], [-0.05, -0.06]]})),
            block("slots", json!({"holes": holes}))],
        "splices": [{"id": "S", "sharing": "elastic", "contact": {"stress": 400e6, "share": 0.25},
            "section": {"depth": 0.4, "widths": [0.2, 0.2], "flanges": [0.015, 0.015],
                "web": 0.01},
            "flange_strengths": [500e3, 500e3], "top_plates": [2e-3, 6e-3],
            "actions": [{"id": "a", "axial": -500e3, "moment": 100e3}]}]}));
    let strength = |i: usize| found["block_shears"][i]["strength"].as_f64().unwrap();
    near(strength(0), 0.012 * (0.12 * 400e6 + 0.5 * 150e6));
    let tension = 0.098 * 400e6;
    near(
        strength(1),
        0.012 * (tension + 2.0 * f64::min(0.225 * 240e6, 0.25 * 150e6)),
    );
    let text = refused(json!({"block_shears": [block("none", json!({}))]}));
    assert!(text.contains("`holes`, `weld_ends`, or both"), "{text}");
    // Stresses at the middle of each flange, from the whole section.
    let area = 2.0 * 0.003 + 0.0037;
    let inertia = 2.0 * 0.003 * 0.1925 * 0.1925 + 0.01 * 0.37 * 0.37 * 0.37 / 12.0;
    let stress = |y: f64| -500e3 / area + 100e3 * y / inertia;
    let row = &found["splices"][0]["actions"][0];
    let contact: Vec<_> = row["limits"].as_array().unwrap().iter().collect();
    let contact: Vec<_> = contact.iter().filter(|l| l["limit"] == "contact").collect();
    near(contact[0]["demand"].as_f64().unwrap(), 0.0);
    near(contact[1]["demand"].as_f64().unwrap(), -stress(-0.1925));
    near(contact[2]["demand"].as_f64().unwrap(), -stress(-0.185));
    let top = row["top"].as_f64().unwrap();
    near(top, 0.003 * stress(0.1925));
    near(
        row["bottom"].as_f64().unwrap(),
        0.25 * 0.003 * stress(-0.1925),
    );
    near(row["top_plates"][0].as_f64().unwrap(), top / 4.0);
    has(row, "top_flange", [top.abs(), 500e3], "N");
}

#[test]
fn a_tube_punches_and_its_walls_yield() {
    let mut face = json!({"id": "F", "width": 0.19, "face_width": 0.2, "patch": [0.08, 0.12],
        "offset": 0, "thickness": 0.01, "stress": 355e6,
        "chord": {"constant": 1, "linear": 0.3, "square": 0.3, "exponent": 1,
            "over_width": false, "free_in_tension": true},
        "punching": {"stress": 213e6, "coefficient": 10, "ratio": 1, "full_sides": 0},
        "branch": {"thickness": 0.005, "stress": 300e6, "coefficient": 10, "ratio": 0.8,
            "full_sides": 1},
        "side_walls": {"thickness": 0.01, "count": 2, "bearing": 0.12,
            "yielding": {"depth": 0.01, "slope": 2.5, "stress": 355e6}},
        "actions": [{"id": "push", "force": -60e3, "chord_stress": -0.5},
            {"id": "pull", "force": 60e3, "moments": [3e3, 0], "chord_stress": 0.9}]});
    let found = solved(json!({"tube_faces": [face]}));
    let own = &found["tube_faces"][0];
    let bending = own["force"].as_f64().unwrap();
    near(own["branch"].as_f64().unwrap(), 498e3);
    let (push, pull) = (&own["actions"][0], &own["actions"][1]);
    near(push["chord_factor"].as_f64().unwrap(), 0.775);
    near(pull["chord_factor"].as_f64().unwrap(), 1.0);
    has(push, "plate_force", [60e3, 0.775 * bending], "N");
    has(push, "plate", [60e3 / (0.775 * bending), 1.0], "1");
    // Two sides of 120 mm, and one half of the two of 80 mm.
    has(push, "punching", [60e3 / 0.32, 2.13e6], "N/m");
    has(push, "branch", [60e3, 498e3], "N");
    // Two walls, 0.12 + 5 · 0.01 long; a moment adds 4 M/N to one half.
    let walls = 2.0 * 0.01 * 0.17 * 355e6;
    has(push, "web_yielding", [60e3, walls], "N");
    has(pull, "web_yielding", [60e3 + 4.0 * 3e3 / 0.12, walls], "N");
    face["side_walls"]["bearing"] = json!(0);
    let text = refused(json!({"tube_faces": [face]}));
    assert!(text.contains("`bearing` length of `side_walls`"), "{text}");
    face.as_object_mut().unwrap().remove("side_walls");
    face.as_object_mut().unwrap().remove("chord");
    let text = refused(json!({"tube_faces": [face]}));
    assert!(text.contains("`chord_stress` needs `chord`"), "{text}");
}

#[test]
fn a_k_joint_takes_two_branches() {
    use std::f64::consts::FRAC_PI_4;
    let branch = |angle: f64| {
        json!({"size": [0.1, 0.1], "angle": angle,
            "walls": {"thickness": 0.005, "stress": 300e6, "coefficient": 10, "ratio": 1,
                "full_sides": 1}})
    };
    let mut lines = json!({"id": "lines", "width": 0.2, "thickness": 0.008, "stress": 350e6,
        "gap": 0.03, "branches": [branch(FRAC_PI_4), branch(3.0 * FRAC_PI_4)],
        "actions": [{"id": "a", "forces": [300e3, -300e3]}]});
    let mut fit = lines.clone();
    fit["id"] = json!("fit");
    fit["fit"] = json!({"coefficient": 9, "width_exponent": 1, "slenderness_exponent": 0.5});
    fit["chord"] = json!({"constant": 1.3, "linear": 0.4, "square": 0, "exponent": 1,
        "over_width": true, "free_in_tension": true});
    fit["punching"] = json!({"stress": 210e6, "coefficient": 10, "ratio": 1, "full_sides": 1});
    fit["gap_shear"] = json!({"area": 0.004, "stress": 200e6});
    fit["actions"][0]["chord_stress"] = json!(-0.6);
    let found = solved(json!({"tube_joints": [lines, fit]}));
    let row = &found["tube_joints"][1]["actions"][0];
    let normal = 300e3 * math::sqrt(0.5);
    near(row["normal"][0].as_f64().unwrap(), normal);
    near(row["normal"][1].as_f64().unwrap(), -normal);
    assert!(row["out_of_balance"].as_f64().unwrap().abs() < 1e-6);
    near(row["along"].as_f64().unwrap(), 2.0 * normal);
    // β = 0.5, γ = 12.5, and 1.3 − 0.4 · 0.6/0.5.
    let left = 0.82;
    let plate = left * 9.0 * 0.5 * math::sqrt(12.5) * 350e6 * 64e-6;
    has(row, "plate", [normal, plate], "N");
    // 10 · 8/200 of the far side, the near one, and both along the chord.
    let around = 2.0 * 0.1 / math::sqrt(0.5) + 0.1 + 0.04;
    has(row, "punching", [normal / around, 210e6 * 0.008], "N/m");
    has(
        row,
        "branch",
        [300e3, 300e6 * 0.005 * (0.2 + 0.1 + 0.04 - 0.02)],
        "N",
    );
    has(row, "gap_shear", [normal, 800e3], "N");
    // Yield lines by hand, as in the test of `GapFace`: 46 mm from each branch to the walls.
    let (side, ends) = (0.046, 2.0 * 0.1 + 4.0 * 0.046);
    let lines_work = 4.0 * 0.1 / math::sqrt(0.5) / side
        + 2.0 * math::sqrt(4.0 / side * ends)
        + 2.0 * 0.03 / side
        + ends / 0.03;
    let row = &found["tube_joints"][0]["actions"][0];
    let used = row["governing"]["utilization"].as_f64().unwrap();
    assert_eq!(row["limits"][0]["limit"], "plate");
    let used_by_plate = row["limits"][0]["utilization"].as_f64().unwrap();
    let by_hand = normal / (350e6 * 64e-6 / 4.0 * lines_work);
    assert!(
        (used_by_plate / by_hand - 1.0).abs() < 1e-6,
        "{used_by_plate}"
    );
    assert!(used >= used_by_plate);
    lines["branches"] = json!([branch(1.0)]);
    let text = refused(json!({"tube_joints": [lines]}));
    assert!(text.contains("branches"), "{text}");
}

#[test]
fn a_through_plate_loads_both_faces_of_its_tube() {
    let weld = |id: &str, x: f64| {
        json!({"id": id, "method": "elastic", "welds": [{"path": [[x, -0.1], [x, 0.1]],
            "throat": 0.005, "strength": 220e6}]})
    };
    let mut plate = json!({"id": "tab", "hinge": [0, 0],
        "through": {"faces": [-0.1, -0.3], "groups": ["near", "far"]},
        "actions": [{"id": "V", "force": [20e3, -100e3]}]});
    let groups = json!([weld("near", -0.1), weld("far", -0.3)]);
    let found = solved(json!({"groups": groups, "shear_plates": [plate]}));
    let row = &found["shear_plates"][0]["actions"][0];
    // 100 kN at 0.1 m of the near face, over 0.2 m between both.
    for (i, by_hand) in [[20e3, -150e3], [0.0, 50e3]].iter().enumerate() {
        near(row["faces"][i][0].as_f64().unwrap(), by_hand[0]);
        near(row["faces"][i][1].as_f64().unwrap(), by_hand[1]);
    }
    let of = |i: usize| &found["groups"][i]["actions"][0];
    let near_face = math::hypot(100e3, 750e3);
    has(of(0), "weld", [near_face, 1.1e6], "N/m");
    has(of(1), "weld", [250e3, 1.1e6], "N/m");
    plate["through"]["faces"] = json!([-0.3, -0.1]);
    let text = refused(json!({"groups": groups, "shear_plates": [plate]}));
    assert!(text.contains("from the near one to the far one"), "{text}");
}

#[test]
fn a_cut_beam_sends_its_hinges_to_the_column() {
    let hinge = json!({"modulus": 2.5e-3, "stress": 345e6, "factor": 1.2, "cut": 0.04,
        "section": {"depth": 0.5, "widths": [0.2, 0.2], "flanges": [0.016, 0.016], "web": 0.01}});
    let mut beam = json!({"id": "B", "hinge": hinge, "distance": 0.4, "clear_span": 8,
        "column": 0.2, "face_strength": 1000e3, "shear_strength": 600e3,
        "actions": [{"id": "sway", "load": 30e3, "shear": 5e3}]});
    let joint = |more: Value| {
        let mut own = json!({"id": "J", "beams": ["B", "B"], "ratio": 1.1,
            "columns": [{"modulus": 4e-3, "area": 0.03, "stress": 345e6, "reach": [0.25, 2]},
                {"modulus": 4e-3, "area": 0.03, "stress": 345e6}],
            "actions": [{"id": "sway", "compressions": [1.8e6, 1.5e6], "moments": [10e3]}]});
        for (key, value) in more.as_object().unwrap() {
            own[key] = value.clone();
        }
        own
    };
    let found = solved(json!({"beam_hinges": [beam], "column_beams": [joint(json!({}))]}));
    let own = &found["beam_hinges"][0];
    // Each flange loses 80 × 16 mm at 242 mm of the axis.
    let modulus = 2.5e-3 - 2.0 * 0.08 * 0.016 * 0.242;
    let moment = 1.2 * 345e6 * modulus;
    near(own["modulus"].as_f64().unwrap(), modulus);
    near(own["moment"].as_f64().unwrap(), moment);
    let row = &own["actions"][0];
    let of = |side: &str, name: &str| row[side][name].as_f64().unwrap();
    let mut axis = 0.0;
    for (side, sign) in [("with_gravity", 1.0), ("against_gravity", -1.0)] {
        let shear = 2.0 * moment / 7.2 + sign * (30e3 * 3.6 + 5e3);
        let face = moment + 0.4 * shear + sign * 30e3 * 0.08;
        near(of(side, "shear"), shear);
        near(of(side, "face_shear"), shear + sign * 12e3);
        near(of(side, "face_moment"), face);
        near(of(side, "axis_moment"), face + 0.2 * (shear + sign * 12e3));
        axis += of(side, "axis_moment");
    }
    has(
        row,
        "face_moment",
        [of("with_gravity", "face_moment"), 1000e3],
        "N·m",
    );
    has(
        row,
        "beam_shear",
        [of("with_gravity", "face_shear"), 600e3],
        "N",
    );
    let row = &found["column_beams"][0]["actions"][0];
    let columns = 4e-3 * (285e6 * 2.0 / 1.75 + 295e6);
    let beams = axis + 10e3;
    has(row, "column_beam", [1.1 * beams, columns], "N·m");
    near(row["ratio"].as_f64().unwrap(), columns / beams);
    for (more, says) in [
        (json!({"beams": ["none"]}), "beam hinge none is missing"),
        (
            json!({"actions": [{"id": "other", "compressions": [0, 0]}]}),
            "has no action other",
        ),
        (
            json!({"actions": [{"id": "sway", "compressions": [0]}]}),
            "`compressions` has one value",
        ),
        (
            json!({"actions": [{"id": "sway", "compressions": [20e6, 20e6]}]}),
            "without moment",
        ),
    ] {
        let text = refused(json!({"beam_hinges": [beam], "column_beams": [joint(more)]}));
        assert!(text.contains(says), "{text}");
    }
    beam["hinge"]["cut"] = json!(0.1);
    let text = refused(json!({"beam_hinges": [beam]}));
    assert!(text.contains("reaches the web"), "{text}");
}

#[test]
fn components_come_from_their_geometry() {
    let bar = json!({"part": {"kind": "bar", "count": 2, "area": 245e-6, "length": 0.06,
        "modulus": 200e9, "stress": 800e6, "share": 1}});
    let tee = json!({"part": {"kind": "tee", "bolts": 2, "arm": 0.042, "overhang": 0.045,
        "lengths": [0.11, 0.084], "thickness": 0.018, "stress": 250e6, "bolt": 150e3,
        "modulus": 200e9, "bolt_area": 245e-6, "bolt_length": 0.03}});
    let panel = json!({"part": {"kind": "panel", "width": 0.34, "height": 0.48,
        "thickness": 0.013, "shear_modulus": 77e9, "yield_stress": 135e6, "shear_ratio": 0.8,
        "corner": {"stiffness": 4e6, "moment": 30e3}}});
    let web = json!({"part": {"kind": "web", "push": true, "width": 0.2, "height": 0.4,
        "modulus": 200e9, "share": 0.7, "web": {"thickness": 0.01, "bearing": 0.02,
            "yielding": {"depth": 0.03, "slope": 2.5, "stress": 300e6},
            "buckling": {"height": 0.4, "modulus": 200e9, "stress": 200e6, "coefficient": 20}}}});
    let mut joint = json!({"id": "J", "secant": true, "rows": [
        {"height": 0.4, "side": "tension", "components": [tee, bar]},
        {"height": 0, "side": "compression", "components": [panel, web]}],
        "actions": [{"id": "M", "moment": 40e3}]});
    // The same T-stub, for one bolt, with the stiffness of its shank.
    let alone = json!({"id": "T", "arm": 0.042, "overhang": 0.045, "lengths": [0.11, 0.084],
        "thickness": 0.018, "stress": 250e6, "bolt": 150e3,
        "stiffness": {"modulus": 200e9, "bolt": 200e9 * 245e-6 / 0.03}});
    let found = solved(json!({"joints": [joint], "tees": [alone]}));
    let own = &found["joints"][0];
    let of = |i: usize, k: usize, name: &str| own["components"][i][k][name].as_f64().unwrap();
    let tee = |name: &str| 2.0 * found["tees"][0][name].as_f64().unwrap();
    near(of(0, 0, "stiffness"), tee("stiffness"));
    near(of(0, 0, "strength"), tee("strength"));
    near(of(0, 1, "stiffness"), 2.0 * 200e9 * 245e-6 / 0.06);
    near(of(0, 1, "strength"), 392e3);
    // The strain of the panel, times its height, is what the row moves.
    let frame = 4.0 * 4e6 / 0.48;
    let stiffness = (77e9 * 0.34 * 0.013 + frame) / (0.8 * 0.48);
    near(of(1, 0, "stiffness"), stiffness);
    let strength = (135e6 * 0.34 * 0.013 + 4.0 * 30e3 / 0.48) / 0.8;
    near(of(1, 0, "strength"), strength);
    near(of(1, 1, "stiffness"), 0.7 * 200e9 * 0.01 * 0.2 / 0.4);
    let buckling = 20e-6 * math::sqrt(4e19) / 0.4;
    near(of(1, 1, "strength"), buckling);
    // Four springs in series over 0.4 m.
    let soft: f64 = [(0, 0), (0, 1), (1, 0), (1, 1)]
        .iter()
        .map(|(i, k)| 1.0 / of(*i, *k, "stiffness"))
        .sum();
    let row = &own["actions"][0];
    near(row["initial_stiffness"].as_f64().unwrap(), 0.16 / soft);
    near(row["secant_stiffness"].as_f64().unwrap(), 0.16 / soft);
    let weakest = tee("strength").min(buckling).min(392e3);
    near(row["strength"].as_f64().unwrap(), 0.4 * weakest);
    joint["rows"][0]["components"][1]["stiffness"] = json!(1e9);
    let text = refused(json!({"joints": [joint]}));
    assert!(text.contains("takes no `stiffness`"), "{text}");
}

#[test]
fn a_secant_goes_down_with_the_moment() {
    let joint = json!({"id": "J", "secant": true, "rows": [
        {"height": 0.5, "side": "tension",
            "components": [{"points": [[0.0002, 180e3], [0.0006, 240e3]]}]},
        {"height": 0, "side": "compression",
            "components": [{"stiffness": 2e9, "strength": 1e6}]}],
        "actions": [{"id": "low", "moment": 50e3}, {"id": "high", "moment": 110e3},
            {"id": "none", "moment": 0}]});
    let found = solved(json!({"joints": [joint]}));
    let rows = &found["joints"][0]["actions"];
    let secant = |i: usize| rows[i]["secant_stiffness"].as_f64().unwrap();
    let initial = 0.25 / (0.0002 / 180e3 + 1.0 / 2e9);
    near(secant(0), initial);
    near(secant(2), initial);
    // 220 kN: two thirds of the way from 0.2 to 0.6 mm, and 0.11 mm at the other row.
    let opening = 0.0002 + 0.0004 * 2.0 / 3.0 + 220e3 / 2e9;
    near(secant(1), 110e3 * 0.5 / opening);
}

/// The panel moves with the shear of both beams: with `shear_ratio` 1 − M₂/M₁ it adds to the
/// rotation, nothing with equal moments, and takes from it below zero.
#[test]
fn another_beam_changes_what_the_panel_turns() {
    let (pulled, pushed, arm) = (5e8, 2e9, 0.4);
    let (width, thickness, shear, stress) = (0.3, 0.012, 75e9, 2e8);
    let joint = json!({"id": "J", "secant": true, "rotations": [0.001], "rows": [
        {"height": 0.25, "side": "tension",
            "components": [{"stiffness": pulled, "strength": 4e5}]},
        {"height": -0.15, "side": "compression",
            "components": [{"stiffness": pushed, "strength": 9e5},
                {"part": {"kind": "panel", "width": width, "height": arm, "thickness": thickness,
                    "shear_modulus": shear, "yield_stress": stress, "shear_ratio": 1}}]}],
        "actions": [{"id": "alone", "moment": 50e3},
            {"id": "more", "moment": 50e3, "shear_ratio": 1.6},
            {"id": "same", "moment": 50e3, "shear_ratio": 0},
            {"id": "back", "moment": 50e3, "shear_ratio": -0.5},
            {"id": "far", "moment": 50e3, "shear_ratio": -8}]});
    let found = solved(json!({"joints": [joint]}));
    let rows = found["joints"][0]["actions"].as_array().unwrap();
    let own = 1.0 / pulled + 1.0 / pushed;
    let panel = arm / (shear * width * thickness);
    let yields = stress * width * thickness;
    for (row, ratio) in rows.iter().zip([1.0_f64, 1.6, 0.0, -0.5, -8.0]) {
        let of = |name: &str| row[name].as_f64();
        let turn = (own + ratio * panel) * 50e3 / (arm * arm);
        let strength = if ratio == 0.0 {
            4e5
        } else {
            (yields / ratio.abs()).min(4e5)
        };
        near(of("strength").unwrap(), strength * arm);
        if strength * arm >= 50e3 {
            near(of("rotation").unwrap(), turn);
        } else {
            assert!(of("rotation").is_none());
        }
        if turn > 0.0 {
            near(of("initial_stiffness").unwrap(), 50e3 / turn);
            near(of("secant_stiffness").unwrap(), 50e3 / turn);
        } else {
            assert!(of("initial_stiffness").is_none() && of("secant_stiffness").is_none());
        }
        assert_eq!(row["curve"].is_null(), ratio < 0.0, "{row}");
    }
    assert!(rows[0]["shear_ratio"].is_null() && rows[3]["shear_ratio"] == -0.5);
    // 90 kN is what the panel can take of this beam with 8 times its shear.
    near(
        rows[4]["governing"]["utilization"].as_f64().unwrap(),
        50e3 / 36e3,
    );
    let bare = json!({"id": "J", "rows": [{"height": 0.2, "side": "tension",
        "components": [{"stiffness": 1e8, "strength": 1e5}]}],
        "actions": [{"id": "a", "moment": 1, "shear_ratio": 0.5}]});
    let text = refused(json!({"joints": [bare]}));
    assert!(
        text.contains("action a") && text.contains("needs its `panel`"),
        "{text}"
    );
}

#[test]
fn a_k_joint_takes_the_moments_of_its_branches() {
    let walls = json!({"thickness": 0.005, "stress": 300e6, "coefficient": 10, "ratio": 1,
        "full_sides": 0});
    // The first one at 30° from the chord.
    let angle = std::f64::consts::FRAC_PI_6;
    let mut joint = json!({"id": "K", "width": 0.2, "thickness": 0.01, "stress": 350e6,
        "gap": 0.05, "punching": {"stress": 210e6, "coefficient": 10, "ratio": 1,
            "full_sides": 0},
        "chord": {"constant": 1, "linear": 0.5, "square": 0, "exponent": 1, "over_width": false,
            "free_in_tension": true},
        "branches": [{"size": [0.1, 0.08], "angle": angle, "walls": walls},
            {"size": [0.1, 0.08], "angle": 2.0}],
        "actions": [{"id": "force", "forces": [200e3, -110e3], "chord_stress": -0.4},
            {"id": "both", "forces": [200e3, -110e3], "chord_stress": -0.4,
                "moments": [[3e3, 4e3], [0, 0]]},
            {"id": "moment", "forces": [0, 0], "moments": [[3e3, 0], [0, 0]]}]});
    // The same rectangle alone on the face.
    let alone = json!({"id": "F", "width": 0.19, "patch": [0.1, 0.16], "thickness": 0.01,
        "stress": 350e6, "actions": []});
    let found = solved(json!({"tube_joints": [joint], "tube_faces": [alone]}));
    let face = &found["tube_faces"][0];
    let [along, across] =
        ["moment_along", "moment_across"].map(|name| face[name].as_f64().unwrap());
    let rows = &found["tube_joints"][0]["actions"];
    let plate = |row: usize| rows[row]["limits"][0]["utilization"].as_f64().unwrap();
    // One half of the moment out of the plane turns the branch about the normal of the face.
    let turned = (3e3 / along + 2e3 / across) / 0.8;
    near(plate(1), plate(0) + turned);
    near(plate(2), 3e3 / along);
    has(&rows[1], "plate_force", [plate(0), 1.0], "1");
    has(&rows[1], "plate_moment_along", [3e3, 0.8 * along], "N·m");
    has(&rows[1], "plate_moment_across", [2e3, 0.8 * across], "N·m");
    let cube = |v: f64| v * v * v;
    // Two sides of 160 mm, and the 25 mm beside each corner of those of 100 mm.
    let ends = 2.0 * 0.05;
    let inertias = [
        2.0 * cube(0.16) / 12.0 + ends * 0.08 * 0.08,
        2.0 * 0.16 * 0.05 * 0.05 + 2.0 * (cube(0.1) - cube(0.05)) / 12.0,
    ];
    let peak = 100e3 / (0.32 + ends) + 3e3 * 0.08 / inertias[0] + 2e3 * 0.05 / inertias[1];
    has(&rows[1], "punching", [peak, 2.1e6], "N/m");
    // The walls by their middle line, 95 × 75 mm, with 45 mm that work across the chord.
    let ends = 2.0 * 0.045;
    let inertias = [
        2.0 * cube(0.075) / 12.0 + ends * 0.0375 * 0.0375,
        2.0 * 0.075 * 0.0475 * 0.0475 + 2.0 * (cube(0.095) - cube(0.05)) / 12.0,
    ];
    let peak = 200e3 / (0.15 + ends) + 3e3 * 0.0375 / inertias[0] + 4e3 * 0.0475 / inertias[1];
    has(&rows[1], "branch", [peak, 1.5e6], "N/m");
    has(&rows[0], "branch", [200e3, 1.5e6 * (0.15 + ends)], "N");
    joint["fit"] = json!({"coefficient": 9, "width_exponent": 1, "slenderness_exponent": 0.5});
    let text = refused(json!({"tube_joints": [joint]}));
    assert!(text.contains("`fit` only has the forces"), "{text}");
}

/// The example of CIDECT, Design Guide 3, 2nd edition, page 59, which gives 0.80 of the branches.
#[test]
fn branches_that_overlap_hold_each_other() {
    use std::f64::consts::FRAC_PI_4;
    let sine = math::sqrt(0.5);
    let mut joint = json!({"id": "K", "width": 0.2, "thickness": 0.008, "stress": 355e6,
        "branches": [
            {"size": [0.14, 0.14], "angle": FRAC_PI_4, "walls": {"thickness": 0.004,
                "stress": 355e6, "coefficient": 10, "ratio": 2, "full_sides": 0}},
            {"size": [0.15, 0.15], "angle": 3.0 * FRAC_PI_4, "walls": {"thickness": 0.005,
                "stress": 355e6, "coefficient": 10, "ratio": 1.6, "full_sides": 0}}],
        "overlap": {"over": 0, "length": 0.07 / sine, "coefficient": 10, "ratio": 1.25,
            "full_sides": 0.5, "full_width": 1, "seam": {"stresses": [205e6, 205e6],
                "hidden": 2}},
        "actions": [{"id": "a", "forces": [-400e3, 390e3]}]});
    let found = solved(json!({"tube_joints": [joint]}));
    let own = &found["tube_joints"][0];
    near(own["overlap"].as_f64().unwrap(), 0.5);
    near(own["foot"].as_f64().unwrap(), 0.22 / sine);
    let row = &own["actions"][0];
    let top: f64 = 355e6 * 0.004 * (0.28 + 0.112 + 0.14 / 2.4 - 0.016);
    let whole: f64 = 355e6 * 0.004 * 0.544;
    assert!((top / whole - 0.80).abs() < 5e-3, "{}", top / whole);
    has(row, "branch", [400e3, top], "N");
    let below = &row["limits"][1];
    near(
        below["strength"].as_f64().unwrap(),
        355e6 * 0.005 * 0.58 * top / whole,
    );
    let seam = 205e6 / sine * (0.004 * (0.14 + 0.112) + 0.005 * (0.3 + 2.0 * 0.096));
    has(row, "seam", [790e3 * sine, seam], "N");
    near(row["out_of_balance"].as_f64().unwrap(), -10e3 * sine);
    // Each foot from the middle of the common one: 40 and 35 mm, over the sine.
    near(
        row["face_moment"].as_f64().unwrap(),
        400e3 * 0.04 + 390e3 * 0.035,
    );
    for (field, value) in [
        ("gap", json!(0.02)),
        (
            "punching",
            json!({"stress": 1e8, "coefficient": 1, "ratio": 1, "full_sides": 0}),
        ),
    ] {
        let mut wrong = joint.clone();
        wrong[field] = value;
        let text = refused(json!({"tube_joints": [wrong]}));
        assert!(text.contains(&format!("`{field}` is for")), "{text}");
    }
    let mut wrong = joint.clone();
    wrong["actions"][0]["moments"] = json!([[1, 0], [0, 0]]);
    let text = refused(json!({"tube_joints": [wrong]}));
    assert!(text.contains("only `forces` load"), "{text}");
    joint["overlap"]["length"] = json!(0.3);
    let text = refused(json!({"tube_joints": [joint]}));
    assert!(text.contains("longer than the foot"), "{text}");
    joint.as_object_mut().unwrap().remove("overlap");
    let text = refused(json!({"tube_joints": [joint]}));
    assert!(text.contains("`gap`"), "{text}");
}

#[test]
fn a_round_chord_bends_as_a_ring_or_as_its_fit() {
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_6, PI};
    // Two opposite branches on a ring, by hand: 8 hinges.
    let mut cross = json!({"id": "X", "diameter": 0.3, "thickness": 0.01, "stress": 355e6,
        "ring": {"length": 0.6}, "punching": {"stress": 205e6},
        "chord": {"constant": 1, "linear": 0, "square": 1, "exponent": 0.5, "over_width": false,
            "free_in_tension": false},
        "branches": [{"diameter": 0.15, "angle": FRAC_PI_2},
            {"diameter": 0.15, "angle": FRAC_PI_2, "around": PI}],
        "actions": [{"id": "a", "forces": [-300e3, -300e3], "chord_stress": -0.6}]});
    // One branch at 30° with a fit of each load.
    let fit = |coefficient: f64| {
        json!({"coefficient": coefficient, "width": [0.5, 2], "width_below": 0.5,
            "slenderness_exponent": 0.25})
    };
    let mut one = json!({"id": "Y", "diameter": 0.32, "thickness": 0.01, "stress": 350e6,
        "punching": {"stress": 200e6},
        "branches": [{"diameter": 0.16, "angle": FRAC_PI_6, "fit": {"axial": fit(6.0),
            "in_plane": fit(5.0), "out_of_plane": fit(3.0), "exponents": [1, 2, 1]}}],
        "actions": [{"id": "a", "forces": [250e3], "moments": [[9e3, -6e3]]}]});
    let found = solved(json!({"round_joints": [cross, one]}));
    let row = &found["round_joints"][0]["actions"][0];
    near(row["chord_factor"].as_f64().unwrap(), 0.8);
    assert_eq!(row["limits"][0]["limit"], "ring");
    let by_hand = 300e3 * 0.145 * 0.5 / 4.0 / 0.6;
    let demand = row["limits"][0]["demand"].as_f64().unwrap();
    assert!((demand / by_hand - 1.0).abs() < 1e-5, "{demand}, {by_hand}");
    near(
        row["limits"][0]["strength"].as_f64().unwrap(),
        0.8 * 355e6 * 1e-4 / 4.0,
    );
    has(row, "punching", [300e3 / (PI * 0.15), 205e4], "N/m");
    let row = &found["round_joints"][1]["actions"][0];
    near(row["normal"][0].as_f64().unwrap(), 125e3);
    near(row["along"].as_f64().unwrap(), 250e3 * math::sqrt(0.75));
    // β = 0.5 and γ = 16.
    let base = 350e6 * 1e-4 * 1.125 / 0.75 * 2.0;
    let strengths = [6.0 * base, 5.0 * base * 0.16, 3.0 * base * 0.16];
    has(row, "chord_fit_axial", [125e3, strengths[0]], "N");
    has(row, "chord_fit_in_plane", [4.5e3, strengths[1]], "N·m");
    has(row, "chord_fit_out_of_plane", [3e3, strengths[2]], "N·m");
    // u = a + b²/u + c.
    let sum = 125e3 / strengths[0] + 3e3 / strengths[2];
    let bent = 4.5e3 / strengths[1];
    let used = (sum + math::sqrt(sum * sum + 4.0 * bent * bent)) / 2.0;
    has(row, "chord_fit", [used, 1.0], "1");

    one["branches"][0]["fit"]
        .as_object_mut()
        .unwrap()
        .remove("in_plane");
    let text = refused(json!({"round_joints": [one]}));
    assert!(text.contains("needs `in_plane`"), "{text}");
    cross["actions"][0]["moments"] = json!([[1e3, 0], [0, 0]]);
    let text = refused(json!({"round_joints": [cross]}));
    assert!(text.contains("needs `in_plane`"), "{text}");
    cross["branches"][1]["around"] = json!(0.5);
    let text = refused(json!({"round_joints": [cross]}));
    assert!(text.contains("meet the same part of the chord"), "{text}");
    cross["actions"][0]["forces"] = json!([1]);
    cross["branches"][1]["around"] = json!(3);
    let text = refused(json!({"round_joints": [cross]}));
    assert!(text.contains("one entry for each branch"), "{text}");
}
