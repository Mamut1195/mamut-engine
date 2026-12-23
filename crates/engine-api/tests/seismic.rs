//! Equivalent lateral force and the checks that use it, against sums by hand:
//! `provenance/ENG-LOAD-006.md`.
use engine_api::{
    run, validate, CancelToken, Directions, Dof, Results, SeismicLoad, SeismicShear, Spectrum,
    SpectrumOptions, Structure, TorsionAmplification, UnitSystem,
};
use engine_core::math;
use serde_json::{json, Value};

const G: f64 = 9.8;

fn near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-9 * expected.abs().max(1e-3),
        "{actual} != {expected}"
    );
}

fn load(direction: [f64; 3], eccentricity: f64) -> SeismicLoad {
    SeismicLoad {
        direction,
        weight: vec![("dead".into(), 1.0), ("live".into(), 0.25)],
        shear: SeismicShear::Coefficient(0.2),
        exponent: 1.5,
        eccentricity,
        torsion_amplification: None,
        base: None,
    }
}

const PLAN: [[f64; 2]; 4] = [[0.0, 0.0], [8.0, 0.0], [8.0, 5.0], [0.0, 5.0]];

/// Two floors at 4 m and 7 m on four columns, 8 m by 5 m, with the loads of the floors on
/// their nodes. The live load is off center. Node `10 f + k`.
fn frame(diaphragms: bool) -> Structure {
    let mut s = Structure::space();
    s.material("concrete", &[("E", 3e10), ("G", 1.25e10), ("rho", 2500.0)]);
    s.section(
        "bar",
        &[("A", 0.16), ("J", 3e-3), ("Iy", 2e-3), ("Iz", 3e-3)],
    );
    for (floor, z) in [0.0, 4.0, 7.0].into_iter().enumerate() {
        for (k, [x, y]) in PLAN.into_iter().enumerate() {
            s.node((10 * floor + k) as u32, [x, y, z]);
        }
    }
    for k in 0..4 {
        s.fixed(k);
    }
    for high in [10, 20] {
        for k in 0..4 {
            s.member(high + k, [high - 10 + k, high + k], "bar", "concrete");
            s.member(
                high + 100 + k,
                [high + k, high + (k + 1) % 4],
                "bar",
                "concrete",
            );
        }
        if diaphragms {
            s.diaphragm(high, &[high + 1, high + 2, high + 3]);
        }
    }
    s.self_weight("dead", G);
    s.node_load("live", 11, [3e3, 0.0, -80e3, 0.0, 5e3, 0.0]);
    s.node_load("live", 22, [0.0, 0.0, -40e3, 0.0, 0.0, 0.0]);
    s.story("P1", 0.0, 4.0).story("P2", 4.0, 7.0);
    s
}

/// `[weight, first moment in x, in y]` of both floors: half of each column goes to each end,
/// and the beams are symmetric.
fn floors() -> [[f64; 3]; 2] {
    let line = 2500.0 * 0.16 * G;
    let beams = line * 26.0;
    let dead = [beams + 4.0 * line * 3.5, beams + 4.0 * line * 1.5];
    [(dead[0], 20e3, 8.0, 0.0), (dead[1], 10e3, 8.0, 5.0)]
        .map(|(dead, live, x, y)| [dead + live, dead * 4.0 + live * x, dead * 2.5 + live * y])
}

#[test]
fn each_floor_gets_its_part_with_its_torsion() {
    let floors = floors();
    let heights = [4.0, 7.0];
    let weight = floors[0][0] + floors[1][0];
    let shear = 0.2 * weight;
    let part = |i: usize| floors[i][0] * heights[i] * math::sqrt(heights[i]);
    let force = [0, 1].map(|i| shear * part(i) / (part(0) + part(1)));
    // Width across each direction: 5 m for X, 8 m for Y, and the projection at 3-4-5.
    let inclined = 0.8 * 5.0 + 0.6 * 8.0;
    for (direction, width) in [
        ([1.0, 0.0, 0.0], 5.0),
        ([0.0, -2.0, 0.0], 8.0),
        ([0.8, 0.6, 0.0], inclined),
    ] {
        let length = math::hypot(direction[0], direction[1]);
        let unit = [direction[0] / length, direction[1] / length];
        for (eccentricity, diaphragms) in [(0.05, true), (-0.05, false), (0.0, true)] {
            let mut s = frame(diaphragms);
            s.seismic_load("E", &load(direction, eccentricity));
            let results = s.static_linear().unwrap();
            let found = results.seismic_load("E").unwrap();
            near(found.weight, weight);
            near(found.base_shear, shear);
            let mut moments = [0.0; 3];
            for (i, story) in found.stories.iter().enumerate() {
                let [w, mx, my] = floors[i];
                let [x, y] = story.center.unwrap();
                near(story.weight, w);
                near(story.force, force[i]);
                near(x, mx / w);
                near(y, my / w);
                near(story.torsion, force[i] * eccentricity * width);
                let [fx, fy] = unit.map(|u| u * force[i]);
                moments[0] -= heights[i] * fy;
                moments[1] += heights[i] * fx;
                moments[2] += x * fy - y * fx + story.torsion;
            }
            // The reactions about the origin hold the same forces and moments.
            let case = results.case("E").unwrap();
            let mut held = [0.0; 6];
            for (k, [x, y]) in PLAN.into_iter().enumerate() {
                let r = case.node(k as u32).unwrap().reactions;
                let arm = [y * r[2], -x * r[2], x * r[1] - y * r[0]];
                for i in 0..3 {
                    held[i] += r[i];
                    held[3 + i] += r[3 + i] + arm[i];
                }
            }
            let scale = shear * 7.0;
            let expected = [
                unit[0] * shear,
                unit[1] * shear,
                0.0,
                moments[0],
                moments[1],
                moments[2],
            ];
            for (held, applied) in held.iter().zip(expected) {
                assert!((held + applied).abs() < 1e-8 * scale, "{held} {applied}");
            }
        }
    }
}

/// A tower of single columns whose joints do not turn: each story is a spring 12 E I/h³.
/// All the weight of a level is on one node.
fn tower(inertias: &[f64]) -> Structure {
    let mut s = Structure::plane();
    s.material("m", &[("E", 2e10)]);
    s.node(0, [0.0; 3]).fixed(0);
    for (i, inertia) in inertias.iter().enumerate() {
        let id = i as u32 + 1;
        let top = 3.0 * f64::from(id);
        s.node(id, [0.0, top, 0.0]).support(id, &[Dof::Uy, Dof::Rz]);
        s.section(&format!("s{id}"), &[("A", 0.1), ("I", *inertia)]);
        s.member(id, [id - 1, id], &format!("s{id}"), "m");
        s.node_load("dead", id, [0.0, -1e4, 0.0, 0.0, 0.0, 0.0]);
        s.story(&format!("P{id}"), top - 3.0, top);
    }
    s
}

fn along_x(shear: SeismicShear, base: Option<f64>) -> SeismicLoad {
    SeismicLoad {
        direction: [1.0, 0.0, 0.0],
        weight: vec![("dead".into(), 1.0)],
        shear,
        exponent: 1.0,
        eccentricity: 0.0,
        torsion_amplification: None,
        base,
    }
}

#[test]
fn a_soft_story_shows_in_the_ratios() {
    let inertias = [6e-4, 1e-3, 2e-3, 1.5e-3, 1e-3];
    let mut s = tower(&inertias);
    s.seismic_load("E", &along_x(SeismicShear::Total(3e4), None));
    let results = s.static_linear().unwrap();
    let case = results.case("E").unwrap();
    let k = inertias.map(|i| 12.0 * 2e10 * i / 27.0);
    let lateral = |i: usize| case.stories[i].lateral.unwrap();
    for (i, k) in k.into_iter().enumerate() {
        near(lateral(i).stiffness.unwrap(), k);
        near(lateral(i).torsion_ratio.unwrap(), 1.0);
        // An inverted triangle of 1 + 2 + 3 + 4 + 5 parts.
        near(
            results.seismic_loads[0].stories[i].force,
            2e3 * (i + 1) as f64,
        );
    }
    near(lateral(0).ratio_above.unwrap(), 0.6);
    near(lateral(0).ratio_three_above.unwrap(), 0.6 / 1.5);
    near(lateral(2).ratio_three_above.unwrap(), 2.0 / 1.25);
    near(lateral(3).ratio_three_above.unwrap(), 1.5);
    assert_eq!(lateral(4).ratio_above, None);
    assert!(results.case("dead").unwrap().stories[0].lateral.is_none());
}

#[test]
fn a_basement_gets_no_force_but_carries_the_shear() {
    let mut s = tower(&[1e-3; 4]);
    s.seismic_load("E", &along_x(SeismicShear::Coefficient(0.1), Some(3.0)));
    let results = s.static_linear().unwrap();
    let found = results.seismic_load("E").unwrap();
    near(found.weight, 3e4);
    for (story, force) in found.stories.iter().zip([0.0, 500.0, 1000.0, 1500.0]) {
        near(story.force, force);
    }
    near(results.case("E").unwrap().stories[0].bottom[0], 3e3);
}

fn difference(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).fold(0.0, |s, (a, b)| s.max((a - b).abs()))
}

#[test]
fn it_works_like_the_same_loads_on_the_nodes() {
    let mut s = frame(true);
    s.seismic_load("E", &load([1.0, 0.0, 0.0], 0.05));
    let mut by_hand = frame(true);
    // From the reported forces to the nodes, with the rule of the bitácora.
    let results = s.static_linear().unwrap();
    let line = 2500.0 * 0.16 * G;
    for (i, story) in results.seismic_loads[0].stories.iter().enumerate() {
        let columns = [3.5, 1.5][i];
        let mut weights = [line * (6.5 + columns); 4];
        weights[[1, 2][i]] += [20e3, 10e3][i];
        let [cx, cy] = story.center.unwrap();
        let arm = PLAN.map(|[x, y]| [x - cx, y - cy]);
        let inertia: f64 = weights
            .iter()
            .zip(arm)
            .map(|(w, [x, y])| w * (x * x + y * y))
            .sum();
        for k in 0..4 {
            let turn = story.torsion * weights[k] / inertia;
            let fx = story.force * weights[k] / story.weight - turn * arm[k][1];
            let node = (10 * (i + 1) + k) as u32;
            by_hand.node_load("E", node, [fx, turn * arm[k][0], 0.0, 0.0, 0.0, 0.0]);
        }
    }
    for s in [&mut s, &mut by_hand] {
        s.combination("U", &[("dead", 1.2), ("E", -1.0)]);
    }
    type Analysis = fn(&Structure) -> Results;
    let analyses: [Analysis; 2] = [
        |s| s.static_linear().unwrap(),
        |s| s.p_delta(("dead", 30.0), ("E", 1.0)).unwrap(),
    ];
    for analysis in analyses {
        let (a, b) = (analysis(&s), analysis(&by_hand));
        for (a, b) in a.combinations.iter().zip(&b.combinations) {
            for (a, b) in a.results.members.iter().zip(&b.results.members) {
                assert!(difference(&a.end_forces, &b.end_forces) < 1e-4);
            }
        }
        assert!(!a.combinations.is_empty());
    }
}

#[test]
fn units_convert_the_load_and_its_results() {
    let mut mm = Structure::plane().with_units(UnitSystem::NewtonMillimeter);
    mm.material("m", &[("E", 2e4)])
        .section("s", &[("A", 1e5), ("I", 1e9)]);
    mm.node(0, [0.0; 3])
        .node(1, [0.0, 3e3, 0.0])
        .node(2, [0.0, 6e3, 0.0])
        .fixed(0);
    for id in 1..3 {
        mm.support(id, &[Dof::Uy, Dof::Rz])
            .member(id, [id - 1, id], "s", "m");
        mm.node_load("dead", id, [0.0, -1e4, 0.0, 0.0, 0.0, 0.0]);
        let top = 3e3 * f64::from(id);
        mm.story(&format!("P{id}"), top - 3e3, top);
    }
    mm.seismic_load("E", &along_x(SeismicShear::Total(3e3), Some(1.5e3)));
    let results = mm.static_linear().unwrap();
    let found = results.seismic_load("E").unwrap();
    near(found.weight, 2e4);
    // Heights of 1.5 m and 4.5 m above the base.
    near(found.stories[0].force, 750.0);
    let lateral = results.case("E").unwrap().stories[0].lateral.unwrap();
    near(lateral.stiffness.unwrap(), 12.0 * 2e4 * 1e9 / 27e9);
}

#[test]
fn a_minimum_base_shear_raises_the_whole_direction() {
    let mut s = frame(true);
    s.mass_from_case("dead", 1.0, G);
    let run = |s: &Structure, minimum: [f64; 2], directions| {
        let spectrum = |direction, a: f64, minimum_base_shear| Spectrum {
            direction,
            points: vec![(0.0, a), (5.0, a / 2.0)],
            damping: 0.05,
            residual_acceleration: a,
            minimum_base_shear,
            ..Spectrum::default()
        };
        let options = SpectrumOptions {
            modes: 3,
            spectra: vec![
                spectrum([1.0, 0.0, 0.0], 2.0, minimum[0]),
                spectrum([0.0, 1.0, 0.0], 1.0, minimum[1]),
            ],
            directions,
            ..Default::default()
        };
        s.response_spectrum(&options).unwrap()
    };
    let free = run(&s, [0.0; 2], Directions::Srss);
    let shears = [0, 1].map(|d| free.envelopes[d].base_shear);
    let raised = run(&s, [1.5 * shears[0], 0.5 * shears[1]], Directions::Srss);
    for (d, scale) in [1.5, 1.0].into_iter().enumerate() {
        let (a, b) = (&raised.envelopes[d], &free.envelopes[d]);
        assert_eq!(b.scale, None);
        near(a.scale.unwrap(), scale);
        near(a.base_shear, scale * b.base_shear);
        near(a.stories[0].bottom[4], scale * b.stories[0].bottom[4]);
        near(
            a.members[0].stations[0].concurrent.unwrap()[1][1],
            scale * b.members[0].stations[0].concurrent.unwrap()[1][1],
        );
    }
    assert_eq!(raised.envelopes[2].scale, None);
    // With both raised alike, every rule grows in the same proportion.
    for directions in [Directions::Percentage(0.3), Directions::Cqc3] {
        let free = run(&s, [0.0; 2], directions);
        let raised = run(&s, shears.map(|v| 2.0 * v), directions);
        let (a, b) = (&raised.envelopes[2], &free.envelopes[2]);
        near(a.base_force[0], 2.0 * b.base_force[0]);
        near(a.stories[1].bottom[3], 2.0 * b.stories[1].bottom[3]);
    }
}

#[test]
fn wrong_loads_are_rejected_alike_by_validate_and_run() {
    let mut s = frame(true);
    s.seismic_load("E", &load([1.0, 0.0, 0.0], 0.05));
    let document = s.document(json!({"method": "linearStatic"}));
    assert!(validate(&document.to_string())
        .unwrap()
        .iter()
        .all(|d| d.severity != "error"));
    type Edit = fn(&mut Value);
    let edits: [(&str, Edit); 14] = [
        ("ENG-E-0010", |d| {
            d["cases"][2]["seismic_load"]["direction"] = json!([1, 0, 0.1])
        }),
        ("ENG-E-0010", |d| {
            d["cases"][2]["seismic_load"]["eccentricity"] = json!(5)
        }),
        ("ENG-E-0010", |d| {
            d["cases"][2]["seismic_load"]["exponent"] = json!(-1)
        }),
        ("ENG-E-0010", |d| {
            d["cases"][2]["seismic_load"]["coefficient"] = json!(0)
        }),
        ("ENG-E-0010", |d| {
            d["cases"][2]["seismic_load"]["base_shear"] = json!(1)
        }),
        ("ENG-E-0010", |d| {
            d["cases"][2]["seismic_load"]["base"] = json!(7)
        }),
        ("ENG-E-0010", |d| {
            d["cases"][2]["seismic_load"]["weight"] = json!([])
        }),
        ("ENG-E-0003", |d| {
            d["cases"][2]["seismic_load"]["weight"][0]["case"] = json!("x")
        }),
        ("ENG-E-0002", |d| {
            d["cases"][2]["seismic_load"]["weight"][0]["case"] = json!("live")
        }),
        ("ENG-E-0010", |d| {
            d["cases"][2]["seismic_load"]["weight"][0]["case"] = json!("E")
        }),
        ("ENG-E-0010", |d| {
            d["cases"][2]["self_weight"] = json!([0, 0, -9.8])
        }),
        ("ENG-E-0010", |d| {
            d["cases"][1]["loads"][1]["values"][0]["value"] = json!(9e6)
        }),
        ("ENG-E-0010", |d| {
            d["model"]["stories"][1]["bottom"] = json!(0)
        }),
        // The weight of the roof is in no story.
        ("ENG-E-0010", |d| {
            d["model"]["stories"].as_array_mut().unwrap().pop();
        }),
    ];
    for (i, (code, edit)) in edits.into_iter().enumerate() {
        let mut document = document.clone();
        edit(&mut document);
        let document = document.to_string();
        let found = validate(&document).unwrap();
        let errors: Vec<_> = found.iter().filter(|d| d.severity == "error").collect();
        assert_eq!(errors.len(), 1, "{i}: {found:?}");
        assert_eq!(errors[0].code, code, "{i}: {found:?}");
        let outcome = run(&document, &CancelToken::new(), |_| {});
        assert_eq!(outcome.exit_code(), 2, "{i}");
        let results: Value = serde_json::from_str(&outcome.document).unwrap();
        let errors: Vec<_> = results["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["severity"] == "error")
            .collect();
        assert_eq!(errors.len(), 1, "{i}");
        assert_eq!(errors[0]["code"], code, "{i}");
        assert!(results.get("seismic_loads").is_none());
    }
}

/// Four cantilever columns, three times stiffer on one side, and a fifth at the center under
/// the master of a rigid floor, which has all of the weight.
fn unequal() -> Structure {
    let mut s = Structure::space();
    s.material("m", &[("E", 2e10), ("G", 1e10)]);
    s.section("a", &[("A", 0.1), ("J", 1e-9), ("Iy", 1e-3), ("Iz", 1e-3)]);
    s.section("b", &[("A", 0.1), ("J", 1e-9), ("Iy", 3e-3), ("Iz", 3e-3)]);
    for (k, [x, y]) in PLAN.into_iter().enumerate() {
        let k = k as u32;
        s.node(k, [x, y, 0.0]).fixed(k);
        s.node(10 + k, [x, y, 3.0]);
        s.member(k, [k, 10 + k], if y == 0.0 { "a" } else { "b" }, "m");
    }
    s.node(4, [4.0, 2.5, 0.0]).fixed(4);
    s.node(20, [4.0, 2.5, 3.0]).member(4, [4, 20], "a", "m");
    s.diaphragm(20, &[10, 11, 12, 13]);
    s.node_load("dead", 20, [0.0, 0.0, -1e5, 0.0, 0.0, 0.0]);
    s.story("P1", 0.0, 3.0);
    s
}

/// `[u, θ]` of the center of that floor under a force along X and a torque: Σk u + Σk(−y)θ = F
/// and −Σk y u + (Σk y² + Σk x²)θ = T, in the unit 3 E I/h³ of a column "a".
fn turned(force: f64, torque: f64) -> [f64; 2] {
    let unit = 3.0 * 2e10 * 1e-3 / 27.0;
    let (sum, first) = (9.0, 2.0 * (3.0 - 1.0) * 2.5);
    let turn = 8.0 * 2.5 * 2.5 + 8.0 * 16.0;
    let determinant = (sum * turn - first * first) * unit;
    [
        (force * turn + torque * first) / determinant,
        (torque * sum + force * first) / determinant,
    ]
}

/// The torsional inertia of the columns is small, not null.
fn loose(a: f64, b: f64) {
    assert!((a / b - 1.0).abs() < 1e-6, "{a} != {b}");
}

/// Greatest displacement of the floor over that of its center, from the drifts at the edges.
fn twist([u, angle]: [f64; 2]) -> f64 {
    1.0 + 2.5 * angle.abs() / u
}

#[test]
fn unequal_frames_twist_the_building() {
    let mut s = unequal();
    let load = SeismicLoad {
        eccentricity: 0.1,
        ..along_x(SeismicShear::Total(1e4), None)
    };
    s.seismic_load("E", &load);
    let results = s.static_linear().unwrap();
    // The weight is on one node: the torsion has no lever arm and becomes a moment.
    near(results.seismic_loads[0].stories[0].torsion, 5e3);
    assert_eq!(results.seismic_loads[0].stories[0].amplification, None);
    let [u, angle] = turned(1e4, 5e3);
    let story = &results.case("E").unwrap().stories[0];
    let range = story.drift_x.unwrap();
    loose(range.max.value, (u + 2.5 * angle) / 3.0);
    loose(range.min.value, (u - 2.5 * angle) / 3.0);
    let lateral = story.lateral.unwrap();
    let ratio = twist([u, angle]);
    loose(lateral.torsion_ratio.unwrap(), ratio);
    loose(lateral.stiffness.unwrap(), 1e4 / u);

    for (limit, maximum, expected) in [
        (1.1, 9.0, (ratio / 1.1) * (ratio / 1.1)),
        (1.1, 1.01, 1.01),
        (3.0, 9.0, 1.0),
    ] {
        let mut s = unequal();
        s.seismic_load(
            "E",
            &SeismicLoad {
                torsion_amplification: Some(TorsionAmplification { limit, maximum }),
                ..load.clone()
            },
        );
        let results = s.static_linear().unwrap();
        let floor = &results.seismic_loads[0].stories[0];
        loose(floor.amplification.unwrap(), expected);
        loose(floor.torsion, 5e3 * expected);
        let [u, angle] = turned(1e4, 5e3 * expected);
        let drift = results.case("E").unwrap().stories[0].drift_x.unwrap();
        loose(drift.max.value, (u + 2.5 * angle) / 3.0);
        // The other methods receive the same moment.
        let again = s.p_delta(("dead", 0.0), ("E", 1.0)).unwrap();
        loose(again.seismic_loads[0].stories[0].torsion, floor.torsion);
    }
}

fn spectrum(direction: [f64; 3], eccentricity: f64) -> Spectrum {
    Spectrum {
        direction,
        points: vec![(0.0, 2.0), (5.0, 1.0)],
        damping: 0.05,
        eccentricity,
        ..Spectrum::default()
    }
}

#[test]
fn a_spectrum_turns_the_building_with_its_story_shears() {
    let mut s = frame(true);
    s.mass_from_case("dead", 1.0, G);
    let run_with = |s: &Structure, modes, eccentricities: [f64; 2], directions| {
        let options = SpectrumOptions {
            modes,
            spectra: vec![
                spectrum([0.6, 0.8, 0.0], eccentricities[0]),
                spectrum([-0.8, 0.6, 0.0], eccentricities[1]),
            ],
            directions,
            ..Default::default()
        };
        s.response_spectrum(&options).unwrap()
    };
    // The shears of a mode have both components at once.
    let run = |s: &Structure, eccentricities, rule| run_with(s, 1, eccentricities, rule);
    let widths = [0.6 * 5.0 + 0.8 * 8.0, 0.8 * 5.0 + 0.6 * 8.0];
    let plain = run(&s, [0.0; 2], Directions::Srss);
    assert!(plain.envelopes[0].accidental_torsion.is_empty());
    let turned = run(&s, [0.05, 0.1], Directions::Srss);
    let mut by_hand = frame(true);
    for d in 0..2 {
        let unit: [f64; 2] = [[0.6, 0.8], [-0.8, 0.6]][d];
        // The envelope loses the relative sign of both components of the only mode, which the
        // base shear along the direction gives back.
        let stories = &plain.envelopes[d].stories;
        let along = |i: usize, sign: f64| {
            let [fx, fy, ..] = stories[i].bottom;
            (fx * unit[0].abs() + sign * fy * unit[1].abs()).abs()
        };
        let base = plain.envelopes[d].base_shear;
        let error = |sign: f64| (along(0, sign) / base - 1.0).abs();
        let sign = if error(1.0) < error(-1.0) { 1.0 } else { -1.0 };
        assert!(error(sign) < 1e-9);
        let forces = [along(0, sign) - along(1, sign), along(1, sign)];
        for (i, floor) in turned.envelopes[d].accidental_torsion.iter().enumerate() {
            near(floor.force, forces[i]);
            near(floor.torsion, floor.force * [0.05, 0.1][d] * widths[d]);
            near(floor.amplification, 1.0);
            let moment = [0.0, 0.0, 0.0, 0.0, 0.0, floor.torsion];
            by_hand.node_load(["T0", "T1"][d], 10 * (i as u32 + 1), moment);
        }
    }
    // With all the modes, the torsion at the base is still that of the base shear.
    let all = run_with(&s, 6, [0.05, 0.1], Directions::Srss);
    for (d, e) in [0.05, 0.1].into_iter().enumerate() {
        let floors = &all.envelopes[d].accidental_torsion;
        let sum: f64 = floors.iter().map(|t| t.torsion).sum();
        near(sum, e * widths[d] * all.envelopes[d].base_shear);
    }
    let alone = by_hand.static_linear().unwrap();
    for (rule, name) in [
        (Directions::Srss, "srss"),
        (Directions::Percentage(0.3), "percentage"),
        (Directions::Cqc3, "cqc3"),
    ] {
        let (a, b) = (run(&s, [0.05, 0.1], rule), run(&s, [0.0; 2], rule));
        for (m, member) in a.envelopes[2].members.iter().enumerate() {
            for (k, station) in member.stations.iter().enumerate() {
                let torsion = [0, 1].map(|d| {
                    let case = alone.case(["T0", "T1"][d]).unwrap();
                    case.members[m].stations[k].forces
                });
                for f in 0..6 {
                    let found = [0, 1, 2].map(|e| a.envelopes[e].members[m].stations[k].forces[f]);
                    let before = [0, 1, 2].map(|e| b.envelopes[e].members[m].stations[k].forces[f]);
                    let [x, y] = torsion.map(|t| t[f].abs());
                    let expected = [before[0] + x, before[1] + y];
                    let total = match rule {
                        Directions::Srss => math::hypot(expected[0], expected[1]),
                        Directions::Percentage(p) => {
                            let [x, y] = expected;
                            x.max(y) + p * x.min(y)
                        }
                        Directions::Cqc3 => before[2] + math::hypot(x, y),
                    };
                    for (found, expected) in found.iter().zip([expected[0], expected[1], total]) {
                        assert!(
                            (found - expected).abs() < 1e-3,
                            "{name}: {found} {expected}"
                        );
                    }
                }
                // The values that act together have the same greatest ones on their diagonal.
                for e in &a.envelopes {
                    let station = &e.members[m].stations[k];
                    let rows = station.concurrent.unwrap();
                    for (i, f) in [0, 4, 5].into_iter().enumerate() {
                        assert!((rows[i][i] - station.forces[f]).abs() < 1e-3);
                        for (j, g) in [0, 4, 5].into_iter().enumerate() {
                            assert!(rows[i][j].abs() <= station.forces[g] + 1e-3);
                        }
                    }
                }
                assert_eq!(
                    station.position,
                    alone.cases[0].members[m].stations[k].position
                );
            }
        }
        // The torsion has no resultant.
        near(a.envelopes[2].base_force[0], b.envelopes[2].base_force[0]);
    }
}

#[test]
fn a_spectrum_amplifies_on_the_worse_side() {
    let mut s = unequal();
    s.mass_from_case("dead", 1.0, G);
    let mut x = spectrum([1.0, 0.0, 0.0], 0.1);
    x.torsion_amplification = Some(TorsionAmplification {
        limit: 1.1,
        maximum: 9.0,
    });
    let options = SpectrumOptions {
        modes: 1,
        spectra: vec![x],
        ..SpectrumOptions::default()
    };
    let results = s.response_spectrum(&options).unwrap();
    let floor = &results.envelopes[0].accidental_torsion[0];
    near(floor.force, results.envelopes[0].base_shear);
    let ratio = [1.0, -1.0]
        .map(|side| twist(turned(floor.force, side * 0.5 * floor.force)))
        .into_iter()
        .fold(0.0, f64::max);
    loose(floor.amplification, (ratio / 1.1) * (ratio / 1.1));
    loose(floor.torsion, 0.5 * floor.force * floor.amplification);
    assert!(results.envelopes[1].accidental_torsion.is_empty());
}

#[test]
fn wrong_torsions_are_rejected() {
    let mut s = frame(true);
    s.mass_from_case("dead", 1.0, G);
    let rule = |limit, maximum| Some(TorsionAmplification { limit, maximum });
    let run = |s: &Structure, spectrum: Spectrum| {
        let options = SpectrumOptions {
            modes: 1,
            spectra: vec![spectrum],
            ..SpectrumOptions::default()
        };
        s.response_spectrum(&options)
    };
    let x = [1.0, 0.0, 0.0];
    assert!(run(&s, spectrum(x, 0.05)).is_ok());
    for wrong in [
        spectrum([1.0, 0.0, 0.1], 0.05),
        spectrum(x, 0.6),
        spectrum(x, -0.05),
        Spectrum {
            torsion_amplification: rule(1.2, 3.0),
            ..spectrum(x, 0.0)
        },
        Spectrum {
            torsion_amplification: rule(0.9, 3.0),
            ..spectrum(x, 0.05)
        },
        Spectrum {
            torsion_amplification: rule(1.2, 0.5),
            ..spectrum(x, 0.05)
        },
    ] {
        let fault = run(&s, wrong.clone()).unwrap_err();
        assert_eq!(fault.status, engine_api::Status::Invalid, "{wrong:?}");
    }
    let mut without = Structure::plane();
    without
        .material("m", &[("E", 2e10)])
        .section("s", &[("A", 0.1), ("I", 1e-3)])
        .node(0, [0.0; 3])
        .node(1, [0.0, 3.0, 0.0])
        .fixed(0)
        .mass(1, [1e3, 1e3, 0.0, 0.0, 0.0, 0.0])
        .story("P1", 0.0, 3.0)
        .member(1, [0, 1], "s", "m");
    assert!(run(&without, spectrum(x, 0.05)).is_err());
}
