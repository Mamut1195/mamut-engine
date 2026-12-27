//! `model.edge_moments`: moments of slabs at their supports against equilibrium and the series of
//! plates; see `provenance/ENG-ANL-024.md`.
use engine_api::{Results, Structure};
use engine_core::math;
use engine_core::Dof;
use serde_json::{json, Value};

const LENGTH: f64 = 4.0;
const SPAN: u32 = 4;
const TIP: f64 = 10e3;

#[track_caller]
fn near(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs(),
        "{actual} is not {expected}"
    );
}

/// Cantilever slab 1 m wide, without Poisson, turned `angle` in plan and with its sides leaning
/// `lean`. Shells 1 to 4 go from the support to the tip.
fn cantilever(angle: f64, lean: f64, corrected: bool) -> Structure {
    let (s1, c1) = math::sin_cos(angle);
    let mut s = Structure::space();
    s.material("c", &[("E", 30e9), ("G", 15e9)]);
    for i in 0..=SPAN {
        for j in 0..2 {
            let shift = if i == 0 || i == SPAN { 0.0 } else { lean };
            let along = f64::from(i) * LENGTH / f64::from(SPAN) + shift * (f64::from(j) - 0.5);
            let (x, y) = (along, f64::from(j));
            s.node(1 + i + 10 * j, [c1 * x - s1 * y, s1 * x + c1 * y, 0.0]);
        }
    }
    for i in 0..SPAN {
        s.shell(1 + i, [1 + i, 2 + i, 12 + i, 11 + i], 0.2, "c", None);
    }
    s.fixed(1).fixed(11);
    for node in [1 + SPAN, 11 + SPAN] {
        s.node_load("tip", node, [0.0, 0.0, -TIP / 2.0, 0.0, 0.0, 0.0]);
    }
    if corrected {
        s.edge_moments(&[1, 2, 3, 4]);
    }
    s.allow_experimental();
    s
}

/// Greatest bending moment, about any axis, at a point of a shell: 0 is its center.
fn bending(points: &[engine_api::ShellPoint], point: usize) -> f64 {
    let [_, _, _, x, y, xy, ..] = points[point].resultants;
    let mean = (x + y) / 2.0;
    mean.abs() + math::hypot((x - y) / 2.0, xy)
}

fn at(found: &Results, case: &str, shell: u32, point: usize) -> f64 {
    let case = found.case(case).unwrap();
    bending(&case.shell(shell).unwrap().points, point)
}

#[test]
fn a_support_has_the_moment_of_the_load() {
    let raw = cantilever(0.0, 0.0, false).static_linear().unwrap();
    // The element repeats the moment of its middle.
    near(at(&raw, "tip", 1, 1), TIP * 3.5, 1e-6);
    for angle in [0.0, 0.6] {
        let found = cantilever(angle, 0.0, true).static_linear().unwrap();
        for shell in 1..=SPAN {
            let start = LENGTH - f64::from(shell - 1);
            near(at(&found, "tip", shell, 0), TIP * (start - 0.5), 1e-6);
            for corner in [1, 4] {
                near(at(&found, "tip", shell, corner), TIP * start, 1e-6);
            }
            if shell < SPAN {
                near(at(&found, "tip", shell, 2), TIP * (start - 1.0), 1e-6);
            }
        }
    }
    // Leaning sides: the moments stay close, where those of the element are a half meter off.
    let found = cantilever(0.0, 0.3, true).static_linear().unwrap();
    for shell in 2..SPAN {
        let start = LENGTH - f64::from(shell - 1);
        let mean = (at(&found, "tip", shell, 1) + at(&found, "tip", shell, 4)) / 2.0;
        near(mean, TIP * start, 0.05);
    }
}

/// The spectrum corrects each mode: with one mode, its moments keep the shape of the load.
#[test]
fn a_spectrum_combines_corrected_modes() {
    let mut s = cantilever(0.0, 0.0, true);
    for node in [1 + SPAN, 11 + SPAN] {
        s.mass(node, [0.0, 0.0, 4e3, 0.0, 0.0, 0.0]);
    }
    let table = json!({"pairs": [[0.0, 3.0], [9.0, 3.0]], "damping": 0.05,
        "units": "periodSecondsAccelerationMetersPerSecondSquared",
        "interpolation": "linear", "extrapolation": "error"});
    let options = json!({"mode_count": 1, "mass_kind": "lumped", "modal_combination": "srss",
        "directional_combination": "srss", "directional_factors": [1.0],
        "directions": [{"direction": [0.0, 0.0, 1.0], "spectra": [table]}]});
    let found = s
        .run(json!({"method": "responseSpectrum", "options": options}))
        .unwrap();
    let shells = &found.envelopes.last().unwrap().shells;
    let force = 8e3 * 3.0;
    near(bending(&shells[0].points, 0), force * 3.5, 1e-6);
    near(bending(&shells[0].points, 1), force * 4.0, 1e-6);
}

/// Clamped square plate under an even load, with the moment at the middle of its sides of the
/// known series, 0.0513 q a².
#[test]
fn a_clamped_plate_is_close_to_its_series() {
    let edge = |corrected: bool| {
        let (n, side) = (8_u32, 4.0);
        let mut s = Structure::space();
        s.material("c", &[("E", 30e9), ("G", 30e9 / 2.6)]);
        for j in 0..=n {
            for i in 0..=n {
                let id = 1 + i + 100 * j;
                let at = |k: u32| f64::from(k) * side / f64::from(n);
                s.node(id, [at(i), at(j), 0.0]);
                if i % n == 0 || j % n == 0 {
                    s.fixed(id);
                } else {
                    s.support(id, &[Dof::Ux, Dof::Uy, Dof::Rz]);
                }
            }
        }
        let mut all = Vec::new();
        for j in 0..n {
            for i in 0..n {
                let (id, a) = (1000 + i + n * j, 1 + i + 100 * j);
                s.shell(id, [a, a + 1, a + 101, a + 100], 0.04, "c", None);
                s.surface_load("q", id, [0.0, 0.0, -5e3]);
                all.push(id);
            }
        }
        if corrected {
            s.edge_moments(&all);
        }
        let found = s.static_linear().unwrap();
        // At the middle of the left side.
        let shell = found
            .case("q")
            .unwrap()
            .shell(1000 + n * (n / 2))
            .unwrap()
            .clone();
        shell.points[1].resultants[3] / (5e3 * side * side)
    };
    let (raw, corrected) = (edge(false), edge(true));
    near(corrected, 0.0513, 0.03);
    assert!(raw < 0.0513 * 0.9, "{raw}");
}

#[test]
fn slab_bars_are_designed_for_the_corrected_moment() {
    let design = json!({"slabs": [{"id": "s", "shells": [1, 2, 3, 4], "along": [1.0, 0.0, 0.0],
        "strength": ["tip"]}]});
    let required = |corrected: bool| {
        let mut s = cantilever(0.0, 0.0, corrected);
        s.concrete_design(design.clone());
        let found = s.static_linear().unwrap();
        let largest = found.concrete_slabs[0].required.iter().map(|m| m.moment);
        largest.fold(0.0, f64::max)
    };
    near(required(false), TIP * 3.5, 1e-6);
    near(required(true), TIP * LENGTH, 1e-6);
}

#[test]
fn mistakes_say_what_to_change() {
    let refused = |shells: &[&[u32]], text: &str| {
        let mut s = cantilever(0.0, 0.0, false);
        for list in shells {
            s.edge_moments(list);
        }
        let message = s.static_linear().unwrap_err().to_string();
        assert!(message.contains(text), "{message}");
    };
    refused(&[&[1, 9]], "shell 9 does not exist");
    refused(&[&[1, 2], &[2, 3]], "shell 2 is repeated");
    let document: Value = cantilever(0.0, 0.0, true).document(json!({"method": "linearStatic"}));
    assert_eq!(
        document["model"]["edge_moments"],
        json!([{"shells": [1, 2, 3, 4]}])
    );
}
