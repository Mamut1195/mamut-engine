//! Combined footings and straps of `foundations`, and their concrete, against equilibrium by
//! hand; see `provenance/ENG-GEO-019.md`.
use engine_api::{
    ConcreteFooting, Results, Spectrum, SpectrumCombination, SpectrumOptions, Structure,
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

#[test]
fn a_strap_centers_the_ground_under_both_footings() {
    let (mut s, foundations) = tied();
    let section = json!({"id": "beam", "concrete": "c",
        "shape": {"kind": "rectangle", "width": 0.8, "height": 0.4},
        "bars": [{"steel": "s", "area": 5e-4, "layout": {"kind": "points",
            "points": [[-0.13, -0.33], [0.13, -0.33], [-0.13, 0.33], [0.0, 0.33], [0.13, 0.33]]}}],
        "strength": {"crushing": 0.003}, "shear": {"plain": {"z": 300e3}}});
    let design = json!({
        "straps": [{"strap": "T", "columns": [{"size": [0.4, 0.4]}, {"size": [0.4, 0.4]}],
            "section": "beam", "strength": ["P"], "shear_distance": 0.7}],
        "footings": [{"footing": "A", "size": [0.4, 0.4], "strength": ["P"]}],
        "concretes": [{"id": "c",
            "curve": {"kind": "block", "stress": 20e6, "depth_ratio": 0.8}}],
        "steels": [{"id": "s",
            "curve": {"kind": "elastic_plastic", "modulus": 2e11, "yield_stress": 4e8}}],
        "sections": [section]});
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
            "only one strap",
        ),
        (
            json!({"footings": [combined(json!({})), single("G", 3)],
                "straps": [{"id": "T", "footings": ["F", "G"]}]}),
            "several columns",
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
