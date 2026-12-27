//! Whole connections: forces in balance, published examples, and springs.
use engine_connections::bracing::Gusset;
use engine_connections::components::*;
use engine_connections::panel::{Corner, Doubled, Doubler, Panel};
use engine_connections::shares::*;
use engine_connections::shear::{double_angle, plate_stress, Hinged};
use engine_connections::splice::{plates, splice};
use engine_connections::{Action, Axes};
use engine_core::math;
use engine_core::Real;
use std::f64::consts::PI;

fn close(a: Real, b: Real, tolerance: Real) {
    assert!((a - b).abs() <= tolerance, "{a} is not {b} ± {tolerance}");
}

fn zero(action: &Action, tolerance: Real) {
    let action = action.about([0.0, 0.0]);
    for value in action.force.iter().chain(&action.moment) {
        close(*value, 0.0, tolerance);
    }
}

#[test]
fn the_three_pieces_of_a_brace_connection_balance() {
    let gusset = Gusset {
        beam: 0.3,
        column: 0.18,
        along_beam: 0.35,
        along_column: 0.2,
    };
    for (brace, angle, shift) in [(1.1e6, 0.9, 0.0), (-7e5, 0.4, 90e3), (4e5, 1.3, -60e3)] {
        let f = gusset.uniform(brace, angle, shift).unwrap();
        let pull = Action::in_plane(
            [brace * math::sin(angle), brace * math::cos(angle)],
            [0.0, 0.0],
        );
        // Gusset: the brace pulls it, and beam and column answer.
        zero(&f.on_beam.plus(&f.on_column).plus(&pull.times(-1.0)), 1e-6);
        // Beam: the gusset, the column, and its own axial force.
        let axial = Action::in_plane([-pull.force[0], 0.0], [0.0, 0.0]);
        zero(
            &f.on_beam.plus(&f.beam_on_column.times(-1.0)).plus(&axial),
            1e-6,
        );
        // Column: the gusset, the beam, and its own axial force.
        let axial = Action::in_plane([0.0, -pull.force[1]], [0.0, 0.0]);
        zero(&f.on_column.plus(&f.beam_on_column).plus(&axial), 1e-6);
        close(f.on_beam.moment[2], shift * 0.35, 1e-9);
    }
}

#[test]
fn brace_forces_of_muir_and_of_the_aisc_example() {
    // Muir (2008): 100 kips at 55°, eb = 12, ec = 7, α = 14.375, β = 6.5 in.
    let gusset = Gusset {
        beam: 12.0,
        column: 7.0,
        along_beam: 14.375,
        along_column: 6.5,
    };
    let angle = 55.0 * PI / 180.0;
    let f = gusset.uniform(100.0, angle, 0.0).unwrap();
    close(f.on_column.force[0], 21.7, 0.05);
    close(f.on_beam.force[0], 60.2, 0.05);
    close(f.on_beam.force[1], 50.3, 0.06);
    close(f.on_column.force[1], 7.06, 0.05);
    close(gusset.uniform_length(angle).unwrap(), 19.4, 0.05);
    let moved = gusset.uniform(100.0, angle, 13.1).unwrap();
    close(moved.on_column.force[1], 20.2, 0.05);
    close(moved.on_beam.moment[2], 188.0, 0.5);
    // AISC Design Examples (13th ed.), II.C-3, case 2: 195 kips to the web of a column, with
    // α = 24.2, β = 10.5, eb = 11.8. The force of the beam goes to the column.
    let angle = math::atan(12.0 / (11.0 + 1.0 / 16.0));
    let gusset = Gusset {
        beam: 11.8,
        column: 0.0,
        along_beam: 24.2,
        along_column: 10.5,
    };
    close(gusset.uniform_length(angle).unwrap(), 24.2, 0.05);
    let f = gusset.uniform(195.0, angle, 0.0).unwrap();
    close(f.on_beam.force[0], 143.0, 0.6);
    close(f.on_beam.force[1], 69.9, 0.3);
    close(f.on_column.force[1], 62.2, 0.3);
    close(f.on_column.force[0], 0.0, 1e-12);
    let moved = gusset.uniform(195.0, angle, f.on_beam.force[1]).unwrap();
    close(moved.on_beam.force[1], 0.0, 1e-12);
    close(moved.on_beam.moment[2] / 12.0, 141.0, 0.8);
}

#[test]
fn flanges_and_web_add_up_to_the_member() {
    // Uneven flanges.
    let section = Flanged {
        flanges: [0.2 * 0.02, 0.15 * 0.012],
        heights: [0.51, 0.106],
        web: 0.388 * 0.01,
        web_height: 0.388,
        web_center: 0.306,
    };
    let end = EndForces {
        axial: 200e3,
        shear: 150e3,
        moment: -90e3,
    };
    let center = section.centroid();
    for sharing in [Sharing::Elastic, Sharing::Flanges] {
        let s = section.share(&end, sharing).unwrap();
        close(s.top + s.bottom + s.web.axial, end.axial, 1e-6);
        let moment = s.top * (0.51 - center)
            + s.bottom * (0.106 - center)
            + s.web.axial * (0.306 - center)
            + s.web.moment;
        close(moment, end.moment, 1e-6);
        close(s.web.shear, end.shear, 0.0);
    }
    // Elastic stresses are linear: the web follows the plane through both flanges.
    let s = section.share(&end, Sharing::Elastic).unwrap();
    let (top, bottom) = (s.top / section.flanges[0], s.bottom / section.flanges[1]);
    let middle = bottom + (top - bottom) * (0.306 - 0.106) / (0.51 - 0.106);
    close(s.web.axial / section.web, middle, 1e-3);
    // AISC 15.1, II.B-1: 252 kip-ft over 18.0 + 3/4 in is 161 kips.
    let beam = Flanged {
        flanges: [5.25; 2],
        heights: [9.375, -9.375],
        web: 1.0,
        web_height: 1.0,
        web_center: 0.0,
    };
    let end = EndForces {
        axial: 0.0,
        shear: 42.0,
        moment: 252.0 * 12.0,
    };
    close(beam.share(&end, Sharing::Flanges).unwrap().top, 161.0, 0.5);
}

#[test]
fn splice_and_shear_connections_carry_moment_by_distance() {
    let section = Flanged::symmetric(0.5, 0.2, 0.016, 0.01).unwrap();
    let end = EndForces {
        axial: 100e3,
        shear: 180e3,
        moment: 120e3,
    };
    let s = splice(&section, &end, Sharing::Elastic, 0.09).unwrap();
    // The web group balances the forces of the web at the joint.
    let joint = Action {
        force: [s.web.axial, -s.web.shear, 0.0],
        moment: [0.0, 0.0, -s.web.moment],
        at: [0.0, 0.0],
    };
    zero(&s.web_group.plus(&joint.times(-1.0)), 1e-6);
    close(s.web_group.moment[2], 180e3 * 0.09 - s.web.moment, 1e-6);
    let shared = plates(s.top, &[3e-3, 1e-3, 1e-3]).unwrap();
    close(shared[0], 0.6 * s.top, 1e-6);
    // Single plate with its hinge at the bolts: 0.075 m of arm at the weld.
    let beam = Hinged {
        force: [30e3, -120e3],
        hinge: [0.075, 0.0],
    };
    close(beam.on_group([0.075, 0.0]).unwrap().moment[2], 0.0, 1e-12);
    let weld = beam.in_plate([0.0, 0.0]).unwrap();
    close(weld.moment, 120e3 * 0.075, 1e-9);
    close(weld.shear, 120e3, 0.0);
    let stress = plate_stress(&weld, 0.3, 0.01).unwrap();
    close(
        stress.edges[0],
        30e3 / 0.003 + 9e3 / (0.01 * 0.09 / 6.0),
        1e-3,
    );
    close(stress.edges[1], 10e6 - 60e6, 1e-3);
    // Angles: both support legs and the web group balance the beam.
    let legs = double_angle([40e3, -200e3], 0.02, [0.06, 0.0], [0.07, 0.0]).unwrap();
    close(legs.web_leg.moment[2], 200e3 * 0.06 - 40e3 * 0.02, 1e-6);
    close(legs.support_leg.force[1], -100e3, 0.0);
    close(legs.support_leg.force[2], 20e3, 0.0);
    close(legs.support_leg.moment[2], 100e3 * 0.07, 1e-6);
    close(legs.support_leg.moment[0], 20e3 * 0.02, 1e-9);
}

#[test]
fn actions_move_and_turn_without_changing_their_effect() {
    let axes = Axes {
        origin: [0.4, -0.1],
        angle: 0.7,
    };
    let local = Action {
        force: [3.0, -5.0, 2.0],
        moment: [1.0, 4.0, -6.0],
        at: [0.2, 0.3],
    };
    // Turning first or moving first is the same.
    let other = [-0.5, 0.9];
    let a = axes.action(&local.about(other));
    let b = axes.action(&local).about(axes.point(other));
    for (a, b) in a
        .force
        .iter()
        .chain(&a.moment)
        .zip(b.force.iter().chain(&b.moment))
    {
        close(*a, *b, 1e-12);
    }
}

#[test]
fn panel_zone_by_statics_and_virtual_work() {
    let panel = Panel {
        width: 0.35,
        height: 0.5,
        thickness: 0.012,
        shear_modulus: 77e9,
        yield_stress: 200e6,
        corners: Some(Corner {
            stiffness: 2e6,
            moment: 25e3,
        }),
    };
    close(panel.demand([200e3, 150e3], 90e3).unwrap(), 610e3, 1e-6);
    // One radian of shear turns the four corners: V h = 4 M + τ × volume.
    let volume = 0.35 * 0.5 * 0.012;
    close(
        panel.strength().unwrap(),
        (200e6 * volume + 4.0 * 25e3) / 0.5,
        1e-6,
    );
    let k = panel.stiffness().unwrap();
    close(k, 77e9 * 0.35 * 0.012 + 4.0 * 2e6 / 0.5, 1.0);
    close(panel.rotational_stiffness().unwrap(), 0.5 * k, 1.0);
    let yields = 200e6 / 77e9;
    close(
        panel.at(0.9 * yields).unwrap().shear,
        k * 0.9 * yields,
        1e-3,
    );
    let after = panel.at(1.5 * yields).unwrap();
    close(after.stress, 200e6, 1e-6);
    close(after.corner, 2e6 * 1.5 * yields, 1e-6);
    close(
        panel.at(0.05).unwrap().shear,
        panel.strength().unwrap(),
        1e-6,
    );
}

#[test]
fn springs_in_series_and_in_parallel() {
    let a = Law::elastic_plastic(4e8, 200e3, Some(0.01)).unwrap();
    let b = Law::points(&[[2e-4, 160e3], [1e-3, 300e3]], None).unwrap();
    let series = Law::series(&[a.clone(), b.clone()]).unwrap();
    close(series.stiffness(), 1.0 / (1.0 / 4e8 + 1.0 / 8e8), 1.0);
    close(series.strength(), 200e3, 0.0);
    // At any force, the deformations add up.
    for force in [50e3, 160e3, 190e3] {
        let of_b = if force <= 160e3 {
            force / 8e8
        } else {
            2e-4 + (force - 160e3) / 175e6
        };
        close(series.force(force / 4e8 + of_b), force, 1e-6);
    }
    // Only the weaker one yields.
    let of_b = 2e-4 + 40e3 / 175e6;
    close(series.capacity().unwrap(), 0.01 + of_b, 1e-15);
    let parallel = Law::parallel(&[a, b]).unwrap();
    close(parallel.stiffness(), 12e8, 1.0);
    close(parallel.force(4e-4), 160e3 + 195e3, 1e-6);
    close(parallel.strength(), 500e3, 1e-6);
    close(parallel.capacity().unwrap(), 0.01, 0.0);
    assert!(Law::series(&[]).is_err());
    assert!(Law::elastic_plastic(1e8, 1e5, Some(0.9e-3)).is_err());
    // Rows whose yield lines join.
    let groups = [
        RowGroup {
            rows: vec![0, 1],
            strength: 330e3,
        },
        RowGroup {
            rows: vec![0, 1, 2],
            strength: 420e3,
        },
    ];
    let rows = limit_rows(&[200e3, 180e3, 150e3], &groups).unwrap();
    assert_eq!(rows, [200e3, 130e3, 90e3]);
}

fn joint() -> Joint {
    let row = |height, side, stiffness, strength, capacity| Row {
        height,
        side,
        law: Law::elastic_plastic(stiffness, strength, capacity).unwrap(),
    };
    Joint::new(vec![
        row(0.28, Side::Tension, 3e8, 220e3, Some(0.012)),
        row(0.19, Side::Tension, 2.5e8, 180e3, Some(0.02)),
        row(-0.18, Side::Tension, 2.5e8, 180e3, None),
        row(0.24, Side::Compression, 1.5e9, 900e3, None),
        row(-0.24, Side::Compression, 1.5e9, 900e3, None),
    ])
    .unwrap()
}

#[test]
fn joint_rotation_strength_and_capacity() {
    let joint = joint();
    // From the lower flange, with u its shortening: Σ kᵢ (φ hᵢ − u) = k_c u. The row at −0.18
    // is below the axis of rotation and does not pull.
    let rows: [(Real, Real); 2] = [(0.52, 3e8), (0.43, 2.5e8)];
    let sum = |power: i32| {
        rows.iter()
            .map(|(h, k)| k * math::powi(*h, power))
            .sum::<Real>()
    };
    let wanted = sum(2) - sum(1) * sum(1) / (1.5e9 + sum(0));
    close(joint.initial_stiffness().unwrap() / wanted, 1.0, 1e-9);
    assert_eq!(joint.at(1e-5, 0.0).unwrap().forces[2], 0.0);
    for axial in [0.0, 250e3, -600e3] {
        let limit = joint.moment_strength(axial).unwrap();
        for rotation in [1e-4, 2e-3, 0.02] {
            let state = joint.at(rotation, axial).unwrap();
            close(state.forces.iter().sum(), axial, 1e-3);
            assert!(state.moment <= limit * (1.0 + 1e-9));
        }
        // Far into the plastic range the moment reaches the limit.
        close(joint.at(10.0, axial).unwrap().moment, limit, 1e-4 * limit);
        // On both sides of the rotation at which a row breaks.
        let last = joint.rotation_capacity(axial).unwrap().unwrap();
        assert!(joint.at(last * 0.9999, axial).unwrap().broken.is_empty());
        assert!(!joint.at(last * 1.0001, axial).unwrap().broken.is_empty());
    }
    // By hand: 220 at 0.28, 180 at 0.19, and 400 kN of compression at −0.24. The row at −0.18
    // adds 180 kN at 0.06 m from that flange.
    close(
        joint.moment_strength(0.0).unwrap(),
        220e3 * 0.52 + 180e3 * 0.43 + 180e3 * 0.06,
        1e-6,
    );
    assert!(joint.at(0.01, 600e3).is_err());
    assert!(joint.at(0.01, 579e3).is_ok());
}

#[test]
fn the_worst_check_governs() {
    let check = |name: &str, demand, strength| Check {
        name: name.into(),
        demand,
        strength,
    };
    let all = [
        check("bolts", 90e3, 150e3),
        check("weld", 80e3, 100e3),
        check("plate", 80e3, 110e3),
    ];
    let (worst, used) = governing(&all).unwrap();
    assert_eq!(worst.name, "weld");
    close(used, 0.8, 1e-15);
    assert!(governing(&[]).is_err());
}

#[test]
fn a_brittle_row_stops_the_joint_and_a_group_takes_from_the_lower_row() {
    let row = |height, side, strength, capacity| Row {
        height,
        side,
        law: Law::elastic_plastic(1e8, strength, capacity).unwrap(),
    };
    // Two rows of bolts over a stiff support at the bottom; the lower one is given first.
    let rows = |capacity| {
        vec![
            row(0.2, Side::Tension, 100e3, None),
            row(0.4, Side::Tension, 100e3, capacity),
            row(0.0, Side::Compression, 1e9, None),
        ]
    };
    let ductile = Joint::new(rows(None)).unwrap();
    close(ductile.strength(0.0).unwrap(), 100e3 * 0.6, 1e-3);
    // The upper row breaks when it yields, at 1 mm. The openings go in a straight line and add up
    // to zero: 1, 0, and −1 mm.
    let brittle = Joint::new(rows(Some(1e-3))).unwrap();
    let strength = brittle.strength(0.0).unwrap();
    close(strength, 100e3 * 0.4, 1.0);
    let rotation = brittle.rotation(0.5 * strength, 0.0).unwrap().unwrap();
    close(
        brittle.at(rotation, 0.0).unwrap().moment,
        0.5 * strength,
        1e-5,
    );
    assert!(ductile.rotation(61e3, 0.0).unwrap().is_none());

    // Both rows resist 150 kN together: the upper one keeps its 100.
    let group = RowGroup {
        rows: vec![0, 1],
        strength: 150e3,
    };
    let limited = Joint::with_groups(rows(None), &[group]).unwrap();
    close(limited.rows()[0].law.strength(), 50e3, 1e-9);
    close(
        limited.strength(0.0).unwrap(),
        100e3 * 0.4 + 50e3 * 0.2,
        1e-3,
    );
}

#[test]
fn different_flanges_and_interactions() {
    let uneven = Flanged::plates(0.5, [0.2, 0.3], [0.01, 0.02], 0.008).unwrap();
    let area = 0.002 + 0.006 + 0.008 * 0.47;
    let first = 0.002 * 0.495 + 0.006 * 0.01 + 0.008 * 0.47 * 0.255;
    close(uneven.centroid() + 0.25, first / area, 1e-12);
    close(combined(&[0.6, 0.8], 2.0).unwrap(), 1.0, 1e-15);
    close(combined(&[0.6, 0.8], 1.0).unwrap(), 1.4, 1e-15);
    assert!(combined(&[0.6], 0.5).is_err());
}

/// A strain gives the shear of each part, and from the sum `shares` finds them again.
#[test]
fn doubler_plates_take_shear_with_the_strain_of_the_web() {
    let panel = Panel {
        width: 0.35,
        height: 0.5,
        thickness: 0.012,
        shear_modulus: 80e9,
        yield_stress: 200e6,
        corners: Some(Corner {
            stiffness: 5e6,
            moment: 60e3,
        }),
    };
    let plate = |thickness, yield_stress| Doubler {
        width: 0.3,
        thickness,
        shear_modulus: 80e9,
        yield_stress,
    };
    let doubled = Doubled {
        panel,
        doublers: vec![plate(0.01, 140e6), plate(0.006, 260e6)],
    };
    let mut seen = 0;
    for i in 1..200 {
        let strain = 1e-4 * f64::from(i);
        let of = |d: &Doubler| (80e9 * strain).min(d.yield_stress) * 0.3 * d.thickness;
        let own: Vec<f64> = doubled.doublers.iter().map(of).collect();
        let whole = panel.at(strain).unwrap().shear + own[0] + own[1];
        if whole >= doubled.strength().unwrap() * (1.0 - 1e-12) {
            continue;
        }
        seen += 1;
        for (found, own) in doubled.shares(-whole).unwrap().iter().zip(own) {
            close(*found, -own, 1e-3);
        }
    }
    assert!(seen > 100);
    // Everything yields: 200·0.35·12 + 140·0.3·10 + 260·0.3·6 kN, and the frame.
    let all = 840e3 + 420e3 + 468e3 + 4.0 * 60e3 / 0.5;
    close(doubled.strength().unwrap(), all, 1e-6);
    let past = doubled.shares(2.0 * all).unwrap();
    close(past[0], 420e3, 1e-6);
    close(past[1], 468e3, 1e-6);
    close(doubled.doublers[0].flow(past[0]), 140e6 * 0.01, 1e-6);
}
