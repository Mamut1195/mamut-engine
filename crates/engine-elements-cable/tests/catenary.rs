//! The elastic cable against the closed catenary, an integration of its equilibrium written
//! here, differences of its forces, and a published example.
use engine_core::math;
use engine_elements_cable::catenary::{Cable, Catenary};

type V = [f64; 3];

fn norm(a: V) -> f64 {
    math::sqrt(a.iter().map(|v| v * v).sum())
}

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} vs {expected}, off by {:e}",
        (actual - expected).abs()
    );
}

/// `∫ (1/|T| + 1/EA) T ds` by adaptive Simpson, from the tension at the first end alone.
fn integrated(hung: &Catenary, to: f64) -> V {
    let cable = hung.cable();
    let (start, w) = (hung.end_tensions()[0], cable.load());
    let slope = |s: f64| -> V {
        let t: V = std::array::from_fn(|i| start[i] - w[i] * s);
        t.map(|v| v * (1.0 / norm(t) + 1.0 / cable.ea()))
    };
    fn simpson(f: &dyn Fn(f64) -> V, a: f64, b: f64, fs: [V; 3], depth: u32) -> V {
        let m = 0.5 * (a + b);
        let [fl, fr] = [f(0.5 * (a + m)), f(0.5 * (m + b))];
        let h = b - a;
        let one: V = std::array::from_fn(|i| h / 6.0 * (fs[0][i] + 4.0 * fs[1][i] + fs[2][i]));
        let two: V = std::array::from_fn(|i| {
            h / 12.0 * (fs[0][i] + 4.0 * fl[i] + 2.0 * fs[1][i] + 4.0 * fr[i] + fs[2][i])
        });
        let off = (0..3).map(|i| (one[i] - two[i]).abs()).fold(0.0, f64::max);
        if depth == 0 || off <= 1e-13 * h {
            return std::array::from_fn(|i| two[i] + (two[i] - one[i]) / 15.0);
        }
        let left = simpson(f, a, m, [fs[0], fl, fs[1]], depth - 1);
        let right = simpson(f, m, b, [fs[1], fr, fs[2]], depth - 1);
        std::array::from_fn(|i| left[i] + right[i])
    }
    let n = 64;
    let mut sum = [0.0; 3];
    for k in 0..n {
        let a = to * f64::from(k) / f64::from(n);
        let b = to * f64::from(k + 1) / f64::from(n);
        let part = simpson(&slope, a, b, [slope(a), slope(0.5 * (a + b)), slope(b)], 40);
        sum = std::array::from_fn(|i| sum[i] + part[i]);
    }
    sum
}

/// Tight, just tight, just loose, loose, and folded cables, light and heavy, in any direction.
fn cases() -> Vec<(Cable, V)> {
    let mut out = Vec::new();
    for chord in [[100.0, 0.0, 0.0], [60.0, -35.0, 40.0], [0.4, 0.3, -90.0]] {
        for ratio in [0.99, 0.9999, 1.0, 1.0 + 1e-7, 1.001, 1.05, 1.6, 20.0] {
            for (ea, load) in [
                (3e7, [0.0, 0.0, -20.0]),
                (3e7, [3.0, 15.0, -9.0]),
                (2e9, [0.0, 0.0, -0.1]),
                (1e5, [0.0, -40.0, -300.0]),
            ] {
                let length = ratio * norm(chord);
                out.push((Cable::new(length, ea, load).unwrap(), chord));
            }
        }
    }
    out
}

#[test]
fn chord_is_the_integral_of_the_equilibrium() {
    for (cable, chord) in cases() {
        let hung = cable.hang(chord).unwrap();
        let length = cable.unstressed_length();
        let reached = integrated(&hung, length);
        for i in 0..3 {
            close(reached[i], chord[i], 2e-11 * length);
        }
        let point = hung.point(0.3).unwrap();
        let there = integrated(&hung, 0.3 * length);
        for (a, b) in point.position.into_iter().zip(there) {
            close(a, b, 2e-11 * length);
        }
        let [start, end] = hung.end_tensions();
        for i in 0..3 {
            let load = cable.load()[i] * length;
            close(
                end[i] - start[i] + load,
                0.0,
                1e-14 * (norm(start) + norm(end)),
            );
        }
    }
}

#[test]
fn inextensible_catenary_in_closed_form() {
    // y = a (cosh(x/a) − 1) with a = 80 m, from x = −70 to 110, hence chord and length.
    let (a, x1, x2) = (80.0, -70.0, 110.0);
    let height = |x: f64| a * math::cosh(x / a);
    let arc = |x: f64| a * math::sinh(x / a);
    let w = 12.0;
    let cable = Cable::new(arc(x2) - arc(x1), 1e18, [0.0, 0.0, -w]).unwrap();
    let hung = cable.hang([x2 - x1, 0.0, height(x2) - height(x1)]).unwrap();
    let [start, end] = hung.end_tensions();
    close(start[0], w * a, 1e-9);
    close(start[2], w * arc(x1), 1e-9);
    close(end[2], w * arc(x2), 1e-9);
    close(norm(end), w * height(x2), 1e-9);
    close(hung.farthest().position[0], -x1, 1e-9);
    close(hung.farthest().position[2], a - height(x1), 1e-9);
    // The tangent is parallel to the chord at sinh(x/a) = Δy/Δx.
    let slope = (height(x2) - height(x1)) / (x2 - x1);
    let x = a * math::asinh(slope);
    let depth = height(x1) + slope * (x - x1) - height(x);
    let sag = hung.sag().unwrap();
    close(sag.depth, depth, 1e-9);
    close(sag.point.position[0], x - x1, 1e-9);
}

#[test]
fn stretched_length_and_mean_tension_by_quadrature() {
    for (cable, chord) in cases() {
        let hung = cable.hang(chord).unwrap();
        let length = cable.unstressed_length();
        let n = 400;
        let lowest = hung.farthest();
        let mut sum = 0.0;
        for i in 0..n {
            let a = f64::from(i) / f64::from(n);
            let m = hung.point(a + 0.5 / f64::from(n)).unwrap();
            sum += norm(m.tension) / f64::from(n);
        }
        assert!(norm(lowest.tension) <= sum * (1.0 + 1e-9));
        close(hung.mean_tension() / sum, 1.0, 1e-5);
        close(
            hung.stretched_length(),
            length * (1.0 + hung.mean_tension() / cable.ea()),
            1e-12 * length,
        );
    }
}

/// Central differences of fourth order.
fn slope(f: impl Fn(f64) -> V, h: f64) -> V {
    let [a, b, c, d] = [f(-2.0 * h), f(-h), f(h), f(2.0 * h)];
    std::array::from_fn(|i| (a[i] - 8.0 * b[i] + 8.0 * c[i] - d[i]) / (12.0 * h))
}

#[test]
fn stiffness_is_the_derivative_of_the_force() {
    for (cable, chord) in cases() {
        let hung = cable.hang(chord).unwrap();
        let k = hung.stiffness();
        let size = k.iter().flatten().fold(0.0_f64, |m, v| m.max(v.abs()));
        for j in 0..3 {
            let moved = |h: f64| {
                let mut chord = chord;
                chord[j] += h;
                cable.hang(chord).unwrap().end_tensions()[1]
            };
            let steps = [1e-1, 1e-2, 1e-3, 1e-4, 1e-5, 1e-6, 1e-7].map(|h| slope(moved, h));
            for i in 0..3 {
                assert_eq!(k[i][j], k[j][i]);
                // Best of several steps: the curvature differs by many orders among the cases.
                let off = (steps.iter()).fold(f64::INFINITY, |m, s| m.min((s[i] - k[i][j]).abs()));
                close(off, 0.0, 3e-7 * size);
            }
        }
    }
}

#[test]
fn load_rate_is_the_derivative_with_the_load() {
    let rate = [2.0, -3.0, 5.0];
    for (cable, chord) in cases() {
        let hung = cable.hang(chord).unwrap();
        let exact = hung.load_rate(rate);
        let changed = |h: f64| {
            let load = cable.load();
            let load = std::array::from_fn(|i| load[i] + h * rate[i]);
            let cable = cable.with_load(load).unwrap();
            cable.hang(chord).unwrap().middle_tension()
        };
        let w = norm(cable.load());
        let steps = [1e-2, 1e-3, 1e-4].map(|h| slope(changed, h * w / 6.0));
        let size = norm(exact).max(1e-3 * cable.unstressed_length());
        for i in 0..3 {
            let off = (steps.iter()).fold(f64::INFINITY, |m, s| m.min((s[i] - exact[i]).abs()));
            // The tension of the stiffest tight cable is only known to EA times rounding.
            close(off, 0.0, 1e-6 * size + 1e-13 * cable.ea() / (1e-2 * w));
        }
    }
}

#[test]
fn vertical_folded_and_weightless_cables() {
    // Folded: it hangs from both ends, 2 m apart in height, and each arm holds its weight.
    let cable = Cable::new(10.0, 1e12, [0.0, 0.0, -30.0]).unwrap();
    let hung = cable.hang([0.0, 0.0, -2.0]).unwrap();
    let [start, end] = hung.end_tensions();
    close(start[2], -30.0 * 6.0, 1e-6);
    close(end[2], 30.0 * 4.0, 1e-6);
    assert!(hung.sag().is_none());
    close(hung.farthest().position[2], -6.0, 1e-6);
    assert_eq!(hung.stiffness()[0][0], 0.0);
    // Almost folded is almost the same.
    let near = cable.hang([1e-9, 0.0, -2.0]).unwrap();
    close(near.end_tensions()[0][2], start[2], 1e-6);
    // Stretched by 0.35 %, more than the 0.25 % of its weight alone: N = EA ε + w (L/2 − s).
    let cable = Cable::new(100.0, 1e6, [0.0, 0.0, -50.0]).unwrap();
    let hung = cable.hang([0.0, 0.0, -100.35]).unwrap();
    close(hung.end_tensions()[0][2], -(3500.0 + 2500.0), 1e-6);
    // Without load it is a string.
    let string = Cable::new(5.0, 1e6, [0.0; 3]).unwrap();
    close(
        norm(string.hang([3.0, 0.0, 4.01]).unwrap().middle_tension()),
        1600.72,
        0.01,
    );
    assert!(string.hang([3.0, 0.0, 3.0]).unwrap().is_slack());
    // And with a load that tends to zero, the same string.
    let light = string.with_load([0.0, 0.0, -1e-9]).unwrap();
    let light = light.hang([3.0, 0.0, 4.01]).unwrap();
    let pull = string.hang([3.0, 0.0, 4.01]).unwrap();
    for (a, b) in light.middle_tension().iter().zip(pull.middle_tension()) {
        close(*a, b, 1e-8);
    }
}

#[test]
fn length_from_a_tension() {
    for chord in [[300.0, 0.0, 0.0], [300.0, 0.0, 180.0], [40.0, 0.0, -300.0]] {
        for tension in [30.0, 900.0, 4e4, 5e5] {
            let load = [0.0, 6.0, -15.0];
            let along = [1.0, 0.0, 0.0];
            let cable = Cable::from_tension(chord, 3e7, load, along, tension).unwrap();
            let hung = cable.hang(chord).unwrap();
            close(hung.middle_tension()[0] / tension, 1.0, 1e-9);
        }
    }
    let error = Cable::from_tension([0.0, 0.0, 9.0], 1e7, [0.0, 0.0, -1.0], [1.0, 0.0, 0.0], 5.0);
    assert_eq!(error.unwrap_err().code, "ENG-E-0010");
}

#[test]
fn heat_lengthens_and_keeps_the_weight() {
    let cable = Cable::new(102.0, 3e7, [0.0, 0.0, -20.0]).unwrap();
    let hot = cable.elongated(23e-6 * 50.0).unwrap();
    close(hot.unstressed_length(), 102.0 * 1.00115, 1e-12);
    close(hot.load()[2] * hot.unstressed_length(), -2040.0, 1e-10);
    let depth = |cable: Cable| cable.hang([100.0, 0.0, 0.0]).unwrap().sag().unwrap().depth;
    assert!(depth(hot) > depth(cable));
}

/// arXiv 2401.05609v5, tables 1 and 4, case A, checked in the text: 304.8 m, 308.8 m of cable of
/// 5 kN/m, E = 131 GPa and 548.4 mm². H = 1599.97 kN, V = 772.000 kN, middle at −36.132 m.
#[test]
fn published_heavy_cable() {
    let cable = Cable::new(308.8, 1.31e11 * 548.4e-6, [0.0, 0.0, -5000.0]).unwrap();
    let hung = cable.hang([304.8, 0.0, 0.0]).unwrap();
    let end = hung.end_tensions()[1];
    close(end[0], 1599.97e3, 5.0);
    close(end[2], 772.000e3, 1e-3);
    close(hung.sag().unwrap().depth, 36.132, 5e-4);
    // Case B, 50 m of difference in height.
    let end = cable.hang([304.8, 0.0, 50.0]).unwrap().end_tensions()[1];
    close(end[0], 1844.57e3, 5.0);
    close(end[2], 1090.30e3, 5.0);
}

#[test]
fn invalid_data() {
    assert_eq!(
        Cable::new(0.0, 1.0, [0.0; 3]).unwrap_err().code,
        "ENG-E-0010"
    );
    assert_eq!(
        Cable::new(1.0, f64::NAN, [0.0; 3]).unwrap_err().code,
        "ENG-E-0008"
    );
    let cable = Cable::new(1.0, 1.0, [0.0; 3]).unwrap();
    assert_eq!(
        cable.hang([f64::INFINITY, 0.0, 0.0]).unwrap_err().code,
        "ENG-E-0008"
    );
    assert_eq!(cable.elongated(-1.0).unwrap_err().code, "ENG-E-0010");
}

/// The mean pull along the chord, for level, steep, and vertical cables.
#[test]
fn length_from_a_force_along_the_chord() {
    for chord in [
        [100.0, 0.0, 0.0],
        [40.0, -30.0, 90.0],
        [0.0, 0.0, -60.0],
        [0.0, 0.0, 60.0],
    ] {
        for (force, load) in [(80e3, 25.0), (8e3, 40.0), (5e3, 0.0)] {
            let cable = Cable::from_force(chord, 20e6, [0.0, 0.0, -load], force).unwrap();
            let middle = cable.hang(chord).unwrap().middle_tension();
            let along: f64 = (0..3).map(|i| middle[i] * chord[i]).sum::<f64>() / norm(chord);
            close(along / force, 1.0, 1e-9);
        }
    }
    // Hanging down, the pull at the middle is at least that of half of its own weight.
    let error = Cable::from_force([0.0, 0.0, -60.0], 20e6, [0.0, 0.0, -40.0], 10.0);
    assert_eq!(error.unwrap_err().code, "ENG-E-0010");
}

/// With wind the lowest point is not the farthest one along the load.
#[test]
fn lowest_point_with_wind() {
    let cable = Cable::new(203.0, 30e6, [0.0, 12.0, -16.0]).unwrap();
    let hung = cable.hang([200.0, 0.0, 14.0]).unwrap();
    let lowest = hung.lowest().position[2];
    let sampled = (0..=20_000).map(|i| hung.point(f64::from(i) / 20_000.0).unwrap().position[2]);
    let sampled = sampled.fold(f64::INFINITY, f64::min);
    assert!(lowest <= sampled + 1e-12);
    close(lowest, sampled, 1e-6);
    assert!(hung.farthest().position[2] > lowest + 1e-3);
}
