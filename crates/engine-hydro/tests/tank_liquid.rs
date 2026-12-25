//! Liquid of tanks in an earthquake, and elevated tanks.
use engine_hydro::tank::*;
use std::f64::consts::PI;

const FOOT: f64 = 0.3048;

fn near(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance, "{a} against {b}");
}

fn basin(plan: BasinPlan, depth: f64) -> Basin {
    Basin {
        plan,
        depth,
        density: 1025.0,
        gravity: 9.81,
    }
}

const PLANS: [BasinPlan; 2] = [
    BasinPlan::Rectangular {
        length: 8.0,
        width: 3.0,
    },
    BasinPlan::Circular { radius: 4.0 },
];

/// Simpson with nodes that crowd at both ends, where the pressure has steep slopes.
fn integral(length: f64, f: impl Fn(f64) -> f64) -> f64 {
    let n = 400;
    let g = |i: i32| {
        let u = f64::from(i) / f64::from(n);
        let x = length * u * u * u * (10.0 - 15.0 * u + 6.0 * u * u);
        f(x) * length * 30.0 * u * u * (1.0 - u) * (1.0 - u)
    };
    (0..n)
        .map(|i| match i {
            0 => g(0),
            i if i % 2 == 1 => 4.0 * g(i),
            i => 2.0 * g(i),
        })
        .sum::<f64>()
        / (3.0 * f64::from(n))
}

/// Force and moments that a pressure gives, as mass and heights for 1 m/s².
fn resultant(b: &Basin, wall: impl Fn(f64) -> f64, floor: impl Fn(f64) -> f64) -> [f64; 3] {
    // Both walls, or the ring with cos²φ. The floor pressure is even in its moment.
    let (around, reach) = match b.plan {
        BasinPlan::Rectangular { length, width } => (2.0 * width, length / 2.0),
        BasinPlan::Circular { radius } => (PI * radius, radius),
    };
    let across = |x: f64| match b.plan {
        BasinPlan::Rectangular { width, .. } => 2.0 * width * x,
        BasinPlan::Circular { .. } => PI * x * x,
    };
    let force = around * integral(b.depth, &wall);
    let walls = around * integral(b.depth, |d| wall(d) * (b.depth - d));
    let bottom = integral(reach, |x| floor(x) * across(x));
    [force, walls / force, (walls + bottom) / force]
}

#[test]
fn pressures_add_up_to_the_masses_and_heights() {
    // The masses come from sums over the sloshing modes and the impulsive pressure on the wall
    // from another series, so this compares two solutions.
    for plan in PLANS {
        for depth in [0.4, 3.0, 4.0, 14.0] {
            let b = basin(plan, depth);
            let p = Potential::new(&b).unwrap();
            let i = resultant(
                &b,
                |d| p.wall_pressure(1.0, d).unwrap(),
                |x| p.floor_pressure(1.0, x).unwrap(),
            );
            let e = p.impulsive;
            near(i[0] / e.mass, 1.0, 2e-6);
            near(i[1] / e.height_walls, 1.0, 2e-6);
            near(i[2] / e.height_with_floor, 1.0, 2e-5);
            for n in [1, 3] {
                let m = p.mode(n).unwrap();
                let c = resultant(
                    &b,
                    |d| m.wall_pressure(1.0, d).unwrap(),
                    |x| m.floor_pressure(1.0, x).unwrap(),
                );
                near(c[0] / m.lumped.mass, 1.0, 1e-6);
                near(c[1] / m.lumped.height_walls, 1.0, 1e-6);
                near(c[2] / m.lumped.height_with_floor, 1.0, 1e-6);
            }
            // If the surface had no time to move, all the pressures together are ρ·a·x.
            let depth = 0.6 * depth;
            let all: f64 = (1..=300)
                .map(|n| p.mode(n).unwrap().wall_pressure(1.0, depth).unwrap())
                .sum();
            near(
                (all + p.wall_pressure(1.0, depth).unwrap()) / (1025.0 * 4.0),
                1.0,
                1e-6,
            );
        }
    }
}

#[test]
fn known_limits_of_the_exact_solution() {
    // Circular modes: roots of J₁'. Shallow liquid: 8/π² and 2/(λ² − 1) of the mass in the first
    // mode. Deep liquid: ω² = g·k.
    let circle = Potential::new(&basin(PLANS[1], 400.0)).unwrap();
    for (n, root) in [
        (1, 1.841_183_781_340_659),
        (2, 5.331_442_773_525_033),
        (3, 8.536_316_366_346_286),
        (4, 11.706_004_902_592_064),
    ] {
        let omega = 2.0 * PI / circle.mode(n).unwrap().lumped.period;
        near(omega * omega * 4.0 / 9.81 / root, 1.0, 1e-13);
    }
    let b = basin(PLANS[0], 0.04);
    let shallow = Potential::new(&b).unwrap();
    let first = shallow.mode(1).unwrap();
    near(first.lumped.mass / b.mass(), 8.0 / (PI * PI), 1e-4);
    // Long wave: the tank is half a wave long, and the depth lengthens the period by (k·h)²/6.
    let long = 16.0 / engine_core::math::sqrt(9.81 * 0.04);
    let kh = PI / 8.0 * 0.04;
    near(first.lumped.period / long, 1.0 + kh * kh / 6.0, 1e-7);
    // Impulsive force of a very long tank: 14·ζ(3)/π³ of ρ·a·h² on each wall.
    near(
        shallow.impulsive.mass / (1025.0 * 3.0 * 2.0 * 0.04 * 0.04),
        7.0 * 1.202_056_903_159_594 / (PI * PI * PI) * 2.0,
        1e-9,
    );
    // Wave of the first mode: 8/π² of half the length for 1 g.
    near(
        first.wave_height(9.81).unwrap(),
        4.0 * 8.0 / (PI * PI),
        1e-12,
    );
    assert!(shallow.mode(0).is_err());
    assert!(Potential::new(&basin(PLANS[0], 0.039)).is_err());
}

#[test]
fn housner_against_the_exact_solution() {
    // The differences that the documentation of `housner` states.
    let mut ranges = [[[f64::INFINITY, 0.0_f64]; 3]; 2];
    for (range, plan) in ranges.iter_mut().zip(PLANS) {
        for i in 0..=80 {
            // From 0.01 to 100 times half the length.
            let depth = 4.0 * engine_core::math::powf(10.0, -2.0 + f64::from(i) / 20.0);
            let b = basin(plan, depth);
            let (h, p) = (housner(&b).unwrap(), Potential::new(&b).unwrap());
            let first = p.mode(1).unwrap().lumped;
            let values = [
                h.impulsive.mass / p.impulsive.mass,
                h.convective.mass / first.mass,
                (h.impulsive.mass + h.convective.mass) / b.mass(),
            ];
            for (r, v) in range.iter_mut().zip(values) {
                *r = [r[0].min(v), r[1].max(v)];
            }
            near(h.convective.period / first.period, 1.0, 0.007);
            near(h.convective.height_walls / first.height_walls, 1.0, 0.003);
        }
    }
    let expected = [
        [[1.005, 1.107], [1.021, 1.029], [0.838, 1.079]],
        [[0.958, 1.072], [1.007, 1.012], [0.849, 1.058]],
    ];
    for (r, e) in ranges.iter().flatten().zip(expected.iter().flatten()) {
        assert!(
            r[0] >= e[0] && r[1] <= e[1] && r[0] < e[0] + 0.004 && r[1] > e[1] - 0.004,
            "{r:?} against {e:?}"
        );
    }
}

#[test]
fn housner_pressures_add_up_to_his_masses() {
    for depth in [1.0, 5.0] {
        let b = basin(PLANS[0], depth);
        let h = housner(&b).unwrap();
        let i = resultant(
            &b,
            |d| h.impulsive_wall(1.0, d).unwrap(),
            |x| h.impulsive_floor(1.0, x).unwrap(),
        );
        let e = h.impulsive;
        near(i[0] / e.mass, 1.0, 1e-6);
        near(i[1] / e.height_walls, 1.0, 1e-6);
        near(i[2] / e.height_with_floor, 1.0, 1e-6);
        let c = resultant(
            &b,
            |d| h.convective_wall(1.0, d).unwrap(),
            |x| h.convective_floor(1.0, x).unwrap(),
        );
        let e = h.convective;
        near(c[0] / e.mass, 1.0, 1e-6);
        near(c[1] / e.height_walls, 1.0, 1e-6);
        near(c[2] / e.height_with_floor, 1.0, 1e-6);
    }
    // In a circle, around the ring with (3 − cos²φ)·cos φ/2.
    let b = basin(PLANS[1], 5.0);
    let h = housner(&b).unwrap();
    let force = integral(5.0, |d| h.convective_wall(1.0, d).unwrap())
        * integral(2.0 * PI, |a| {
            let c = engine_core::math::cos(a);
            (3.0 - c * c) * c / 2.0 * c * 4.0
        });
    near(force / h.convective.mass, 1.0, 1e-6);
}

#[test]
fn examples_of_housner_1963() {
    // Tank 50 ft long and 10 ft deep: period 6 s; with 1.9 ft of the mass, a wave of 1.5 ft.
    let b = Basin {
        plan: BasinPlan::Rectangular {
            length: 50.0 * FOOT,
            width: 1.0,
        },
        depth: 10.0 * FOOT,
        density: 1000.0,
        gravity: 32.2 * FOOT,
    };
    let period = housner(&b).unwrap().convective.period;
    // He prints it without decimals.
    near(period, 6.0, 0.5);
    let wave = housner_wave_height(&b, 1.9 * FOOT, period).unwrap();
    near(wave / FOOT, 1.5, 0.03);
    assert!(housner_wave_height(&b, 60.0, period).is_err());
    // Half-full round tank, R = 20 ft and h = 13.3 ft: 4.0 s.
    let round = Basin {
        plan: BasinPlan::Circular {
            radius: 20.0 * FOOT,
        },
        depth: 13.3 * FOOT,
        ..b
    };
    near(housner(&round).unwrap().convective.period, 4.0, 0.06);
    // Elevated tank: 4.2 s and 1.1 s, and in the first mode the tank moves 0.09 of the water.
    let g = 32.2;
    let tank = TwoMass {
        lower_mass: 800e3 / g,
        support_stiffness: 700e3,
        convective_mass: 800e3 / g,
        convective_stiffness: 62e3,
    };
    let [slow, fast] = tank.modes().unwrap();
    near(slow.period, 4.2, 0.05);
    near(fast.period, 1.1, 0.05);
    near(slow.shape[0] / slow.shape[1], 0.09, 0.005);
}

#[test]
fn example_of_a_ground_supported_tank() {
    // IITK-GSDMA, example 4: 12 m across and 8.84 m deep, whose ratio it prints as 0.74.
    let b = Basin {
        plan: BasinPlan::Circular { radius: 6.0 },
        depth: 8.84,
        density: 1000.0,
        gravity: 9.81,
    };
    let h = housner(&b).unwrap();
    let (m, d) = (b.mass(), b.depth);
    near(h.impulsive.mass / m, 0.703, 0.003);
    near(h.impulsive.height_walls / d, 0.375, 1e-12);
    near(h.impulsive.height_with_floor / d, 0.587, 0.003);
    near(h.convective.mass / m, 0.309, 0.001);
    near(h.convective.height_walls / d, 0.677, 0.002);
    near(h.convective.height_with_floor / d, 0.727, 0.002);
    near(h.convective.period, 3.64, 0.01);
    let foot = h.impulsive_wall(0.38 * 9.81, d).unwrap();
    near(foot / 23.73e3, 1.0, 0.01);
    let crest = h.convective_wall(0.05 * 9.81, 0.0).unwrap();
    near(crest / 2.22e3, 1.0, 0.01);
}

#[test]
fn elevated_modes_split_the_masses() {
    let tank = TwoMass {
        lower_mass: 3e5,
        support_stiffness: 2e7,
        convective_mass: 9e4,
        convective_stiffness: 4e5,
    };
    let modes = tank.modes().unwrap();
    let mut shear = 0.0;
    for m in &modes {
        // K·φ = ω²·M·φ, row by row.
        let square = (2.0 * PI / m.period) * (2.0 * PI / m.period);
        let [x0, x1] = m.shape;
        near((2.04e7 * x0 - 4e5 * x1) / (square * 3e5 * x0), 1.0, 1e-9);
        near(4e5 * (x1 - x0) / (square * 9e4 * x1), 1.0, 1e-9);
        let forces = tank.forces(m, 2.0).unwrap();
        near(forces[0] + forces[1], 2.0 * m.effective_mass, 1e-6);
        shear += m.effective_mass;
    }
    near(shear, 3.9e5, 1e-6);
    for i in 0..2 {
        near(modes[0].shape[i] + modes[1].shape[i], 1.0, 1e-12);
    }
    assert!(modes[0].period > modes[1].period);
}
