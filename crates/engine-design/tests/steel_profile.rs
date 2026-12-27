//! Properties of steel profiles against published examples, closed forms, and sums of small
//! areas.
use engine_core::math;
use engine_design::steel::*;

fn close(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected} within {relative}"
    );
}

fn flange(width: f64, thickness: f64) -> Flange {
    Flange { width, thickness }
}

/// "Torsional section properties of steel shapes", CISC, 2002. Its examples round to three
/// digits, take plates to the middle of the others, and leave out the ends of the plates.
#[test]
fn published_torsional_properties() {
    // W610x125.
    let f = flange(0.229, 0.0196);
    let w = Profile::i_section(0.612, f, f, 0.0119, 0.0).unwrap();
    close(w.properties().torsion, 1480e-9, 0.035);
    close(w.properties().warping, 3440e-9, 2e-3);
    // C310x31, with flanges of constant thickness.
    let c = Profile::channel(0.305, flange(0.074, 0.0127), 0.0072, 0.0).unwrap();
    let p = c.properties();
    close(p.warping, 29.0e-9, 0.01);
    close(p.torsion, 132e-9, 0.045);
    // 39.2 mm from the centroid of the rolled shape, which is 17.5 mm from the back.
    close(0.0175 - p.shear_center[1], 0.0392, 5e-3);
    // L203x102x13.
    let l = Profile::angle(0.203, 0.102, 0.0127, 0.0).unwrap();
    let p = l.properties();
    close(p.warping, 0.485e-9, 6e-3);
    close(p.torsion, 200e-9, 0.03);
    close(p.shear_center[0], 0.00635, 1e-9);
    close(p.shear_center[1], 0.00635, 1e-9);
    // WT180x67.
    let t = Profile::tee(0.178, flange(0.369, 0.018), 0.0112, 0.0).unwrap();
    close(t.properties().warping, 2.22e-9, 5e-3);
    close(t.properties().torsion, 796e-9, 0.025);
    // WRF1200x244, with the narrow flange on top. The published monosymmetry, -763 mm, comes
    // from an approximate formula; by hand the integral gives 792 mm.
    let g = Profile::i_section(1.2, flange(0.3, 0.02), flange(0.55, 0.02), 0.012, 0.0).unwrap();
    let p = g.properties();
    // By hand, 7197e-6; the example gives 7240e-6 and does not show how.
    close(p.gross.iz, 7197e-6, 1e-3);
    close(p.gross.iy, 322e-6, 2e-3);
    close(p.warping, 53_900e-9, 2e-3);
    close(p.torsion, 2950e-9, 0.025);
    close(0.6 - p.gross.centroid[0], 0.695, 1e-3);
    close(p.shear_center[0] - p.gross.centroid[0], -0.330, 2e-3);
    close(p.monosymmetry[0], 0.792, 1e-3);
    // AISC Design Examples v15.1, E.2 and E.12: plates, in inches.
    let built = Profile::i_section(17.0, flange(8.0, 1.0), flange(8.0, 1.0), 0.25, 0.0).unwrap();
    close(built.properties().warping, 5470.0, 5e-3);
    let unlike = Profile::i_section(12.0, flange(5.0, 0.75), flange(8.0, 0.75), 0.375, 0.0);
    close(unlike.unwrap().properties().warping, 802.0, 0.01);
    // E.2 adds b·t³/3 of its plates, 5.41; finite differences give 5.02 with their ends.
    close(built.properties().torsion, 5.02, 5e-3);
    // HSS324x9.5 and HSS203x102x6.4.
    let tube = Profile::tube(0.324, 0.00953).unwrap();
    close(tube.properties().torsion, 233e-6, 5e-3);
    close(tube.properties().gross.iy, 116e-6, 5e-3);
    let (y, z, t) = (0.203, 0.102, 0.00635);
    let corners = [[0.0, 0.0], [y - t, 0.0], [y - t, z - t], [0.0, z - t]];
    let hss = Profile::bent(&corners, t, 1.5 * t, true).unwrap();
    close(hss.properties().torsion, 15.6e-6, 0.01);
}

/// Finite differences of the Saint-Venant equation, extrapolated from two grids, for tees and
/// corners with a flange of unit thickness: `[stem, fillet, width, stem length, J]`.
#[test]
fn joints_add_torsion() {
    let tees = [
        [0.5, 0.0, 5.5, 3.0, 1.8045],
        [0.75, 1.0, 7.75, 4.0, 3.9753],
        [1.0, 0.5, 7.0, 3.5, 3.8326],
        [1.5, 1.0, 10.5, 5.5, 11.2392],
    ];
    for [stem, fillet, width, length, expected] in tees {
        let tee = Profile::tee(1.0 + length, flange(width, 1.0), stem, fillet).unwrap();
        close(tee.properties().torsion, expected, 0.012);
    }
    for [fillet, leg, expected] in [[0.0, 4.0, 2.1982], [0.5, 4.5, 2.6819], [1.5, 5.5, 4.2269]] {
        let angle = Profile::angle(leg, leg, 1.0, fillet).unwrap();
        close(angle.properties().torsion, expected, 0.02);
    }
}

/// An unequal angle, with its fillet, against a fine grid of points.
#[test]
fn asymmetric_profile_against_a_grid() {
    let (h, b, t, r) = (0.12, 0.08, 0.01, 0.011);
    let angle = Profile::angle(h, b, t, r).unwrap();
    let p = angle.properties();
    let step = 1e-4;
    let mut points = Vec::new();
    for i in 0..1200 {
        for j in 0..800 {
            let (y, z) = ((i as f64 + 0.5) * step, (j as f64 + 0.5) * step);
            let near = [t + r - y, t + r - z];
            let fillet = near[0] > 0.0 && near[1] > 0.0 && math::hypot(near[0], near[1]) > r;
            if z < t || y < t || fillet {
                points.push([y, z]);
            }
        }
    }
    let sum = |f: &dyn Fn([f64; 2]) -> f64| -> f64 {
        points.iter().map(|q| f(*q)).sum::<f64>() * step * step
    };
    let area = sum(&|_| 1.0);
    close(p.gross.area, area, 1e-3);
    let center = [sum(&|q| q[0]) / area, sum(&|q| q[1]) / area];
    close(p.gross.centroid[0], center[0], 1e-3);
    close(p.gross.centroid[1], center[1], 1e-3);
    let (s, c) = (math::sin(p.gross.angle), math::cos(p.gross.angle));
    let turn = |[y, z]: [f64; 2]| {
        let (y, z) = (y - center[0], z - center[1]);
        [y * c + z * s, z * c - y * s]
    };
    let second = |i: usize, j: usize| sum(&|q| turn(q)[i] * turn(q)[j]);
    close(p.gross.principal[0], second(0, 0), 1e-3);
    close(p.gross.principal[1], second(1, 1), 1e-3);
    assert!(second(0, 1).abs() < 1e-3 * second(1, 1));
    for (k, center) in turn(p.shear_center).into_iter().enumerate() {
        let cubic = sum(&|q| {
            let [u, v] = turn(q);
            turn(q)[k] * (u * u + v * v)
        });
        close(p.monosymmetry[k], cubic / second(k, k) - 2.0 * center, 2e-3);
        // The plastic modulus is the least sum of distances to a parallel axis.
        let mut along: Vec<_> = points.iter().map(|q| turn(*q)[k]).collect();
        along.sort_by(f64::total_cmp);
        let middle = along[along.len() / 2];
        close(p.plastic[k], sum(&|q| (turn(q)[k] - middle).abs()), 1e-3);
        let ends = [along[along.len() - 1], -along[0]];
        for (modulus, end) in p.elastic[k].into_iter().zip(ends) {
            close(modulus, second(k, k) / end, 3e-3);
        }
    }
}

/// Turning and moving a profile changes neither its principal properties nor, seen from it,
/// its shear center.
#[test]
fn properties_do_not_depend_on_the_axes() {
    let points = [
        [0.03, 0.07],
        [0.0, 0.07],
        [0.0, 0.0],
        [0.2, 0.0],
        [0.2, 0.05],
    ];
    let still = Profile::bent(&points, 0.003, 0.006, false).unwrap();
    let (s, c) = (math::sin(0.7), math::cos(0.7));
    let move_to = |[y, z]: [f64; 2]| [3.0 + y * c - z * s, -5.0 + y * s + z * c];
    let moved = Profile::bent(&points.map(move_to), 0.003, 0.006, false).unwrap();
    let (a, b) = (still.properties(), moved.properties());
    close(b.gross.area, a.gross.area, 1e-10);
    for k in 0..2 {
        close(b.gross.principal[k], a.gross.principal[k], 1e-9);
        close(b.plastic[k], a.plastic[k], 1e-9);
        close(b.monosymmetry[k].abs(), a.monosymmetry[k].abs(), 1e-8);
        assert!((b.shear_center[k] - move_to(a.shear_center)[k]).abs() < 1e-10);
    }
    close(b.torsion, a.torsion, 1e-9);
    close(b.warping, a.warping, 1e-8);
    // The shear flow of a bending by z has no moment about the shear center: the classical
    // offset and warping of a plain channel, with thin walls.
    let (h, w, t) = (0.2, 0.08, 1e-4);
    let channel = [[h, w], [h, 0.0], [0.0, 0.0], [0.0, w]];
    let p = *Profile::bent(&channel, t, 0.0, false).unwrap().properties();
    close(-p.shear_center[1], 3.0 * w * w / (6.0 * w + h), 1e-6);
    let warping = t * w * w * w * h * h / 12.0 * (3.0 * w + 2.0 * h) / (6.0 * w + h);
    close(p.warping, warping, 1e-5);
}

/// Cells by Bredt: the flows of two cells that share a wall, by hand.
#[test]
fn closed_profiles_carry_flow_around_their_cells() {
    // Cells of 0.3 and 0.2 m by 0.25 m, between midlines, with a shared wall of 8 mm.
    let (a, b, h, t, w) = (0.3, 0.2, 0.25, 0.01, 0.008);
    let web = |z: f64, t: f64| Plate {
        from: [0.005, z],
        to: [h - 0.005, z],
        thickness: t,
    };
    let sheet = |y: f64| Plate {
        from: [y, -t / 2.0],
        to: [y, a + b + t / 2.0],
        thickness: t,
    };
    let plates = [sheet(0.0), sheet(h), web(0.0, t), web(a, w), web(a + b, t)];
    let p = *Profile::plates(&plates).unwrap().properties();
    let first = (2.0 * a + h) / t + h / w;
    let second = (2.0 * b + h) / t + h / w;
    let (shared, det) = (h / w, first * second - (h / w) * (h / w));
    let (one, two) = (2.0 * a * h, 2.0 * b * h);
    let flows = [
        (one * second + two * shared) / det,
        (two * first + one * shared) / det,
    ];
    let cells = one * flows[0] + two * flows[1];
    let sheets = (2.0 * (a + b + t) + 2.0 * (h - t)) * t * t * t / 3.0;
    let walls = sheets + (h - t) * w * w * w / 3.0;
    close(p.torsion, cells + walls, 1e-9);
    // Two equal cells: nothing flows in the shared wall, and it does not add.
    let q = 0.2;
    let square = [
        sheet_of(0.0, 2.0 * q, t),
        sheet_of(q, 2.0 * q, t),
        wall_of(0.0, q, t),
        wall_of(q, q, t),
        wall_of(2.0 * q, q, t),
    ];
    let p = *Profile::plates(&square).unwrap().properties();
    let thin = (2.0 * (2.0 * q + t) + 3.0 * (q - t)) * t * t * t / 3.0;
    close(p.torsion - thin, 8.0 / 3.0 * q * q * q * t, 1e-9);
    assert!((p.shear_center[0] - q / 2.0).abs() < 1e-12);
    assert!((p.shear_center[1] - q).abs() < 1e-12);
}

fn sheet_of(y: f64, width: f64, t: f64) -> Plate {
    Plate {
        from: [y, -t / 2.0],
        to: [y, width + t / 2.0],
        thickness: t,
    }
}

fn wall_of(z: f64, height: f64, t: f64) -> Plate {
    Plate {
        from: [t / 2.0, z],
        to: [height - t / 2.0, z],
        thickness: t,
    }
}

#[test]
fn flats_are_what_is_left_between_fillets() {
    let f = flange(0.2, 0.012);
    let flats = Profile::i_section(0.4, f, f, 0.008, 0.015).unwrap().flats();
    assert_eq!(flats.len(), 5);
    let outstand = (0.2 - 0.008) / 2.0 - 0.015;
    for flat in &flats[..4] {
        close(flat.width(), outstand, 1e-9);
        assert_ne!(flat.held[0], flat.held[1]);
    }
    close(flats[4].width(), 0.4 - 2.0 * (0.012 + 0.015), 1e-9);
    assert_eq!(flats[4].held, [true; 2]);
}

#[test]
fn impossible_profiles_say_why() {
    let plate = |from, to| Plate {
        from,
        to,
        thickness: 0.01,
    };
    let flange_at = |y: f64| plate([y, -0.1], [y, 0.1]);
    // The web goes into the flange, or does not reach it.
    for (top, word) in [(0.0, "overlap"), (-0.02, "joined")] {
        let web = plate([-0.3, 0.0], [top, 0.0]);
        let error = Profile::plates(&[flange_at(0.0), web]).unwrap_err();
        assert_eq!(error.code, "ENG-E-0010");
        assert!(error.message.contains(word), "{}", error.message);
    }
    assert!(Profile::plates(&[]).is_err());
    let f = flange(0.1, 0.01);
    assert!(Profile::i_section(0.02, f, f, 0.006, 0.0).is_err());
    assert!(Profile::i_section(0.2, f, f, 0.006, 0.05).is_err());
    assert!(Profile::tube(0.1, 0.05).is_err());
    assert_eq!(
        Profile::tube(f64::NAN, 0.01).unwrap_err().code,
        "ENG-E-0008"
    );
    let bend = [[0.0, 0.0], [0.05, 0.0], [0.05, 0.05]];
    assert!(Profile::bent(&bend, 0.004, 0.001, false).is_err());
    assert!(Profile::bent(&bend, 0.004, 0.06, false).is_err());
    assert!(Profile::bent(&[[0.0, 0.0], [0.05, 0.0], [0.0, 0.0]], 0.004, 0.0, false).is_err());
}

/// Energy of the flow `−∫ t (slope · r) ds` along a path of walls `[from, to, thickness]`, from a
/// free end or, when it closes, with the constant flow that does not twist it.
fn path_energy(path: &[([f64; 2], [f64; 2], f64)], slope: [f64; 2], closed: bool) -> f64 {
    const STEPS: usize = 4000;
    let (mut flow, mut flows) = (0.0, Vec::new());
    for (from, to, t) in path {
        let ds = math::hypot(to[0] - from[0], to[1] - from[1]) / STEPS as f64;
        for i in 0..STEPS {
            let share = (i as f64 + 0.5) / STEPS as f64;
            let at = [0, 1].map(|k| from[k] + share * (to[k] - from[k]));
            let change = -t * (slope[0] * at[0] + slope[1] * at[1]) * ds;
            flows.push((flow + change / 2.0, ds / t));
            flow += change;
        }
    }
    let twist: f64 = flows.iter().map(|(q, w)| q * w).sum();
    let around: f64 = flows.iter().map(|(_, w)| w).sum();
    let even = if closed { -twist / around } else { 0.0 };
    flows.iter().map(|(q, w)| (q + even) * (q + even) * w).sum()
}

#[test]
fn shear_areas_are_those_of_the_energy_of_the_flow() {
    let near = |a: f64, b: f64, tolerance: f64| assert!((a - b).abs() < tolerance * b, "{a} {b}");
    // An I: the flanges carry a flow too, which grows from their tips.
    let (b, tf, tw) = (0.2, 0.015, 0.009);
    let flange = Flange {
        width: b,
        thickness: tf,
    };
    let i = Profile::i_section(0.4, flange, flange, tw, 0.0)
        .unwrap()
        .shear_areas();
    let h = 0.4 - tf;
    let inertia = tw * math::powi(h, 3) / 12.0 + b * tf * h * h / 2.0;
    let tips = 4.0 * tf * math::powi(h / 2.0 / inertia, 2) * math::powi(b / 2.0, 3) / 3.0;
    let (most, bend) = (b * tf * h / 2.0 + tw * h * h / 8.0, tw / 2.0);
    let web = most * most * h - most * bend * math::powi(h, 3) / 6.0
        + bend * bend * math::powi(h, 5) / 80.0;
    near(
        i.along[0],
        1.0 / (tips + web / (tw * inertia * inertia)),
        1e-9,
    );
    near(i.along[1], 5.0 / 6.0 * 2.0 * b * tf, 1e-9);
    assert_eq!(i.along, i.principal);
    // A thin tube has half of its area.
    let tube = Profile::tube(0.3, 0.003).unwrap();
    let half = tube.properties().gross.area / 2.0;
    near(tube.shear_areas().along[0], half, 2e-3);
    // A cell with two different webs, against the flow around it.
    let (y, z, t) = (0.15, 0.1, [0.01, 0.006, 0.02]);
    let plate = |from, to, thickness| Plate {
        from,
        to,
        thickness,
    };
    // The flanges go to the outer faces, and the webs between them.
    let inner = y - t[0] / 2.0;
    let plates = [
        plate([y, -z - t[1] / 2.0], [y, z + t[2] / 2.0], t[0]),
        plate([-y, -z - t[1] / 2.0], [-y, z + t[2] / 2.0], t[0]),
        plate([-inner, -z], [inner, -z], t[1]),
        plate([-inner, z], [inner, z], t[2]),
    ];
    let cell = Profile::plates(&plates).unwrap().shear_areas();
    let around = [
        ([y, -z], [y, z], t[0]),
        ([y, z], [-y, z], t[2]),
        ([-y, z], [-y, -z], t[0]),
        ([-y, -z], [y, -z], t[1]),
    ];
    let inertia = (t[1] + t[2]) * math::powi(2.0 * y, 3) / 12.0 + 2.0 * t[0] * 2.0 * z * y * y;
    near(
        cell.along[0],
        1.0 / path_energy(&around, [1.0 / inertia, 0.0], true),
        1e-6,
    );
}

#[test]
fn an_angle_shears_with_both_bendings_coupled() {
    let (h, b, t) = (0.15, 0.09, 0.01);
    let plates = [
        Plate {
            from: [-t / 2.0, 0.0],
            to: [h, 0.0],
            thickness: t,
        },
        Plate {
            from: [0.0, t / 2.0],
            to: [0.0, b],
            thickness: t,
        },
    ];
    let profile = Profile::plates(&plates).unwrap();
    let given = profile.shear_areas();
    let (area, center) = ((h + b) * t, [h * h / 2.0 / (h + b), b * b / 2.0 / (h + b)]);
    let yy = t * math::powi(h, 3) / 3.0 - area * center[0] * center[0];
    let zz = t * math::powi(b, 3) / 3.0 - area * center[1] * center[1];
    let yz = -area * center[0] * center[1];
    let det = yy * zz - yz * yz;
    let place = |p: [f64; 2]| [p[0] - center[0], p[1] - center[1]];
    let path = [
        (place([h, 0.0]), place([0.0, 0.0]), t),
        (place([0.0, 0.0]), place([0.0, b]), t),
    ];
    let along = |v: [f64; 2]| {
        let slope = [(zz * v[0] - yz * v[1]) / det, (yy * v[1] - yz * v[0]) / det];
        1.0 / path_energy(&path, slope, false)
    };
    let angle = profile.properties().gross.angle;
    let (s, c) = (math::sin(angle), math::cos(angle));
    let expected = [
        along([1.0, 0.0]),
        along([0.0, 1.0]),
        along([c, s]),
        along([-s, c]),
    ];
    let all = [given.along, given.principal].concat();
    for (a, b) in all.into_iter().zip(expected) {
        assert!((a - b).abs() < 2e-3 * b, "{a} {b}");
    }
}

#[test]
fn a_solid_rectangle_has_the_torsion_of_saint_venant() {
    let near = |a: f64, b: f64, tolerance: f64| assert!((a - b).abs() < tolerance * b, "{a} {b}");
    // Coefficients J / (b t³) of the tables, with their four figures.
    for (ratio, torsion) in [
        (1.0, 0.1406),
        (1.5, 0.1958),
        (2.0, 0.2287),
        (4.0, 0.2808),
        (10.0, 0.3123),
    ] {
        let (long, short) = (0.05 * ratio, 0.05);
        for (height, width) in [(long, short), (short, long)] {
            let profile = Profile::rectangle(height, width).unwrap();
            let p = profile.properties();
            near(p.torsion, torsion * long * math::powi(short, 3), 4e-4);
            near(p.gross.iy, height * math::powi(width, 3) / 12.0, 1e-12);
            near(p.gross.iz, width * math::powi(height, 3) / 12.0, 1e-12);
            for area in profile.shear_areas().along {
                near(area, 5.0 / 6.0 * height * width, 1e-9);
            }
        }
    }
    // Warping by finite differences of the equation of Saint-Venant, and that of a thin wall.
    near(
        Profile::rectangle(1.0, 1.0).unwrap().properties().warping,
        1.344e-4,
        1e-3,
    );
    near(
        Profile::rectangle(2.0, 1.0).unwrap().properties().warping,
        0.020323,
        1e-4,
    );
    let thin = Profile::rectangle(1.0, 0.001).unwrap();
    near(thin.properties().warping, 1e-9 / 144.0, 1e-2);
}
