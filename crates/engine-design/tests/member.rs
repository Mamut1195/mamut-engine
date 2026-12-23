//! Deflections and slender members against closed forms.
use engine_core::math;
use engine_design::member::*;
use std::f64::consts::PI;

fn close(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected} within {relative}"
    );
}

/// Parts of a length that are not equal, so that no error cancels by symmetry.
fn pieces(length: f64, value: impl Fn(f64) -> f64) -> Vec<Piece> {
    let cuts = [0.0, 0.07, 0.2, 0.35, 0.5, 0.6, 0.8, 0.9, 1.0].map(|s| s * length);
    let piece = |w: &[f64]| Piece {
        from: w[0],
        to: w[1],
        values: [value(w[0]), value((w[0] + w[1]) / 2.0), value(w[1])],
    };
    cuts.windows(2).map(piece).collect()
}

#[test]
fn deflections_of_beams_and_cantilevers() {
    let (l, q, ei) = (6.0, 20e3, 30e6);
    let beam = pieces(l, |x| q * x * (l - x) / (2.0 * ei));
    let moved = deflections(&beam, Reference::Chord).unwrap();
    close(-moved[4], 5.0 * q * math::powi(l, 4) / (384.0 * ei), 1e-12);
    assert!(moved[0] == 0.0 && moved[8].abs() < 1e-15);
    let fine: Vec<_> = beam.iter().flat_map(|p| p.split(3)).collect();
    let finer = deflections(&fine, Reference::Chord).unwrap();
    close(finer[12], moved[4], 1e-12);
    let x = fine[4].to;
    let exact = q * x * (l * l * l - 2.0 * l * x * x + x * x * x) / (24.0 * ei);
    close(-finer[5], exact, 1e-12);
    // Fixed at the start, with a force at the end; and the same one fixed at its end.
    let tip = 9e3 * l * l * l / (3.0 * ei);
    let start = deflections(&pieces(l, |x| 9e3 * (l - x) / ei), Reference::Start).unwrap();
    close(start[8], tip, 1e-12);
    let end = deflections(&pieces(l, |x| 9e3 * x / ei), Reference::End).unwrap();
    close(end[0], tip, 1e-12);
    assert!(end[8].abs() < 1e-15);
    let mut apart = beam;
    apart[3].from += 0.01;
    assert_eq!(
        deflections(&apart, Reference::Chord).unwrap_err().code,
        "ENG-E-0010"
    );
}

#[test]
fn slender_columns_match_the_exact_solution() {
    let column = Slender {
        length: 5.0,
        stiffness: 2.5e7,
        compression: 0.6 * PI * PI * 1e6,
        bow: 0.0,
    };
    let l = column.length;
    let k = math::sqrt(column.compression / column.stiffness);
    close(column.buckling_load().unwrap(), PI * PI * 1e6, 1e-14);
    // Moments of different size and sign at the ends.
    let (a, b) = (80e3, -30e3);
    let first = |x: f64| a + (b - a) * x / l;
    let ends = pieces(l, first);
    for (added, piece) in slender_moments(&ends, &column).unwrap().iter().zip(&ends) {
        for (found, x) in [
            (added.middle, (piece.from + piece.to) / 2.0),
            (added.end, piece.to),
        ] {
            let exact = (a * math::sin(k * (l - x)) + b * math::sin(k * x)) / math::sin(k * l);
            assert!((found - (exact - first(x))).abs() < 1e-7 * a, "{x}");
            // The bound holds for any diagram with that largest moment.
            assert!(column.most_added(x, a).unwrap() >= found.abs() - 1e-6);
        }
    }
    // Uniform load across, whose largest moment has a closed form.
    let q = 12e3;
    let loaded = pieces(l, |x| q * x * (l - x) / 2.0);
    let added = slender_moments(&loaded, &column).unwrap()[3].end;
    let exact = q / (k * k) * (1.0 / math::cos(k * l / 2.0) - 1.0);
    close(q * l * l / 8.0 + added, exact, 1e-8);
    // Constant moment: the bound is the solution.
    let constant = slender_moments(&pieces(l, |_| a), &column).unwrap()[3].end;
    close(column.most_added(l / 2.0, a).unwrap(), constant, 1e-9);
    close(a + constant, a / math::cos(k * l / 2.0), 1e-9);
    let bowed = Slender {
        bow: 0.01,
        ..column
    };
    let expected = column.compression * 0.01 / (1.0 - 0.6);
    close(bowed.bow_moment(l / 2.0).unwrap(), expected, 1e-12);
}

#[test]
fn compression_beyond_buckling_and_tension() {
    let column = |compression| Slender {
        length: 5.0,
        stiffness: 2.5e7,
        compression,
        bow: 0.02,
    };
    let diagram = pieces(5.0, |_| 1e3);
    let buckled = slender_moments(&diagram, &column(1.01 * PI * PI * 1e6));
    assert_eq!(buckled.unwrap_err().code, "ENG-E-0007");
    for load in [0.0, -4e6] {
        assert_eq!(column(load).bow_moment(2.0).unwrap(), 0.0);
        let added = slender_moments(&diagram, &column(load)).unwrap();
        assert!(added.iter().all(|a| a.middle == 0.0 && a.end == 0.0));
    }
    // A very small compression does not lose digits.
    let small = slender_moments(&diagram, &column(1.0)).unwrap()[3].end;
    close(small, 1e3 * 25.0 / (8.0 * 2.5e7), 1e-6);
    let short = pieces(4.0, |_| 1e3);
    assert!(slender_moments(&short, &column(1e5)).is_err());
}
