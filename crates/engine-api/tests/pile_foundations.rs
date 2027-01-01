//! Groups of piles of `foundations` against equilibrium by hand; see `provenance/ENG-GEO-017.md`.
use engine_api::{Results, Spectrum, SpectrumCombination, SpectrumOptions, Structure};
use engine_core::math;
use engine_core::units::UnitSystem;
use engine_core::Dof;
use serde_json::{json, Value};

const ALL: [Dof; 6] = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];
const DOWN: f64 = 2000e3;
const PUSH: f64 = 40e3;
const HEIGHT: f64 = 4.0;
const THICK: f64 = 0.5;
/// Pa, over 3 m by 2.6 m.
const WEIGHT: f64 = 20e3;

#[track_caller]
fn near(actual: f64, expected: f64) {
    let error = (actual - expected).abs();
    assert!(error <= 1e-7 * expected.abs(), "{actual} is not {expected}");
}

/// Columns of 4 m on fixed supports, each with a force on its top.
fn columns(units: UnitSystem, all: &[([f64; 2], [f64; 3])]) -> Structure {
    let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
    let mut s = Structure::space().with_units(units);
    s.material("c", &[("E", 25e9 * kilo), ("G", 1e10 * kilo), ("rho", 0.0)]);
    s.section("s", &[("A", 0.16), ("Iy", 2e-3), ("Iz", 2e-3), ("J", 3e-3)]);
    for (i, ([x, y], force)) in (1..).zip(all) {
        s.node(i, [*x, *y, 0.0]).node(100 + i, [*x, *y, HEIGHT]);
        s.support(i, &ALL);
        s.member(i, [i, 100 + i], "s", "c");
        let [fx, fy, fz] = force.map(|v| v * kilo);
        s.node_load("P", 100 + i, [fx, fy, fz, 0.0, 0.0, 0.0]);
    }
    s.allow_experimental();
    s
}

/// Four piles under one column, at the bottom of the cap: at 1 m along x and 0.8 m along y.
fn group() -> Value {
    let pile = |id: &str, x: f64, y: f64| json!({"id": id, "head": "h", "at": [x, y, -THICK]});
    json!({
        "groups": [{"id": "G",
            "columns": [{"id": "C", "at": [0, 0, 0], "shape": {"size": [0.5, 0.5]}}],
            "heads": [{"id": "h", "axial": 200e6, "lateral": [{"displacement": 10e6}],
                "tension": "none", "resisted": {"compression": 800e3},
                "shape": {"diameter": 0.4}}],
            "piles": [pile("1", 1.0, 0.8), pile("2", -1.0, 0.8), pile("3", -1.0, -0.8),
                pile("4", 1.0, -0.8)],
            "cap": {"outline": [[1.5, 1.3], [-1.5, 1.3], [-1.5, -1.3], [1.5, -1.3]],
                "weight": WEIGHT, "middle": -0.25,
                "sections": [{"id": "x", "point": [0.25, 0], "normal": [1, 0]}]}}],
        "group_supports": [{"group": "G", "columns": [{"node": 1}],
            "along": [1, 0, 0], "loads": ["P"]}]
    })
}

fn below(piles: Value) -> Value {
    json!({"piles": piles, "weight_factors": [{"from": "P", "factor": 1.2}]})
}

#[test]
fn a_group_takes_the_reactions_of_its_node() {
    // The push goes along x of the group in both, whatever its global direction.
    for (along, push) in [([1, 0, 0], [PUSH, 0.0]), ([0, 1, 0], [0.0, PUSH])] {
        let force = [push[0], push[1], -DOWN];
        let mut s = columns(UnitSystem::KilonewtonMeter, &[([3.0, 7.0], force)]);
        let mut piles = group();
        piles["group_supports"][0]["along"] = json!(along);
        s.foundations(below(piles));
        let results = s.static_linear().unwrap();
        assert!(results.footings.is_empty() && results.piles.is_empty());
        let found = &results.pile_groups[0];
        let normal = DOWN + 1.2 * WEIGHT * 3.0 * 2.6;
        let tip = PUSH * (HEIGHT + THICK);
        let state = found.loads[0].state.as_ref().unwrap();
        near(state.piles[0].axial * 1e3, normal / 4.0 + tip / 4.0);
        near(state.piles[1].axial * 1e3, normal / 4.0 - tip / 4.0);
        near(state.piles[0].shear[0] * 1e3, PUSH / 4.0);
        let most = found.piles[3].compression.as_ref().unwrap();
        assert_eq!(most.from, "P");
        near(most.utilization.unwrap(), (normal + tip) / 4.0 / 800e3);
    }
}

#[test]
fn several_columns_share_a_group() {
    let (one, other) = (600e3, 900e3);
    let mut s = columns(
        UnitSystem::Si,
        &[
            ([3.0, 7.0], [0.0, 0.0, -one]),
            ([3.0, 10.0], [0.0, 0.0, -other]),
        ],
    );
    let mut piles = group();
    let g = &mut piles["groups"][0];
    g["columns"] = json!([{"id": "A", "at": [0, 0, 0]}, {"id": "B", "at": [3, 0, 0]}]);
    g.as_object_mut().unwrap().remove("cap");
    for (i, x) in [3.0, 0.0, 0.0, 3.0].into_iter().enumerate() {
        g["piles"][i]["at"][0] = json!(x);
    }
    piles["group_supports"][0]["columns"] =
        json!([{"column": "B", "node": 2}, {"column": "A", "node": 1}]);
    let mut wrong = piles.clone();
    piles["group_supports"][0]["along"] = json!([0, 1, 0]);
    s.foundations(json!({"piles": piles}));
    let results = s.static_linear().unwrap();
    let state = results.pile_groups[0].loads[0].state.as_ref().unwrap();
    near(state.piles[0].axial, other / 2.0);
    near(state.piles[1].axial, one / 2.0);

    // Without turning, the second node is not where its column is.
    let text = "node 1 is not where column A is";
    s.foundations(json!({"piles": wrong}));
    assert!(s.static_linear().unwrap_err().to_string().contains(text));
    wrong["group_supports"][0]["columns"] = json!([{"column": "A", "node": 1}]);
    s.foundations(json!({"piles": wrong}));
    let error = s.static_linear().unwrap_err().to_string();
    assert!(error.contains("column B needs its node"), "{error}");
}

/// A column under a horizontal spectrum in both directions, with its weight.
fn shaken(piles: Value, mass: f64) -> Result<Results, String> {
    let mut s = columns(UnitSystem::Si, &[([0.0; 2], [0.0, 0.0, -DOWN])]);
    s.mass(101, [mass, mass, 0.0, 0.0, 0.0, 0.0]);
    s.foundations(json!({"piles": piles}));
    let spectra = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].map(|direction| Spectrum {
        direction,
        points: vec![(0.0, 1.0), (9.0, 1.0)],
        damping: 0.05,
        residual_acceleration: 0.0,
        minimum_base_shear: 0.0,
        eccentricity: 0.0,
        torsion_amplification: None,
    });
    let options = SpectrumOptions {
        modes: 2,
        spectra: spectra.to_vec(),
        combinations: vec![SpectrumCombination {
            id: "E".into(),
            static_loads: vec![("P".into(), 1.0)],
            spectrum_factor: 1.0,
        }],
        ..SpectrumOptions::default()
    };
    s.response_spectrum(&options).map_err(|e| e.to_string())
}

#[test]
fn a_spectrum_takes_every_combination_or_is_an_error() {
    let mut piles = group();
    piles["group_supports"][0]["loads"] = json!(["E"]);
    let results = shaken(piles.clone(), 2e4).unwrap();
    let all = &results.seismic_combinations[0];
    let high = all.maximum.node(1).unwrap().reactions;
    let low = all.minimum.node(1).unwrap().reactions;
    let half = [0, 1, 3, 4].map(|k| (high[k] - low[k]) / 2.0);
    assert!(half[0] > 1e3 && half[1] > 1e3);
    let normal = DOWN + WEIGHT * 3.0 * 2.6;
    let along = half[3] + half[0] * THICK;
    let across = half[2] + half[1] * THICK;
    let found = &results.pile_groups[0];
    assert!(found.loads.is_empty());
    for pile in &found.piles {
        let most = pile.compression.as_ref().unwrap();
        near(most.demand, normal / 4.0 + along / 4.0 + across / 3.2);
        let shear = pile.shear.as_ref().unwrap();
        near(shear.demand, math::hypot(half[0], half[1]) / 4.0);
    }
    // Beyond the face: two piles under the largest moment about y, less the weight and the push of
    // the piles, 0.25 m below the middle.
    let weight = WEIGHT * 1.25 * 2.6;
    let bottom = found.sections[0].bottom.as_ref().unwrap();
    near(
        bottom.moment,
        (normal / 2.0 + along / 2.0) * 0.75 - weight * 0.625 - half[0] / 2.0 * 0.25,
    );

    let error = shaken(piles.clone(), 2.3e5).unwrap_err();
    assert!(error.contains("a pile pulls at some extremes"), "{error}");
    let mut same = piles.clone();
    same["groups"][0]["heads"][0]["tension"] = json!("same");
    let pulled = shaken(same, 2.3e5).unwrap();
    assert!(pulled.pile_groups[0].piles[0].tension.is_some());
    let mut struts = piles;
    struts["groups"][0]["struts"] = json!({"height": 0.8});
    let error = shaken(struts, 2e4).unwrap_err();
    assert!(
        error.contains("`struts` need forces that act together"),
        "{error}"
    );
}

/// Piles that do not pull under a column that lifts them: nothing says what bars they need.
#[test]
fn piles_that_hold_nothing_have_no_bars() {
    let solve = |down: f64| {
        let mut piles = group();
        let bars = |area: f64| {
            json!({"area": area, "layout": {"kind": "points",
                "points": [[-0.14, -0.14], [0.14, -0.14], [0.14, 0.14], [-0.14, 0.14]]}})
        };
        piles["concrete_design"] = json!({
            "concretes": [{"id": "c", "curve": {"kind": "block", "stress": 20e6, "depth_ratio": 0.85}}],
            "steels": [{"id": "s", "curve": {"kind": "elastic_plastic", "modulus": 200e9,
                "yield_stress": 420e6}}],
            "sections": [{"id": "pile", "concrete": "c",
                "shape": {"kind": "rectangle", "width": 0.4, "height": 0.4},
                "bars": [{"steel": "s", "options": [bars(1e-4), bars(3e-4)]}],
                "strength": {"crushing": 0.003}}]});
        piles["groups"][0]["concrete"] = json!({"strength": ["P"],
            "piles": [{"head": "h", "section": "pile"}]});
        let mut s = columns(UnitSystem::Si, &[([0.0; 2], [0.0, 0.0, -down])]);
        s.foundations(below(piles));
        let results = s.static_linear().unwrap();
        results.pile_groups[0].concrete.clone().unwrap()
    };
    let held = solve(400e3);
    assert_eq!((held.piles.len(), held.unstable.len()), (4, 0));
    assert!(held.piles[0].chosen.is_some());
    let lost = solve(-400e3);
    assert!(lost.piles.is_empty());
    assert_eq!(lost.unstable, ["P"]);
}

/// Four piles of 1337.6 kN, by their curves, under a column in their middle.
#[test]
fn piles_on_curves_do_not_hold_more_than_their_ground() {
    let mut piles = group();
    piles["soils"] = json!([{"id": "clay", "layers": [{"thickness": 25, "unit_weight": 18e3,
        "undrained_strength": [40e3, 40e3], "tension_ratio": 1,
        "alpha": {"adhesion": 1, "bearing_factor": 9},
        "t_z": {"kind": "clay", "peak": 0.004, "residual": 1}}]}]);
    piles["piles"] = json!([{"id": "P", "soil": "clay", "length": 20, "width": 0.4,
        "perimeter": 1.6, "toe_area": 0.16, "area": 0.16, "modulus": 30e9, "inertia": 2e-3,
        "loads": [], "capacities": [{"id": "a", "shaft": ["alpha"], "toe": "alpha"}],
        "settlement": {"capacity": "a"}}]);
    piles["groups"][0]["heads"] = json!([{"id": "h", "pile": "P", "axial_factor": 1,
        "lateral": [{"displacement": 10e6}], "tension": "same", "capacity": "a",
        "shape": {"diameter": 0.4}}]);
    piles["groups"][0]["cap"]["weight"] = json!(0);
    for (part, holds) in [(0.97, true), (1.03, false)] {
        let down = part * 4.0 * 1337.6e3;
        let mut s = columns(UnitSystem::Si, &[([0.0, 0.0], [0.0, 0.0, -down])]);
        s.foundations(json!({"piles": piles.clone()}));
        let results = s.static_linear().unwrap();
        let load = &results.pile_groups[0].loads[0];
        near(load.force[2], -down);
        assert_eq!(load.failure.is_none(), holds, "{part}: {:?}", load.failure);
    }
}

/// The extremes are enough only when the forces that a section resists make a convex body.
#[test]
fn a_spectrum_on_the_concrete_of_a_pile() {
    let concrete = |factors: Value| {
        let mut piles = group();
        piles["group_supports"][0]["loads"] = json!(["E"]);
        piles["concrete_design"] = json!({
            "concretes": [{"id": "c", "curve": {"kind": "block", "stress": 20e6, "depth_ratio": 0.85}}],
            "steels": [{"id": "s", "curve": {"kind": "elastic_plastic", "modulus": 200e9,
                "yield_stress": 420e6}}],
            "sections": [{"id": "pile", "concrete": "c",
                "shape": {"kind": "rectangle", "width": 0.4, "height": 0.4},
                "bars": [{"steel": "s", "area": 3e-4, "layout": {"kind": "points",
                    "points": [[-0.14, -0.14], [0.14, -0.14], [0.14, 0.14], [-0.14, 0.14]]}}],
                "strength": {"crushing": 0.003, "factors": factors},
                "shear": {"plain": {"y": 50e3, "z": 40e3}}}]});
        piles["groups"][0]["concrete"] = json!({"strength": ["E"],
            "piles": [{"head": "h", "section": "pile"}]});
        piles
    };
    let results = shaken(concrete(json!([[0, 0.65]])), 2e4).unwrap();
    let base = &results.seismic_combinations[0].maximum;
    let push = base.node(1).unwrap().reactions;
    let found = &results.pile_groups[0];
    let pile = &found.concrete.as_ref().unwrap().piles[0];
    let share = (push[0].abs() / 50e3 + push[1].abs() / 40e3) / 4.0;
    near(pile.plain.as_ref().unwrap().utilization, share);
    assert!(pile.strength.as_ref().unwrap().utilization > 0.0);
    let error = shaken(concrete(json!([[0.002, 0.65], [0.005, 0.9]])), 2e4).unwrap_err();
    assert!(
        error.contains("`factors` of section pile change"),
        "{error}"
    );
    let mut service = concrete(json!([]));
    service["groups"][0]["concrete"]["service"] = json!(["E"]);
    service["concrete_design"]["concretes"][0]["service_modulus"] = json!(25e9);
    service["concrete_design"]["steels"][0]["service_modulus"] = json!(200e9);
    service["concrete_design"]["sections"][0]["service"] = json!({});
    let error = shaken(service, 2e4).unwrap_err();
    assert!(
        error.contains("`service` needs forces that act together"),
        "{error}"
    );
}

#[test]
fn wrong_groups_say_what_is_wrong() {
    for (path, value, words) in [
        (
            "/group_supports/0/columns/0/node",
            json!(101),
            "support in Uz: the group",
        ),
        ("/group_supports/0/loads", json!(["Q"]), "Q"),
        ("/group_supports/0/along", json!([0, 0, 1]), "`along`"),
        ("/group_supports/0/group", json!("H"), "supports of group H"),
        (
            "/group_supports",
            json!([]),
            "group G needs `group_supports`",
        ),
        (
            "/group_loads",
            json!([{"group": "G", "loads": []}]),
            "`group_loads` is for",
        ),
    ] {
        let mut piles = group();
        if path == "/group_loads" {
            piles["group_loads"] = value;
        } else {
            *piles.pointer_mut(path).unwrap() = value;
        }
        let mut s = columns(UnitSystem::Si, &[([0.0; 2], [0.0, 0.0, -DOWN])]);
        s.foundations(below(piles));
        let error = s.static_linear().unwrap_err().to_string();
        assert!(error.contains(words), "{error} has no {words}");
    }
    let mut s = columns(UnitSystem::Si, &[([0.0; 2], [0.0, 0.0, -DOWN])]);
    let mut both = below(group());
    both["footings"] = json!([{"id": "F", "node": 1, "size": [2, 2], "thickness": 0.5}]);
    s.foundations(both);
    let error = s.static_linear().unwrap_err().to_string();
    assert!(error.contains("node 1 has another foundation"), "{error}");
}
