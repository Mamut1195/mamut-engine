//! Walls held by floors, and what an earthquake adds on a basement: formulas of beams, and the
//! forces that each author gives.
use engine_core::math;
use engine_geo::earth_pressure::basement::{candia_sitar, ostadan, seed_whitman, wood};
use engine_geo::earth_pressure::*;
use engine_geo::retaining::propped::*;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1.0),
        "{actual} vs {expected}"
    );
}

fn wall(pieces: &[[f64; 2]], supports: &[f64], fixed_foot: bool) -> Propped {
    Propped {
        pieces: pieces.to_vec(),
        supports: supports.to_vec(),
        fixed_foot,
    }
}

fn on(pressure: &Distribution) -> [Pressing<'_>; 1] {
    [Pressing {
        pressure,
        depth: 0.0,
        factor: 1.0,
    }]
}

/// Triangle of 60 kPa at the foot of 5 m, fixed there and held at the top: wL/10, wL²/15, and
/// wL²/(15√5) at L/√5.
#[test]
fn a_triangle_on_a_fixed_foot() {
    let load = Distribution::linear(5.0, 0.0, 60e3).unwrap();
    let found = wall(&[[5.0, 0.3]], &[0.0], true);
    let found = found.solve(&on(&load), &[0.0]).unwrap();
    close(found.reactions[0], 30e3, 1e-11);
    close(found.foot, 120e3, 1e-11);
    let span = found.spans().unwrap()[0];
    close(span.back.value, 100e3, 1e-11);
    close(span.back.depth, 5.0, 1e-12);
    close(span.front.value, -100e3 / math::sqrt(5.0), 1e-9);
    close(span.front.depth, math::sqrt(5.0), 1e-6);
    close(span.shear.value, 120e3, 1e-11);
}

/// Two equal spans on a foot that turns: 3/8, 10/8 and 3/8 of wL, and wL²/8 over the floor. The
/// joint of the pieces is that of the floor but for rounding.
#[test]
fn two_spans_and_a_joint_at_the_floor() {
    let load = Distribution::linear(0.6, 1e3, 1e3).unwrap();
    let pieces = [[0.1, 0.2], [0.2, 0.2], [0.3, 0.2]];
    let found = wall(&pieces, &[0.0, 0.3], false);
    let found = found.solve(&on(&load), &[0.0; 2]).unwrap();
    close(found.reactions[0], 0.375 * 300.0, 1e-9);
    close(found.reactions[1], 1.25 * 300.0, 1e-9);
    close(found.foot, 0.375 * 300.0, 1e-9);
    let spans = found.spans().unwrap();
    assert_eq!(spans.len(), 2);
    for span in &spans {
        close(span.back.value, 90.0 / 8.0, 1e-9);
        close(span.front.value, -9.0 / 128.0 * 90.0, 1e-9);
        close(span.shear.value.abs(), 0.625 * 300.0, 1e-9);
    }
}

/// Lower half twice as thick: the reaction from ∫M·ζ/I = 0, by hand.
#[test]
fn a_thicker_foot_takes_more() {
    let load = Distribution::linear(4.0, 10e3, 10e3).unwrap();
    let found = wall(&[[2.0, 0.2], [2.0, 0.4]], &[0.0], true);
    let found = found.solve(&on(&load), &[0.0]).unwrap();
    let (thin, thick) = (1.0, 8.0);
    let top = 16.0 / 4.0 / thin + (256.0 - 16.0) / 4.0 / thick;
    let under = 8.0 / 3.0 / thin + (64.0 - 8.0) / 3.0 / thick;
    close(found.reactions[0], 5e3 * top / under, 1e-10);
}

/// A couple at the top of a wall pinned at both ends falls in a line to the foot; a pressure that
/// starts at 1 m leaves the part above without load.
#[test]
fn a_couple_and_a_lower_surface() {
    let none = Distribution::linear(4.0, 0.0, 0.0).unwrap();
    let pinned = wall(&[[4.0, 0.3]], &[0.0], false);
    let found = pinned.solve(&on(&none), &[8e3]).unwrap();
    close(found.at(1.0).unwrap().moment, 6e3, 1e-11);
    close(found.reactions[0], 2e3, 1e-11);
    let load = Distribution::linear(3.0, 6e3, 6e3).unwrap();
    let low = [Pressing {
        pressure: &load,
        depth: 1.0,
        factor: 2.0,
    }];
    let found = pinned.solve(&low, &[0.0]).unwrap();
    close(found.reactions[0], 36e3 * 1.5 / 4.0, 1e-11);
    for bad in [
        wall(&[[4.0, 0.3]], &[], false),
        wall(&[[4.0, 0.3]], &[4.0], true),
    ] {
        let couples = vec![0.0; bad.supports.len()];
        assert_eq!(bad.solve(&low, &couples).unwrap_err().code, "ENG-E-0010");
    }
}

/// Force and place of each method for 6 m of soil of 20 kN/m³ and 0.3 g.
#[test]
fn earthquake_by_author() {
    let whole = 0.3 * 20e3 * 36.0;
    let check = |found: Distribution, force: f64, height: f64| {
        let cut = found.resultant().unwrap();
        close(cut.force, force, 1e-9);
        close(cut.arm().unwrap(), height, 1e-3);
    };
    check(wood(6.0, 20e3, 0.3).unwrap(), whole, 3.6);
    check(
        seed_whitman(6.0, 20e3, 0.3, 0.6).unwrap(),
        0.375 * whole,
        3.6,
    );
    check(candia_sitar(6.0, 20e3, 0.3).unwrap(), 0.34 * whole, 2.0);
    // Ψ = 1.897 for ν = 1/3 and the area 0.744, as published; first moment, by hand.
    let c = [-0.0015, 5.05, -15.84, 28.25, -24.59, 8.14];
    let sum = |more: usize| -> f64 { c.iter().zip(1 + more..).map(|(c, k)| c / k as f64).sum() };
    close(sum(0), 0.744, 2e-3);
    let found = ostadan(6.0, 20e3, 0.3, 1.0 / 3.0).unwrap();
    let force = found.resultant().unwrap().force;
    close(force / (0.5 * whole), 1.897, 1e-3);
    check(found, force, 6.0 * sum(1) / sum(0));
}
