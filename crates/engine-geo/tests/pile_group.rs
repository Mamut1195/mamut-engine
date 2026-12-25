//! Rigid cap on piles: closed forms, and equilibrium and compatibility of uneven groups, which
//! together decide the solution.
use engine_core::math;
use engine_geo::pile::bending::{self, Linearization, Push, Span, Turn};
use engine_geo::pile::group::*;
use engine_geo::py;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1e-9),
        "{actual} vs {expected}"
    );
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn plane(displacement: f64, coupling: f64, rotation: f64) -> LateralStiffness {
    LateralStiffness {
        displacement,
        coupling,
        rotation,
    }
}

const NONE: LateralStiffness = LateralStiffness {
    displacement: 0.0,
    coupling: 0.0,
    rotation: 0.0,
};

fn head(axial: f64, lateral: LateralStiffness) -> HeadStiffness {
    HeadStiffness {
        axial,
        lateral: [lateral; 2],
        torsion: 0.0,
    }
}

fn load(force: [f64; 3], moment: [f64; 3]) -> Load {
    Load { force, moment }
}

/// Every pile balanced with the load, moved as the cap says, and with the force of its stiffness.
fn check(group: &Group, on: Load, result: &Equilibrium) {
    let (mut force, mut moment) = (on.force, on.moment);
    let mut size = 0.0_f64;
    for (pile, found) in group.piles().iter().zip(&result.piles) {
        let whole = at_origin(found.on_cap, pile.head);
        for i in 0..3 {
            force[i] += whole.force[i];
            moment[i] += whole.moment[i];
        }
        size = size.max(found.axial.abs()).max(found.planes[0].shear.abs());
        let [e1, e2, e3] = pile.axes();
        let turned = cross(result.rotation, pile.head);
        let moved: [f64; 3] = std::array::from_fn(|i| result.displacement[i] + turned[i]);
        let largest = moved.iter().fold(1e-9_f64, |m, v| m.max(v.abs()));
        let same = |a: f64, b: f64| assert!((a - b).abs() < 1e-9 * largest, "{a} vs {b}");
        same(found.settlement, dot(moved, e3));
        same(found.planes[0].displacement, dot(moved, e1));
        same(found.planes[1].displacement, dot(moved, e2));
        // The slope along the pile: how a point one metre down moves, less the head.
        let below = cross(result.rotation, e3);
        close(found.planes[0].slope, dot(below, e1), 1e-9);
        close(found.planes[1].slope, dot(below, e2), 1e-9);
        let (axial, works) = match pile.tension {
            _ if found.settlement >= 0.0 => (pile.stiffness.axial, 1.0),
            Tension::Same => (pile.stiffness.axial, 1.0),
            Tension::Stiffness(k) => (k, 1.0),
            Tension::Separates => (0.0, 0.0),
        };
        assert_eq!(found.separated, works == 0.0);
        assert!((found.axial - axial * found.settlement).abs() < 1e-3);
        for (p, k) in found.planes.iter().zip(pile.stiffness.lateral) {
            let shear = works * (k.displacement * p.displacement + k.coupling * p.slope);
            let turning = works * (k.coupling * p.displacement + k.rotation * p.slope);
            assert!((p.shear - shear).abs() < 1e-3 && (p.moment - turning).abs() < 1e-3);
        }
        // Local forces back to global ones.
        for i in 0..3 {
            let [a, b] = found.planes;
            let on_pile = found.axial * e3[i] + a.shear * e1[i] + b.shear * e2[i];
            assert!((found.on_cap.force[i] + on_pile).abs() < 1e-6 * size.max(1.0));
        }
    }
    for i in 0..3 {
        assert!(force[i].abs() < 1e-8 * size, "force {i}: {}", force[i]);
        assert!(moment[i].abs() < 1e-7 * size, "moment {i}: {}", moment[i]);
    }
}

/// Six uneven piles, four of them battered.
fn uneven(tension: Tension) -> Vec<Pile> {
    [
        ([1.8, 1.1, 0.0], 0.25, 0.3, 310e6),
        ([-1.7, 1.2, 0.0], 0.15, 2.4, 260e6),
        ([-1.9, -1.0, 0.1], 0.2, 3.9, 300e6),
        ([1.6, -1.3, 0.0], 0.1, -0.7, 350e6),
        ([0.1, 0.9, -0.2], 0.0, 0.0, 280e6),
        ([-0.2, -1.2, 0.0], 0.0, 1.0, 270e6),
    ]
    .map(|(at, batter, azimuth, axial)| Pile {
        head: at,
        batter,
        azimuth,
        stiffness: HeadStiffness {
            axial,
            lateral: [plane(22e6, 25e6, 60e6), plane(15e6, 18e6, 45e6)],
            torsion: 8e6,
        },
        tension,
    })
    .to_vec()
}

#[test]
fn vertical_piles_follow_the_formula_of_the_inertia() {
    // V/n ± M·d/Σd², with moments about both axes, and a lateral load shared evenly.
    let places = [
        [1.5, 0.9],
        [-1.5, 0.9],
        [0.0, 0.9],
        [1.5, -0.9],
        [-1.5, -0.9],
        [0.0, -0.9],
    ];
    let stiffness = head(200e6, plane(12e6, 0.0, 0.0));
    let piles = places.map(|[x, y]| Pile::vertical([x, y, 0.0], stiffness, Tension::Same));
    let group = Group::new(piles.to_vec()).unwrap();
    let on = load([60e3, 0.0, -3e6], [350e3, 500e3, 0.0]);
    let found = group.solve(on).unwrap();
    check(&group, on, &found);
    for (pile, [x, y]) in found.piles.iter().zip(places) {
        // A positive moment about x lifts +y, and one about y presses +x.
        let axial = 500e3 - 350e3 * y / (6.0 * 0.81) + 500e3 * x / (4.0 * 2.25);
        close(pile.axial, axial, 1e-10);
        close(pile.planes[0].shear, 10e3, 1e-10);
    }
}

#[test]
fn battered_pair_takes_the_lateral_load_with_axial_forces() {
    // Hinged at one point: N1, N2 = V/(2cos ψ) ± H/(2sin ψ).
    let batter = 0.3;
    let pile = |azimuth| Pile {
        batter,
        azimuth,
        ..Pile::vertical([0.0; 3], head(150e6, NONE), Tension::Same)
    };
    let pi = std::f64::consts::PI;
    let piles = [0.0, 0.5 * pi, pi, 1.5 * pi].map(pile);
    let mut piles = piles.to_vec();
    for pile in &mut piles {
        // Some stiffness to hold the turn of the cap about the common point.
        pile.stiffness.lateral = [plane(0.0, 0.0, 1e6); 2];
    }
    let group = Group::new(piles).unwrap();
    let on = load([80e3, 0.0, -1e6], [0.0; 3]);
    let found = group.solve(on).unwrap();
    check(&group, on, &found);
    let (s, c) = math::sin_cos(batter);
    close(
        found.piles[0].axial,
        1e6 / (4.0 * c) + 80e3 / (2.0 * s),
        1e-9,
    );
    close(
        found.piles[2].axial,
        1e6 / (4.0 * c) - 80e3 / (2.0 * s),
        1e-9,
    );
    close(found.piles[1].axial, 1e6 / (4.0 * c), 1e-9);
}

#[test]
fn uneven_groups_balance_with_and_without_tension() {
    let mut separated = 0;
    let mut pulled = 0;
    for tension in [
        Tension::Same,
        Tension::Stiffness(90e6),
        Tension::Stiffness(0.0),
        Tension::Separates,
    ] {
        let group = Group::new(uneven(tension)).unwrap();
        for i in 0..40 {
            let t = f64::from(i);
            let wave = |a: f64| math::sin(a * t + a);
            let on = load(
                [
                    250e3 * wave(1.3),
                    200e3 * wave(0.7),
                    -1.2e6 + 700e3 * wave(2.1),
                ],
                [1.5e6 * wave(0.4), 1.8e6 * wave(1.9), 200e3 * wave(3.0)],
            );
            match group.solve(on) {
                Ok(found) => {
                    check(&group, on, &found);
                    separated += found.piles.iter().filter(|p| p.separated).count();
                    pulled += found.piles.iter().filter(|p| p.settlement < 0.0).count();
                }
                // Only piles that separate may leave the cap without equilibrium.
                Err(error) => {
                    assert_eq!(tension, Tension::Separates, "{}", error.message);
                    println!("{i}: {}", error.message);
                }
            }
        }
    }
    assert!(separated > 20 && pulled > 100, "{separated} {pulled}");
}

#[test]
fn a_pile_without_force_stays_and_loose_groups_are_errors() {
    // The load at the kern: the far piles have no force at all.
    let places = [[1.0, 0.5], [1.0, -0.5], [-1.0, 0.5], [-1.0, -0.5]];
    let stiffness = head(180e6, plane(9e6, 0.0, 0.0));
    for tension in [Tension::Separates, Tension::Stiffness(0.0)] {
        let piles = places.map(|[x, y]| Pile::vertical([x, y, 0.0], stiffness, tension));
        let group = Group::new(piles.to_vec()).unwrap();
        let found = group
            .solve(load([0.0, 0.0, -1e6], [0.0, 1e6, 0.0]))
            .unwrap();
        close(found.piles[0].axial, 500e3, 1e-9);
        assert!(found.piles[2].axial.abs() < 1e-3);
        // Beyond the row of piles nothing can hold it.
        let beyond = group.solve(load([0.0, 0.0, -1e6], [0.0, 1.1e6, 0.0]));
        assert_eq!(beyond.unwrap_err().code, "ENG-E-0010");
    }
    let bare = places.map(|[x, y]| Pile::vertical([x, y, 0.0], head(180e6, NONE), Tension::Same));
    let error = Group::new(bare.to_vec())
        .unwrap()
        .solve(load([0.0, 0.0, -1e6], [0.0; 3]));
    assert_eq!(error.unwrap_err().code, "ENG-E-0010");
    assert!(Group::new(Vec::new()).is_err());
    let coupled = head(1e6, plane(1.0, 5.0, 1.0));
    assert!(Group::new(vec![Pile::vertical([0.0; 3], coupled, Tension::Same)]).is_err());
}

#[test]
fn iterating_gives_the_pile_on_its_curves() {
    // Two piles with a wide cap that hardly turns: each is a fixed head with half of the load.
    let table = vec![(0.0, 0.0), (0.004, 30e3), (0.02, 70e3), (0.06, 90e3)];
    let ground = py::user(table).unwrap();
    let span = Span {
        length: 14.0,
        elements: 70,
        stiffness: 45e6,
        ground: Some([&ground; 2]),
    };
    let pile = bending::Pile::new(vec![span], 0.0, 1.0).unwrap();
    let update = |axial: f64| {
        let pile = &pile;
        move |_: usize, forces: &PileForces| {
            let mut lateral = [NONE; 2];
            for (lateral, plane) in lateral.iter_mut().zip(forces.planes) {
                let state = pile.solve(bending::Head {
                    push: Push::Displacement(plane.displacement),
                    turn: Turn::Slope(plane.slope),
                })?;
                *lateral = pile.head_stiffness(&state, Linearization::Secant)?;
            }
            Ok(HeadStiffness {
                axial,
                lateral,
                torsion: 1e6,
            })
        }
    };
    let start = head(1e14, LateralStiffness::long_pile(45e6, 7.5e6).unwrap());
    let piles = [-2.0, 2.0].map(|y| Pile::vertical([0.0, y, 0.0], start, Tension::Same));
    let group = Group::new(piles.to_vec()).unwrap();
    // The load pushes along the line of piles, whose axial stiffness keeps the cap level.
    let on = load([0.0, 240e3, -500e3], [0.0; 3]);
    let found = group.iterate(on, 1e-9, 100, update(1e14)).unwrap();
    let alone = pile
        .solve(bending::Head {
            push: Push::Force(120e3),
            turn: Turn::Slope(0.0),
        })
        .unwrap();
    for pile in &found.piles {
        // Axis 2 of a vertical pile along x is −y.
        close(pile.planes[1].shear, -120e3, 1e-8);
        close(pile.planes[1].moment, -alone.stations[0].moment, 1e-4);
        close(
            pile.planes[1].displacement,
            -alone.stations[0].displacement,
            1e-4,
        );
    }
}
