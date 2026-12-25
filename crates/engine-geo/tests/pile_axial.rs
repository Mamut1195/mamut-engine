//! Load transfer along a pile: closed forms with linear ground, equilibrium, and downdrag.
use engine_core::math;
use engine_geo::pile::axial::{Pile, Span};
use engine_geo::pile::capacity::{Friction, Shaft};
use engine_geo::pile::curves;
use engine_geo::pile::neutral_plane;
use engine_geo::tz::{self, qz, TzCurve, UserTraction};

const EA: f64 = 3e9;
const PERIMETER: f64 = 1.6;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1e-12),
        "{actual} vs {expected}"
    );
}

/// Elastic up to `limit`, Pa, and constant from there on.
fn friction(stiffness: f64, limit: f64) -> TzCurve {
    let yielding = limit / stiffness;
    let points = vec![(0.0, 0.0), (yielding, limit), (2.0 * yielding, limit)];
    tz::user(Some(points), UserTraction::Symmetric).unwrap()
}

fn toe(stiffness: f64, limit: f64) -> qz::QzCurve {
    let yielding = limit / stiffness;
    let table = vec![
        (-1.0, 0.0),
        (0.0, 0.0),
        (yielding, limit),
        (yielding + 1.0, limit),
    ];
    qz::user(Some(table), UserTraction::Explicit).unwrap()
}

fn span(length: f64, friction: [&TzCurve; 2], ground: [f64; 2]) -> Span<'_> {
    Span {
        length,
        steps: 100,
        stiffness: EA,
        perimeter: PERIMETER,
        weight: 0.0,
        friction: Some(friction),
        ground_settlement: ground,
    }
}

#[test]
fn linear_ground_has_the_closed_form() {
    // w'' = m²w with a spring at the toe.
    let (k, tip, length, load) = (20e6, 150e6, 22.0, 900e3);
    let (side, base) = (friction(k, 1e9), toe(tip, 1e10));
    let two = vec![
        span(9.0, [&side, &side], [0.0; 2]),
        span(13.0, [&side, &side], [0.0; 2]),
    ];
    let pile = Pile::new(two, &base).unwrap();
    let found = pile.under_load(load).unwrap();
    let m = math::sqrt(k * PERIMETER / EA);
    let (s, c) = (math::sinh(m * length), math::cosh(m * length));
    let toe_settlement = load / (EA * m * s + tip * c);
    close(found.toe_settlement, toe_settlement, 1e-8);
    close(
        found.head_settlement,
        toe_settlement * (c + tip / (EA * m) * s),
        1e-8,
    );
    close(found.head_load, load, 1e-12);
    for station in &found.stations {
        let up = m * (length - station.depth);
        let force = toe_settlement * (EA * m * math::sinh(up) + tip * math::cosh(up));
        close(station.force, force, 1e-8);
    }
    // In tension the toe comes off, and the shaft alone answers.
    let pulled = pile.under_load(-load).unwrap();
    assert_eq!(pulled.toe_load, 0.0);
    close(pulled.head_settlement, -load * c / (EA * m * s), 1e-8);
}

#[test]
fn friction_that_grows_with_depth_and_weight() {
    // A nearly rigid pile past the limit of its ground: the load is the whole resistance less the
    // weight, with friction from 10 to 70 kPa along the span.
    let (top, bottom, base) = (friction(1e8, 10e3), friction(1e8, 70e3), toe(1e9, 500e3));
    let mut only = span(15.0, [&top, &bottom], [0.0; 2]);
    only.weight = 4e3;
    let pile = Pile::new(vec![only], &base).unwrap();
    let state = pile.at_toe_settlement(0.05).unwrap();
    let resistance = PERIMETER * 15.0 * 40e3 + 500e3;
    close(state.head_load, resistance - 15.0 * 4e3, 1e-12);
    assert!(pile.under_load(resistance).is_err());
    let near = pile.under_load(0.999 * (resistance - 60e3)).unwrap();
    close(near.head_load, 0.999 * (resistance - 60e3), 1e-9);
}

#[test]
fn a_curve_that_softens_is_followed_past_its_peak() {
    let params = tz::ApiTzParams {
        tmax_compression_pa: Some(60e3),
        tmax_tension_pa: Some(60e3),
        zpeak_m: Some(0.004),
        plateau_z_m: Some(0.5),
    };
    let clay = tz::api_clay(params, Some(0.7)).unwrap();
    let base = toe(1e7, 100e3);
    let pile = Pile::new(vec![span(30.0, [&clay, &clay], [0.0; 2])], &base).unwrap();
    let toes: Vec<f64> = (0..200).map(|i| 1e-4 * f64::from(i)).collect();
    let curve = pile.curve(&toes).unwrap();
    let peak = curve.iter().map(|c| c.head_load).fold(0.0, f64::max);
    let last = curve[curve.len() - 1].head_load;
    // The shaft never reaches its peak everywhere at once, because the pile shortens.
    let shaft = PERIMETER * 30.0 * 60e3;
    assert!(peak < shaft + 100e3 && peak > last * 1.05, "{peak} {last}");
    close(last, 0.7 * shaft + 100e3, 2e-3);
    assert!(pile.under_load(1.01 * peak).is_err());
    let found = pile.under_load(0.99 * peak).unwrap();
    close(found.head_load, 0.99 * peak, 1e-9);
}

#[test]
fn downdrag_against_closed_form_and_against_forces_alone() {
    // Linear ground that settles s everywhere, without load or toe: w follows it exactly.
    let (side, nothing) = (friction(20e6, 1e9), toe(1.0, 1e-3));
    let free = Pile::new(vec![span(20.0, [&side, &side], [0.03; 2])], &nothing).unwrap();
    let state = free.under_load(0.0).unwrap();
    close(state.head_settlement, 0.03, 1e-9);
    let rock = toe(1e14, 1e12);
    // The toe curve moves with the ground at the toe, so hold it there by moving the pile back.
    let m = math::sqrt(20e6 * PERIMETER / EA);
    // Settlement that vanishes at the toe, s = s0·(1 − z/L), over a toe that does not move:
    // w = s + A·sinh(m(L − z)), and no force at the head gives A = −s0/(L·m·cosh(mL)).
    let hung = Pile::new(vec![span(20.0, [&side, &side], [0.03, 0.0])], &rock).unwrap();
    let state = hung.under_load(0.0).unwrap();
    let toe_force = EA * 0.03 / 20.0 * (1.0 - 1.0 / math::cosh(20.0 * m));
    // The toe gives way by 3e-8 m.
    close(state.toe_load, toe_force, 1e-5);

    // With stiff friction and a large settlement, the same plane as from the forces alone.
    let (limit, base) = (45e3, toe(1e10, 600e3));
    let stiff = friction(1e9, limit);
    let mut fine = span(20.0, [&stiff, &stiff], [0.4, 0.0]);
    fine.steps = 4000;
    let state = Pile::new(vec![fine], &base)
        .unwrap()
        .under_load(500e3)
        .unwrap();
    let shaft = Shaft::new(PERIMETER, vec![Friction::uniform([0.0, 20.0], limit)]).unwrap();
    let plane = neutral_plane::find(&shaft, &shaft, 20.0, 500e3, state.toe_load).unwrap();
    close(state.neutral_plane.unwrap(), plane.depth, 2e-3);
    close(state.largest_force().force, plane.largest_force, 2e-3);
}

#[test]
fn the_head_curve_gives_the_pile_at_each_settlement() {
    // Shaft weaker in tension, by a shape of its own, and a toe that only pushes.
    let shape = tz::user(
        Some(vec![(0.0, 0.0), (0.002, 0.6), (0.008, 1.0), (0.1, 1.0)]),
        tz::UserTraction::Symmetric,
    )
    .unwrap();
    let curve = |depth: f64| curves::friction(&shape, 4e3 * depth, 3e3 * depth).unwrap();
    let (top, bottom, base) = (curve(0.0), curve(15.0), toe(4e7, 300e3));
    let pile = Pile::new(vec![span(15.0, [&top, &bottom], [0.0; 2])], &base).unwrap();
    let head = pile.head_curve(1.0).unwrap();
    let softer = pile.head_curve(0.5).unwrap();
    for settlement in [-0.05, -0.004, 1e-5, 0.0007, 0.0043, 0.02] {
        let state = pile.at_head_settlement(settlement).unwrap();
        close(state.head_settlement, settlement, 1e-9);
        close(
            head.stiffness(settlement) * settlement,
            state.head_load,
            1e-3,
        );
        close(softer.force(2.0 * settlement), state.head_load, 1e-3);
        close(
            pile.under_load(state.head_load).unwrap().head_load,
            state.head_load,
            1e-9,
        );
    }
    // A movement that is only rounding has the stiffness of a small one.
    for sign in [1.0, -1.0] {
        close(
            head.stiffness(sign * 1e-20),
            head.stiffness(sign * 1e-9),
            1e-6,
        );
    }
    // All the shaft, and the toe only when it pushes.
    let shaft = PERIMETER * 15.0 * 30e3;
    close(head.force(1.0), shaft + 300e3, 1e-9);
    close(head.force(-1.0), -0.75 * shaft, 1e-9);
    let mut heavy = span(15.0, [&top, &bottom], [0.0; 2]);
    heavy.weight = 1e3;
    assert!(Pile::new(vec![heavy], &base)
        .unwrap()
        .head_curve(1.0)
        .is_err());
}
