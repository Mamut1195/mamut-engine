//! `slabs` of `concrete_design` against plates whose moments follow from equilibrium; see
//! `provenance/ENG-SEC-010.md`.
use engine_api::{
    ConcreteSlab, Results, RibbedSection, ShellLayer, ShellMaterial, ShellRibs, Spectrum,
    SpectrumCombination, SpectrumOptions, Structure,
};
use engine_core::math;
use engine_core::units::UnitSystem;
use engine_core::Dof;
use engine_design::slab::{Mesh, Moments};
use serde_json::{json, Value};

const BEND: f64 = 10e3;
const TWIST: f64 = 3e3;
const PULL: f64 = 5e3;

#[track_caller]
fn near(actual: f64, expected: f64) {
    let error = (actual - expected).abs();
    assert!(error <= 1e-7 * expected.abs(), "{actual} is not {expected}");
}

fn node(i: u32, j: u32) -> u32 {
    1 + i + 3 * j
}

/// Plate of 2 m in the plan, held at three corners without redundancy. `bend` stretches the
/// bottom along X with 10 kN·m/m, `twist` pushes down the free corner, which is a pure torsion
/// of half that force, and `pull` stretches the plate along X. Local axes differ in each shell.
fn plate(units: UnitSystem) -> Structure {
    let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
    let mut s = Structure::space().with_units(units);
    s.material("c", &[("E", 25e9 * kilo), ("G", 1e10 * kilo)]);
    for j in 0..3 {
        for i in 0..3 {
            s.node(node(i, j), [f64::from(i), f64::from(j), 3.0]);
        }
    }
    let corners = |i: u32, j: u32| {
        [
            node(i, j),
            node(i + 1, j),
            node(i + 1, j + 1),
            node(i, j + 1),
        ]
    };
    let [a, b, c, d] = corners(1, 0);
    s.shell(1, corners(0, 0), 0.2, "c", None);
    // Starts at another corner: local x goes along Y.
    s.shell(2, [b, c, d, a], 0.2, "c", None);
    // Its +z normal looks down.
    let [a, b, c, d] = corners(0, 1);
    s.shell(3, [a, d, c, b], 0.2, "c", None);
    s.shell(4, corners(1, 1), 0.2, "c", Some([0.6, 0.8, 0.0]));
    s.support(node(0, 0), &[Dof::Ux, Dof::Uy, Dof::Uz]);
    s.support(node(2, 0), &[Dof::Uy, Dof::Uz]);
    s.support(node(0, 2), &[Dof::Uz]);
    for j in 0..3 {
        let width = if j == 1 { 1.0 } else { 0.5 };
        for (i, sense) in [(0, 1.0), (2, -1.0)] {
            let couple = sense * width * BEND * kilo;
            s.node_load("bend", node(i, j), [0.0, 0.0, 0.0, 0.0, couple, 0.0]);
            let force = -sense * width * PULL * kilo;
            s.node_load("pull", node(i, j), [force, 0.0, 0.0, 0.0, 0.0, 0.0]);
        }
    }
    s.node_load(
        "twist",
        node(2, 2),
        [0.0, 0.0, -2.0 * TWIST * kilo, 0.0, 0.0, 0.0],
    );
    s.combination("all", &[("bend", 1.0), ("twist", 1.0), ("pull", 1.0)]);
    s.allow_experimental();
    s
}

/// Cuts in two the shells that `keep` does not want; the new half has the id plus 50 000.
fn cut(s: &Structure, keep: impl Fn(u64) -> bool) -> (Value, Vec<u64>) {
    let mut document = s.document(json!({"method": "linearStatic"}));
    let mut halves = Vec::new();
    for shell in document["model"]["shells"].as_array_mut().unwrap() {
        let id = shell["id"].as_u64().unwrap();
        if !keep(id) {
            let nodes = shell["nodes"].as_array().unwrap().clone();
            let mut half = shell.clone();
            half["id"] = json!(id + 50_000);
            half["nodes"] = json!([nodes[0], nodes[2], nodes[3]]);
            shell["nodes"] = json!([nodes[0], nodes[1], nodes[2]]);
            halves.push(half);
        }
    }
    let shells = document["model"]["shells"].as_array_mut().unwrap();
    shells.append(&mut halves);
    let ids = shells.iter().map(|s| s["id"].as_u64().unwrap()).collect();
    for case in document["cases"].as_array_mut().unwrap() {
        let Some(loads) = case.get_mut("surface_loads") else {
            continue;
        };
        let loads = loads.as_array_mut().unwrap();
        for mut load in loads.clone() {
            let id = load["shell"].as_u64().unwrap();
            if !keep(id) {
                load["shell"] = json!(id + 50_000);
                loads.push(load);
            }
        }
    }
    (document, ids)
}

fn slab(strength: &str) -> Value {
    json!({"id": "s", "shells": [1, 2, 3, 4], "along": [1, 0, 0], "strength": [strength]})
}

/// Half a meter of slab 0.2 m thick, with bars at 4 cm from the bottom.
fn design(slab: Value, bars: &Value) -> Value {
    json!({"slabs": [slab],
        "concretes": [{"id": "c", "curve": {"kind": "block", "stress": 20e6, "depth_ratio": 0.8}}],
        "steels": [{"id": "s", "curve": {"kind": "elastic_plastic", "modulus": 2e11, "yield_stress": 4e8}}],
        "sections": [{"id": "strip", "concrete": "c",
            "shape": {"kind": "rectangle", "width": 0.2, "height": 0.5},
            "bars": bars, "strength": {"crushing": 0.003}}]})
}

fn layout() -> Value {
    json!({"kind": "points", "points": [[-0.125, -0.06], [0.125, -0.06]]})
}

/// Moment per meter of those bars, in all of area `steel`, at `depth` from the compressed face,
/// when a `tension` per meter at mid depth takes part of them.
fn left(steel: f64, depth: f64, tension: f64) -> f64 {
    let pull = 2.0 * 4e8 * steel;
    let push = pull - tension;
    pull * (depth - 0.1) + push * (0.1 - push / 20e6 / 2.0)
}

fn solve(s: &mut Structure, design: Value) -> Results {
    s.concrete_design(design);
    s.static_linear().unwrap()
}

/// `[bottom along, bottom across, top along, top across]`, with zero for those that need none.
fn needs(found: &ConcreteSlab) -> [f64; 4] {
    [
        ("bottom", "along"),
        ("bottom", "across"),
        ("top", "along"),
        ("top", "across"),
    ]
    .map(|(face, direction)| {
        let mut all = found.required.iter();
        all.find(|m| m.face == face && m.direction == direction)
            .map_or(0.0, |m| m.moment)
    })
}

#[track_caller]
fn same(found: [f64; 4], expected: [f64; 4]) {
    for (a, b) in found.iter().zip(expected) {
        near(*a, b);
    }
}

#[test]
fn bars_need_the_moment_and_the_torsion_whatever_the_axes_of_each_shell() {
    let mut s = plate(UnitSystem::Si);
    let mut solve = |change: Value, load: &str| {
        let mut one = slab(load);
        for (key, value) in change.as_object().unwrap() {
            one[key] = value.clone();
        }
        let results = solve(&mut s, json!({"slabs": [one]}));
        results.concrete_slabs[0].clone()
    };
    same(needs(&solve(json!({}), "bend")), [BEND, 0.0, 0.0, 0.0]);
    same(needs(&solve(json!({}), "twist")), [TWIST; 4]);
    // 10 + 3 and 3 below, and 3²/10 above, across the bending.
    let all = solve(json!({}), "all");
    let expected = [BEND + TWIST, TWIST, 0.0, TWIST * TWIST / BEND];
    same(needs(&all), expected);
    near(all.tension.unwrap().force, PULL);
    assert!(all.strength.is_none());
    // Turning the bars a quarter swaps them, and looking from below swaps the faces.
    let [a, b, c, d] = expected;
    same(
        needs(&solve(json!({"along": [0, 2, 0]}), "all")),
        [b, a, d, c],
    );
    same(
        needs(&solve(json!({"up": [0, 0, -1]}), "all")),
        [c, d, a, b],
    );
    // The free corner goes down: the diagonal to it stretches the top, and the other the bottom.
    let diagonal = solve(json!({"along": [1, 1, 0]}), "twist");
    same(needs(&diagonal), [0.0, TWIST, TWIST, 0.0]);
    let skew = json!({"along": [1, 1, 0], "across": [0, 1, 0]});
    let mesh = Mesh::new([0.25, 0.5].map(|half| half * std::f64::consts::PI)).unwrap();
    let moments = Moments {
        x: BEND,
        y: 0.0,
        xy: -TWIST,
    };
    let by_hand = mesh.required(moments).unwrap();
    let [[a, b], [c, d]] = [by_hand.positive, by_hand.negative];
    same(needs(&solve(skew, "all")), [a, b, c, d]);
    let center = solve(json!({"centers": true}), "all");
    assert!(center.required.iter().all(|m| m.position == [0.0, 0.0]));
}

#[test]
fn triangles_need_the_same_bars() {
    // Without `twist`: triangles at a free edge with torsion show bending that does not exist.
    let mut s = plate(UnitSystem::Si);
    s.concrete_design(json!({"slabs": [slab("bend")]}));
    let (mut document, ids) = cut(&s, |id| id == 1);
    document["concrete_design"]["slabs"][0]["shells"] = json!(ids);
    let outcome = engine_api::run(&document.to_string(), &Default::default(), |_| {});
    let results: Value = serde_json::from_str(&outcome.document).unwrap();
    let found = &results["concrete_slabs"][0];
    let first = &found["required"][0];
    assert_eq!(
        (&first["face"], &first["direction"]),
        (&json!("bottom"), &json!("along"))
    );
    near(first["moment"].as_f64().unwrap(), BEND);
}

#[test]
fn sections_of_any_width_resist_per_meter() {
    let mut s = plate(UnitSystem::KilonewtonMeter);
    let mut one = slab("all");
    one["sections"] = json!(["strip", "strip"]);
    let bars = json!([{"steel": "s", "area": 1e-4, "layout": layout()}]);
    let results = solve(&mut s, design(one.clone(), &bars));
    let found = &results.concrete_slabs[0];
    // The bars near the bottom also resist a little with the top stretched.
    let faces = |tension: f64| [0.16, 0.04].map(|depth| left(2e-4, depth, tension));
    for m in &found.required {
        let pull = if m.direction == "along" { PULL } else { 0.0 };
        near(m.tension, pull / 1e3);
        let expected = faces(pull)[usize::from(m.face == "top")] / 1e3;
        // Between two tensions of its table, the engine takes a line just below the curve.
        let share = m.resisted.unwrap() / expected;
        assert!((0.999..1.0 + 1e-9).contains(&share), "{share}");
    }
    let used = found.strength.as_ref().unwrap();
    near(used.tension[0], PULL / 1e3);
    assert_eq!(used.tension[1], 0.0);
    // At the scale that it gives, the face with less left is about to yield in one direction.
    let scale = 1.0 / used.utilization;
    let [along, across] = [faces(scale * PULL), faces(0.0)];
    let spare = [(BEND, 0), (-BEND, 1)].map(|(bend, face)| {
        let torsion = scale * TWIST;
        (along[face] - scale * bend) * across[face] / (torsion * torsion)
    });
    let least = spare[0].min(spare[1]);
    assert!((1.0..1.001).contains(&least), "{spare:?}");
    near(used.moments[0], BEND / 1e3);
    near(used.moments[2], -TWIST / 1e3);
    assert!(used.moments[1].abs() < 1e-9);

    // The least bars: 13 kN·m/m along, and across 0.9 with the top stretched, which asks for
    // more than 3 with the bottom.
    let steel = |moment: f64, depth: f64, tension: f64| {
        let (mut low, mut high) = (tension / 8e8, 3e-3);
        for _ in 0..100 {
            let area = 0.5 * (low + high);
            if left(area, depth, tension) < moment {
                low = area;
            } else {
                high = area;
            }
        }
        high
    };
    let across = 1.001 * steel(900.0, 0.04, 0.0);
    assert!(across > steel(3e3, 0.16, 0.0));
    let along = [1.001, 0.999].map(|k| k * steel(13e3, 0.16, PULL));
    let areas = [
        2e-3,
        along[0],
        along[1],
        across,
        1.001 * steel(3e3, 0.16, 0.0),
    ];
    let options = areas.map(|a| json!({"area": a / 2.0, "layout": layout()}));
    let design = design(one, &json!([{"steel": "s", "options": options}]));
    let results = solve(&mut s, design);
    let found = &results.concrete_slabs[0];
    let [along, across] = [&found.chosen.along, &found.chosen.across].map(|c| c.clone().unwrap());
    assert_eq!([along.bars[0].option, across.bars[0].option], [1, 3]);
    assert!(along.enough && across.enough);
    near(across.bar_area, areas[3]);
    assert!(found.strength.as_ref().unwrap().utilization <= 1.0);
}

#[test]
fn a_spectrum_joins_every_combination_of_its_extremes() {
    let mut s = plate(UnitSystem::Si);
    s.mass(node(2, 2), [0.0, 0.0, 2e3, 0.0, 0.0, 0.0]);
    s.mass(node(1, 1), [0.0, 0.0, 5e3, 0.0, 0.0, 0.0]);
    s.concrete_design(json!({"slabs": [slab("E")]}));
    let options = SpectrumOptions {
        modes: 2,
        spectra: vec![Spectrum {
            direction: [0.0, 0.0, 1.0],
            points: vec![(0.0, 8.0), (4.0, 8.0)],
            damping: 0.05,
            residual_acceleration: 8.0,
            minimum_base_shear: 0.0,
            eccentricity: 0.0,
            torsion_amplification: None,
        }],
        combinations: vec![SpectrumCombination {
            id: "E".into(),
            static_loads: vec![("bend".into(), 1.0)],
            spectrum_factor: 1.0,
        }],
        ..SpectrumOptions::default()
    };
    let results = s.response_spectrum(&options).unwrap();
    let c = results.seismic_combination("E").unwrap();
    // The first shell has the axes of the slab, with +z up.
    let [most, least] = [&c.maximum, &c.minimum].map(|r| r.shell(1).unwrap().clone());
    let mut expected = [0.0_f64; 4];
    for (a, b) in most.points.iter().zip(&least.points) {
        for v in 0..8 {
            let pick = |k: usize| if v >> k & 1 == 0 { a } else { b }.resultants[3 + k];
            let moments = Moments {
                x: -pick(0),
                y: -pick(1),
                xy: -pick(2),
            };
            let r = Mesh::ORTHOGONAL.required(moments).unwrap();
            let all = [r.positive[0], r.positive[1], r.negative[0], r.negative[1]];
            expected = [0, 1, 2, 3].map(|i| expected[i].max(all[i]));
        }
    }
    let mut one = slab("E");
    one["shells"] = json!([1]);
    s.concrete_design(json!({"slabs": [one]}));
    let results = s.response_spectrum(&options).unwrap();
    same(needs(&results.concrete_slabs[0]), expected);
    assert!(expected[1] > 0.0);
}

#[test]
fn wrong_slabs_say_what_is_wrong() {
    let bars = json!([{"steel": "s", "area": 1e-4, "layout": layout()}]);
    for (change, text) in [
        (json!({"shells": [9]}), "shell 9 is missing"),
        (json!({"shells": [1, 1]}), "appears twice"),
        (json!({"shells": []}), "needs `shells`"),
        (json!({"along": [0, 0, 1]}), "normal to shell 1"),
        (json!({"up": [1, 0, 0]}), "`up` lies on shell 1"),
        (json!({"across": [2, 0, 0]}), "parallel"),
        (json!({"strength": ["x"]}), "called x"),
        (json!({"sections": ["strip", "x"]}), "section x"),
        (json!({"sections": ["turned", "strip"]}), "is turned"),
    ] {
        let mut one = slab("all");
        for (key, value) in change.as_object().unwrap() {
            one[key] = value.clone();
        }
        let mut design = design(one, &bars);
        let mut turned = design["sections"][0].clone();
        turned["id"] = json!("turned");
        turned["shape"] = json!({"kind": "rectangle", "width": 0.5, "height": 0.2});
        turned["bars"][0]["layout"]["points"] = json!([[-0.06, 0.1], [-0.06, -0.1]]);
        design["sections"].as_array_mut().unwrap().push(turned);
        let mut s = plate(UnitSystem::Si);
        s.concrete_design(design);
        let fault = format!("{:?}", s.static_linear().unwrap_err());
        assert!(fault.contains(text), "{text}: {fault}");
    }
}

/// Strip of slab 1 m wide and 4 m long, hanging from its start, in shells of 0.5 m by
/// `width / rows`: a cantilever whose forces follow from its loads at any mesh.
fn cantilever(loads: &[(&str, [f64; 3])]) -> Structure {
    strip(loads, |s, id, nodes| {
        s.shell(id, nodes, 0.2, "c", None);
    })
}

/// The same with the shells that `add` makes.
fn strip(loads: &[(&str, [f64; 3])], add: impl Fn(&mut Structure, u32, [u32; 4])) -> Structure {
    let mut s = Structure::space();
    s.material("c", &[("E", 25e9), ("G", 12.5e9)]);
    let at = |i: u32, j: u32| 1 + i + 9 * j;
    for j in 0..3 {
        for i in 0..9 {
            s.node(at(i, j), [0.5 * f64::from(i), 0.5 * f64::from(j), 0.0]);
        }
        s.support(
            at(0, j),
            &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz],
        );
    }
    for j in 0..2 {
        for i in 0..8 {
            let nodes = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            add(&mut s, 100 + i + 8 * j, nodes);
        }
    }
    for (case, force) in loads {
        for (j, share) in [(0, 0.25), (1, 0.5), (2, 0.25)] {
            let [x, y, z] = force.map(|v| v * share);
            s.node_load(case, at(8, j), [x, y, z, 0.0, 0.0, 0.0]);
        }
    }
    s.allow_experimental();
    s
}

fn cantilever_design(extra: Value) -> Value {
    let bars = json!([{"steel": "s", "area": 2e-4,
        "layout": {"kind": "points", "points": [[-0.125, 0.06], [0.125, 0.06]]}}]);
    let mut slab = json!({"id": "s", "along": [1, 0, 0], "strength": ["all"], "centers": true,
        "shells": (100..116).collect::<Vec<_>>(), "sections": ["strip", "strip"]});
    for (key, value) in extra.as_object().unwrap() {
        slab[key] = value.clone();
    }
    slab.as_object_mut().unwrap().retain(|_, v| !v.is_null());
    let mut design = design(slab, &bars);
    design["concretes"][0]["service_modulus"] = json!(1e10);
    design["steels"][0]["service_modulus"] = json!(2e11);
    let section = &mut design["sections"][0];
    section["service"] = json!({"cracks": {"spacing": 0.2, "stiffening": 0.0002}});
    section["shear"] = json!({"plain": {"z": 40e3}});
    design
}

#[test]
fn shear_and_service_of_a_cantilever() {
    let force = 20e3;
    let pull = 60e3;
    let mut s = cantilever(&[("all", [pull, 0.0, -force])]);
    let results = solve(&mut s, cantilever_design(json!({"service": ["all"]})));
    let found = &results.concrete_slabs[0];
    let shear = found.shear.as_ref().unwrap();
    // Nu is zero, so all the shells of a row share the load of 20 kN on 1 m.
    let near = |a: f64, b: f64| assert!((a / b - 1.0).abs() < 1e-6, "{a} is not {b}");
    near(shear.force, force);
    // Half a meter of section resists 40 kN.
    near(shear.utilization.unwrap(), force / 80e3);
    // At the center of the first shell, 3.75 m from the load.
    let moment = 3.75 * force;
    let steel = found.steel_stress.as_ref().unwrap();
    assert_eq!(
        (steel.at.face.as_str(), steel.at.direction.as_str()),
        ("top", "along")
    );
    near(steel.at.moment, moment);
    near(steel.at.tension, pull);
    // Cracked section by hand, per meter: 8 cm² at 0.16 from the bottom, n = 20. Equilibrium
    // about the bars gives the compression, and the axial force, the stress of the bars.
    let (area, depth, ratio) = (8e-4, 0.16, 20.0);
    let about = moment - pull * (depth - 0.1);
    let (mut low, mut high) = (1e-4, depth);
    for _ in 0..200 {
        let x = 0.5 * (low + high);
        let concrete = about / (0.5 * x * (depth - x / 3.0));
        let steel = ratio * concrete * (depth - x) / x;
        if steel * area - 0.5 * concrete * x > pull {
            low = x;
        } else {
            high = x;
        }
    }
    let concrete = about / (0.5 * low * (depth - low / 3.0));
    let stress = ratio * concrete * (depth - low) / low;
    near(found.concrete_stress.as_ref().unwrap().stress, concrete);
    near(steel.stress, stress);
    let face = stress / 2e11 * (0.2 - low) / (depth - low);
    near(
        found.crack_width.as_ref().unwrap().width,
        0.2 * (face - 0.0002),
    );

    // Without a strength to shear, it says it and compares the rest.
    let mut design = cantilever_design(json!({}));
    let section = design["sections"][0].as_object_mut().unwrap();
    section.remove("shear");
    let results = solve(&mut s, design);
    let shear = results.concrete_slabs[0].shear.clone().unwrap();
    near(shear.force, force);
    assert_eq!(shear.utilization, None);
    let mut warnings = results.warnings();
    assert!(warnings.any(|w| w.contains("nothing in them resists")));
}

#[test]
fn shear_pulls_the_bars_as_a_force_in_the_plane() {
    // Per meter, 20 kN of shear and 10 kN of concrete: the struts pull (20 − 10)·2 = 20 kN.
    let (vertical, pulled) = ([0.0, 0.0, -20e3], [20e3, 0.0, -20e3]);
    let mut design = cantilever_design(json!({"shear_tension": true}));
    let section = &mut design["sections"][0];
    section["webs"] = json!([{"id": "w", "width": 0.5, "lever_arm": 0.14, "concrete": 5e3,
        "strut_stress": 9e6, "strut_cot": 2.0,
        "stirrups": {"area": 5e-5, "legs": 2, "spacing": 0.1, "strength": 4e8}}]);
    section["shear"] = json!({"z": "w"});
    let near = |a: f64, b: f64| assert!((a / b - 1.0).abs() < 1e-6, "{a} is not {b}");
    let mut s = cantilever(&[("all", vertical)]);
    let with = solve(&mut s, design.clone()).concrete_slabs[0].clone();
    design["slabs"][0]["shear_tension"] = json!(false);
    let without = solve(&mut s, design.clone()).concrete_slabs[0].clone();
    let same = solve(&mut cantilever(&[("all", pulled)]), design.clone());
    let use_of = |slab: &ConcreteSlab| slab.strength.as_ref().unwrap().utilization;
    near(use_of(&with), use_of(&same.concrete_slabs[0]));
    assert!(use_of(&with) > 1.01 * use_of(&without));

    // Bars at an angle share it as the shear does.
    design["slabs"][0]["shear_tension"] = json!(true);
    design["slabs"][0]["along"] = json!([0.6, 0.8, 0.0]);
    let found = solve(&mut s, design.clone());
    let [along, across] = found.concrete_slabs[0].strength.as_ref().unwrap().tension;
    near(along, 0.6 * 20e3);
    near(across, 0.8 * 20e3);

    design["sections"][0]
        .as_object_mut()
        .unwrap()
        .remove("shear");
    s.concrete_design(design);
    let error = s.static_linear().unwrap_err().to_string();
    assert!(error.contains("`shear_tension` needs `sections` with `shear`"));
}

#[test]
fn bars_of_one_face_resist_tension_with_the_bending_that_stretches_them() {
    // 60 kN pull 12 cm² of bars at 6 cm over mid depth: alone, the bottom would need bars.
    let mut s = cantilever(&[("all", [180e3, 0.0, -10e3])]);
    let options: Vec<_> = [6e-4, 3e-4, 1e-4]
        .iter()
        .map(|area| {
            json!({"area": area, "layout": {"kind": "points", "points": [[-0.125, 0.06], [0.125, 0.06]]}})
        })
        .collect();
    let mut design = cantilever_design(json!({"shells": [100, 108]}));
    design["sections"][0]["bars"] = json!([{"steel": "s", "options": options}]);
    let results = solve(&mut s, design);
    let found = &results.concrete_slabs[0];
    let chosen = found.chosen.along.as_ref().unwrap();
    // 37.5 kN·m/m and 180 kN/m: 0.06 T + (T − N)(0.1 − (T − N)/(2·20 MPa)) with T = 400 MPa·A.
    let resisted = |bar: f64| left(2.0 * bar, 0.16, 180e3);
    assert!(resisted(3e-4) > 37.5e3 && resisted(1e-4) < 37.5e3);
    assert!(chosen.enough);
    assert_eq!(chosen.bars[0].option, 1);
    assert!(found.strength.as_ref().unwrap().utilization <= 1.0);
}

#[test]
fn a_column_shares_its_moments_over_a_width() {
    // A couple at one side of the column leaves a different moment in each row of shells.
    let mut s = cantilever(&[]);
    let node = |i: u32, j: u32| 1 + i + 9 * j;
    for (j, force) in [(0, 5e3), (1, 15e3), (2, 10e3)] {
        s.node_load("all", node(8, j), [0.0, 0.0, -force, 0.0, 0.0, 0.0]);
    }
    s.node_load("all", node(3, 0), [0.0, 0.0, 0.0, 0.0, 40e3, 0.0]);
    let column = |bands: Value| {
        json!({"columns": [{"id": "C1", "node": node(4, 1), "size": [0.6, 0.6], "bands": bands}],
            "sections": null})
    };
    let mut solve = |change: Value| {
        let results = solve(&mut s, cantilever_design(change));
        (results.concrete_slabs[0].clone(), results)
    };
    let (_, all) = solve(json!({"sections": null}));
    let own = |shell: u32| {
        let shells = all.case("all").unwrap();
        shells.shell(shell).unwrap().points[0].resultants[3].abs()
    };
    // The band takes shells 102 to 105 and 110 to 113, whose centers are at 0.25 and 0.75 m.
    // Those at 0.25 are between the faces, and the mean of both rows is that of their widths.
    let (found, _) = solve(column(json!([1.0, 1.6])));
    let over: Vec<_> = found
        .required
        .iter()
        .filter(|m| m.column.is_some())
        .collect();
    assert!(over.is_empty(), "the clamped end has more: {over:?}");
    let mut near_column = column(json!([1.0, 1.6]));
    near_column["shells"] = json!([102, 103, 104, 105, 110, 111, 112, 113]);
    let (found, _) = solve(near_column);
    let along = found
        .required
        .iter()
        .find(|m| m.face == "top" && m.direction == "along")
        .unwrap();
    assert_eq!(along.column.as_deref(), Some("C1"));
    assert_eq!(along.shell % 8, 102 % 8);
    let twist = |shell: u32| {
        let points = &all.case("all").unwrap().shell(shell).unwrap().points;
        points[0].resultants[5]
    };
    let torsion = (0.5 * (twist(102) + twist(110))).abs();
    let mean = 0.5 * (own(102) + own(110));
    assert!((along.moment / (mean + torsion) - 1.0).abs() < 1e-9);
    // By equilibrium that mean is the moment of the loads and the couple on 1 m.
    let whole = 30e3 * 2.75 + 40e3;
    assert!((mean / whole - 1.0).abs() < 1e-6, "{mean}");
    assert!((own(102) / own(110) - 1.0).abs() > 0.01);

    for (change, text) in [
        (column(json!([0.1, 0.1])), "finer mesh"),
        (column(json!([0.0, 1.0])), "strictly positive"),
        (
            json!({"columns": [{"id": "C1", "node": 99, "size": [1, 1], "bands": [1, 1]}]}),
            "node 99 is missing",
        ),
        (json!({"service": ["x"]}), "called x"),
    ] {
        s.concrete_design(cantilever_design(change));
        let fault = format!("{:?}", s.static_linear().unwrap_err());
        assert!(fault.contains(text), "{text}: {fault}");
    }
}

/// Square slab of 4 m held by a column at its center, below, and loaded with an area load and
/// the force and couples of a column above.
fn flat(hole: bool, side: u32) -> Structure {
    let mut s = Structure::space();
    s.material("c", &[("E", 25e9), ("G", 1e10)]);
    s.section(
        "40x40",
        &[("A", 0.16), ("Iy", 2.1e-3), ("Iz", 2.1e-3), ("J", 3.6e-3)],
    );
    let step = 4.0 / f64::from(side);
    let at = |i: u32, j: u32| 1 + i + 100 * j;
    for j in 0..=side {
        for i in 0..=side {
            s.node(at(i, j), [step * f64::from(i), step * f64::from(j), 3.0]);
        }
    }
    let middle = side / 2;
    for j in 0..side {
        for i in 0..side {
            if !(hole && i == middle + 1 && j == middle) {
                let nodes = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                let id = 10_000 + i + 100 * j;
                s.shell(id, nodes, 0.25, "c", None);
                s.surface_load("q", id, [0.0, 0.0, -10e3]);
            }
        }
    }
    s.node(90_001, [2.0, 2.0, 0.0]);
    s.node(90_002, [2.0, 2.0, 6.0]);
    s.support(
        90_001,
        &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz],
    );
    let node = at(middle, middle);
    s.member(90_001, [90_001, node], "40x40", "c")
        .orientation([1.0, 0.0, 0.0]);
    s.member(90_002, [node, 90_002], "40x40", "c")
        .orientation([1.0, 0.0, 0.0]);
    s.node_load("q", 90_002, [20e3, 0.0, -500e3, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    s
}

fn punched(column: Value, side: u32, hole: bool) -> Value {
    let shells: Vec<u32> = (0..side * side)
        .filter(|k| !(hole && k % side == side / 2 + 1 && k / side == side / 2))
        .map(|k| 10_000 + k % side + 100 * (k / side))
        .collect();
    json!({"slabs": [{"id": "s", "shells": shells, "along": [1, 0, 0], "strength": ["q"],
        "columns": [column]}]})
}

#[test]
fn punching_takes_what_the_node_gives_to_the_slab() {
    let node = 1 + 4 + 100 * 4;
    let column = json!({"id": "C", "node": node, "size": [0.4, 0.4], "punching": {
        "corners": "square", "moment_shares": [1, 1],
        "perimeters": [{"distance": 0.1, "depth": 0.2, "strength": 1e6},
            {"distance": 0.3, "depth": 0.2, "strength": 0.6e6, "reinforcement":
                {"area": 1e-3, "spacing": 0.1, "strength": 4e8, "strut_cot": 1}}]}});
    let mut s = flat(false, 8);
    let results = solve(&mut s, punched(column.clone(), 8, false));
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6 * b.abs().max(1.0), "{a}, {b}");
    let found = &results.concrete_slabs[0].punching;
    assert_eq!(found.len(), 2);
    // The load of 16 m², and not the 500 kN that go from one column to the other. The slab is
    // free, so it takes no moment from them either.
    near(found[0].shear, 160e3);
    assert!(
        found[0].moments.iter().all(|m| m.abs() < 1e-3),
        "{:?}",
        found[0].moments
    );
    near(found[0].length, 4.0 * 0.6);
    near(found[0].stress, 160e3 / (2.4 * 0.2));
    near(found[0].utilization, 160e3 / (2.4 * 0.2) / 1e6);
    // The rows add 400 MPa · 10 cm² / 0.1 m along 4 m.
    near(found[1].resisted, 0.6e6 + 1e-3 * 4e8 / (0.1 * 4.0));
    // The same with triangles around the column.
    let (mut document, ids) = cut(&s, |id| id % 3 == 0);
    document["concrete_design"]["slabs"][0]["shells"] = json!(ids);
    let outcome = engine_api::run(&document.to_string(), &Default::default(), |_| {});
    let mixed: Value = serde_json::from_str(&outcome.document).unwrap();
    let mixed = &mixed["concrete_slabs"][0]["punching"][0];
    near(mixed["shear"].as_f64().unwrap(), 160e3);
    near(mixed["length"].as_f64().unwrap(), 4.0 * 0.6);
    // The strip that reads it does not reach the results.
    assert!(results
        .to_json()
        .to_string()
        .find("concrete_design.slabs")
        .is_none());

    // A force at a side gives a moment about Y: 10 kN at 2 m push down the +X side, so the
    // column holds more there. Its axes turn with `along`.
    s.node_load("q", 1 + 8 + 100 * 4, [0.0, 0.0, -10e3, 0.0, 0.0, 0.0]);
    let results = solve(&mut s, punched(column.clone(), 8, false));
    let first = &results.concrete_slabs[0].punching[0];
    near(first.shear, 170e3);
    near(first.moments[1], -20e3);
    // J/c of a square of side b by hand: ∫x² ds = 2·b³/12 + 2·b·b²/4 = 2b³/3.
    let inertia = 2.0 * 0.6_f64 * 0.6 * 0.6 / 3.0;
    near(
        first.stress,
        170e3 / (2.4 * 0.2) + 20e3 * 0.3 / (inertia * 0.2),
    );
    near(first.point[0], 0.3);
    let mut turned = punched(column.clone(), 8, false);
    turned["slabs"][0]["along"] = json!([0, 1, 0]);
    let results = solve(&mut s, turned);
    let other = &results.concrete_slabs[0].punching[0];
    near(other.stress, first.stress);
    near(other.moments[0], -20e3);
    near(other.point[1], -0.3);
}

#[test]
fn edges_and_openings_come_from_the_shells() {
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6 * b.abs().max(1.0), "{a}, {b}");
    let punching = |more: Value| {
        let mut punching = json!({"corners": "square", "moment_shares": [0, 0],
            "perimeters": [{"distance": 0.1, "depth": 0.2, "strength": 1e6}]});
        for (key, value) in more.as_object().unwrap() {
            punching[key] = value.clone();
        }
        punching
    };
    let column = |node: u32, more: Value| json!({"id": "C", "node": node, "size": [0.4, 0.4], "punching": punching(more)});
    // The opening goes from 0.5 to 1 m along X and from 0 to 0.5 m along Y. Seen from the
    // center it hides from 0 to 45°: from (0.3, 0) to the corner, 0.3 m.
    let center = 1 + 4 + 100 * 4;
    let mut s = flat(true, 8);
    let mut length = |column: Value, hole: bool| {
        let s = if hole { &mut s } else { &mut flat(false, 8) };
        let design = punched(column, 8, hole);
        s.concrete_design(design);
        let results = s.static_linear();
        results.map(|r| r.concrete_slabs[0].punching[0].clone())
    };
    near(
        length(column(center, json!({})), true).unwrap().length,
        2.4 - 0.3,
    );
    // It is 0.3 m from the face.
    let far = length(column(center, json!({"opening_distance": 0.29})), true);
    near(far.unwrap().length, 2.4);
    let close = length(column(center, json!({"opening_distance": 0.31})), true);
    near(close.unwrap().length, 2.1);
    // At a corner of the shells, with 0.2 m more of slab: two sides of 0.3 + 0.2.
    let corner = length(column(1, json!({"overhang": 0.2})), false).unwrap();
    near(corner.length, 1.0);
    // At an edge: 0.6 and two legs of 0.5.
    let edge = length(column(1 + 100 * 4, json!({"overhang": 0.2})), false).unwrap();
    near(edge.length, 1.6);
    for (column, text) in [
        (column(1, json!({})), "give `overhang`"),
        (column(90_002, json!({})), "not in the slab"),
        (
            column(center, json!({"corners": "oval"})),
            "`rounded` or `square`",
        ),
        (
            column(center, json!({"moment_shares": [2, 0]})),
            "between 0 and 1",
        ),
        (
            json!({"id": "C", "node": center, "size": [0.4, 0.4]}),
            "`bands`, `punching`",
        ),
        (
            json!({"id": "C", "node": center, "bands": [1, 1]}),
            "`size` and `diameter`",
        ),
    ] {
        let fault = format!("{:?}", length(column, false).unwrap_err());
        assert!(fault.contains(text), "{text}: {fault}");
    }
}

/// Ribs of 0.1 m every 0.5 m under a slab of 0.05 m, 0.25 m in all.
fn ribbed(along_x: bool, above: bool, middle: f64) -> RibbedSection {
    let ribs = Some(ShellRibs {
        material: "c".into(),
        width: 0.1,
        depth: 0.2,
        spacing: 0.5,
    });
    RibbedSection {
        slab: ShellLayer {
            material: "c".into(),
            thickness: 0.05,
            angle: 0.0,
        },
        ribs: if along_x { [ribs, None] } else { [None, ribs] },
        deck: None,
        middle,
        ribs_above: above,
    }
}

/// The strip of [`cantilever`] with ribs and `pull` and `force` at its end. `turned` puts local
/// x across it, and `flipped`, local z downward.
fn joists(
    section: &RibbedSection,
    turned: bool,
    flipped: bool,
    [pull, force]: [f64; 2],
) -> Structure {
    let mut s = strip(&[("all", [pull, 0.0, -force])], |s, id, mut nodes| {
        if flipped {
            nodes.reverse();
        }
        let axis = if turned {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        s.section_shell(id, nodes, "ribs", Some(axis));
    });
    s.shell_material("c", &concrete());
    s.ribbed_section("ribs", section);
    s
}

fn concrete() -> ShellMaterial {
    ShellMaterial {
        modulus: 25e9,
        ..ShellMaterial::default()
    }
}

/// T of one rib and a strip of the slab between ribs, whose bars are `top` m under the top face
/// and `raised` over the middle of their depth.
fn rib_design(raised: f64, change: Value) -> Value {
    let bars = |points: Value| json!([{"steel": "s", "area": 1e-4, "layout": {"kind": "points", "points": points}}]);
    let z = |v: f64| v + raised;
    let t = json!([
        [-0.05, z(-0.125)],
        [0.05, z(-0.125)],
        [0.05, z(0.075)],
        [0.25, z(0.075)],
        [0.25, z(0.125)],
        [-0.25, z(0.125)],
        [-0.25, z(0.075)],
        [-0.05, z(0.075)]
    ]);
    let common = json!({"concrete": "c", "strength": {"crushing": 0.003},
        "service": {"cracks": {"spacing": 0.2, "stiffening": 0.0002}},
        "shear": {"plain": {"z": 30e3}}});
    let mut rib = common.clone();
    rib["id"] = json!("rib");
    rib["shape"] = json!({"kind": "polygon", "points": t});
    rib["bars"] = bars(json!([[-0.03, z(0.095)], [0.03, z(0.095)]]));
    let mut flange = common;
    flange["id"] = json!("flange");
    flange["shape"] = json!({"kind": "rectangle", "width": 0.05, "height": 1.0});
    flange["bars"] = bars(json!([[-0.25, 0.0], [0.25, 0.0]]));
    let mut slab = json!({"id": "s", "along": [1, 0, 0], "strength": ["all"], "centers": true,
        "service": ["all"], "shells": (100..116).collect::<Vec<_>>(),
        "sections": ["rib", "flange"]});
    for (key, value) in change.as_object().unwrap() {
        slab[key] = value.clone();
    }
    slab.as_object_mut().unwrap().retain(|_, v| !v.is_null());
    let mut design = design(slab, &json!([]));
    design["sections"] = json!([rib, flange]);
    design["concretes"][0]["service_modulus"] = json!(1e10);
    design["steels"][0]["service_modulus"] = json!(2e11);
    design
}

#[test]
fn ribs_take_the_forces_about_the_middle_of_their_depth() {
    let near = |a: f64, b: f64| assert!((a / b - 1.0).abs() < 1e-6, "{a} is not {b}");
    let (pull, force) = (20e3, 4e3);
    // The end pulls at the nodes, `middle` under the middle of the slab, and so 0.1 m less that
    // over the middle of the depth. The first centers are 3.75 m from it.
    let asked = |middle: f64| 3.75 * force + pull * (0.1 - middle);
    for (turned, flipped, middle) in [
        (false, false, 0.0),
        (true, false, 0.0),
        (false, true, 0.0),
        (true, true, 0.03),
        (false, false, 0.03),
    ] {
        let sense = if flipped { -1.0 } else { 1.0 };
        let section = ribbed(!turned, flipped, sense * middle);
        let mut s = joists(&section, turned, flipped, [pull, force]);
        let results = solve(&mut s, rib_design(0.0, json!({})));
        let found = &results.concrete_slabs[0];
        let top = found.required.iter().find(|m| m.face == "top");
        let top = top.unwrap();
        assert_eq!(top.direction, "along");
        near(top.moment, asked(middle));
        near(top.tension, pull);
        // By hand for one rib: the bars yield at 0.095 over the middle, and what the pull
        // leaves of them compresses the 0.1 m of the web from 0.125 under it.
        let steel = 2.0 * 1e-4 * 4e8;
        let push = steel - pull * 0.5;
        let resisted = (steel * 0.095 + push * (0.125 - push / (20e6 * 0.1) / 2.0)) / 0.5;
        let share = top.resisted.unwrap() / resisted;
        assert!((0.999..1.0 + 1e-9).contains(&share), "{share}");
        let shear = found.shear.as_ref().unwrap();
        near(shear.force, force);
        near(shear.utilization.unwrap(), force * 0.5 / 30e3);
        assert_eq!(shear.direction.as_deref(), Some("along"));

        // Where the section has its origin does not matter.
        let moved = solve(&mut s, rib_design(0.4, json!({})));
        let moved = &moved.concrete_slabs[0];
        near(
            moved.required[0].resisted.unwrap(),
            found.required[0].resisted.unwrap(),
        );
        let use_of = |slab: &ConcreteSlab| slab.strength.as_ref().unwrap().utilization;
        near(use_of(moved), use_of(found));
        let steel = |slab: &ConcreteSlab| slab.steel_stress.as_ref().unwrap().stress;
        near(steel(moved), steel(found));
        // Cracked: the bars take the moment about the compression, near the end of the web.
        let arm = 0.22 - 0.07 / 3.0;
        let about = asked(middle) * 0.5 + pull * 0.5 * (arm - 0.095);
        let guess = about / arm / 2e-4;
        assert!(
            (steel(found) / guess - 1.0).abs() < 0.1,
            "{} {guess}",
            steel(found)
        );
    }
}

#[test]
fn a_cracked_rib_deflects_as_its_section_by_hand() {
    let (small, large) = (10.0, 8e3);
    // Of one rib, from its bottom, with 2 cm² of bars at 0.22 and a ratio of 20.
    let (steel, depth, ratio) = (2e-4, 0.22, 20.0);
    let area = 0.02 + 0.025 + (ratio - 1.0) * steel;
    let center = (0.02 * 0.1 + 0.025 * 0.225 + (ratio - 1.0) * steel * depth) / area;
    let whole = 0.1 * math::powi(0.2, 3) / 12.0
        + 0.02 * math::powi(center - 0.1, 2)
        + 0.5 * math::powi(0.05, 3) / 12.0
        + 0.025 * math::powi(0.225 - center, 2)
        + (ratio - 1.0) * steel * math::powi(depth - center, 2);
    let taken = ratio * steel;
    let x = (-taken + math::sqrt(taken * taken + 0.2 * taken * depth)) / 0.1;
    let broken = 0.1 * math::powi(x, 3) / 3.0 + taken * math::powi(depth - x, 2);
    let cracking = 2.5e6 * whole / (0.25 - center);
    // What the cracks add at the tip, per unit force over 1 m: two ribs, and each shell with
    // the moment of its center.
    let arms = (0..8).map(|i| 3.75 - 0.5 * f64::from(i));
    let added: f64 = arms
        .map(|arm| {
            let ratio = cracking / (large * arm / 2.0);
            let share = if ratio < 1.0 {
                1.0 - ratio * ratio
            } else {
                0.0
            };
            share * (1.0 / broken - 1.0 / whole) / 2e10 * arm * arm * 0.5
        })
        .sum();
    assert!(added > 0.0);
    for (turned, flipped, middle) in [(false, false, 0.0), (true, true, 0.03)] {
        let sense = if flipped { -1.0 } else { 1.0 };
        let section = ribbed(!turned, flipped, sense * middle);
        let tip = |force: f64| {
            let mut s = joists(&section, turned, flipped, [0.0, force]);
            let states = json!({"states": [{"id": "now", "load": "all"}]});
            let mut design = rib_design(0.4, json!({"deflections": states}));
            for section in design["sections"].as_array_mut().unwrap() {
                section["service"]["curvature"] =
                    json!({"tensile_strength": 2.5e6, "persistence": 1.0});
            }
            solve(&mut s, design).concrete_slabs[0].deflections[0].deflection / force
        };
        let found = tip(large) - tip(small);
        assert!((found / added - 1.0).abs() < 1e-3, "{found} is not {added}");
    }
}

#[test]
fn ribs_in_two_directions_take_their_own_shear() {
    let near = |a: f64, b: f64| assert!((a / b - 1.0).abs() < 1e-9, "{a} is not {b}");
    let mut waffle = ribbed(true, false, 0.0);
    waffle.ribs[1] = waffle.ribs[0].clone();
    let mut s = joists(&waffle, false, false, [0.0, 0.0]);
    s.node_load("all", 1 + 5, [0.0, 0.0, -9e3, 0.0, 0.0, 0.0]);
    let mut design = rib_design(0.0, json!({"sections": ["rib", "other"]}));
    let mut other = design["sections"][0].clone();
    other["id"] = json!("other");
    other["shear"]["plain"]["z"] = json!(3e3);
    design["sections"][1] = other;
    let results = solve(&mut s, design);
    let mut worst = (0.0, "", 0.0);
    for shell in 100..116 {
        let forces = results.case("all").unwrap().shell(shell).unwrap().points[0].resultants;
        for (k, name, strength) in [(6, "along", 60e3), (7, "across", 6e3)] {
            let force = forces[k].abs();
            if force / strength > worst.0 {
                worst = (force / strength, name, force);
            }
        }
    }
    let shear = results.concrete_slabs[0].shear.as_ref().unwrap();
    assert_eq!(shear.direction.as_deref(), Some(worst.1));
    near(shear.utilization.unwrap(), worst.0);
    near(shear.force, worst.2);
}

#[test]
fn wrong_ribs_say_what_is_wrong() {
    let mut turned = rib_design(0.0, json!({}));
    for point in turned["sections"][0]["shape"]["points"]
        .as_array_mut()
        .unwrap()
    {
        point[1] = json!(-point[1].as_f64().unwrap());
    }
    let swapped = json!({"sections": ["flange", "rib"]});
    let mut narrow = rib_design(0.0, json!({}));
    for point in narrow["sections"][0]["shape"]["points"]
        .as_array_mut()
        .unwrap()
    {
        point[0] = json!(0.8 * point[0].as_f64().unwrap());
    }
    for (design, text) in [
        (turned, "upside down"),
        (narrow, "as wide as their spacing, 0.5 m"),
        (
            rib_design(0.0, swapped),
            "as deep as the rib with its slab, 0.25 m",
        ),
        (
            rib_design(0.0, json!({"along": [1, 1, 0]})),
            "not the direction of the ribs",
        ),
        (
            rib_design(0.0, json!({"across": [1, 1, 0]})),
            "leave out `across`",
        ),
        (
            rib_design(0.0, json!({"shells": [100, 1]})),
            "put them in two slabs",
        ),
    ] {
        let mut s = joists(&ribbed(true, false, 0.0), false, false, [0.0, 1e3]);
        s.shell(1, [1, 2, 11, 10], 0.2, "c", None);
        s.concrete_design(design);
        let fault = format!("{:?}", s.static_linear().unwrap_err());
        assert!(fault.contains(text), "{text}: {fault}");
    }
}

#[test]
fn a_solid_zone_among_ribs_has_no_free_edges() {
    // The solid zone goes 1 m to each side of the column.
    let solid = |id: u32| (2..6).contains(&(id % 100)) && (2..6).contains(&((id / 100) % 100));
    let node = 1 + 4 + 100 * 4;
    let column = |distance: f64| {
        json!({"id": "C", "node": node, "size": [0.4, 0.4], "punching": {
            "corners": "square", "moment_shares": [1, 1],
            "perimeters": [{"distance": distance, "depth": 0.2, "strength": 1e6}]}})
    };
    let run = |distance: f64, whole: bool, all_ribs: bool| {
        let mut s = flat(false, 8);
        s.shell_material("c", &concrete());
        s.ribbed_section("ribs", &ribbed(true, false, 0.0));
        s.concrete_design(punched(column(distance), 8, false));
        let mut document = s.document(json!({"method": "linearStatic"}));
        for shell in document["model"]["shells"].as_array_mut().unwrap() {
            if all_ribs || !solid(shell["id"].as_u64().unwrap() as u32) {
                let shell = shell.as_object_mut().unwrap();
                shell.remove("thickness");
                shell.remove("law");
                shell.insert("section".into(), json!("ribs"));
                shell.insert("axis".into(), json!([1, 0, 0]));
            }
        }
        if !whole {
            let shells = document["concrete_design"]["slabs"][0]["shells"].as_array_mut();
            shells
                .unwrap()
                .retain(|id| solid(id.as_u64().unwrap() as u32));
        }
        let outcome = engine_api::run(&document.to_string(), &Default::default(), |_| {});
        serde_json::from_str::<Value>(&outcome.document).unwrap()
    };
    for whole in [false, true] {
        // 0.6 m from the center: edges at the border, 1 m from it, would shorten it.
        let found = run(0.4, whole, false);
        let punching = &found["concrete_slabs"][0]["punching"][0];
        let near = |key: &str, value: f64| {
            let found = punching[key].as_f64().unwrap();
            assert!((found / value - 1.0).abs() < 1e-6, "{key}: {found}");
        };
        near("length", 4.0 * 1.2);
        near("shear", 160e3);
        let fault = run(0.9, whole, false)["diagnostics"].to_string();
        assert!(
            fault.contains("leaves the shells of the slab, which end 1 m"),
            "{fault}"
        );
    }
    let fault = run(0.1, true, true)["diagnostics"].to_string();
    assert!(fault.contains("punching needs a solid zone"), "{fault}");
}
