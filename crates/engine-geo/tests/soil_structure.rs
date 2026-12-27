//! Ground that shakes under a footing against an example of NIST GCR 12-917-21, and a structure on
//! it against the exact solution of its mass, springs, and dashpots; see provenance/ENG-GEO-029.md.
use engine_core::math;
use engine_geo::base_springs::Base;
use engine_geo::soil_structure::{Direction, Oscillator};
use std::f64::consts::TAU;

fn close(found: f64, expected: f64, tolerance: f64) {
    assert!(
        (found - expected).abs() <= tolerance * expected.abs(),
        "{found} != {expected}"
    );
}

/// The mat of 11.6 by 25.6 m of the Walnut Creek building, Tables 7-11 and 7-13, at 0.66 s. The
/// table takes the slide at the surface; its factors for the depth and its damping are those of
/// 3.05 m, though the text says 4.3 m.
#[test]
fn mat_of_a_building() {
    let mat = |depth: f64, modulus: f64| Base {
        width_x: 25.6,
        width_y: 11.6,
        depth,
        shear_modulus: modulus,
        poisson: 0.33,
    };
    let at = |depth: f64, modulus: f64, velocity: f64| {
        mat(depth, modulus)
            .dynamic(modulus / (velocity * velocity), TAU / 0.66)
            .unwrap()
    };
    // The table has two or three digits.
    let slide = at(0.0, 469.4e6, 517.8);
    close(slide.reduced_frequency, 0.11, 0.04);
    close(slide.stiffness.x, 2.24e10, 0.005);
    close(slide.stiffness.y, 2.40e10, 0.005);
    close(slide.radiation.x, 0.057, 0.01);
    close(slide.radiation.y, 0.053, 0.01);
    let vertical = at(3.05, 376.4e6, 463.7);
    close(vertical.stiffness.z, 2.35e10 * 1.22, 0.007);
    close(vertical.radiation.z, 0.111, 0.005);
    let long = at(3.05, 371.6e6, 460.8);
    close(long.stiffness.rotation_x, 8.49e11 * 1.70, 0.005);
    assert!((long.radiation.rotation_x - 0.005).abs() < 0.0015);
    let short = at(3.05, 379.3e6, 465.5);
    close(short.stiffness.rotation_y, 2.78e12 * 1.54 * 0.99, 0.005);
    assert!((short.radiation.rotation_y - 0.002).abs() < 0.0005);

    // The axes follow the sides, and a slow motion finds the static springs.
    let turned = Base {
        width_x: 11.6,
        width_y: 25.6,
        ..mat(3.05, 379.3e6)
    };
    let turned = turned.dynamic(1750.0, 9.0).unwrap();
    let own = mat(3.05, 379.3e6).dynamic(1750.0, 9.0).unwrap();
    assert_eq!(turned.stiffness.rotation_x, own.stiffness.rotation_y);
    assert_eq!(turned.radiation.y, own.radiation.x);
    let slow = mat(3.05, 379.3e6).dynamic(1750.0, 1e-6).unwrap();
    let still = mat(3.05, 379.3e6).stiffness().unwrap();
    close(slow.stiffness.rotation_z, still.rotation_z, 1e-12);
    assert!(slow.radiation.z < 1e-7);
}

/// Hysteretic parts in series: `1/k̃ = 1/k(1+2iβ) + 1/kx(1+2iβx) + h²/kθ(1+2iβθ)`, whose real part
/// gives the period and whose phase, the damping.
#[test]
fn a_structure_on_its_ground() {
    let base = Base {
        width_x: 10.0,
        width_y: 16.0,
        depth: 0.0,
        shear_modulus: 30e6,
        poisson: 0.35,
    };
    let structure = Oscillator {
        mass: 1.2e6,
        stiffness: 1.2e6 * (TAU / 0.4) * (TAU / 0.4),
        height: 12.0,
        damping: 0.02,
        exponent: 2.0,
    };
    // The sum of the parts leaves out the products of two dampings, small where they are.
    for (direction, shear_modulus, period, damping) in [
        (Direction::X, 30e6, 0.01, 0.08),
        (Direction::Y, 30e6, 0.01, 0.08),
        (Direction::X, 600e6, 1e-3, 0.01),
        (Direction::Y, 600e6, 1e-3, 0.01),
    ] {
        let base = Base {
            shear_modulus,
            ..base
        };
        let found = structure.on(&base, 1800.0, 0.02, direction).unwrap();
        let ground = base.dynamic(1800.0, TAU / found.period).unwrap();
        let (k, b) = (ground.stiffness, ground.radiation);
        let (slide, turn) = match direction {
            Direction::X => ((k.x, b.x), (k.rotation_y, b.rotation_y)),
            Direction::Y => ((k.y, b.y), (k.rotation_x, b.rotation_x)),
        };
        let parts = [
            (structure.stiffness, 0.02),
            (slide.0, slide.1 + 0.02),
            (turn.0 / (12.0 * 12.0), turn.1 + 0.02),
        ];
        let (mut real, mut imaginary) = (0.0, 0.0);
        for (k, b) in parts {
            let size = k * (1.0 + 4.0 * b * b);
            real += 1.0 / size;
            imaginary -= 2.0 * b / size;
        }
        let stiffness = real / (real * real + imaginary * imaginary);
        close(found.period, TAU * math::sqrt(1.2e6 / stiffness), period);
        close(found.damping, -0.5 * imaginary / real, damping);
        close(found.period, 0.4 * found.lengthening, 1e-12);
        assert!(found.lengthening > 1.0);
    }
    // On rock nothing changes.
    let rock = Base {
        shear_modulus: 1e16,
        ..base
    };
    let found = structure.on(&rock, 2500.0, 0.05, Direction::X).unwrap();
    close(found.period, 0.4, 1e-7);
    close(found.damping, 0.02, 1e-6);
    for (density, soil) in [(0.0, 0.02), (1800.0, 5.0)] {
        let error = structure.on(&base, density, soil, Direction::X);
        assert_eq!(error.unwrap_err().code, "ENG-E-0010");
    }
}
