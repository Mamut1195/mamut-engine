//! SOURCE: own derivation, provenance/ENG-ANL-016.md. No published values or oracles.
//!
//! Buildings in the space with rigid floors: against linear analyses while elastic, against
//! the plane frame, and against the plastic mechanism by hand.
use engine_api::{
    DemandRule, Directions, Dof, FiberArea, FiberPatch, Hinge, HingePoint, LateralPattern,
    PushoverControl, PushoverDemand, PushoverOptions, Spectrum, SpectrumOptions, Structure,
    UnitSystem,
};
use engine_core::math;
use std::f64::consts::TAU;

type Checked = Result<(), Box<dyn std::error::Error>>;

const X: [f64; 3] = [1.0, 0.0, 0.0];
const HEIGHT: f64 = 3.0;

/// Values in kN and m. Bays of 6 m along X and 5 m along Y; the column at the origin is
/// stiffer, so every push along X twists the floors.
fn building(floors: u32, wall: bool) -> Structure {
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.material("m", &[("E", 30e6), ("G", 12e6)]);
    let section = |a, i| [("A", a), ("J", 2e-3), ("Iy", i), ("Iz", 1.5 * i)];
    s.section("stiff", &section(0.25, 6e-3));
    s.section("soft", &section(0.12, 1.2e-3));
    s.section("beam", &section(0.15, 3e-3));
    let corners = [[0.0, 0.0], [6.0, 0.0], [6.0, 5.0], [0.0, 5.0]];
    for floor in 0..=floors {
        let z = HEIGHT * f64::from(floor);
        for (i, [x, y]) in (1..).zip(corners) {
            s.node(10 * floor + i, [x, y, z]);
        }
        if floor == 0 {
            (1..=4).for_each(|i| {
                s.fixed(i);
            });
            continue;
        }
        for i in 1..=4 {
            let (below, here) = (10 * (floor - 1) + i, 10 * floor + i);
            let section = if i == 1 { "stiff" } else { "soft" };
            s.member(here, [below, here], section, "m");
            let next = 10 * floor + i % 4 + 1;
            s.member(100 + here, [here, next], "beam", "m");
        }
        let at = |i: u32| 10 * floor + i;
        s.diaphragm(at(3), &[1, 2, 4].map(at));
        for (i, mass) in [(1, 12.0), (2, 9.0), (3, 8.0), (4, 11.0)] {
            s.mass(at(i), [mass, mass, 0.0, 0.0, 0.0, 0.0]);
        }
        if wall {
            let [a, b] = [10 * (floor - 1), 10 * floor];
            s.shell(200 + floor, [a + 2, a + 3, b + 3, b + 2], 0.2, "m", None);
        }
        s.node_load("X", at(1), [f64::from(floor), 0.0, 0.0, 0.0, 0.0, 0.0]);
        s.node_load("Y", at(2), [0.0, 1.0, 0.0, 0.0, 0.0, 0.7]);
        s.node_load("G", at(1), [0.0, 0.0, -100.0, 0.0, 0.0, 0.0]);
        s.story(&format!("{floor}"), z - HEIGHT, z);
    }
    s.allow_experimental();
    s
}

fn options(lateral: LateralPattern, control: (u32, Dof), target: f64) -> PushoverOptions {
    PushoverOptions {
        gravity: vec![],
        lateral,
        eccentricity: 0.0,
        control: control.into(),
        targets: vec![target],
        step: target.abs() / 5.0,
        second_order: false,
        states: vec![],
        performance: None,
    }
}

fn spectrum() -> Vec<(f64, f64)> {
    vec![(0.0, 4.0), (0.1, 9.0), (0.5, 9.0), (3.0, 1.5)]
}

fn demand(rule: DemandRule) -> PushoverDemand {
    PushoverDemand {
        direction: X,
        spectrum: spectrum(),
        damping: 0.05,
        rule,
        secant: None,
        iterate: true,
        control_ratio: None,
    }
}

#[test]
fn an_elastic_building_with_walls_moves_as_in_a_static_analysis() -> Checked {
    let s = building(2, true);
    let linear = s.static_linear()?;
    let [x, y] = ["X", "Y"].map(|case| linear.case(case));
    let (x, y) = (x.ok_or("X")?, y.ok_or("Y")?);
    let lateral = LateralPattern::Cases(vec![("X".into(), 1.0), ("Y".into(), -0.3)]);
    for target in [0.02, -0.02] {
        let mut options = options(lateral.clone(), (23, Dof::Ux), target);
        options.states = vec![0.7 * target];
        let found = s.pushover(&options)?;
        let state = found.case("state1").ok_or("state")?;
        let curve = found.pushover().ok_or("curve")?;
        assert!((curve.unit_force[1] / -0.6 - 1.0).abs() < 1e-12);
        let step = curve.steps.iter().find(|p| p.displacement == 0.7 * target);
        let factor = step.ok_or("step")?.load_factor;
        let near = |value: f64, x: f64, y: f64, scale: f64| {
            let expected = factor * (x - 0.3 * y);
            assert!(
                (value - expected).abs() < 1e-8 * scale,
                "{value} {expected}"
            );
        };
        for node in &state.nodes {
            let (x, y) = (x.node(node.id), y.node(node.id));
            let (x, y) = (x.ok_or("x")?, y.ok_or("y")?);
            for i in 0..6 {
                near(
                    node.displacements[i],
                    x.displacements[i],
                    y.displacements[i],
                    0.02,
                );
                near(node.reactions[i], x.reactions[i], y.reactions[i], 1e4);
            }
        }
        let roof = state.node(23).ok_or("roof")?;
        assert!((roof.displacements[0] - 0.7 * target).abs() < 1e-14);
        assert_eq!(state.shells.len(), 2);
    }
    Ok(())
}

#[test]
fn elastic_modal_pushover_is_the_response_spectrum() -> Checked {
    let s = building(3, false);
    let exact = s.response_spectrum(&SpectrumOptions {
        modes: 9,
        spectra: vec![Spectrum {
            direction: X,
            points: spectrum(),
            damping: 0.05,
            ..Default::default()
        }],
        directions: Directions::Srss,
        ..Default::default()
    })?;
    let lateral = LateralPattern::EachMode {
        direction: X,
        modes: 9,
        damping: Some(0.05),
    };
    let mut options = options(lateral, (33, Dof::Ux), 0.2);
    options.gravity = vec![("G".into(), 1.0)];
    options.performance = Some(demand(DemandRule::N2 { corner_period: 0.5 }));
    let found = s.pushover(&options)?;
    let curve = found.pushover().ok_or("curve")?;
    assert!(curve.modes.len() > 5, "{}", curve.modes.len());
    let (own, exact) = (&found.envelopes[0], &exact.envelopes[0]);
    let near = |a: f64, b: f64, scale: f64| {
        assert!((a - b).abs() < 1e-5 * scale, "{a} {b}");
    };
    near(own.base_shear, exact.base_shear, exact.base_shear);
    for (a, b) in own.nodes.iter().zip(&exact.nodes) {
        for i in 0..6 {
            near(a.displacements[i], b.displacements[i], 0.05);
            near(a.reactions[i], b.reactions[i], exact.base_shear);
        }
    }
    for (a, b) in own.members.iter().zip(&exact.members) {
        for (a, b) in a.end_forces.iter().zip(&b.end_forces) {
            near(*a, *b, exact.base_shear);
        }
    }
    for (a, b) in own.stories.iter().zip(&exact.stories) {
        let (a, b) = (
            a.drift_x.as_ref().ok_or("a")?,
            b.drift_x.as_ref().ok_or("b")?,
        );
        near(a.max.value, b.max.value, b.max.value);
        near(a.min.value, b.min.value, b.max.value);
    }
    Ok(())
}

/// Hinges whose resistance does not depend on the axial force, kN·m about y and z.
fn hinged(s: &mut Structure, id: &str, about_y: f64, about_z: f64) {
    let point = |axial| HingePoint {
        axial,
        about_y: [about_y; 2],
        about_z: [about_z; 2],
    };
    s.hinge(
        id,
        &Hinge {
            capacity: vec![point(-1e4), point(1e4)],
            exponent: 2.0,
            curve_y: vec![[0.0, 1.0], [1.0, 1.0]],
            curve_z: vec![[0.0, 1.0], [1.0, 1.0]],
            repeated: 0.0,
        },
    );
}

#[test]
fn floor_on_hinged_columns_reaches_its_mechanism_and_twists_in_balance() -> Checked {
    // Each column resists 2M/h. Without eccentricity in its strength the floor translates.
    for strong in [90.0, 60.0] {
        let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
        s.material("m", &[("E", 200e6), ("G", 77e6)]);
        s.section("c", &[("A", 0.01), ("J", 1e-5), ("Iy", 1e-4), ("Iz", 1e-4)]);
        hinged(&mut s, "strong", strong, strong);
        hinged(&mut s, "weak", 60.0, 60.0);
        // The beams are so stiff that the columns do not turn at their top.
        s.section("b", &[("A", 1.0), ("J", 1.0), ("Iy", 1.0), ("Iz", 1.0)]);
        let corners = [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]];
        for (i, [x, y]) in (1..).zip(corners) {
            s.node(i, [x, y, 0.0]).fixed(i);
            s.node(10 + i, [x, y, HEIGHT]);
            let id = Some(if y == 0.0 { "strong" } else { "weak" });
            s.member(i, [i, 10 + i], "c", "m").hinges(id, id);
        }
        for i in 1..=4 {
            s.member(100 + i, [10 + i, 11 + i % 4], "b", "m");
        }
        s.diaphragm(11, &[12, 13, 14]);
        for node in [11, 14] {
            s.node_load("H", node, [0.5, 0.0, 0.0, 0.0, 0.0, 0.0]);
        }
        s.allow_experimental();
        for sense in [1.0, -1.0] {
            let found = s.pushover(&options("H".into(), (11, Dof::Ux), 0.15 * sense))?;
            let curve = found.pushover().ok_or("curve")?;
            assert_eq!(curve.stopped, None);
            let force = curve.steps.last().ok_or("last")?.lateral_force * sense;
            let end = found.case("final").ok_or("final")?;
            let translation = 4.0 * (strong + 60.0) / HEIGHT;
            if strong == 60.0 {
                assert!((force / translation - 1.0).abs() < 1e-6, "{force}");
            } else {
                // The upper bound of the pure translation, and the lower one of its weak side.
                assert!(
                    force < translation && force > 4.0 * 2.0 * 60.0 / HEIGHT,
                    "{force}"
                );
                let turn = end.node(11).ok_or("floor")?.displacements[5];
                assert!(turn * sense < -1e-3, "{turn}");
            }
            let (mut shear, mut torsion) = (0.0, 0.0);
            for (i, [x, y]) in (1..).zip(corners) {
                let r = end.node(i).ok_or("base")?.reactions;
                shear += r[0];
                torsion += x * r[1] - y * r[0] + r[5];
            }
            assert!((shear + force * sense).abs() < 1e-6 * force, "{shear}");
            // The push acts at y = 2: −y·F and the reactions cancel.
            assert!(
                (torsion - 2.0 * force * sense).abs() < 1e-5 * force,
                "{torsion}"
            );
        }
    }
    Ok(())
}

#[test]
fn two_equal_frames_under_a_floor_move_as_one_of_them_in_the_plane() -> Checked {
    let steel = |s: &mut Structure| {
        s.steel("m", &[("E", 200e9), ("fy", 250e6), ("b", 0.02)]);
        s.material("e", &[("E", 200e9), ("G", 77e9)]);
    };
    let beam = [("A", 1.0), ("Iz", 4e-5), ("Iy", 4e-5), ("J", 1e-6)];
    let mut plane = Structure::plane();
    steel(&mut plane);
    let patch = |z: f64| FiberPatch {
        material: "m".into(),
        y: [-0.1, 0.1],
        z: [-z, z],
        strips: 20,
    };
    plane.fiber_section("c", &[patch(0.05)], &[], None);
    plane.section("b", &[("A", 1.0), ("I", 4e-5)]);
    let mut space = Structure::space();
    steel(&mut space);
    space.spatial_fiber_section(
        "c",
        &[FiberArea::Rectangle {
            material: "m".into(),
            y: [-0.1, 0.1],
            z: [-0.05, 0.05],
            strips: [20, 4],
        }],
        &[],
        1e5,
        None,
    );
    space.section("b", &beam);
    plane.node(1, [0.0; 3]).fixed(1);
    plane.node(2, [5.0, 0.0, 0.0]).fixed(2);
    plane.node(3, [0.0, HEIGHT, 0.0]);
    plane.node(4, [5.0, HEIGHT, 0.0]);
    plane.fiber_member(1, [1, 3], "c");
    plane.fiber_member(2, [2, 4], "c");
    plane.member(3, [3, 4], "b", "e");
    plane.node_load("H", 3, [1e3, 0.0, 0.0, 0.0, 0.0, 0.0]);
    for (k, y) in [(0, 0.0), (10, 4.0)] {
        for (i, x, z) in [
            (1, 0.0, 0.0),
            (2, 5.0, 0.0),
            (3, 0.0, HEIGHT),
            (4, 5.0, HEIGHT),
        ] {
            space.node(k + i, [x, y, z]);
        }
        space.fixed(k + 1).fixed(k + 2);
        for i in [1, 2] {
            let member = space.fiber_member(k + i, [k + i, k + i + 2], "c");
            member.orientation([0.0, -1.0, 0.0]);
        }
        space.member(k + 3, [k + 3, k + 4], "b", "e");
        space.node_load("H", k + 3, [1e3, 0.0, 0.0, 0.0, 0.0, 0.0]);
    }
    space.diaphragm(3, &[4, 13, 14]);
    plane.allow_experimental();
    space.allow_experimental();
    let mut both = [vec![], vec![]];
    for ((s, control), curve) in [(&plane, 3), (&space, 3)].into_iter().zip(&mut both) {
        let mut options = options("H".into(), (control, Dof::Ux), 0.12);
        options.step = 0.006;
        options.targets.push(-0.03);
        let found = s.pushover(&options)?;
        let found = found.pushover().ok_or("curve")?;
        assert_eq!(found.stopped, None);
        curve.extend(found.steps.iter().map(|p| p.load_factor));
    }
    let greatest = both[0].iter().fold(0.0, |m: f64, v| m.max(v.abs()));
    for (a, b) in both[0].iter().zip(&both[1]) {
        assert!((a - b).abs() < 2e-3 * greatest, "{a} {b}");
    }
    Ok(())
}

#[test]
fn hinged_cantilever_reaches_its_displacement_by_n2() -> Checked {
    for (units, corner) in [(UnitSystem::KilonewtonMeter, 0.4), (UnitSystem::Si, 2.0)] {
        let k = if units == UnitSystem::Si { 1e3 } else { 1.0 };
        let mut s = Structure::space().with_units(units);
        s.material("m", &[("E", 200e6 * k), ("G", 77e6 * k)]);
        s.section("c", &[("A", 0.01), ("J", 1e-5), ("Iy", 1e-4), ("Iz", 1e-4)]);
        hinged(&mut s, "h", 90.0 * k, 90.0 * k);
        s.node(0, [0.0; 3]).fixed(0);
        s.node(1, [0.0, 0.0, HEIGHT]);
        s.member(1, [0, 1], "c", "m").hinges(Some("h"), None);
        let mass = 20.0 * k;
        s.mass(1, [mass, mass, 0.0, 0.0, 0.0, 0.0]);
        s.allow_experimental();
        // Elastic and perfectly plastic: Fy = M/h, k = 3EI/h³.
        let stiffness = 3.0 * 200e6 * 1e-4 / (HEIGHT * HEIGHT * HEIGHT);
        let strength = 90.0 / HEIGHT;
        let yielding = strength / stiffness;
        let period = TAU * math::sqrt(20.0 / stiffness);
        let mut demand = demand(DemandRule::N2 {
            corner_period: corner,
        });
        demand.direction = [-1.0, 0.0, 0.0];
        let mut options = options(LateralPattern::Uniform([-1.0, 0.0, 0.0]), (1, Dof::Ux), 0.3);
        options.targets = vec![-20.0 * yielding];
        options.step = yielding;
        options.performance = Some(demand);
        let found = s.pushover(&options)?;
        let point = found.pushover().and_then(|c| c.performance.clone());
        let point = point.ok_or("point")?;
        let acceleration = 9.0 + (period - 0.5) * (1.5 - 9.0) / 2.5;
        let ratio = 20.0 * acceleration / strength;
        let ductility = if period >= corner {
            ratio
        } else {
            1.0 + (ratio - 1.0) * corner / period
        };
        assert!(period > 0.5 && ratio > 1.5);
        assert!((point.period / period - 1.0).abs() < 1e-6);
        assert!((point.ductility / ductility - 1.0).abs() < 1e-5);
        assert!((point.force / (strength * k) - 1.0).abs() < 1e-6);
        let state = found.case("performance").and_then(|c| c.node(1));
        let moved = state.ok_or("state")?.displacements[0];
        assert!(
            (moved / (-ductility * yielding) - 1.0).abs() < 1e-5,
            "{moved}"
        );
    }
    Ok(())
}

#[test]
fn a_tower_with_yielding_beams_resists_what_its_mechanism_says() -> Checked {
    // Strong columns: every beam along X turns at both ends, and every column at its base, whose
    // moment is a line of its axial force. The axial forces add up to the weight, however the
    // push shares them, so the mechanism is known by hand.
    let (floors, weight, beam) = (4, 200.0, 70.0);
    let (at_rest, per_axial) = (150.0, 0.1);
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.material("m", &[("E", 30e6), ("G", 12e6)]);
    s.section("c", &[("A", 0.12), ("J", 2e-3), ("Iy", 3e-3), ("Iz", 3e-3)]);
    hinged(&mut s, "beam", beam, 1e6);
    let point = |axial: f64| HingePoint {
        axial,
        about_y: [at_rest - per_axial * axial; 2],
        about_z: [1e6; 2],
    };
    s.hinge(
        "base",
        &Hinge {
            capacity: vec![point(-1200.0), point(700.0)],
            exponent: 2.0,
            curve_y: vec![[0.0, 1.0]],
            curve_z: vec![[0.0, 1.0]],
            repeated: 0.0,
        },
    );
    let mut lever = 0.0;
    for floor in 0..=floors {
        let z = HEIGHT * f64::from(floor);
        let at = |i: u32| 10 * floor + i;
        for (i, [x, y]) in (1..).zip([[0.0, 0.0], [6.0, 0.0], [6.0, 5.0], [0.0, 5.0]]) {
            s.node(at(i), [x, y, z]);
        }
        if floor == 0 {
            (1..=4).for_each(|i| {
                s.fixed(i);
            });
            continue;
        }
        for i in 1..=4 {
            s.member(at(i), [at(i) - 10, at(i)], "c", "m")
                .hinges((floor == 1).then_some("base"), None);
            let own = (i % 2 == 1).then_some("beam");
            s.member(100 + at(i), [at(i), at(i % 4 + 1)], "c", "m")
                .hinges(own, own);
            s.node_load("G", at(i), [0.0, 0.0, -weight, 0.0, 0.0, 0.0]);
        }
        s.diaphragm(at(3), &[1, 2, 4].map(at));
        // Through the middle of the plan.
        s.node_load("X", at(1), [f64::from(floor), 0.0, 0.0, 0.0, 0.0, 0.0]);
        s.node_load("X", at(4), [f64::from(floor), 0.0, 0.0, 0.0, 0.0, 0.0]);
        lever += 2.0 * f64::from(floor) * z;
    }
    s.allow_experimental();
    let beams = 2.0 * f64::from(floors) * 2.0 * beam;
    let bases = 4.0 * at_rest + per_axial * 4.0 * f64::from(floors) * weight;
    for target in [0.4, -0.4] {
        let mut options = options("X".into(), (43, Dof::Ux), target);
        options.gravity = vec![("G".into(), 1.0)];
        options.step = 0.02;
        let found = s.pushover(&options)?;
        let curve = found.pushover().ok_or("curve")?;
        assert_eq!(curve.stopped, None);
        let last = curve.steps.last().ok_or("step")?;
        let expected = (beams + bases) / lever * target.signum();
        assert!(
            (last.load_factor / expected - 1.0).abs() < 1e-7,
            "{} {expected}",
            last.load_factor
        );
        // The axial force moves the hinges and still each step takes few iterations.
        let document: serde_json::Value = serde_json::from_str(found.to_json())?;
        let steps = document["pushover"]["steps"].as_array().ok_or("steps")?;
        let most = steps.iter().filter_map(|step| step["iterations"].as_u64());
        assert!(most.max() <= Some(8));
    }
    Ok(())
}

#[test]
fn the_control_may_follow_any_angle_in_plan() -> Checked {
    // Elastic: the static analysis gives the factor that moves a corner along the angle, also
    // in a node that follows the floor.
    let s = building(2, false);
    let linear = s.static_linear()?;
    let lateral = LateralPattern::Cases(vec![("X".into(), 1.0), ("Y".into(), 0.6)]);
    for (node, angle) in [(23, 0.5), (21, 2.2), (22, -std::f64::consts::FRAC_PI_2)] {
        let (c, s_) = (math::cos(angle), math::sin(angle));
        let along = |case: &str| {
            let u = linear.case(case).and_then(|r| r.node(node));
            u.map(|n| c * n.displacements[0] + s_ * n.displacements[1])
        };
        let unit = along("X").ok_or("X")? + 0.6 * along("Y").ok_or("Y")?;
        let mut options = options(lateral.clone(), (node, Dof::Ux), 0.02);
        options.control = PushoverControl::Angle(node, angle);
        let found = s.pushover(&options)?;
        let curve = found.pushover().ok_or("curve")?;
        let last = curve.steps.last().ok_or("last")?;
        assert_eq!(curve.steps.len(), 6);
        assert!((last.displacement - 0.02).abs() < 1e-15);
        assert!((last.load_factor * unit / 0.02 - 1.0).abs() < 1e-9);
        // 3 along X and 2 along Y, the last one with 0.6.
        let shear = last.load_factor * (3.0 * c + 0.6 * 2.0 * s_);
        assert!((last.lateral_force - shear).abs() < 1e-9 * shear.abs());
        let moved = found.case("final").and_then(|r| r.node(node));
        let u = moved.ok_or("node")?.displacements;
        assert!((c * u[0] + s_ * u[1] - 0.02).abs() < 1e-14);
    }
    let mut both = options(lateral, (23, Dof::Rz), 0.01);
    both.control = PushoverControl::Angle(99, 0.0);
    assert!(s.pushover(&both).is_err());
    Ok(())
}

#[test]
fn a_mechanism_goes_on_along_an_angle() -> Checked {
    // Two springs without hardening: the one along X stops at 20 kN, and with it the pattern,
    // so the rest of the way is all along X, where nothing resists more.
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.node(1, [0.0; 3]);
    s.limited_spring(1, &[1], Dof::Ux, 1000.0, [Some(20.0), None]);
    s.limited_spring(2, &[1], Dof::Uy, 1000.0, [Some(30.0); 2]);
    s.node_load("P", 1, [1.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
    s.support(1, &[Dof::Uz]);
    s.allow_experimental();
    let angle = std::f64::consts::FRAC_PI_4;
    let mut options = options("P".into(), (1, Dof::Ux), 0.1);
    options.control = PushoverControl::Angle(1, angle);
    let found = s.pushover(&options)?;
    let curve = found.pushover().ok_or("curve")?;
    assert_eq!(curve.stopped, None);
    let last = curve.steps.last().ok_or("last")?;
    assert!(
        (last.load_factor - 20.0).abs() < 1e-6,
        "{}",
        last.load_factor
    );
    let end = found.case("final").and_then(|r| r.node(1)).ok_or("end")?;
    assert!((end.displacements[1] - 0.02).abs() < 1e-8);
    assert!((end.displacements[0] - (0.1 / math::cos(angle) - 0.02)).abs() < 1e-8);
    Ok(())
}

#[test]
fn an_eccentric_pattern_adds_the_moment_of_each_floor() -> Checked {
    // The mass of each floor is 40 t, so in the uniform pattern each node has its mass over 80.
    // Across X the floors are 5 m wide, and across Y, 6 m.
    for (direction, width) in [([1.0, 0.0, 0.0], 5.0), ([0.0, 2.0, 0.0], 6.0)] {
        for share in [0.05, -0.3] {
            let mut s = building(2, false);
            let d = direction.map(|v: f64| if v == 0.0 { 0.0 } else { 1.0 });
            for floor in [10, 20] {
                for (i, mass) in [(1, 12.0), (2, 9.0), (3, 8.0), (4, 11.0)] {
                    let force = mass / 80.0;
                    s.node_load(
                        "E",
                        floor + i,
                        [d[0] * force, d[1] * force, 0.0, 0.0, 0.0, 0.0],
                    );
                }
                let turn = 0.5 * share * width;
                s.node_load("E", floor + 1, [0.0, 0.0, 0.0, 0.0, 0.0, turn]);
            }
            let linear = s.static_linear()?;
            let dof = if d[0] == 1.0 { Dof::Ux } else { Dof::Uy };
            let mut options = options(LateralPattern::Uniform(direction), (23, dof), 0.02);
            options.eccentricity = share;
            let found = s.pushover(&options)?;
            let end = found.case("final").ok_or("final")?;
            let static_ = linear.case("E").ok_or("E")?;
            let axis = dof.index();
            let factor = 0.02 / static_.node(23).ok_or("23")?.displacements[axis];
            for node in &static_.nodes {
                let moved = end.node(node.id).ok_or("node")?;
                for (a, b) in moved.displacements.iter().zip(node.displacements) {
                    assert!((a - factor * b).abs() < 1e-9, "{a} {}", factor * b);
                }
            }
        }
    }
    // Cases have their own moments.
    let mut wrong = options("X".into(), (23, Dof::Ux), 0.02);
    wrong.eccentricity = 0.05;
    assert!(building(2, false).pushover(&wrong).is_err());
    Ok(())
}
