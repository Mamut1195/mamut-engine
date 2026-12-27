//! `concrete_design` against forces worked by hand and against `concreteSections` with the same
//! demands; see `provenance/ENG-SEC-005.md`.
use engine_api::{
    run, validate, CancelToken, ConcreteMember, ConstructionStage, Results, StageLoad,
    StagedOptions, Structure,
};
use engine_core::math;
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
    // Without `shear`, the lightest stirrups would look enough.
    let mut unchecked = design(json!([one]));
    let section = &mut unchecked["sections"][0];
    let stirrups = section["webs"][0]["stirrups"].take();
    section["webs"][0]
        .as_object_mut()
        .unwrap()
        .remove("stirrups");
    section["webs"][0]["stirrup_options"] = json!([stirrups]);
    s.concrete_design(unchecked.clone());
    s.static_linear().unwrap();
    unchecked["sections"][0]
        .as_object_mut()
        .unwrap()
        .remove("shear");
    s.concrete_design(unchecked);
    let error = s.static_linear().unwrap_err().to_string();
    assert!(
        error.contains("nothing would check its `stirrup_options`"),
        "{error}"
    );
    // Each member would have its own diagram.
    let mut drawn = with_options(json!([one]));
    drawn["sections"][0]["strength"]["diagrams"] = json!([{"angle": 0.0, "points": 9}]);
    s.concrete_design(drawn);
    let error = s.static_linear().unwrap_err().to_string();
    assert!(error.contains("need fixed bars"), "{error}");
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

/// Tension bars and stirrups of the beam of [`design`] among options in no order.
fn with_options(members: Value) -> Value {
    let mut design = design(members);
    let section = &mut design["sections"][0];
    let layout = |y: f64| json!({"kind": "points", "points": [[y, -0.09], [y, 0.0], [y, 0.09]]});
    let options: Vec<_> = [900e-6, 300e-6, 700e-6, 500e-6]
        .iter()
        .map(|area| json!({"area": area, "layout": layout(-0.24)}))
        .collect();
    section["bars"] = json!([{"steel": "s", "options": options},
        {"steel": "s", "area": 200e-6, "layout": layout(0.24)}]);
    let stirrups = section["webs"][0]
        .as_object_mut()
        .unwrap()
        .remove("stirrups");
    let mut options = vec![];
    for spacing in [0.15, 0.7, 0.35] {
        let mut option = stirrups.clone().unwrap();
        option["spacing"] = json!(spacing);
        options.push(option);
    }
    section["webs"][0]["stirrup_options"] = json!(options);
    design
}

/// The options taken are those of least steel that resist: the next smaller ones do not.
#[test]
fn bars_and_stirrups_are_chosen_among_options() {
    let check = json!([{"members": [1], "section": "beam", "strength": ["factored"],
        "service": ["dead"], "shear_tension": true}]);
    let mut design = with_options(check);
    let chosen = |design: &Value, load: f64| {
        let mut s = beam(UnitSystem::KilonewtonMeter, load, [0.18, 5.4e-3], 26e6);
        s.concrete_design(design.clone());
        s.static_linear().unwrap().concrete_members[0].clone()
    };
    let found = chosen(&design, 40.0);
    let options = found.chosen.as_ref().unwrap();
    assert!(options.enough);
    let (bars, hoops) = (options.bars[0], &options.stirrups[0]);
    close(options.bar_area, 3.0 * bars.area + 600e-6);
    assert_eq!((bars.group, bars.count), (0, 3));
    assert_eq!((hoops.web.as_str(), hoops.legs), ("vertical", 2));
    // Every option fixed one by one, and those that resist.
    let spacings = [0.15_f64, 0.7, 0.35];
    let areas = [900e-6_f64, 300e-6, 700e-6, 500e-6];
    let fixed = |bar: usize, hoop: usize| {
        let mut one = design.clone();
        let section = &mut one["sections"][0];
        let option = section["bars"][0]["options"][bar].clone();
        section["bars"][0] =
            json!({"steel": "s", "area": option["area"], "layout": option["layout"]});
        let web = section["webs"][0].as_object_mut().unwrap();
        let option = web.remove("stirrup_options").unwrap()[hoop].clone();
        web.insert("stirrups".into(), option);
        let found = chosen(&one, 40.0);
        assert!(found.chosen.is_none());
        let share = |s: &engine_api::ConcreteShear| s.utilization;
        let hoops = share(found.stirrups.as_ref().unwrap());
        let shear = hoops.max(share(found.struts.as_ref().unwrap()));
        (shear, found.strength.unwrap().utilization)
    };
    let resists = |h: &usize| fixed(0, *h).0 <= 1.0;
    let widest = (0..3)
        .filter(resists)
        .max_by(|a, b| spacings[*a].total_cmp(&spacings[*b]));
    assert_eq!(Some(hoops.option), widest);
    close(hoops.spacing, spacings[hoops.option]);
    let resists = |b: &usize| fixed(*b, hoops.option).1 <= 1.0;
    let least = (0..4)
        .filter(resists)
        .min_by(|a, b| areas[*a].total_cmp(&areas[*b]));
    assert_eq!(Some(bars.option), least);
    // It has to reject something for the test to say anything.
    assert!(!(0..4).all(|b| fixed(b, hoops.option).1 <= 1.0));
    assert!(!(0..3).all(|h| fixed(0, h).0 <= 1.0));
    close(
        found.strength.unwrap().utilization,
        fixed(bars.option, hoops.option).1,
    );
    // Cracks ask for more steel than strength, and a large load for more than there is.
    let width = found.crack_width.unwrap().width;
    design["sections"][0]["service"]["widest_crack"] = json!(0.9 * width);
    let finer = chosen(&design, 40.0);
    assert!(finer.crack_width.unwrap().width <= 0.9 * width);
    assert!(finer.chosen.unwrap().bar_area > options.bar_area);
    let short = chosen(&design, 400.0);
    let options = short.chosen.unwrap();
    assert!(!options.enough);
    assert_eq!((options.bars[0].option, options.stirrups[0].option), (0, 0));
    assert!(short.strength.unwrap().utilization > 1.0);
}

/// Pinned column with a moment at each end, against the closed solution of its bent shape.
#[test]
fn slenderness_adds_the_moment_of_the_bent_shape() {
    let (length, load, top, bottom) = (5.0, 1.5e6, 60e3, 20e3);
    let mut s = Structure::plane();
    s.node(1, [0.0; 3]).node(2, [length, 0.0, 0.0]);
    s.material("c", &[("E", 26e9)])
        .section("b", &[("A", 0.18), ("I", 5.4e-3)]);
    s.member(1, [1, 2], "b", "c");
    s.support(1, &[Dof::Ux, Dof::Uy]).support(2, &[Dof::Uy]);
    s.node_load("dead", 1, [0.0, 0.0, 0.0, 0.0, 0.0, -bottom]);
    s.node_load("dead", 2, [-load, 0.0, 0.0, 0.0, 0.0, top]);
    s.allow_experimental();
    // The first order by stages leaves out the same bending.
    let staged = StagedOptions {
        stages: vec![ConstructionStage {
            id: "dead".into(),
            add: vec![1],
            loads: vec![StageLoad {
                case: "dead".into(),
                factor: 1.0,
                only_new: false,
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut found = |slenderness: Value| {
        let mut check = json!({"members": [1], "section": "beam", "strength": ["dead"]});
        check["slenderness"] = slenderness;
        s.concrete_design(design(json!([check])));
        let read = |r: Results| r.concrete_members[0].strength.clone().unwrap();
        (
            read(s.static_linear().unwrap()),
            read(s.staged_construction(&staged).unwrap()),
        )
    };
    // Effective length half as long again.
    let (stiffness, factor) = (2e7, 1.5);
    let (bent, staged) =
        found(json!({"stiffness": [1e9, stiffness], "length_factors": [1.0, factor]}));
    let k = math::sqrt(load / stiffness) * factor;
    let x = bent.position * length;
    let exact =
        (bottom * math::sin(k * (length - x)) + top * math::sin(k * x)) / math::sin(k * length);
    assert!(x > 0.0 && x < length && exact > 1.1 * top);
    assert!((bent.force[2].abs() - exact).abs() < 1e-6 * exact);
    assert!((staged.force[2] - bent.force[2]).abs() < 1e-6 * exact);
    // The bow acts in one bending at a time, to the worse side.
    let (bowed, _) = found(json!({"stiffness": [1e9, stiffness], "bow": [0.0, 0.02],
        "length_factors": [1.0, factor]}));
    assert!(bowed.utilization > bent.utilization);
    let ratio = load * factor * factor * length * length
        / (stiffness * std::f64::consts::PI * std::f64::consts::PI);
    let x = bowed.position * length;
    let first =
        (bottom * math::sin(k * (length - x)) + top * math::sin(k * x)) / math::sin(k * length);
    let bow = load * 0.02 / (1.0 - ratio) * math::sin(std::f64::consts::PI * bowed.position);
    assert!((bowed.force[2].abs() - first - bow).abs() < 1e-6 * exact);
    // Beyond the buckling load, and with an analysis that already bends the member.
    let mut check = json!([{"members": [1], "section": "beam", "strength": ["dead"],
        "slenderness": {"stiffness": [1e9, 1e6]}}]);
    s.concrete_design(design(check.clone()));
    let fault = format!("{:?}", s.static_linear().unwrap_err());
    assert!(
        fault.contains("member 1, dead") && fault.contains("buckling"),
        "{fault}"
    );
    check[0]["strength"] = json!(["pDelta"]);
    s.concrete_design(design(check));
    let analysis = json!({"method": "pDelta", "options": {"tolerance": 1e-9,
        "max_iterations": 20, "displacement_scale": 1.0, "rotation_scale": 1.0, "gravity": {"case": "dead", "factor": 1.0},
        "lateral": {"case": "dead", "factor": 0.0}}});
    let found = validate(&s.document(analysis).to_string()).unwrap();
    assert!(found[0].cause.contains("count twice"), "{found:?}");
}

/// Without cracks and almost without bars, the deflection is that of the elastic analysis.
#[test]
fn deflections_match_the_analysis_until_the_concrete_cracks() {
    let mut design = design(json!([{"members": [1, 2, 3], "section": "beam"}]));
    // Turned: this beam is in space and its depth is along local z.
    let section = &mut design["sections"][0];
    section["shape"] = json!({"kind": "rectangle", "width": 0.6, "height": 0.3});
    section["bars"][0]["layout"]["points"] = json!([[-0.09, -0.24], [0.09, -0.24]]);
    section["service"] = json!({"curvature": {"tensile_strength": 1e9, "persistence": 1.0}});
    section.as_object_mut().unwrap().remove("webs");
    section.as_object_mut().unwrap().remove("shear");
    section["bars"][0]["area"] = json!(1e-12);
    let mut s = Structure::space().with_units(UnitSystem::NewtonMillimeter);
    let mut x = 0.0;
    for (i, step) in [0.0, 1700.0, 2300.0, 2000.0].iter().enumerate() {
        x += step;
        s.node(i as u32 + 1, [x, 0.0, 0.0]);
    }
    s.material("c", &[("E", 26e3), ("G", 1e4)]);
    s.section(
        "deep",
        &[("A", 18e4), ("J", 3e9), ("Iy", 5.4e9), ("Iz", 1.35e9)],
    );
    for i in 1..4 {
        s.member(i, [i, i + 1], "deep", "c");
        s.uniform_load("dead", i, [0.0, 4.0, -20.0]);
    }
    s.support(1, &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx]);
    s.support(4, &[Dof::Uy, Dof::Uz]);
    s.node_load("dead", 3, [0.0, 0.0, -30e3, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    let mut found = |design: &Value| {
        s.concrete_design(design.clone());
        s.static_linear().unwrap()
    };
    design["deflections"] = json!([
        {"id": "whole", "members": [1, 2, 3], "service": ["dead"]},
        {"id": "part", "members": [1, 2], "service": ["dead"], "reference": "chord"}]);
    let elastic = found(&design);
    let [whole, part] = elastic.concrete_deflections.as_slice() else {
        panic!("two beams");
    };
    assert_eq!((whole.from.as_str(), whole.cracked), ("dead", 0.0));
    close(whole.length, 6000.0);
    close(part.length, 4000.0);
    // The nodes move less than the middle, and by the same diagram: check one with a mesh.
    let [dy, dz] = whole.deflection;
    let fine = |x: f64| {
        // 5 q L⁴/384 at the middle bounds the uniform part; the force is at 4 m of 6.
        let (l, a, b) = (6000.0, x, 2000.0);
        let force = 30e3 * b * a * (l * l - b * b - a * a) / (6.0 * l);
        let uniform = 20.0 * a * (l * l * l - 2.0 * l * a * a + a * a * a) / 24.0;
        (force + uniform) / (26e3 * 5.4e9)
    };
    assert!((dz + fine(whole.position)).abs() < 1e-6 * dz.abs(), "{dz}");
    let sideways = |x: f64| {
        4.0 * x * (6000.0f64 * 6000.0 * 6000.0 - 12000.0 * x * x + x * x * x)
            / 24.0
            / (26e3 * 1.35e9)
    };
    assert!((dy.abs() - sideways(whole.position)).abs() < 1e-6 * dy.abs());
    // The analysis moves the inner nodes, and the chord of the part takes its end away.
    let at = |node: u32| elastic.case("dead").unwrap().node(node).unwrap().uz();
    assert!((at(3) + fine(4000.0)).abs() < 1e-6 * fine(4000.0));
    let moved = -fine(part.position) + part.position / 4000.0 * fine(4000.0);
    assert!((part.deflection[1] - moved).abs() < 1e-6 * moved.abs());
    // The shear of a beam between supports adds M/(G As), and the chord of the part takes its
    // end away.
    let mut soft = design.clone();
    for beam in soft["deflections"].as_array_mut().unwrap() {
        beam["shear_stiffness"] = json!([6e8, 3e7]);
    }
    let sheared = found(&soft);
    let moment = |x: f64| 20.0 * x * (6000.0 - x) / 2.0 + 30e3 * x.min(2.0 * (6000.0 - x)) / 3.0;
    let slid = |x: f64| moment(x) / 3e7;
    let [whole, part] = sheared.concrete_deflections.as_slice() else {
        panic!("two beams");
    };
    let expected = -fine(whole.position) - slid(whole.position);
    assert!((whole.deflection[1] - expected).abs() < 1e-6 * expected.abs());
    let y = 4.0 * whole.position * (6000.0 - whole.position) / 2.0 / 6e8;
    let expected = sideways(whole.position) + y;
    assert!((whole.deflection[0].abs() - expected).abs() < 1e-6 * expected);
    let total = |x: f64| fine(x) + slid(x);
    let expected = part.position / 4000.0 * total(4000.0) - total(part.position);
    assert!((part.deflection[1] - expected).abs() < 1e-6 * expected.abs());
    soft["deflections"][0]["shear_stiffness"] = json!([0.0, 1.0]);
    s.concrete_design(soft);
    let fault = format!("{:?}", s.static_linear().unwrap_err());
    assert!(fault.contains("deflections[0]"), "{fault}");
    let mut found = |design: &Value| {
        s.concrete_design(design.clone());
        s.static_linear().unwrap()
    };
    // Cracks and shrinkage deflect it more.
    let section = &mut design["sections"][0];
    section["bars"][0]["area"] = json!(1.5e-3);
    section["service"]["curvature"] = json!({"tensile_strength": 2.5e6, "persistence": 0.5});
    let cracked = found(&design).concrete_deflections[0].clone();
    assert!(cracked.cracked > 0.5 && cracked.deflection[1] < 1.3 * dz);
    design["sections"][0]["service"]["curvature"]["shrinkage"] = json!(3e-4);
    let dry = found(&design).concrete_deflections[0].clone();
    assert!(dry.deflection[1] < 1.02 * cracked.deflection[1]);
    // A stretch without a section with curvature.
    design["members"][0]["range"] = json!([0.0, 0.8]);
    s.concrete_design(design);
    let fault = format!("{:?}", s.static_linear().unwrap_err());
    assert!(
        fault.contains("covers member 1 from x/L 0.8 to 1"),
        "{fault}"
    );
}

/// Shear without a web is compared with a plain strength, or the engine says that it is not.
#[test]
fn no_shear_is_left_out_in_silence() {
    let mut design = design(json!([{"members": [1], "section": "beam", "strength": ["dead"]}]));
    let mut s = beam(UnitSystem::Si, 20e3, [0.18, 5.4e-3], 26e9);
    let mut found = |design: &Value| {
        s.concrete_design(design.clone());
        s.static_linear().unwrap()
    };
    let warned = |r: &engine_api::Results| {
        let mut all = r.warnings();
        all.any(|w| w.starts_with("API-W-UNCHECKED-SHEAR"))
    };
    assert!(!warned(&found(&design)));
    let section = &mut design["sections"][0];
    section.as_object_mut().unwrap().remove("webs");
    section.as_object_mut().unwrap().remove("shear");
    let silent = found(&design);
    assert!(warned(&silent));
    let left = silent.concrete_members[0].unresisted.unwrap();
    close(left.shear[0], 60e3);
    design["sections"][0]["shear"] = json!({"plain": {"y": 80e3, "torsion": 5e3}});
    let plain = found(&design);
    assert!(!warned(&plain));
    let checked = &plain.concrete_members[0];
    close(checked.plain.as_ref().unwrap().utilization, 0.75);
    assert!(checked.stirrups.is_none());
    close(checked.unresisted.unwrap().shear[0], 0.0);
}

/// A cantilever fixed at either end, whose shear does not turn the fixed section.
#[test]
fn shear_deflects_a_cantilever_from_both_ends() {
    for fixed in [1, 2] {
        let mut design = design(json!([{"members": [1], "section": "beam"}]));
        let section = &mut design["sections"][0];
        section["shape"] = json!({"kind": "rectangle", "width": 0.6, "height": 0.3});
        section["bars"][0]["layout"]["points"] = json!([[-0.09, -0.24], [0.09, -0.24]]);
        section["bars"][0]["area"] = json!(1e-12);
        section["service"] = json!({"curvature": {"tensile_strength": 1e9, "persistence": 1.0}});
        section.as_object_mut().unwrap().remove("webs");
        section.as_object_mut().unwrap().remove("shear");
        let mut s = Structure::space();
        s.node(1, [0.0; 3]).node(2, [2.0, 0.0, 0.0]);
        s.material("c", &[("E", 26e9), ("G", 1e10)]);
        s.section(
            "deep",
            &[("A", 0.18), ("J", 3e-3), ("Iy", 5.4e-3), ("Iz", 1.35e-3)],
        );
        s.member(1, [1, 2], "deep", "c");
        s.support(
            fixed,
            &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz],
        );
        s.uniform_load("dead", 1, [0.0, 0.0, -20e3]);
        s.node_load("dead", 3 - fixed, [0.0, 9e3, -30e3, 0.0, 0.0, 0.0]);
        s.allow_experimental();
        design["deflections"] = json!([{"id": "arm", "members": [1], "service": ["dead"],
            "reference": if fixed == 1 { "start" } else { "end" },
            "shear_stiffness": [4e7, 5e7]}]);
        s.concrete_design(design);
        let results = s.static_linear().unwrap();
        let found = &results.concrete_deflections[0];
        let ei = 26e9 * 5.4e-3;
        let bent = 20e3 * 16.0 / 8.0 / ei + 30e3 * 8.0 / 3.0 / ei;
        let slid = (20e3 * 2.0 + 30e3 * 2.0) / 5e7;
        assert!(
            (found.deflection[1] + bent + slid).abs() < 1e-6 * bent,
            "{found:?}"
        );
        let side = 9e3 * 8.0 / 3.0 / (26e9 * 1.35e-3) + 9e3 * 2.0 / 4e7;
        assert!(
            (found.deflection[0] - side).abs() < 1e-6 * side,
            "{found:?}"
        );
        assert_eq!(found.position, if fixed == 1 { 2.0 } else { 0.0 });
    }
}
