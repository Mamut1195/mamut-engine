//! Bolt and weld groups, against published values, hand solutions, and equilibrium.
use engine_connections::group::*;
use engine_connections::{Action, Bolt, Point, Weld};
use engine_core::math;
use engine_core::Real;
use std::f64::consts::{FRAC_PI_2, PI};

fn close(a: Real, b: Real, tolerance: Real) {
    assert!((a - b).abs() <= tolerance, "{a} is not {b} ± {tolerance}");
}

fn bolt(x: Real, y: Real) -> Bolt {
    Bolt {
        at: [x, y],
        diameter: 0.02,
        hole: 0.022,
    }
}

/// Force and moment about the origin of loads at some points.
fn resultant(loads: impl Iterator<Item = (Point, [Real; 3])>) -> [Real; 6] {
    let mut sum = [0.0; 6];
    for ([x, y], [fx, fy, fz]) in loads {
        let one = [fx, fy, fz, y * fz, -x * fz, x * fy - y * fx];
        for (total, value) in sum.iter_mut().zip(one) {
            *total += value;
        }
    }
    sum
}

fn six(action: &Action) -> [Real; 6] {
    let a = action.about([0.0, 0.0]);
    let ([a, b, c], [d, e, f]) = (a.force, a.moment);
    [a, b, c, d, e, f]
}

#[test]
fn elastic_forces_balance_any_action_and_follow_the_stiffness() {
    let bolts = [bolt(0.03, 0.01), bolt(0.21, 0.05), bolt(0.08, 0.32)];
    let welds = Weld::path(&[[0.0, 0.0], [0.25, 0.1], [0.2, 0.4]], 0.006).unwrap();
    let of_bolts = Stiffness {
        shear: 3e8,
        axial: 5e8,
    };
    let of_welds = Stiffness {
        shear: 4e11,
        axial: 7e11,
    };
    let group = Elastic::new()
        .with_bolts(&bolts, of_bolts)
        .unwrap()
        .with_welds(&welds, of_welds)
        .unwrap();
    let action = Action {
        force: [40e3, -90e3, 25e3],
        moment: [3e3, -7e3, 11e3],
        at: [0.5, -0.2],
    };
    let state = group.solve(&action).unwrap();
    // The welds, integrated in small pieces.
    let mut loads: Vec<_> = bolts
        .iter()
        .map(|b| b.at)
        .zip(state.bolts.clone())
        .collect();
    let count = 2000;
    for (weld, [a, b]) in welds.iter().zip(&state.welds) {
        for i in 0..count {
            let s = (i as Real + 0.5) / count as Real;
            let at = [0, 1].map(|k| weld.from[k] + s * (weld.to[k] - weld.from[k]));
            let part = weld.length() / count as Real;
            loads.push((at, [0, 1, 2].map(|k| part * (a[k] + s * (b[k] - a[k])))));
        }
    }
    let k = group.stiffness();
    let motion: Vec<_> = state
        .motion
        .translation
        .iter()
        .chain(&state.motion.rotation)
        .collect();
    for (i, (sum, wanted)) in resultant(loads.into_iter())
        .iter()
        .zip(six(&action))
        .enumerate()
    {
        close(*sum, wanted, 0.01);
        close((0..6).map(|j| k[i][j] * motion[j]).sum(), wanted, 1e-6);
    }
}

#[test]
fn a_symmetric_group_shares_shear_equally_and_a_line_has_no_moment_about_itself() {
    let k = Stiffness {
        shear: 1.0,
        axial: 1.0,
    };
    let bolts = Bolt::grid([2, 3], [0.1, 0.08], 0.02, 0.022).unwrap();
    let group = Elastic::new().with_bolts(&bolts, k).unwrap();
    let state = group
        .solve(&Action::in_plane([60.0, 0.0], [0.0, 0.0]))
        .unwrap();
    for f in &state.bolts {
        close(f[0], 10.0, 1e-12);
        close(f[1], 0.0, 1e-12);
    }
    let line = [bolt(0.1, 0.1), bolt(0.2, 0.2), bolt(0.4, 0.4)];
    let line = Elastic::new().with_bolts(&line, k).unwrap();
    let on_line = |moment| line.solve(&Action::out_of_plane(9.0, moment, [0.3, 0.3]));
    assert!(on_line([1.0, 1.0]).is_err());
    let state = on_line([1.0, -1.0]).unwrap();
    let sum = resultant([[0.1; 2], [0.2; 2], [0.4; 2]].into_iter().zip(state.bolts));
    close(sum[2], 9.0, 1e-12);
    close(sum[3], 9.0 * 0.3 + 1.0, 1e-12);
    let one = Elastic::new().with_bolts(&[bolt(0.3, 0.1)], k).unwrap();
    assert!(one.solve(&Action::in_plane([5.0, 1.0], [0.3, 0.1])).is_ok());
    assert!(one
        .solve(&Action::in_plane([5.0, 1.0], [0.0, 0.1]))
        .is_err());
}

/// Lue et al. (2017): 2 × 6 bolts, 5.5 in × 3 in, load 16 in away at an angle from the
/// vertical, with their curve. In inches and bolt strengths.
fn lue() -> (Vec<Bolt>, Exponential) {
    let curve = Exponential::new(1.0, 10.0, 0.55, 0.34).unwrap();
    (
        Bolt::grid([2, 6], [5.5, 3.0], 0.875, 0.9375).unwrap(),
        curve,
    )
}

fn inclined(degrees: Real, x: Real) -> Action {
    let (s, c) = math::sin_cos(degrees * PI / 180.0);
    Action::in_plane([s, -c], [x, 0.0])
}

#[test]
fn coefficients_of_lue_for_a_bolt_group() {
    let (bolts, curve) = lue();
    let k = Stiffness {
        shear: 1.0,
        axial: 1.0,
    };
    let elastic = Elastic::new().with_bolts(&bolts, k).unwrap();
    let ultimate = Ultimate::new().with_bolts(&bolts, &curve).unwrap();
    for (angle, by_elastic, by_center) in [
        (0.0, 2.837, 3.554),
        (15.0, 2.787, 3.618),
        (30.0, 2.933, 3.921),
        (45.0, 3.329, 4.554),
        (60.0, 4.166, 5.710),
        (75.0, 6.072, 7.902),
        (80.0, 7.273, 8.993),
        (85.0, 9.085, 10.334),
    ] {
        let action = inclined(angle, 16.0);
        let (_, [shear, _]) = elastic.solve(&action).unwrap().most_sheared_bolt().unwrap();
        close(1.0 / shear, by_elastic, 0.0015);
        close(
            ultimate.strength(&action).unwrap().factor,
            by_center,
            0.0025,
        );
    }
    // Their example at 80°: center 1.403 in to the left and 8.3477 in away.
    let state = ultimate.strength(&inclined(80.0, 16.0)).unwrap();
    let center = state.center.unwrap();
    close(center[0].abs(), 1.4032, 0.002);
    close(center[1].abs(), 8.3477, 0.003);
    close(state.deformations[state.critical], 0.34, 1e-12);
    let sizes = state.forces.iter().map(|f| math::hypot(f[0], f[1]) * 24.3);
    close(sizes.fold(Real::INFINITY, Real::min), 12.095, 0.02);
    // Without eccentricity every bolt is at the limit.
    let straight = ultimate.strength(&inclined(90.0, 16.0)).unwrap();
    close(straight.factor, 12.0 * curve.load(0.34, 0.0), 1e-9);
    assert!(straight.center.is_none());
}

#[test]
fn coefficients_of_iwankiw_for_a_line_of_bolts() {
    let bolts = Bolt::grid([1, 9], [1.0, 3.0], 0.75, 0.8125).unwrap();
    let curve = Exponential::new(1.0, 10.0, 0.55, 0.34).unwrap();
    let group = Ultimate::new().with_bolts(&bolts, &curve).unwrap();
    // Printed values at 36 in.
    for (angle, printed) in [
        (15.0, 1.59),
        (30.0, 1.74),
        (45.0, 2.07),
        (60.0, 2.75),
        (75.0, 4.3),
    ] {
        let factor = group.strength(&inclined(angle, 36.0)).unwrap().factor;
        close(factor, printed, 0.007 * printed);
    }
    // At 2 in the center is far away and the printed values pass the solution by up to 5 %.
    // These come from another method: the least energy at a given load, with the load at
    // which the largest deformation is 0.34 in.
    for (angle, exact) in [(30.0, 8.3869), (60.0, 8.2718)] {
        let factor = group.strength(&inclined(angle, 2.0)).unwrap().factor;
        close(factor, exact, 1e-4);
    }
}

/// Weld whose strength grows by half across its axis, where it also breaks sooner.
struct Fillet;

impl Response for Fillet {
    fn load(&self, deformation: Real, angle: Real) -> Real {
        let used = deformation / (0.8 * self.limit(angle));
        let grown = 1.0 + 0.5 * math::powf(math::sin(angle), 1.5);
        300e6 * grown * math::powf((used * (1.9 - 0.9 * used)).max(0.0), 0.3)
    }

    fn limit(&self, angle: Real) -> Real {
        0.0016 * math::powf(angle * 180.0 / PI + 6.0, -0.65)
    }
}

#[test]
fn weld_groups_balance_and_break_at_one_piece() {
    let welds = Weld::path(&[[0.12, 0.0], [0.0, 0.0], [0.0, 0.25], [0.07, 0.25]], 0.006).unwrap();
    let pieces = 24;
    let group = Ultimate::new().with_welds(&welds, pieces, &Fillet).unwrap();
    let at = |weld: &Weld, i: usize| {
        let s = (i as Real + 0.5) / pieces as Real;
        [0, 1].map(|k| weld.from[k] + s * (weld.to[k] - weld.from[k]))
    };
    let places: Vec<Point> = welds
        .iter()
        .flat_map(|w| (0..pieces).map(move |i| at(w, i)))
        .collect();
    for (force, x, twist) in [
        ([0.0, -1e3], 0.3, 0.0),
        ([700.0, -300.0], 0.05, 40.0),
        ([-900.0, 20.0], 0.02, -300.0),
        ([0.0, 0.0], 0.0, 100.0),
        ([1.0, 2.0], 0.04, 0.0),
    ] {
        let mut action = Action::in_plane(force, [x, 0.1]);
        action.moment[2] = twist;
        let state = group.strength(&action).unwrap();
        let loads = places
            .iter()
            .zip(&state.forces)
            .map(|(p, f)| (*p, [f[0], f[1], 0.0]));
        let wanted = six(&action.times(state.factor));
        let size = state
            .forces
            .iter()
            .map(|f| math::hypot(f[0], f[1]))
            .sum::<Real>();
        for (sum, wanted) in resultant(loads).iter().zip(wanted) {
            close(*sum, wanted, 2e-8 * size);
        }
        // Each piece moves with the rigid part, and only one is at its limit.
        let mut most: Real = 0.0;
        for (i, (p, d)) in places.iter().zip(&state.deformations).enumerate() {
            let [ux, uy, _] = state.motion.at(*p);
            close(math::hypot(ux, uy), *d, 1e-15);
            let weld = &welds[i / pieces];
            let along = (weld.to[0] - weld.from[0]) * ux + (weld.to[1] - weld.from[1]) * uy;
            let angle = math::acos((along.abs() / weld.length() / d).min(1.0));
            most = most.max(d / Fillet.limit(angle));
        }
        close(most, 1.0, 1e-9);
    }
    // Pulled straight across, a weld has 1.5 times its strength along.
    let single = Ultimate::new()
        .with_welds(&welds[1..2], 7, &Fillet)
        .unwrap();
    let pull = |force| {
        single
            .strength(&Action::in_plane(force, [0.0, 0.125]))
            .unwrap()
            .factor
    };
    let ratio = pull([1.0, 0.0]) / pull([0.0, 1.0]);
    close(ratio, 1.5, 1e-9);
}

#[test]
fn curves_give_the_plastic_center_and_the_load_path() {
    // Four equal bolts in pure twist all work at the same radius.
    let bolts = Bolt::grid([2, 2], [0.06, 0.08], 0.02, 0.022).unwrap();
    let line = Polyline::new(&[[0.001, 100e3], [0.008, 130e3]]).unwrap();
    let group = Ultimate::new().with_bolts(&bolts, &line).unwrap();
    let mut twist = Action::in_plane([0.0, 0.0], [3.0, 1.0]);
    twist.moment[2] = 1.0;
    let state = group.strength(&twist).unwrap();
    close(state.factor, 4.0 * 130e3 * 0.05, 1e-6);
    let center = state.center.unwrap();
    close(center[0], 0.0, 1e-9);
    close(center[1], 0.0, 1e-9);
    close(state.motion.rotation[2], 0.008 / 0.05, 1e-12);
    // In the first line of the curve the group is elastic.
    let eighth = group.at_share(&twist, 0.125).unwrap();
    close(eighth.factor, 4.0 * 100e3 * 0.05, 1e-6);
    // Curves by angle meet the ones given at both ends and in between.
    let across = Polyline::new(&[[0.0005, 150e3], [0.002, 200e3]]).unwrap();
    let both = ByAngle::new(vec![(0.0, line.clone()), (FRAC_PI_2, across)]).unwrap();
    close(both.limit(FRAC_PI_2 / 2.0), 0.005, 1e-15);
    close(both.load(0.005, FRAC_PI_2 / 2.0), 165e3, 1e-6);
    close(both.load(0.001, 0.0), 100e3, 1e-6);
    // One bolt cannot take a moment.
    let one = Ultimate::new().with_bolts(&bolts[..1], &line).unwrap();
    assert_eq!(one.strength(&twist).unwrap_err().code, "ENG-E-0007");
    assert!(one
        .strength(&Action::in_plane([3.0, 4.0], bolts[0].at))
        .is_ok());
}
