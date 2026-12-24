//! Static stiffness of a rigid rectangular footing on an elastic half space.
//!
//! Expected values: arithmetic by hand, the exact rigid disc, the numerical solutions that
//! Gazetas (1983) collects, and the independent expressions of Gazetas (1991); see
//! provenance/ENG-GEO-013.md.
use engine_core::math;
use engine_core::Real;
use engine_geo::base_springs::{Base, Stiffness};
use std::f64::consts::PI;

fn base(width_x: Real, width_y: Real, depth: Real) -> Base {
    Base {
        width_x,
        width_y,
        depth,
        shear_modulus: 1.0,
        poisson: 0.3,
    }
}

fn all(k: Stiffness) -> [Real; 6] {
    [k.x, k.y, k.z, k.rotation_x, k.rotation_y, k.rotation_z]
}

fn close(actual: Real, expected: Real, tolerance: Real) {
    assert!(
        (actual / expected - 1.0).abs() <= tolerance,
        "actual {actual}, expected {expected}, relative tolerance {tolerance}"
    );
}

/// Exact stiffness of rigid discs with the area of the rectangle, and with its moment of
/// inertia about each axis: `[x, y, z, rotation_x, rotation_y, rotation_z]` for G = 1.
fn discs(width_x: Real, width_y: Real, nu: Real) -> [Real; 6] {
    let radius = math::sqrt(width_x * width_y / PI);
    // π r⁴ / 4 = I about a diameter, π r⁴ / 2 about the centre.
    let cubed = |fourth: Real| math::powf(fourth, 0.75);
    let inertia_x = width_x * width_y * width_y * width_y / 12.0;
    let inertia_y = width_y * width_x * width_x * width_x / 12.0;
    let sway = 8.0 * radius / (2.0 - nu);
    let rock = |inertia: Real| 8.0 * cubed(4.0 * inertia / PI) / (3.0 * (1.0 - nu));
    [
        sway,
        sway,
        4.0 * radius / (1.0 - nu),
        rock(inertia_x),
        rock(inertia_y),
        16.0 / 3.0 * cubed(2.0 * (inertia_x + inertia_y) / PI),
    ]
}

#[test]
fn rectangle_of_ratio_four_by_hand() {
    // B = 0.5 m, L = 2 m, D = 0.5 m, G = 8 MPa, ν = 0.25; long side along y.
    let k = Base {
        width_x: 1.0,
        width_y: 4.0,
        depth: 0.5,
        shear_modulus: 8e6,
        poisson: 0.25,
    }
    .stiffness()
    .unwrap();
    // 4^0.75 = 2.828427, 4^0.65 = 2.462289, 4^2.4 = 27.857618, 4^2.45 = 29.857056; D/B = 1.
    // G B = 4e6 N/m, G B³ = 1e6 N·m; factors of depth 1.3125, 1.598, 2.367816, 2.006242, 2.63.
    let digits = 1e-6;
    close(k.z, 4e6 / 0.75 * 10.368_124 * 1.3125, digits);
    close(k.y, 4e6 / 1.75 * 19.143_565 * 1.598, digits);
    close(k.x, 4e6 / 1.75 * 21.543_565 * 1.598, digits);
    // The long side is y: turning about y is easy and about x is hard.
    close(k.rotation_y, 1e6 / 0.75 * 13.6 * 2.367_816, digits);
    close(k.rotation_x, 1e6 / 0.75 * 104.178_915 * 2.006_242, digits);
    close(k.rotation_z, 1e6 * 130.952_488 * 2.63, digits);
}

#[test]
fn square_against_the_rigid_disc() {
    // The numerical solutions for a square differ from the disc by up to 5.2 %.
    let k = all(base(3.0, 3.0, 0.0).stiffness().unwrap());
    for (square, disc) in k.into_iter().zip(discs(3.0, 3.0, 0.3)) {
        close(square, disc, 0.05);
    }
    assert_eq!((k[0], k[3]), (k[1], k[4]));
}

#[test]
fn rectangles_against_published_numerical_solutions() {
    // Gazetas (1983), Table 2, columns of Dominguez et al. (1978): stiffness over that of the
    // discs, for L/B = 1, 2, 4, with x along the long side.
    let table = [
        (1.0, [1.035, 1.035, 1.052, 0.965, 0.965, 0.950]),
        (2.0, [1.044, 1.105, 1.063, 1.039, 1.031, 1.000]),
        (4.0, [1.085, 1.221, 1.107, 1.117, 1.140, 1.166]),
    ];
    for (ratio, factors) in table {
        let k = all(base(2.0 * ratio, 2.0, 0.0).stiffness().unwrap());
        let discs = discs(2.0 * ratio, 2.0, 0.3);
        for ((k, disc), factor) in k.into_iter().zip(discs).zip(factors) {
            close(k, disc * factor, 0.11);
        }
    }
}

#[test]
fn depth_against_other_published_expressions() {
    // Gazetas (1991), Table 2, sides in contact over the full depth d = D, in half sides.
    for (long, depth) in [(1.0, 0.5), (1.0, 1.0), (2.0, 0.5), (2.0, 1.0), (4.0, 0.5)] {
        let short_over_long: Real = 1.0 / long;
        let contact = 4.0 * (1.0 + long) * depth;
        let vertical = (1.0 + depth / 21.0 * (1.0 + 1.3 * short_over_long))
            * (1.0 + 0.2 * math::powf(contact / (4.0 * long), 2.0 / 3.0));
        let sway = (1.0 + 0.15 * math::sqrt(depth))
            * (1.0 + 0.52 * math::powf(0.5 * depth * contact / (long * long), 0.4));
        let about_long = 1.0 + 1.26 * depth * (1.0 + depth * math::sqrt(short_over_long));
        let relative = depth / long;
        let about_short =
            1.0 + 0.92 * math::powf(relative, 0.6) * (1.5 + math::powf(relative, 1.9));
        let deep = all(base(2.0 * long, 2.0, depth).stiffness().unwrap());
        let shallow = all(base(2.0 * long, 2.0, 0.0).stiffness().unwrap());
        for (i, factor) in [sway, sway, vertical, about_long, about_short]
            .into_iter()
            .enumerate()
        {
            close(deep[i] / shallow[i], factor, 0.15);
        }
    }
}

#[test]
fn swapping_the_sides_swaps_the_axes() {
    for depth in [0.0, 1.3] {
        let k = base(3.5, 2.0, depth).stiffness().unwrap();
        let swapped = base(2.0, 3.5, depth).stiffness().unwrap();
        assert_eq!((k.x, k.y, k.z), (swapped.y, swapped.x, swapped.z));
        assert_eq!(
            (k.rotation_x, k.rotation_y, k.rotation_z),
            (swapped.rotation_y, swapped.rotation_x, swapped.rotation_z)
        );
        // x along the long side: easier to turn about it, and to push along it.
        assert!(k.rotation_x < k.rotation_y);
        assert!(k.x < k.y);
    }
}

#[test]
fn stiffness_starts_at_the_surface_value_and_grows_with_the_depth() {
    let mut previous = all(base(3.0, 2.0, 0.0).stiffness().unwrap());
    // Half sides 1 m and 1.5 m, ν = 0.3: 3.2 · 1.5 + 0.8 = 5.6.
    close(previous[3], 5.6 / 0.7, 1e-14);
    for (nearly, surface) in all(base(3.0, 2.0, 1e-12).stiffness().unwrap())
        .into_iter()
        .zip(previous)
    {
        close(nearly, surface, 1e-8);
    }
    for depth in [0.2, 1.0, 3.0] {
        let k = all(base(3.0, 2.0, depth).stiffness().unwrap());
        assert!(k
            .iter()
            .zip(previous)
            .all(|(deep, shallow)| *deep > shallow));
        previous = k;
    }
}

#[test]
fn units_scale() {
    // Twice the size: twice the force per metre, eight times the moment per radian.
    let small = all(base(3.0, 2.0, 0.7).stiffness().unwrap());
    let large = all(base(6.0, 4.0, 1.4).stiffness().unwrap());
    for i in 0..6 {
        close(large[i], small[i] * if i < 3 { 2.0 } else { 8.0 }, 1e-14);
    }
}

#[test]
fn every_error() {
    let good = base(3.0, 2.0, 1.0);
    let code = |base: Base| base.stiffness().unwrap_err().code;
    for bad in [0.0, -1.0] {
        assert_eq!(
            code(Base {
                width_x: bad,
                ..good
            }),
            "ENG-E-0010"
        );
        assert_eq!(
            code(Base {
                width_y: bad,
                ..good
            }),
            "ENG-E-0010"
        );
        assert_eq!(
            code(Base {
                shear_modulus: bad,
                ..good
            }),
            "ENG-E-0010"
        );
    }
    assert_eq!(
        code(Base {
            depth: -1e-9,
            ..good
        }),
        "ENG-E-0010"
    );
    assert_eq!(
        code(Base {
            poisson: -1e-9,
            ..good
        }),
        "ENG-E-0010"
    );
    assert_eq!(
        code(Base {
            poisson: 0.500_001,
            ..good
        }),
        "ENG-E-0010"
    );
    for poisson in [0.0, 0.5] {
        assert!(Base { poisson, ..good }.stiffness().is_ok());
    }
    for bad in [Real::NAN, Real::INFINITY] {
        assert_eq!(
            code(Base {
                width_x: bad,
                ..good
            }),
            "ENG-E-0008"
        );
        assert_eq!(
            code(Base {
                width_y: bad,
                ..good
            }),
            "ENG-E-0008"
        );
        assert_eq!(code(Base { depth: bad, ..good }), "ENG-E-0008");
        assert_eq!(
            code(Base {
                shear_modulus: bad,
                ..good
            }),
            "ENG-E-0008"
        );
        assert_eq!(
            code(Base {
                poisson: bad,
                ..good
            }),
            "ENG-E-0008"
        );
    }
    // The result overflows.
    assert_eq!(
        code(Base {
            shear_modulus: 1e308,
            ..good
        }),
        "ENG-E-0008"
    );
}
