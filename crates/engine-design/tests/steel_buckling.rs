//! Elastic buckling against closed forms, published values, and two formulations that share
//! nothing: bars and strips.
use engine_core::math;
use engine_design::member::Piece;
use engine_design::steel::*;
use std::f64::consts::PI;

const STEEL: Elasticity = Elasticity {
    e: 210e9,
    g: 210e9 / 2.6,
};

fn close(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected} within {relative}"
    );
}

fn uniform(length: f64, value: f64) -> Vec<Piece> {
    vec![Piece {
        from: 0.0,
        to: length,
        values: [value; 3],
    }]
}

fn pieces(places: &[f64], values: &[[f64; 3]]) -> Vec<Piece> {
    let ends = places.windows(2).zip(values);
    ends.map(|(w, values)| Piece {
        from: w[0],
        to: w[1],
        values: *values,
    })
    .collect()
}

fn simple(properties: Properties, length: f64) -> ThinBar {
    ThinBar {
        material: STEEL,
        properties,
        length,
        supports: vec![Support::fork(0.0), Support::fork(length)],
    }
}

fn factor(bar: &ThinBar, diagrams: &Diagrams) -> f64 {
    bar.buckling(diagrams).unwrap().unwrap().factor
}

fn unequal_angle() -> Properties {
    *Profile::angle(0.12, 0.08, 0.01, 0.0).unwrap().properties()
}

fn one_axis() -> Profile {
    let top = Flange {
        width: 0.2,
        thickness: 0.014,
    };
    let bottom = Flange {
        width: 0.1,
        thickness: 0.01,
    };
    Profile::i_section(0.35, top, bottom, 0.007, 0.0).unwrap()
}

/// AISC Design Examples v16.0, WT7x34 at 20 ft: only its mechanics, with the properties of its
/// table.
#[test]
fn published_flexural_torsional_buckling() {
    let (inch, ksi) = (0.0254, 6_894_757.293_168);
    let mut p = *one_axis().properties();
    p.gross.area = 10.0 * inch * inch;
    p.gross.principal = [60.7, 32.6].map(|v| v * inch * inch * inch * inch);
    p.gross.angle = PI / 2.0;
    p.torsion = 1.5 * inch * inch * inch * inch;
    p.warping = 3.21 * math::powi(inch, 6);
    p.shear_center = [p.gross.centroid[0] + 0.93 * inch, p.gross.centroid[1]];
    let material = Elasticity {
        e: 29_000.0 * ksi,
        g: 11_200.0 * ksi,
    };
    let length = 240.0 * inch;
    let lengths = Lengths {
        strong: length,
        weak: length,
        torsion: length,
    };
    let found = column_buckling(material, &p, lengths).unwrap();
    let stress = |load: f64| load / p.gross.area / ksi;
    close(stress(found.strong), 30.0, 6e-3);
    close(stress(found.weak), 16.2, 6e-3);
    close(stress(found.torsion), 165.0, 5e-3);
    // The example combines bending in the plane without symmetry with twist, 29.5 ksi; the
    // least of all is the other bending.
    close(found.critical, found.weak, 1e-9);
    let apart = Lengths {
        weak: length / 100.0,
        ..lengths
    };
    let found = column_buckling(material, &p, apart).unwrap();
    close(stress(found.critical), 29.5, 6e-3);
}

/// With simple supports and one length the cubic is exact, whatever the shape.
#[test]
fn bar_under_compression_follows_the_cubic() {
    let lipped = [
        [0.02, 0.06],
        [0.0, 0.06],
        [0.0, 0.0],
        [0.2, 0.0],
        [0.2, 0.09],
    ];
    let bent = Profile::bent(&lipped, 0.002, 0.004, false).unwrap();
    for p in [
        unequal_angle(),
        *one_axis().properties(),
        *bent.properties(),
    ] {
        for length in [1.5, 6.0] {
            let lengths = Lengths {
                strong: length,
                weak: length,
                torsion: length,
            };
            let exact = column_buckling(STEEL, &p, lengths).unwrap();
            assert!(exact.critical < exact.strong.min(exact.weak).min(exact.torsion));
            let axial = uniform(length, -1.0);
            let load = Diagrams {
                axial,
                ..Diagrams::default()
            };
            close(factor(&simple(p, length), &load), exact.critical, 2e-6);
            // Everything fixed: the same shapes with half the length.
            let mut fixed = simple(p, 2.0 * length);
            fixed.supports = vec![Support::fixed(0.0), Support::fixed(2.0 * length)];
            let load = Diagrams {
                axial: uniform(2.0 * length, -1.0),
                ..Diagrams::default()
            };
            close(factor(&fixed, &load), exact.critical, 1e-5);
        }
    }
    let pulled = Diagrams {
        axial: uniform(3.0, 1.0),
        ..Diagrams::default()
    };
    let bar = simple(unequal_angle(), 3.0);
    assert_eq!(bar.buckling(&pulled).unwrap(), None);
}

/// Moments of both signs on a beam with a large flange on top.
#[test]
fn uniform_moment_follows_the_closed_form() {
    let p = *one_axis().properties();
    let length = 5.0;
    let mut found = Vec::new();
    for (sign, top_compressed) in [(1.0, true), (-1.0, false)] {
        // Mz = −∫yσ dA: positive with the top in compression.
        let load = Diagrams {
            mz: uniform(length, sign),
            ..Diagrams::default()
        };
        let exact = LateralBuckling::uniform(length, top_compressed)
            .critical_moment(STEEL, &p)
            .unwrap();
        close(factor(&simple(p, length), &load), exact, 1e-6);
        found.push(exact);
    }
    // The large flange has to be compressed for the beam to be more stable.
    assert!(found[0] > 1.5 * found[1]);
}

/// "Eurocodes: background and applications. Design of steel buildings", JRC, 2015: critical
/// moments of an IPE 400 and an IPE 450 with the factors that the examples take.
#[test]
fn published_critical_moments() {
    let rolled = |h: f64, b: f64, t: f64, w: f64| {
        let f = Flange {
            width: b,
            thickness: t,
        };
        *Profile::i_section(h, f, f, w, 0.021).unwrap().properties()
    };
    let beam = |length, first, second, height| LateralBuckling {
        moment_factor: first,
        height_factor: second,
        load_height: height,
        ..LateralBuckling::uniform(length, true)
    };
    let small = rolled(0.4, 0.18, 0.0135, 0.0086);
    let large = rolled(0.45, 0.19, 0.0146, 0.0094);
    let moment = |case: LateralBuckling, p| case.critical_moment(STEEL, p).unwrap();
    close(moment(beam(6.0, 1.8, 1.6, 0.2), &small), 164.7e3, 0.015);
    close(moment(beam(3.0, 2.6, 0.0, 0.0), &small), 1778.8e3, 0.01);
    close(moment(beam(10.0, 1.2, 0.7, 0.225), &large), 133.4e3, 0.01);
}

/// Timoshenko's narrow beams, without warping: 4.013 for a cantilever with a load at its end,
/// 16.94 for a load in the middle of a span, and 28.3 for a uniform one; and what the height
/// of the load changes.
#[test]
fn narrow_beams_of_timoshenko() {
    let strip = Plate {
        from: [0.0, 0.0],
        to: [0.3, 0.0],
        thickness: 0.01,
    };
    let mut p = *Profile::plates(&[strip]).unwrap().properties();
    p.warping = 0.0;
    let l = 4.0;
    let (bend, twist) = (STEEL.e * p.gross.principal[1], STEEL.g * p.torsion);
    let unit = math::sqrt(bend * twist) / (l * l);
    let slope = math::sqrt(bend / twist) / l;
    let cantilever = ThinBar {
        supports: vec![Support::fixed(0.0)],
        ..simple(p, l)
    };
    let center = p.shear_center;
    for (height, change) in [(0.0, 0.0), (0.02, -1.0), (-0.02, 1.0)] {
        let load_point = Some([center[0] + height, center[1]]);
        // The top is pulled in a cantilever under a load that goes down.
        let load = Diagrams {
            mz: pieces(&[0.0, l], &[[-l, -l / 2.0, 0.0]]),
            load_point,
            ..Diagrams::default()
        };
        let expected = 4.013 * unit * (1.0 + change * 0.02 * slope);
        close(factor(&cantilever, &load), expected, 1.5e-3);
        let load = Diagrams {
            mz: pieces(
                &[0.0, l / 2.0, l],
                &[[0.0, l / 8.0, l / 4.0], [l / 4.0, l / 8.0, 0.0]],
            ),
            load_point,
            ..Diagrams::default()
        };
        let expected = 16.94 * unit * (1.0 + change * 1.74 * 0.02 * slope);
        close(factor(&simple(p, l), &load), expected, 1.5e-3);
    }
    let load = Diagrams {
        mz: pieces(&[0.0, l], &[[0.0, l / 8.0, 0.0]]),
        ..Diagrams::default()
    };
    close(factor(&simple(p, l), &load), 28.3 * unit, 2e-3);
}

/// A uniform load on the top flange is worth many small loads, which come in another way: as
/// changes of slope instead of a curved diagram.
#[test]
fn distributed_load_is_the_limit_of_point_loads() {
    let p = *one_axis().properties();
    let length = 7.0;
    let count = 56;
    let moment = |x: f64| x * (length - x) / 2.0;
    let places: Vec<_> = (0..=count)
        .map(|i| length * f64::from(i) / f64::from(count))
        .collect();
    let lines: Vec<_> = places
        .windows(2)
        .map(|w| {
            let ends = [moment(w[0]), moment(w[1])];
            [ends[0], (ends[0] + ends[1]) / 2.0, ends[1]]
        })
        .collect();
    let mut found = Vec::new();
    for height in [0.175, -0.175] {
        let load_point = Some([height, 0.0]);
        let curved = Diagrams {
            mz: pieces(&[0.0, length], &[[0.0, moment(length / 2.0), 0.0]]),
            load_point,
            ..Diagrams::default()
        };
        let broken = Diagrams {
            mz: pieces(&places, &lines),
            load_point,
            ..Diagrams::default()
        };
        let bar = simple(p, length);
        found.push(factor(&bar, &curved));
        close(factor(&bar, &broken), factor(&bar, &curved), 1e-3);
    }
    assert!(found[0] < 0.85 * found[1]);
}

/// A bar and a set of strips share neither energy nor unknowns. Axial force and both moments,
/// with signs that matter, on a profile without symmetry.
#[test]
fn bars_and_strips_agree() {
    let points = [[0.0, 0.05], [0.0, 0.0], [0.12, 0.0], [0.12, 0.09]];
    let profile = Profile::bent(&points, 0.006, 0.0, false).unwrap();
    let mut p = *profile.properties();
    // The strips do not lose torsion at the free edges.
    p.torsion = 0.26 * 0.006 * 0.006 * 0.006 / 3.0;
    let length = 16.0;
    let bar = simple(p, length);
    for forces in [
        [-1.0, 0.0, 0.0],
        [0.0, 0.0, 0.05],
        [0.0, 0.0, -0.05],
        [0.0, 0.04, 0.0],
        [0.0, -0.04, 0.0],
        [-1.0, 0.02, -0.03],
        [0.5, -0.05, 0.05],
    ] {
        let load = Diagrams {
            axial: uniform(length, forces[0]),
            my: uniform(length, forces[1]),
            mz: uniform(length, forces[2]),
            load_point: None,
        };
        let strips = strip_buckling(&profile, STEEL, forces, &[length]).unwrap();
        close(strips[0].unwrap().factor, factor(&bar, &load), 5e-3);
    }
}

/// A column whose weak axis is held along one flange turns about it (Timoshenko).
#[test]
fn column_held_along_a_line_twists_about_it() {
    let f = Flange {
        width: 0.2,
        thickness: 0.015,
    };
    let p = *Profile::i_section(0.3, f, f, 0.01, 0.0)
        .unwrap()
        .properties();
    let (length, arm) = (8.0, 0.15);
    let mut bar = simple(p, length);
    for i in 1..32 {
        bar.supports.push(Support {
            v: Hold::Rigid,
            point: Some([arm, 0.0]),
            ..Support::free(length * f64::from(i) / 32.0)
        });
    }
    let load = Diagrams {
        axial: uniform(length, -1.0),
        ..Diagrams::default()
    };
    let wave = PI * PI / (length * length);
    let weak = STEEL.e * p.gross.principal[1] * wave;
    let twist = STEEL.g * p.torsion + STEEL.e * p.warping * wave;
    let expected = (twist + weak * arm * arm) / (p.polar_radius_squared() + arm * arm);
    close(factor(&bar, &load), expected, 2e-3);
}

/// A spring in the middle of a column is worth a support from `16π²EI/L³` on (Timoshenko).
#[test]
fn spring_that_makes_a_column_buckle_in_two_waves() {
    let p = *Profile::tube(0.2, 0.01).unwrap().properties();
    let length = 5.0;
    let bend = STEEL.e * p.gross.principal[1];
    let needed = 16.0 * PI * PI * bend / (length * length * length);
    let two_waves = 4.0 * PI * PI * bend / (length * length);
    let load = Diagrams {
        axial: uniform(length, -1.0),
        ..Diagrams::default()
    };
    let held = |share: f64| {
        let mut bar = simple(p, length);
        bar.supports.push(Support {
            u: Hold::Spring(share * needed),
            v: Hold::Spring(share * needed),
            ..Support::free(length / 2.0)
        });
        factor(&bar, &load)
    };
    assert!(held(0.98) < 0.995 * two_waves);
    close(held(1.02), two_waves, 1e-5);
}

#[test]
fn bars_that_cannot_be_solved_say_why() {
    let p = unequal_angle();
    let load = Diagrams {
        mz: uniform(3.0, 1e3),
        ..Diagrams::default()
    };
    let mut bar = simple(p, 3.0);
    bar.supports.pop();
    let error = bar.buckling(&load).unwrap_err();
    assert!(error.message.contains("free to twist"), "{}", error.message);
    let axial = Diagrams {
        axial: uniform(3.0, -1.0),
        ..Diagrams::default()
    };
    let error = bar.buckling(&axial).unwrap_err();
    assert!(error.message.contains("loose"), "{}", error.message);
    let short = Diagrams {
        axial: uniform(2.0, -1.0),
        ..Diagrams::default()
    };
    assert!(simple(p, 3.0).buckling(&short).is_err());
    let negative = Lengths {
        strong: 1.0,
        weak: -1.0,
        torsion: 1.0,
    };
    assert_eq!(
        column_buckling(STEEL, &p, negative).unwrap_err().code,
        "ENG-E-0010"
    );
}

fn coefficient(edges: [Edge; 2], stress: [f64; 2], shear: f64, length: Option<f64>) -> f64 {
    let plate = PlateField {
        width: 0.5,
        thickness: 0.004,
        edges,
    };
    let load = PlateStress {
        edges: stress,
        shear,
    };
    let found = plate.buckling(STEEL, load, length).unwrap();
    found.unwrap().coefficient
}

/// Coefficients of Timoshenko and Gere, with a Poisson's ratio of 0.3.
#[test]
fn plate_coefficients() {
    use Edge::{Clamped, Elastic, Free, Simple};
    let push = [1.0, 1.0];
    close(coefficient([Simple, Simple], push, 0.0, None), 4.0, 1e-5);
    close(coefficient([Clamped, Clamped], push, 0.0, None), 6.97, 1e-3);
    close(coefficient([Simple, Clamped], push, 0.0, None), 5.41, 1e-3);
    close(coefficient([Free, Simple], push, 0.0, None), 0.425, 3e-3);
    close(coefficient([Clamped, Free], push, 0.0, None), 1.28, 3e-3);
    // Exact in plates of finite length: (m/r + r/m)².
    for ratio in [0.7, 1.4, 1.5, 2.6] {
        let waves = (1..5).map(|m| math::powi(f64::from(m) / ratio + ratio / f64::from(m), 2));
        let exact = waves.fold(f64::INFINITY, f64::min);
        let found = coefficient([Simple, Simple], push, 0.0, Some(0.5 * ratio));
        close(found, exact, 1e-5);
    }
    close(
        coefficient([Simple, Simple], [1.0, -1.0], 0.0, None),
        23.9,
        2e-3,
    );
    close(
        coefficient([Simple, Simple], [0.0, 1.0], 0.0, None),
        7.81,
        2e-3,
    );
    let none = [0.0, 0.0];
    close(coefficient([Simple, Simple], none, 1.0, None), 5.34, 2e-3);
    close(coefficient([Clamped, Clamped], none, 1.0, None), 8.98, 2e-3);
    close(
        coefficient([Simple, Simple], none, -1.0, Some(0.5)),
        9.34,
        3e-3,
    );
    // An elastic edge goes from one to the other.
    let edge = |k: f64| coefficient([Elastic(k); 2], push, 0.0, None);
    close(edge(0.0), 4.0, 1e-5);
    close(edge(1e12), 6.971, 1e-4);
    assert!(edge(1e4) > 4.05 && edge(1e4) < edge(2e4));
    // A pulled plate does not buckle.
    let plate = PlateField {
        width: 0.5,
        thickness: 0.004,
        edges: [Simple; 2],
    };
    let pulled = PlateStress {
        edges: [-1.0, -2.0],
        shear: 0.0,
    };
    assert_eq!(plate.buckling(STEEL, pulled, None).unwrap(), None);
}

/// The critical stress with any edges and gradient is where the differential equation of the
/// plate, integrated from one edge, meets the conditions of the other for the first time.
#[test]
fn plate_against_its_differential_equation() {
    use Edge::{Clamped, Free, Simple};
    let nu = 0.3;
    // Width 1 and rigidity 1: Y'''' = 2k²Y'' − k⁴Y + s(x)k²Y.
    let miss = |edges: [Edge; 2], stress: [f64; 2], k: f64, load: f64| {
        let square = k * k;
        let slope = |x: f64, y: [f64; 4]| {
            let push = load * (stress[0] + (stress[1] - stress[0]) * x);
            let fourth = 2.0 * square * y[2] + (push - square) * square * y[0];
            [y[1], y[2], y[3], fourth]
        };
        // The two conditions of an edge, as rows over Y and its derivatives.
        let rows = |edge: Edge| match edge {
            Free => [
                [-nu * square, 0.0, 1.0, 0.0],
                [0.0, -(2.0 - nu) * square, 0.0, 1.0],
            ],
            Clamped => [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0]],
            _ => [[1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]],
        };
        let starts = match edges[0] {
            Free => [
                [1.0, 0.0, nu * square, 0.0],
                [0.0, 1.0, 0.0, (2.0 - nu) * square],
            ],
            Clamped => [[0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]],
            _ => [[0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]],
        };
        let ends = starts.map(|mut y| {
            let steps = 400;
            let h = 1.0 / f64::from(steps);
            for i in 0..steps {
                let x = f64::from(i) * h;
                let add = |a: [f64; 4], b: [f64; 4], s: f64| [0, 1, 2, 3].map(|j| a[j] + s * b[j]);
                let a = slope(x, y);
                let b = slope(x + h / 2.0, add(y, a, h / 2.0));
                let c = slope(x + h / 2.0, add(y, b, h / 2.0));
                let d = slope(x + h, add(y, c, h));
                y = [0, 1, 2, 3].map(|j| y[j] + h / 6.0 * (a[j] + 2.0 * (b[j] + c[j]) + d[j]));
            }
            y
        });
        let value = |row: [f64; 4], y: [f64; 4]| -> f64 { (0..4).map(|j| row[j] * y[j]).sum() };
        let [p, q] = rows(edges[1]);
        value(p, ends[0]) * value(q, ends[1]) - value(p, ends[1]) * value(q, ends[0])
    };
    let cases = [
        ([Simple, Free], [1.0, 1.0], 1.5),
        ([Clamped, Free], [1.0, 1.0], 1.2),
        ([Simple, Free], [-0.5, 1.0], 1.1),
        ([Free, Clamped], [0.3, 1.0], 0.9),
        ([Clamped, Simple], [1.0, -1.0], 0.5),
        ([Simple, Simple], [-0.4, 1.0], 0.7),
    ];
    for (edges, stress, length) in cases {
        let (width, thickness) = (0.5, 0.004);
        let field = PlateField {
            width,
            thickness,
            edges,
        };
        let load = PlateStress {
            edges: stress,
            shear: 0.0,
        };
        let found = field.buckling(STEEL, load, Some(length * width)).unwrap();
        let found = found.unwrap();
        let k = PI * width / found.half_wavelength;
        let rigidity = STEEL.e * math::powi(thickness, 3) / (12.0 * (1.0 - nu * nu));
        let root = found.factor * thickness * width * width / rigidity;
        let at = |share: f64| miss(edges, stress, k, share * root);
        assert!(
            at(1.0 - 1e-4) * at(1.0 + 1e-4) < 0.0,
            "{edges:?} {stress:?}"
        );
        let sign = at(0.0).signum();
        assert!((0..100).all(|i| at(f64::from(i) / 100.5) * sign > 0.0));
    }
}

/// A square tube of equal walls buckles as four plates that hold each other simply.
#[test]
fn strips_find_local_and_global_buckling() {
    let (side, t) = (0.2, 0.004);
    let corners = [[0.0, 0.0], [side, 0.0], [side, side], [0.0, side]];
    let tube = Profile::bent(&corners, t, 0.0, true).unwrap();
    let range = [0.05, 30.0];
    let found = strip_minima(&tube, STEEL, [-1.0, 0.0, 0.0], range).unwrap();
    let nu = STEEL.poisson();
    let unit = PI * PI * STEEL.e / (12.0 * (1.0 - nu * nu)) * (t / side) * (t / side);
    let stress = found[0].factor / tube.properties().gross.area;
    close(stress, 4.0 * unit, 5e-3);
    close(found[0].half_wavelength, side, 0.02);
    assert!(found[0].fold_motion < 0.02);
    let whole = found[found.len() - 1];
    close(whole.half_wavelength, 30.0, 1e-9);
    let euler = PI * PI * STEEL.e * tube.properties().gross.iy / 900.0;
    close(whole.factor, euler, 5e-3);
    assert!(whole.fold_motion > 0.99);
    // Lips too short to hold their flanges: distortional buckling between both.
    let lips = [
        [0.01, 0.09],
        [0.0, 0.09],
        [0.0, 0.0],
        [0.15, 0.0],
        [0.15, 0.09],
        [0.14, 0.09],
    ];
    let channel = Profile::bent(&lips, 0.002, 0.0, false).unwrap();
    let range = [0.03, 2.0];
    let found = strip_minima(&channel, STEEL, [-1.0, 0.0, 0.0], range).unwrap();
    assert!(found
        .iter()
        .any(|m| m.fold_motion > 0.3 && m.half_wavelength > 0.2));
}

fn effective(turning: [f64; 2], sway: f64) -> f64 {
    let ends = ColumnEnds {
        stiffness: 2e7,
        length: 3.0,
        turning: turning.map(|r| r * 2e7 / 3.0),
        sway: sway * 2e7 / 27.0,
    };
    ends.effective_length_factor().unwrap()
}

/// The transcendental equations of the frames, written with the ratios of the columns to the
/// beams at each end: a braced beam gives `2/G`, and one that sways, `6/G`.
#[test]
fn effective_lengths_solve_the_frame_equations() {
    let inf = f64::INFINITY;
    close(effective([inf, inf], inf), 0.5, 1e-9);
    close(effective([0.0, inf], inf), 0.699_155_66, 1e-7);
    close(effective([0.0, 0.0], inf), 1.0, 1e-9);
    close(effective([inf, inf], 0.0), 1.0, 1e-9);
    close(effective([0.0, inf], 0.0), 2.0, 1e-9);
    for (a, b) in [(0.3, 2.0), (1.0, 1.0), (1.62, 10.0), (0.05, 25.0)] {
        let x = PI / effective([2.0 / a, 2.0 / b], inf);
        let braced = a * b / 4.0 * x * x
            + (a + b) / 2.0 * (1.0 - x / math::tan(x))
            + 2.0 * math::tan(x / 2.0) / x
            - 1.0;
        assert!(braced.abs() < 1e-7 * (1.0 + a * b * x * x), "{braced}");
        let x = PI / effective([6.0 / a, 6.0 / b], 0.0);
        let sway = (a * b * x * x - 36.0) / (6.0 * (a + b)) - x / math::tan(x);
        assert!(sway.abs() < 1e-7 * (1.0 + a * b * x * x), "{sway}");
    }
    // AISC Design Examples v15.1, E.4: 1.62 on top and 10 at the base give about 2.0.
    close(effective([6.0 / 1.62, 0.6], 0.0), 2.0, 0.02);
    // A pinned column against a sway spring moves as a rigid bar until kL = π²EI/L².
    let held = PI * PI;
    close(effective([0.0; 2], 0.5 * held), math::sqrt(2.0), 1e-9);
    close(effective([0.0; 2], 0.999 * held), 1.000_5, 1e-4);
    close(effective([0.0; 2], 1.001 * held), 1.0, 1e-9);
    let loose = ColumnEnds {
        stiffness: 1.0,
        length: 1.0,
        turning: [0.0; 2],
        sway: 0.0,
    };
    assert_eq!(
        loose.effective_length_factor().unwrap_err().code,
        "ENG-E-0010"
    );
    close(
        beam_end_stiffness(4e6, 8.0, FarEnd::Same).unwrap(),
        3e6,
        1e-12,
    );
}

/// Whether a bar stands under a multiple of its loads, against the factor that buckles it, in a
/// section where every movement joins the others and in one where they do not.
#[test]
fn a_bar_stands_up_to_its_factor() {
    let i_section = *one_axis().properties();
    for (properties, load_point) in [(i_section, Some([0.175, 0.0])), (unequal_angle(), None)] {
        let bar = simple(properties, 5.0);
        let strong = [[0.0, 1.0, 2.0], [2.0, 0.5, -1.0]];
        let mut diagrams = Diagrams {
            load_point,
            ..Diagrams::default()
        };
        let turned = |k: usize| strong.map(|v| v.map(|m| properties.moments_of([m, 0.0])[k]));
        diagrams.my = pieces(&[0.0, 1.8, 5.0], &turned(0));
        diagrams.mz = pieces(&[0.0, 1.8, 5.0], &turned(1));
        let most = factor(&bar, &diagrams);
        assert!(bar.stands(&diagrams, 0.999 * most).unwrap());
        assert!(!bar.stands(&diagrams, 1.001 * most).unwrap());
    }
}

/// Two points of a diagram that nearly touch, as a station beside the one of a point load,
/// change nothing. The height of the point load counts wherever the node is.
#[test]
fn close_points_of_a_diagram_change_nothing() {
    let bar = simple(*one_axis().properties(), 8.0);
    let height = Some([0.175, 0.0]);
    let peak = 3.2;
    // Tent with its top at `peak`, and one more point `gap` before it.
    let tent = |x: f64| {
        if x <= peak {
            x / peak
        } else {
            (8.0 - x) / (8.0 - peak)
        }
    };
    let line = |a: f64, b: f64| [tent(a), (tent(a) + tent(b)) / 2.0, tent(b)].map(|v| -v);
    let with = |places: &[f64]| {
        let values: Vec<_> = places.windows(2).map(|w| line(w[0], w[1])).collect();
        let diagrams = Diagrams {
            mz: pieces(places, &values),
            load_point: height,
            ..Diagrams::default()
        };
        factor(&bar, &diagrams)
    };
    let clear = with(&[0.0, peak, 8.0]);
    for gap in [1e-3, 1e-4, 1e-5, 1e-7] {
        close(with(&[0.0, peak - gap, peak, 8.0]), clear, 2e-4);
        close(with(&[0.0, gap, peak, 8.0]), clear, 2e-4);
    }
    let shear_center = Diagrams {
        mz: pieces(&[0.0, peak, 8.0], &[line(0.0, peak), line(peak, 8.0)]),
        ..Diagrams::default()
    };
    assert!((factor(&bar, &shear_center) / clear - 1.0).abs() > 0.05);
}
