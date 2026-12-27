//! Every place of `concrete_design.members`, and its cut bars, against sections by hand; see
//! `provenance/ENG-SEC-005.md`.
use engine_api::{run, CancelToken, ConcreteStation, Results, Structure};
use engine_core::math;
use engine_core::units::UnitSystem;
use engine_core::Dof;
use serde_json::{json, Value};

const FY: f64 = 420e6;
/// Stress of the block over the width, N/m.
const BLOCK: f64 = 21e6 * 0.3;
/// From the compressed face to the bars, and half of the height, m.
const DEPTH: f64 = 0.54;
const HALF: f64 = 0.3;
/// Areas of the bars that are cut and of those that are not, m².
const CUT: f64 = 1000e-6;
const WHOLE: f64 = 600e-6;
/// Factored load, N/m, over a span of 6 m.
const LOAD: f64 = 30e3;

#[track_caller]
fn near(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1e-9),
        "{actual} is not {expected}"
    );
}

/// Moment of a section with its bars at one face that yield, and compression `axial`.
fn resisted(area: f64, axial: f64) -> f64 {
    let tension = area * FY;
    let push = tension + axial;
    push * (HALF - push / BLOCK / 2.0) + tension * (DEPTH - HALF)
}

fn moment(position: f64) -> f64 {
    let x = 6.0 * position;
    LOAD * x * (6.0 - x) / 2.0
}

fn design(members: Value) -> Value {
    let layer = |area: f64, at: [[f64; 2]; 2]| {
        json!({"steel": "s", "area": area / 2.0,
            "layout": {"kind": "points", "points": at}})
    };
    json!({
        "concretes": [{"id": "c", "curve": {"kind": "block", "stress": 21e6, "depth_ratio": 0.85}}],
        "steels": [{"id": "s", "curve": {"kind": "elastic_plastic", "modulus": 200e9,
            "yield_stress": FY}}],
        "sections": [{"id": "beam", "concrete": "c",
            "shape": {"kind": "rectangle", "width": 0.3, "height": 0.6},
            "bars": [layer(CUT, [[-0.24, -0.05], [-0.24, 0.05]]),
                layer(WHOLE, [[-0.24, -0.1], [-0.24, 0.1]])],
            "strength": {"crushing": 0.003},
            "webs": [{"id": "v", "width": 0.3, "lever_arm": 0.48, "concrete": 5e4,
                "strut_stress": 12e6, "strut_cot": 1.0,
                "stirrups": {"area": 157e-6, "legs": 2, "spacing": 0.15, "strength": FY}}],
            "shear": {"y": "v"}}],
        "members": members})
}

fn beam(units: UnitSystem, load: f64) -> Structure {
    let mut s = Structure::plane().with_units(units);
    s.node(1, [0.0; 3]).node(2, [6.0, 0.0, 0.0]);
    let modulus = if units == UnitSystem::Si { 26e9 } else { 26e6 };
    s.material("c", &[("E", modulus)]);
    s.section("b", &[("A", 0.18), ("I", 5.4e-3)]);
    s.member(1, [1, 2], "b", "c");
    s.support(1, &[Dof::Ux, Dof::Uy]).support(2, &[Dof::Uy]);
    s.uniform_load("dead", 1, [0.0, -load, 0.0]);
    s.allow_experimental();
    s
}

fn solve(s: &mut Structure, design: Value) -> Results {
    s.concrete_design(design);
    s.static_linear().unwrap()
}

fn cut_beam() -> Value {
    design(
        json!([{"members": [1], "section": "beam", "strength": ["dead"],
        "bars": [{"group": 0, "range": [0.2, 0.7], "anchorage": [0.6, 0.0]}],
        "stations": {"required_steel": true}, "shear_resisted": true}]),
    )
}

fn at<'a>(all: &'a [ConcreteStation], position: f64, beside: Option<&str>) -> &'a ConcreteStation {
    let found = |s: &&ConcreteStation| {
        (s.position - position).abs() < 1e-12 && s.beside.as_deref() == beside
    };
    all.iter().find(found).unwrap()
}

#[test]
fn cut_bars_work_with_the_part_that_their_anchorage_gives() {
    let results = solve(&mut beam(UnitSystem::Si, LOAD), cut_beam());
    let member = &results.concrete_members[0];
    let share = |x: f64| ((x - 0.2) * 6.0 / 0.6).clamp(0.0, 1.0);
    let places = [
        (0.2, Some("before"), 0.0),
        (0.2, Some("after"), 0.0),
        (0.25, None, share(0.25)),
        (0.3, None, 1.0),
        (0.5, None, 1.0),
        (0.7, Some("before"), 1.0),
        (0.7, Some("after"), 0.0),
        (0.75, None, 0.0),
    ];
    for (position, beside, share) in places {
        let s = at(&member.stations, position, beside);
        let whole = resisted(WHOLE + share * CUT, 0.0);
        near(s.force.unwrap()[2], moment(position), 1e-9);
        near(s.moments[1][1].unwrap(), whole, 1e-8);
        near(s.utilization.unwrap(), moment(position) / whole, 1e-8);
        let constant = s.constant_axial.as_ref().unwrap();
        near(
            constant.utilization.unwrap(),
            moment(position) / whole,
            1e-8,
        );
    }
    // It ends where the bars that go on do not resist alone.
    let worst = member.strength.as_ref().unwrap();
    near(worst.position, 0.7, 1e-12);
    near(worst.utilization, moment(0.7) / resisted(WHOLE, 0.0), 1e-8);
    // The ends hold no moment, and the bars that go on are there.
    assert_eq!(at(&member.stations, 0.0, None).utilization, Some(0.0));
}

#[test]
fn the_required_steel_is_the_least_that_resists() {
    let results = solve(&mut beam(UnitSystem::Si, LOAD), cut_beam());
    let stations = &results.concrete_members[0].stations;
    // M = T (d - T / (2 b s)): the least root.
    let needed = |m: f64| {
        let a = 1.0 / (2.0 * BLOCK);
        (DEPTH - math::sqrt(DEPTH * DEPTH - 4.0 * a * m)) / (2.0 * a) / FY
    };
    for (position, beside, works) in [
        (0.5, None, 1.0),
        (0.25, None, 0.5),
        (0.7, Some("after"), 0.0),
    ] {
        let s = at(stations, position, beside);
        let whole = needed(moment(position));
        for (steel, own, other) in [
            (&s.required_steel[0], works * CUT, WHOLE),
            (&s.required_steel[1], WHOLE, works * CUT),
        ] {
            near(steel.provided, own, 1e-9);
            near(steel.area.unwrap(), (whole - other).max(0.0), 5e-6);
        }
    }
    let end = at(stations, 1.0, None);
    assert_eq!(end.required_steel[0].area, Some(0.0));
}

#[test]
fn no_area_is_enough_for_a_moment_beyond_the_concrete() {
    let members = json!([{"members": [1], "section": "beam", "strength": ["dead"],
        "stations": {"required_steel": true}}]);
    let results = solve(&mut beam(UnitSystem::Si, 400e3), design(members));
    let middle = at(&results.concrete_members[0].stations, 0.5, None);
    assert!(middle.utilization.unwrap() > 1.0);
    assert_eq!(middle.required_steel[0].area, None);
}

#[test]
fn shear_gives_what_it_resists() {
    let results = solve(&mut beam(UnitSystem::Si, LOAD), cut_beam());
    let member = &results.concrete_members[0];
    let steel = 157e-6 / 0.15 * FY * 0.48;
    let stirrups = member.stirrups.as_ref().unwrap();
    let hand = 5e4 + steel;
    near(stirrups.resisted[0].unwrap(), hand, 1e-9);
    assert_eq!(stirrups.resisted[1], None);
    let first = at(&member.stations, 0.0, None).shear.as_ref().unwrap();
    near(first.shear[0].abs(), 90e3, 1e-9);
    near(first.resisted[0].unwrap(), hand, 1e-9);
}

#[test]
fn an_axial_force_that_stays_gives_another_strength() {
    let mut options = design(json!([]));
    options.as_object_mut().unwrap().remove("members");
    let (axial, asked) = (4e5, 200e3);
    options["sections"][0]["strength"]["constant_axial"] = json!(true);
    options["sections"][0]["strength"]["demands"] = json!([
        {"id": "m", "force": [-axial, 0.0, asked]},
        {"id": "axial", "force": [-axial, 0.0, 0.0]},
        {"id": "crushed", "force": [-1e7, 0.0, asked]}]);
    let input = json!({"schema": "engine-input/1", "units": "SI",
        "model": {"axes": "Z-up", "nodes": [], "members": [], "sections": [], "laws": [],
            "supports": [], "masses": []},
        "cases": [], "combinations": [], "options": {"allow_experimental": true},
        "analyses": [{"method": "concreteSections", "options": options}]});
    let output = run(&input.to_string(), &CancelToken::new(), |_| {});
    let found: Value = serde_json::from_str(&output.document).unwrap();
    let demands = &found["concrete_sections"][0]["strength"]["demands"];
    let fixed = &demands[0]["constant_axial"];
    let hand = resisted(WHOLE + CUT, axial);
    near(fixed["resisted"]["force"][2].as_f64().unwrap(), hand, 1e-8);
    near(
        fixed["resisted"]["force"][0].as_f64().unwrap(),
        -axial,
        1e-8,
    );
    near(fixed["utilization"].as_f64().unwrap(), asked / hand, 1e-8);
    assert_eq!(demands[1]["constant_axial"], json!({"utilization": 0.0}));
    assert_eq!(demands[2]["constant_axial"], json!({"utilization": null}));
}

#[test]
fn bars_give_their_stress_under_the_forces_of_strength() {
    let change = |members: Value| {
        let mut d = design(members);
        // The curves of strength are those of service, so both states are the same.
        d["concretes"][0] = json!({"id": "c", "service_modulus": 26e9,
            "curve": {"kind": "points", "points": [[0.003, 78e6]]}});
        d["steels"][0]["service_modulus"] = json!(200e9);
        d["sections"][0]["service"] = json!({});
        d
    };
    let members = json!([{"members": [1], "section": "beam", "strength": ["dead"],
        "service": ["dead"], "stations": {"bar_stress": true}}]);
    let results = solve(&mut beam(UnitSystem::Si, LOAD), change(members));
    let member = &results.concrete_members[0];
    let bars = at(&member.stations, 0.5, None).bar_stress.as_ref().unwrap();
    // Cracked elastic section by hand, without the concrete that the bars take away.
    let (n, area) = (200.0 / 26.0, CUT + WHOLE);
    let c = (-n * area + math::sqrt(n * n * area * area + 2.0 * 0.3 * n * area * DEPTH)) / 0.3;
    let hand = moment(0.5) / (area * (DEPTH - c / 3.0));
    near(bars.stress[1], hand, 1e-6);
    near(bars.strain[1], hand / 200e9, 1e-6);
    near(
        bars.stress[1],
        member.steel_stress.as_ref().unwrap().stress,
        1e-6,
    );
    // A block has no state between nothing and its strength.
    let members = json!([{"members": [1], "section": "beam", "strength": ["dead"],
        "stations": {"bar_stress": true}}]);
    let mut s = beam(UnitSystem::Si, LOAD);
    let failure = s.concrete_design(design(members)).static_linear();
    assert!(failure.unwrap_err().to_string().contains("bar_stress"));
}

#[test]
fn a_spectrum_is_enclosed_by_the_stations_at_both_sides_of_a_cut() {
    // Cantilever with masses at the middle and at the top: two modes with other diagrams.
    let column = |nodes: &[f64], cut: Option<f64>, count: Option<usize>| {
        let mut s = Structure::plane();
        for (i, z) in nodes.iter().enumerate() {
            s.node(i as u32 + 1, [0.0, *z, 0.0]);
        }
        s.material("c", &[("E", 26e9)]);
        s.section("b", &[("A", 0.18), ("I", 5.4e-3)]);
        let members: Vec<u32> = (1..nodes.len() as u32).collect();
        for &id in &members {
            s.member(id, [id, id + 1], "b", "c");
        }
        s.fixed(1);
        for (i, z) in nodes.iter().enumerate() {
            if *z == 4.0 || *z == 8.0 {
                s.mass(i as u32 + 1, [2e4, 0.0, 0.0, 0.0, 0.0, 0.0]);
            }
        }
        s.node_load("none", 2, [0.0; 6]);
        let table = json!({"pairs": [[0.0, 5.0], [5.0, 5.0]], "damping": 0.05,
            "units": "periodSecondsAccelerationMetersPerSecondSquared",
            "interpolation": "linear", "extrapolation": "error"});
        let mut check = json!({"members": [1], "section": "beam", "strength": ["quake"],
            "stations": {}});
        if let Some(cut) = cut {
            check["bars"] = json!([{"group": 0, "range": [0.0, cut]}]);
        }
        if let Some(count) = count {
            check["stations"]["count"] = json!(count);
        }
        s.concrete_design(design(json!([check])));
        s.allow_experimental();
        let options = json!({"mode_count": 2, "mass_kind": "lumped",
            "modal_combination": "cqc", "directional_combination": "srss",
            "directional_factors": [1.0],
            "directions": [{"direction": [1.0, 0.0, 0.0], "spectra": [table]}],
            "combinations": [{"id": "quake", "spectrum_factor": 1.0,
                "static_loads": [{"case": "none", "factor": 1.0}]}]});
        let document = s.document(json!({"method": "responseSpectrum", "options": options}));
        let output = run(&document.to_string(), &CancelToken::new(), |_| {});
        let found: Value = serde_json::from_str(&output.document).unwrap();
        assert!(
            found["concrete_members"].is_array(),
            "{}",
            found["diagnostics"]
        );
        found["concrete_members"][0]["stations"].clone()
    };
    let worst = |stations: &Value, position: f64, beside: Option<&str>| {
        let all = stations.as_array().unwrap().iter().filter(|s| {
            (s["position"].as_f64().unwrap() - position).abs() < 1e-9
                && s.get("beside").and_then(Value::as_str) == beside
        });
        let moments = all.map(|s| s["force"][2].as_f64().unwrap().abs());
        moments.fold(0.0, f64::max)
    };
    let cut = column(&[0.0, 4.0, 8.0], Some(0.4), None);
    let split = column(&[0.0, 1.6, 4.0, 8.0], None, None);
    let (given, exact) = (worst(&cut, 0.4, Some("after")), worst(&split, 1.0, None));
    assert!(
        exact > 0.0 && given >= exact * (1.0 - 1e-9),
        "{given} {exact}"
    );
    assert!(given < 1.4 * exact, "{given} {exact}");
    // With a chosen place there, the analysis gives it.
    let chosen = column(&[0.0, 4.0, 8.0], Some(0.4), Some(6));
    near(worst(&chosen, 0.4, Some("after")), exact, 1e-9);
}

/// A load that grows from 0 to `LOAD` over 6 m, read at 20 even parts, against its integrals.
#[test]
fn the_places_of_a_member_are_chosen() {
    let solved = |count: Option<usize>, bars: Value| {
        let mut s = beam(UnitSystem::Si, 0.0);
        s.node(3, [9.0, 0.0, 0.0]).member(2, [2, 3], "b", "c");
        let mut document = s.document(json!({"method": "linearStatic"}));
        document["cases"] = json!([{"name": "dead", "loads": [], "member_trapezoidal_loads": [
            {"member": 1, "start": 0, "end": 1, "force_per_length_start": [0, 0, 0],
            "force_per_length_end": [0, -LOAD, 0]}]}]);
        document["concrete_design"] = design(json!([{"members": [1], "section": "beam",
            "strength": ["dead"], "bars": bars, "stations": {}}]));
        if let Some(count) = count {
            document["concrete_design"]["members"][0]["stations"]["count"] = json!(count);
        }
        let output = run(&document.to_string(), &CancelToken::new(), |_| {});
        serde_json::from_str::<Value>(&output.document).unwrap()
    };
    let (few, many) = (solved(None, json!([])), solved(Some(21), json!([])));
    let list = |d: &Value| {
        d["concrete_members"][0]["stations"]
            .as_array()
            .unwrap()
            .clone()
    };
    assert!(list(&few).len() < 8, "{few}");
    let all = list(&many);
    for k in 0..=20 {
        let place = f64::from(k) / 20.0;
        let at = |s: &&Value| s["position"] == json!(place);
        assert_eq!(all.iter().filter(at).count(), 1, "{place}");
        let (s, x) = (all.iter().find(at).unwrap(), 6.0 * place);
        let near = |found: &Value, expected: f64| {
            let found = found.as_f64().unwrap();
            assert!(
                (found - expected).abs() < 1e-9 * LOAD * 6.0,
                "{found} {expected}"
            );
        };
        near(&s["force"][2], LOAD * x * (36.0 - x * x) / 36.0);
        near(&s["shear"]["shear"][0], -LOAD * (12.0 - x * x) / 12.0);
    }
    // No place was lost, and the other member keeps its own.
    for s in list(&few) {
        assert!(all.iter().any(|t| t["position"] == s["position"]));
    }
    let own = |d: &Value| d["cases"][0]["members"][1].clone();
    assert_eq!(own(&few), own(&many));
    // It ends its bars between two of them, and each side is once.
    let cut = solved(Some(21), json!([{"group": 0, "range": [0.2, 0.7]}]));
    let sides = |x: f64| {
        list(&cut)
            .iter()
            .filter(|s| s["position"] == json!(x))
            .count()
    };
    assert_eq!((sides(0.2), sides(0.25), sides(0.7)), (2, 1, 2));
    for count in [0, 1, 1002] {
        let wrong = solved(Some(count), json!([]));
        assert!(
            wrong.to_string().contains("`count` goes from 2 to 1001"),
            "{wrong}"
        );
    }
}

#[test]
fn stations_follow_the_units() {
    let si = solve(&mut beam(UnitSystem::Si, LOAD), cut_beam());
    let kilo = solve(
        &mut beam(UnitSystem::KilonewtonMeter, LOAD / 1e3),
        cut_beam(),
    );
    let [a, b] = [&si, &kilo].map(|r| at(&r.concrete_members[0].stations, 0.5, None));
    near(b.force.unwrap()[2], a.force.unwrap()[2] / 1e3, 1e-9);
    near(
        b.moments[1][1].unwrap(),
        a.moments[1][1].unwrap() / 1e3,
        1e-9,
    );
    near(
        b.required_steel[0].area.unwrap(),
        a.required_steel[0].area.unwrap(),
        1e-9,
    );
}

#[test]
fn mistakes_say_what_to_change() {
    let refused = |change: Value, text: &str| {
        let mut d = cut_beam();
        for (key, value) in change.as_object().unwrap() {
            d["members"][0][key] = value.clone();
        }
        let failure = beam(UnitSystem::Si, LOAD)
            .concrete_design(d)
            .static_linear();
        let message = failure.unwrap_err().to_string();
        assert!(message.contains(text), "{message}");
    };
    refused(json!({"bars": [{"group": 2}]}), "has 2 groups");
    refused(
        json!({"bars": [{"group": 0, "range": [0.7, 0.2]}]}),
        "`range`",
    );
    refused(
        json!({"bars": [{"group": 0, "range": [0.0, 0.5]}, {"group": 1, "range": [0.0, 0.5]}]}),
        "no bar of the section works here",
    );
}
