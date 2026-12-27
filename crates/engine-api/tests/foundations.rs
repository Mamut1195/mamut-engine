//! `foundations` and the footings of `concrete_design` against equilibrium by hand; see
//! `provenance/ENG-GEO-010.md`.
use engine_api::{Results, Spectrum, SpectrumCombination, SpectrumOptions, Structure};
use engine_core::math;
use engine_core::units::UnitSystem;
use engine_core::Dof;
use engine_geo::bearing::{self, Method};
use engine_geo::settlement as soil;
use serde_json::{json, Value};

const ALL: [Dof; 6] = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];
const DOWN: f64 = 600e3;
const PUSH: f64 = 30e3;
const HEIGHT: f64 = 4.0;
const THICK: f64 = 0.5;
const WEIGHT: f64 = 50e3;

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
        s.node(i, [*x, *y, 0.0]).node(100 + i, [*x, *y, HEIGHT]);
        s.support(i, &ALL);
        s.member(i, [i, 100 + i], "s", "c");
        let [fx, fy, fz] = force.map(|v| v * kilo);
        s.node_load("P", 100 + i, [fx, fy, fz, 0.0, 0.0, 0.0]);
    }
    s.allow_experimental();
    s
}

fn footing(change: Value) -> Value {
    let mut one = json!({"id": "F", "node": 1, "size": [2.5, 2.0], "thickness": THICK,
        "weight": WEIGHT, "strength": ["P"]});
    for (key, value) in change.as_object().unwrap() {
        one[key] = value.clone();
    }
    one
}

fn solve(s: &mut Structure, foundations: Value, design: Option<Value>) -> Results {
    s.foundations(foundations);
    if let Some(design) = design {
        s.concrete_design(design);
    }
    s.static_linear().unwrap()
}

#[test]
fn the_ground_takes_the_reactions_at_the_base() {
    let (cohesion, friction) = (10e3, 0.5);
    let foundations = |along: Value| {
        json!({
            "footings": [footing(json!({"along": along, "offset": [0.1, 0.0], "soil": "g",
                "depth": 1.2, "overburden": 20e3, "passive": 5e3}))],
            "soils": [{"id": "g", "pressure": 250e3,
                "sliding": {"friction": 0.4, "adhesion": 2e3},
                "bearing": {"methods": ["meyerhof", "vesic", "hansen"], "cohesion": cohesion,
                    "friction_angle": friction, "unit_weight": 18e3}}],
            "weight_factors": [{"from": "P", "factor": 1.2}],
            "resistance_factors": {"bearing": 0.5, "sliding": 0.8, "overturning": 0.9},
        })
    };
    // The push goes along the longer side in both, whatever its global direction.
    for (along, push) in [
        (json!([1, 0, 0]), [PUSH, 0.0, -DOWN]),
        (json!([0, 1, 0]), [0.0, PUSH, -DOWN]),
    ] {
        let mut s = columns(UnitSystem::Si, &[([3.0, 7.0], push)]);
        let results = solve(&mut s, foundations(along), None);
        let f = &results.footings[0];
        let (own, tip) = (1.2 * WEIGHT, PUSH * (HEIGHT + THICK));
        let normal = DOWN + own;
        // About the center, 0.1 m ahead of the column.
        let e = (tip - 0.1 * DOWN) / normal;
        let pressure = f.pressure.as_ref().unwrap();
        near(pressure.pressure, normal / 5.0 * (1.0 + 6.0 * e / 2.5));
        near(pressure.utilization.unwrap(), pressure.pressure / 250e3);
        near(pressure.point[0], 1.35);
        assert_eq!(f.contact.as_ref().unwrap().fraction, 1.0);
        // About the edge that the push presses.
        let edge = f.overturning.as_ref().unwrap();
        near(edge.demand, tip);
        near(edge.resisted, 0.9 * (DOWN * 1.35 + own * 1.25));
        let slide = f.sliding.as_ref().unwrap();
        near(slide.demand, PUSH);
        near(slide.resisted, 0.8 * (0.4 * normal + 2e3 * 5.0 + 5e3));
        assert_eq!((f.uplift.clone(), f.unstable.len()), (None, 0));

        let long = 2.5 - 2.0 * e;
        assert!(long > 2.0);
        let case = bearing::Case {
            footing: bearing::Footing {
                width: 2.0,
                length: long,
                full_width: 2.0,
                depth: 1.2,
                base_tilt: 0.0,
                ground_slope: 0.0,
            },
            soil: bearing::Soil {
                cohesion,
                friction_angle: friction,
                unit_weight: 18e3,
                overburden: 20e3,
                base_adhesion: 0.0,
            },
            load: bearing::Load {
                vertical: normal,
                along_width: 0.0,
                along_length: PUSH,
            },
        };
        let hansen = bearing::HansenGeneral { full_length: 2.5 };
        let methods: [(&str, &dyn Method); 3] = [
            ("meyerhof", &bearing::Meyerhof),
            ("vesic", &bearing::Vesic),
            ("hansen", &hansen),
        ];
        assert_eq!(f.bearing.len(), methods.len());
        for (found, (name, method)) in f.bearing.iter().zip(methods) {
            assert_eq!(found.method, name);
            let ultimate = method.capacity(&case).unwrap().ultimate;
            near(found.pressure, ultimate);
            near(found.utilization, normal / (0.5 * ultimate * 2.0 * long));
        }
    }
}

#[test]
fn loose_or_shaken_ground_resists_less() {
    let pressure = |change: Value| {
        let mut sand = json!({"methods": ["vesic"], "cohesion": 0, "friction_angle": 0.6,
            "unit_weight": 18e3});
        for (key, value) in change.as_object().unwrap() {
            sand[key] = value.clone();
        }
        let mut s = columns(UnitSystem::Si, &[([0.0; 2], [0.0, 0.0, -DOWN])]);
        let one = json!({"soil": "g", "depth": 1.0, "overburden": 18e3});
        let foundations =
            json!({"footings": [footing(one)], "soils": [{"id": "g", "bearing": sand}]});
        solve(&mut s, foundations, None).footings[0].bearing[0].pressure
    };
    let firm = pressure(json!({}));
    // Without cohesion both terms fall by the same factor, (1 − kv)·(1 − kh/((1 − kv)·tanφ))^0.35.
    let shaken = pressure(json!({"seismic": {"from": ["P"], "horizontal": 0.2, "vertical": 0.1}}));
    let left = 1.0 - 0.2 / 0.9 / math::tan(0.6);
    near(shaken / firm, 0.9 * math::powf(left, 0.35));
    // tan φ falls to two thirds.
    let loose = pressure(json!({"local_shear": true}));
    let weaker = math::atan(math::tan(0.6) * 2.0 / 3.0);
    near(loose, pressure(json!({"friction_angle": weaker})));
    // Vesic: Ir = G/(σ'·tanφ), at half the width of 2 m below the base.
    let soft = pressure(json!({"rigidity": {"shear_modulus": 1e6, "volumetric_strain": 0.02}}));
    let index = 1e6 / ((18e3 + 18e3) * math::tan(0.6));
    let index = index / (1.0 + 0.02 * index);
    let (sin, share) = (math::sin(0.6), 2.0 / 2.5);
    let power =
        (-4.4 + 0.6 * share) * math::tan(0.6) + 3.07 * sin * math::log10(2.0 * index) / (1.0 + sin);
    near(soft / firm, math::exp(power));
    assert!(soft < firm);
}

#[test]
fn a_footing_that_the_ground_cannot_hold_says_it() {
    // It tips, and the column pulls more than the weight.
    for (force, uplift) in [([80e3, 0.0, -100e3], None), ([0.0, 0.0, 60e3], Some(1.2))] {
        let mut s = columns(UnitSystem::Si, &[([0.0; 2], force)]);
        let f = &solve(&mut s, json!({"footings": [footing(json!({}))]}), None).footings[0];
        assert_eq!(f.unstable, ["P"]);
        assert_eq!(f.pressure, None);
        assert_eq!(f.uplift.is_some(), uplift.is_some());
        if let Some(uplift) = uplift {
            near(f.uplift.as_ref().unwrap().utilization, uplift);
        }
    }
    // The water takes 5 m² of 20 kPa from the contact.
    let mut s = columns(UnitSystem::Si, &[([0.0; 2], [0.0, 0.0, -DOWN])]);
    let wet = json!({"footings": [footing(json!({"water_pressure": 20e3}))]});
    let f = &solve(&mut s, wet, None).footings[0];
    let pressed = (DOWN + WEIGHT - 100e3) / 5.0;
    near(f.pressure.as_ref().unwrap().pressure, pressed);
    near(
        f.uplift.as_ref().unwrap().utilization,
        100e3 / (DOWN + WEIGHT),
    );
}

#[test]
fn neighbours_settle_each_other() {
    let places = [
        ([0.0, 0.0], [0.0, 0.0, -600e3]),
        ([4.0, 0.0], [0.0, 0.0, -300e3]),
    ];
    let mut s = columns(UnitSystem::Si, &places);
    let one = |id: &str, node: u32| {
        json!({"id": id, "node": node, "size": [1.5, 2.5], "along": [0, 1, 0],
            "thickness": 0.5, "overburden": 20e3})
    };
    let found = solve(
        &mut s,
        json!({"footings": [one("A", 1), one("B", 2)],
            "settlement": {"service": ["P"], "layers": [
                {"thickness": 2.0, "modulus": 20e6, "poisson": 0.3, "unit_weight": 18e3},
                {"thickness": 3.0, "modulus": 40e6, "poisson": 0.3, "unit_weight": 9e3,
                    "consolidation": {"indices": {"compression": 0.2, "recompression": 0.04,
                        "void_ratio": 0.8, "overconsolidation_ratio": 1.0}}}]}}),
        None,
    );
    let loaded = |x: f64, force: f64| soil::Footing {
        x,
        y: 0.0,
        width_x: 2.5,
        width_y: 1.5,
        pressure: force / 3.75 - 20e3,
    };
    let loaded = [loaded(0.0, 600e3), loaded(4.0, 300e3)];
    let settles = |x: f64| {
        let upper = soil::Elastic {
            modulus: 20e6,
            poisson: 0.3,
        };
        let lower = soil::Elastic {
            modulus: 40e6,
            poisson: 0.3,
        };
        let mut immediate = 0.0;
        for f in &loaded {
            let at = |z: f64, e| f.displacement_at(x, 0.0, z, e).unwrap();
            immediate += at(0.0, upper) - at(2.0, upper) + at(2.0, lower) - at(5.0, lower);
        }
        // Strain of a normally consolidated clay, by thin slices.
        let count = 20_000;
        let slices = (0..count).map(|i| {
            let z = 2.0 + 3.0 * (f64::from(i) + 0.5) / f64::from(count);
            let before = 20e3 + 2.0 * 18e3 + (z - 2.0) * 9e3;
            let more = soil::stress_at(&loaded, x, 0.0, z).unwrap();
            0.2 / 1.8 * math::log10(1.0 + more / before) * 3.0 / f64::from(count)
        });
        (immediate, slices.sum::<f64>())
    };
    let mut totals = [0.0; 2];
    for (i, x) in [0.0, 4.0].into_iter().enumerate() {
        let (immediate, consolidation) = settles(x);
        let own = found.footings[i].settlement.as_ref().unwrap();
        near(own.pressure, loaded[i].pressure);
        near(own.immediate, immediate);
        // The engine takes 32 slices.
        assert!((own.consolidation / consolidation - 1.0).abs() < 1e-3);
        totals[i] = own.total;
    }
    let slope = found.footings[0].distortion.as_ref().unwrap();
    assert_eq!(slope.other, "B");
    near(slope.settlement, totals[0] - totals[1]);
    near(slope.slope, (totals[0] - totals[1]) / 4.0);
}

/// One meter of footing 0.5 m thick, with bars at 7 cm from the bottom.
fn design(change: Value) -> Value {
    let mut one = json!({"footing": "F", "size": [0.4, 0.3], "strength": ["P"],
        "sections": ["strip", "strip"], "shear_distances": [0.43, 0.43]});
    for (key, value) in change.as_object().unwrap() {
        one[key] = value.clone();
    }
    let option = |area: f64| {
        json!({"area": area, "layout": {"kind": "points",
            "points": [[-0.375, -0.18], [-0.125, -0.18], [0.125, -0.18], [0.375, -0.18]]}})
    };
    json!({"footings": [one],
        "concretes": [{"id": "c", "service_modulus": 25e9,
            "curve": {"kind": "block", "stress": 20e6, "depth_ratio": 0.8}}],
        "steels": [{"id": "s", "service_modulus": 2e11,
            "curve": {"kind": "elastic_plastic", "modulus": 2e11, "yield_stress": 4e8}}],
        "sections": [{"id": "strip", "concrete": "c",
            "shape": {"kind": "rectangle", "width": THICK, "height": 1.0},
            "bars": [{"steel": "s", "options": [option(3e-4), option(1e-4), option(2e-4)]}],
            "strength": {"crushing": 0.003}, "service": {},
            "shear": {"plain": {"z": 300e3}}}]})
}

/// Moment per meter of four bars of `area` with that block.
fn resisted(area: f64) -> f64 {
    let pull = 4.0 * area * 4e8;
    pull * (0.43 - pull / 20e6 / 2.0)
}

#[test]
fn the_concrete_takes_the_pressure_without_the_weight() {
    let punching = json!({"corners": "square", "moment_shares": [0.4, 0.4],
        "perimeters": [{"distance": 0.215, "depth": 0.43, "strength": 1e6},
            {"distance": 3.0, "depth": 0.43, "strength": 1e6}]});
    for units in [UnitSystem::Si, UnitSystem::KilonewtonMeter] {
        let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
        let mut s = columns(units, &[([0.0; 2], [PUSH, 0.0, -DOWN])]);
        let results = solve(
            &mut s,
            json!({"footings": [footing(json!({}))]}),
            Some(design(json!({"service": ["P"], "punching": punching}))),
        );
        let f = &results.concrete_footings[0];
        // Only what the column gives bends it: p = 120 kPa + slope·x along the longer side.
        let (mean, slope) = (DOWN / 5.0, PUSH * 4.5 / (2.0 * math::powi(2.5, 3) / 12.0));
        // From `at` to the edge at 1.25 m, and about `at`.
        let force = |at: f64| (1.25 - at) * (mean + slope * (1.25 + at) / 2.0);
        let moment = |at: f64| {
            let arm = 1.25 - at;
            arm * arm * ((mean + slope * at) / 2.0 + slope * arm / 3.0)
        };
        let [along, across] = f.bending.as_slice() else {
            panic!("{:?}", f.bending)
        };
        assert_eq!(
            (along.face.as_str(), across.face.as_str()),
            ("bottom", "bottom")
        );
        near(along.moment, moment(0.2) * kilo);
        near(across.moment, mean * 0.85 * 0.85 / 2.0 * kilo);
        near(f.shear[0].force, force(0.2 + 0.43) * kilo);
        near(f.shear[1].force, mean * (0.85 - 0.43) * kilo);
        near(f.shear[0].utilization.unwrap(), force(0.63) / 300e3);
        // The least bars that resist.
        assert!(resisted(1e-4) < moment(0.2) && moment(0.2) < resisted(2e-4));
        near(along.resisted.unwrap(), resisted(2e-4) * kilo);
        let chosen =
            [&f.chosen.along, &f.chosen.across].map(|c| c.as_ref().unwrap().bars[0].option);
        let small = if mean * 0.85 * 0.85 / 2.0 < resisted(1e-4) {
            1
        } else {
            2
        };
        assert_eq!(chosen, [2, small]);
        assert!(f.steel_stress.as_ref().unwrap().stress > 0.0);

        // The perimeter beyond the footing does not punch. Inside the other, 0.83 by 0.73 m.
        let [punch] = f.punching.as_slice() else {
            panic!("{:?}", f.punching)
        };
        let (a, b) = (0.83, 0.73);
        near(punch.length, 2.0 * (a + b));
        near(punch.shear, -(DOWN - mean * a * b) * kilo);
        near(
            punch.moments[1],
            (PUSH * 4.5 - slope * b * a * a * a / 12.0) * kilo,
        );
        // By hand: v = V/(u·d) + γ·M·x/(d·J), with J = a³/6 + b·a²/2.
        let inertia = a * a * a / 6.0 + b * a * a / 2.0;
        let turn = 0.4 * punch.moments[1] / kilo * a / 2.0 / inertia;
        let stress = (-punch.shear / kilo / punch.length + turn) / 0.43;
        near(punch.stress, stress * kilo);
        near(punch.point[0], a / 2.0);
    }
}

#[test]
fn partial_contact_and_uplift_bend_both_faces() {
    // e = 1.0 m of 1.25: only 0.75 m of the base press the ground, and the rest hangs.
    let push = 110e3;
    let weight = 200e3;
    let mut s = columns(
        UnitSystem::Si,
        &[([0.0; 2], [push, 0.0, -(4.5 * push - weight)])],
    );
    let foundations = json!({"footings": [footing(json!({"weight": weight}))]});
    let mut one = design(json!({}));
    one["footings"][0]
        .as_object_mut()
        .unwrap()
        .remove("sections");
    let results = solve(&mut s, foundations, Some(one));
    near(results.footings[0].contact.as_ref().unwrap().fraction, 0.3);
    let bending = &results.concrete_footings[0].bending;
    let normal = 4.5 * push;
    let peak = 2.0 * normal / (0.75 * 2.0);
    let down = weight / 5.0;
    // The triangle starts at 0.5 m, beyond the face at 0.2 m.
    let bottom = normal / 2.0 * (1.0 - 0.2) - down * 1.05 * 1.05 / 2.0;
    let top = down * 1.05 * 1.05 / 2.0;
    let find = |face: &str| {
        let mut all = bending.iter();
        all.find(|b| b.direction == "along" && b.face == face)
            .unwrap()
    };
    near(find("bottom").moment, bottom);
    near(find("top").moment, top);
    assert_eq!(find("bottom").resisted, None);
    near(
        results.footings[0].pressure.as_ref().unwrap().pressure,
        peak,
    );
}

#[test]
fn a_spectrum_takes_every_combination_of_its_extremes() {
    let mut s = columns(UnitSystem::Si, &[([0.0; 2], [0.0, 0.0, -DOWN])]);
    s.mass(101, [2e4, 2e4, 0.0, 0.0, 0.0, 0.0]);
    s.foundations(json!({"footings": [footing(json!({"strength": ["E"]}))]}));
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
    let results = s.response_spectrum(&options).unwrap();
    let all = &results.seismic_combinations[0];
    let high = all.maximum.node(1).unwrap().reactions;
    let low = all.minimum.node(1).unwrap().reactions;
    let half = [0, 1, 2, 3, 4].map(|k| (high[k] - low[k]) / 2.0);
    // Shear and moment of the base press the same side together.
    let tip = |force: f64, moment: f64| moment + force * THICK;
    let normal = DOWN + WEIGHT;
    let expected = normal / 5.0
        + 6.0 * tip(half[0], half[4]) / (2.0 * 2.5 * 2.5)
        + 6.0 * tip(half[1], half[3]) / (2.5 * 2.0 * 2.0);
    assert!(half[0] > 1e3 && half[1] > 1e3);
    near(
        results.footings[0].pressure.as_ref().unwrap().pressure,
        expected,
    );
}

/// Lifted base under a push along x and a vertical earthquake: the worst shear is with a
/// vertical force between its extremes.
#[test]
fn a_spectrum_is_searched_between_its_extremes() {
    let (middle, swing, tip) = (311e3, 89e3, 100e3);
    let mut s = columns(UnitSystem::Si, &[([0.0; 2], [0.0, 0.0, -middle])]);
    // The acceleration is 1 m/s² in every mode.
    s.mass(101, [tip / (HEIGHT + THICK), 0.0, swing, 0.0, 0.0, 0.0]);
    s.foundations(
        json!({"footings": [footing(json!({"size": [1.0, 1.0], "weight": 0.0,
        "strength": ["E"]}))]}),
    );
    s.concrete_design(json!({"footings": [{"footing": "F", "size": [0.2, 0.2],
        "strength": ["E"], "shear_distances": [0.15, 0.15]}]}));
    let spectra = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]].map(|direction| Spectrum {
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
    let results = s.response_spectrum(&options).unwrap();
    // Triangle of pressure of length 3u: what is beyond a line 0.25 m from the pressed edge.
    let shear = |n: f64| {
        let u = 0.5 - tip / n;
        let r = 0.25 / (3.0 * u);
        n * if r < 1.0 { r * (2.0 - r) } else { 1.0 }
    };
    let ends = shear(middle - swing).max(shear(middle + swing));
    let steps = (0..=10_000).map(|i| middle + swing * (f64::from(i) / 5e3 - 1.0));
    let worst = steps.map(shear).fold(0.0, f64::max);
    assert!(worst > 1.09 * ends);
    let shears = &results.concrete_footings[0].shear;
    let found = shears.iter().map(|s| s.force).fold(0.0, f64::max);
    assert!((found / worst - 1.0).abs() < 1e-4, "{found} is not {worst}");
}

#[test]
fn wrong_foundations_say_what_is_wrong() {
    let soil = json!([{"id": "g", "bearing": {"methods": ["hansen"], "cohesion": 1e4,
        "friction_angle": 0.0, "unit_weight": 1e4}}]);
    let two = json!([footing(json!({})), footing(json!({"id": "G"}))]);
    let ground = |change: Value| {
        let mut bearing = json!({"methods": ["vesic"], "cohesion": 0, "friction_angle": 0.5,
            "unit_weight": 1e4});
        for (key, value) in change.as_object().unwrap() {
            bearing[key] = value.clone();
        }
        json!({"footings": [footing(json!({}))], "soils": [{"id": "g", "bearing": bearing}]})
    };
    for (foundations, text) in [
        (json!({"footings": []}), "at least one"),
        (
            json!({"footings": [footing(json!({"node": 101}))]}),
            "support in Uz",
        ),
        (
            json!({"footings": [footing(json!({"strength": ["Q"]}))]}),
            "Q",
        ),
        (json!({"footings": two}), "under the same node"),
        (
            json!({"footings": [footing(json!({"soil": "g"}))], "soils": soil}),
            "`overburden`",
        ),
        (
            ground(json!({"local_shear": true, "rigidity": {"shear_modulus": 1e6}})),
            "one of them",
        ),
        (
            ground(json!({"cohesion": 1e3, "seismic": {"from": ["P"], "horizontal": 0.1}})),
            "without cohesion",
        ),
        (
            ground(json!({"seismic": {"from": ["Q"], "horizontal": 0.1}})),
            "Q",
        ),
        (
            json!({"footings": [footing(json!({"soil": "h"}))]}),
            "soil h is missing",
        ),
        (
            json!({"footings": [footing(json!({"along": [0, 0, 1]}))]}),
            "horizontal",
        ),
    ] {
        let mut s = columns(UnitSystem::Si, &[([0.0; 2], [0.0, 0.0, -DOWN])]);
        s.foundations(foundations);
        let error = s.static_linear().unwrap_err().to_string();
        assert!(
            error.contains("foundations") && error.contains(text),
            "{error}"
        );
    }
    let mut s = columns(UnitSystem::Si, &[([0.0; 2], [0.0, 0.0, -DOWN])]);
    s.concrete_design(design(json!({})));
    let error = s.static_linear().unwrap_err().to_string();
    assert!(error.contains("needs those of `foundations`"), "{error}");
    s.foundations(json!({"footings": [footing(json!({}))]}));
    for (change, text) in [
        (json!({"bands": [0.2, 0.9]}), "`bands`"),
        (
            json!({"shear_tension": true, "sections": null}),
            "`shear_tension`",
        ),
    ] {
        let mut design = design(change);
        let one = design["footings"][0].as_object_mut().unwrap();
        one.retain(|_, value| !value.is_null());
        s.concrete_design(design);
        let error = s.static_linear().unwrap_err().to_string();
        assert!(error.contains(text), "{error}");
    }
}

#[test]
fn the_struts_pull_the_bars_away_from_the_column() {
    let bars = 4e-4;
    let run = |change: Value| {
        let mut one = design(change);
        let section = &mut one["sections"][0];
        section["bars"][0] = json!({"steel": "s", "area": bars, "layout": {"kind": "points",
            "points": [[-0.375, -0.18], [-0.125, -0.18], [0.125, -0.18], [0.375, -0.18]]}});
        section["webs"] = json!([{"id": "w", "width": 1.0, "lever_arm": 0.36, "concrete": 0,
            "strut_stress": 12e6, "strut_cot": 1.5,
            "stirrups": {"area": 1e-4, "legs": 4, "spacing": 0.2, "strength": 4e8}}]);
        section["shear"] = json!({"z": "w"});
        let mut s = columns(
            UnitSystem::KilonewtonMeter,
            &[([0.0; 2], [0.0, 0.0, -DOWN])],
        );
        let ground = json!({"footings": [footing(json!({}))]});
        let results = solve(&mut s, ground, Some(one));
        results.concrete_footings[0].bending[0].clone()
    };
    // The block and the bars balance the tension, and give the moment about mid depth.
    let left = |tension: f64| {
        let pull = 4.0 * bars * 4e8;
        let press = pull - tension;
        pull * 0.18 + press * (0.25 - press / 20e6 / 2.0)
    };
    let mean = DOWN / 5.0;
    let face = mean * 1.05 * 1.05 / 2.0;

    // Compared at the face itself, the shear there pulls too.
    let at_face = run(json!({"shear_tension": true, "shear_distances": [0, 0]}));
    let tension = 1.5 * mean * 1.05;
    near(at_face.moment, face / 1e3);
    near(at_face.tension, tension / 1e3);
    let share = at_face.utilization.unwrap();
    // The engine joins 16 points of this curve with lines below it.
    let exact = face / share / left(tension / share);
    assert!((0.995..=1.0 + 1e-9).contains(&exact), "{exact}");
    assert!(share > 1.1 * face / left(0.0));

    // Farther than 0.36·1.5/2 = 0.27 m, what it adds is less than the moment has fallen.
    let farther = run(json!({"shear_tension": true}));
    assert_eq!((farther.moment, farther.tension), (at_face.moment, 0.0));
    near(farther.utilization.unwrap(), face / left(0.0));

    // In 0.8 m of the 2 m, the bars take 2.5 times as much.
    let band = run(json!({"bands": [0.8, 0.9]}));
    near(band.moment, 2.5 * face / 1e3);
    let band = run(json!({"bands": [0.8, 0.9], "shear_tension": true, "shear_distances": [0, 0]}));
    near(band.tension, 2.5 * tension / 1e3);
}

#[test]
fn a_moment_of_rounding_size_does_not_change_the_design() {
    let foundations = json!({"footings": [footing(json!({"along": [0.8, 0.6, 0.0]}))]});
    let bending = |push: f64| {
        let mut s = columns(UnitSystem::Si, &[([0.0; 2], [push, 0.0, -DOWN])]);
        let results = solve(&mut s, foundations.clone(), Some(design(json!({}))));
        let all = results.concrete_footings[0].bending.clone();
        [all[0].moment, all[1].moment]
    };
    let even = bending(0.0);
    near(even[0], DOWN / 5.0 * 1.05 * 1.05 / 2.0);
    for push in [1e-6, 1e-3] {
        let almost = bending(push);
        near(almost[0], even[0]);
        near(almost[1], even[1]);
    }
}

/// Weaker ground under the first one: a block punches through it. Vesic without friction.
#[test]
fn a_weak_layer_under_the_ground_governs() {
    let bearing = |lower: Value| {
        json!({"footings": [footing(json!({"soil": "g", "depth": 0, "overburden": 18e3}))],
            "soils": [{"id": "g", "bearing": {"methods": ["vesic"], "cohesion": 100e3,
                "friction_angle": 0, "unit_weight": 18e3, "lower": lower}}]})
    };
    let lower = |way: Value| {
        let mut lower = json!({"thickness": 1, "cohesion": 40e3, "friction_angle": 0,
            "unit_weight": 17e3});
        for (key, value) in way.as_object().unwrap() {
            lower[key] = value.clone();
        }
        lower
    };
    let still = &[([0.0; 2], [0.0, 0.0, -DOWN])];
    let pressure = |way: Value| {
        let mut s = columns(UnitSystem::Si, still);
        solve(&mut s, bearing(lower(way)), None).footings[0].bearing[0].pressure
    };
    // Nc·sc, with B/L = 0.8 and then 3/3.5 at the lower layer.
    let shaped = |share: f64| (std::f64::consts::PI + 2.0) * (1.0 + 0.2 * share);
    let below = 40e3 * shaped(0.8) + 36e3;
    let sides = 2.0 * (1.0 + 0.8) / 2.0 * 60e3;
    near(
        pressure(json!({"punching": {"coefficient": 0, "adhesion": 60e3}})),
        below + sides - 18e3,
    );
    near(
        pressure(json!({"projected_area": true})),
        18e3 + 40e3 * shaped(3.0 / 3.5) * (3.0 * 3.5) / 5.0,
    );
    let first = 100e3 * shaped(0.8) + 18e3;
    let second = 200e3 * shaped(0.8) + 18e3;
    near(
        pressure(json!({"cohesion": 200e3, "failure_depth": 2})),
        first + (second - first) / 4.0,
    );

    let way = json!({"projected_area": true});
    let mut two = lower(way.clone());
    two["failure_depth"] = json!(2);
    let mut loose = bearing(lower(way.clone()));
    loose["soils"][0]["bearing"]["local_shear"] = json!(true);
    let pushed = &[([0.0; 2], [PUSH, 0.0, -DOWN])];
    for (given, loads, text) in [
        (bearing(two), still, "needs one of"),
        (loose, still, "does not go with"),
        (bearing(lower(way)), pushed, "need a vertical load"),
    ] {
        let mut s = columns(UnitSystem::Si, loads);
        s.foundations(given);
        let error = s.static_linear().unwrap_err().to_string();
        assert!(error.contains(text), "{error}");
    }
}

#[test]
fn a_column_that_pulls_lifts_the_ground_over_its_footing() {
    let up = 100e3;
    let mut s = columns(UnitSystem::KilonewtonMeter, &[([0.0; 2], [0.0, 0.0, up])]);
    let foundations = json!({"footings": [footing(json!({"size": [2, 2], "strength": []}))],
        "pullouts": [{"footing": "F", "strength": ["P"], "foundation": 20e3,
            "cover": [{"thickness": 2, "unit_weight": 18e3, "friction": [0, 10e3]}],
            "cone_angle": math::atan(0.5), "vertical_shear": true,
            "bearing_above": {"shaft_area": 0.16, "resistance": 90e3},
            "resistance_factor": 0.5}]});
    let results = solve(&mut s, foundations, None);
    // A frustum of 2 m between squares of 2 m and 4 m, and a prism with 5 kPa on its sides.
    let cone = 18.0 * 2.0 / 3.0 * (4.0 + 8.0 + 16.0) + 20.0;
    let prism = 18.0 * 8.0 + 5.0 * 16.0 + 20.0;
    let above = 90.0 * (4.0 - 0.16) + 20.0;
    let found = &results.footings[0].pullout;
    assert_eq!(found.len(), 3);
    for (own, (method, held)) in found.iter().zip([
        ("cone", cone),
        ("vertical_shear", prism),
        ("bearing_above", above),
    ]) {
        assert_eq!((own.method.as_str(), own.from.as_str()), (method, "P"));
        near(own.demand, 100.0);
        near(own.resisted, 0.5 * held);
        near(own.utilization, 100.0 / (0.5 * held));
    }
}

/// The springs of a base go back to a model, and the flexibility gives the settlement of
/// linear ground.
#[test]
fn the_ground_gives_springs_and_flexibility() {
    let (modulus, poisson) = (10e6, 0.3);
    let one = |id: &str, node: u32, along: [f64; 3]| {
        footing(
            json!({"id": id, "node": node, "size": [2, 2], "along": along,
            "weight": 0, "overburden": 0, "strength": []}),
        )
    };
    let foundations = json!({
        "footings": [one("A", 1, [1.0, 0.0, 0.0]), one("B", 2, [0.0, 1.0, 0.0])],
        "base_springs": [
            {"footing": "A", "shear_modulus": modulus, "poisson": poisson},
            {"footing": "B", "shear_modulus": modulus, "poisson": poisson}],
        "settlement": {"service": ["P"], "flexibility": true, "layers": [
            {"thickness": 3, "modulus": 20e6, "poisson": 0.3, "unit_weight": 18e3}]}});
    let loads = [
        ([0.0; 2], [0.0, 0.0, -DOWN]),
        ([4.0, 0.0], [0.0, 0.0, -DOWN / 2.0]),
    ];
    let mut s = columns(UnitSystem::KilonewtonMeter, &loads);
    let results = solve(&mut s, foundations, None);
    let [a, b] = [0, 1].map(|i| &results.footings[i]);
    for f in [a, b] {
        let rows = &f.flexibility[0];
        assert_eq!(rows.from, "P");
        let total = rows.settlements[0] * 600.0 + rows.settlements[1] * 300.0;
        near(total, f.settlement.as_ref().unwrap().total);
    }
    let springs = a.springs.as_ref().unwrap();
    assert_eq!(springs.at, [0.0, 0.0, -THICK]);
    // A square of B = 1 m at the surface.
    let vertical = 4.7 * modulus / 1e3 / (1.0 - poisson);
    let turned = 4.0 * modulus / 1e3 / (1.0 - poisson);
    near(springs.springs[2].k, vertical);
    near(springs.springs[4].k, turned);
    assert_eq!(springs.springs[0].rotation, None);
    let axes = b.springs.as_ref().unwrap().springs[0].rotation.unwrap();
    assert_eq!(axes[0], [0.0, 1.0, 0.0]);

    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.node(1, [0.0; 3]).node(2, [0.0; 3]);
    s.support(1, &ALL);
    for (i, spring) in (1..).zip(&springs.springs) {
        s.spring(i, &[1, 2], spring.dof, spring.k);
    }
    s.node_load("P", 2, [0.0, 0.0, -600.0, 0.0, 30.0, 0.0]);
    let moved = s.static_linear().unwrap();
    let node = moved.case("P").unwrap().node(2).unwrap().displacements;
    near(node[2], -600.0 / vertical);
    near(node[4], 30.0 / turned);
}

/// Two pushes along x: one keeps the whole base pressed, and the other lifts a part.
#[test]
fn each_case_has_its_contact_its_edges_and_its_checks() {
    let asked = |change: Value| {
        let mut one = footing(json!({"soil": "g", "depth": 1.2, "overburden": 20e3}));
        for (key, value) in change.as_object().unwrap() {
            one[key] = value.clone();
        }
        json!({"footings": [one], "resistance_factors": {"overturning": 0.9},
            "soils": [{"id": "g", "pressure": 250e3, "sliding": {"friction": 0.4},
                "bearing": {"methods": ["meyerhof"], "cohesion": 10e3, "friction_angle": 0.5,
                    "unit_weight": 18e3}}],
            "settlement": {"service": ["P"], "layers": [
                {"thickness": 3.0, "modulus": 20e6, "poisson": 0.3, "unit_weight": 18e3}]}})
    };
    let build = |units| {
        let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
        let mut s = columns(units, &[([3.0, 7.0], [PUSH, 0.0, -DOWN])]);
        let more = [100e3 * kilo, 0.0, -DOWN * kilo, 0.0, 0.0, 0.0];
        s.node_load("Q", 101, more);
        s
    };
    let both = json!({"strength": ["P", "Q"], "results_by_case": true});
    let found = solve(&mut build(UnitSystem::Si), asked(both.clone()), None);
    let cases = &found.footings[0].cases;
    assert_eq!([&cases[0].from, &cases[1].from], ["P", "Q"]);
    let n = DOWN + WEIGHT;
    let arm = HEIGHT + THICK;
    let gross = |x: f64, y: f64, plane: [f64; 3]| plane[0] + plane[1] * x + plane[2] * y;

    // Whole contact: N/A ± M/W.
    let (p, moment) = (&cases[0], PUSH * arm);
    near(p.vertical.unwrap(), n);
    near(p.horizontal.unwrap()[0], PUSH);
    near(p.resultant.unwrap()[0], moment / n);
    let plane = p.plane.unwrap();
    near(
        gross(1.25, 0.0, plane),
        n / 5.0 + moment * 6.0 / (2.0 * 2.5 * 2.5),
    );
    near(
        gross(-1.25, 0.0, plane),
        n / 5.0 - moment * 6.0 / (2.0 * 2.5 * 2.5),
    );
    assert_eq!(p.contact_polygon.len(), 4);
    // Partial contact: a triangle over three times the distance from the load to the edge.
    let (q, moment) = (&cases[1], 100e3 * arm);
    let length = 3.0 * (1.25 - moment / n);
    let most = 2.0 * n / (2.0 * length);
    near(q.pressure.as_ref().unwrap().pressure, most);
    for corner in &q.corners {
        if corner.point[0] > 0.0 {
            near(corner.pressure, most);
        } else {
            assert_eq!(corner.pressure, 0.0);
        }
    }
    let least = q.contact_polygon.iter().fold(f64::MAX, |m, p| m.min(p[0]));
    near(least, 1.25 - length);
    // It can only tip about the edge at +x. Along the other axis nothing tips it.
    let tipped: Vec<_> = q.edges.iter().filter(|e| e.demand > 1.0).collect();
    assert_eq!((q.edges.len(), tipped.len()), (4, 1));
    assert_eq!((&*tipped[0].axis, tipped[0].edge[0][0]), ("across", 1.25));
    near(tipped[0].demand, moment);
    near(tipped[0].resisted, 0.9 * n * 1.25);
    let along = q.edges.iter().find(|e| e.axis == "along").unwrap();
    near(along.resisted, 0.9 * n);

    // Each case is what a footing with that case alone gives, and the worst is one of them.
    let alone = |name: &str| {
        let one = asked(json!({"strength": [name]}));
        solve(&mut build(UnitSystem::Si), one, None)
            .footings
            .remove(0)
    };
    for case in cases {
        let one = alone(&case.from);
        assert!(one.cases.is_empty());
        assert_eq!(case.pressure, one.pressure);
        assert_eq!(case.contact, one.contact);
        assert_eq!(case.overturning, one.overturning);
        assert_eq!(case.sliding, one.sliding);
        assert_eq!(case.uplift, one.uplift);
        assert_eq!(case.bearing, one.bearing);
        assert_eq!(case.stable, Some(one.unstable.is_empty()));
    }
    // The case of service joins that of strength with its name.
    assert_eq!(cases.len(), 2);
    assert_eq!(p.settlement, found.footings[0].settlement);
    assert!(p.settlement.is_some() && q.settlement.is_none());

    let same = solve(&mut build(UnitSystem::KilonewtonMeter), asked(both), None);
    let other = &same.footings[0].cases[1];
    near(other.plane.unwrap()[1] * 1e3, q.plane.unwrap()[1]);
    near(other.edges[1].demand * 1e3, q.edges[1].demand);
}

/// Cuts at the faces, at any other place, and along both sides, against statics by hand.
#[test]
fn the_footing_gives_its_moment_and_shear_in_any_section() {
    let mut s = columns(UnitSystem::Si, &[([0.0; 2], [PUSH, 0.0, -DOWN])]);
    let foundations = json!({"footings": [footing(json!({"offset": [0.15, 0.0]}))]});
    let asked = json!({"stations": 6, "cuts": [
        {"direction": "along", "at": 0.2}, {"direction": "along", "at": -0.7},
        {"direction": "across", "at": 0.6}]});
    let plain = solve(&mut s, foundations.clone(), Some(design(json!({}))));
    let found = solve(&mut s, foundations, Some(design(asked)));
    let (plain, found) = (&plain.concrete_footings[0], &found.concrete_footings[0]);
    // Asking for sections changes nothing else.
    assert_eq!(
        (&plain.bending, &plain.shear),
        (&found.bending, &found.shear)
    );
    assert!(plain.cuts.is_empty() && plain.force_diagrams.is_empty());
    // Net pressure, that of the column alone, on a base from -1.1 to 1.4 m.
    let moment = PUSH * (HEIGHT + THICK) - 0.15 * DOWN;
    let net = |x: f64| DOWN / 5.0 + moment * (x - 0.15) * 12.0 / (2.0 * math::powi(2.5, 3));
    let beyond = |from: f64, to: f64, about: f64| {
        // Simpson is exact for the pressure and its first moment.
        let middle = (from + to) / 2.0;
        let sum =
            |f: &dyn Fn(f64) -> f64| (to - from).abs() / 6.0 * (f(from) + 4.0 * f(middle) + f(to));
        [sum(&net), sum(&|x| net(x) * (x - about).abs())]
    };
    let both = |pair: [f64; 2], value: f64| pair.map(|v| near(v, value));
    let [face, inner, across] = [0, 1, 2].map(|i| &found.cuts[i].cases[0]);
    let [force, bends] = beyond(0.2, 1.4, 0.2);
    both(face.moment, bends);
    both(face.shear, -force);
    let [force, bends] = beyond(-1.1, -0.7, -0.7);
    both(inner.moment, bends);
    both(inner.shear, force);
    both(across.moment, DOWN / 5.0 * 0.4 * 0.4 / 2.0);
    both(across.shear, -DOWN / 5.0 * 0.4);
    let bottom = found
        .bending
        .iter()
        .find(|b| b.direction == "along")
        .unwrap();
    near(bottom.moment, face.moment[0]);
    // The diagrams go from edge to edge, free at both.
    assert_eq!(found.force_diagrams.len(), 2);
    let along = &found.force_diagrams[0].stations;
    assert_eq!((along.len(), along[0].at, along[5].at), (6, -1.1, 1.4));
    assert!(along[0].moment[1].abs() < 1e-6 && along[5].moment[1].abs() < 1e-6);
    let [force, bends] = beyond(-1.1, -0.6, -0.6);
    near(along[1].at, -0.6);
    both(along[1].moment, bends);
    both(along[1].shear, force);

    let mut wrong = columns(UnitSystem::Si, &[([0.0; 2], [PUSH, 0.0, -DOWN])]);
    wrong.foundations(json!({"footings": [footing(json!({}))]}));
    wrong.concrete_design(design(json!({"cuts": [{"direction": "along", "at": 1.3}]})));
    let error = wrong.static_linear().unwrap_err().to_string();
    assert!(error.contains("not on the footing"), "{error}");
}

/// Each case of the concrete is what a footing with that case alone gives.
#[test]
fn the_concrete_of_each_case_is_that_of_the_case_alone() {
    let build = || {
        let mut s = columns(
            UnitSystem::KilonewtonMeter,
            &[([0.0; 2], [PUSH, 9e3, -DOWN])],
        );
        s.node_load("Q", 101, [-20.0, 0.0, -350.0, 0.0, 0.0, 0.0]);
        s
    };
    let run = |names: &[&str], by_case: bool| {
        let foundations = json!({"footings": [footing(json!({}))]});
        let mut asked = design(json!({"strength": names, "service": names,
            "results_by_case": by_case, "punching": {"corners": "square",
                "moment_shares": [0.4, 0.4],
                "perimeters": [{"distance": 0.2, "depth": 0.43, "strength": 1.2e6}]}}));
        // One option: with several, each footing alone would take its own bars.
        let options = asked["sections"][0]["bars"][0]["options"]
            .as_array_mut()
            .unwrap();
        options.truncate(1);
        solve(&mut build(), foundations, Some(asked))
            .concrete_footings
            .remove(0)
    };
    let all = run(&["P", "Q"], true);
    assert_eq!(all.cases.len(), 2);
    for (case, name) in all.cases.iter().zip(["P", "Q"]) {
        let alone = run(&[name], false);
        assert!(alone.cases.is_empty() && case.stable && case.from == name);
        assert!(!case.bending.is_empty() && !case.punching.is_empty());
        assert!(case.steel_stress.is_some());
        assert_eq!(case.bending, alone.bending);
        assert_eq!(case.shear, alone.shear);
        assert_eq!(case.punching, alone.punching);
        assert_eq!(case.steel_stress, alone.steel_stress);
        assert_eq!(case.concrete_stress, alone.concrete_stress);
        assert_eq!(case.crack_width, alone.crack_width);
    }
}
