//! Janssen and Walker.
use engine_core::math;
use engine_hydro::silo::*;
use std::f64::consts::PI;

fn near(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance, "{a} against {b}");
}

fn silo(section: BinSection) -> Silo {
    Silo {
        section,
        unit_weight: 9e3,
        wall_friction: 0.45,
        lateral_ratio: 0.55,
        surcharge: 4e3,
    }
}

#[test]
fn bin_in_balance() {
    for (section, radius) in [
        (BinSection::circular(7.0).unwrap(), 1.75),
        (BinSection::rectangular(3.0, 5.0).unwrap(), 15.0 / 16.0),
    ] {
        near(section.hydraulic_radius(), radius, 1e-15);
        let s = silo(section);
        for z in [0.0, 1e-4, 0.3, 4.0, 25.0] {
            let p = s.at(z).unwrap();
            near(p.horizontal, 0.55 * p.vertical, 1e-9);
            near(p.friction, 0.45 * p.horizontal, 1e-9);
            // Weight and surcharge = bottom + walls, over the area.
            near(p.vertical + p.wall_force / radius, 4e3 + 9e3 * z, 1e-6);
            // dv/dz = γ − friction·U/A, and the force on the wall is the sum of the friction.
            let h = 1e-4;
            if z > h {
                let (a, b) = (s.at(z - h).unwrap(), s.at(z + h).unwrap());
                near(
                    (b.vertical - a.vertical) / (2.0 * h),
                    9e3 - p.friction / radius,
                    1e-3,
                );
                near((b.wall_force - a.wall_force) / (2.0 * h), p.friction, 1e-3);
            }
        }
    }
}

#[test]
fn bin_limits() {
    let section = BinSection::circular(7.0).unwrap();
    // Without friction it is a liquid times the lateral ratio, and so it is with very little.
    for mu in [0.0, 1e-13] {
        let p = Silo {
            wall_friction: mu,
            ..silo(section)
        }
        .at(12.0)
        .unwrap();
        near(p.vertical, 4e3 + 9e3 * 12.0, 1e-6);
        near(p.horizontal, 0.55 * p.vertical, 1e-6);
        near(p.wall_force, 0.0, 1e-6);
    }
    // At 1, 2 and 3 depths of reference, 63 %, 86 % and 95 % of the final pressure.
    let s = Silo {
        surcharge: 0.0,
        ..silo(section)
    };
    let reference = 1.75 / (0.45 * 0.55);
    for (n, part) in [(1.0, 0.63), (2.0, 0.86), (3.0, 0.95)] {
        let p = s.at(n * reference).unwrap().horizontal;
        near(p / (9e3 * 1.75 / 0.45), part, 0.005);
    }
    let factors = Factors {
        horizontal: 1.2,
        friction: 1.1,
        vertical: 1.0,
    };
    let (rest, flow) = (
        s.at(9.0).unwrap(),
        s.at(9.0).unwrap().times(&factors).unwrap(),
    );
    near(flow.horizontal, 1.2 * rest.horizontal, 1e-9);
    near(flow.wall_force, 1.1 * rest.wall_force, 1e-9);
    assert!(s.at(-1.0).is_err());
    assert!(BinSection::rectangular(3.0, 0.0).is_err());
}

fn hopper(shape: HopperShape, wall_ratio: f64) -> Hopper {
    Hopper {
        shape,
        height: 6.0,
        half_angle: 0.45,
        unit_weight: 9e3,
        wall_friction: 0.3,
        wall_ratio,
        top_stress: 70e3,
    }
}

#[test]
fn hopper_in_balance() {
    let tan = math::tan(0.45);
    let filling = walker_filling(0.45, 0.3).unwrap();
    // Exponent 1 too, where the formula has 0/0.
    let one = |m: f64| (1.0 + 1.0 / m) / (1.0 + 0.3 / tan);
    for (shape, m) in [
        (HopperShape::Conical, 2.0),
        (HopperShape::Square, 2.0),
        (HopperShape::Wedge, 1.0),
    ] {
        for ratio in [filling, 0.9, one(m), 2.4] {
            let hopper = hopper(shape, ratio);
            for x in [0.2, 1.0, 3.7, 5.9] {
                let h = 1e-4;
                let (a, p, b) = (
                    hopper.at(x - h).unwrap(),
                    hopper.at(x).unwrap(),
                    hopper.at(x + h).unwrap(),
                );
                near(p.normal, ratio * p.vertical, 1e-9);
                near(p.friction, 0.3 * p.normal, 1e-9);
                // x·dq/dx = m·(p + τ/tan β − q) − γ·x
                near(
                    x * (b.vertical - a.vertical) / (2.0 * h),
                    m * (p.normal + p.friction / tan - p.vertical) - 9e3 * x,
                    0.02,
                );
                // Vertical part of the wall pressures on a slice: perimeter × (p·tan β + τ).
                let r = x * tan;
                let around = match shape {
                    HopperShape::Conical => 2.0 * PI * r,
                    HopperShape::Square => 8.0 * r,
                    HopperShape::Wedge => 2.0,
                };
                near(
                    (a.wall_force - b.wall_force) / (2.0 * h),
                    around * (p.normal * tan + p.friction),
                    0.1,
                );
            }
            let top = hopper.at(6.0).unwrap();
            near(top.vertical, 70e3, 1e-9);
            near(top.wall_force, 0.0, 1e-6);
        }
        // After filling the stress grows as in a liquid.
        let p = hopper(shape, filling).at(2.0).unwrap();
        near(p.vertical, 70e3 + 9e3 * 4.0, 1e-6);
        assert!(hopper(shape, 0.9 * filling).at(2.0).is_err());
        assert!(hopper(shape, 1.0).at(6.1).is_err());
    }
}

#[test]
fn hopper_ratios() {
    // Rotter, figure 3.9: the least ratio for 30° and a friction of 0.3 is 0.659.
    near(walker_filling(PI / 6.0, 0.3).unwrap(), 0.659, 0.001);
    // Smooth vertical limit of the discharge: the passive ratio of Rankine.
    let phi = 0.6;
    near(
        walker_discharge(1e-9, 0.0, phi).unwrap(),
        (1.0 + math::sin(phi)) / (1.0 - math::sin(phi)),
        1e-6,
    );
    // By a circle of Mohr of mean 1 and radius sin φ: stress on the wall over that on the slice.
    let (beta, delta): (f64, f64) = (0.3, 0.35);
    let omega = math::asin(math::sin(delta) / math::sin(phi));
    let turn = delta + omega;
    let normal = 1.0 + math::sin(phi) * math::cos(turn);
    let shear = math::sin(phi) * math::sin(turn);
    near(shear / normal, math::tan(delta), 1e-12);
    let vertical = 1.0 - math::sin(phi) * math::cos(turn + 2.0 * beta);
    near(
        walker_discharge(beta, delta, phi).unwrap(),
        normal / vertical,
        1e-12,
    );
    assert!(walker_discharge(1.2, delta, phi).is_err());
    assert!(walker_discharge(beta, 0.7, phi).is_err());
    // Limit between steep and flat hoppers: tan β = (1 − K)/2μ.
    let limit = math::atan((1.0 - 0.5) / (2.0 * 0.4));
    near(
        mobilized_friction(limit - 0.01, 0.4, 0.5).unwrap(),
        0.4,
        0.0,
    );
    assert!(mobilized_friction(limit + 0.01, 0.4, 0.5).unwrap() < 0.4);
}

#[test]
fn worst_height_of_a_hopper() {
    let tan = math::tan(0.45);
    let filling = walker_filling(0.45, 0.3).unwrap();
    let one = (1.0 + 1.0 / 2.0) / (1.0 + 0.3 / tan);
    for ratio in [filling, 0.8, one, 2.4] {
        for top_stress in [0.0, 20e3, 200e3] {
            let h = Hopper {
                top_stress,
                ..hopper(HopperShape::Conical, ratio)
            };
            let found = h.at(h.worst_height(0.5).unwrap()).unwrap().vertical;
            let search = (0..=5500)
                .map(|i| h.at(0.5 + f64::from(i) * 1e-3).unwrap().vertical)
                .fold(0.0, f64::max);
            near(found / search, 1.0, 1e-6);
            assert!(found >= search * (1.0 - 1e-12));
        }
    }
}
