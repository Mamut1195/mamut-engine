//! Response spectrum with forces, drifts, and directions, against modes solved by hand:
//! `provenance/ENG-ANL-012.md`.
use engine_api::{
    CancelToken, CaseResults, Directions, Dof, Envelope, Modes, Results, Spectrum,
    SpectrumCombination, SpectrumOptions, Status, Structure, UnitSystem,
};
use engine_core::math;
use serde_json::{json, Value};

const H: f64 = 3.0;
const E: f64 = 2e10;
const INERTIA: f64 = 1e-3;
const MASS: f64 = 5000.0;

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-9 * expected.abs().max(1.0),
        "{actual} != {expected}"
    );
}

/// A column per story whose joints do not turn: each story is a spring of 12 E I/h³, and its
/// moments are V h/2. The two masses are equal.
fn shear_building() -> Structure {
    let mut s = Structure::plane();
    s.material("m", &[("E", E)])
        .section("s", &[("A", 0.1), ("I", INERTIA)]);
    for floor in 0..3 {
        s.node(floor, [0.0, H * f64::from(floor), 0.0]);
    }
    s.fixed(0);
    for floor in 1..3 {
        s.support(floor, &[Dof::Uy, Dof::Rz]);
        s.member(floor, [floor - 1, floor], "s", "m");
        s.mass(floor, [MASS, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let level = H * f64::from(floor);
        s.story(&format!("P{floor}"), level - H, level);
    }
    s
}

/// Eigenvalue and shape `[1, x]` of both modes: `(2k − λm) − k x = 0` with
/// `λ = (3 ∓ √5)/2 · k/m`.
fn modes() -> [(f64, f64); 2] {
    let k = 12.0 * E * INERTIA / (H * H * H);
    [-1.0, 1.0].map(|sign| {
        let ratio = (3.0 + sign * math::sqrt(5.0)) / 2.0;
        (ratio * k / MASS, 2.0 - ratio)
    })
}

fn period(eigenvalue: f64) -> f64 {
    std::f64::consts::TAU / math::sqrt(eigenvalue)
}

/// `[drift 1, drift 2, shear 1, shear 2]` of a mode for an acceleration, with their signs.
fn modal_response((eigenvalue, x): (f64, f64), acceleration: f64) -> [f64; 4] {
    let factor = (1.0 + x) / (1.0 + x * x) * acceleration;
    let (first, second) = (factor / eigenvalue, factor * x / eigenvalue);
    [
        first / H,
        (second - first) / H,
        MASS * factor * (1.0 + x),
        MASS * factor * x,
    ]
}

fn along_x(points: Vec<(f64, f64)>, residual_acceleration: f64) -> Spectrum {
    Spectrum {
        direction: [1.0, 0.0, 0.0],
        points,
        damping: 0.05,
        residual_acceleration,
        ..Spectrum::default()
    }
}

fn run(s: &Structure, modes: usize, spectra: Vec<Spectrum>, directions: Directions) -> Results {
    let options = SpectrumOptions {
        modes,
        spectra,
        directions,
        ..Default::default()
    };
    s.response_spectrum(&options).unwrap()
}

fn check_stories(envelope: &Envelope, expected: [f64; 4]) {
    for i in 0..2 {
        let story = envelope.story(["P1", "P2"][i]).unwrap();
        let drift = story.drift_x.unwrap().max.value;
        assert!((drift / expected[i] - 1.0).abs() < 1e-9, "{drift}");
        let shear = expected[2 + i];
        close(story.bottom[0], shear);
        let column = envelope.member(i as u32 + 1).unwrap();
        let (min, max) = column.range(engine_api::Force::Mz).unwrap();
        close(max, shear * H / 2.0);
        close(min, -shear * H / 2.0);
    }
    close(envelope.base_force[0], expected[2]);
    close(envelope.base_shear, expected[2]);
}

#[test]
fn drifts_and_forces_are_combined_mode_by_mode() {
    let modes = modes();
    let accelerations = [2.0, 7.0];
    let points = [
        (period(modes[1].0), accelerations[1]),
        (period(modes[0].0), accelerations[0]),
    ];
    // The periods of the table are those of the modes: a little wider, against rounding.
    let points = vec![
        (0.0, points[0].1),
        (points[0].0 * 1.01, points[0].1),
        (points[1].0 * 0.99, points[1].1),
        (9.0, points[1].1),
    ];
    let results = run(
        &shear_building(),
        2,
        vec![along_x(points, 0.0)],
        Directions::Srss,
    );
    let [a, b] = [0, 1].map(|n| modal_response(modes[n], accelerations[n]));
    // CQC with equal damping, written for r = ω2/ω1.
    let r = math::sqrt(modes[1].0 / modes[0].0);
    let z = 0.05 * 0.05;
    let rho = 8.0 * z * (1.0 + r) * r * math::sqrt(r)
        / ((1.0 - r * r) * (1.0 - r * r) + 4.0 * z * r * (1.0 + r) * (1.0 + r));
    let expected =
        [0, 1, 2, 3].map(|i| math::sqrt(a[i] * a[i] + b[i] * b[i] + 2.0 * rho * a[i] * b[i]));
    let envelope = results.envelopes.last().unwrap();
    check_stories(envelope, expected);
    // The difference of the greatest displacements is another number.
    let subtracted = (envelope.node(2).unwrap().ux() - envelope.node(1).unwrap().ux()) / H;
    assert!((subtracted / expected[1] - 1.0).abs() > 0.02);
}

#[test]
fn the_mass_outside_the_modes_moves_with_the_ground() {
    // One mode with a residual acceleration is the static response of the other mode.
    let modes = modes();
    let points = vec![(0.0, 2.0), (9.0, 2.0)];
    let s = shear_building();
    let results = run(&s, 1, vec![along_x(points.clone(), 1.3)], Directions::Srss);
    let [a, b] = [(0, 2.0), (1, 1.3)].map(|(n, sa)| modal_response(modes[n], sa));
    let expected = [0, 1, 2, 3].map(|i| math::sqrt(a[i] * a[i] + b[i] * b[i]));
    check_stories(results.envelopes.last().unwrap(), expected);
    // With every mode nothing is left out.
    let all = run(&s, 2, vec![along_x(points.clone(), 1.3)], Directions::Srss);
    let bare = run(&s, 2, vec![along_x(points, 0.0)], Directions::Srss);
    close(all.envelopes[1].base_shear, bare.envelopes[1].base_shear);
}

/// A cantilever as stiff along X as along Y, so that both motions have the same mode.
fn mast() -> Structure {
    let mut s = Structure::space();
    s.material("m", &[("E", E), ("G", 8e9)]).section(
        "s",
        &[("A", 0.1), ("J", 2e-3), ("Iy", INERTIA), ("Iz", INERTIA)],
    );
    s.node(1, [0.0; 3]).node(2, [0.0, 0.0, H]).fixed(1);
    s.member(1, [1, 2], "s", "m");
    s.mass(2, [MASS, MASS, 0.0, 0.0, 0.0, 0.0]);
    s
}

#[test]
fn directions_add_as_requested() {
    let (sa, minor) = (2.0, 0.6);
    let (c, s) = (0.8, 0.6);
    let table = |direction, a| Spectrum {
        direction,
        points: vec![(0.0, a), (9.0, a)],
        damping: 0.05,
        residual_acceleration: 0.0,
        ..Spectrum::default()
    };
    let spectra = || vec![table([c, s, 0.0], sa), table([-s, c, 0.0], minor * sa)];
    let mast = mast();
    let displacement = MASS * sa * H * H * H / (3.0 * E * INERTIA);
    // Along X each spectrum gives the part of its direction.
    let (first, second) = (c * displacement, minor * s * displacement);
    let moment = MASS * sa * H;
    for (directions, expected) in [
        (Directions::Srss, math::hypot(first, second)),
        (Directions::Percentage(0.3), first + 0.3 * second),
        // The major spectrum can be along X whatever the axes of the input.
        (Directions::Cqc3, displacement),
    ] {
        let results = run(&mast, 2, spectra(), directions);
        assert_eq!(results.envelopes.len(), 3);
        close(results.envelopes[0].node(2).unwrap().ux(), first);
        let last = &results.envelopes[2];
        let ux = last.node(2).unwrap().ux();
        assert!((ux / expected - 1.0).abs() < 1e-9, "{directions:?}: {ux}");
        // At the base, the moment of the motion along the other axis when one is greatest.
        let base = &last.member(1).unwrap().stations[0];
        let [_, about_y, about_z] = base.concurrent.unwrap();
        close(about_y[1], base.forces[4]);
        close(about_z[2], base.forces[5]);
        let other = |peak: f64| match directions {
            Directions::Srss => (1.0 - minor * minor) * c * s * moment * moment / peak,
            // At the critical angle the other axis only has the minor spectrum, uncorrelated.
            Directions::Cqc3 => 0.0,
            // The first direction governs along X, and the second one pushes back along Y.
            Directions::Percentage(_) => moment * (s - 0.3 * minor * c),
        };
        // One of both bends about local y and the other about local z.
        let along_x = if (base.forces[4] / moment - expected / displacement).abs() < 1e-9 {
            about_y[2]
        } else {
            about_z[1]
        };
        close(along_x.abs(), other(moment * expected / displacement));
    }
}

#[test]
fn settlements_do_not_change_an_earthquake() {
    let table = || vec![along_x(vec![(0.0, 2.0), (9.0, 2.0)], 1.0)];
    let still = run(&shear_building(), 1, table(), Directions::Srss);
    let mut settled = shear_building();
    settled.settlement(0, Dof::Ux, 0.01);
    let settled = run(&settled, 1, table(), Directions::Srss);
    assert_eq!(still.envelopes, settled.envelopes);
}

#[test]
fn a_diaphragm_keeps_the_mass_of_every_node() {
    // Every free DOF has mass, so nothing is condensed before the modes.
    let mut s = Structure::space();
    s.material("m", &[("E", E), ("G", 8e9)]).section(
        "s",
        &[("A", 0.1), ("J", 2e-3), ("Iy", INERTIA), ("Iz", INERTIA)],
    );
    let mut total = 0.0;
    for (i, [x, y]) in [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0]].into_iter().enumerate() {
        let i = i as u32;
        s.node(1 + i, [x, y, 0.0]).node(11 + i, [x, y, H]);
        s.fixed(1 + i).member(1 + i, [1 + i, 11 + i], "s", "m");
        let part = f64::from(i);
        let mass = MASS * (1.0 + part);
        total += mass;
        s.mass(
            11 + i,
            [
                mass,
                mass,
                900.0 + 90.0 * part,
                1.0 + part,
                1.5 + 0.7 * part,
                1.0,
            ],
        );
    }
    s.diaphragm(11, &[12, 13]).story("P", 0.0, H);
    let modes = s.modal(3).unwrap().modes;
    let last = modes.last().unwrap();
    let fraction = last.participation[0].cumulative_mass_fraction.unwrap();
    assert!((fraction - 1.0).abs() < 1e-3, "{fraction}");
    let results = run(
        &s,
        3,
        vec![along_x(vec![(0.0, 2.0), (9.0, 2.0)], 2.0)],
        Directions::Srss,
    );
    let envelope = results.envelopes.last().unwrap();
    close(envelope.story("P").unwrap().bottom[0], envelope.base_shear);
    assert!(envelope.base_shear > 0.7 * 2.0 * total);
}

#[test]
fn incomplete_or_contradictory_options_are_rejected() {
    let mast = mast();
    let direction = |d: [f64; 3], residual: f64| {
        json!({"direction": d, "residual_acceleration": residual, "spectra": [{
            "pairs": [[0.0, 1.0], [9.0, 1.0]], "damping": 0.05, "interpolation": "linear",
            "units": "periodSecondsAccelerationMetersPerSecondSquared",
            "extrapolation": "error"}]})
    };
    let (x, y) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let options = |rule: &str, secondary: Option<f64>, directions: Vec<serde_json::Value>| {
        let mut options = json!({"mode_count": 2, "mass_kind": "lumped",
            "modal_combination": "cqc", "directional_combination": rule,
            "directional_factors": vec![1.0; directions.len()], "directions": directions});
        if let Some(value) = secondary {
            options["secondary_factor"] = json!(value);
        }
        json!({"method": "responseSpectrum", "options": options})
    };
    let both = || vec![direction(x, 0.0), direction(y, 0.0)];
    assert!(mast.run(options("percentage", Some(0.3), both())).is_ok());
    for bad in [
        options("percentage", None, both()),
        options("percentage", Some(1.5), both()),
        options("srss", Some(0.3), both()),
        options("cqc3", None, vec![direction(x, 0.0)]),
        options(
            "cqc3",
            None,
            vec![direction(x, 0.0), direction([1.0, 1.0, 0.0], 0.0)],
        ),
        options("srss", None, vec![direction(x, -1.0), direction(y, 0.0)]),
    ] {
        assert!(mast.run(bad.clone()).is_err(), "{bad}");
    }
}

fn combination(
    id: &str,
    static_loads: &[(&str, f64)],
    spectrum_factor: f64,
) -> SpectrumCombination {
    SpectrumCombination {
        id: id.into(),
        static_loads: static_loads
            .iter()
            .map(|(c, f)| ((*c).into(), *f))
            .collect(),
        spectrum_factor,
    }
}

/// The mast with a weight and a steady push along X, in kN and m.
#[test]
fn an_earthquake_in_both_senses_adds_to_the_static_loads() {
    let (weight, push, sa) = (400.0, 7.0, 2.0);
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.material("m", &[("E", E / 1e3), ("G", 8e6)]).section(
        "s",
        &[("A", 0.1), ("J", 2e-3), ("Iy", INERTIA), ("Iz", INERTIA)],
    );
    s.node(1, [0.0; 3]).node(2, [0.0, 0.0, H]).fixed(1);
    s.member(1, [1, 2], "s", "m");
    s.story("P", 0.0, H).group("wall", &[1], &[]);
    s.mass(2, [MASS / 1e3, MASS / 1e3, 0.0, 0.0, 0.0, 0.0]);
    s.node_load("D", 2, [0.0, 0.0, -weight, 0.0, 0.0, 0.0]);
    s.node_load("W", 2, [push, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let options = SpectrumOptions {
        modes: 2,
        spectra: vec![along_x(vec![(0.0, sa), (9.0, sa)], 0.0)],
        combinations: vec![
            combination("D+W+E", &[("D", 1.2), ("W", 0.5)], 1.5),
            combination("D-E", &[("D", 0.9)], 1.0),
        ],
        ..Default::default()
    };
    let results = s.response_spectrum(&options).unwrap();
    let shear = MASS / 1e3 * sa;
    for (id, axial, steady, quake) in [
        ("D+W+E", -1.2 * weight, 0.5 * push, 1.5 * shear),
        ("D-E", -0.9 * weight, 0.0, shear),
    ] {
        let found = results.seismic_combination(id).unwrap();
        for (case, base, sign) in [
            (&found.maximum, found.base_force.maximum, 1.0),
            (&found.minimum, found.base_force.minimum, -1.0),
        ] {
            let force = steady + sign * quake;
            close(base[0], force);
            close(base[2], axial);
            let stiffness = 3.0 * E / 1e3 * INERTIA / (H * H * H);
            close(case.node(2).unwrap().ux(), force / stiffness);
            let story = case.story("P").unwrap();
            close(story.drift_x.unwrap().max.value, force / stiffness / H);
            close(story.bottom[0], force);
            // The force above pushes toward +X, and turns about +Y at the base.
            for (cut, values) in [
                (story.concurrent.unwrap(), story.bottom),
                (
                    story.group("wall").unwrap().concurrent.unwrap(),
                    story.group("wall").unwrap().bottom,
                ),
            ] {
                close(values[4], force * H);
                for row in &cut.bottom {
                    close(row[0], axial);
                    close(row[1], 0.0);
                    // The earthquake has no axial force, so any of its moments goes with it.
                    assert!((row[2] / H - steady).abs() <= quake * (1.0 + 1e-9));
                }
                close(cut.bottom[2][2], force * H);
                cut.top.iter().for_each(|row| close(row[2], 0.0));
            }
        }
        // The local axis decides the sign of the steady moment, not that of the earthquake.
        let [most, least] = [&found.maximum, &found.minimum]
            .map(|case| case.member(1).unwrap().stations[0].clone());
        let axis = if most.forces[4] > most.forces[5] {
            1
        } else {
            2
        };
        let [high, low] = [&most, &least].map(|s| s.forces[3 + axis]);
        close((high + low).abs() / 2.0, steady * H);
        close((high - low) / 2.0, quake * H);
        for station in [most, least] {
            let row = station.concurrent.unwrap()[axis];
            close(row[0], axial);
            close(row[axis], station.forces[3 + axis]);
        }
    }
}

/// Values of a case, each with where it comes from.
fn values(case: &CaseResults) -> Vec<((u32, u64, usize), f64)> {
    let mut found = Vec::new();
    for n in &case.nodes {
        for (i, v) in n.displacements.iter().chain(&n.reactions).enumerate() {
            found.push(((n.id, u64::MAX, i), *v));
        }
    }
    for m in &case.members {
        for s in &m.stations {
            for (i, v) in s.forces.iter().enumerate() {
                found.push(((m.id, s.position.to_bits(), i), *v));
            }
        }
    }
    found
}

#[test]
fn every_combination_is_read_at_the_sections_of_all() {
    // A portal whose beam and column have span loads in different cases.
    let mut s = Structure::plane();
    s.material("m", &[("E", E)])
        .section("s", &[("A", 0.1), ("I", INERTIA)]);
    s.node(1, [0.0; 3]).node(2, [0.0, H, 0.0]);
    s.node(3, [5.0, H, 0.0]).node(4, [5.0, 0.0, 0.0]);
    s.fixed(1).fixed(4);
    for (id, ends) in [(1, [1, 2]), (2, [2, 3]), (3, [4, 3])] {
        s.member(id, ends, "s", "m");
    }
    s.mass(2, [MASS, MASS, 0.0, 0.0, 0.0, 0.0]);
    s.uniform_load("L", 2, [0.0, -9000.0, 0.0])
        .uniform_load("W", 1, [2500.0, 0.0, 0.0]);
    let combinations = vec![
        combination("L", &[("L", 1.4)], 0.8),
        combination("LW", &[("L", 1.0), ("W", -1.3)], 1.0),
    ];
    let options = SpectrumOptions {
        modes: 2,
        spectra: vec![along_x(vec![(0.0, 2.0), (9.0, 2.0)], 1.0)],
        combinations: combinations.clone(),
        ..Default::default()
    };
    let results = s.response_spectrum(&options).unwrap();
    for c in &combinations {
        let terms: Vec<_> = c
            .static_loads
            .iter()
            .map(|(n, f)| (n.as_str(), *f))
            .collect();
        s.combination(&c.id, &terms);
    }
    let statics = s.static_linear().unwrap();
    let quake = results.envelopes.last().unwrap();
    let quake = CaseResults {
        case: String::new(),
        nodes: quake.nodes.clone(),
        members: quake.members.clone(),
        shells: vec![],
        stories: vec![],
        struts: vec![],
        strips: vec![],
        ground: vec![],
        member_ground: vec![],
        raft: None,
    };
    let quake = values(&quake);
    for c in &combinations {
        let found = results.seismic_combination(&c.id).unwrap();
        let statics = statics.combination(&c.id).unwrap();
        // The section of the greatest static moment of the beam is one of them.
        let moment = |s: &&engine_api::Station| (s.forces[5] * 1e6) as i64;
        let turn = statics
            .member(2)
            .unwrap()
            .stations
            .iter()
            .max_by_key(moment);
        let turn = turn.unwrap().position;
        let beam = &found.maximum.member(2).unwrap().stations;
        assert!(beam.len() > 17 && beam.iter().any(|s| s.position == turn));
        let known = values(statics);
        for (case, sign) in [(&found.maximum, 1.0), (&found.minimum, -1.0)] {
            let all = values(case);
            assert_eq!(all.len(), quake.len());
            let mut shared = 0;
            for (at, expected) in &known {
                let find = |list: &[((u32, u64, usize), f64)]| {
                    let found = list.iter().find(|(other, _)| other == at);
                    found.map(|(_, value)| *value)
                };
                let (Some(value), Some(quake)) = (find(&all), find(&quake)) else {
                    continue;
                };
                shared += 1;
                let expected = expected + sign * c.spectrum_factor * quake;
                assert!((value - expected).abs() <= 1e-6, "{at:?}");
            }
            assert!(shared > 100, "{shared}");
        }
    }
}

#[test]
fn wrong_combinations_are_rejected_by_run_and_validate() {
    let mut s = mast();
    s.node_load("D", 2, [0.0, 0.0, -1.0, 0.0, 0.0, 0.0]);
    let mut settled = mast();
    settled.node_load("D", 2, [0.0, 0.0, -1.0, 0.0, 0.0, 0.0]);
    settled.settlement(1, Dof::Uz, -0.01);
    let one = |id: &str, loads: &[(&str, f64)], factor: f64| {
        let loads = loads.iter().map(|(c, f)| json!({"case": c, "factor": f}));
        json!({"id": id, "static_loads": loads.collect::<Vec<_>>(), "spectrum_factor": factor})
    };
    let good = || one("A", &[("D", 1.0)], 1.0);
    let codes = |s: &Structure, combinations: Vec<serde_json::Value>| {
        let document = s.document(json!({"method": "responseSpectrum", "options": {
            "mode_count": 2, "mass_kind": "lumped", "modal_combination": "cqc",
            "directional_combination": "srss", "directional_factors": [1.0],
            "directions": [{"direction": [1.0, 0.0, 0.0], "spectra": [{
                "pairs": [[0.0, 1.0], [9.0, 1.0]], "damping": 0.05,
                "units": "periodSecondsAccelerationMetersPerSecondSquared",
                "interpolation": "linear", "extrapolation": "error"}]}],
            "combinations": combinations}}));
        let document = document.to_string();
        let outcome = engine_api::run(&document, &engine_api::CancelToken::new(), |_| {});
        let found = engine_api::validate(&document).unwrap();
        let found = found.into_iter().filter(|d| d.severity == "error");
        (outcome.status, found.map(|d| d.code).collect::<Vec<_>>())
    };
    assert_eq!(codes(&s, vec![good()]), (Status::Ok, vec![]));
    // Without static loads, the settlement does not matter.
    assert_eq!(codes(&settled, vec![]), (Status::Ok, vec![]));
    for (s, combinations, code) in [
        (&s, vec![good(), good()], "API-E-INPUT"),
        (&s, vec![one("A", &[], 1.0)], "API-E-INPUT"),
        (&s, vec![one("A", &[("D", 1.0)], -1.0)], "API-E-INPUT"),
        (&s, vec![one("A", &[("X", 1.0)], 1.0)], "ENG-E-0003"),
        (
            &s,
            vec![one("A", &[("D", 1.0), ("D", 0.2)], 1.0)],
            "ENG-E-0010",
        ),
        (&settled, vec![good()], "API-E-INPUT"),
    ] {
        let found = codes(s, combinations);
        assert_eq!(found, (Status::Invalid, vec![code]));
    }
}

/// Each rule between modes gives what the input with its name gives.
#[test]
fn modes_combine_as_asked() {
    // Two storeys whose periods are not far apart.
    let mut s = Structure::plane();
    s.node(1, [0.0; 3])
        .node(2, [3.0, 0.0, 0.0])
        .node(3, [3.0, 1.0, 0.0]);
    s.material("m", &[("E", 2e11)]);
    s.section("s", &[("A", 0.1), ("I", 1e-5)]);
    s.member(1, [1, 2], "s", "m");
    s.member(2, [2, 3], "s", "m");
    s.support(1, &[Dof::Ux, Dof::Uy, Dof::Rz]);
    s.mass(3, [2e3, 2e3, 0.0, 0.0, 0.0, 0.0]);
    let solve = |modes: usize, modal: Modes| {
        let options = SpectrumOptions {
            modes,
            modal,
            spectra: vec![along_x(vec![(0.0, 2.0), (9.0, 2.0)], 0.0)],
            ..Default::default()
        };
        let results = s.response_spectrum(&options).unwrap();
        results.envelopes[0].node(3).unwrap().displacements[0]
    };
    let direction = json!({"direction": [1.0, 0.0, 0.0], "eccentricity": 0.0,
        "minimum_base_shear": 0.0, "residual_acceleration": 0.0, "spectra": [{
            "pairs": [[0.0, 2.0], [9.0, 2.0]], "damping": 0.05, "interpolation": "linear",
            "units": "periodSecondsAccelerationMetersPerSecondSquared",
            "extrapolation": "error"}]});
    let raw = |rule: &str| {
        let analysis = json!({"method": "responseSpectrum", "options": {"mode_count": 2,
            "mass_kind": "lumped", "modal_combination": rule, "directions": [direction],
            "directional_combination": "srss", "directional_factors": [1.0]}});
        let outcome = engine_api::run(
            &s.document(analysis).to_string(),
            &CancelToken::new(),
            |_| {},
        );
        let found: Value = serde_json::from_str(&outcome.document).unwrap();
        found["envelopes"][0]["nodes"][2]["displacements"][0]
            .as_f64()
            .unwrap()
    };
    let [cqc, srss] = [Modes::Cqc, Modes::Srss].map(|modal| solve(2, modal));
    assert_eq!((cqc, srss), (raw("cqc"), raw("srss")));
    assert!((cqc / srss - 1.0).abs() > 1e-6, "{cqc} {srss}");
    // One mode has nothing to combine.
    assert_eq!(solve(1, Modes::Cqc), solve(1, Modes::Srss));
}
