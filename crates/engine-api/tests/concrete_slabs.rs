//! `slabs` of `concrete_design` against plates whose moments follow from equilibrium; see
//! `provenance/ENG-SEC-010.md`.
use engine_api::{
    ConcreteSlab, Results, Spectrum, SpectrumCombination, SpectrumOptions, Structure,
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

/// Moment per meter of those bars, in all of area `steel`, at `depth` from the compressed face.
fn resisted(steel: f64, depth: f64) -> f64 {
    let pull = 4e8 * steel;
    2.0 * pull * (depth - pull / (20e6 * 0.5) / 2.0)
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
fn sections_of_any_width_resist_per_meter() {
    let mut s = plate(UnitSystem::KilonewtonMeter);
    let mut one = slab("all");
    one["sections"] = json!(["strip", "strip"]);
    let bars = json!([{"steel": "s", "area": 1e-4, "layout": layout()}]);
    let results = solve(&mut s, design(one.clone(), &bars));
    let found = &results.concrete_slabs[0];
    // The bars near the bottom also resist a little with the top stretched.
    let [bottom, top] = [resisted(2e-4, 0.16), resisted(2e-4, 0.04)];
    for m in &found.required {
        let expected = if m.face == "bottom" { bottom } else { top };
        near(m.resisted.unwrap(), expected / 1e3);
    }
    let used = found.strength.as_ref().unwrap();
    let largest = |a: f64, c: f64| a / 2.0 + math::hypot(a / 2.0, c);
    let shares = [
        largest(BEND / bottom, TWIST / bottom),
        largest(-BEND / top, TWIST / top),
    ];
    near(used.utilization, shares[0].max(shares[1]));
    near(used.moments[0], BEND / 1e3);
    near(used.moments[2], -TWIST / 1e3);
    assert!(used.moments[1].abs() < 1e-9);

    // The least bars: 13 kN·m/m along, and across 0.9 with the top stretched, which asks for
    // more than 3 with the bottom.
    let steel =
        |moment: f64, depth: f64| 1e7 * (depth - math::sqrt(depth * depth - moment / 1e7)) / 4e8;
    let across = 1.001 * steel(900.0, 0.04);
    assert!(across > steel(3e3, 0.16));
    let along = [1.001, 0.999].map(|k| k * steel(13e3, 0.16));
    let areas = [2e-3, along[0], along[1], across, 1.001 * steel(3e3, 0.16)];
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
