//! Sections of masonry under the forces of an analysis, against equilibrium by hand.
use engine_core::math;
use engine_design::masonry::confinement::{Confinement, CrackedForces};
use engine_design::masonry::demand::{Check, Section, SectionForces};
use engine_design::masonry::pier::{Axial, Ends, Joint, Masonry, Mode, Pier, Strengthening};

const MASONRY: Masonry = Masonry {
    joint: Joint {
        cohesion: 0.2e6,
        friction: 0.5,
        limit: None,
    },
    tension: 0.15e6,
    shape_factor: 1.3,
    crushing: 3e6,
};
const SECTION: Section = Section {
    length: 1.6,
    thickness: 0.25,
};
const FACTORS: [f64; 4] = [0.6, 0.7, 0.8, 0.9];

fn strength(forces: [f64; 3], check: Check) -> Option<f64> {
    let [compression, shear, moment] = forces;
    let forces = SectionForces {
        compression,
        shear,
        moment,
    };
    let found = SECTION.compare(&forces, &MASONRY, FACTORS, None).unwrap();
    found.iter().find(|c| c.check == check).map(|c| c.strength)
}

fn near(a: Option<f64>, b: f64) {
    let a = a.unwrap();
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{a} is not {b}");
}

/// Blocks and triangles of stress in equilibrium with the forces.
#[test]
fn each_mode_is_the_equilibrium_of_its_section() {
    let (l, t, n) = (1.6, 0.25, 150e3);
    for sign in [1.0, -1.0] {
        let forces = [n, sign * 40e3, -sign * 56e3];
        near(strength(forces, Check::Rocking), 0.9 * n * l / 2.0);
        let block = n / (3e6 * t);
        near(
            strength(forces, Check::ToeCrushing),
            0.8 * n * (l - block) / 2.0,
        );
        near(strength(forces, Check::Axial), 0.8 * 3e6 * l * t);
    }
    // Inside the middle third even at that strength: the whole length slides.
    near(
        strength([n, 40e3, 10e3], Check::Sliding),
        0.6 * (0.2e6 * l * t + 0.5 * n),
    );
    // Outside: V = c t 3 (L/2 − V a/N) + μ N, with a = M/V.
    let a = 1.4;
    let v = strength([n, 40e3, 40e3 * a], Check::Sliding).unwrap() / 0.6;
    let compressed = 3.0 * (l / 2.0 - v * a / n);
    near(Some(v), 0.2e6 * t * compressed + 0.5 * n);
    assert!(compressed < l);
}

/// The same least shear as the pier with that shear span.
#[test]
fn a_cantilever_agrees_with_its_pier() {
    let (n, v, height) = (90e3, 21e3, 2.8);
    let pier = Pier {
        length: 1.6,
        thickness: 0.25,
        height,
        ends: Ends::Span(height),
    };
    let axial = Axial {
        top: n,
        weight: 0.0,
    };
    let whole = pier.strengths(&axial, &MASONRY, FACTORS, None).unwrap();
    let of = |mode: Mode| whole.modes.iter().find(|m| m.0 == mode).unwrap().1;
    for (check, mode, arm) in [
        (Check::Sliding, Mode::Sliding, 1.0),
        (Check::Diagonal, Mode::Diagonal, 1.0),
        (Check::ToeCrushing, Mode::ToeCrushing, height),
        (Check::Rocking, Mode::Rocking, height),
    ] {
        near(strength([n, v, v * height], check), of(mode) * arm);
    }
}

#[test]
fn tension_and_no_shear() {
    // Nothing resists a tension but the cohesion of what is not cracked, which is none.
    let pulled = [-20e3, 5e3, 1e3];
    near(strength(pulled, Check::Axial), 0.0);
    near(strength(pulled, Check::Rocking), 0.0);
    near(strength(pulled, Check::Sliding), 0.0);
    // A moment alone is compared, and a shear alone too.
    assert!(strength([50e3, 0.0, 9e3], Check::Sliding).is_none());
    near(strength([50e3, 0.0, 9e3], Check::Rocking), 0.9 * 50e3 * 0.8);
    near(
        strength([50e3, 9e3, 0.0], Check::Sliding),
        0.6 * (0.2e6 * 0.4 + 25e3),
    );
    let ties = Strengthening {
        section: None,
        ties: 0.0,
        horizontal: 0.0,
        dowels: 12e3,
        limit: None,
    };
    let forces = SectionForces {
        compression: -20e3,
        shear: 5e3,
        moment: 1e3,
    };
    let found = SECTION
        .compare(&forces, &MASONRY, FACTORS, Some(&ties))
        .unwrap();
    let sliding = found.iter().find(|c| c.check == Check::Sliding).unwrap();
    near(Some(sliding.strength), 0.6 * 12e3);
}

/// Shear at which the principal tension in the middle reaches the strength, on both sides of no
/// compression.
#[test]
fn a_section_cracks_where_its_principal_tension_says() {
    let area = 1.6 * 0.25;
    for compression in [0.0, 150e3, -30e3] {
        let v = SECTION.cracking(compression, &MASONRY).unwrap();
        let (sigma, tau) = (compression / area, 1.3 * v / area);
        let tension = math::sqrt(sigma * sigma / 4.0 + tau * tau) - sigma / 2.0;
        near(Some(tension), 0.15e6);
    }
    // Pulled as much as it resists.
    assert_eq!(SECTION.cracking(-0.15e6 * area, &MASONRY).unwrap(), 0.0);
}

fn cracked(ties: &[f64], height: f64, [n, v, m]: [f64; 3], position: f64) -> CrackedForces {
    let wall = Confinement::new(ties.to_vec(), height).unwrap();
    let forces = SectionForces {
        compression: n,
        shear: v,
        moment: m,
    };
    wall.cracked(&forces, position).unwrap()
}

/// Panels of 2 and 3 m, 2.5 m high: q = 20 kN/m, and every strut lifts 50 kN.
#[test]
fn ties_of_two_unequal_panels_by_hand() {
    let ties = [-2.5, -0.5, 2.5];
    let check = |forces: [f64; 3], position, axial: [f64; 3]| {
        let found = cracked(&ties, 2.5, forces, position);
        for (tie, by_hand) in found.ties.iter().zip(axial) {
            near(Some(tie.axial), by_hand);
            // Every strut lifts 50 kN, and leaves them where it lands.
            near(Some(tie.compression), 50e3 - by_hand);
        }
        // They go up from the foot of one tie to the top of the next one.
        let (none, lands) = (0.0, 50e3);
        let mut lifts = [[none, lands], [lands, lands], [lands, none]];
        if forces[1] < 0.0 {
            lifts.iter_mut().for_each(|own| own.reverse());
        }
        for (tie, by_hand) in found.ties.iter().zip(lifts) {
            for (lift, by_hand) in tie.lifts.into_iter().zip(by_hand) {
                near(Some(lift), by_hand);
            }
        }
        let push: Vec<_> = found.ties.iter().map(|t| t.push).collect();
        for (push, by_hand) in push.into_iter().zip([40e3, 60e3, 60e3]) {
            near(Some(push), by_hand);
        }
        let panels = [(40e3, 2.0), (60e3, 3.0)];
        for (panel, (shear, length)) in found.panels.iter().zip(panels) {
            near(Some(panel.shear), shear);
            near(Some(panel.lift), 50e3);
            near(
                Some(panel.strut),
                shear / length * math::sqrt(length * length + 6.25),
            );
        }
    };
    // 200 kN shared by 1, 2.5, and 1.5 m, and 300 kN·m over 5 m.
    check([200e3, 100e3, -300e3], 0.0, [20e3, -50e3, -70e3]);
    // The same wall at its top, with 250 kN·m less, and half way.
    check([200e3, 100e3, -50e3], 1.0, [20e3, -50e3, -70e3]);
    check([200e3, 100e3, -175e3], 0.5, [20e3, -50e3, -70e3]);
    // The other way, and lifted.
    check([200e3, -100e3, 300e3], 0.0, [-50e3, -50e3, 0.0]);
    check([-50e3, -100e3, 300e3], 0.0, [0.0, 75e3, 75e3]);
}

/// Every cut and every node of each panel, in walls without symmetry.
#[test]
fn a_cracked_wall_is_in_equilibrium() {
    let ties = [-2.1, -1.3, 0.9, 1.9, 2.4];
    let height = 2.7;
    for [n, v, m] in [
        [180e3, 90e3, -210e3],
        [180e3, -90e3, -210e3],
        [-60e3, 45e3, 80e3],
        [0.0, 0.0, 130e3],
    ] {
        for position in [0.0, 0.3, 1.0] {
            let found = cracked(&ties, height, [n, v, m], position);
            let (mut up, mut turn) = (0.0, 0.0);
            for (tie, y) in found.ties.iter().zip(ties) {
                up += tie.axial;
                turn += tie.axial * y;
            }
            let mut across = 0.0;
            for (panel, pair) in found.panels.iter().zip(ties.windows(2)) {
                let length = pair[1] - pair[0];
                // Where the cut meets the diagonal that the shear compresses.
                let way = if v < 0.0 { position } else { 1.0 - position };
                up -= panel.lift;
                turn -= panel.lift * (pair[0] + way * length);
                across += panel.shear;
                near(
                    Some(panel.lift / panel.shear.max(1e-9)),
                    if v == 0.0 { 0.0 } else { height / length },
                );
                near(Some(panel.strut), math::hypot(panel.shear, panel.lift));
            }
            near(Some(up), -n);
            near(Some(turn), m);
            near(Some(across), v.abs());
            // The foot of the end where the strut lands takes the whole moment of the base.
            let (first, last) = (ties[0], ties[4]);
            let (foot, arm) = if v < 0.0 { (0, last) } else { (4, first) };
            let low = m - v * height * position;
            let share = if foot == 0 {
                ties[1] - first
            } else {
                last - ties[3]
            } / 2.0
                / (last - first);
            let middle = (first + last) / 2.0;
            let by_hand = n * share - (low + n * middle) / (ties[foot] - arm);
            near(Some(found.ties[foot].compression), by_hand);
            // Each tie pulls the same at both ends of the panel, when nothing loads it between.
            let base = cracked(&ties, height, [n, v, m - v * height * position], 0.0);
            for (tie, low) in found.ties.iter().zip(&base.ties) {
                near(Some(tie.axial), low.axial);
            }
        }
    }
}

/// Brzev and Pérez-Gavilán, "Seismic Design of Confined Masonry Buildings Using the
/// Strut-and-Tie Method", IIT Gandhinagar, 2014: lowest panel A-B-G-F of a wall of four stories,
/// with its forces in kgf. Its tie pulls 7509 above the floor and 21359 below it, and the strut
/// takes 20278 at 43.1°. The other tie carries 6376 of compression from above.
#[test]
fn the_lowest_panel_of_a_published_wall() {
    let (above, other) = (7509.0, -6376.0);
    let shear = 14823.0;
    let found = cracked(
        &[-0.5, 0.5],
        0.934,
        [-(above + other), shear, (other - above) / 2.0],
        1.0,
    );
    let close = |a: f64, b: f64| assert!((a / b - 1.0).abs() < 1e-3, "{a} is not {b}");
    close(found.ties[0].axial, 21359.0);
    close(found.ties[1].axial, other);
    close(found.panels[0].strut, 20278.0);
}

/// San Bartolomé, example of a confined building, PUCP, 2006: wall X7 of the first floor, with
/// three ties. Its formulas are T = V h / L inside, and F = (M − V h / 2) / L at the ends, the
/// mean of both levels, here with the whole length as the distance between ties; in ton and m.
#[test]
fn the_formulas_of_a_published_building() {
    let (length, height, shear, moment) = (2.73, 2.52, 11.28, 60.84);
    let ties = [-length / 2.0, 0.0, length / 2.0];
    let base = cracked(&ties, height, [0.0, shear, -moment], 0.0);
    let top = cracked(&ties, height, [0.0, shear, -(moment - shear * height)], 1.0);
    near(Some(base.ties[1].axial), shear * height / length);
    // That mean leaves out half of the pull of the strut, which the base of the end tie takes.
    let lift = base.panels[0].lift;
    let mean = (base.ties[0].axial + top.ties[0].axial - lift) / 2.0;
    assert!((mean - 17.08).abs() < 0.005, "{mean}");
}

/// With the sense of its struts given, what a wall gives its ties is linear in the forces of the
/// section, and the sense of the shear is the worst one for the pull.
#[test]
fn ties_are_linear_with_struts_in_one_sense() {
    let wall = Confinement::new(vec![-2.0, -0.5, 1.5], 2.5).unwrap();
    let section = |[n, v, m]: [f64; 3]| SectionForces {
        compression: n,
        shear: v,
        moment: m,
    };
    let [one, other] = [[50e3, 80e3, -90e3], [-20e3, -130e3, 60e3]];
    let sum = [0, 1, 2].map(|i| 2.0 * one[i] - 0.5 * other[i]);
    for position in [0.0, 0.3, 1.0] {
        for end in [true, false] {
            let read = |forces| wall.toward(&section(forces), position, end).unwrap().ties;
            let (a, b, both) = (read(one), read(other), read(sum));
            for ((a, b), both) in a.iter().zip(&b).zip(&both) {
                near(Some(both.axial), 2.0 * a.axial - 0.5 * b.axial);
                near(Some(both.lifts[1]), 2.0 * a.lifts[1] - 0.5 * b.lifts[1]);
            }
        }
        for forces in [one, other] {
            let real = wall.cracked(&section(forces), position).unwrap().ties;
            let [to, from] = [true, false].map(|end| {
                let found = wall.toward(&section(forces), position, end);
                found.unwrap().ties
            });
            for (i, tie) in real.iter().enumerate() {
                assert_eq!(tie.axial, to[i].axial.max(from[i].axial));
            }
        }
    }
}

#[test]
fn a_confined_wall_needs_its_ties_in_order() {
    for (ties, height) in [
        (vec![0.0], 2.5),
        (vec![1.0, -1.0], 2.5),
        (vec![1.0, 1.0], 2.5),
        (vec![-1.0, f64::NAN], 2.5),
        (vec![-1.0, 1.0], 0.0),
    ] {
        assert!(Confinement::new(ties, height).is_err());
    }
}
