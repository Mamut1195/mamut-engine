//! `concrete_design` against forces worked by hand and against `concreteSections` with the same
//! demands; see `provenance/ENG-SEC-005.md`.
use engine_api::{run, validate, CancelToken, ConcreteMember, Structure};
use engine_core::units::UnitSystem;
use engine_core::Dof;
use serde_json::{json, Value};

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-9 * expected.abs().max(1e-9),
        "{actual} is not {expected}"
    );
}

fn web(id: &str, width: f64, lever_arm: f64, torsion: bool) -> Value {
    let mut web = json!({"id": id, "width": width, "lever_arm": lever_arm, "concrete": 5e4,
        "strut_stress": 12e6, "strut_cot_range": [1.0, 2.5],
        "stirrups": {"area": 157e-6, "legs": 2, "spacing": 0.15, "strength": 420e6}});
    if torsion {
        web["torsion"] = json!({"thickness": 0.1, "longitudinal_area": 4e-3,
            "longitudinal_strength": 420e6});
    }
    web
}

/// Beam of 0.3 by 0.6 m with more steel at the bottom, and cracks from bond.
fn design(members: Value) -> Value {
    json!({
        "concretes": [{"id": "c", "curve": {"kind": "block", "stress": 21e6, "depth_ratio": 0.85},
            "service_modulus": 26e9}],
        "steels": [{"id": "s", "curve": {"kind": "elastic_plastic", "modulus": 200e9,
            "yield_stress": 420e6}, "service_modulus": 200e9}],
        "sections": [{"id": "beam", "concrete": "c",
            "shape": {"kind": "rectangle", "width": 0.3, "height": 0.6},
            "bars": [{"steel": "s", "area": 500e-6, "layout": {"kind": "points", "points":
                [[-0.24, -0.09], [-0.24, 0.0], [-0.24, 0.09], [0.24, -0.09], [0.24, 0.09]]}}],
            "strength": {"crushing": 0.003},
            "service": {"bond": {"depth": 0.12, "cover_factor": 2.0, "bond_factor": 0.25,
                "tensile_strength": 2.5e6, "modular_ratio": 7.7, "mean_tension": 0.5}},
            "webs": [web("vertical", 0.3, 0.48, false)], "shear": {"y": "vertical"}}],
        "members": members})
}

/// The same section and demands without a structure.
fn alone(design: &Value, change: impl FnOnce(&mut Value)) -> Value {
    let mut options = design.clone();
    options.as_object_mut().unwrap().remove("members");
    change(&mut options["sections"][0]);
    let input = json!({"schema": "engine-input/1", "units": "SI",
        "model": {"axes": "Z-up", "nodes": [], "members": [], "sections": [], "laws": [],
            "supports": [], "masses": []},
        "cases": [], "combinations": [], "options": {"allow_experimental": true},
        "analyses": [{"method": "concreteSections", "options": options}]});
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let mut found: Value = serde_json::from_str(&outcome.document).unwrap();
    assert_eq!(found["status"], "ok", "{found}");
    found["concrete_sections"][0].take()
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

/// Simply supported beam of 6 m with 20 kN/m down.
fn beam(units: UnitSystem, load: f64, area: [f64; 2], modulus: f64) -> Structure {
    let mut s = Structure::plane().with_units(units);
    s.node(1, [0.0; 3]).node(2, [6.0, 0.0, 0.0]);
    s.material("c", &[("E", modulus)])
        .section("b", &[("A", area[0]), ("I", area[1])]);
    s.member(1, [1, 2], "b", "c");
    s.support(1, &[Dof::Ux, Dof::Uy]).support(2, &[Dof::Uy]);
    s.uniform_load("dead", 1, [0.0, -load, 0.0]);
    s.combination("factored", &[("dead", 1.5)]);
    s.allow_experimental();
    s
}

#[test]
fn a_beam_has_its_worst_places() {
    let members = json!([
        {"members": [1], "section": "beam", "strength": ["dead", "factored"], "service": ["dead"]},
        {"members": [1], "section": "beam", "range": [0.25, 0.75], "strength": ["factored"]},
        {"members": [1], "section": "beam", "strength": ["factored"], "shear_tension": true}]);
    let design = design(members);
    let mut s = beam(UnitSystem::Si, 20e3, [0.18, 5.4e-3], 26e9);
    s.concrete_design(design.clone());
    let results = s.static_linear().unwrap();
    let [whole, middle, tension] = results.concrete_members.as_slice() else {
        panic!("three checks");
    };
    // 1.5 q L² / 8 at midspan and 1.5 q L / 2 at the supports.
    let (moment, shear) = (135e3, 90e3);
    let bending = whole.strength.as_ref().unwrap();
    assert_eq!((bending.from.as_str(), bending.position), ("factored", 0.5));
    close(bending.force[2], moment);
    let hand = alone(&design, |section| {
        section["strength"]["demands"] = json!([{"id": "m", "force": [0.0, 0.0, moment]}]);
        section["service"]["demands"] = json!([{"id": "m", "force": [0.0, 0.0, moment / 1.5]}]);
        section["webs"][0]["demands"] = json!([{"id": "v", "shear": shear}]);
    });
    close(
        bending.utilization,
        number(&hand["strength"]["demands"][0]["utilization"]),
    );
    let stirrups = whole.stirrups.as_ref().unwrap();
    assert!(stirrups.position == 0.0 || stirrups.position == 1.0);
    close(stirrups.shear[0].abs(), shear);
    close(
        stirrups.utilization,
        number(&hand["webs"][0]["demands"][0]["stirrups"]),
    );
    let struts = whole.struts.as_ref().unwrap();
    close(
        struts.utilization,
        number(&hand["webs"][0]["demands"][0]["struts"]),
    );
    let state = &hand["service"]["demands"][0];
    let crack = whole.crack_width.as_ref().unwrap();
    assert_eq!((crack.from.as_str(), crack.position), ("dead", 0.5));
    assert!(crack.width > 1e-5);
    close(crack.width, number(&state["crack_width"]["face"]));
    let concrete = whole.concrete_stress.as_ref().unwrap().stress;
    close(concrete, number(&state["concrete_stress"][0]));
    let steel = whole.steel_stress.as_ref().unwrap().stress;
    close(steel, number(&state["bars"][0]["stress"]));
    // Half of the shear at the quarters, the same moment, and nothing for service.
    assert_eq!(middle.range, Some([0.25, 0.75]));
    close(middle.struts.as_ref().unwrap().shear[0].abs(), shear / 2.0);
    close(middle.strength.as_ref().unwrap().force[2], moment);
    assert!(middle.crack_width.is_none());
    // The tension of the truss goes to the bars.
    let bending = tension.strength.as_ref().unwrap();
    let cot = number(&hand["webs"][0]["strut_cot"]);
    let there = shear * (1.0 - 2.0 * bending.position).abs();
    close(bending.force[0], (there - 5e4).max(0.0) * cot);
    assert!(bending.utilization >= whole.strength.as_ref().unwrap().utilization);
}

/// The same beam in kN and m gives the same numbers in its units.
#[test]
fn results_follow_the_units_of_the_structure() {
    let members = json!([{"members": [1], "section": "beam", "strength": ["factored"],
        "service": ["dead"]}]);
    let found = |mut s: Structure| -> ConcreteMember {
        s.concrete_design(design(members.clone()));
        s.static_linear().unwrap().concrete_members[0].clone()
    };
    let si = found(beam(UnitSystem::Si, 20e3, [0.18, 5.4e-3], 26e9));
    let kn = found(beam(
        UnitSystem::KilonewtonMeter,
        20.0,
        [0.18, 5.4e-3],
        26e6,
    ));
    let (a, b) = (si.strength.unwrap(), kn.strength.unwrap());
    close(b.force[2], a.force[2] / 1e3);
    close(b.utilization, a.utilization);
    let (a, b) = (si.struts.unwrap(), kn.struts.unwrap());
    close(b.longitudinal, a.longitudinal / 1e3);
    close(b.shear[0], a.shear[0] / 1e3);
    let (a, b) = (si.steel_stress.unwrap(), kn.steel_stress.unwrap());
    close(b.stress, a.stress / 1e3);
    close(kn.crack_width.unwrap().width, si.crack_width.unwrap().width);
}

/// Column fixed at its base, pushed in both directions and twisted at its top.
#[test]
fn a_column_resists_both_shears_and_torsion() {
    let mut design = design(json!([{"members": [7], "section": "beam", "strength": ["wind"]}]));
    let section = &mut design["sections"][0];
    section["webs"] = json!([web("y", 0.3, 0.48, true), web("z", 0.6, 0.2, true)]);
    section["shear"] = json!({"y": "y", "z": "z", "exponent": 2.0});
    let mut s = Structure::space();
    s.node(1, [0.0; 3]).node(2, [0.0, 0.0, 3.0]);
    s.material("c", &[("E", 26e9), ("G", 1e10)]).section(
        "b",
        &[("A", 0.18), ("J", 3e-3), ("Iy", 1.35e-3), ("Iz", 5.4e-3)],
    );
    s.member(7, [1, 2], "b", "c");
    s.fixed(1);
    s.node_load("wind", 2, [70e3, 40e3, -300e3, 0.0, 0.0, 8e3]);
    s.allow_experimental();
    let checked = |s: &mut Structure, design: &Value| {
        s.concrete_design(design.clone());
        s.static_linear().unwrap().concrete_members[0].clone()
    };
    let found = checked(&mut s, &design);
    let stirrups = found.stirrups.as_ref().unwrap();
    // Local z points to +X in a vertical member.
    let [vy, vz] = stirrups.shear;
    close(vy.abs(), 40e3);
    close(vz.abs(), 70e3);
    close(stirrups.torsion.abs(), 8e3);
    let hand = alone(&design, |section| {
        section["shear"]["demands"] = json!([{"id": "top", "shear": [vy, vz], "torsion": -8e3}]);
    });
    let hand = &hand["shear"]["demands"][0];
    close(stirrups.utilization, number(&hand["stirrups"]));
    close(
        found.struts.as_ref().unwrap().utilization,
        number(&hand["struts"]),
    );
    close(stirrups.longitudinal, number(&hand["longitudinal"]));
    let left = found.unresisted.unwrap();
    assert_eq!((left.shear, left.torsion), ([0.0; 2], 0.0));
    let bending = found.strength.unwrap();
    assert_eq!(bending.position, 0.0);
    close(bending.force[0], -300e3);
    close(bending.force[1].abs(), 210e3);
    close(bending.force[2].abs(), 120e3);
    // Without a web along z and without a tube, the result says what it leaves out.
    let section = &mut design["sections"][0];
    section["webs"] = json!([web("y", 0.3, 0.48, false)]);
    section["shear"] = json!({"y": "y"});
    let left = checked(&mut s, &design).unresisted.unwrap();
    close(left.shear[1], 70e3);
    close(left.torsion, 8e3);
}

/// With a spectrum, bending uses the forces that act together and not the separate maxima.
#[test]
fn a_spectrum_uses_the_concurrent_forces() {
    let text = include_str!("../fixtures/input/valid/spectrum-gravity.json");
    let mut input: Value = serde_json::from_str(text).unwrap();
    let id = input["analyses"][0]["options"]["combinations"][0]["id"].clone();
    let member = input["model"]["members"][0]["id"].clone();
    let mut design = design(json!([{"members": [member], "section": "beam", "strength": [id]}]));
    // Strong enough for any direction of the moment.
    design["sections"][0]["bars"][0]["area"] = json!(2e-3);
    input["concrete_design"] = design.clone();
    input["options"]["allow_experimental"] = json!(true);
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let d: Value = serde_json::from_str(&outcome.document).unwrap();
    let combination = &d["seismic_combinations"][0];
    let (mut demands, mut apart) = (vec![], vec![]);
    for side in ["maximum", "minimum"] {
        for station in combination[side]["members"][0]["stations"]
            .as_array()
            .unwrap()
        {
            for row in station["concurrent"].as_array().unwrap() {
                demands.push(json!({"id": demands.len().to_string(), "force": row}));
            }
            let f = &station["forces_local"];
            apart.push(json!({"id": apart.len().to_string(), "force": [f[0], f[4], f[5]]}));
        }
    }
    let worst = |demands: Vec<Value>| {
        let found = alone(&design, |s| s["strength"]["demands"] = json!(demands));
        let found = found["strength"]["demands"].as_array().unwrap().clone();
        found
            .iter()
            .map(|d| number(&d["utilization"]))
            .fold(0.0, f64::max)
    };
    let strength = &d["concrete_members"][0]["strength"];
    let expected = worst(demands);
    close(number(&strength["utilization"]), expected);
    assert!(["maximum", "minimum"].contains(&strength["side"].as_str().unwrap()));
    assert!((worst(apart) - expected).abs() > 1e-3 * expected);
}

/// A beam in space whose depth is along local z, with a section whose depth is along local y.
#[test]
fn a_section_turned_a_quarter_is_rejected() {
    let mut s = Structure::space();
    s.node(1, [0.0; 3]).node(2, [5.0, 0.0, 0.0]);
    s.material("c", &[("E", 26e9), ("G", 1e10)]);
    s.section(
        "deep",
        &[("A", 0.18), ("J", 3e-3), ("Iy", 5.4e-3), ("Iz", 1.35e-3)],
    );
    s.member(1, [1, 2], "deep", "c");
    s.fixed(1);
    s.node_load("dead", 2, [0.0, 0.0, -1e4, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    let mut design = design(json!([{"members": [1], "section": "beam", "strength": ["dead"]}]));
    s.concrete_design(design.clone());
    let fault = format!("{:?}", s.static_linear().unwrap_err());
    assert!(fault.contains("local z points up"), "{fault}");
    let section = &mut design["sections"][0];
    section["shape"] = json!({"kind": "rectangle", "width": 0.6, "height": 0.3});
    section["bars"][0]["layout"]["points"] = json!([[-0.09, 0.24], [0.09, 0.24], [0.0, -0.24]]);
    s.concrete_design(design);
    s.static_linear().unwrap();
}

#[test]
fn mistakes_say_where_they_are() {
    let mut s = beam(UnitSystem::Si, 20e3, [0.18, 5.4e-3], 26e9);
    let one = json!({"members": [1], "section": "beam", "strength": ["dead"]});
    let with = |key: &str, value: Value| {
        let mut one = one.clone();
        one[key] = value;
        json!([one])
    };
    for (members, words) in [
        (json!([]), "at least one of `members`"),
        (with("section", json!("other")), "section other is missing"),
        (with("members", json!([1, 9])), "member 9 is missing"),
        (
            with("strength", json!(["wind"])),
            "no case or combination is called wind",
        ),
        (with("strength", json!([])), "`strength` or `service`"),
        (with("range", json!([0.6, 0.4])), "`range`"),
    ] {
        s.concrete_design(design(members));
        let document = s.document(json!({"method": "linearStatic"})).to_string();
        let found = validate(&document).unwrap();
        assert!(found[0].cause.contains(words), "{found:?}");
        let outcome = run(&document, &CancelToken::new(), |_| {});
        assert!(outcome.document.contains(words), "{}", outcome.document);
        assert!(!outcome.document.contains("concrete_members"));
    }
    // A case and a combination with one name.
    s.combination("dead", &[("dead", 1.0)]);
    s.concrete_design(design(json!([one])));
    let fault = s.static_linear().unwrap_err();
    assert!(format!("{fault:?}").contains("more than one"), "{fault:?}");
    let mut s = beam(UnitSystem::Si, 20e3, [0.18, 5.4e-3], 26e9);
    s.concrete_design(design(json!([one])));
    let mut document = s.document(json!({"method": "linearStatic"}));
    document["options"] = json!({});
    let outcome = run(&document.to_string(), &CancelToken::new(), |_| {});
    assert!(
        outcome.document.contains("is experimental"),
        "{}",
        outcome.document
    );
}
