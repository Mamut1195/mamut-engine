//! Combined footings and straps of `foundations`, and their concrete, against equilibrium by
//! hand; see `provenance/ENG-GEO-019.md`.
use engine_api::{
    ConcreteFooting, ConcreteStrap, ConcreteStrapCase, Results, Spectrum, SpectrumCombination,
    SpectrumOptions, StrapStation, Structure,
};
use engine_core::units::UnitSystem;
use engine_core::Dof;
use serde_json::{json, Value};

const ALL: [Dof; 6] = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];
const THICK: f64 = 0.5;

#[track_caller]
fn near(actual: f64, expected: f64) {
    let error = (actual - expected).abs();
    assert!(error <= 1e-7 * expected.abs(), "{actual} is not {expected}");
}

/// Columns of 4 m on fixed supports, each with `[Fx, Fy, Fz]` in SI on its top.
fn columns(units: UnitSystem, all: &[([f64; 2], [f64; 3])]) -> Structure {
    let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
    let mut s = Structure::space().with_units(units);
    s.material("c", &[("E", 25e9 * kilo), ("G", 1e10 * kilo), ("rho", 0.0)]);
    s.section("s", &[("A", 0.16), ("Iy", 2e-3), ("Iz", 2e-3), ("J", 3e-3)]);
    for (i, ([x, y], force)) in (1..).zip(all) {
        s.node(i, [*x, *y, 0.0]).node(100 + i, [*x, *y, 4.0]);
        s.support(i, &ALL);
        s.member(i, [i, 100 + i], "s", "c");
        let [fx, fy, fz] = force.map(|v| v * kilo);
        s.node_load("P", 100 + i, [fx, fy, fz, 0.0, 0.0, 0.0]);
    }
    s.allow_experimental();
    s
}

fn with(mut one: Value, change: Value) -> Value {
    for (key, value) in change.as_object().unwrap() {
        one[key] = value.clone();
    }
    one
}

fn solve(s: &mut Structure, foundations: Value, design: Value) -> Results {
    s.foundations(foundations);
    s.concrete_design(design);
    s.static_linear().unwrap()
}

/// 6 m by 2 m under 600 kN at 1 m from its start and 900 kN at 13/3 m: 250 kN/m under all of
/// it. The row goes along `along`, and the first node is the one with 600 kN.
fn pair(along: [f64; 2], push: [f64; 2]) -> Vec<([f64; 2], [f64; 3])> {
    let at = |s: f64| [2.0 + s * along[0], -1.0 + s * along[1]];
    vec![
        (at(1.0), [push[0], push[1], -600e3]),
        (at(13.0 / 3.0), [0.0, 0.0, -900e3]),
    ]
}

fn combined(change: Value) -> Value {
    let one = json!({"id": "F", "node": 1, "more_nodes": [2], "size": [6.0, 2.0],
        "offset": [2.0, 0.0], "thickness": THICK, "weight": 90e3, "strength": ["P"]});
    with(one, change)
}

fn design(change: Value) -> Value {
    let one = json!({"footing": "F", "size": [0.4, 0.3], "strength": ["P"], "bands": [2.0, 1.2],
        "shear_distances": [0.43, 0.43],
        "more_columns": [{"node": 2, "size": [0.5, 0.6]}]});
    with(one, change)
}

#[test]
fn a_combined_footing_is_a_beam_along_its_row() {
    for units in [UnitSystem::Si, UnitSystem::KilonewtonMeter] {
        let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
        // The same footing in two directions of the plan.
        for along in [[1.0, 0.0], [0.6, 0.8]] {
            let mut s = columns(units, &pair(along, [0.0; 2]));
            let ground = combined(json!({"along": [along[0], along[1], 0.0]}));
            let results = solve(
                &mut s,
                json!({"footings": [ground]}),
                json!({"footings": [design(json!({}))]}),
            );
            let f = &results.footings[0];
            near(f.pressure.as_ref().unwrap().pressure, 1590e3 / 12.0 * kilo);
            assert_eq!(f.contact.as_ref().unwrap().fraction, 1.0);
            let c = &results.concrete_footings[0];
            let find = |direction: &str, face: &str| {
                let mut all = c.bending.iter();
                all.find(|b| b.direction == direction && b.face == face)
                    .unwrap()
            };
            // The top between the columns, where the shear is zero: 600/250 = 2.4 m.
            let top = find("along", "top");
            near(
                top.moment,
                (600e3 * 1.4 - 250e3 * 2.4 * 2.4 / 2.0) / 2.0 * kilo,
            );
            near(top.at.unwrap(), 1.4);
            // The bottom beyond the second column, whose face is at 13/3 + 0.25 m.
            let arm = 6.0 - 13.0 / 3.0 - 0.25;
            let bottom = find("along", "bottom");
            near(bottom.moment, 250e3 * arm * arm / 2.0 / 2.0 * kilo);
            near(bottom.at.unwrap(), 13.0 / 3.0 + 0.25 - 1.0);
            // Shear between the columns at 0.43 m from each face, on the longer side.
            let left = 600e3 - 250e3 * (1.2 + 0.43);
            let right = 250e3 * (13.0 / 3.0 - 0.25 - 0.43) - 600e3;
            assert!(right > left);
            near(c.shear[0].force, right / 2.0 * kilo);
            // Across the row, each column takes its load in its own 1.2 m.
            let across = find("across", "bottom");
            assert_eq!(across.node, Some(2));
            near(across.moment, 900e3 / 2.0 * 0.7 * 0.7 / 2.0 / 1.2 * kilo);
            assert!(!c
                .bending
                .iter()
                .any(|b| b.direction == "across" && b.face == "top"));
            // 0.85 − 0.43 m beyond the first column, 0.7 − 0.43 m beyond the second.
            let shear = &c.shear[1];
            assert_eq!(shear.node, Some(1));
            near(shear.force, 600e3 / 2.0 * 0.42 / 1.2 * kilo);
        }
    }
}

#[test]
fn a_moment_across_the_row_stays_with_its_column() {
    // 20 kN across at the top of the first column: 90 kN·m at the base.
    let mut s = columns(UnitSystem::Si, &pair([1.0, 0.0], [0.0, 20e3]));
    let ground = json!({"footings": [combined(json!({}))]});
    // The first column asks more now, on the side it is pushed to.
    let c = solve(&mut s, ground, json!({"footings": [design(json!({}))]}));
    let c = &c.concrete_footings[0];
    let first = beyond(0.85, 600e3, 90e3);
    assert!(first > beyond(0.7, 900e3, 0.0));
    let found = c.bending.iter().find(|b| b.direction == "across").unwrap();
    assert_eq!(found.node, Some(1));
    near(found.moment, first / 1.2);
}

/// Moment about `1 − arm` of the pressure n/2 + 1.5·m·y over 2 m, from there to 1.
fn beyond(arm: f64, n: f64, m: f64) -> f64 {
    let at = 1.0 - arm;
    n / 2.0 * arm * arm / 2.0 + 1.5 * m * ((1.0 - at * at * at) / 3.0 - at * (1.0 - at * at) / 2.0)
}

#[test]
fn what_uplift_changes_is_shared_by_the_loads() {
    let push = 150e3;
    let mut s = columns(UnitSystem::Si, &pair([1.0, 0.0], [0.0, push]));
    let ground = json!({"footings": [combined(json!({"weight": 0.0}))]});
    let one = design(json!({"size": [0.4, 0.4],
        "more_columns": [{"node": 2, "size": [0.4, 0.4]}]}));
    let results = solve(&mut s, ground, json!({"footings": [one]}));
    // e = 0.45 m of 1: 1.65 m of the 2 touch the ground.
    near(
        results.footings[0].contact.as_ref().unwrap().fraction,
        0.825,
    );
    let whole = 2.0 * 1500e3 / 1.65 * (0.8 * 0.8 / 2.0 - 0.8 * 0.8 * 0.8 / 6.0 / 1.65);
    let own = [beyond(0.8, 600e3, 4.5 * push), beyond(0.8, 900e3, 0.0)];
    let c = &results.concrete_footings[0];
    let mut across = c.bending.iter().filter(|b| b.direction == "across");
    let found = across.find(|b| b.face == "bottom").unwrap();
    assert_eq!(found.node, Some(1));
    near(
        found.moment,
        (own[0] + 0.4 * (whole - own[0] - own[1])) / 1.2,
    );
}

#[test]
fn a_column_punches_its_own_part_of_the_ground() {
    let mut s = columns(UnitSystem::Si, &pair([1.0, 0.0], [0.0; 2]));
    let around = |distance: f64| {
        json!({"corners": "square", "moment_shares": [0.4, 0.4],
        "perimeters": [{"distance": distance, "depth": 0.43, "strength": 1e6}]})
    };
    let one = design(json!({"punching": around(0.2),
        "more_columns": [{"node": 2, "size": [0.5, 0.6], "punching": around(0.215)}]}));
    let ground = json!({"footings": [combined(json!({}))]});
    let c = solve(&mut s, ground.clone(), json!({"footings": [one]}));
    let [first, second] = c.concrete_footings[0].punching.as_slice() else {
        panic!("{:?}", c.concrete_footings[0].punching)
    };
    assert_eq!((first.node, second.node), (Some(1), Some(2)));
    // The ground gives back 125 kPa, without the weight.
    near(first.shear, -(600e3 - 125e3 * 0.8 * 0.7));
    near(second.shear, -(900e3 - 125e3 * 0.93 * 1.03));
    assert!(second.moments.iter().all(|m| m.abs() < 1e-3));
    near(second.stress, -second.shear / (2.0 * (0.93 + 1.03)) / 0.43);

    let far = design(json!({"bands": [2.0, 1.2], "punching": around(2.9)}));
    s.foundations(ground);
    s.concrete_design(json!({"footings": [far]}));
    let error = s.static_linear().unwrap_err().to_string();
    assert!(error.contains("reaches the column of node 2"), "{error}");
}

/// 800 kN at 0.2 m from the edge of 1.6 × 2.4 m, and 1200 kN on the center of 2.5 × 2.5 m.
fn tied() -> (Structure, Value) {
    let all = [
        ([0.2, 0.0], [0.0, 0.0, -800e3]),
        ([6.0, 0.0], [0.0, 0.0, -1200e3]),
    ];
    let foundations = json!({"footings": [
            {"id": "A", "node": 1, "size": [1.6, 2.4], "offset": [0.6, 0.0], "thickness": THICK,
                "strength": ["P"]},
            {"id": "B", "node": 2, "size": [2.5, 2.5], "thickness": THICK, "strength": ["P"]}],
        "straps": [{"id": "T", "footings": ["A", "B"]}]});
    (columns(UnitSystem::Si, &all), foundations)
}

/// Concrete of the strap of [`tied`] and of its first footing, with a change in the strap.
fn beam(change: Value) -> Value {
    let section = json!({"id": "beam", "concrete": "c",
        "shape": {"kind": "rectangle", "width": 0.8, "height": 0.4},
        "bars": [{"steel": "s", "area": 5e-4, "layout": {"kind": "points",
            "points": [[-0.13, -0.33], [0.13, -0.33], [-0.13, 0.33], [0.0, 0.33], [0.13, 0.33]]}}],
        "strength": {"crushing": 0.003}, "shear": {"plain": {"z": 300e3}}});
    let strap = json!({"strap": "T", "columns": [{"size": [0.4, 0.4]}, {"size": [0.4, 0.4]}],
        "section": "beam", "strength": ["P"], "shear_distance": 0.7});
    json!({"straps": [with(strap, change)],
        "footings": [{"footing": "A", "size": [0.4, 0.4], "strength": ["P"]}],
        "concretes": [{"id": "c",
            "curve": {"kind": "block", "stress": 20e6, "depth_ratio": 0.8}}],
        "steels": [{"id": "s",
            "curve": {"kind": "elastic_plastic", "modulus": 2e11, "yield_stress": 4e8}}],
        "sections": [section]})
}

#[test]
fn a_strap_centers_the_ground_under_both_footings() {
    let (mut s, foundations) = tied();
    let design = beam(json!({}));
    let results = solve(&mut s, foundations.clone(), design.clone());
    let first = 800e3 * 5.8 / 5.2;
    let second = 2000e3 - first;
    let [a, b] = results.footings.as_slice() else {
        panic!()
    };
    near(a.pressure.as_ref().unwrap().pressure, first / (1.6 * 2.4));
    near(b.pressure.as_ref().unwrap().pressure, second / 6.25);
    assert!(a.unstable.is_empty() && b.unstable.is_empty());
    // Zero shear at 800/(R/1.6) from the edge, still over the first footing.
    let zero = 800e3 / (first / 1.6);
    let peak = 800e3 * (zero - 0.2) - 800e3 * zero / 2.0;
    let strap = &results.concrete_straps[0];
    let strength = strap.strength.as_ref().unwrap();
    near(strength.force[1], peak);
    near(strength.position, zero / 7.25);
    // The shear of the clear part is the same everywhere.
    let shear = strap.plain.as_ref().unwrap();
    let found = shear.shear[1].abs();
    let clear = first - 800e3;
    let inner = 1200e3 - second / 2.5 * (1.25 + 0.2 + 0.7);
    assert!(clear > 0.0);
    near(found, clear.max(inner.abs()));
    // Across the strap the first footing is a cantilever of 1 m.
    let bending = &results.concrete_footings[0].bending;
    let across = bending.iter().find(|b| b.direction == "across").unwrap();
    near(across.moment, first / (1.6 * 2.4) / 2.0);

    // Without the strap the first footing takes its column off center.
    let mut alone = foundations;
    alone.as_object_mut().unwrap().remove("straps");
    s.foundations(alone);
    s.concrete_design(json!({"footings": design["footings"].clone()}));
    let alone = s.static_linear().unwrap();
    assert!(alone.footings[0].contact.as_ref().unwrap().fraction < 0.4);
}

#[test]
fn a_strap_that_lifts_a_footing_says_it() {
    let (_, foundations) = tied();
    let all = [
        ([0.2, 0.0], [0.0, 0.0, -800e3]),
        ([6.0, 0.0], [0.0, 0.0, 95e3]),
    ];
    // The strap pulls 92.3 kN up at the second footing, and its column 95 kN more.
    for (weight, stands) in [(187e3, false), (188e3, true)] {
        let mut s = columns(UnitSystem::Si, &all);
        let mut foundations = foundations.clone();
        foundations["footings"][1]["weight"] = json!(weight);
        s.foundations(foundations);
        let results = s.static_linear().unwrap();
        let second = &results.footings[1];
        assert_eq!(second.unstable.is_empty(), stands, "{second:?}");
    }
}

/// Section of a diagram at a place, on the side asked for if the forces jump.
fn cut<'a>(
    strap: &'a ConcreteStrap,
    from: &str,
    at: f64,
    beside: Option<&str>,
) -> &'a StrapStation {
    let mut all = strap.force_diagrams.iter();
    let diagram = all.find(|d| d.from == from).unwrap();
    let mut all = diagram.stations.iter();
    all.find(|s| (s.at - at).abs() < 1e-9 && s.beside.as_deref() == beside)
        .unwrap_or_else(|| panic!("nothing at {at}: {diagram:?}"))
}

#[test]
fn the_diagram_of_a_strap_needs_no_section() {
    // A strap of 7 kN/m from 0.8 to 3.95 m: 22.05 kN at 2.375 m.
    for (units, weight) in [
        (UnitSystem::Si, 0.0),
        (UnitSystem::Si, 7e3),
        (UnitSystem::KilonewtonMeter, 7e3),
    ] {
        let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
        let all = [
            ([0.2, 0.0], [0.0, 0.0, -800e3]),
            ([6.0, 0.0], [0.0, 0.0, -1200e3]),
        ];
        let mut s = columns(units, &all);
        let mut foundations = tied().1;
        foundations["straps"][0]["weight"] = json!(weight);
        let design = json!({"straps": [{"strap": "T", "stations": 9, "strength": ["P"],
            "columns": [{"size": [0.4, 0.4]}, {"size": [0.4, 0.4]}]}]});
        let results = solve(&mut s, foundations, design);
        let hung = weight * 3.15;
        let first = 800e3 * 5.8 / 5.2 + hung * 2.825 / 5.2;
        let second = 2000e3 + hung - first;
        let pressure = |i: usize| results.footings[i].pressure.as_ref().unwrap().pressure;
        near(pressure(0), first / 3.84 * kilo);
        near(pressure(1), second / 6.25 * kilo);

        let strap = &results.concrete_straps[0];
        assert!(strap.section.is_empty() && strap.strength.is_none());
        let stations = &strap.force_diagrams[0].stations;
        assert!(stations.windows(2).all(|p| p[0].at <= p[1].at));
        let (start, end) = (&stations[0], &stations[stations.len() - 1]);
        assert_eq!((start.position, end.position), (0.0, 1.0));
        near(start.at, -0.8);
        near(end.at, 6.45);
        // The clear part between the edges of the footings.
        let edge = cut(strap, "P", 0.8, None);
        near(edge.shear[0], (first - 800e3) * kilo);
        near(edge.moment[1], (first * 0.8 - 800e3 * 1.4) * kilo);
        assert_eq!(edge.moment[0], edge.moment[1]);
        let edge = cut(strap, "P", 3.95, None);
        near(edge.shear[0], (first - 800e3 - hung) * kilo);
        near(
            edge.moment[0],
            (first * 3.95 - 800e3 * 4.55 - hung * 1.575) * kilo,
        );
        // Both sides of each column, and the face of the first one.
        let ground = first / 1.6;
        near(
            cut(strap, "P", -0.6, Some("before")).shear[0],
            ground * 0.2 * kilo,
        );
        near(
            cut(strap, "P", -0.6, Some("after")).shear[0],
            (ground * 0.2 - 800e3) * kilo,
        );
        near(
            cut(strap, "P", -0.4, None).moment[0],
            (ground * 0.08 - 800e3 * 0.2) * kilo,
        );
        near(
            cut(strap, "P", 5.2, Some("after")).shear[0],
            -second / 2.0 * kilo,
        );
        // Where the shear is zero, over the first footing.
        let zero = 800e3 / ground;
        let peak = ground * zero * zero / 2.0 - 800e3 * (zero - 0.2);
        near(cut(strap, "P", zero - 0.8, None).moment[0], peak * kilo);
        let least = stations.iter().map(|s| s.moment[0]);
        near(least.fold(f64::INFINITY, f64::min), peak * kilo);
    }
}

#[test]
fn each_case_of_a_strap_is_that_of_its_own_document() {
    let (mut s, mut foundations) = tied();
    foundations["straps"][0]["weight"] = json!(6e3);
    // Another case that pushes both columns the other way and lifts the second.
    s.node_load("Q", 101, [-60e3, 20e3, -300e3, 0.0, 0.0, 0.0]);
    s.node_load("Q", 102, [-45e3, 0.0, -700e3, 0.0, 0.0, 0.0]);
    s.node_load("up", 101, [90e3, 0.0, -600e3, 0.0, 0.0, 0.0]);
    s.node_load("up", 102, [0.0, 0.0, 200e3, 0.0, 0.0, 0.0]);
    let run = |s: &mut Structure, names: &[&str]| {
        let change = json!({"strength": names, "results_by_case": true, "stations": 21});
        let results = solve(s, foundations.clone(), beam(change));
        results.concrete_straps[0].clone()
    };
    let all = run(&mut s, &["P", "Q", "up"]);
    assert_eq!(all.unstable, ["up"]);
    assert_eq!(all.cases.len(), 3);
    assert!(!all.cases[2].stable && all.cases[2].strength.is_none());
    assert_eq!(all.force_diagrams.len(), 2);
    // Alone, the case that lifts a footing says nothing of the beam.
    let lifted = run(&mut s, &["up"]);
    assert_eq!(lifted.unstable, ["up"]);
    assert!(lifted.strength.is_none() && lifted.plain.is_none() && lifted.chosen.is_none());
    assert!(!lifted.cases[0].stable && lifted.force_diagrams.is_empty());
    for (case, diagram) in all.cases[..2].iter().zip(&all.force_diagrams) {
        let alone = run(&mut s, &[&case.from]);
        assert!(case.stable);
        assert_eq!(case.strength, alone.strength);
        assert_eq!(case.plain, alone.plain);
        assert_eq!(case.unresisted, alone.unresisted);
        assert_eq!(*diagram, alone.force_diagrams[0]);
        // The diagram has the section that governs, and no larger moment of that sign outside the
        // columns. In the section, a positive one stretches the top.
        let governs = case.strength.as_ref().unwrap();
        let force = governs.force[1];
        let mut stations = diagram.stations.iter();
        let same = stations.find(|s| s.position == governs.position).unwrap();
        near(same.moment[0], -force);
        let free = diagram.stations.iter().filter(|s| {
            let faces: [[f64; 2]; 2] = [[-0.8, -0.4], [5.0, 5.4]];
            faces
                .iter()
                .all(|[a, b]| s.at <= a + 1e-9 || s.at >= b - 1e-9)
        });
        let most = free.map(|s| -force.signum() * s.moment[0]);
        near(most.fold(0.0, f64::max), force.abs());
    }
    let worst = |c: &ConcreteStrapCase| c.strength.as_ref().unwrap().utilization;
    let most = worst(&all.cases[0]).max(worst(&all.cases[1]));
    assert_eq!(all.strength.as_ref().unwrap().utilization, most);
}

/// A column of 600 kN at 0.5 and 0.6 m from both center lines of its footing, with a strap of
/// 5 m along X and another of 4 m along Y.
fn corner(units: UnitSystem, turn: [f64; 2]) -> (Structure, Value) {
    let [c, s] = turn;
    let at = |x: f64, y: f64| [x * c - y * s, x * s + y * c];
    let all = [
        (at(-0.5, -0.6), [0.0, 0.0, -600e3]),
        (at(5.0, 0.0), [0.0, 0.0, -900e3]),
        (at(0.0, 4.0), [0.0, 0.0, -700e3]),
    ];
    let along = [c, s, 0.0];
    let foundations = json!({"footings": [
            {"id": "corner", "node": 1, "size": [1.6, 1.8], "offset": [0.5, 0.6],
                "along": along, "thickness": THICK, "strength": ["P"]},
            {"id": "x", "node": 2, "size": [2.2, 2.0], "along": along, "thickness": THICK,
                "strength": ["P"]},
            {"id": "y", "node": 3, "size": [2.0, 2.4], "along": along, "thickness": THICK,
                "strength": ["P"]}],
        "straps": [{"id": "X", "footings": ["corner", "x"]},
            {"id": "Y", "footings": ["y", "corner"]}]});
    (columns(units, &all), foundations)
}

fn diagrams(names: &[&str]) -> Value {
    let strap = |id: &str| {
        json!({"strap": id, "strength": names, "stations": 11,
            "columns": [{"size": [0.3, 0.3]}, {"size": [0.4, 0.4]}]})
    };
    json!({"straps": [strap("X"), strap("Y")]})
}

#[test]
fn two_straps_hold_a_corner() {
    for turn in [[1.0, 0.0], [0.6, 0.8], [0.0, -1.0]] {
        let (mut s, foundations) = corner(UnitSystem::Si, turn);
        let results = solve(&mut s, foundations, diagrams(&["P"]));
        // 600·0.5/5 = 60 kN from one, and 600·0.6/4 = 90 kN from the other.
        let areas = [1.6 * 1.8, 2.2 * 2.0, 2.0 * 2.4];
        let forces = [750e3, 840e3, 610e3];
        for ((footing, area), force) in results.footings.iter().zip(areas).zip(forces) {
            near(footing.pressure.as_ref().unwrap().pressure, force / area);
            assert_eq!(footing.contact.as_ref().unwrap().fraction, 1.0);
        }
        let [x, y] = results.concrete_straps.as_slice() else {
            panic!()
        };
        // Each strap has its own moment at the corner, 300 and 360 kN·m, which ends at zero.
        for (at, moment) in [(0.8, -300e3 + 60e3 * 0.8), (3.9, -300e3 + 60e3 * 3.9)] {
            let found = cut(x, "P", at, None);
            near(found.shear[0], 60e3);
            near(found.moment[0], moment);
        }
        let found = cut(y, "P", 3.1, None);
        near(found.shear[0], -90e3);
        near(found.moment[0], -90e3 * 3.1);
        // The other strap joins at the center of the corner and pushes it down.
        let [before, after] = ["before", "after"].map(|side| cut(x, "P", 0.0, Some(side)));
        near(before.shear[0] - after.shear[0], 90e3);
        near(before.moment[0], after.moment[0]);
    }
}

#[test]
fn a_spectrum_takes_the_worst_of_the_three_columns_of_a_corner() {
    let (mut s, mut foundations) = corner(UnitSystem::Si, [1.0, 0.0]);
    for (node, mass) in [(101, 2e4), (102, 3e4), (103, 1e4)] {
        s.mass(node, [mass, mass, 0.0, 0.0, 0.0, 0.0]);
    }
    for i in 0..3 {
        foundations["footings"][i]["strength"] = json!(["E"]);
    }
    s.foundations(foundations);
    s.concrete_design(diagrams(&["E"]));
    let results = s.response_spectrum(&spectrum()).unwrap();
    let all = &results.seismic_combinations[0];
    // Moment at the base along X and along Y.
    let swing = |node: u32| {
        let high = all.maximum.node(node).unwrap().reactions;
        let low = all.minimum.node(node).unwrap().reactions;
        let half = [0, 1, 3, 4].map(|k| (high[k] - low[k]) / 2.0);
        [half[3] + THICK * half[0], half[2] + THICK * half[1]]
    };
    let [a, b, c] = [1, 2, 3].map(swing);
    let (along_x, along_y) = ((a[0] + b[0]) / 5.0, (a[1] + c[1]) / 4.0);
    let pressure = results.footings[0].pressure.as_ref().unwrap().pressure;
    near(pressure, (750e3 + along_x + along_y) / (1.6 * 1.8));
    let strap = &results.concrete_straps[0];
    // At the edge of the corner, 4.2 m from the other center, and with both signs.
    let found = cut(strap, "E", 0.8, None);
    near(found.shear[0], 60e3 - along_x);
    near(found.shear[1], 60e3 + along_x);
    let swing = a[0] * 4.2 / 5.0 + b[0] * 0.8 / 5.0;
    near(found.moment[0], -252e3 - swing);
    near(found.moment[1], -252e3 + swing);
}

fn spectrum() -> SpectrumOptions {
    let spectra = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].map(|direction| Spectrum {
        direction,
        points: vec![(0.0, 1.0), (9.0, 1.0)],
        damping: 0.05,
        residual_acceleration: 0.0,
        minimum_base_shear: 0.0,
        eccentricity: 0.0,
        torsion_amplification: None,
    });
    SpectrumOptions {
        modes: 4,
        spectra: spectra.to_vec(),
        combinations: vec![SpectrumCombination {
            id: "E".into(),
            static_loads: vec![("P".into(), 1.0)],
            spectrum_factor: 1.0,
        }],
        ..SpectrumOptions::default()
    }
}

#[test]
fn a_spectrum_joins_the_worst_forces_of_each_column() {
    let mut s = columns(UnitSystem::Si, &pair([1.0, 0.0], [0.0; 2]));
    s.mass(101, [2e4, 2e4, 0.0, 0.0, 0.0, 0.0]);
    s.mass(102, [3e4, 3e4, 0.0, 0.0, 0.0, 0.0]);
    let ground = json!({"footings": [combined(json!({"strength": ["E"]}))]});
    s.foundations(ground);
    s.concrete_design(json!({"footings": [design(json!({"strength": ["E"]}))]}));
    let results = s.response_spectrum(&spectrum()).unwrap();
    let all = &results.seismic_combinations[0];
    let swing = |node: u32| {
        let high = all.maximum.node(node).unwrap().reactions;
        let low = all.minimum.node(node).unwrap().reactions;
        [0, 1, 3, 4].map(|k| (high[k] - low[k]) / 2.0)
    };
    let (one, two) = (swing(1), swing(2));
    // Moments at the base about each axis, all of them the same way.
    let long = one[3] + two[3] + THICK * (one[0] + two[0]);
    let short = one[2] + two[2] + THICK * (one[1] + two[1]);
    let expected = 1590e3 / 12.0 + 6.0 * long / (2.0 * 36.0) + 6.0 * short / (6.0 * 4.0);
    let f = &results.footings[0];
    near(f.pressure.as_ref().unwrap().pressure, expected);
    // Across, the first column alone: its own moment with its load.
    let own = beyond(0.85, 600e3, one[2] + THICK * one[1]);
    let other = beyond(0.7, 900e3, two[2] + THICK * two[1]);
    let bending = &results.concrete_footings[0].bending;
    let across = bending.iter().find(|b| b.direction == "across").unwrap();
    near(across.moment, own.max(other) / 1.2);
}

#[test]
fn a_strap_takes_a_spectrum_too() {
    let (mut s, mut foundations) = tied();
    s.mass(101, [2e4, 2e4, 0.0, 0.0, 0.0, 0.0]);
    s.mass(102, [3e4, 3e4, 0.0, 0.0, 0.0, 0.0]);
    for i in 0..2 {
        foundations["footings"][i]["strength"] = json!(["E"]);
    }
    s.foundations(foundations);
    let results = s.response_spectrum(&spectrum()).unwrap();
    let all = &results.seismic_combinations[0];
    let swing = |node: u32| {
        let high = all.maximum.node(node).unwrap().reactions;
        let low = all.minimum.node(node).unwrap().reactions;
        [0, 1, 3, 4].map(|k| (high[k] - low[k]) / 2.0)
    };
    let (one, two) = (swing(1), swing(2));
    // Along the strap the moments only change both reactions; across it, each keeps its own.
    let along = one[3] + two[3] + THICK * (one[0] + two[0]);
    let first = 800e3 * 5.8 / 5.2 + along / 5.2;
    let tip = one[2] + THICK * one[1];
    near(
        results.footings[0].pressure.as_ref().unwrap().pressure,
        first / 3.84 + 6.0 * tip / (1.6 * 2.4 * 2.4),
    );
}

#[test]
fn wrong_combined_footings_say_what_is_wrong() {
    let error = |foundations: Value, design: Option<Value>| {
        let mut all = pair([1.0, 0.0], [0.0; 2]);
        all.push(([3.0, 0.2], [0.0, 0.0, -1e3]));
        let mut s = columns(UnitSystem::Si, &all);
        s.foundations(foundations);
        if let Some(design) = design {
            s.concrete_design(json!({"footings": [design]}));
        }
        s.static_linear().unwrap_err().to_string()
    };
    let one = |change| json!({"footings": [combined(change)]});
    let single = |id: &str, node: u32| json!({"id": id, "node": node, "size": [1.0, 1.0], "thickness": THICK});
    for (foundations, text) in [
        (one(json!({"more_nodes": [1]})), "twice"),
        (one(json!({"more_nodes": [102]})), "support in Uz"),
        (one(json!({"size": [3.0, 2.0]})), "node 1 is not over it"),
        (
            json!({"footings": [combined(json!({})), single("G", 2)]}),
            "under the same node",
        ),
        (
            json!({"footings": [single("A", 1), single("B", 2)],
                "straps": [{"id": "T", "footings": ["A", "C"]}]}),
            "footing C is missing",
        ),
        (
            json!({"footings": [single("A", 1), single("B", 2), single("C", 3)],
                "straps": [{"id": "T", "footings": ["A", "B"]}, {"id": "U", "footings": ["B", "C"]}]}),
            "footing B: Strap: two straps",
        ),
        (
            json!({"footings": [combined(json!({})), single("G", 3)],
                "straps": [{"id": "T", "footings": ["F", "G"]}]}),
            "several columns",
        ),
        (
            json!({"footings": [single("A", 1), single("B", 2)],
                "straps": [{"id": "T", "footings": ["A", "B"], "weight": -1.0}]}),
            "weight",
        ),
    ] {
        let found = error(foundations, None);
        assert!(found.contains(text), "{found}");
    }
    let bare = |mut design: Value, key: &str| {
        design.as_object_mut().unwrap().remove(key);
        design
    };
    for (design, text) in [
        (bare(design(json!({})), "bands"), "needs `bands`"),
        (bare(design(json!({})), "more_columns"), "column of node 2"),
        (
            design(json!({"more_columns": [{"node": 3, "size": [0.2, 0.2]}]})),
            "node 3 of `more_columns`",
        ),
        (
            design(json!({"bands": [2.0, 0.45]})),
            "as wide as the column",
        ),
    ] {
        let found = error(one(json!({})), Some(design));
        assert!(found.contains(text), "{found}");
    }
}

/// Bars of 1 m of strip near both faces, in service too, with stirrups if `shear_tension` asks.
fn strips(area: f64) -> Value {
    let at = |y: f64| [[-0.375, y], [-0.125, y], [0.125, y], [0.375, y]];
    let points = [at(-0.18), at(0.18)].concat();
    json!({"concretes": [{"id": "c", "service_modulus": 25e9,
            "curve": {"kind": "block", "stress": 20e6, "depth_ratio": 0.8}}],
        "steels": [{"id": "s", "service_modulus": 2e11,
            "curve": {"kind": "elastic_plastic", "modulus": 2e11, "yield_stress": 4e8}}],
        "sections": [{"id": "strip", "concrete": "c",
            "shape": {"kind": "rectangle", "width": 0.5, "height": 1.0},
            "bars": [{"steel": "s", "area": area, "layout": {"kind": "points", "points": points}}],
            "strength": {"crushing": 0.003}, "service": {},
            "webs": [{"id": "w", "width": 1.0, "lever_arm": 0.36, "concrete": 0,
                "strut_stress": 12e6, "strut_cot": 1.5,
                "stirrups": {"area": 1e-4, "legs": 4, "spacing": 0.2, "strength": 4e8}}],
            "shear": {"z": "w"}}]})
}

#[test]
fn the_shear_and_the_service_go_along_the_row_too() {
    let run = |change: Value| {
        let mut s = columns(UnitSystem::Si, &pair([1.0, 0.0], [0.0; 2]));
        let one = with(design(json!({"sections": ["strip", "strip"]})), change);
        let ground = json!({"footings": [combined(json!({}))]});
        let all = with(strips(6e-4), json!({"footings": [one]}));
        solve(&mut s, ground, all).concrete_footings[0].clone()
    };
    let bare = run(json!({"service": ["P"]}));
    // The largest stress in service is where the moment is, beyond the second column.
    let most = bare.bending.iter().find(|b| b.face == "bottom").unwrap();
    let steel = bare.steel_stress.as_ref().unwrap();
    assert_eq!((steel.face.as_str(), steel.at), ("bottom", most.at));
    near(steel.moment, most.moment);
    // Cracked elastic section with bars at both faces: n = 8, 2400 mm² each.
    let (n, bars) = (8.0, 4.0 * 6e-4);
    let depth = |x: f64| x * x / 2.0 + (n - 1.0) * bars * (x - 0.07) - n * bars * (0.43 - x);
    let (mut low, mut high) = (0.0, 0.43);
    for _ in 0..60 {
        let middle = (low + high) / 2.0;
        if depth(middle) > 0.0 {
            high = middle;
        } else {
            low = middle;
        }
    }
    let inertia = low * low * low / 3.0
        + (n - 1.0) * bars * (low - 0.07) * (low - 0.07)
        + n * bars * (0.43 - low) * (0.43 - low);
    let stress = n * most.moment * (0.43 - low) / inertia;
    assert!(
        (steel.stress - stress).abs() < 1e-3 * stress,
        "{} {stress}",
        steel.stress
    );

    // At the faces the struts ask for more bars. Their whole pull, V·cot θ, is at mid depth.
    let pulled = run(json!({"shear_tension": true, "shear_distances": [0.0, 0.0]}));
    let find = |all: &ConcreteFooting, face: &str| {
        let mut along = all.bending.iter().filter(|b| b.direction == "along");
        along.find(|b| b.face == face).unwrap().clone()
    };
    let (with_it, without) = (find(&pulled, "bottom"), find(&bare, "bottom"));
    assert!(with_it.tension > 0.0 && without.tension == 0.0);
    assert!(with_it.utilization.unwrap() > without.utilization.unwrap());
    near(with_it.tension, 1.5 * shear_along(with_it.at.unwrap()));
}

/// Shear along the row of [`pair`] per metre of width, from the first node.
fn shear_along(at: f64) -> f64 {
    let x = at + 1.0;
    let right = if x > 13.0 / 3.0 { 1500e3 } else { 600e3 };
    let left = if x < 1.0 { 0.0 } else { right };
    (left - 250e3 * x).abs() / 2.0
}

#[test]
fn what_a_strap_can_ask_for() {
    let error = |change: Value| {
        let (mut s, foundations) = tied();
        let mut design = beam(change);
        let strap = design["straps"][0].as_object_mut().unwrap();
        strap.retain(|_, value| !value.is_null());
        s.foundations(foundations);
        s.concrete_design(design);
        s.static_linear().unwrap_err().to_string()
    };
    for (change, text) in [
        (json!({"stations": 1}), "stations"),
        (json!({"section": null}), "needs `section`, `stations`"),
        (
            json!({"section": null, "stations": 5, "results_by_case": true}),
            "need `section`",
        ),
        (
            json!({"section": null, "stations": 5, "strength": ["Z"]}),
            "called Z",
        ),
    ] {
        let found = error(change);
        assert!(found.contains(text), "{found}");
    }
}
