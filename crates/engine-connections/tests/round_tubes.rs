//! Joints of round tubes and of branches that overlap, against mechanisms by hand; see
//! `provenance/ENG-CNX-004.md`.
use engine_connections::overlap::{Overlap, OverlapBranch};
use engine_connections::round_tube::{interaction, GapFit, Ring, RingLoad, RoundBranch, RoundFit};
use engine_core::math;
use std::f64::consts::{FRAC_PI_2, PI};

fn near(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance * b.abs(), "{a} is not {b}");
}

const CHORD: [f64; 2] = [0.3, 0.01];
const RADIUS: f64 = 0.145;

fn branch(diameter: f64, around: f64) -> RoundBranch {
    RoundBranch {
        diameter,
        angle: FRAC_PI_2,
        around,
    }
}

fn ring(branches: &[(RoundBranch, f64, f64)]) -> Ring {
    let loads = branches.iter();
    let loads = loads.flat_map(|(b, n, m)| b.saddles(CHORD, *n, *m).unwrap());
    Ring {
        radius: RADIUS,
        loads: loads.collect(),
    }
}

/// Two opposite branches: four hinges at the saddles and at both sides, by hand.
#[test]
fn a_cross_joint_yields_with_eight_hinges() {
    for beta in [0.2, 0.5, 0.8] {
        let pair = [0.0, PI].map(|around| (branch(beta * 0.3, around), 100e3, 0.0));
        let moment = ring(&pair).least_moment().unwrap();
        near(moment, 100e3 * RADIUS * (1.0 - beta) / 4.0, 1e-5);
        // Pushed or turned around the chord, it is the same ring.
        let turned = [0.7, 0.7 + PI].map(|around| (branch(beta * 0.3, around), -100e3, 0.0));
        near(ring(&turned).least_moment().unwrap(), moment, 1e-5);
    }
    // Nothing bends a ring without loads.
    let still = ring(&[]);
    assert_eq!(still.least_moment().unwrap(), 0.0);
}

/// Work of the loads and of the shear of the tube when a ring turns at four hinges, over the
/// turns of these: each piece moves as a rigid body, and the shear is integrated along it.
fn mechanism(loads: &[RingLoad], hinges: [f64; 4]) -> f64 {
    let at = |a: f64| [RADIUS * math::sin(a), RADIUS * math::cos(a)];
    // Turns that close the ring.
    let rows = hinges.map(|h| [1.0, math::cos(h), math::sin(h)]);
    let det = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    let turns = [
        det(rows[1], rows[2], rows[3]),
        -det(rows[0], rows[2], rows[3]),
        det(rows[0], rows[1], rows[3]),
        -det(rows[0], rows[1], rows[2]),
    ];
    // How a point moves: the sum of the turns of the hinges before it.
    let moves = |a: f64| {
        let p = at(a);
        let mut move_of = [0.0; 2];
        for (hinge, turn) in hinges.iter().zip(turns) {
            if *hinge < a {
                let h = at(*hinge);
                // A turn, clockwise.
                move_of[0] += turn * (p[1] - h[1]);
                move_of[1] -= turn * (p[0] - h[0]);
            }
        }
        move_of
    };
    let (mut work, mut force, mut torque) = (0.0, [0.0; 2], 0.0);
    for load in loads {
        let a = load.angle.rem_euclid(2.0 * PI);
        let (p, m) = (at(a), moves(a));
        work += load.force[0] * m[0] + load.force[1] * m[1];
        force = [force[0] + load.force[0], force[1] + load.force[1]];
        torque += p[1] * load.force[0] - p[0] * load.force[1];
    }
    let steps = 1440;
    for i in 0..steps {
        let da = 2.0 * PI / f64::from(steps);
        let a = (f64::from(i) + 0.5) * da;
        let (sin, cos) = math::sin_cos(a);
        let flow = (force[1] * sin - force[0] * cos) / (PI * RADIUS)
            - torque / (2.0 * PI * RADIUS * RADIUS);
        let m = moves(a);
        work += flow * (cos * m[0] - sin * m[1]) * RADIUS * da;
    }
    work.abs() / turns.iter().map(|t| t.abs()).sum::<f64>()
}

/// The largest of all the mechanisms, from a grid and then with smaller steps.
fn worst_mechanism(loads: &[RingLoad]) -> f64 {
    let mut tops: Vec<(f64, [f64; 4])> = Vec::new();
    let n = 14;
    for i in 0..n {
        for j in i + 1..n {
            for k in j + 1..n {
                for l in k + 1..n {
                    let at = [i, j, k, l].map(|v| 2.0 * PI * (f64::from(v) + 0.3) / f64::from(n));
                    tops.push((mechanism(loads, at), at));
                }
            }
        }
    }
    tops.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut most = 0.0_f64;
    for (mut value, mut at) in tops.into_iter().take(3) {
        let mut step = 0.2;
        while step > 1e-4 {
            let before = value;
            for k in 0..4 {
                for side in [-step, step] {
                    let mut next = at;
                    next[k] += side;
                    let inside = next[0] >= 0.0 && next[3] <= 2.0 * PI;
                    if inside && next.windows(2).all(|p| p[0] < p[1]) {
                        let found = mechanism(loads, next);
                        if found > value {
                            (value, at) = (found, next);
                        }
                    }
                }
            }
            if value <= before {
                step /= 2.0;
            }
        }
        most = most.max(value);
    }
    most
}

/// Statics and mechanisms, which bound the strength from both sides, meet.
#[test]
fn a_ring_meets_the_best_of_all_the_mechanisms() {
    let cases = [
        // One branch, which the shear of the tube holds.
        ring(&[(branch(0.15, 0.0), 80e3, 0.0)]),
        // One that turns across the chord.
        ring(&[(branch(0.18, 0.0), 0.0, 9e3)]),
        // Two branches at a right angle, one of them with everything.
        ring(&[
            (branch(0.15, 0.3), -60e3, 4e3),
            (branch(0.1, 0.3 + FRAC_PI_2), 45e3, 0.0),
        ]),
    ];
    for ring in cases {
        let statics = ring.least_moment().unwrap();
        near(worst_mechanism(&ring.loads), statics, 2e-4);
    }
}

#[test]
fn a_force_on_a_round_chord_goes_around_its_branch() {
    // Straight: a circle.
    let straight = branch(0.2, 0.0);
    near(
        straight.peak(-50e3, [3e3, 4e3]).unwrap(),
        50e3 / (PI * 0.2) + 5e3 / (PI * 0.01),
        1e-12,
    );
    // Slanted: an ellipse, whose length Ramanujan gives with an error far below this one.
    let slanted = RoundBranch {
        angle: PI / 4.0,
        ..straight
    };
    let (a, b) = (0.1 * math::sqrt(2.0), 0.1);
    let h = ((a - b) / (a + b)) * ((a - b) / (a + b));
    let around = PI * (a + b) * (1.0 + 3.0 * h / (10.0 + math::sqrt(4.0 - 3.0 * h)));
    near(slanted.peak(50e3, [0.0; 2]).unwrap(), 50e3 / around, 1e-7);
    assert!(branch(0.31, 0.0).check(0.3).is_err());
    let wide = branch(0.3, 0.0).saddles(CHORD, 1.0, 0.0).unwrap_err();
    assert!(wide.message.contains("fit of tests"), "{}", wide.message);
}

#[test]
fn a_fit_has_the_form_of_its_data() {
    let mut fit = RoundFit {
        coefficient: 2.0,
        width: [3.0, 2.0],
        width_below: 0.5,
        slenderness_exponent: 0.2,
        gap: None,
    };
    // β = 0.4 and γ = 15.
    let plain = 2.0 * 1.48 / 0.8 * math::powf(15.0, 0.2);
    near(fit.value(0.12, CHORD).unwrap(), plain, 1e-12);
    let mut gap = GapFit {
        gap: 0.04,
        slenderness: [0.5, 1.0],
        constant: 1.5,
        power: [2.0, 0.5],
        exponential: [0.3, 0.25],
    };
    fit.gap = Some(gap);
    let below = 1.5 + 2.0 * 2.0 + 0.3 * math::exp(1.0);
    near(
        fit.value(0.12, CHORD).unwrap(),
        plain * (1.0 + 7.5 / below),
        1e-12,
    );
    gap.gap = -0.04;
    fit.gap = Some(gap);
    let error = fit.value(0.12, CHORD).unwrap_err();
    assert!(error.message.contains("overlap"), "{}", error.message);
    // A straight line, a circle, and both at once: 0.3/u + 0.16/u² = 1.
    near(interaction([0.3, 0.4], [1.0, 1.0]).unwrap(), 0.7, 1e-12);
    near(interaction([0.3, 0.4], [2.0, 2.0]).unwrap(), 0.5, 1e-12);
    let mixed = (0.3 + math::sqrt(0.09 + 0.64)) / 2.0;
    near(interaction([0.3, 0.4], [1.0, 2.0]).unwrap(), mixed, 1e-12);
    assert_eq!(interaction([0.0; 3], [1.0; 3]).unwrap(), 0.0);
}

/// The form holds the two families of a guide for K joints with a gap, and gives the values that it
/// writes for two gaps (CIDECT, Design Guide 1, 2nd edition, table A2, with two figures).
#[test]
fn the_form_of_the_gap_gives_a_published_table() {
    let gap = |t: f64, first: bool| GapFit {
        gap: t * CHORD[1],
        slenderness: if first { [1.0, 0.0] } else { [0.024, 1.2] },
        constant: if first { 1.2 } else { 1.0 },
        power: if first { [1.0, 0.8] } else { [0.0, 1.0] },
        exponential: if first {
            [0.0, 0.0]
        } else {
            [math::exp(-1.33), 0.5]
        },
    };
    let value = |coefficient: f64, gap: GapFit| {
        let fit = RoundFit {
            coefficient,
            width: [0.0, 1.0],
            width_below: 0.0,
            slenderness_exponent: 0.0,
            gap: Some(gap),
        };
        fit.value(0.12, CHORD).unwrap()
    };
    assert!((value(1.65, gap(0.0, true)) - 3.0).abs() < 0.05);
    assert!((value(1.65, gap(2.0, true)) - 2.2).abs() < 0.05);
    let slender = math::powf(15.0, 1.2);
    for (g, table) in [(0.0, 0.019), (2.0, 0.014)] {
        let found = (value(1.0, gap(g, false)) - 1.0) / slender;
        assert!((found - table).abs() < 5e-4, "{found} is not {table}");
    }
}

/// Published example: 140 × 140 × 4 on 150 × 150 × 5, both on a chord of 200 × 200 × 8, with one
/// half of overlap, and a coefficient of 10 for the effective widths (CIDECT, Design Guide 3, 2nd
/// edition, page 59). It gives 0.80 of both branches, with two figures.
#[test]
fn an_overlap_gives_the_published_example() {
    let angle = PI / 4.0;
    let one = |size: f64, thickness: f64, effective: f64| OverlapBranch {
        size: [size, size],
        round: false,
        thickness,
        angle,
        stress: 355e6,
        effective,
    };
    let (top, below) = (one(0.14, 0.004, 0.112), one(0.15, 0.005, 0.15 * 0.64));
    let mut joint = Overlap {
        branches: [top, below],
        over: 0,
        length: 0.07 / math::sin(angle),
        between: 0.14 * 10.0 / 30.0 * 1.25,
        full_sides: 0.5,
        full_width: 1.0,
    };
    near(joint.ratio(), 0.5, 1e-12);
    let [first, second] = joint.strengths().unwrap();
    let whole = [0.544 * 0.004 * 355e6, 0.58 * 0.005 * 355e6];
    near(first / whole[0], 0.80, 5e-3);
    near(second / whole[1], first / whole[0], 1e-12);
    near(
        first,
        (0.28 + 0.112 + 0.14 / 2.4 - 0.016) * 0.004 * 355e6,
        1e-12,
    );
    // The other order is the same joint seen from behind.
    joint.branches = [below, top];
    joint.over = 1;
    assert_eq!(joint.strengths().unwrap(), [second, first]);
    // Below one half, the sides work in proportion.
    joint.length *= 0.6;
    let [_, less] = joint.strengths().unwrap();
    near(first - less, 0.28 * 0.4 * 0.004 * 355e6, 1e-9);
    // Along the chord: the sides in sight, and the walls across.
    let shear = joint.seam([200e6, 100e6], 2.0).unwrap();
    let hand = 0.004 * 100e6 * (0.7 * 0.28 + 0.112) + 0.005 * 200e6 * (0.3 + 2.0 * 0.096);
    near(shear, hand / math::sin(angle), 1e-9);
}

#[test]
fn a_round_branch_that_works_whole_is_its_own_tube() {
    let one = OverlapBranch {
        size: [0.1, 0.1],
        round: true,
        thickness: 0.005,
        angle: PI / 3.0,
        stress: 300e6,
        effective: 0.1,
    };
    let foot = 0.1 / math::sin(PI / 3.0);
    let mut joint = Overlap {
        branches: [
            one,
            OverlapBranch {
                angle: 2.0 * PI / 3.0,
                ..one
            },
        ],
        over: 1,
        length: foot / 2.0,
        between: 0.1,
        full_sides: 0.5,
        full_width: 1.0,
    };
    let tube = PI * 0.095 * 0.005 * 300e6;
    let [a, b] = joint.strengths().unwrap();
    near(a, tube, 1e-12);
    near(b, tube, 1e-12);
    // A push and a pull leave a couple, and equal ones a force.
    let sin = math::sin(PI / 3.0);
    let [force, moment] = joint.on_face([-60e3, 60e3]).unwrap();
    assert!(force.abs() < 1e-9);
    near(moment, 60e3 * sin * foot / 2.0, 1e-12);
    near(joint.on_face([60e3, 60e3]).unwrap()[0], 120e3 * sin, 1e-12);
    // All of it on the other: the chord only holds the one below.
    joint.length = foot;
    let hand = PI / 4.0 * (0.2 + 0.1 + 0.1) * 0.005 * 150e6 / sin;
    near(joint.seam([150e6; 2], 2.0).unwrap(), hand, 1e-9);
    joint.length = 1.01 * foot;
    assert!(joint.check().unwrap_err().message.contains("longer"));
}
