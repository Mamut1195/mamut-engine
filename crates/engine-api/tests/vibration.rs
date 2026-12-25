//! SOURCE: own derivation, provenance/ENG-ANL-015.md. No published values or oracles.
//!
//! A cantilever with a mass at its tip is an oscillator with `k = 3 E I/H³`, and every value
//! expected here is its closed solution.
use engine_api::{
    CancelToken, Damper, Dimension, DirectIntegration, Excitation, HarmonicFactor, HarmonicLoad,
    HarmonicOptions, InitialMotion, LocalDamping, PartDamping, Rayleigh, Results, Status,
    Structure, TimeForce, TimeHistoryOptions, UnitSystem,
};
use engine_core::math;
use serde_json::{json, Value};
use std::f64::consts::{FRAC_PI_2, TAU};

type Checked = Result<(), Box<dyn std::error::Error>>;

const HEIGHT: f64 = 4.0;
const MASS: f64 = 500.0;
const STIFFNESS: f64 = 3.0 * 2e6 / (HEIGHT * HEIGHT * HEIGHT);
const FORCE: f64 = 1500.0;
const SYSTEMS: [UnitSystem; 2] = [UnitSystem::Si, UnitSystem::KilonewtonMeter];

#[track_caller]
fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} != {expected}"
    );
}

/// Values given in SI and written in the units of the structure.
#[derive(Clone, Copy)]
struct Units(UnitSystem);

impl Units {
    fn give(self, value: f64, dimension: Dimension) -> f64 {
        self.0.unit(dimension).from_si(value)
    }
    fn read(self, value: f64, dimension: Dimension) -> f64 {
        self.0.unit(dimension).to_si(value)
    }
}

/// The column, with a horizontal force `P` of [`FORCE`] and a unit one `U` at its tip, and a
/// weight `G`.
fn column(system: UnitSystem) -> Structure {
    let u = Units(system);
    let mut s = Structure::plane().with_units(system);
    s.node(1, [0.0; 3])
        .node(2, [0.0, u.give(HEIGHT, Dimension::LENGTH), 0.0])
        .fixed(1);
    s.material("m", &[("E", u.give(2e10, Dimension::STRESS))]);
    let area = u.give(1.0, Dimension::AREA);
    let inertia = u.give(1e-4, Dimension::INERTIA);
    s.section("s", &[("A", area), ("I", inertia)]);
    s.member(1, [1, 2], "s", "m");
    let mass = u.give(MASS, Dimension::MASS);
    s.mass(2, [mass, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let force = |x: f64, y: f64| {
        let [x, y] = [x, y].map(|v| u.give(v, Dimension::FORCE));
        [x, y, 0.0, 0.0, 0.0, 0.0]
    };
    s.node_load("P", 2, force(FORCE, 0.0));
    s.node_load("U", 2, [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    s.node_load("G", 2, force(0.0, -1e5));
    s.story("S", 0.0, u.give(HEIGHT, Dimension::LENGTH));
    s.allow_experimental();
    s
}

fn omega() -> f64 {
    math::sqrt(STIFFNESS / MASS)
}

fn constant(case: &str) -> TimeForce {
    TimeForce {
        case: case.into(),
        points: vec![[0.0, 1.0], [100.0, 1.0]],
        factor: 1.0,
        delay: 0.0,
    }
}

#[test]
fn sudden_force_and_release_by_modes() -> Checked {
    // u = P/k (1 − cos ωt) + u₀ cos ωt, with u₀ = P/(2k) let go at t = 0.
    let w = omega();
    let still = FORCE / STIFFNESS;
    for system in SYSTEMS {
        let u = Units(system);
        let results = column(system).time_history(&TimeHistoryOptions {
            modes: 1,
            time_step: 0.02,
            steps: 101,
            forces: vec![constant("P")],
            initial: Some(InitialMotion {
                released: vec![("P".into(), 0.5)],
                ..Default::default()
            }),
            static_loads: vec![("G".into(), 1.0)],
            nodes: vec![2],
            members: vec![1],
            ..Default::default()
        })?;
        let history = results.time_history().ok_or("history")?;
        close(
            history.initial_energy.ok_or("energy")?[0].ok_or("strain")?,
            1.0,
            1e-9,
        );
        assert_eq!(history.initial_energy.ok_or("energy")?[1], None);
        let node = history.node(2).ok_or("node")?;
        let actions = &history.member(1).ok_or("member")?.end_forces;
        for i in 0..101 {
            let t = 0.02 * i as f64;
            let x = still * (1.0 - 0.5 * math::cos(w * t));
            let near = |value: f64, dimension, expected: f64, size: f64| {
                close(u.read(value, dimension), expected, 1e-8 * size);
            };
            near(node.displacements[i][0], Dimension::LENGTH, x, still);
            let speed = 0.5 * still * w * math::sin(w * t);
            near(node.velocities[i][0], Dimension::LENGTH, speed, still * w);
            let shear = STIFFNESS * x;
            near(history.base_shear[i][0], Dimension::FORCE, shear, FORCE);
            near(history.base_shear[i][1], Dimension::FORCE, -1e5, 1e5);
            near(
                actions[i][2],
                Dimension::MOMENT,
                shear * HEIGHT,
                FORCE * HEIGHT,
            );
        }
        // Greatest force along X; the weight does not move.
        assert_eq!(history.peaks.len(), 1);
        assert_eq!(history.peaks[0].direction, Some([1.0, 0.0, 0.0]));
        let drift = |case: &str| {
            let found = results.case(case)?.story("S")?.drift_x;
            found.map(|d| d.peak().value * HEIGHT)
        };
        // The step of the peak can miss the crest of the cosine.
        let peak = drift("peak1").ok_or("drift")?;
        assert!((1.49..=1.5).contains(&(peak / still)), "{peak}");
        assert!(drift("maximum").ok_or("drift")? >= peak);
    }
    Ok(())
}

#[test]
fn direct_integration_follows_the_damped_oscillator() -> Checked {
    // A damper from the tip to the ground: the ratio is c/(2 m ω).
    let (w, ratio) = (omega(), 0.1);
    let coefficient = 2.0 * ratio * MASS * w;
    let still = FORCE / STIFFNESS;
    for system in SYSTEMS {
        let u = Units(system);
        let results = column(system).time_history(&TimeHistoryOptions {
            time_step: 0.02,
            steps: 101,
            forces: vec![constant("P")],
            direct: Some(DirectIntegration {
                substeps: 50,
                damping: LocalDamping {
                    dampers: vec![Damper {
                        id: "d".into(),
                        node: 2,
                        other_node: None,
                        direction: [-1.0, 0.0, 0.0],
                        coefficient: u.give(coefficient, Dimension::FORCE_PER_LENGTH),
                    }],
                    parts: vec![],
                },
                ..Default::default()
            }),
            nodes: vec![2],
            ..Default::default()
        })?;
        let history = results.time_history().ok_or("history")?;
        assert!(history.periods.is_empty());
        let node = history.node(2).ok_or("node")?;
        let damped = w * math::sqrt(1.0 - ratio * ratio);
        for i in 0..101 {
            let t = 0.02 * i as f64;
            let decay = math::exp(-ratio * w * t);
            let (sine, cosine) = (math::sin(damped * t), math::cos(damped * t));
            let x = still * (1.0 - decay * (cosine + ratio * w / damped * sine));
            close(
                u.read(node.displacements[i][0], Dimension::LENGTH),
                x,
                1e-5 * still,
            );
            let force = coefficient * still * w * w / damped * decay * sine;
            // It shortens when the tip goes along X.
            let found = u.read(history.dampers[0].forces[i], Dimension::FORCE);
            close(found.abs(), force.abs(), 1e-5 * FORCE);
            let [kinetic, strain, lost, input] = history.energy[i];
            close(
                kinetic + strain + lost,
                input,
                1e-9 * u.give(FORCE * still, Dimension::MOMENT),
            );
        }
        close(
            u.read(history.energy[100][3], Dimension::MOMENT),
            FORCE * u.read(node.displacements[100][0], Dimension::LENGTH),
            1e-9 * FORCE * still,
        );
    }
    Ok(())
}

/// Amplitude and phase of `P cos ωt` on the oscillator.
fn steady(force: f64, w: f64, resistance: f64) -> [f64; 2] {
    let left = STIFFNESS - MASS * w * w;
    [
        force / math::hypot(left, resistance),
        -math::atan2(resistance, left),
    ]
}

#[test]
fn harmonic_by_modes_and_direct() -> Checked {
    let natural = omega() / TAU;
    let frequencies = vec![0.0, 0.5 * natural, natural, 2.0 * natural];
    let ratio = 0.05;
    for system in SYSTEMS {
        let u = Units(system);
        let load = |source: &str, factor, phase| HarmonicLoad {
            source: Excitation::Case(source.into()),
            factor,
            phase,
        };
        let options = HarmonicOptions {
            modes: 1,
            damping: ratio,
            frequencies: frequencies.clone(),
            loads: vec![load("P", HarmonicFactor::Constant(1.0), 0.3)],
            static_loads: vec![("P".into(), 1.0)],
            nodes: vec![1, 2],
            members: vec![1],
            ..Default::default()
        };
        // The same damping in the member and in the whole stiffness: c = 2 ζ/ω k.
        let part = PartDamping {
            members: vec![1],
            stiffness: ratio / omega(),
            ..Default::default()
        };
        let direct = HarmonicOptions {
            modes: 0,
            damping: 0.0,
            rayleigh: Some(Rayleigh::Factors([0.0, ratio / omega()])),
            direct: Some(LocalDamping {
                dampers: vec![],
                parts: vec![part],
            }),
            ..options.clone()
        };
        for options in [options, direct] {
            let results = column(system).harmonic(&options)?;
            let found = results.harmonic().ok_or("harmonic")?;
            let (base, tip) = (found.node(1).ok_or("base")?, found.node(2).ok_or("tip")?);
            for (i, f) in frequencies.iter().enumerate() {
                let w = TAU * f;
                let resistance = 2.0 * ratio * omega() * MASS * w;
                let [amplitude, phase] = steady(FORCE, w, resistance);
                let x = u.read(tip.displacements.amplitude[i][0], Dimension::LENGTH);
                close(x, amplitude, 1e-8 * amplitude);
                close(tip.displacements.phase[i][0], phase + 0.3, 1e-8);
                let a = u.read(tip.accelerations.amplitude[i][0], Dimension::LENGTH);
                close(a, w * w * amplitude, 1e-7 * FORCE / MASS);
                let force = STIFFNESS * amplitude;
                let values = [
                    (base.reactions.amplitude[i][0], Dimension::FORCE, force),
                    (found.base_force.amplitude[i][0], Dimension::FORCE, force),
                    (
                        base.reactions.amplitude[i][5],
                        Dimension::MOMENT,
                        force * HEIGHT,
                    ),
                    (
                        found.member(1).ok_or("member")?.end_forces.amplitude[i][2],
                        Dimension::MOMENT,
                        force * HEIGHT,
                    ),
                ];
                for (value, dimension, expected) in values {
                    close(u.read(value, dimension), expected, 1e-8 * expected);
                }
            }
            // The greatest one is at the natural frequency, around the static load.
            let [most, _] = steady(FORCE, omega(), 2.0 * ratio * STIFFNESS);
            assert_eq!(found.peaks.len(), 1);
            close(found.peaks[0].frequency, natural, 1e-12);
            let still = FORCE / STIFFNESS;
            for (case, expected) in [
                ("maximum", still + most),
                ("minimum", still - most),
                ("peak1", still - most),
                ("opposite1", still + most),
            ] {
                let node = results.case(case).and_then(|c| c.node(2)).ok_or(case)?;
                let x = u.read(node.ux(), Dimension::LENGTH);
                // The force on the ground has the sign of the displacement or the other one.
                let signed = (x - expected).abs().min((2.0 * still - x - expected).abs());
                let error = if case.contains("mum") {
                    (x - expected).abs()
                } else {
                    signed
                };
                assert!(error < 1e-8 * most, "{case}: {x}");
            }
        }
    }
    Ok(())
}

#[test]
fn rotor_ground_and_hysteresis() -> Checked {
    // m e ω² of a rotor, and a ground acceleration, which is the force −m a.
    let natural = omega() / TAU;
    let (unbalance, loss) = (2.5, 0.08);
    let frequencies = vec![0.7 * natural, natural];
    for system in SYSTEMS {
        let u = Units(system);
        let run = |source: Excitation, factor| -> Result<Results, engine_api::AnalysisFault> {
            column(system).harmonic(&HarmonicOptions {
                modes: 1,
                loss_factor: loss,
                frequencies: frequencies.clone(),
                loads: vec![HarmonicLoad {
                    source,
                    factor,
                    phase: FRAC_PI_2,
                }],
                nodes: vec![2],
                ..Default::default()
            })
        };
        let weight = u.give(unbalance, Dimension::MASS); // kg·m, with metres in both systems.
        let rotor = run(
            Excitation::Case("U".into()),
            HarmonicFactor::Unbalance(weight),
        )?;
        let a = u.give(0.4, Dimension::ACCELERATION);
        let ground = run(
            Excitation::Ground([3.0, 0.0, 0.0]),
            HarmonicFactor::Constant(a),
        )?;
        for (i, f) in frequencies.iter().enumerate() {
            let w = TAU * f;
            for (results, force) in [(&rotor, unbalance * w * w), (&ground, 0.4 * MASS)] {
                let [amplitude, _] = steady(force, w, loss * STIFFNESS);
                let node = results.harmonic().and_then(|h| h.node(2)).ok_or("node")?;
                let x = u.read(node.displacements.amplitude[i][0], Dimension::LENGTH);
                close(x, amplitude, 1e-8 * amplitude);
            }
        }
    }
    Ok(())
}

fn run(document: &Value) -> (Status, String) {
    let outcome = engine_api::run(&document.to_string(), &CancelToken::new(), |_| {});
    (outcome.status, outcome.document)
}

/// Changes one field of a valid document, and checks that both the analysis and the
/// validation say why.
#[track_caller]
fn rejected(valid: &Value, field: &str, value: Value, why: &str) {
    let mut document = valid.clone();
    document["analyses"][0]["options"][field] = value;
    let (status, text) = run(&document);
    assert_eq!(status, Status::Invalid, "{field}: {text}");
    assert!(text.contains(why), "{field}: {text}");
}

#[test]
fn likely_mistakes_say_what_to_change() {
    let s = column(UnitSystem::Si);
    let time = s.document(json!({"method": "timeHistory", "options": {
        "mode_count": 1, "mass_kind": "lumped", "damping": 0.05, "time_step": 0.02, "steps": 5,
        "functions": [{"id": "f", "points": [[0.0, 1.0], [1.0, 0.0]]}],
        "forces": [{"case": "P", "function": "f", "factor": 1.0}], "history_nodes": []}}));
    let (status, text) = run(&time);
    assert_eq!(status, Status::Ok, "{text}");
    let force =
        |case: &str, function: &str| json!([{"case": case, "function": function, "factor": 1.0}]);
    rejected(
        &time,
        "forces",
        force("X", "f"),
        "forces[0]: case X does not exist",
    );
    rejected(
        &time,
        "forces",
        force("P", "g"),
        "function g does not exist",
    );
    rejected(
        &time,
        "forces",
        json!([]),
        "needs `motions`, `forces`, or an `initial`",
    );
    rejected(&time, "steps", json!(1), "`steps` goes from 2");
    rejected(
        &time,
        "mode_damping",
        json!([0.1]),
        "exactly one of `damping`",
    );
    rejected(
        &time,
        "history_nodes",
        json!([9]),
        "history_nodes: node 9 does not exist",
    );
    let direct = json!({"rule": "newmark", "beta": 0.25, "gamma": 0.5});
    rejected(&time, "direct", direct, "`direct` has no modes");
    let twice = json!([{"id": "f", "points": [[0.0, 1.0], [1.0, 0.0]]},
        {"id": "f", "points": [[0.0, 1.0], [1.0, 0.0]]}]);
    rejected(&time, "functions", twice, "id f is repeated");
    let back = json!([{"id": "f", "points": [[1.0, 1.0], [0.0, 0.0]]}]);
    rejected(&time, "functions", back, "Function f:");

    let steady = s.document(json!({"method": "harmonic", "options": {
        "mass_kind": "lumped", "frequencies": [1.0, 2.0],
        "loads": [{"case": "P", "factor": 1.0}], "direct": {}}}));
    let (status, text) = run(&steady);
    assert_eq!(status, Status::Ok, "{text}");
    rejected(&steady, "damping", json!(0.05), "`direct` has no modes");
    rejected(
        &steady,
        "frequencies",
        json!([-1.0]),
        "that are not negative",
    );
    let short = json!([{"case": "P", "factors": [1.0]}]);
    rejected(
        &steady,
        "loads",
        short,
        "loads[0]: it needs one of `factor`",
    );
    let both = json!([{"case": "P", "direction": [1.0, 0.0, 0.0], "factor": 1.0}]);
    rejected(&steady, "loads", both, "loads[0]: give either `case`");
    let damper = json!({"dampers": [{"id": "a", "node": 2, "other_node": 2,
        "direction": [1.0, 0.0, 0.0], "coefficient": 1.0}]});
    rejected(
        &steady,
        "direct",
        damper,
        "damper a: it needs two different nodes",
    );
    let loose = json!({"part_damping": [{"members": [7], "loss_factor": 0.1}]});
    rejected(
        &steady,
        "direct",
        loose,
        "part_damping[0]: member 7 does not exist",
    );
}
