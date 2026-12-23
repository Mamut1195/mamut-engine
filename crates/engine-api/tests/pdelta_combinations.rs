//! P-Delta of each combination, with the axial forces that all its loads cause together.
use engine_api::{run, validate, CancelToken, Dof, Status, Structure};
use engine_core::math;
use serde_json::{json, Value};

type Checked = Result<(), Box<dyn std::error::Error>>;

const L: f64 = 5.0;
const EI: f64 = 2e7;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        ((actual - expected) / expected).abs() <= tolerance,
        "{actual} != {expected}"
    );
}

/// Vertical cantilever of eight members, with P and H at its top.
fn column(p: f64, h: f64) -> Structure {
    let mut s = Structure::plane();
    s.material("m", &[("E", 2e11)]);
    s.section("s", &[("A", 0.02), ("I", EI / 2e11)]);
    for i in 0..=8 {
        s.node(i, [0.0, L * f64::from(i) / 8.0, 0.0]);
    }
    s.fixed(0);
    for i in 1..=8 {
        s.member(i, [i - 1, i], "s", "m");
    }
    s.node_load("G", 8, [0.0, -p, 0.0, 0.0, 0.0, 0.0]);
    s.node_load("W", 8, [h, 0.0, 0.0, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    s
}

fn euler() -> f64 {
    math::powi(std::f64::consts::PI / (2.0 * L), 2) * EI
}

#[test]
fn each_combination_amplifies_with_its_own_axial_force() -> Checked {
    let h = 1e3;
    let mut s = column(0.1 * euler(), h);
    s.combination("a", &[("G", 1.0), ("W", 1.0)]);
    s.combination("b", &[("W", -2.0), ("G", 5.0)]);
    // Upwards: 30 times the buckling load, but in tension.
    s.combination("up", &[("G", -300.0), ("W", 1.0)]);
    let results = s.p_delta_combinations()?;
    assert!(results.cases.is_empty());
    let moment = |id: &str| {
        let r = results.combination(id).unwrap();
        r.node(0).unwrap().reactions[5]
    };
    let k = |ratio: f64| math::sqrt(ratio * euler() / EI);
    let bent = |k: f64, h: f64| h * math::sin(k * L) / math::cos(k * L) / k;
    close(moment("a"), bent(k(0.1), h), 2e-6);
    close(moment("b"), -2.0 * bent(k(0.5), h), 2e-6);
    // tanh(kL) = 1 within 1e-7.
    close(moment("up"), h / k(30.0), 2e-2);
    Ok(())
}

/// Two bars from the ends of a base of 8 m to an apex at 3 m.
/// The lateral load changes the axial force of each one, and Kg with it.
#[test]
fn the_lateral_load_changes_the_axial_forces_of_kg() -> Checked {
    let (ea, p, h) = (4e4, 6e3, 3e3);
    let mut s = Structure::plane();
    s.material("m", &[("E", ea / 0.01)]);
    s.section("s", &[("A", 0.01)]);
    s.node(1, [-4.0, 0.0, 0.0]).node(2, [4.0, 0.0, 0.0]);
    s.node(3, [0.0, 3.0, 0.0]);
    s.support(1, &[Dof::Ux, Dof::Uy]);
    s.support(2, &[Dof::Ux, Dof::Uy]);
    s.truss(1, [1, 3], "s", "m").truss(2, [2, 3], "s", "m");
    s.node_load("G", 3, [0.0, -p, 0.0, 0.0, 0.0, 0.0]);
    s.node_load("W", 3, [h, 0.0, 0.0, 0.0, 0.0, 0.0]);
    s.combination("c", &[("G", 1.0), ("W", 1.0)]);
    s.allow_experimental();

    // Each bar resists EA/L along itself and N/L across, with N of the same displacements.
    let bars = [[0.8, 0.6], [-0.8, 0.6]];
    let mut u = [0.0; 2];
    for _ in 0..200 {
        let mut k = [[0.0; 2]; 2];
        for c in bars {
            let n = ea / 5.0 * (c[0] * u[0] + c[1] * u[1]);
            for i in 0..2 {
                for j in 0..2 {
                    let unit = if i == j { 1.0 } else { 0.0 };
                    k[i][j] += (ea * c[i] * c[j] + n * (unit - c[i] * c[j])) / 5.0;
                }
            }
        }
        let det = k[0][0] * k[1][1] - k[0][1] * k[1][0];
        u = [
            (h * k[1][1] + p * k[0][1]) / det,
            (-p * k[0][0] - h * k[1][0]) / det,
        ];
    }
    let results = s.p_delta_combinations()?;
    let apex = results.combination("c").unwrap().node(3).unwrap();
    close(apex.displacements[0], u[0], 2e-8);
    close(apex.displacements[1], u[1], 2e-8);
    // The axial forces of gravity alone give something else.
    let frozen = s.p_delta(("G", 1.0), ("W", 1.0))?;
    let frozen = frozen.combination("pDelta").unwrap().node(3).unwrap();
    assert!((frozen.displacements[0] / u[0] - 1.0).abs() > 1e-2);
    Ok(())
}

fn document(s: &Structure) -> String {
    let options = json!({"tolerance": 1e-8, "max_iterations": 50});
    s.document(json!({"method": "pDeltaCombinations", "options": options}))
        .to_string()
}

#[test]
fn a_combination_that_buckles_is_named_and_the_others_are_still_checked() -> Checked {
    let mut s = column(0.5 * euler(), 1e3);
    s.combination("safe", &[("G", 1.0), ("W", 1.0)]);
    s.combination("heavy", &[("G", 2.4)]);
    s.combination("light", &[("G", 0.5)]);
    let outcome = run(&document(&s), &CancelToken::new(), |_| {});
    let found: Value = serde_json::from_str(&outcome.document)?;
    assert_eq!(outcome.status, Status::Unstable, "{found}");
    assert_eq!(found["combinations"], json!([]));
    let reports = found["convergence"]["combinations"].as_array().unwrap();
    let states: Vec<_> = reports.iter().map(|r| (&r["id"], &r["status"])).collect();
    assert_eq!(
        json!(states),
        json!([["safe", "ok"], ["heavy", "unstable"], ["light", "ok"]])
    );
    assert_eq!(reports[1]["inertia"][1], 1);
    let error = &found["diagnostics"][0];
    assert_eq!(error["entities"], json!([{"kind": "case", "id": "heavy"}]));
    Ok(())
}

#[test]
fn it_needs_combinations_and_says_so_before_running() -> Checked {
    let input = document(&column(1.0, 1.0));
    let outcome = run(&input, &CancelToken::new(), |_| {});
    let found: Value = serde_json::from_str(&outcome.document)?;
    assert_eq!(outcome.status, Status::Invalid);
    let expected = serde_json::to_value(validate(&input)?)?;
    assert_eq!(found["diagnostics"], expected);
    assert_eq!(expected[0]["code"], "API-E-INPUT");
    Ok(())
}
