//! Footings under several columns and strap footings, against statics by hand, integrals and
//! sections taken here without the module, and equilibrium.
use engine_core::math;
use engine_core::EResult;
use engine_geo::footing::*;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} vs {expected}"
    );
}

fn load(n: f64, about: Point) -> Load {
    Load {
        n,
        mx: 0.0,
        my: 0.0,
        about,
    }
}

fn column(n: f64, about: Point, half: f64) -> Column {
    Column {
        load: load(n, about),
        half: [half, half],
    }
}

fn solved(plan: &Plan, columns: &[Column], weight: f64) -> Combined {
    Combined::new(plan, columns, weight).unwrap().unwrap()
}

fn peak(found: Option<Peak>, at: f64, value: f64) {
    let found = found.unwrap();
    close(found.at, at, 1e-7);
    close(found.value, value, 1e-3);
}

/// Shear and moment are zero at both ends.
fn free_ends(section: impl Fn(f64) -> Section, ends: [f64; 2], force: f64) {
    for forces in [section(ends[0]).before, section(ends[1]).after] {
        close(forces.shear, 0.0, 1e-9 * force);
        close(forces.moment, 0.0, 1e-9 * force * (ends[1] - ends[0]));
    }
}

/// 6 m × 2 m from x = 0, 600 kN at 1 m and 900 kN at 13/3 m: 250 kN/m, all by hand.
fn uniform(half: [f64; 2], weight: f64) -> Combined {
    let plan = Plan::rectangle(6.0, 2.0, [3.0, 0.0], 0.0).unwrap();
    let columns = [
        column(600e3, [1.0, 0.0], half[0]),
        column(900e3, [13.0 / 3.0, 0.0], half[1]),
    ];
    solved(&plan, &columns, weight)
}

#[test]
fn two_unequal_columns_by_hand() {
    // The weight goes straight to the ground: it raises the pressure and bends nothing.
    for weight in [0.0, 30e3] {
        let footing = uniform([0.2, 0.25], weight);
        close(footing.pressure().max, 125e3 + weight, 1e-6);
        let bending = footing.bending(Side::B).unwrap();
        // Zero shear at 600/250 m, between the columns: 250·2.4²/2 − 600·1.4.
        peak(bending.top, 2.4, -120e3);
        // The last face, where 6 − 13/3 − 0.25 = 17/12 m stick out: 250·(17/12)²/2.
        peak(
            bending.bottom,
            55.0 / 12.0,
            125e3 * (17.0 / 12.0) * (17.0 / 12.0),
        );
        free_ends(
            |at| footing.section(Side::B, at).unwrap(),
            [0.0, 6.0],
            1500e3,
        );
        let at = |s: f64| footing.section(Side::B, s).unwrap();
        close(at(1.0).before.shear, 250e3, 1e-6);
        close(at(1.0).after.shear, -350e3, 1e-6);
        close(at(1.0).after.moment, 125e3, 1e-6);
        close(at(3.0).before.moment, 1125e3 - 1200e3, 1e-6);
    }
}

#[test]
fn zero_size_takes_the_moment_at_the_axis() {
    let bending = uniform([0.0, 0.0], 0.0).bending(Side::B).unwrap();
    // 250·(5/3)²/2 on the overhang after the second column.
    peak(bending.bottom, 13.0 / 3.0, 125e3 * 25.0 / 9.0);
    peak(bending.top, 2.4, -120e3);
}

#[test]
fn shear_at_a_distance_from_the_faces() {
    let footing = uniform([0.2, 0.25], 0.0);
    let shear = |d| footing.shear(Side::B, d).unwrap();
    let face = 13.0 / 3.0 - 0.25;
    // Before the second column, 250·s − 600.
    peak(shear(0.0), face, 250e3 * face - 600e3);
    peak(shear(0.5), face - 0.5, 250e3 * (face - 0.5) - 600e3);
    // The clear gap is 2.883 m. Twice 1.44 m still fits; twice 1.6 m does not, and the section
    // at 1.6 m from the first face governs; 3 m is more than the gap, which is taken whole.
    peak(shear(1.44), face - 1.44, 250e3 * (face - 1.44) - 600e3);
    peak(shear(1.6), 2.8, 100e3);
    peak(shear(3.0), face, 250e3 * face - 600e3);
    // One column: nothing is left at the overhang and beyond.
    let plan = Plan::rectangle(3.0, 2.0, [0.0, 0.0], 0.0).unwrap();
    let single = solved(&plan, &[column(600e3, [0.3, 0.0], 0.2)], 0.0);
    assert!(single.shear(Side::B, 1.55).unwrap().is_some());
    assert_eq!(single.shear(Side::B, 1.65).unwrap(), None);
}

#[test]
fn columns_that_overlap_along_the_side_count_as_one() {
    // Side by side across the 2 m width: [0.8, 1.2] and [1.1, 1.5] along b.
    let plan = Plan::rectangle(6.0, 2.0, [3.0, 0.0], 0.0).unwrap();
    let columns = [
        column(300e3, [1.0, -0.6], 0.2),
        column(300e3, [1.3, 0.6], 0.2),
        column(900e3, [4.5, 0.1], 0.2),
    ];
    let footing = solved(&plan, &columns, 0.0);
    // ΣN = 1500 at (690 + 4050)/1500 = 3.16 m: e = 0.16 m and p = 250·(1 + 0.16·(s − 3)/3).
    let slope = 250e3 * 0.16 / 3.0;
    let start = 250e3 - 3.0 * slope;
    let v = |s: f64| start * s + slope * s * s / 2.0;
    peak(footing.shear(Side::B, 0.0).unwrap(), 4.3, v(4.3) - 600e3);
    // Just after the first of the pair would be v(1.2) − 300, which is not a section to check.
    let top = footing.bending(Side::B).unwrap().top.unwrap();
    close(v(top.at), 600e3, 1e-3);
}

#[test]
fn moments_of_a_column_and_a_turned_plan() {
    let (angle, center) = (0.4, [12.0, -7.0]);
    let (sin, cos) = math::sin_cos(angle);
    let (b, l) = (7.0, 2.5);
    let plan = Plan::rectangle(b, l, center, angle).unwrap();
    // Position from the start of the sides, force, and moments that press toward +b and +l.
    let data = [
        ([1.1, 1.0], 700e3, 90e3, -40e3),
        ([5.2, 1.4], 1000e3, -150e3, 60e3),
    ];
    let columns = data.map(|([s, t], n, to_b, to_l)| {
        let (u, v) = (s - b / 2.0, t - l / 2.0);
        Column {
            load: Load {
                n,
                // The vector that points where a moment presses is (my, −mx).
                mx: -(to_b * sin + to_l * cos),
                my: to_b * cos - to_l * sin,
                about: [center[0] + u * cos - v * sin, center[1] + u * sin + v * cos],
            },
            half: [0.25, 0.15],
        }
    });
    let footing = solved(&plan, &columns, 20e3);
    assert_eq!(footing.pressure().contact_fraction, 1.0);
    for (i, side, length) in [(0, Side::B, b), (1, Side::L, l)] {
        let points = data.map(|(p, n, to_b, to_l)| (p[i], n, [to_b, to_l][i]));
        close(
            footing.position(side, columns[0].load.about),
            points[0].0,
            1e-12,
        );
        // Linear pressure per length by hand: N/L and 12·M/L³ about the middle.
        let n = points[0].1 + points[1].1;
        let m: f64 = points
            .iter()
            .map(|(s, n, m)| n * (s - length / 2.0) + m)
            .sum();
        let slope = 12.0 * m / (length * length * length);
        let start = n / length - slope * length / 2.0;
        for k in 0..=20 {
            let at = length * (0.013 + f64::from(k) * 0.0487);
            let mut v = start * at + slope * at * at / 2.0;
            let mut moment = start * at * at / 2.0 + slope * at * at * at / 6.0;
            for (s, n, m) in points.iter().filter(|(s, ..)| *s < at) {
                v -= n;
                moment += m - n * (at - s);
            }
            let found = footing.section(side, at).unwrap();
            assert_eq!(found.before, found.after);
            close(found.after.shear, v, 1e-5);
            close(found.after.moment, moment, 1e-5);
        }
        for (s, n, m) in points {
            let jump = footing.section(side, s).unwrap();
            close(jump.after.shear - jump.before.shear, -n, 1e-5);
            close(jump.after.moment - jump.before.moment, m, 1e-5);
        }
        free_ends(
            |at| footing.section(side, at).unwrap(),
            [0.0, length],
            1700e3,
        );
    }
}

#[test]
fn nearly_uniform_pressure_keeps_its_digits() {
    // A slope that is only rounding, or little more, in a turned plan: half of the footing
    // takes half of 600 kN, 0.5 m from the middle, less the half of the column, 0 m away.
    let (sin, cos) = math::sin_cos(0.7);
    let plan = Plan::rectangle(2.0, 3.0, [5.0, 3.0], 0.7).unwrap();
    for e in [0.0, 1e-14, 1e-11, 1e-9, 1e-7, 1e-5] {
        let mut column = column(600e3, [5.0, 3.0], 0.0);
        (column.load.mx, column.load.my) = (-600e3 * e * sin, 600e3 * e * cos);
        let footing = solved(&plan, &[column], 0.0);
        let found = footing.section(Side::B, 1.0).unwrap().before;
        // The pressure changes by 6e/B at the ends: 300·(1 − 1.5·e) kN, and 150 − 600·e/2.
        close(found.shear, 300e3 * (1.0 - 1.5 * e), 1e-6);
        close(found.moment, 150e3 - 300e3 * e, 1e-6);
    }
}

#[test]
fn partial_contact_by_hand() {
    // 400 kN at 2 m and 800 kN at 5.75 m: the resultant is at 4.5 m, 1.5 m from the end, so
    // the ground presses 4.5 m, from s = 1.5 m, with a triangle up to 2·1200/4.5 kN/m.
    let plan = Plan::rectangle(6.0, 2.0, [3.0, 0.0], 0.0).unwrap();
    let columns = [
        column(400e3, [2.0, 0.0], 0.2),
        column(800e3, [5.75, 0.0], 0.25),
    ];
    let footing = solved(&plan, &columns, 0.0);
    close(footing.pressure().contact_fraction, 0.75, 1e-9);
    let slope = 2.0 * 1200e3 / (4.5 * 4.5);
    let at = |s: f64| footing.section(Side::B, s).unwrap().after;
    close(at(1.2).shear, 0.0, 1e-3);
    close(at(1.7).shear, slope * 0.02, 1e-3);
    // Zero shear where slope·x²/2 = 400, x from the edge of the contact.
    let x = math::sqrt(800e3 / slope);
    let top = footing.bending(Side::B).unwrap().top;
    peak(top, 1.5 + x, 400e3 * x / 3.0 - 400e3 * (x - 0.5));
    free_ends(
        |at| footing.section(Side::B, at).unwrap(),
        [0.0, 6.0],
        1200e3,
    );
}

#[test]
fn one_column_is_the_cut_of_the_plan() {
    let plan = Plan::rectangle(3.0, 2.0, [0.4, -0.3], 0.0).unwrap();
    // Uplift with moments in both directions.
    let load = Load {
        n: 500e3,
        mx: 120e3,
        my: 600e3,
        about: [0.0, 0.0],
    };
    let (half, weight, d) = ([0.2, 0.3], 18e3, 0.35);
    let footing = solved(&plan, &[Column { load, half }], weight);
    let plane = footing.pressure().plane;
    assert!(footing.pressure().contact_fraction < 0.95);
    let (mut most, mut least, mut shear) = ([0.0_f64; 2], [0.0_f64; 2], [0.0_f64; 2]);
    // Faces of the column, side by side: direction, sign, and end of the footing.
    for (i, sense, end) in [(0, -1.0, 1.1), (0, 1.0, 1.9), (1, -1.0, 1.3), (1, 1.0, 0.7)] {
        let beyond = |at: f64| {
            let (mut point, mut direction) = ([0.0; 2], [0.0; 2]);
            point[i] = sense * at;
            direction[1 - i] = if i == 0 { -sense } else { sense };
            let cut = plan.cut(plane, Line { point, direction }).unwrap();
            let load = weight * [2.0, 3.0][i] * (end - at);
            (cut.force - load, cut.moment - load * (end - at) / 2.0)
        };
        let (_, moment) = beyond(half[i]);
        (most[i], least[i]) = (most[i].max(moment), least[i].min(moment));
        shear[i] = shear[i].max(beyond(half[i] + d).0.abs());
    }
    for (i, side) in [Side::B, Side::L].into_iter().enumerate() {
        let bending = footing.bending(side).unwrap();
        close(bending.bottom.unwrap().value, most[i], 1e-3);
        close(bending.top.map_or(0.0, |p| p.value), least[i], 1e-3);
        let found = footing.shear(side, d).unwrap().unwrap().value;
        close(found.abs(), shear[i], 1e-3);
    }
}

/// Integrals of the net pressure over the part of an upright plan before `at`: force and
/// moment about the section, with the midpoint rule.
fn before(plane: Plane, weight: f64, size: Point, at: f64) -> [f64; 2] {
    let (nx, ny) = (600, 400);
    let (dx, dy) = (at / f64::from(nx), size[1] / f64::from(ny));
    let mut sum = [0.0; 2];
    for i in 0..nx {
        let x = (f64::from(i) + 0.5) * dx;
        for j in 0..ny {
            let y = (f64::from(j) + 0.5) * dy;
            let force = (plane.pressure([x, y]) - weight) * dx * dy;
            sum[0] += force;
            sum[1] += force * (at - x);
        }
    }
    sum
}

#[test]
fn peaks_match_a_search_with_uplift_in_two_directions() {
    let size = [8.0, 3.0];
    let plan = Plan::rectangle(size[0], size[1], [4.0, 1.5], 0.0).unwrap();
    let spots = [[0.9, 1.0], [3.6, 2.1], [7.1, 1.3]];
    // Forces and moments; the third case pulls the first column, and the fourth has more load
    // on the footing than on the columns.
    let cases = [
        ([200e3, 700e3, 1300e3], [0.0, 30e3, 0.0], 12e3),
        ([900e3, 100e3, 150e3], [-400e3, 500e3, -200e3], 25e3),
        ([-250e3, 900e3, 700e3], [100e3, -250e3, 300e3], 15e3),
        ([60e3, 40e3, 700e3], [-90e3, 80e3, 700e3], 40e3),
        ([500e3, 300e3, 1200e3], [100e3, 900e3, 250e3], -10e3),
    ];
    let mut lifted = 0;
    for (forces, moments, weight) in cases {
        let mut columns = [column(0.0, [0.0; 2], 0.2); 3];
        for (i, c) in columns.iter_mut().enumerate() {
            c.load = Load {
                n: forces[i],
                mx: moments[i] * 0.8,
                my: moments[i],
                about: spots[i],
            };
        }
        let footing = solved(&plan, &columns, weight);
        let pressure = footing.pressure();
        lifted += usize::from(pressure.contact_fraction < 1.0);
        let total: f64 = forces.iter().sum::<f64>() + weight * plan.area();
        for (i, side) in [Side::B, Side::L].into_iter().enumerate() {
            let section = |at: f64| footing.section(side, at).unwrap();
            free_ends(section, [0.0, size[i]], total);
            let (bending, d) = (footing.bending(side).unwrap(), 0.3);
            let shear = footing.shear(side, d).unwrap().unwrap();
            let (mut high, mut low, mut most) = (0.0_f64, 0.0_f64, 0.0_f64);
            let count = 4000;
            for k in 0..=count {
                let at = size[i] * f64::from(k) / f64::from(count);
                let gaps = spots.map(|p| (at - p[i]).abs() - 0.2);
                let clear = gaps.into_iter().fold(f64::INFINITY, f64::min);
                let found = section(at).after;
                if clear >= 0.0 {
                    high = high.max(found.moment);
                    low = low.min(found.moment);
                }
                if clear >= d {
                    most = most.max(found.shear.abs());
                }
            }
            // The search never finds more, and the exact value is at most one step away.
            let step = total * size[i] / f64::from(count);
            for (exact, sampled) in [
                (bending.bottom.map_or(0.0, |p| p.value), high),
                (-bending.top.map_or(0.0, |p| p.value), -low),
                (shear.value.abs(), most),
            ] {
                assert!(exact >= sampled - 1e-3, "{exact} < {sampled}");
                assert!(exact <= sampled + 2.0 * step, "{exact} > {sampled}");
            }
        }
        for at in [2.3, 5.9] {
            let [mut v, mut m] = before(pressure.plane, weight, size, at);
            for (i, c) in columns
                .iter()
                .enumerate()
                .filter(|(i, _)| spots[*i][0] < at)
            {
                v -= c.load.n;
                m += moments[i] - c.load.n * (at - spots[i][0]);
            }
            let found = footing.section(Side::B, at).unwrap().after;
            close(found.shear, v, 1e-4 * total);
            close(found.moment, m, 1e-4 * total * at);
        }
    }
    assert!(lifted >= 3, "{lifted} cases with uplift");
}

#[test]
fn combined_failures() {
    let plan = Plan::rectangle(4.0, 2.0, [0.0, 0.0], 0.0).unwrap();
    let code = |columns: &[Column], weight| {
        let found = Combined::new(&plan, columns, weight);
        found.unwrap_err().code
    };
    let good = column(100e3, [0.5, 0.0], 0.2);
    assert_eq!(code(&[], 0.0), "ENG-E-0010");
    assert_eq!(code(&[good], f64::NAN), "ENG-E-0008");
    assert_eq!(
        code(&[column(f64::INFINITY, [0.0, 0.0], 0.2)], 0.0),
        "ENG-E-0008"
    );
    assert_eq!(code(&[column(1e5, [0.0, 0.0], -0.2)], 0.0), "ENG-E-0010");
    // Flush with the end is inside; a millimetre more is not.
    assert!(Combined::new(&plan, &[column(1e5, [1.8, 0.0], 0.2)], 90e3).is_ok());
    assert_eq!(code(&[column(1e5, [1.801, 0.0], 0.2)], 90e3), "ENG-E-0010");
    let triangle = Plan::polygon(vec![[0.0, 0.0], [3.0, 0.0], [0.0, 3.0]]).unwrap();
    let found = Combined::new(&triangle, &[column(1e5, [1.0, 1.0], 0.1)], 0.0);
    assert_eq!(found.unwrap_err().code, "ENG-E-0010");

    let pulled = Combined::new(&plan, &[column(-100e3, [0.0, 0.0], 0.2)], 10e3);
    assert_eq!(pulled.unwrap().unwrap_err(), NoEquilibrium::NotCompressed);
    let mut tipped = good;
    tipped.load.my = 160e3;
    let tipped = Combined::new(&plan, &[tipped], 0.0).unwrap().unwrap_err();
    assert!(matches!(tipped, NoEquilibrium::ResultantOutside { .. }));

    let footing = solved(&plan, &[good], 0.0);
    let fails = |at| footing.section(Side::L, at).unwrap_err().code;
    assert_eq!(fails(2.001), "ENG-E-0010");
    assert_eq!(fails(-0.001), "ENG-E-0010");
    assert_eq!(fails(f64::NAN), "ENG-E-0008");
    let fails = |d| footing.shear(Side::B, d).unwrap_err().code;
    assert_eq!(fails(-0.1), "ENG-E-0010");
    assert_eq!(fails(f64::NAN), "ENG-E-0008");
}

/// Boundary footing of 1.6 m × 2.4 m with its column 0.6 m off center, and an interior one of
/// 2.5 m × 2.5 m at 5.2 m, both turned by `angle` about the origin.
fn pair(n: [f64; 2], press: [f64; 2], weight: f64, angle: f64) -> [StrapFooting; 2] {
    let (sin, cos) = math::sin_cos(angle);
    let turned = |[x, y]: Point| [x * cos - y * sin, x * sin + y * cos];
    let footing = |i: usize, size: Point, center: Point, at: Point| StrapFooting {
        plan: Plan::rectangle(size[0], size[1], turned(center), angle).unwrap(),
        column: Column {
            load: Load {
                n: n[i],
                mx: -press[i] * sin,
                my: press[i] * cos,
                about: turned(at),
            },
            half: [0.2, 0.3],
        },
        weight,
    };
    [
        footing(0, [1.6, 2.4], [0.8, 0.0], [0.2, 0.0]),
        footing(1, [2.5, 2.5], [6.0, 0.0], [6.0, 0.0]),
    ]
}

/// Footings joined by one strap without weight.
fn tied(footings: &[StrapFooting; 2]) -> EResult<Result<Straps, StrapFailure>> {
    Straps::new(footings, &[line(0, 1, 0.0)])
}

fn line(first: usize, second: usize, weight: f64) -> StrapLine {
    StrapLine {
        footings: [first, second],
        weight,
    }
}

#[test]
fn strap_by_hand_in_any_direction() {
    for angle in [0.0, 0.7, 2.9, -1.6] {
        let strap = tied(&pair([800e3, 1200e3], [0.0; 2], 25e3, angle));
        let strap = strap.unwrap().unwrap();
        // Moments about the center of the interior footing: R₁·5.2 = 800·5.8.
        let first = 800e3 * 5.8 / 5.2;
        let &[r1, r2] = strap.reactions() else {
            panic!()
        };
        close(r1, first, 1e-5);
        close(r2, 2000e3 - first, 1e-5);
        // Uniform pressure, with the weight.
        let [p1, p2] = strap.pressures() else {
            panic!()
        };
        close(p1.max, first / (1.6 * 2.4) + 25e3, 1e-4);
        close(p2.max, r2 / 6.25 + 25e3, 1e-4);
        close(p2.plane.pressure([0.0, 0.0]), p2.max, 1e-3);
        close(strap.straps()[0].clear()[0], 0.8, 1e-12);
        close(strap.straps()[0].clear()[1], 5.2 - 1.25, 1e-12);
        // Over the clear strap, constant shear and M = R₁·s − 800·(s + 0.6).
        for s in [0.8, 2.0, 3.95] {
            let found = strap.straps()[0].section(s).unwrap().after;
            close(found.shear, first - 800e3, 1e-5);
            close(found.moment, first * s - 800e3 * (s + 0.6), 1e-4);
        }
        // Zero shear at x = 800·1.6/R₁ from the boundary, where M = 400·x − 800·(x − 0.2).
        let bending = strap.straps()[0].bending().unwrap();
        let x = 800e3 * 1.6 / first;
        peak(bending.top, x - 0.8, 160e3 - 400e3 * x);
        // 1.05 m of ground stick out of the interior column. At its first face there is less, by
        // the −800·5.6 + R₁·5 = −18.5 kN·m that the strap brings.
        peak(bending.bottom, 5.4, r2 / 2.5 * 1.05 * 1.05 / 2.0);
        let first_face = strap.straps()[0].section(5.0).unwrap().after.moment;
        let brought = first * 5.0 - 800e3 * 5.6;
        close(first_face, r2 / 2.5 * 1.05 * 1.05 / 2.0 + brought, 1e-4);
        // At 0.5 m before the interior column: that of the strap plus 0.55 m of ground. By the
        // boundary column it is less, R₁·0.9/1.6 − 800 = −298 kN.
        let before = first - 800e3 + r2 / 2.5 * 0.55;
        peak(strap.straps()[0].shear(0.5).unwrap(), 4.5, before);
        close(strap.straps()[0].ends()[0], -0.8, 1e-12);
        free_ends(
            |s| strap.straps()[0].section(s).unwrap(),
            strap.straps()[0].ends(),
            2000e3,
        );
    }
}

#[test]
fn moments_of_the_columns_go_through_the_strap() {
    let strap = tied(&pair([800e3, 1200e3], [-70e3, 180e3], 0.0, 0.7));
    let strap = strap.unwrap().unwrap();
    // R₂ = (−800·0.6 − 70 + 1200·5.2 + 180)/5.2.
    close(strap.reactions()[1], 5870e3 / 5.2, 1e-5);
    let jump = strap.straps()[0].section(-0.6).unwrap();
    close(jump.after.moment - jump.before.moment, -70e3, 1e-5);
    let jump = strap.straps()[0]
        .section(strap.straps()[0].position([6.0 * math::cos(0.7), 6.0 * math::sin(0.7)]));
    let jump = jump.unwrap();
    close(jump.after.shear - jump.before.shear, -1200e3, 1e-5);
    close(jump.after.moment - jump.before.moment, 180e3, 1e-5);
    free_ends(
        |s| strap.straps()[0].section(s).unwrap(),
        strap.straps()[0].ends(),
        2000e3,
    );
}

#[test]
fn oblique_strap() {
    // Centers at (0, 0) and (4, 3): the strap goes along (0.8, 0.6), 5 m, and no side of the
    // footings is parallel to it.
    let first = StrapFooting {
        plan: Plan::rectangle(1.8, 2.6, [0.0, 0.0], 0.0).unwrap(),
        column: Column {
            load: Load {
                n: 700e3,
                mx: 20e3,
                my: -30e3,
                about: [-0.6, -0.2],
            },
            half: [0.2, 0.3],
        },
        weight: 15e3,
    };
    let second = StrapFooting {
        plan: Plan::rectangle(2.0, 2.2, [4.0, 3.0], 0.3).unwrap(),
        column: column(1000e3, [4.1, 2.9], 0.25),
        weight: 20e3,
    };
    let strap = tied(&[first.clone(), second.clone()]);
    let strap = strap.unwrap().unwrap();
    // The first column acts at −0.48 − 0.12 = −0.6 m and presses −30·0.8 − 20·0.6 = −36 kN·m;
    // the second, at 5 + 0.08 − 0.06 = 5.02 m.
    let r2 = (-700e3 * 0.6 - 36e3 + 1000e3 * 5.02) / 5.0;
    close(strap.reactions()[1], r2, 1e-5);
    let r1 = 1700e3 - r2;
    let found = strap.straps()[0].section(2.5).unwrap().after;
    close(found.shear, r1 - 700e3, 1e-5);
    close(found.moment, r1 * 2.5 - 700e3 * 3.1 - 36e3, 1e-4);
    let [p1, p2] = strap.pressures() else {
        panic!()
    };
    let (n1, n2) = (r1 + 15e3 * 4.68, r2 + 20e3 * 4.4);
    // Across the strap, along (−0.6, 0.8): 700·(0.36 − 0.16) + 30·0.6 − 20·0.8 = 142, and
    // 1000·(−0.06 − 0.08) = −140 kN·m. Along it the resultants stay at the centers.
    for (p, n, center, turn) in [(p1, n1, [0.0, 0.0], 142e3), (p2, n2, [4.0, 3.0], -140e3)] {
        close(p.resultant[0], center[0] - 0.6 * turn / n, 1e-9);
        close(p.resultant[1], center[1] + 0.8 * turn / n, 1e-9);
    }
    free_ends(
        |s| strap.straps()[0].section(s).unwrap(),
        strap.straps()[0].ends(),
        1700e3,
    );
    // The extremes against a search outside the columns. The strap leaves the first one at
    // min(0.2/0.8, 0.3/0.6) = 0.25 m from its center.
    let bending = strap.straps()[0].bending().unwrap();
    let (mut high, mut low) = (0.0_f64, 0.0_f64);
    let [start, end] = strap.straps()[0].ends();
    for k in 0..=6000 {
        let s = start + (end - start) * f64::from(k) / 6000.0;
        // Half of the second column along the strap: 0.25 over the larger cosine, that of 0.3
        // rad with the strap, atan(3/4).
        let half = 0.25 / math::cos(math::atan(0.75) - 0.3);
        if (s + 0.6).abs() >= 0.25 && (s - 5.02).abs() >= half {
            let moment = strap.straps()[0].section(s).unwrap().after.moment;
            (high, low) = (high.max(moment), low.min(moment));
        }
    }
    let (bottom, top) = (bending.bottom.unwrap().value, bending.top.unwrap().value);
    assert!(
        bottom >= high - 1e-3 && bottom <= high + 1e3,
        "{bottom} {high}"
    );
    assert!(top <= low + 1e-3 && top >= low - 1e3, "{top} {low}");
}

#[test]
fn the_interior_footing_lifts() {
    // The strap pulls it up with 800·0.6/5.2 = 92.3 kN.
    let pull = 800e3 * 0.6 / 5.2;
    let failure = tied(&pair([800e3, 90e3], [0.0; 2], 0.0, 0.7));
    let failure = failure.unwrap().unwrap_err();
    assert_eq!(failure.footing, 1);
    assert_eq!(failure.reason, NoEquilibrium::NotCompressed);
    close(failure.force, 90e3 - pull, 1e-5);
    let held = tied(&pair([800e3, 95e3], [0.0; 2], 0.0, 0.7));
    close(held.unwrap().unwrap().reactions()[1], 95e3 - pull, 1e-5);
    // The weight of the footing, 6.25 m² × 1 kPa, holds it down too.
    let held = tied(&pair([800e3, 90e3], [0.0; 2], 1e3, 0.7));
    let held = held.unwrap().unwrap();
    close(held.reactions()[1], 90e3 - pull, 1e-5);
    close(held.pressures()[1].max, (96.25e3 - pull) / 6.25, 1e-4);
    // The boundary footing can lift too, and either can overturn across the strap.
    let failure = tied(&pair([-100e3, 900e3], [0.0; 2], 0.0, 0.0));
    assert_eq!(failure.unwrap().unwrap_err().footing, 0);
    let mut tipped = pair([800e3, 1200e3], [0.0; 2], 0.0, 0.0);
    tipped[1].column.load.mx = 1500e3;
    let failure = tied(&tipped).unwrap().unwrap_err();
    assert_eq!(failure.footing, 1);
    assert!(matches!(
        failure.reason,
        NoEquilibrium::ResultantOutside { .. }
    ));
}

#[test]
fn strap_rejects() {
    let good = || pair([800e3, 1200e3], [0.0; 2], 0.0, 0.0);
    let code = |footings: &[StrapFooting; 2]| tied(footings).unwrap_err().code;
    let square = |x: f64| Plan::rectangle(2.0, 2.0, [x, 0.0], 0.0).unwrap();
    let with = |x: f64| {
        let mut footings = good();
        footings[0].plan = square(1.0);
        footings[1].plan = square(x);
        footings[1].column = column(1200e3, [x, 0.0], 0.2);
        footings
    };
    assert!(tied(&with(3.01)).is_ok());
    assert_eq!(code(&with(3.0)), "ENG-E-0010"); // They touch.
    assert_eq!(code(&with(1.0)), "ENG-E-0010"); // Same center.
    let mut bad = good();
    bad[0].column.load.about = [6.0, 0.0];
    assert_eq!(code(&bad), "ENG-E-0010");
    let mut bad = good();
    bad[1].plan = Plan::polygon(vec![[5.0, -1.0], [7.0, -1.0], [6.0, 2.0]]).unwrap();
    assert_eq!(code(&bad), "ENG-E-0010");
    let mut bad = good();
    bad[1].column.half[1] = -0.1;
    assert_eq!(code(&bad), "ENG-E-0010");
    let mut bad = good();
    bad[1].weight = f64::NAN;
    assert_eq!(code(&bad), "ENG-E-0008");
    let mut bad = good();
    bad[0].column.load.my = f64::INFINITY;
    assert_eq!(code(&bad), "ENG-E-0008");
    let strap = tied(&good()).unwrap().unwrap();
    assert_eq!(
        strap.straps()[0].section(-0.81).unwrap_err().code,
        "ENG-E-0010"
    );
    assert_eq!(
        strap.straps()[0].shear(-0.1).unwrap_err().code,
        "ENG-E-0010"
    );
}

#[test]
fn the_strap_weighs_on_its_clear_part() {
    for angle in [0.0, 0.7, 2.9] {
        let pair = pair([800e3, 1200e3], [0.0; 2], 25e3, angle);
        let found = Straps::new(&pair, &[line(0, 1, 7e3)]).unwrap().unwrap();
        // 7 kN/m from 0.8 to 3.95 m, whose middle is at 2.375 of 5.2 m.
        let load = 7e3 * 3.15;
        let first = 800e3 * 5.8 / 5.2 + load * 2.825 / 5.2;
        close(found.reactions()[0], first, 1e-5);
        close(found.reactions()[1], 2000e3 + load - first, 1e-5);
        let strap = &found.straps()[0];
        for s in [0.8, 2.0, 3.95] {
            let forces = strap.section(s).unwrap().after;
            let hung = 7e3 * (s - 0.8);
            close(forces.shear, first - 800e3 - hung, 1e-5);
            let moment = first * s - 800e3 * (s + 0.6) - hung * (s - 0.8) / 2.0;
            close(forces.moment, moment, 1e-4);
        }
        free_ends(|s| strap.section(s).unwrap(), strap.ends(), 2000e3);
    }
}

/// Three columns at their centers but the first, at the corner of a site.
fn corner(angle: f64) -> Vec<StrapFooting> {
    let turn = |[x, y]: Point| {
        let (sin, cos) = math::sin_cos(angle);
        [x * cos - y * sin, x * sin + y * cos]
    };
    let footing = |size: Point, center: Point, n: f64, at: Point, m: Point| {
        let m = turn(m);
        StrapFooting {
            plan: Plan::rectangle(size[0], size[1], turn(center), angle).unwrap(),
            column: Column {
                load: Load {
                    n,
                    mx: m[0],
                    my: m[1],
                    about: turn(at),
                },
                half: [0.15, 0.2],
            },
            weight: 0.0,
        }
    };
    vec![
        footing([1.6, 1.8], [0.0, 0.0], 600e3, [-0.5, -0.6], [30e3, -20e3]),
        footing([2.2, 2.0], [5.0, 0.0], 900e3, [5.1, 0.2], [0.0, 40e3]),
        footing([2.0, 2.4], [0.0, 4.0], 700e3, [0.0, 4.0], [25e3, 0.0]),
    ]
}

#[test]
fn two_straps_center_a_corner_footing() {
    for angle in [0.0, 0.4, -2.0] {
        let footings = corner(angle);
        // The second strap goes toward the corner, and the first away from it.
        let lines = [line(0, 1, 6e3), line(2, 0, 5e3)];
        let found = Straps::new(&footings, &lines).unwrap().unwrap();
        // Toward x: −600·0.5 − 20 = −320 at the corner, and 900·0.1 + 40 = 130 at the other
        // end. The strap hangs from 0.8 to 3.9 m.
        let hung_x = 6e3 * 3.1;
        let push_x = (-320e3 + 130e3 + hung_x * 2.35) / 5.0;
        // Toward y: −600·0.6 − 30 = −390, and −25 at the third. From 0.9 to 2.8 m.
        let hung_y = 5e3 * 1.9;
        let push_y = (-390e3 - 25e3 + hung_y * 1.85) / 4.0;
        let hand = [
            600e3 + hung_x - push_x + hung_y - push_y,
            900e3 + push_x,
            700e3 + push_y,
        ];
        for (found, hand) in found.reactions().iter().zip(hand) {
            close(*found, hand, 1e-5);
        }
        // Even pressure at the corner. The second keeps 900·0.2 across its strap.
        let [p0, p1, _] = found.pressures() else {
            panic!()
        };
        for corner in footings[0].plan.vertices() {
            close(p0.at(*corner), hand[0] / 2.88, 1e-4);
        }
        close(p1.max, hand[1] / 4.4 + 180e3 * 6.0 / (2.2 * 4.0), 1e-3);
        // Each strap between its footings: what its end gives, and no more.
        let [along_x, along_y] = found.straps() else {
            panic!()
        };
        for s in [0.8, 2.0, 3.9] {
            let forces = along_x.section(s).unwrap().after;
            let before = s - 0.8;
            close(forces.shear, hung_x - push_x - 6e3 * before, 1e-5);
            let moment = -320e3 + (hung_x - push_x) * s - 6e3 * before * before / 2.0;
            close(forces.moment, moment, 1e-4);
        }
        // From the third footing, at 4 m, down to the corner. Its own 25 press back.
        let (start, end) = (along_y.section(1.2).unwrap(), along_y.section(3.1).unwrap());
        close(start.after.shear, push_y, 1e-5);
        close(start.after.moment, 25e3 + push_y * 1.2, 1e-4);
        close(end.after.moment, (hung_y - push_y) * 0.9 - 390e3, 1e-4);
        // At the center of the corner the other strap joins: its push, and no moment.
        let jump = along_x.section(0.0).unwrap();
        close(
            jump.after.shear - jump.before.shear,
            -(hung_y - push_y),
            1e-5,
        );
        close(jump.after.moment, jump.before.moment, 1e-4);
        for strap in found.straps() {
            free_ends(|s| strap.section(s).unwrap(), strap.ends(), 2200e3);
            extremes(strap);
        }
        // All of it: forces, and moments about the center of the corner.
        let total: f64 = found.reactions().iter().sum();
        close(total, 2200e3 + hung_x + hung_y, 1e-4);
    }
}

/// The governing values of a strap against a search outside its columns.
fn extremes(strap: &Strap) {
    let [start, end] = strap.ends();
    let (mut high, mut low, mut most) = (0.0_f64, 0.0_f64, 0.0_f64);
    let clear = |s: f64, room: f64| {
        let mut all = strap.columns().into_iter();
        all.all(|[from, to]| s <= from - room || s >= to + room)
    };
    for k in 0..=4000 {
        let s = start + (end - start) * f64::from(k) / 4000.0;
        let section = strap.section(s).unwrap();
        for side in [section.before, section.after] {
            if clear(s, 0.0) {
                (high, low) = (high.max(side.moment), low.min(side.moment));
            }
            if clear(s, 0.3) {
                most = most.max(side.shear.abs());
            }
        }
    }
    let bending = strap.bending().unwrap();
    let value = |p: Option<Peak>| p.map_or(0.0, |p| p.value);
    let shear = strap.shear(0.3).unwrap().unwrap().value.abs();
    for (found, seen) in [
        (value(bending.bottom), high),
        (-value(bending.top), -low),
        (shear, most),
    ] {
        assert!(
            found >= seen - 1e-3 && found <= seen + 2e3,
            "{found} {seen}"
        );
    }
    // Between the jumps, the zeros leave the shear and the moment with one sign.
    for at in strap.zeros().unwrap() {
        let found = strap.section(at).unwrap().after;
        assert!(found.shear.abs() < 1e-2 || found.moment.abs() < 1e-2);
    }
}

#[test]
fn oblique_straps_share_the_moment_of_their_footing() {
    // Straps at 0° and at 120° from a footing with its moment vector at (−300, −250) kN·m.
    let far = [-4.0 * 0.5, 4.0 * math::sqrt(0.75)];
    let mut footings = corner(0.0);
    footings[0].column = column(500e3, [-0.6, -0.5], 0.2);
    footings[1].column = column(900e3, [5.0, 0.0], 0.2);
    footings[2].plan = Plan::rectangle(2.0, 2.0, far, 0.3).unwrap();
    footings[2].column = column(800e3, far, 0.2);
    let found = Straps::new(&footings, &[line(0, 1, 0.0), line(0, 2, 0.0)]);
    let found = found.unwrap().unwrap();
    // m₂·sin 120° = −250, and m₁ − m₂/2 = −300.
    let second = -250e3 / math::sqrt(0.75);
    let first = -300e3 + second / 2.0;
    close(found.reactions()[1], 900e3 + first / 5.0, 1e-5);
    close(found.reactions()[2], 800e3 + second / 4.0, 1e-5);
    close(
        found.reactions()[0],
        500e3 - first / 5.0 - second / 4.0,
        1e-5,
    );
    let clear = found.straps()[0].section(2.0).unwrap().after;
    close(clear.shear, -first / 5.0, 1e-5);
    close(clear.moment, first * 3.0 / 5.0, 1e-4);
    for strap in found.straps() {
        free_ends(|s| strap.section(s).unwrap(), strap.ends(), 2200e3);
        extremes(strap);
    }
}

#[test]
fn a_ring_of_straps_is_in_equilibrium() {
    // Four corners of a site of 6 m by 5 m, each column 0.4 m out in both directions.
    let centers = [[0.0, 0.0], [6.0, 0.0], [6.0, 5.0], [0.0, 5.0]];
    let loads = [500e3, 650e3, 800e3, 400e3];
    let out = |v: f64| if v > 0.0 { 0.4 } else { -0.4 };
    let footings: Vec<StrapFooting> = centers
        .iter()
        .zip(loads)
        .map(|(c, n)| StrapFooting {
            plan: Plan::rectangle(1.4, 1.4, *c, 0.0).unwrap(),
            column: column(n, [c[0] + out(c[0]), c[1] + out(c[1])], 0.2),
            weight: 0.0,
        })
        .collect();
    let ring = [0, 1, 2, 3].map(|i| line(i, (i + 1) % 4, 0.0));
    let found = Straps::new(&footings, &ring).unwrap().unwrap();
    // First: 500·0.4 to both sides less 650·0.4 over 6 m and 400·0.4 over 5 m.
    let hand = 500e3 - 0.4 * (650e3 - 500e3) / 6.0 - 0.4 * (400e3 - 500e3) / 5.0;
    close(found.reactions()[0], hand, 1e-5);
    let (mut force, mut x, mut y) = (0.0, 0.0, 0.0);
    for (r, [cx, cy]) in found.reactions().iter().zip(centers) {
        (force, x, y) = (force + r, x + r * cx, y + r * cy);
    }
    let sum = |k: usize| -> f64 {
        let all = footings.iter().map(|f| f.column.load);
        all.map(|l| l.n * l.about[k]).sum()
    };
    close(force, 2350e3, 1e-4);
    close(x, sum(0), 1e-3);
    close(y, sum(1), 1e-3);
}

#[test]
fn straps_that_equilibrium_does_not_solve() {
    let code = |footings: &[StrapFooting], lines: &[StrapLine]| {
        let error = Straps::new(footings, lines).unwrap_err();
        assert_eq!(error.code, "ENG-E-0010");
        error.message
    };
    let row: Vec<StrapFooting> = [0.0, 4.0, 9.0]
        .map(|x| StrapFooting {
            plan: Plan::rectangle(1.5, 1.5, [x, 0.0], 0.0).unwrap(),
            column: column(500e3, [x, 0.0], 0.2),
            weight: 0.0,
        })
        .into();
    let lines = [line(0, 1, 0.0), line(1, 2, 0.0)];
    assert!(code(&row, &lines).contains("30°"));
    // The third at 29° and at 31° from that line.
    for (degrees, solved) in [(29.0, false), (31.0, true)] {
        let mut bent = row.clone();
        let (sin, cos) = math::sin_cos(degrees * std::f64::consts::PI / 180.0);
        let at = [4.0 + 5.0 * cos, 5.0 * sin];
        bent[2].plan = Plan::rectangle(1.5, 1.5, at, 0.0).unwrap();
        bent[2].column = column(500e3, at, 0.2);
        assert_eq!(Straps::new(&bent, &lines).is_ok(), solved);
    }
    let footings = corner(0.0);
    assert!(code(&footings, &[line(0, 1, 0.0)]).contains("one strap or two"));
    assert!(code(&footings, &[line(0, 1, -1.0), line(0, 2, 0.0)]).contains("negative"));
    assert!(code(&footings, &[line(0, 1, 0.0), line(0, 3, 0.0)]).contains("not there"));
}
