//! Concentrated forces on webs and flanges, against hand calculations and a plate solved by
//! finite elements; see `provenance/ENG-CNX-003.md`.
use engine_connections::web::{with_moment, Crippling, Spread, Stiffeners, Web};
use engine_connections::yield_line::ColumnFlange;
use engine_core::math;
use std::f64::consts::PI;

fn near(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance * b.abs(), "{a} is not {b}");
}

fn web(end: Option<f64>) -> Web {
    Web {
        thickness: 0.01,
        count: 1,
        bearing: 0.02,
        end,
    }
}

#[test]
fn the_force_spreads_up_to_the_end_of_the_member() {
    let spread = |end_zone| Spread {
        depth: 0.03,
        slope: 2.5,
        end_zone,
    };
    // 20 mm and 75 mm at each side.
    let length = |end, zone| web(end).yielding_length(spread(zone)).unwrap();
    near(length(None, 0.0), 0.17, 1e-12);
    near(length(Some(0.3), 0.2), 0.17, 1e-12);
    // Near the end that side gains nothing, and at the very end there is nothing beyond.
    near(length(Some(0.1), 0.2), 0.095, 1e-12);
    near(length(Some(0.004), 0.2), 0.089, 1e-12);
    // Without a rule, the web that exists.
    near(length(Some(0.05), 0.0), 0.135, 1e-12);
    let force = web(None).yielding(spread(0.0), 300e6).unwrap();
    near(force, 0.17 * 0.01 * 300e6, 1e-12);
    // Two walls of a tube.
    let tube = Web {
        count: 2,
        ..web(None)
    };
    near(
        tube.yielding(spread(0.0), 300e6).unwrap(),
        2.0 * force,
        1e-12,
    );
}

#[test]
fn crippling_is_the_fit_that_it_says() {
    let fit = Crippling {
        coefficient: 0.6,
        slope: 3.0,
        offset: 0.0,
        exponent: 1.5,
    };
    let found = web(None)
        .crippling(&fit, [0.0225, 0.4], [200e9, 300e6])
        .unwrap();
    // 1 + 3·0.05·(2/3)³ = 1.044444, and √(200e9·300e6·2.25) = 3.674235e8·… by hand.
    let by_hand = 0.6 * 1e-4 * (1.0 + 0.15 * 8.0 / 27.0) * math::sqrt(200e9 * 300e6 * 2.25);
    near(found, by_hand, 1e-12);
}

/// Load of a web with one half-wave between flanges, by beam elements along the member: the
/// energy of a plate with `w = f(x) sin(πy/h)`.
fn numerical(end: f64, height: f64, plate: f64, poisson: f64) -> f64 {
    let k = PI / height;
    let (left, right) = (40, 160);
    let far = 4.0 * height;
    let count = left + right + 1;
    let place = |i: usize| {
        if i <= left {
            end * (i as f64 / left as f64 - 1.0)
        } else {
            far * (i - left) as f64 / right as f64
        }
    };
    let mut matrix = vec![vec![0.0; 2 * count]; 2 * count];
    // Gauss points of order 7.
    let (a, b) = (
        math::sqrt(3.0 / 7.0 - 2.0 / 7.0 * math::sqrt(1.2)),
        math::sqrt(3.0 / 7.0 + 2.0 / 7.0 * math::sqrt(1.2)),
    );
    let w = math::sqrt(30.0) / 36.0;
    let points = [(-b, 0.5 - w), (-a, 0.5 + w), (a, 0.5 + w), (b, 0.5 - w)];
    for e in 0..count - 1 {
        let l = place(e + 1) - place(e);
        for (point, weight) in points {
            let s = (point + 1.0) / 2.0;
            let f = [
                1.0 - 3.0 * s * s + 2.0 * s * s * s,
                l * (s - 2.0 * s * s + s * s * s),
                3.0 * s * s - 2.0 * s * s * s,
                l * (s * s * s - s * s),
            ];
            let d = [
                (6.0 * s * s - 6.0 * s) / l,
                1.0 - 4.0 * s + 3.0 * s * s,
                (6.0 * s - 6.0 * s * s) / l,
                3.0 * s * s - 2.0 * s,
            ];
            let c = [
                (12.0 * s - 6.0) / (l * l),
                (6.0 * s - 4.0) / l,
                (6.0 - 12.0 * s) / (l * l),
                (6.0 * s - 2.0) / l,
            ];
            for i in 0..4 {
                for j in 0..4 {
                    let bent = c[i] * c[j] + k * k * k * k * f[i] * f[j]
                        - poisson * k * k * (f[i] * c[j] + c[i] * f[j]);
                    let twisted = 2.0 * (1.0 - poisson) * k * k * d[i] * d[j];
                    matrix[2 * e + i][2 * e + j] += plate * (bent + twisted) * l * weight / 2.0;
                }
            }
        }
    }
    // Movement of the loaded line for a unit force there, by elimination.
    let n = 2 * count;
    let mut force = vec![0.0; n];
    force[2 * left] = 1.0;
    for i in 0..n {
        for j in i + 1..n.min(i + 4) {
            let ratio = matrix[j][i] / matrix[i][i];
            let (above, below) = matrix.split_at_mut(j);
            let pairs = below[0].iter_mut().zip(&above[i]);
            for (own, pivot) in pairs.take(n.min(i + 4)).skip(i) {
                *own -= ratio * pivot;
            }
            force[j] -= ratio * force[i];
        }
    }
    for i in (0..n).rev() {
        for j in i + 1..n.min(i + 4) {
            force[i] -= matrix[i][j] * force[j];
        }
        force[i] /= matrix[i][i];
    }
    1.0 / (k * k * force[2 * left])
}

#[test]
fn a_web_buckles_as_a_plate_at_any_distance_from_the_end() {
    let (height, modulus) = (0.4, 200e9);
    for poisson in [0.0, 0.3] {
        let plate = modulus * 1e-6 / (12.0 * (1.0 - poisson * poisson));
        for end in [0.01, 0.05, 0.1, 0.2, 0.4, 1.0] {
            let found = web(Some(end)).critical(height, modulus, poisson).unwrap();
            near(found, numerical(end, height, plate, poisson), 1e-5);
        }
        let whole = web(None).critical(height, modulus, poisson).unwrap();
        near(whole, 4.0 * PI * plate / height, 1e-12);
        let half = web(Some(0.0)).critical(height, modulus, poisson).unwrap();
        near(half / whole, (1.0 - poisson) * (3.0 + poisson) / 8.0, 1e-9);
    }
}

#[test]
fn a_moment_presses_one_half() {
    // 40 kN on 0.2 m, and 1 kN·m, which is 10 kN at the middle of each half.
    near(with_moment(40e3, 1e3, 0.2).unwrap(), 60e3, 1e-12);
    near(with_moment(40e3, 0.0, 0.0).unwrap(), 40e3, 1e-12);
    assert!(with_moment(40e3, 1e3, 0.0).is_err());
}

#[test]
fn stiffeners_work_as_a_cross() {
    let two = Stiffeners {
        count: 2,
        width: 0.1,
        thickness: 0.012,
        length: 0.3,
        clip: 0.02,
    };
    let [flange, along] = two.areas().unwrap();
    near(flange, 2.0 * 0.08 * 0.012, 1e-12);
    near(along, 2.0 * 0.26 * 0.012, 1e-12);
    let [area, inertia] = two.column(0.01, 0.25).unwrap();
    near(area, 2.0 * 0.1 * 0.012 + 0.25 * 0.01, 1e-12);
    let cube = |v: f64| v * v * v;
    let cross = 0.012 * (cube(0.21) - cube(0.01)) / 12.0 + 0.25 * cube(0.01) / 12.0;
    near(inertia, cross, 1e-12);
    // One alone, by the parallel axes.
    let one = Stiffeners { count: 1, ..two };
    let [area, inertia] = one.column(0.01, 0.25).unwrap();
    let parts = [
        (0.0012, 0.055, 0.012 * 1e-3 / 12.0),
        (0.0025, 0.0, 0.25e-6 / 12.0),
    ];
    let center = parts.iter().map(|p| p.0 * p.1).sum::<f64>() / area;
    let own = parts
        .iter()
        .map(|p| p.2 + p.0 * (p.1 - center) * (p.1 - center));
    near(inertia, own.sum(), 1e-12);
}

/// Work over the height of the bolts, so far away that the beam only pulls.
fn pull(rows: &[f64], stiffener: Option<[f64; 2]>, end: Option<f64>) -> f64 {
    let far = 1e5;
    let flange = ColumnFlange {
        width: 0.3,
        gage: 0.12,
        rows: rows.iter().map(|y| y + far).collect(),
        stiffener: stiffener.map(|s| s.map(|y| y + far)),
        end: end.map(|y| y + far),
    };
    flange.moment().unwrap().work / far
}

/// In units of the plastic moment per width. A row turns a strip up to a hinge across the flange,
/// at a distance s: half of the flange folds there, `b/s` in both halves, and at the web and at
/// the bolts, `4 s/g` in both halves; twice, because each fold turns both ways.
#[test]
fn a_flange_folds_as_by_hand() {
    let (b, g): (f64, f64) = (0.3, 0.12);
    let root = math::sqrt(b / g);
    // Each side of a row: 2b/s + 8s/g, least with s = √(bg)/2.
    let side = |s: f64| 2.0 * b / s + 8.0 * s / g;
    near(side(math::sqrt(b * g) / 2.0), 8.0 * root, 1e-12);
    near(pull(&[0.0], None, None), 16.0 * root, 1e-4);
    // Two rows close together share a pattern; the engine can find a better one, not a worse one.
    let both = pull(&[0.0, -0.1], None, None);
    let by_hand = 16.0 * root + 8.0 * 0.1 / g;
    assert!(both <= by_hand * (1.0 + 1e-6) && both > 0.9 * by_hand);
    // And two far away do not help each other.
    near(pull(&[0.0, -2.0], None, None), 32.0 * root, 1e-3);
    // A plate between them, at 40 mm of each one, stops both hinges there.
    let held = pull(&[0.045, -0.045], Some([-0.005, 0.005]), None);
    near(held, 2.0 * (8.0 * root + side(0.04)), 1e-4);
    assert!(held > pull(&[0.045, -0.045], None, None));
    // At the end of the column, the piece above the row can turn about the web without a hinge.
    let end = pull(&[0.0], None, Some(0.05));
    assert!(end <= 8.0 * root + 8.0 * 0.05 / g + 1e-6 && end > 8.0 * root);
    near(pull(&[0.0], None, Some(3.0)), 16.0 * root, 1e-4);
}
