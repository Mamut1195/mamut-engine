//! Sections with holes, plates that buckle, slots, slip, and contact, by hand; see
//! `provenance/ENG-CNX-003.md`.
use engine_connections::bearing::{clear_distance, slotted_distance};
use engine_connections::block_shear::{block_shear, block_shear_at, Opening, TearStress};
use engine_connections::buckling::{free_lengths, Panel, Rule, Strut};
use engine_connections::group::Slip;
use engine_connections::net::{
    flanged, net_width, shear_area, shear_lag, tube_eccentricity, NetHole, Section,
};
use engine_connections::shares::{EndForces, Flanged, Sharing};
use engine_connections::splice::splice;
use engine_connections::whitmore::{last_row, whitmore};
use engine_connections::{Bolt, Plate, Slot};
use engine_core::math;
use engine_design::steel::{Curve, Edge, Elasticity, Safety};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

fn near(a: f64, b: f64, tolerance: f64) {
    assert!(
        (a - b).abs() <= tolerance * b.abs().max(1e-12),
        "{a} is not {b}"
    );
}

/// Keeps the critical load as the strength.
fn elastic() -> Rule {
    Rule {
        curve: Curve::Exponential {
            base: 0.5,
            limit: 1e-9,
            elastic: 1.0,
        },
        safety: Safety::none(),
    }
}

#[test]
fn the_net_width_is_the_worst_line_of_holes() {
    let hole = |x: f64, y: f64| NetHole {
        at: [x, y],
        size: 0.022,
    };
    near(net_width(0.2, &[]).unwrap(), 0.2, 1e-12);
    // Two in line, and one between them 40 mm behind: s²/4g = 8 mm twice, against 22 of the hole.
    let holes = [hole(0.0, 0.05), hole(0.04, 0.1), hole(0.0, 0.15)];
    near(net_width(0.2, &holes).unwrap(), 0.2 - 0.066 + 0.016, 1e-12);
    // With 80 mm the zigzag is longer: 32 mm twice.
    let holes = [hole(0.0, 0.05), hole(0.08, 0.1), hole(0.0, 0.15)];
    near(net_width(0.2, &holes).unwrap(), 0.2 - 0.044, 1e-12);
    assert!(net_width(0.2, &[hole(0.0, 0.005)]).is_err());
}

#[test]
fn a_joint_works_only_in_part() {
    near(shear_lag(0.03, 0.2).unwrap(), 0.85, 1e-12);
    assert!(shear_lag(0.3, 0.2).is_err());
    // Half of a tube of 100 along the plate and 60 across: a wall of 100 at 30, and two halves of
    // 30 at 15.
    let by_hand = (100.0 * 30.0 + 2.0 * 30.0 * 15.0) / 160.0;
    near(
        tube_eccentricity([0.1, 0.06]).unwrap(),
        by_hand / 1000.0,
        1e-12,
    );
}

#[test]
fn a_section_loses_its_holes() {
    let forces = |axial, moment| EndForces {
        axial,
        shear: 0.0,
        moment,
    };
    // Plate of 300 × 10 with three holes of 24 mm at 0 and ±75.
    let plate = [-0.15, 0.15, 0.01];
    let holes = [-0.075, 0.0, 0.075].map(|y| [y - 0.012, y + 0.012, -0.01]);
    let net = Section::new(&[plate, holes[0], holes[1], holes[2]]).unwrap();
    let cube = |v: f64| v * v * v;
    near(net.area, 0.01 * (0.3 - 0.072), 1e-12);
    let own = 0.01 * cube(0.024) / 12.0;
    let inertia = 0.01 * cube(0.3) / 12.0 - 3.0 * own - 2.0 * 0.01 * 0.024 * 0.075 * 0.075;
    near(net.inertia, inertia, 1e-12);
    // Of one half: 0.15²/2 less 24 × 75 and half a hole at 6 mm of 12.
    let plastic = 2.0 * 0.01 * (0.15 * 0.075 - 0.024 * 0.075 - 0.012 * 0.006);
    near(net.plastic, plastic, 1e-12);
    let [top, bottom] = net.edges(&forces(10e3, 5e3), 0.0).unwrap();
    near(top, 10e3 / net.area + 5e3 * 0.15 / inertia, 1e-12);
    near(bottom, 10e3 / net.area - 5e3 * 0.15 / inertia, 1e-12);
    near(
        shear_area(&[plate, holes[0]], 0.01).unwrap(),
        0.01 * 0.276,
        1e-12,
    );
    // A T has its plastic axis where half of the area is: flange 200 × 10 over a web of 190 × 8.
    let tee = [[0.19, 0.2, 0.2], [0.0, 0.19, 0.008]];
    let tee = Section::new(&tee).unwrap();
    let below = (0.002 + 0.00152) / 2.0 - 0.00152;
    let axis = 0.19 + below / 0.2;
    let plastic = 0.00152 * (axis - 0.095)
        + 0.2 * ((0.2 - axis) * (0.2 - axis) + (axis - 0.19) * (axis - 0.19)) / 2.0;
    near(tee.plastic, plastic, 1e-12);
    // An axial force away from the centroid bends it.
    let [top, bottom] = tee.edges(&forces(1e3, 0.0), 0.0).unwrap();
    let arm = tee.centroid;
    near(
        top,
        1e3 / tee.area - 1e3 * arm * (0.2 - arm) / tee.inertia,
        1e-12,
    );
    near(
        bottom,
        1e3 / tee.area + 1e3 * arm * arm / tee.inertia,
        1e-12,
    );
    // The flanges of a profile take shear only over the web.
    let profile = flanged(0.4, [0.2, 0.18], [0.015, 0.012], 0.009);
    near(shear_area(&profile, 0.009).unwrap(), 0.4 * 0.009, 1e-12);
    let area = 0.2 * 0.015 + 0.18 * 0.012 + (0.4 - 0.027) * 0.009;
    near(Section::new(&profile).unwrap().area, area, 1e-12);
    assert!(Section::new(&[plate, [0.0, 0.01, -0.02]]).is_err());
}

#[test]
fn a_plate_buckles_as_a_strip_as_a_wall_or_over() {
    let steel = Elasticity { e: 200e9, g: 80e9 };
    let strip = Strut::strip([0.25, 0.01], 0.3);
    let euler = PI * PI * 200e9 * 0.25 * 1e-6 / 12.0 / 0.09;
    near(
        strip.strength([200e9, 250e6], &elastic()).unwrap().strength,
        euler,
        1e-9,
    );
    let panel = |edges, coefficient| Panel {
        length: 0.3,
        height: 0.3,
        thickness: 0.006,
        edges,
        material: steel,
        // Above every critical stress here.
        yield_stress: 1e9,
        coefficient,
        moment_factor: 1.0,
    };
    let poisson = 0.25;
    let one = PI * PI * 200e9 / (12.0 * (1.0 - poisson * poisson)) * 0.02 * 0.02;
    // A square plate on four supports.
    let four = panel([Edge::Simple; 2], None);
    let found = four
        .strength([-1e6, -1e6], 0.0, &elastic())
        .unwrap()
        .unwrap();
    near(found.strength, 4.0 * one / 1e6, 1e-6);
    // One free edge.
    let free = panel([Edge::Free, Edge::Simple], None);
    let found = free
        .strength([-1e6, -1e6], 0.0, &elastic())
        .unwrap()
        .unwrap();
    near(found.strength, 1.43 * one / 1e6, 0.02);
    // The coefficient of a code.
    let code = panel([Edge::Free; 2], Some(3.0));
    let found = code
        .strength([2e6, -1e6], 0.0, &elastic())
        .unwrap()
        .unwrap();
    near(found.strength, 3.0 * one / 1e6, 1e-9);
    // Both edges free: a flat bar turns over at π/L √(E I G J).
    let bar = panel([Edge::Free; 2], None);
    let moment = 1e6 * 0.006 * 0.09 / 6.0;
    let weak = 0.3 * 216e-9 / 12.0;
    let torsion = 0.3 * 216e-9 / 3.0 * (1.0 - 0.63 * 0.02);
    let critical = PI / 0.3 * math::sqrt(200e9 * weak * 80e9 * torsion);
    let found = bar.strength([1e6, -1e6], 0.0, &elastic()).unwrap().unwrap();
    near(found.strength, critical / moment, 1e-9);
    // Tension alone buckles nothing.
    assert!(four
        .strength([1e6, 1e6], 0.0, &elastic())
        .unwrap()
        .is_none());
}

#[test]
fn the_free_length_goes_to_the_edges_ahead() {
    // Gusset at 45°, with a beam along y = 0 and a column along x = 0.
    let plate = Plate::new(vec![[0.0, 0.0], [0.6, 0.0], [0.6, 0.6], [0.0, 0.6]], 0.01).unwrap();
    let side = math::sqrt(0.5);
    let bolts: Vec<_> = [0.4, 0.3]
        .iter()
        .flat_map(|d| [0.04, -0.04].map(|o: f64| [d + o * side, d - o * side]))
        .collect();
    let down = [-1.0, -1.0];
    let section = whitmore(&plate, &bolts, down, PI / 6.0).unwrap();
    assert_eq!(last_row(&bolts, down, 0.002).unwrap(), 2);
    let edges = [[[0.0, 0.0], [0.6, 0.0]], [[0.0, 0.0], [0.0, 0.6]]];
    let [a, middle, b] = free_lengths(&section, down, &edges).unwrap();
    near(middle.unwrap(), 0.3 / side, 1e-9);
    // The ends are half a width aside, and meet the near edge before.
    let near_side = (0.3 - section.width / 2.0 * side) / side;
    near(a.unwrap(), near_side, 1e-9);
    near(b.unwrap(), near_side, 1e-9);
    assert!(free_lengths(&section, [1.0, 1.0], &edges).unwrap()[1].is_none());
}

#[test]
fn slots_change_the_clear_distance_and_the_block() {
    let plate = Plate::rectangle([0.3, 0.2], 0.01).unwrap();
    let bolts = Bolt::grid([2, 1], [0.1, 0.1], 0.02, 0.022).unwrap();
    let along = Some(Slot {
        length: 0.04,
        angle: 0.0,
    });
    let across = Some(Slot {
        length: 0.04,
        angle: FRAC_PI_2,
    });
    let clear = |slot, i, d| slotted_distance(&plate, &bolts, slot, i, d).unwrap();
    near(clear(None, 1, [1.0, 0.0]), 0.1 - 0.011, 1e-12);
    near(clear(along, 1, [1.0, 0.0]), 0.1 - 0.02, 1e-12);
    near(clear(across, 1, [1.0, 0.0]), 0.1 - 0.011, 1e-9);
    // To the next hole, between the fronts of both.
    near(clear(None, 0, [1.0, 0.0]), 0.1 - 0.022, 1e-12);
    near(clear(along, 0, [1.0, 0.0]), 0.1 - 0.04, 1e-9);
    // A slot as short as its hole is a hole, in any direction.
    let round = Some(Slot {
        length: 0.022,
        angle: 0.3,
    });
    for direction in [[1.0, 0.0], [1.0, 0.2], [-0.7, 0.4]] {
        let hole = clear_distance(&plate, &bolts, 0, direction).unwrap();
        near(clear(round, 0, direction), hole, 1e-9);
    }
    let slot = along.unwrap();
    near(slot.size(0.022, [1.0, 0.0]), 0.04, 1e-12);
    let slanted = Slot {
        angle: FRAC_PI_4,
        ..slot
    };
    near(
        slanted.size(0.022, [1.0, 0.0]),
        0.022 + 0.018 * math::sqrt(0.5),
        1e-12,
    );
    // Block of two bolts in line toward +x: tension beside them, shear along both sides or one.
    let stress = TearStress {
        tension: 400e6,
        shear_net: 240e6,
        shear_gross: 1e12,
    };
    let holes = |slot| -> Vec<_> {
        let all = bolts.iter();
        all.map(|b| Opening::hole(b, slot, [1.0, 0.0]).unwrap())
            .collect()
    };
    let of = |slot| block_shear_at(&plate, &holes(slot), [1.0, 0.0], stress, &[0, 1]).unwrap();
    let plain = block_shear(&plate, &bolts, [1.0, 0.0], stress, &[0, 1]).unwrap();
    assert_eq!(of(None), plain);
    // Two shear lines of 200 mm less a hole and a half.
    near(plain.strength, 2.0 * 0.01 * (0.2 - 0.033) * 240e6, 1e-12);
    near(of(along).strength, 2.0 * 0.01 * (0.2 - 0.06) * 240e6, 1e-12);
}

#[test]
fn two_welds_tear_the_plate_between_them() {
    let plate = Plate::rectangle([0.4, 0.3], 0.012).unwrap();
    let ends = [[-0.05, 0.06], [-0.05, -0.06]].map(Opening::weld_end);
    let stress = TearStress {
        tension: 400e6,
        shear_net: 240e6,
        shear_gross: 150e6,
    };
    let found = block_shear_at(&plate, &ends, [1.0, 0.0], stress, &[0, 2]).unwrap();
    // 120 mm between them, and 250 mm along each one to the edge.
    let by_hand = 0.012 * (0.12 * 400e6 + 2.0 * 0.25 * 150e6);
    near(found.strength, by_hand, 1e-12);
}

#[test]
fn a_tension_takes_friction_away() {
    let slip = Slip::new(150e3, 0.3, 2, 0.8, 0.5).unwrap();
    near(slip.strength, 72e3, 1e-12);
    let ([shear, tension], used) = slip.used([30e3, 40e3, 60e3]);
    near(shear, 50e3, 1e-12);
    near(tension, 30e3, 1e-12);
    near(used, 50.0 / 72.0 + 0.2, 1e-12);
    // A push does not hold it more.
    assert_eq!(slip.used([0.0, 0.0, -60e3]).1, 0.0);
}

#[test]
fn ends_in_contact_take_the_compression() {
    let section = Flanged::symmetric(0.4, 0.2, 0.015, 0.01).unwrap();
    let end = EndForces {
        axial: -500e3,
        shear: 40e3,
        moment: 100e3,
    };
    let bare = splice(&section, &end, Sharing::Elastic, 0.0).unwrap();
    assert!(bare.top > 0.0 && bare.bottom < 0.0);
    let found = bare.in_contact(0.25).unwrap();
    near(found.top, bare.top, 1e-12);
    near(found.bottom, 0.25 * bare.bottom, 1e-12);
    near(found.web.axial, 0.25 * bare.web.axial, 1e-12);
    assert_eq!(found.web_group.force[1], bare.web_group.force[1]);
    near(found.web.moment, bare.web.moment, 1e-12);
    assert!(bare.in_contact(1.5).is_err());
}
