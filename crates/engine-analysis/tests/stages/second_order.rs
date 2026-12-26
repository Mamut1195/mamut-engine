//! Second order by stages against exact beam-columns, integrations written here, and
//! equilibrium in the displaced position.
use super::*;
use engine_core::math;

const PI: f64 = std::f64::consts::PI;
const EI: f64 = E * I;

/// Sideways displacement of the tip of a cantilever of unit length and stiffness, with a force
/// `across` and another one `down` that keep their directions: `θ″ = −across cos θ − down sin θ`.
fn exact_tip(across: f64, down: f64) -> f64 {
    let shoot = |start: f64| {
        let n = 2000;
        let h = 1.0 / f64::from(n);
        let rate = |[t, k, _]: [f64; 3]| {
            let (sin, cos) = (math::sin(t), math::cos(t));
            [k, -across * cos - down * sin, sin]
        };
        let mut y = [0.0, start, 0.0];
        for _ in 0..n {
            let add = |a: [f64; 3], f: f64| [0, 1, 2].map(|i| y[i] + f * a[i]);
            let a = rate(y);
            let b = rate(add(a, h / 2.0));
            let c = rate(add(b, h / 2.0));
            let d = rate(add(c, h));
            y = [0, 1, 2].map(|i| y[i] + h / 6.0 * (a[i] + 2.0 * b[i] + 2.0 * c[i] + d[i]));
        }
        y
    };
    // The curvature at the tip is zero.
    let (mut low, mut high) = (0.0, across + 2.0 * down.abs());
    for _ in 0..60 {
        let middle = (low + high) / 2.0;
        *if shoot(middle)[1] < 0.0 {
            &mut low
        } else {
            &mut high
        } = middle;
    }
    shoot(low)[2]
}

#[test]
fn the_error_of_small_rotations_is_the_one_that_the_warning_says() {
    let l = 5.0;
    let mut f = cantilever(l, 8, &["across", "down"]);
    f.nodal(0, 2, Dof::Ux, EI / (l * l));
    f.nodal(1, 2, Dof::Uy, -EI / (l * l));
    let critical = PI * PI / 4.0;
    // Share of the critical load, and rotations where the error is 1 and 5 %.
    for (share, limits) in [
        (-0.5, [0.155, 0.351]),
        (0.0, [0.149, 0.338]),
        (0.5, [0.132, 0.302]),
        (0.8, [0.103, 0.238]),
        (0.95, [0.060, 0.139]),
    ] {
        let down = share * critical;
        let run = |across: f64| {
            let loads = vec![load(0, across, false), load(1, down, false)];
            let u = moved(&f.run(&[all_at_once(&f, loads)], 1)[0], 2);
            (u[0], u[5].abs())
        };
        let (_, turn) = run(1e-3);
        for (limit, error) in limits.into_iter().zip([0.01, 0.05]) {
            let across = 1e-3 * limit / turn;
            let (side, turned) = run(across);
            close(turned, limit, 1e-6);
            let found = (side / l / exact_tip(across, down) - 1.0).abs();
            assert!(
                (found / error - 1.0).abs() < 0.02,
                "{share} {error}: {found}"
            );
        }
    }
}

/// Vertical cantilever from the origin.
fn cantilever(height: f64, parts: usize, cases: &[&str]) -> Frame {
    let mut f = Frame::new(&[[0.0, 0.0], [0.0, height]], cases);
    f.support("base", 1, &HOLD);
    f.member([1, 2], parts, None);
    f.second_order = true;
    f
}

fn all_at_once(f: &Frame, loads: Vec<StageLoad>) -> Stage {
    Stage {
        id: "all".into(),
        add: f.whole(),
        loads,
        ..Stage::default()
    }
}

fn combination(factor: f64, prestress_factor: f64, loads: Vec<(usize, f64)>) -> Combination {
    Combination {
        id: "u".into(),
        stage: 0,
        factor,
        prestress_factor,
        loads,
        primary: true,
    }
}

fn fails(f: &Frame, stages: &[Stage], steps: usize, combinations: &[Combination]) -> String {
    let error = f.run_with(stages, steps, combinations, |_| ()).unwrap_err();
    assert_eq!(error.code.to_string(), "ENG-E-0006", "{}", error.message);
    error.message
}

#[test]
fn a_beam_column_bends_as_its_differential_equation() {
    // Tip force across, and an axial force that compresses or pulls.
    let (l, h) = (7.0, -9e3);
    let mut f = cantilever(l, 8, &["across", "down"]);
    f.nodal(0, 2, Dof::Ux, h);
    f.nodal(1, 2, Dof::Uy, -1.0);
    let critical = PI * PI * EI / (4.0 * l * l);
    for share in [0.6, -0.9] {
        let p = share * critical;
        let case = &f.run(
            &[all_at_once(
                &f,
                vec![load(0, 1.0, false), load(1, p, false)],
            )],
            1,
        )[0];
        let k = math::sqrt(p.abs() / EI);
        let tan = if p > 0.0 {
            math::tan(k * l)
        } else {
            math::tanh(k * l)
        };
        close(moved(case, 2)[0], h * (tan / k - l) / p, 2e-5);
        // Local y of a column that goes up is −X.
        close(moment(case, 1, 0.0).abs(), (h * tan / k).abs(), 2e-5);
    }
}

/// `y` and `y'` at the end of a length with `y'' = curvature(x, y)`, by Runge and Kutta's fourth order.
fn integrate(l: f64, start: [f64; 2], curvature: impl Fn(f64, f64) -> f64) -> [f64; 2] {
    let n = 2000;
    let h = l / f64::from(n);
    let [mut y, mut v] = start;
    for i in 0..n {
        let x = f64::from(i) * h;
        let rate = |x: f64, y: f64, v: f64| [v, curvature(x, y)];
        let a = rate(x, y, v);
        let b = rate(x + h / 2.0, y + h / 2.0 * a[0], v + h / 2.0 * a[1]);
        let c = rate(x + h / 2.0, y + h / 2.0 * b[0], v + h / 2.0 * b[1]);
        let d = rate(x + h, y + h * c[0], v + h * c[1]);
        y += h / 6.0 * (a[0] + 2.0 * b[0] + 2.0 * c[0] + d[0]);
        v += h / 6.0 * (a[1] + 2.0 * b[1] + 2.0 * c[1] + d[1]);
    }
    [y, v]
}

#[test]
fn a_column_built_on_a_displaced_one_takes_its_load_out_of_plumb() {
    // The lower column carries a lateral force; then the upper one starts, straight, from
    // where its foot is to its top on the plumb line, or prolonging the tangent of the lower.
    let (a, b, h) = (4.0, 3.0, 60e3);
    let p = 0.35 * PI * PI * EI / (4.0 * 49.0);
    let mut f = Frame::new(&[[0.0, 0.0], [0.0, a], [0.0, a + b]], &["across", "down"]);
    f.support("base", 1, &HOLD);
    f.member([1, 2], 8, None);
    f.member([2, 3], 8, None);
    f.second_order = true;
    f.nodal(0, 2, Dof::Ux, h);
    f.nodal(1, 3, Dof::Uy, -p);
    let (u1, t1) = (h * a * a * a / (3.0 * EI), h * a * a / (2.0 * EI));
    for placement in [Placement::Design, Placement::Deformed] {
        let first = Stage {
            id: "lower".into(),
            add: ids(&[1]),
            loads: vec![load(0, 1.0, false)],
            ..Stage::default()
        };
        let second = Stage {
            id: "upper".into(),
            add: ids(&[2]),
            placement,
            loads: vec![load(1, 1.0, false)],
            ..Stage::default()
        };
        let case = &f.run(&[first, second], 1)[1];
        let (start, slope) = match placement {
            Placement::Design => (0.0, -u1 / b),
            Placement::Deformed => (u1 + t1 * b, t1),
        };
        // The top displacement that closes both differential equations.
        let left = |top: f64| {
            let lower = integrate(a, [0.0, 0.0], |x, y| (p * (top - y) + h * (a - x)) / EI);
            let begin = [lower[0], slope + lower[1] - t1];
            let upper = integrate(b, begin, |_, y| p * (top - y) / EI);
            upper[0] - top
        };
        let (zero, one) = (left(0.0), left(1.0));
        let top = zero / (zero - one);
        assert!((top - start).abs() > 1e-3);
        close(moved(case, 3)[0], top, 2e-5);
        close(moment(case, 1, 0.0).abs(), p * top + h * a, 2e-5);
        close(
            moment(case, 2, 0.0).abs(),
            (p * (top - moved(case, 2)[0])).abs(),
            2e-5,
        );
    }
}

/// Column on two hinges with an axis of straight chords on a half sine.
fn bowed(l: f64, bow: f64, ageing: Ageing) -> Frame {
    let n = 16;
    let place = |i: u32| {
        let s = f64::from(i) / f64::from(n);
        [bow * math::sin(PI * s), l * s]
    };
    let nodes: Vec<_> = (0..=n).map(place).collect();
    let mut f = Frame::new(&nodes, &["down"]);
    f.support("base", 1, &[Dof::Ux, Dof::Uy]);
    f.support("top", n + 1, &[Dof::Ux]);
    for i in 1..=n {
        f.member([i, i + 1], 1, Some(0));
    }
    f.nodal(0, n + 1, Dof::Uy, -1.0);
    f.ageing = vec![ageing];
    f.second_order = true;
    f
}

/// What the chords leave of the half sine in its own mode.
fn chords() -> f64 {
    let half = PI / 32.0;
    let share = math::sin(half) / half;
    share * share
}

fn waits(f: &Frame, p: f64, from: f64, to: f64) -> [Stage; 2] {
    let mut first = all_at_once(f, vec![load(0, p, false)]);
    (first.time, first.age) = (from, Some(from));
    let last = Stage {
        id: "old".into(),
        time: to,
        ..Stage::default()
    };
    [first, last]
}

#[test]
fn a_bowed_column_creeps_as_a_fine_integration() {
    let (l, bow, load) = (8.0, -0.03, 0.3);
    let critical = PI * PI * EI / (l * l);
    let f = bowed(l, bow, creep(None));
    let (from, to) = (14.0, 20_000.0);
    let run = |steps| {
        let found = f.run(&waits(&f, load * critical, from, to), steps);
        [0, 1].map(|i| moved(&found[i], 9)[0])
    };
    // Amplitude c of the deflection: c(t) = β ∫ J(t, s) d(c + c₀), by the trapezoid.
    let start = chords() * bow;
    let n = 2000;
    let decades = math::ln((to - from) / 1e-4);
    let mut times = vec![from];
    for i in 0..=n {
        times.push(from + 1e-4 * math::exp(decades * f64::from(i) / f64::from(n)));
    }
    let sudden = load * compliance(from, from);
    let mut whole = vec![start / (1.0 - sudden)];
    for i in 1..times.len() {
        let t = times[i];
        let past: f64 = (1..i)
            .map(|k| {
                let mean = (compliance(t, times[k - 1]) + compliance(t, times[k])) / 2.0;
                mean * (whole[k] - whole[k - 1])
            })
            .sum();
        let own = load * (compliance(t, times[i - 1]) + compliance(t, t)) / 2.0;
        let known = start + load * (compliance(t, from) * whole[0] + past);
        whole.push((known - own * whole[i - 1]) / (1.0 - own));
    }
    // The bow also shortens with the column.
    let strain = load * critical / (E * A);
    let exact =
        [0, times.len() - 1].map(|i| whole[i] - start - strain * compliance(times[i], from) * bow);
    assert!(exact[1] / exact[0] > 4.0);
    let coarse = run(20);
    close(coarse[0], exact[0], 1e-4);
    close(coarse[1], exact[1], 3e-2);
    let fine = run(320);
    close(fine[1], exact[1], 1e-3);
}

fn ageless(coefficient: Option<f64>) -> Ageing {
    Ageing {
        modulus: None,
        creep: Some(Creep::Terms(vec![CreepTerm {
            factor: 2.0,
            shift: 1.0,
            power: 0.0,
            growth: Growth {
                delay: 50.0,
                power: 1.0,
                exponent: 1.0,
            },
        }])),
        shrinkage: None,
        coefficient,
    }
}

#[test]
fn creep_lowers_the_buckling_load() {
    // `shift + age⁰` is 2: the creep coefficient ends at 1, and the long-term load is half.
    let (l, bow) = (8.0, 0.02);
    let critical = PI * PI * EI / (l * l);
    let start = chords() * bow;
    let slow = bowed(l, bow, ageless(None));
    let last = |share: f64, time: f64| {
        let found = slow.run(&waits(&slow, share * critical, 1.0, time), 100);
        moved(&found[1], 9)[0]
    };
    // Under it the deflection stops, at the one of the final modulus.
    close(last(0.4, 1e7), start * 0.8 / (1.0 - 0.8), 1e-2);
    // Over it, it does not.
    assert!(last(0.6, 1e3) > 3.0 * last(0.6, 300.0));
    // The age-adjusted modulus buckles at its own load, in the step where it happens.
    let quick = bowed(l, bow, ageless(Some(0.8)));
    let phi = 1e6 / (50.0 + 1e6);
    let limit = critical / (1.0 + 0.8 * phi);
    let stages = |share: f64| waits(&quick, share * limit, 1.0, 1.0 + 1e6);
    let found = quick.run(&stages(0.995), 1);
    assert!(moved(&found[1], 9)[0] > 50.0 * bow);
    let message = fails(&quick, &stages(1.005), 1, &[]);
    assert!(
        message.starts_with("Stage old: in the wait before it, between times 1 and 1000001"),
        "{message}"
    );
}

#[test]
fn a_load_that_creep_will_not_hold_says_its_critical_one() {
    // Euler with the modulus E / (1 + φ) of a load that stays, at both sides of the limit.
    let (l, bow) = (8.0, 0.02);
    let critical = PI * PI * EI / (l * l);
    let aged = 1.0 + 5.0 / (0.1 + math::powf(28.0, 0.2));
    let table = Ageing {
        creep: Some(Creep::Table {
            ages: vec![10.0, 46.0],
            durations: vec![0.0, 100.0, 1e6],
            values: vec![vec![0.0, 1.0, 3.0], vec![0.0, 0.5, 1.0]],
        }),
        ..ageless(None)
    };
    for (ageing, compliance) in [
        (ageless(None), 2.0),
        (ageless(Some(0.8)), 2.0),
        (creep(None), aged),
        (table, 3.0),
    ] {
        let f = bowed(l, bow, ageing);
        for share in [0.99, 1.01, 1.3] {
            let p = share * critical / compliance;
            let found = f
                .run_with(&waits(&f, p, 28.0, 40.0), 1, &[], |o| {
                    o.stages[0].long_term()
                })
                .unwrap();
            if share < 1.0 {
                assert_eq!(found, None);
            } else {
                close(found.unwrap(), 1.0 / share, 1e-3);
            }
        }
    }
    // The deflection says the same: it stops under the limit and goes on over it.
    let slow = bowed(l, bow, ageless(None));
    let last = |share: f64, time: f64| {
        let found = slow.run(&waits(&slow, share * critical / 2.0, 1.0, time), 100);
        moved(&found[1], 9)[0]
    };
    let start = chords() * bow;
    close(last(0.9, 1e7), start * (1.0 / 0.1 - 1.0), 2e-2);
    assert!(last(0.9, 1e7) < 1.01 * last(0.9, 1e5));
    assert!(last(1.1, 1e4) > 20.0 * last(1.1, 3e3));
    // A stage that the structure outgrows does not have to last, and factors count.
    let mut f = slow;
    f.support("brace", 9, &[Dof::Ux]);
    let brace = Stage {
        id: "brace".into(),
        time: 2.0,
        add_supports: vec!["brace".into()],
        loads: vec![load(0, 0.4 * critical, false)],
        ..Stage::default()
    };
    let [first, end] = waits(&f, 0.2 * critical, 1.0, 9.0);
    let read = |o: &Outcome<'_>| {
        let stages = o.stages.iter().map(StageState::long_term);
        (stages.collect::<Vec<_>>(), o.combination_long_term(0))
    };
    let mut heavy = [combination(4.0, 1.0, vec![])];
    heavy[0].stage = 2;
    let stages = [first, brace, end];
    let (each, combined) = f.run_with(&stages, 1, &heavy, read).unwrap();
    assert_eq!(each, [None; 3]);
    // Before the brace the load was 1.6 times the one of the long term, for a while. The brace
    // leaves two half waves: four times the load.
    close(combined.unwrap(), 4.0 * 0.5 / (4.0 * 0.6), 3e-3);
}

#[test]
fn a_frame_balances_in_its_displaced_position() {
    // Unequal columns, one with a hinge, loads out of the middle, and a prop that goes.
    let mut f = Frame::new(
        &[[0.0, 0.0], [0.0, 6.0], [7.0, 5.0], [7.0, 0.0], [-3.0, 0.0]],
        &["down", "across"],
    );
    f.support("a", 1, &HOLD);
    f.support("d", 4, &[Dof::Ux, Dof::Uy]);
    f.support("p", 5, &[Dof::Ux, Dof::Uy]);
    f.member([1, 2], 4, None);
    f.member([2, 3], 2, None);
    f.member([4, 3], 8, None);
    f.member([5, 2], 1, None);
    f.second_order = true;
    let (p2, p3, h) = (3.1e6, 1.7e6, 160e3);
    f.nodal(0, 2, Dof::Uy, -p2);
    f.nodal(0, 3, Dof::Uy, -p3);
    f.nodal(1, 2, Dof::Ux, h);
    let first = all_at_once(&f, vec![load(0, 1.0, false), load(1, 1.0, false)]);
    let free = Stage {
        id: "free".into(),
        remove: ids(&[4]),
        ..Stage::default()
    };
    let stages = [first, free];
    let read = |o: &Outcome<'_>| {
        for s in &o.stages {
            assert!(s.equilibrium().relative_residual < 1e-9);
        }
        let get = |i| o.stage(i, &Cuts::default()).unwrap().unwrap();
        let change = o.change(1, &Cuts::default()).unwrap().unwrap();
        [get(0), get(1), change]
    };
    let [before, after, change] = f.run_with(&stages, 1, &[], read).unwrap();
    let node = |n: usize| after.nodes.iter().find(|m| m.id.0 == n as u32).unwrap();
    let (u2, u3) = (moved(&after, 2), moved(&after, 3));
    let up = node(4).reactions[1];
    let moment = node(1).reactions[5];
    let loads = p2 * u2[0] + p3 * (7.0 + u3[0]) + h * 6.0;
    assert!(u2[0] > 0.02);
    close(moment + 7.0 * up, loads, 1e-5);
    // Without its displacement it misses by much more.
    assert!((moment + 7.0 * up - p3 * 7.0 - h * 6.0).abs() > 0.05 * h * 6.0);
    // What was and what changes give what is, at a section that all of them have.
    for member in 1..=3 {
        for s in [0.0, 0.5, 1.0] {
            let sum = force(&before, member, s)[5] + force(&change, member, s)[5];
            assert!((sum - force(&after, member, s)[5]).abs() < 1e-3);
        }
    }
}

/// Tendon along a cantilever column, `offset` from its axis.
fn upright(l: f64, offset: f64, force: f64, chords: usize) -> Tendon {
    let segments = (0..chords).map(|i| {
        let y = |k: usize| l * k as f64 / chords as f64;
        Segment {
            part: MemberId(1),
            ends: [[offset, y(i), 0.0], [offset, y(i + 1), 0.0]],
            force,
        }
    });
    Tendon {
        id: "t".into(),
        segments: segments.collect(),
        area: 1e-3,
        modulus: 195e9,
        bonded: true,
        pretensioned: false,
        relaxation: None,
    }
}

#[test]
fn a_tendon_inside_a_column_does_not_make_it_buckle() {
    let l = 9.0;
    let critical = PI * PI * EI / (4.0 * l * l);
    let mut f = cantilever(l, 4, &["across", "down"]);
    f.nodal(0, 2, Dof::Ux, 12e3);
    f.nodal(1, 2, Dof::Uy, -critical);
    let run = |f: &Frame, down: f64| {
        let mut stage = all_at_once(f, vec![load(0, 1.0, false), load(1, down, false)]);
        stage.tendons = (0..f.tendons.len()).collect();
        f.run(&[stage], 1).remove(0)
    };
    let bare = run(&f, 0.55);
    for (chords, bonded) in [(1, true), (10, true), (10, false)] {
        // Three times the load that buckles the column from outside.
        let mut tendon = upright(l, 0.0, 3.0 * critical, chords);
        tendon.bonded = bonded;
        f.tendons = vec![tendon];
        let case = run(&f, 0.0);
        close(moved(&case, 2)[0], 12e3 * l * l * l / (3.0 * EI), 1e-8);
        close(force(&case, 1, 0.5)[0], -3.0 * critical, 1e-8);
        // With an outer load, only that one bends the column more.
        let case = run(&f, 0.55);
        close(moved(&case, 2)[0], moved(&bare, 2)[0], 1e-7);
        close(moment(&case, 1, 0.0), moment(&bare, 1, 0.0), 1e-7);
    }
    // Out of the axis its moment bends the column, without more, and with either sign.
    for offset in [0.15, -0.1] {
        let t = 2.0 * critical;
        f.tendons = vec![upright(l, offset, t, 3)];
        let mut stage = all_at_once(&f, vec![]);
        stage.tendons = vec![0];
        let case = f.run(&[stage], 1).remove(0);
        close(moved(&case, 2)[0], t * offset * l * l / (2.0 * EI), 1e-8);
    }
    // The outer load that buckles it is the same, and the message says when.
    f.tendons = vec![upright(l, 0.0, 3.0 * critical, 10)];
    let mut first = all_at_once(&f, vec![load(1, 0.6, false)]);
    first.tendons = vec![0];
    let more = |extra: f64| Stage {
        id: "more".into(),
        time: 30.0,
        loads: vec![load(1, extra, false)],
        ..Stage::default()
    };
    assert!(f
        .run_with(&[first.clone(), more(0.39)], 1, &[], |_| ())
        .is_ok());
    let message = fails(&f, &[first, more(0.41)], 1, &[]);
    assert!(message.starts_with("Stage more: at time 30"), "{message}");
    // The same force from outside.
    f.tendons.clear();
    let outside = all_at_once(&f, vec![load(1, 3.0, false)]);
    fails(&f, &[outside], 1, &[]);
}

#[test]
fn a_brace_that_goes_leaves_the_column_unstable() {
    let l = 9.0;
    let critical = PI * PI * EI / (4.0 * l * l);
    let mut f = cantilever(l, 4, &["down"]);
    f.nodal(0, 2, Dof::Uy, -critical);
    f.support("brace", 2, &[Dof::Ux]);
    let first = all_at_once(&f, vec![load(0, 1.5, false)]);
    let free = Stage {
        id: "free".into(),
        time: 7.0,
        remove_supports: vec!["brace".into()],
        ..Stage::default()
    };
    let message = fails(&f, &[first, free], 1, &[]);
    assert!(message.starts_with("Stage free: at time 7"), "{message}");
}

#[test]
fn combinations_follow_the_construction_with_their_factors() {
    let l = 9.0;
    let critical = PI * PI * EI / (4.0 * l * l);
    let mut f = cantilever(l, 4, &["dead", "live"]);
    f.members[0].3 = Some(0);
    let mut ageing = creep(None);
    ageing.shrinkage = Some(Curve::Table(vec![[28.0, 0.0], [5000.0, -3e-4]]));
    f.ageing = vec![ageing];
    f.nodal(0, 2, Dof::Uy, -0.2 * critical);
    f.nodal(0, 2, Dof::Ux, 4e3);
    f.nodal(1, 2, Dof::Ux, -9e3);
    f.nodal(1, 2, Dof::Uy, -0.1 * critical);
    let stages = |factor: f64, live: Option<f64>| {
        let mut first = all_at_once(&f, vec![load(0, factor, false)]);
        (first.time, first.age) = (28.0, Some(28.0));
        let mut last = Stage {
            id: "old".into(),
            time: 900.0,
            ..Stage::default()
        };
        last.loads.extend(live.map(|v| load(1, v, false)));
        [first, last]
    };
    let mut list = [
        combination(1.0, 1.0, vec![(1, 1.5)]),
        combination(1.4, 1.0, vec![(1, 1.5)]),
        combination(1.4, 1.0, vec![]),
    ];
    list.iter_mut().for_each(|c| c.stage = 1);
    let read = |o: &Outcome<'_>| o.combinations(&list, &Cuts::default()).unwrap();
    let found = f.run_with(&stages(1.0, None), 12, &list, read).unwrap();
    for (case, (factor, live)) in
        found
            .iter()
            .zip([(1.0, Some(1.5)), (1.4, Some(1.5)), (1.4, None)])
    {
        let direct = &f.run(&stages(factor, live), 12)[1];
        close(moved(case, 2)[0], moved(direct, 2)[0], 1e-9);
        close(moment(case, 1, 0.0), moment(direct, 1, 0.0), 1e-9);
    }
    // The state of the stage is not touched by the combinations.
    let after = f
        .run_with(&stages(1.0, None), 12, &list, |o| {
            o.stage(1, &Cuts::default()).unwrap().unwrap()
        })
        .unwrap();
    assert_eq!(after, f.run(&stages(1.0, None), 12)[1]);
    // One that buckles says its name.
    let mut heavy = [combination(4.0, 1.0, vec![])];
    heavy[0].stage = 1;
    let message = fails(&f, &stages(1.0, None), 12, &heavy);
    assert!(message.starts_with("Combination u: Stage "), "{message}");
}

#[test]
fn with_small_forces_the_combinations_are_the_superposition() {
    // A tendon with losses, and its own factor.
    let l = 9.0;
    let mut f = cantilever(l, 2, &["dead", "live"]);
    f.members[0].3 = Some(0);
    let mut ageing = creep(None);
    ageing.shrinkage = Some(Curve::Table(vec![[28.0, 0.0], [5000.0, -3e-4]]));
    f.ageing = vec![ageing];
    f.nodal(0, 2, Dof::Ux, 4.0);
    f.nodal(1, 2, Dof::Ux, -9.0);
    f.tendons = vec![upright(l, 0.12, 300e3, 4)];
    let mut first = all_at_once(&f, vec![load(0, 1.0, false)]);
    (first.time, first.age) = (28.0, Some(28.0));
    first.tendons = vec![0];
    let last = Stage {
        time: 900.0,
        ..Stage::default()
    };
    let stages = [first, last];
    let mut list = [
        combination(1.3, 0.9, vec![(1, 1.5)]),
        combination(1.0, 1.0, vec![(1, 1.5)]),
    ];
    for c in &mut list {
        (c.stage, c.primary) = (1, false);
    }
    let mut both = [vec![], vec![]];
    for (second_order, found) in [false, true].into_iter().zip(&mut both) {
        f.second_order = second_order;
        let read = |o: &Outcome<'_>| o.combinations(&list, &Cuts::default()).unwrap();
        *found = f.run_with(&stages, 12, &list, read).unwrap();
    }
    let [linear, bent] = &both;
    for (a, b) in linear.iter().zip(bent) {
        close(moved(b, 2)[0], moved(a, 2)[0], 1e-6);
        close(moved(b, 2)[1], moved(a, 2)[1], 1e-6);
        close(force(b, 1, 0.5)[5], force(a, 1, 0.5)[5], 1e-5);
    }
}
