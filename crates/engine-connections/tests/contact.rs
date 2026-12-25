//! Plates on a support with anchors, against closed solutions and integration on a grid.
use engine_connections::base_plate::{around, bending, Line};
use engine_connections::contact::*;
use engine_connections::{Action, Plate, Point};
use engine_core::math;
use engine_core::Real;

fn close(a: Real, b: Real, tolerance: Real) {
    assert!((a - b).abs() <= tolerance, "{a} is not {b} ± {tolerance}");
}

fn support(limit: Option<Real>) -> Bearing {
    Bearing {
        modulus: 5e10,
        limit,
    }
}

fn anchor(at: Point, limit: Option<Real>) -> Anchor {
    Anchor {
        at,
        stiffness: 2.5e8,
        limit,
    }
}

/// Compression, with moments about both axes, at the origin.
fn load(n: Real, mx: Real, my: Real) -> Action {
    Action::out_of_plane(-n, [mx, my], [0.0, 0.0])
}

#[test]
fn a_plate_without_anchors_is_a_rectangular_footing() {
    let plate = Plate::rectangle([0.6, 0.4], 0.03).unwrap();
    let contact = Contact::new(&plate, support(None), vec![]).unwrap();
    // Inside the kern: N/A (1 + 6e/L).
    let state = contact.state(&load(480e3, 0.0, 480e3 * 0.05)).unwrap();
    close(state.peak_pressure, 480e3 / 0.24 * 1.5, 1.0);
    close(state.contact_area, 0.24, 1e-12);
    // Outside: a triangle whose center is under the load.
    let state = contact.state(&load(480e3, 0.0, 480e3 * 0.2)).unwrap();
    close(state.peak_pressure, 2.0 * 480e3 / (0.4 * 3.0 * 0.1), 10.0);
    close(state.contact_area, 0.4 * 0.3, 1e-9);
    // A positive moment about y presses the +x side, where the resultant goes.
    close(state.compression_at.unwrap()[0], 0.2, 1e-9);
    let error = contact.state(&load(480e3, 0.0, 480e3 * 0.301)).unwrap_err();
    assert_eq!(error.code, "ENG-E-0007");
    assert!(contact.state(&load(-1.0, 0.0, 0.0)).is_err());
}

#[test]
fn one_way_bending_with_anchors_matches_the_cracked_section() {
    let plate = Plate::rectangle([0.5, 0.4], 0.03).unwrap();
    let anchors = [-0.15, 0.15].map(|y| anchor([-0.2, y], None)).to_vec();
    let contact = Contact::new(&plate, support(None), anchors).unwrap();
    let (n, m) = (150e3, 60e3);
    let state = contact.state(&load(n, 0.0, m)).unwrap();
    // Depth c of the pressure from +x: strains give the tension for each c, and the balance of
    // moments about the anchors is solved by halving.
    let (mut low, mut high) = (1e-6, 0.45);
    let tension = |c: Real| {
        // With a pressure p at the edge, T / C = k (0.45 − c) / (E c² b / 2).
        let ratio = 2.0 * 2.5e8 * (0.45 - c) / (5e10 * 0.4 * c * c / 2.0);
        n * ratio / (1.0 - ratio)
    };
    for _ in 0..200 {
        let c = (low + high) / 2.0;
        let t = tension(c);
        // Negative means more tension than compression: c is too small.
        let moment = (n + t) * (0.25 - c / 3.0) + t * 0.2;
        if t < 0.0 || moment > m {
            low = c;
        } else {
            high = c;
        }
    }
    let t = tension(high);
    close(state.anchors[0] + state.anchors[1], t, 1e-3);
    close(state.anchors[0], state.anchors[1], 1e-6);
    close(state.contact_area, high * 0.4, 1e-9);
    close(state.peak_pressure, 2.0 * (n + t) / (0.4 * high), 1.0);
}

/// A concave plate with four different anchors.
fn uneven(limits: bool) -> Contact {
    let limit = |v: Real| limits.then_some(v);
    let outline = vec![
        [-0.3, -0.2],
        [0.25, -0.25],
        [0.3, 0.1],
        [0.05, 0.12],
        [0.02, 0.3],
        [-0.28, 0.25],
    ];
    let plate = Plate::new(outline, 0.03).unwrap();
    let anchors = vec![
        anchor([-0.25, -0.15], limit(180e3)),
        anchor([0.2, -0.2], limit(120e3)),
        anchor([0.2, 0.05], limit(150e3)),
        anchor([-0.2, 0.2], limit(200e3)),
    ];
    Contact::new(&plate, support(limit(18e6)), anchors).unwrap()
}

fn plate_of_uneven(at: Point) -> bool {
    let sides = [
        [-0.3, -0.2],
        [0.25, -0.25],
        [0.3, 0.1],
        [0.05, 0.12],
        [0.02, 0.3],
        [-0.28, 0.25],
    ];
    Plate::new(sides.to_vec(), 0.03).unwrap().contains(at)
}

#[test]
fn two_way_bending_balances_on_a_grid() {
    let step = 0.002;
    let grid: Vec<Point> = (0..300)
        .flat_map(|i| (0..300).map(move |j| (i, j)))
        .map(|(i, j)| [i, j].map(|k| -0.3 + (k as Real + 0.5) * step))
        .filter(|p| plate_of_uneven(*p))
        .collect();
    for limits in [false, true] {
        let contact = uneven(limits);
        for (n, mx, my) in [
            (500e3, 20e3, -35e3),
            (200e3, -25e3, 40e3),
            (-150e3, 12e3, 9e3),
        ] {
            let action = load(n, mx, my);
            let state = contact.state(&action).unwrap();
            let mut sum = [0.0; 3];
            for p in &grid {
                let f = -contact.pressure(&state, *p) * step * step;
                sum = [sum[0] + f, sum[1] + p[1] * f, sum[2] - p[0] * f];
            }
            for (a, t) in contact.anchors().iter().zip(&state.anchors) {
                let lift = state.motion.at(a.at)[2];
                let wanted = (a.stiffness * lift).max(0.0);
                close(*t, a.limit.map_or(wanted, |l| wanted.min(l)), 1e-3);
                sum = [sum[0] + t, sum[1] + a.at[1] * t, sum[2] - a.at[0] * t];
            }
            close(sum[0], -n, 2e3);
            close(sum[1], mx, 400.0);
            close(sum[2], my, 400.0);
            // The tangent stiffness predicts a small change of the motion.
            let more = Action::out_of_plane(-n - 5.0, [mx + 2.0, my - 3.0], [0.0; 2]);
            let next = contact.state(&more).unwrap().motion;
            let change = [
                next.translation[2] - state.motion.translation[2],
                next.rotation[0] - state.motion.rotation[0],
                next.rotation[1] - state.motion.rotation[1],
            ];
            for (row, wanted) in state.stiffness.iter().zip([-5.0, 2.0, -3.0]) {
                let force: Real = row.iter().zip(change).map(|(k, u)| k * u).sum();
                close(force, wanted, 0.01);
            }
        }
    }
}

#[test]
fn plastic_limit_is_the_block_solution_and_the_last_load_with_balance() {
    // Uniform pressure on a depth Y and two anchors in tension.
    let plate = Plate::rectangle([0.5, 0.4], 0.03).unwrap();
    let anchors = [-0.15, 0.15]
        .map(|y| anchor([-0.2, y], Some(100e3)))
        .to_vec();
    let contact = Contact::new(&plate, support(Some(15e6)), anchors).unwrap();
    let depth = (300e3 + 200e3) / (15e6 * 0.4);
    let wanted = 500e3 * (0.25 - depth / 2.0) + 200e3 * 0.2;
    let limit = contact
        .strength(&load(0.0, 0.0, 1.0), &load(300e3, 0.0, 0.0))
        .unwrap();
    close(limit.factor, wanted, 1e-6 * wanted);
    // Two moments and uplift: just below the limit there is balance, and just above there is not.
    let contact = uneven(true);
    for (n, mx, my) in [(900e3, 60e3, -90e3), (-100e3, 10e3, 20e3), (0.0, -1.0, 2.0)] {
        let action = load(n, mx, my);
        let factor = contact
            .strength(&action, &load(0.0, 0.0, 0.0))
            .unwrap()
            .factor;
        assert!(contact.state(&action.times(0.995 * factor)).is_ok());
        assert!(contact.state(&action.times(1.005 * factor)).is_err());
    }
    // More steady load than the support takes.
    assert!(contact
        .strength(&load(0.0, 1.0, 0.0), &load(1e8, 0.0, 0.0))
        .is_err());
    // Nothing holds an uplift, nor a load outside a plate without anchors.
    let bare = Contact::new(&plate, support(Some(15e6)), vec![]).unwrap();
    for action in [load(-1e3, 0.0, 0.0), load(75e3, 34e3, 28e3)] {
        let limit = bare.strength(&action, &load(0.0, 0.0, 0.0)).unwrap();
        close(limit.factor, 0.0, 1e-6);
    }
    assert!(uneven(false)
        .strength(&load(1.0, 0.0, 0.0), &load(0.0, 0.0, 0.0))
        .is_err());
}

#[test]
fn plate_bending_at_a_line() {
    let plate = Plate::rectangle([0.5, 0.4], 0.03).unwrap();
    let anchors = vec![anchor([-0.2, 0.0], None)];
    let contact = Contact::new(&plate, support(None), anchors).unwrap();
    let state = contact.state(&load(400e3, 0.0, 0.0)).unwrap();
    // Pure compression: uniform pressure p on a cantilever of 0.1 m.
    let p = 400e3 / 0.2;
    let [right, left, top, _] = around([0.15, 0.12]);
    let at_right = bending(&contact, &state, right).unwrap();
    close(at_right.per_width(), p * 0.1 * 0.1 / 2.0, 1e-6);
    close(at_right.shear, p * 0.1 * 0.4, 1e-4);
    close(
        at_right.thickness(0.4, 250e6).unwrap(),
        0.0126491106406735,
        1e-12,
    );
    close(bending(&contact, &state, top).unwrap().width, 0.5, 1e-12);
    // Pulled: the anchor bends the plate the other way.
    let state = contact.state(&load(100e3, 0.0, 40e3)).unwrap();
    let at_left = bending(&contact, &state, left).unwrap();
    assert!(state.anchors[0] > 0.0);
    close(at_left.anchors, -state.anchors[0] * 0.05, 1e-6);
    // A line across a corner at 45°.
    let state = contact.state(&load(400e3, 0.0, 0.0)).unwrap();
    let corner = Line {
        at: [0.25 - 0.1, 0.2],
        outward: [2.0, 2.0],
    };
    let at_corner = bending(&contact, &state, corner).unwrap();
    let side = 0.1 * math::sqrt(2.0);
    close(at_corner.width, side, 1e-12);
    // A triangle of height side/2: area × height / 3.
    close(at_corner.pressure, p * 0.005 * side / 6.0, 1e-6);
    let outside = Line {
        at: [0.3, 0.0],
        outward: [1.0, 0.0],
    };
    assert!(bending(&contact, &state, outside).is_err());
}
