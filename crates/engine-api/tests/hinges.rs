//! SOURCE: own derivation, provenance/ENG-ELM-017.md. No published values or oracles.
//!
//! Column fixed at its base by a plastic hinge, with an axial load P and a force H at its tip.
//! Once the hinge turns, `H·L + P·Δ` in each plane is on the interaction surface of P.
use engine_api::{
    Dimension, Dof, Hinge, HingePoint, PushoverOptions, Results, Structure, UnitSystem,
};
use engine_core::math;
use serde_json::json;

type Checked = Result<(), Box<dyn std::error::Error>>;

const HEIGHT: f64 = 3.0;
/// kN.
const AXIAL: f64 = 300.0;

/// Values in kN and m; the hinge loses half its capacity between 0.01 and 0.04 rad.
fn hinge() -> Hinge {
    let point = |axial, scale: f64| HingePoint {
        axial,
        about_y: [80.0 * scale, 60.0 * scale],
        about_z: [150.0 * scale, 120.0 * scale],
    };
    Hinge {
        capacity: vec![point(-1000.0, 0.2), point(0.0, 1.0)],
        exponent: 2.0,
        curve_y: vec![[0.0, 1.0], [0.01, 1.0], [0.04, 0.5]],
        curve_z: vec![[0.0, 1.0], [0.01, 1.0], [0.04, 0.5]],
        repeated: 0.0,
    }
}

fn column(units: UnitSystem, push: [f64; 2]) -> Structure {
    let from = UnitSystem::KilonewtonMeter;
    let to = |v: f64, d| units.unit(d).from_si(from.unit(d).to_si(v));
    let mut s = Structure::space().with_units(units);
    s.material(
        "m",
        &[
            ("E", to(200e6, Dimension::STRESS)),
            ("G", to(77e6, Dimension::STRESS)),
        ],
    );
    s.section(
        "s",
        &[
            ("A", to(0.01, Dimension::AREA)),
            ("J", to(1e-4, Dimension::INERTIA)),
            ("Iy", to(4e-4, Dimension::INERTIA)),
            ("Iz", to(8e-4, Dimension::INERTIA)),
        ],
    );
    let mut h = hinge();
    for p in &mut h.capacity {
        p.axial = to(p.axial, Dimension::FORCE);
        p.about_y = p.about_y.map(|v| to(v, Dimension::MOMENT));
        p.about_z = p.about_z.map(|v| to(v, Dimension::MOMENT));
    }
    s.hinge("h", &h);
    s.node(0, [0.0; 3]).fixed(0);
    s.node(1, [0.0, 0.0, to(HEIGHT, Dimension::LENGTH)]);
    s.member(1, [0, 1], "s", "m").hinges(Some("h"), None);
    let force = |v| to(v, Dimension::FORCE);
    s.node_load("P", 1, [0.0, 0.0, force(-AXIAL), 0.0, 0.0, 0.0]);
    s.node_load("H", 1, [force(push[0]), force(push[1]), 0.0, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    s
}

fn push(
    units: UnitSystem,
    force: [f64; 2],
    dof: Dof,
    target: f64,
) -> Result<Results, Box<dyn std::error::Error>> {
    let length = |v: f64| units.unit(Dimension::LENGTH).from_si(v);
    Ok(column(units, force).pushover(&PushoverOptions {
        gravity: vec![("P".into(), 1.0)],
        lateral: "H".into(),
        control: (1, dof),
        targets: vec![length(target)],
        step: length(0.005),
        second_order: true,
        states: vec![],
        performance: None,
    })?)
}

#[test]
fn hinge_with_axial_force_balances_both_moments_in_each_sense() -> Checked {
    // The four senses of a skew force, in two unit systems.
    for (units, sx, sy) in [
        (UnitSystem::KilonewtonMeter, 1.0, 1.0),
        (UnitSystem::KilonewtonMeter, -1.0, 1.0),
        (UnitSystem::NewtonMillimeter, 1.0, -1.0),
        (UnitSystem::KilonewtonMeter, -1.0, -1.0),
    ] {
        let si = |v: f64, d| units.unit(d).to_si(v);
        let results = push(units, [0.8 * sx, 0.6 * sy], Dof::Ux, 0.09 * sx)?;
        let curve = results.pushover().ok_or("curve")?;
        assert_eq!(curve.stopped, None);
        let last = results.case("final").ok_or("final")?;
        let top = last.node(1).ok_or("top")?.displacements;
        let sway = [0, 1].map(|i| si(top[i], Dimension::LENGTH));
        let force = curve.steps.last().ok_or("steps")?.load_factor;
        // Local x is up, y is −Y, and z is +X, so a force along +X gives a negative My, and
        // one along +Y, a negative Mz.
        let push = [0.8 * sx, 0.6 * sy];
        let expected = [0, 1].map(|i| -(force * push[i] * HEIGHT + AXIAL * sway[i]));
        let hinges = &last.member(1).ok_or("member")?.hinges;
        let [state] = hinges.as_slice() else {
            return Err("one hinge".into());
        };
        let moment = state.moment.map(|m| si(m, Dimension::MOMENT) / 1e3);
        for (a, b) in moment.iter().zip(&expected) {
            assert!((a - b).abs() < 1e-3 * b.abs(), "{moment:?} {expected:?}");
        }
        // By hand: with 300 kN of compression the capacity is 1 − 0.8 · 0.3 of that without it.
        let turned = math::hypot(state.plastic_rotation[0], state.plastic_rotation[1]);
        assert!((0.02..0.04).contains(&turned), "{turned}");
        let part = (1.0 - 0.8 * 0.3) * (1.0 - 0.5 * (turned - 0.01) / 0.03);
        let pick = |m: f64, sides: [f64; 2]| if m < 0.0 { sides[0] } else { sides[1] };
        let about = [
            moment[0] / pick(moment[0], [80.0, 60.0]),
            moment[1] / pick(moment[1], [150.0, 120.0]),
        ];
        let used = math::hypot(about[0], about[1]) / part;
        assert!((used - 1.0).abs() < 1e-3, "{used} {state:?}");
        assert!((state.usage - 1.0).abs() < 1e-9, "{state:?}");
    }
    Ok(())
}

#[test]
fn hinges_say_where_they_do_not_belong() {
    let linear = column(UnitSystem::Si, [1.0, 0.0]);
    let run = |s: &Structure, analysis| match s.run(analysis) {
        Ok(_) => String::new(),
        Err(error) => error.to_string(),
    };
    let text = run(&linear, json!({"method": "linearStatic"}));
    assert!(text.contains("Hinges require nonlinearStatic"), "{text}");
    let nonlinear = json!({"method": "nonlinearStatic", "options": {"case": "H",
        "load_factors": [1.0], "tolerance": 1e-9, "max_iterations": 20, "force_scale": 1.0}});
    let mut missing = column(UnitSystem::Si, [1.0, 0.0]);
    missing.node(2, [1.0, 0.0, 3.0]);
    missing
        .member(2, [1, 2], "s", "m")
        .hinges(None, Some("other"));
    let text = run(&missing, nonlinear.clone());
    assert!(text.contains("Hinge other is not in `hinges`"), "{text}");
    let mut released = column(UnitSystem::Si, [1.0, 0.0]);
    released.node(2, [1.0, 0.0, 3.0]);
    let member = released.member(2, [1, 2], "s", "m");
    member
        .hinges(Some("h"), None)
        .release_i([false, true, false]);
    let text = run(&released, nonlinear);
    assert!(text.contains("a release and a hinge"), "{text}");
}
