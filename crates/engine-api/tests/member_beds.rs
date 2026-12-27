//! Ground along Winkler members through `Structure`, against the equilibrium of the whole beam.
//! See `provenance/ENG-GEO-020.md`.
use engine_api::*;
use engine_core::units::UnitSystem;
use engine_core::Dof;
use serde_json::json;
use std::f64::consts::PI;

const KY: f64 = 6e6;
const KZ: f64 = 30e6;
const WIDTH: f64 = 1.2;
/// Along the beam from its first node, m.
const PLACES: [f64; 3] = [0.0, 2.5, 6.0];
const LOADS: [[f64; 3]; 3] = [[4e3, -3e3, -300e3], [0.0, 5e3, -500e3], [2e3, 0.0, -150e3]];

#[track_caller]
fn near(actual: f64, expected: f64, error: f64) {
    assert!(
        (actual - expected).abs() <= error,
        "{actual} is not {expected}"
    );
}

fn place(node: usize) -> [f64; 3] {
    [1.0 + 0.8 * PLACES[node], 2.0 + 0.6 * PLACES[node], 0.0]
}

/// A beam that is not along an axis, in two members, the second on a rigid arm. Only the ground
/// holds it up.
fn beam(units: UnitSystem) -> Structure {
    let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
    let mut s = Structure::space().with_units(units);
    s.material("c", &[("E", 30e9 * kilo), ("G", 12.5e9 * kilo)]);
    let section = [("A", 0.6), ("Iy", 0.0125), ("Iz", 0.072), ("J", 0.03)];
    s.section("s", &section);
    for (i, force) in (0..3).zip(LOADS) {
        s.node(i as u32 + 1, place(i));
        let [x, y, z] = force.map(|v| v * kilo);
        s.node_load("P", i as u32 + 1, [x, y, z, 0.0, 0.0, 0.0]);
    }
    s.support(1, &[Dof::Ux, Dof::Uy, Dof::Rx, Dof::Rz]);
    let ground = [KY * kilo, KZ * kilo];
    s.member(1, [1, 2], "s", "c").winkler(&ground);
    let arms = [[0.24, 0.18, -0.1], [0.0, 0.0, -0.1]];
    s.member(2, [2, 3], "s", "c")
        .winkler(&ground)
        .offsets(arms[0], arms[1]);
    s.member_bed(
        "B",
        &MemberBed {
            members: vec![1, 2],
            width: Some(WIDTH),
            ..MemberBed::default()
        },
    );
    s.allow_experimental();
    s
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[test]
fn the_ground_balances_the_beam() {
    for units in [UnitSystem::Si, UnitSystem::KilonewtonMeter] {
        let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
        let mut s = beam(units);
        s.combination("U", &[("P", 1.5)]);
        let results = s.static_linear().unwrap();
        let case = results.case("P").unwrap();
        let ground = case.member_ground("B").unwrap();
        let mut force = ground.force;
        let mut moment = ground.moment;
        for (node, load) in LOADS.iter().enumerate() {
            let reactions = case.node(node as u32 + 1).unwrap().reactions;
            let push = [0, 1, 2].map(|i| load[i] * kilo + reactions[i]);
            let at = place(node);
            let turn = cross([0, 1, 2].map(|i| at[i] - ground.about[i]), push);
            for i in 0..3 {
                force[i] += push[i];
                moment[i] += turn[i] + reactions[3 + i];
            }
        }
        for i in 0..3 {
            near(force[i], 0.0, 1e-3 * kilo);
            near(moment[i], 0.0, 1e-3 * kilo);
        }
        near(ground.force[2], 950e3 * kilo, 1e-3 * kilo);
        // The load of the stations is a cubic, which Simpson integrates exactly.
        let sum = |member: usize, length: f64, axis: usize| {
            let stations = &ground.members[member].stations;
            assert_eq!(stations.len(), 5);
            let weights = [1.0, 4.0, 2.0, 4.0, 1.0];
            let each = stations
                .iter()
                .zip(weights)
                .map(|(s, w)| w * s.load[axis] * length / 12.0);
            each.sum::<f64>()
        };
        near(
            sum(0, 2.5, 1) + sum(1, 3.2, 1),
            ground.force[2],
            1e-3 * kilo,
        );
        // Where a node has no arm, the pressure is the modulus by its settlement.
        let uz = case.node(1).unwrap().uz();
        let first = ground.members[0].stations[0];
        near(
            first.pressure.unwrap(),
            -KZ * kilo * uz / WIDTH,
            1e-6 * kilo,
        );
        near(first.load[1], first.pressure.unwrap() * WIDTH, 1e-6 * kilo);
        let all = || ground.members.iter().flat_map(|m| &m.stations);
        let most = all().map(|s| s.pressure.unwrap()).fold(f64::MIN, f64::max);
        assert_eq!(ground.max.unwrap().pressure, most);
        let both = results.combination("U").unwrap();
        let both = both.member_ground("B").unwrap();
        near(both.moment[0], 1.5 * ground.moment[0], 1e-3 * kilo);
    }
}

#[test]
fn a_spectrum_and_inner_parts_keep_the_balance() {
    let mut s = beam(UnitSystem::Si);
    for node in 1..4 {
        s.mass(node, [2e4, 2e4, 3e4, 0.0, 0.0, 0.0]);
    }
    let options = SpectrumOptions {
        modes: 5,
        spectra: vec![Spectrum {
            direction: [0.0, 0.0, 1.0],
            points: vec![(0.0, 2.0), (9.0, 2.0)],
            damping: 0.05,
            residual_acceleration: 0.0,
            minimum_base_shear: 0.0,
            eccentricity: 0.0,
            torsion_amplification: None,
        }],
        combinations: vec![SpectrumCombination {
            id: "E".into(),
            static_loads: vec![("P".into(), 1.0)],
            spectrum_factor: 0.5,
        }],
        ..SpectrumOptions::default()
    };
    let results = s.response_spectrum(&options).unwrap();
    // Nothing else is under it, so its force is that of the base.
    let shaken = &results.envelopes[0];
    let ground = shaken.member_ground("B").unwrap();
    assert!(ground.force[2] > 1e4);
    near(
        ground.force[2],
        shaken.base_force[2],
        1e-6 * ground.force[2],
    );
    let both = &results.seismic_combinations[0];
    let [high, low] = [&both.maximum, &both.minimum].map(|c| c.member_ground("B").unwrap());
    let half = 0.5 * ground.force[2];
    near(high.force[2], 950e3 + half, 1.0);
    near(low.force[2], 950e3 - half, 1.0);
    let at = |g: &MemberGround| g.members[1].stations[2];
    let middle = at(ground);
    near(
        at(high).load[1] - at(low).load[1],
        middle.load[1],
        1e-6 * middle.load[1],
    );
    assert!(at(low).pressure.unwrap() < at(high).pressure.unwrap());

    // P-Delta divides each member in two, and the ground follows the nodes inside.
    let mut s = beam(UnitSystem::Si);
    s.combination("U", &[("P", 1.0)]);
    let results = s.p_delta_combinations().unwrap();
    let ground = results
        .combination("U")
        .unwrap()
        .member_ground("B")
        .unwrap();
    near(ground.force[2], 950e3, 1.0);
}

/// A member that arrives where the beam has already settled does not press until then.
#[test]
fn the_ground_of_a_new_member_starts_with_it() {
    let mut s = beam(UnitSystem::Si);
    s.node(4, [1.0 + 0.8 * 9.0, 2.0 + 0.6 * 9.0, 0.0]);
    s.member(3, [3, 4], "s", "c").winkler(&[KY, KZ]);
    s.node_load("Q", 4, [0.0, 0.0, -200e3, 0.0, 0.0, 0.0]);
    s.member_bed(
        "new",
        &MemberBed {
            members: vec![3],
            stations: Some(3),
            ..MemberBed::default()
        },
    );
    let acts = |case: &str| StageLoad {
        case: case.into(),
        factor: 1.0,
        only_new: false,
    };
    let stage = |id: &str, add: Vec<u32>, case: &str| ConstructionStage {
        id: id.into(),
        add,
        loads: vec![acts(case)],
        ..Default::default()
    };
    let options = StagedOptions {
        stages: vec![stage("one", vec![1, 2], "P"), stage("two", vec![3], "Q")],
        ..Default::default()
    };
    let results = s.staged_construction(&options).unwrap();
    let force = |stage: &str, bed: &str| {
        let case = results.case(stage).unwrap();
        case.member_ground(bed).unwrap().force[2]
    };
    near(force("one", "B"), 950e3, 1.0);
    assert_eq!(force("one", "new"), 0.0);
    near(force("two", "B") + force("two", "new"), 1150e3, 1.0);
    let new = results.case("two").unwrap().member_ground("new").unwrap();
    assert!(new.max.is_none() && new.members[0].stations[0].pressure.is_none());
}

/// A long beam without weight under a load comes off the ground at `π/(2λ)` on each side, where the
/// deflection and what it carries are zero at once: a beam of that length with free ends.
#[test]
fn a_long_beam_comes_off_where_theory_says() {
    use engine_core::math;
    let (load, inertia, modulus) = (400e3, 0.0125, 30e9);
    let lambda = math::sqrt(math::sqrt(KZ / (4.0 * modulus * inertia)));
    let (half, parts) = (6.0, 12u32);
    let step = 2.0 * half / f64::from(2 * parts);
    let shape = (math::cosh(PI) + 1.0) / math::sinh(PI);
    for flat in [false, true] {
        let mut s = if flat {
            Structure::plane()
        } else {
            Structure::space()
        };
        let mut members = vec![];
        if flat {
            s.material("c", &[("E", modulus)]);
            s.section("s", &[("A", 0.6), ("I", inertia)]);
        } else {
            s.material("c", &[("E", modulus), ("G", 12.5e9)]);
            s.section(
                "s",
                &[("A", 0.6), ("Iy", inertia), ("Iz", 0.072), ("J", 0.03)],
            );
        }
        for i in 0..=2 * parts {
            s.node(i + 1, [step * f64::from(i), 0.0, 0.0]);
            if i > 0 {
                let ground: &[f64] = if flat { &[KZ] } else { &[KY, KZ] };
                s.member(i, [i, i + 1], "s", "c").winkler(ground);
                members.push(i);
            }
        }
        let middle = parts + 1;
        if flat {
            s.support(1, &[Dof::Ux]);
            s.node_load("P", middle, [0.0, -load, 0.0, 0.0, 0.0, 0.0]);
        } else {
            s.support(1, &[Dof::Ux, Dof::Uy, Dof::Rx, Dof::Rz]);
            s.node_load("P", middle, [0.0, 0.0, -load, 0.0, 0.0, 0.0]);
        }
        let bed = MemberBed {
            members,
            width: Some(WIDTH),
            compression_only: true,
            ..MemberBed::default()
        };
        s.member_bed("B", &bed);
        s.allow_experimental();
        let results = s.static_nonlinear("P", &[0.5, 1.0], load).unwrap();
        let case = results.case("P").unwrap();
        let ground = case.member_ground("B").unwrap();
        let up = if flat { 1 } else { 2 };
        near(ground.force[up], load, 1.0);
        near(ground.moment[0], 0.0, 1.0);
        near(ground.moment[3 - up], 0.0, 1.0);
        let contact = PI / (2.0 * lambda) / half;
        near(ground.contact.unwrap(), contact, 1e-3 * contact);
        let settled = load * lambda / (2.0 * KZ) * shape;
        let node = case.node(middle).unwrap().displacements;
        near(-node[up], settled, 1e-4 * settled);
        near(
            ground.max.unwrap().pressure,
            KZ * settled / WIDTH,
            1e-4 * KZ * settled / WIDTH,
        );
        assert_eq!(ground.min.unwrap().pressure, 0.0);
        let bent = load / (4.0 * lambda) * shape;
        let stations = &case.member(parts).unwrap().stations;
        let row = if flat { 5 } else { 4 };
        near(
            stations.last().unwrap().forces[row].abs(),
            bent,
            1e-3 * bent,
        );
        // Beyond the contact nothing bends it.
        near(case.member(2).unwrap().stations[0].forces[row], 0.0, 1.0);
    }
}

/// One stiff member whose load is out of the middle third: the triangle of a rigid footing.
#[test]
fn a_stiff_beam_presses_with_a_triangle() {
    let (length, off, load) = (4.0, 1.2, 300e3);
    let mut s = Structure::plane();
    s.material("c", &[("E", 1e13)]);
    s.section("s", &[("A", 1.0), ("I", 1.0)]);
    s.node(1, [0.0, 0.0, 0.0]).node(2, [length, 0.0, 0.0]);
    s.support(1, &[Dof::Ux]);
    s.member(1, [1, 2], "s", "c").winkler(&[KZ]);
    let forces = |s: &mut Structure, case: &str, moment: f64| {
        s.node_load(case, 1, [0.0, -load / 2.0, 0.0, 0.0, 0.0, 0.0]);
        s.node_load(case, 2, [0.0, -load / 2.0, 0.0, 0.0, 0.0, -moment]);
    };
    forces(&mut s, "P", load * off);
    forces(&mut s, "still", load * 0.5);
    let mut bed = MemberBed {
        members: vec![1],
        width: Some(1.0),
        ..MemberBed::default()
    };
    s.allow_experimental();
    let mut both = s.clone();
    both.member_bed("B", &bed);
    bed.compression_only = true;
    s.member_bed("B", &bed);
    let results = s.static_nonlinear("P", &[1.0], load).unwrap();
    let ground = results.case("P").unwrap().member_ground("B").unwrap();
    let touching = 3.0 * (length / 2.0 - off);
    near(ground.contact.unwrap(), touching / length, 1e-5);
    let most = ground.max.unwrap();
    near(most.pressure, 2.0 * load / touching, 5.0);
    assert_eq!(most.position, 1.0);
    near(ground.force[1], load, 1e-2);
    near(ground.moment[2], load * off, 1e-2);
    // With the whole beam on the ground, both are the same.
    let results = s.static_nonlinear("still", &[1.0], load).unwrap();
    let held = both.static_nonlinear("still", &[1.0], load).unwrap();
    let [own, linear] =
        [&results, &held].map(|r| r.case("still").unwrap().member_ground("B").unwrap());
    assert_eq!(own.contact, Some(1.0));
    assert_eq!((own.force, own.moment), (linear.force, linear.moment));

    let fault = s.static_linear().unwrap_err().to_string();
    assert!(fault.contains("nonlinearStatic"), "{fault}");
    bed.compression_only = false;
    s.member_bed("other", &bed);
    let fault = s.static_nonlinear("P", &[1.0], load).unwrap_err();
    assert!(fault.to_string().contains("give it here too"), "{fault}");
}

#[test]
fn ground_that_would_pull_and_wrong_beds_say_so() {
    let mut s = beam(UnitSystem::Si);
    s.node_load("lift", 3, [0.0, 0.0, 400e3, 0.0, 0.0, 0.0]);
    let results = s.static_linear().unwrap();
    let text = results.warnings().collect::<Vec<_>>().join(" ");
    assert!(text.contains("member_beds B would have to pull"), "{text}");

    let bed = |change: serde_json::Value| {
        let mut document = beam(UnitSystem::Si).document(json!({"method": "linearStatic"}));
        for (key, value) in change.as_object().unwrap() {
            document["model"]["member_beds"][0][key] = value.clone();
        }
        run(&document.to_string(), &CancelToken::new(), |_| {}).document
    };
    for (change, text) in [
        (json!({"members": [1, 9]}), "member 9 is missing"),
        (json!({"members": [1, 1]}), "is there twice"),
        (json!({"toward": [0.8, 0.6, 0.0]}), "does not point"),
        (json!({"stations": 1}), "between 2 and 101"),
        (json!({"width": 0.0}), "must be positive"),
    ] {
        let found = bed(change);
        assert!(
            found.contains(text) && found.contains("member_beds B"),
            "{found}"
        );
    }
}

/// Newton's method has the same ground, and in time each value keeps its own extreme.
#[test]
fn nonlinear_and_in_time() {
    let linear = beam(UnitSystem::Si).static_linear().unwrap();
    let linear = linear
        .case("P")
        .unwrap()
        .member_ground("B")
        .unwrap()
        .clone();
    let newton = beam(UnitSystem::Si)
        .static_nonlinear("P", &[1.0], 1e6)
        .unwrap();
    let newton = newton.cases.last().unwrap().member_ground("B").unwrap();
    near(newton.force[2], linear.force[2], 1.0);
    near(newton.moment[0], linear.moment[0], 1.0);

    let mut s = beam(UnitSystem::Si);
    for node in 1..4 {
        s.mass(node, [2e4, 2e4, 3e4, 0.0, 0.0, 0.0]);
    }
    let motion = |direction, accelerations: &[f64]| GroundMotion {
        direction,
        accelerations: accelerations.to_vec(),
    };
    let results = s
        .time_history(&TimeHistoryOptions {
            motions: vec![
                motion([0.0, 0.0, 1.0], &[0.0, 2.0, -3.0, 1.0, 0.0, 0.0]),
                motion([0.6, -0.8, 0.0], &[0.0, -1.0, 0.5, 2.0, -2.0, 0.0]),
            ],
            time_step: 0.01,
            direct: Some(DirectIntegration::default()),
            nonlinear: Some(NonlinearHistory::default()),
            nodes: vec![2],
            ..TimeHistoryOptions::default()
        })
        .unwrap();
    let side = |name: &str| results.case(name).unwrap().member_ground("B").unwrap();
    let (high, low) = (side("maximum"), side("minimum"));
    let end = |g: &MemberGround| g.members[1].stations[4].load[0];
    assert!(end(high) > 1.0 && end(low) < -1.0);
    // Where the first member meets the second node, the ground pushes most when it is lowest.
    let deflection = |name: &str| results.case(name).unwrap().node(2).unwrap().displacements[2];
    let load = |g: &MemberGround| g.members[0].stations[4].load[1];
    near(load(high), -KZ * deflection("minimum"), 1e-3);
    near(load(low), -KZ * deflection("maximum"), 1e-3);
    assert!(load(high) > 1.0);
    for (high, low) in high.members.iter().zip(&low.members) {
        assert_eq!((high.stations.len(), low.stations.len()), (5, 5));
        for (high, low) in high.stations.iter().zip(&low.stations) {
            // The history starts at rest.
            assert!(high.load.iter().all(|v| *v >= 0.0) && low.load.iter().all(|v| *v <= 0.0));
            near(high.load[1], high.pressure.unwrap() * WIDTH, 1e-6);
            near(low.load[1], low.pressure.unwrap() * WIDTH, 1e-6);
        }
    }
}
