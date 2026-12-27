//! Pile on p-y curves against the closed forms of Hetényi, a power series, and equilibrium; and
//! Broms against published examples and against the collapse of a pile on p-y curves.
use engine_core::math;
use engine_geo::pile::bending::*;
use engine_geo::pile::broms::{self, Broms, Failure};
use engine_geo::pile::curves;
use engine_geo::pile::group::LateralStiffness;
use engine_geo::py::{self, PyCurve};

const EI: f64 = 60e6;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1e-12),
        "{actual} vs {expected}"
    );
}

/// Linear ground of `k` N/m² up to a displacement that no test reaches.
fn linear(k: f64) -> PyCurve {
    py::user(vec![(0.0, 0.0), (10.0, 10.0 * k)]).unwrap()
}

/// Elastic up to `limit`, N/m, at `yielding`, m, and constant from there on.
fn plastic(limit: f64, yielding: f64) -> PyCurve {
    py::user(vec![(0.0, 0.0), (yielding, limit), (2.0 * yielding, limit)]).unwrap()
}

fn span(length: f64, elements: usize, ground: Option<[&PyCurve; 2]>) -> Span<'_> {
    Span {
        length,
        elements,
        stiffness: EI,
        ground,
    }
}

fn free(force: f64, moment: f64) -> Head {
    Head {
        push: Push::Force(force),
        turn: Turn::Moment(moment),
    }
}

/// Small dense system by elimination with pivots.
fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> [f64; N] {
    for k in 0..N {
        let p = (k..N)
            .max_by(|&i, &j| a[i][k].abs().total_cmp(&a[j][k].abs()))
            .unwrap();
        a.swap(k, p);
        b.swap(k, p);
        for i in 0..N {
            if i != k {
                let f = a[i][k] / a[k][k];
                let row = a[k];
                a[i].iter_mut().zip(row).for_each(|(x, y)| *x -= f * y);
                b[i] -= f * b[k];
            }
        }
    }
    std::array::from_fn(|i| b[i] / a[i][i])
}

/// y, y', y'', y''' of each solution of `EI·y'''' + n·z·y = 0` or `EI·y'''' + k·y = 0` that
/// starts with one of those four equal to 1, by its power series.
fn series(z: f64, k: f64, grows: bool) -> [[f64; 4]; 4] {
    let shift = if grows { 5 } else { 4 };
    let mut found = [[0.0; 4]; 4];
    for (start, column) in found.iter_mut().enumerate() {
        let mut a = [0.0_f64; 120];
        a[start] = [1.0, 1.0, 0.5, 1.0 / 6.0][start];
        for n in 4..120 {
            if n >= shift {
                let m = n as f64;
                a[n] = -k / EI * a[n - shift] / (m * (m - 1.0) * (m - 2.0) * (m - 3.0));
            }
        }
        for (order, value) in column.iter_mut().enumerate() {
            *value = (order..120)
                .rev()
                .map(|n| {
                    let falling: f64 = (0..order).map(|i| (n - i) as f64).product();
                    a[n] * falling * math::powi(z, (n - order) as i32)
                })
                .sum();
        }
    }
    found
}

/// Starting values of a pile with a free toe, a head force, and a moment or a fixed head.
fn exact(length: f64, k: f64, grows: bool, force: f64, moment: Option<f64>) -> [f64; 4] {
    let toe = series(length, k, grows);
    let mut a = [[0.0; 4]; 4];
    for start in 0..4 {
        a[0][start] = toe[start][2];
        a[1][start] = toe[start][3];
    }
    a[2][3] = 1.0;
    a[3][if moment.is_some() { 2 } else { 1 }] = 1.0;
    solve(a, [0.0, 0.0, force / EI, -moment.unwrap_or(0.0) / EI])
}

fn compare(state: &Bending, start: [f64; 4], k: f64, grows: bool, tolerance: f64) {
    let size = |value: fn(&Station) -> f64| {
        state
            .stations
            .iter()
            .map(value)
            .fold(0.0, |m: f64, v| m.max(v.abs()))
    };
    let largest = [
        size(|s| s.displacement),
        size(|s| s.slope),
        size(|s| s.moment),
        size(|s| s.shear),
    ];
    for station in &state.stations {
        let basis = series(station.depth, k, grows);
        let at = |order: usize| (0..4).map(|i| start[i] * basis[i][order]).sum::<f64>();
        let expected = [at(0), at(1), -EI * at(2), EI * at(3)];
        let found = [
            station.displacement,
            station.slope,
            station.moment,
            station.shear,
        ];
        for i in 0..4 {
            assert!(
                (found[i] - expected[i]).abs() <= tolerance * largest[i],
                "{i} at {}: {} vs {}",
                station.depth,
                found[i],
                expected[i]
            );
        }
    }
}

#[test]
fn finite_pile_on_uniform_and_growing_ground() {
    let (length, k) = (9.0, 12e6);
    let ground = linear(k);
    let pile = Pile::new(vec![span(length, 40, Some([&ground; 2]))], 0.0, 1.0).unwrap();
    let state = pile.solve(free(150e3, -220e3)).unwrap();
    compare(
        &state,
        exact(length, k, false, 150e3, Some(-220e3)),
        k,
        false,
        2e-6,
    );
    assert!(!state.beyond_curves);

    // Ground n·z in two spans, and half of it by the multiplier.
    let n = 9e6;
    let (zero, middle, bottom) = (linear(0.0), linear(2.0 * n * 4.0), linear(2.0 * n * length));
    let spans = vec![
        span(4.0, 24, Some([&zero, &middle])),
        span(5.0, 24, Some([&middle, &bottom])),
    ];
    let pile = Pile::new(spans, 0.0, 0.5).unwrap();
    let head = Head {
        push: Push::Force(200e3),
        turn: Turn::Slope(0.0),
    };
    let state = pile.solve(head).unwrap();
    let start = exact(length, n, true, 200e3, None);
    compare(&state, start, n, true, 5e-6);
    // Long pile in this ground: y = 0.93·H·T³/EI (FHWA/RD-85/106, eq. 6.81).
    let t = math::powf(EI / n, 0.2);
    close(
        state.stations[0].displacement,
        0.93 * 200e3 * t * t * t / EI,
        5e-3,
    );
}

#[test]
fn error_falls_with_the_fourth_power() {
    let (length, k) = (9.0, 12e6);
    let ground = linear(k);
    let start = exact(length, k, false, 150e3, Some(0.0));
    let error = |elements| {
        let pile = Pile::new(vec![span(length, elements, Some([&ground; 2]))], 0.0, 1.0).unwrap();
        let state = pile.solve(free(150e3, 0.0)).unwrap();
        (state.stations[0].displacement - start[0]).abs()
    };
    assert!(error(8) / error(16) > 12.0, "{} {}", error(8), error(16));
}

#[test]
fn axial_force_against_hetenyi() {
    // y = e^(−az)·(A·cos bz + B·sin bz), a, b = √(√(k/4EI) ∓ P/4EI), for a very long pile.
    let (k, force) = (12e6, 100e3);
    let ground = linear(k);
    let root = math::sqrt(k / (4.0 * EI));
    let critical = math::sqrt(k * EI);
    for part in [0.0, 0.3, 0.7] {
        let p = part * critical;
        let (a, b) = (
            math::sqrt(root - p / (4.0 * EI)),
            math::sqrt(root + p / (4.0 * EI)),
        );
        // y'' = 0 and EI·y''' + P·y' = H at the head.
        let second = [a * a - b * b, -2.0 * a * b];
        let first = [-a, b];
        let third = [
            -a * second[0] - b * second[1],
            -a * second[1] + b * second[0],
        ];
        let [x, y] = solve(
            [
                second,
                [EI * third[0] + p * first[0], EI * third[1] + p * first[1]],
            ],
            [0.0, force],
        );
        let pile = Pile::new(vec![span(60.0, 400, Some([&ground; 2]))], p, 1.0).unwrap();
        let state = pile.solve(free(force, 0.0)).unwrap();
        close(state.stations[0].displacement, x, 1e-5);
        close(state.stations[0].slope, -a * x + b * y, 1e-5);
    }
    // A long pile with a free head buckles at √(k·EI).
    let pile = |p| Pile::new(vec![span(60.0, 400, Some([&ground; 2]))], p, 1.0).unwrap();
    assert!(pile(0.99 * critical).solve(free(force, 0.0)).is_ok());
    let error = pile(1.01 * critical).solve(free(force, 0.0)).unwrap_err();
    assert!(error.message.contains("buckles"), "{}", error.message);
}

#[test]
fn head_conditions_agree_and_the_free_length_is_a_lever() {
    let (soft, hard) = (plastic(40e3, 0.01), plastic(220e3, 0.006));
    let pile = Pile::new(vec![span(12.0, 60, Some([&soft, &hard]))], 300e3, 0.8).unwrap();
    let state = pile.solve(free(180e3, -90e3)).unwrap();
    let head = state.stations[0];
    // The same head movement gives the same forces.
    let moved = Head {
        push: Push::Displacement(head.displacement),
        turn: Turn::Slope(head.slope),
    };
    let same = pile.solve(moved).unwrap().stations[0];
    close(same.shear, 180e3, 1e-8);
    close(same.moment, -90e3, 1e-8);
    // The secant stiffness gives them back; the tangent one predicts a small change.
    let secant = pile.head_stiffness(&state, Linearization::Secant).unwrap();
    close(
        secant.displacement * head.displacement + secant.coupling * head.slope,
        180e3,
        1e-7,
    );
    close(
        secant.coupling * head.displacement + secant.rotation * head.slope,
        -90e3,
        1e-7,
    );
    let tangent = pile.head_stiffness(&state, Linearization::Tangent).unwrap();
    let after = pile.solve(free(180.01e3, -90e3)).unwrap().stations[0];
    let (y, slope) = (
        after.displacement - head.displacement,
        after.slope - head.slope,
    );
    close(
        tangent.displacement * y + tangent.coupling * slope,
        10.0,
        2e-3,
    );
    // A spring between a free and a fixed head.
    let spring = |stiffness| {
        let head = Head {
            push: Push::Force(180e3),
            turn: Turn::Spring(stiffness),
        };
        pile.solve(head).unwrap().stations[0]
    };
    let held = spring(30e6);
    close(held.moment, -30e6 * held.slope, 1e-9);
    let fixed = pile
        .solve(Head {
            push: Push::Force(180e3),
            turn: Turn::Slope(0.0),
        })
        .unwrap();
    close(spring(1e16).moment, fixed.stations[0].moment, 1e-5);

    // Equilibrium of everything under the head, with the axial force on the deflection.
    let (mut force, mut turning) = (0.0, 0.0);
    for pair in state.stations.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let h = b.depth - a.depth;
        force += 0.5 * h * (a.ground + b.ground);
        turning +=
            h * (a.ground * (2.0 * a.depth + b.depth) + b.ground * (a.depth + 2.0 * b.depth)) / 6.0;
    }
    let toe = state.stations[60];
    assert!((180e3 + force).abs() < 500.0, "{force}");
    assert!((-90e3 + turning + 300e3 * (toe.displacement - head.displacement)).abs() < 3e3);
    assert!(toe.moment.abs() < 1e-3 && toe.shear.abs() < 1e-3);

    // Two metres above the ground are the same as their moment at the ground.
    let grounded = Pile::new(vec![span(12.0, 60, Some([&soft, &hard]))], 0.0, 1.0).unwrap();
    let spans = vec![span(2.0, 2, None), span(12.0, 60, Some([&soft, &hard]))];
    let tall = Pile::new(spans, 0.0, 1.0)
        .unwrap()
        .solve(free(90e3, 0.0))
        .unwrap();
    let low = grounded.solve(free(90e3, -180e3)).unwrap();
    close(
        tall.stations[2].displacement,
        low.stations[0].displacement,
        1e-8,
    );
}

#[test]
fn long_pile_stiffness_and_pinned_head() {
    let k = 12e6;
    let ground = linear(k);
    let pile = Pile::new(vec![span(40.0, 300, Some([&ground; 2]))], 0.0, 1.0).unwrap();
    let state = pile.solve(free(1e3, 0.0)).unwrap();
    let found = pile.head_stiffness(&state, Linearization::Tangent).unwrap();
    let closed = LateralStiffness::long_pile(EI, k).unwrap();
    close(found.displacement, closed.displacement, 1e-5);
    close(found.coupling, closed.coupling, 1e-5);
    close(found.rotation, closed.rotation, 1e-5);
    close(
        closed.pinned().unwrap().displacement * state.stations[0].displacement,
        1e3,
        1e-5,
    );
    close(
        characteristic_length(EI, k).unwrap(),
        math::powf(4.0 * EI / k, 0.25),
        1e-14,
    );
}

#[test]
fn matlock_layers_beyond_their_table_and_errors() {
    let curve = |depth: f64| {
        let soil = py::MatlockParams {
            depth_m: Some(depth),
            diameter_m: Some(0.6),
            undrained_strength_pa: Some(40e3),
            effective_vertical_stress_pa: Some(8e3 * depth),
            j: Some(0.5),
            epsilon_50: Some(0.01),
        };
        let sampling = py::Sampling {
            positive_y_m: (1..40)
                .map(|i| 0.12 * math::powi(f64::from(i) / 40.0, 3))
                .collect(),
            plateau_y_m: Some(0.2),
        };
        py::matlock_soft_clay(&soil, &sampling).unwrap().curve
    };
    let curves: Vec<PyCurve> = (0..=10).map(|i| curve(f64::from(i))).collect();
    let spans = |n| {
        curves
            .windows(2)
            .map(|p| span(1.0, n, Some([&p[0], &p[1]])))
            .collect::<Vec<_>>()
    };
    let coarse = Pile::new(spans(5), 500e3, 1.0).unwrap();
    let fine = Pile::new(spans(40), 500e3, 1.0).unwrap();
    for force in [1e3, 60e3, 150e3] {
        let (a, b) = (
            coarse.solve(free(force, 0.0)).unwrap(),
            fine.solve(free(force, 0.0)).unwrap(),
        );
        close(a.largest_moment().moment, b.largest_moment().moment, 3e-3);
        close(a.stations[0].displacement, b.stations[0].displacement, 1e-3);
        assert!(a.iterations < 40, "{}", a.iterations);
    }
    let far = coarse.solve(free(400e3, 0.0)).unwrap();
    assert!(far.beyond_curves && far.stations[0].displacement > 0.2);
    let error = coarse.solve(free(2e6, 0.0)).unwrap_err();
    assert_eq!(error.code, "ENG-E-0010");
    assert!(error.message.contains("cannot hold"), "{}", error.message);
    assert_eq!(
        coarse.solve(free(f64::NAN, 0.0)).unwrap_err().code,
        "ENG-E-0008"
    );
    assert!(Pile::new(vec![span(1.0, 1, None)], 0.0, 1.0).is_err());
}

#[test]
fn curves_by_layers_and_a_head_moved_by_its_cap() {
    let soil = py::MatlockParams {
        depth_m: Some(2.0),
        diameter_m: Some(0.6),
        undrained_strength_pa: Some(40e3),
        effective_vertical_stress_pa: Some(16e3),
        j: Some(0.5),
        epsilon_50: Some(0.01),
    };
    let clay = curves::matlock(&soil).unwrap();
    // p = pu/2·(y/yc)^⅓, with yc = 15 mm.
    let ultimate = (3.0 + 0.4 + 0.5 * 2.0 / 0.6) * 40e3 * 0.6;
    for y in [1e-3, 5e-3, 0.03, 0.1] {
        let p = 0.5 * ultimate * math::cbrt(y / 0.015);
        close(clay.at(y).unwrap(), p, 0.01);
        close(clay.at(-y).unwrap(), -p, 0.01);
    }
    close(clay.at(0.2).unwrap(), ultimate, 1e-12);

    let pile = Pile::new(vec![span(12.0, 40, Some([&clay, &clay]))], 300e3, 0.7).unwrap();
    for (y, slope) in [(4e-3, -1e-3), (-0.02, 5e-3)] {
        let (state, k) = pile.moved(y, slope, false).unwrap();
        let head = state.stations[0];
        close(head.displacement, y, 1e-12);
        close(head.slope, slope, 1e-12);
        close(k.displacement * y + k.coupling * slope, head.shear, 1e-7);
        close(k.coupling * y + k.rotation * slope, head.moment, 1e-7);
        let (state, k) = pile.moved(y, slope, true).unwrap();
        let head = state.stations[0];
        assert!(head.moment.abs() < 1e-3);
        close(k.displacement * y, head.shear, 1e-7);
        assert_eq!((k.coupling, k.rotation), (0.0, 0.0));
    }
    // A cap leaves movements that are only rounding across the load.
    let (_, still) = pile.moved(0.0, 0.0, false).unwrap();
    for (y, slope) in [(1.5e-20, -2.1e-20), (-2.8e-20, 3.9e-20)] {
        let (_, k) = pile.moved(y, slope, false).unwrap();
        close(k.displacement, still.displacement, 1e-9);
    }
}

#[test]
fn a_compressed_pile_leans_on_ground_that_stiffens() {
    // Soft for the first 2 cm: there Newton's method from rest meets a pile that buckles, and yet
    // the ground beyond takes the load.
    let table = vec![(0.0, 0.0), (0.02, 500.0), (0.05, 100e3), (0.1, 110e3)];
    let ground = py::user(table).unwrap();
    let mut whole = span(10.0, 40, Some([&ground; 2]));
    whole.stiffness = 10e6;
    let pile = Pile::new(vec![whole], 400e3, 1.0).unwrap();
    let head = pile.solve(free(60e3, 0.0)).unwrap().stations[0];
    close(head.shear, 60e3, 1e-8);
    // It is the first state with that load: less movement takes less.
    let moved = |part: f64| {
        let push = Push::Displacement(part * head.displacement);
        pile.solve(Head {
            push,
            turn: Turn::Moment(0.0),
        })
        .unwrap()
        .stations[0]
            .shear
    };
    close(moved(1.0), 60e3, 1e-6);
    for i in 1..20 {
        assert!(moved(f64::from(i) / 20.0) < 60e3);
    }
}

#[test]
fn rounding_does_not_pass_for_equilibrium() {
    // More than the ground holds. With the ground exhausted the stiffness is singular but for
    // rounding, and these once gave a pile 10¹⁰ m away with another shear at its head. Yielding
    // in cm and limit in kN/m of the curves; length and decimal logarithm of EI of the spans.
    let cases = [
        (
            [1200e3, 840e3],
            [
                [3, 194],
                [8, 61],
                [2, 192],
                [7, 91],
                [5, 31],
                [2, 89],
                [6, 175],
            ],
            [
                [2.0, 9.0],
                [0.7, 8.0],
                [0.7, 9.0],
                [3.5, 8.0],
                [3.0, 7.0],
                [2.7, 7.0],
            ],
        ),
        (
            [800e3, 800e3],
            [
                [5, 109],
                [4, 85],
                [8, 30],
                [7, 165],
                [3, 121],
                [2, 92],
                [3, 159],
            ],
            [
                [1.6, 7.0],
                [3.5, 8.0],
                [2.4, 10.0],
                [0.6, 6.0],
                [0.5, 6.0],
                [2.3, 6.0],
            ],
        ),
        (
            [1200e3, -840e3],
            [
                [8, 170],
                [2, 87],
                [8, 165],
                [7, 159],
                [6, 194],
                [4, 141],
                [4, 181],
            ],
            [
                [2.8, 6.0],
                [2.7, 7.0],
                [2.3, 8.0],
                [1.3, 8.0],
                [1.7, 7.0],
                [1.9, 6.0],
            ],
        ),
    ];
    for ([force, moment], curves, sizes) in cases {
        let curves = curves.map(|[y, p]| {
            py::user(vec![(0.0, 0.0), (0.01 * f64::from(y), 1e3 * f64::from(p))]).unwrap()
        });
        let spans = sizes
            .iter()
            .zip(curves.windows(2))
            .map(|(size, pair)| Span {
                stiffness: math::powf(10.0, size[1]),
                ..span(size[0], 8, Some([&pair[0], &pair[1]]))
            });
        let pile = Pile::new(spans.collect(), 0.0, 1.0).unwrap();
        assert!(pile.solve(free(force, moment)).is_err());
        let head = pile
            .solve(free(0.1 * force, 0.1 * moment))
            .unwrap()
            .stations[0];
        close(head.shear, 0.1 * force, 1e-8);
    }
}

// Broms. Units of the published examples: kip and ft.

fn pile(length: f64, eccentricity: f64, head: broms::Head) -> broms::Case {
    broms::Case {
        width: 1.0,
        length,
        eccentricity,
        yield_moment: 317.0,
        head,
    }
}

fn check(found: Broms, failure: Failure, load: f64) {
    assert_eq!(found.failure, failure);
    close(found.load, load, 4e-3);
}

#[test]
fn broms_published_examples() {
    use broms::Head::{Fixed, Free};
    // FHWA/RD-85/106, 7.1: b = 1 ft, My = 317 kip·ft, su = 1 ksf.
    let clay = |length, e, head| pile(length, e, head).clay(1.0).unwrap();
    check(clay(8.0, 2.0, Free), Failure::Short, 13.4);
    close(clay(8.0, 2.0, Free).moment, 57.0, 1e-2);
    check(clay(60.0, 2.0, Free), Failure::Long, 50.3);
    check(clay(8.52, 0.0, Fixed), Failure::Short, 63.2);
    check(clay(8.6, 0.0, Fixed), Failure::Intermediate, 63.4);
    check(clay(23.7, 0.0, Fixed), Failure::Intermediate, 93.9);
    check(clay(23.9, 0.0, Fixed), Failure::Long, 94.2);
    // Sand of 55 pcf and Kp = 3.54.
    let sand = |length, e, head| pile(length, e, head).sand(0.055, 3.54).unwrap();
    close(sand(8.0, 2.0, Free).moment, 23.7, 4e-3);
    check(sand(19.6, 2.0, Free), Failure::Short, 34.0);
    check(sand(19.8, 2.0, Free), Failure::Long, 34.36);
    check(sand(11.75, 0.0, Fixed), Failure::Short, 40.3);
    check(sand(11.8, 0.0, Fixed), Failure::Intermediate, 40.4);
    check(sand(40.0, 2.0, Fixed), Failure::Long, 56.4);
    // FHWA NHI-05-042, F.4.1: long pile fixed in sand, 219 kN read from a chart with logarithmic
    // scales. The formula gives f = (6·My/q)^⅓ = 3.837 m and q·f²/2 = 201.2 kN.
    let abutment = broms::Case {
        width: 0.356,
        length: 11.5,
        eccentricity: 0.0,
        yield_moment: 257.4e3,
        head: Fixed,
    };
    let found = abutment.sand(8.36e3, 3.06).unwrap();
    assert_eq!(found.failure, Failure::Long);
    close(found.load, 201.2e3, 1e-3);
    close(found.load, 219e3, 0.09);
}

#[test]
fn broms_is_the_collapse_of_a_pile_on_plastic_ground() {
    // The short pile in clay: nothing down to 1.5 widths and 9·su·b below, with a stiff section.
    let (b, su, length, e) = (0.8, 50e3, 6.0, 1.0);
    let ground = plastic(9.0 * su * b, 1e-4);
    let mut dead = span(1.5 * b, 4, None);
    let mut live = span(length - 1.5 * b, 200, Some([&ground; 2]));
    (dead.stiffness, live.stiffness) = (1e13, 1e13);
    let on_curves = Pile::new(vec![dead, live], 0.0, 1.0).unwrap();
    let case = broms::Case {
        width: b,
        length,
        eccentricity: e,
        yield_moment: 1e12,
        head: broms::Head::Free,
    };
    let limit = case.clay(su).unwrap().load;
    let holds = |force: f64| on_curves.solve(free(force, -force * e)).is_ok();
    assert!(holds(0.99 * limit) && !holds(1.005 * limit));
    // With a fixed head it slides.
    let sliding = broms::Case {
        head: broms::Head::Fixed,
        ..case
    }
    .clay(su)
    .unwrap()
    .load;
    let fixed = |force: f64| {
        on_curves
            .solve(Head {
                push: Push::Force(force),
                turn: Turn::Slope(0.0),
            })
            .is_ok()
    };
    assert!(fixed(0.999 * sliding) && !fixed(1.001 * sliding));
}

/// Exact: `EI·y'''' + P·y'' + k·y = 0` along the ground, joined to a free length, whose
/// determinant first vanishes at these loads.
#[test]
fn buckling_of_a_pile_that_stands_out() {
    let (fixed, pinned) = (Turn::Slope(0.0), Turn::Moment(0.0));
    for (k, out, inside, held, turn, expected) in [
        (20e6, 5.0, 12.0, false, pinned, 3131674.7357488577),
        (20e6, 5.0, 12.0, true, fixed, 34621556.77909146),
        (5e6, 3.0, 6.0, false, fixed, 14723959.614464542),
        (5e6, 8.0, 10.0, true, pinned, 10284402.345931467),
    ] {
        // Half of the ground, by the multiplier of a group, twice as stiff.
        let ground = linear(2.0 * k);
        let spans = vec![
            span(out, 20, None),
            span(inside, 80, Some([&ground, &ground])),
        ];
        let pile = Pile::new(spans, 1e3, 0.5).unwrap();
        let found = pile.buckling(held, turn, 0.01).unwrap();
        close(found.load, expected, 1e-6);
        let length = std::f64::consts::PI * math::sqrt(EI / expected);
        close(found.effective_length, length, 1e-6);
    }
    // Between a free and a fixed head, and with a ground that gives way.
    let ground = plastic(20e3, 0.001);
    let spans = vec![
        span(5.0, 10, None),
        span(12.0, 40, Some([&ground, &ground])),
    ];
    let pile = Pile::new(spans, 0.0, 1.0).unwrap();
    let load = |turn, y| pile.buckling(false, turn, y).unwrap().load;
    let spring = load(Turn::Spring(10e6), 0.001);
    assert!(load(pinned, 0.001) < spring && spring < load(fixed, 0.001));
    close(load(pinned, 0.001), 3131674.7357488577, 1e-5);
    assert!(load(pinned, 0.02) < load(pinned, 0.001));
    assert_eq!(
        pile.buckling(false, pinned, 0.0).unwrap_err().code,
        "ENG-E-0010"
    );
}
