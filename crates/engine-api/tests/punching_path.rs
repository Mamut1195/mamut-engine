//! SOURCE: own derivation, provenance/ENG-ANL-016.md. No published values or oracles.
//!
//! Punching along a nonlinear analysis against the end forces of the columns and the section
//! of the perimeter, both by hand.
use engine_api::{
    DirectIntegration, Dof, GroundMotion, NonlinearHistory, PunchingPath, PushoverOptions, Results,
    Structure, TimeHistoryOptions,
};
use engine_core::math;
use serde_json::json;

type Checked = Result<(), Box<dyn std::error::Error>>;

const DEPTH: f64 = 0.16;
/// Side of the perimeter: a column of 0.4 m and 0.08 m at each side.
const SIDE: f64 = 0.56;
const SHARES: [f64; 2] = [0.4, 0.3];
/// Nodes of the slab over the columns: no symmetry.
const COLUMNS: [[u32; 2]; 4] = [[2, 2], [6, 2], [2, 5], [6, 6]];

fn id(i: u32, j: u32) -> u32 {
    100 + 10 * j + i
}

/// Slab of 8 × 8 m on four columns of 3 m. The weight is on the shells, and the lateral force
/// and the mass away from the columns.
fn slab(strength: f64, from: &[&str]) -> Structure {
    let mut s = Structure::space();
    s.material("c", &[("E", 25e9), ("G", 25e9 / 2.4)]);
    let inertia = 0.4_f64 * 0.4 * 0.4 * 0.4 / 12.0;
    let own = [
        ("A", 0.16),
        ("Iy", inertia),
        ("Iz", inertia),
        ("J", 1.7 * inertia),
    ];
    s.section("column", &own).allow_experimental();
    let mut shells = vec![];
    for j in 0..=8 {
        for i in 0..=8 {
            s.node(id(i, j), [f64::from(i), f64::from(j), 3.0]);
            if i > 0 && j > 0 {
                let nodes = [id(i - 1, j - 1), id(i, j - 1), id(i, j), id(i - 1, j)];
                let shell = 1000 + id(i, j);
                s.shell(shell, nodes, 0.2, "c", None);
                s.surface_load("G", shell, [0.0, 0.0, -9e3]);
                shells.push(shell);
            }
        }
    }
    let mut columns = vec![];
    for (k, [i, j]) in (1..).zip(COLUMNS) {
        s.node(k, [f64::from(i), f64::from(j), 0.0]).fixed(k);
        // Local y along X, and local z along Y.
        let member = s.member(k, [k, id(i, j)], "column", "c");
        member.orientation([0.0, 1.0, 0.0]);
        columns.push(
            json!({"id": format!("C{k}"), "node": id(i, j), "size": [0.4, 0.4], "punching": {
            "corners": "square", "moment_shares": SHARES,
            "perimeters": [{"distance": 0.08, "depth": DEPTH, "strength": strength}]}}),
        );
    }
    for (node, share) in [(id(0, 0), 0.6), (id(8, 8), 0.4)] {
        s.node_load("H", node, [share, 0.3 * share, 0.0, 0.0, 0.0, 0.0]);
        let mass = 6e4 * share;
        s.mass(node, [mass, mass, mass, 0.0, 0.0, 0.0]);
    }
    s.concrete_design(
        json!({"slabs": [{"id": "S", "shells": shells, "along": [1, 0, 0],
        "strength": from, "columns": columns}]}),
    );
    s
}

/// Stress around a column from the forces at its upper end, `V/(b d)` with `b = 4a` and the
/// part of each moment on `J/c = 2a³/3 · d / (a/2)`.
fn stress(end: &[f64]) -> f64 {
    let moments = SHARES[0] * end[4].abs() + SHARES[1] * end[5].abs();
    let inertia = 2.0 * SIDE * SIDE * SIDE / 3.0;
    (end[0].abs() / (4.0 * SIDE) + moments * (SIDE / 2.0) / inertia) / DEPTH
}

/// Compares the path of a column with its stress at each point, by hand.
fn compare(
    path: &PunchingPath,
    by_hand: &[(f64, f64)],
    strength: f64,
    at: fn(&PunchingPath) -> [Option<f64>; 2],
) {
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-5 * b.abs(), "{a} {b}");
    let most = by_hand
        .iter()
        .fold((0.0, 0.0), |m, p| if p.1 > m.1 { *p } else { m });
    let [worst, first] = at(path);
    near(path.worst.stress, most.1);
    near(path.worst.utilization, most.1 / strength);
    assert_eq!(worst, Some(most.0));
    let exceeded = by_hand.iter().position(|p| p.1 > strength);
    assert_eq!(first, exceeded.map(|i| by_hand[i].0));
    if let (Some(i), Some(found)) = (exceeded, &path.first_exceeded) {
        near(found.stress, by_hand[i].1);
        assert_eq!(found.previous, (i > 0).then(|| by_hand[i - 1].0));
    }
}

fn warned(results: &Results) -> Vec<String> {
    let all = serde_json::from_str::<serde_json::Value>(results.to_json()).unwrap()["diagnostics"]
        .clone();
    let all = all.as_array().into_iter().flatten();
    let own = all.filter(|d| d["code"] == "API-W-PUNCHING");
    own.map(|d| d["cause"].as_str().unwrap_or("").to_string())
        .collect()
}

#[test]
fn a_pushover_tells_where_each_column_punches_first() -> Checked {
    for (sense, second_order) in [(1.0, false), (-1.0, true)] {
        // The first excess is inside the curve, at some columns only.
        let strength = 1.5e6;
        let mut states: Vec<f64> = (1..10).map(|i| sense * 0.002 * f64::from(i)).collect();
        states.push(sense * 0.02);
        let options = PushoverOptions {
            gravity: vec![("G".into(), 1.0)],
            lateral: "H".into(),
            eccentricity: 0.0,
            control: (id(4, 4), Dof::Ux).into(),
            targets: vec![sense * 0.02],
            step: 0.05,
            second_order,
            states,
            performance: None,
        };
        let results = slab(strength, &["gravity", "state3"]).pushover(&options)?;
        let curve = results.pushover().ok_or("curve")?;
        assert_eq!(curve.steps.len(), 11);
        let mut firsts = vec![];
        for (k, found) in (1..).zip(&results.concrete_slabs[0].punching) {
            let mut by_hand = vec![];
            for (i, step) in curve.steps.iter().enumerate() {
                let name = if i == 0 {
                    "gravity".into()
                } else {
                    format!("state{i}")
                };
                let case = results.case(&name).ok_or("state")?;
                let end = case.member(k).ok_or("column")?.end_forces.clone();
                by_hand.push((step.displacement, stress(&end[6..])));
            }
            let path = found.path.as_ref().ok_or("path")?;
            compare(path, &by_hand, strength, |p| {
                let first = p.first_exceeded.as_ref();
                [p.worst.displacement, first.and_then(|f| f.displacement)]
            });
            // `strength` only names two of the points.
            let named = by_hand[0].1.max(by_hand[3].1);
            assert!((found.stress / named - 1.0).abs() < 1e-5);
            firsts.extend(path.first_exceeded.as_ref().map(|f| (f.displacement, k)));
        }
        firsts
            .sort_by(|a, b| (sense * a.0.unwrap_or(0.0)).total_cmp(&(sense * b.0.unwrap_or(0.0))));
        let warned = warned(&results);
        assert_eq!(warned.len(), 1);
        assert!(!firsts.is_empty() && firsts[0].0 != Some(curve.steps[0].displacement));
        let at = format!("{:.4e} m", firsts[0].0.unwrap_or(0.0));
        assert!(warned[0].contains(&at), "{warned:?} {firsts:?}");
        assert!(
            warned[0].contains(&format!("{} of 4", firsts.len())),
            "{warned:?}"
        );

        let results = slab(1e8, &["final"]).pushover(&options)?;
        assert!(self::warned(&results).is_empty());
        let mut paths = results.concrete_slabs[0].punching.iter().map(|p| &p.path);
        assert!(paths.all(|p| p.as_ref().is_some_and(|p| p.first_exceeded.is_none())));
    }
    Ok(())
}

#[test]
fn a_history_tells_the_instant_and_the_forces_are_simultaneous() -> Checked {
    let strength = 1.2e6;
    for sense in [1.0, -1.0] {
        let shake = |i: i32| {
            let t = 0.01 * f64::from(i);
            sense * 6.0 * math::sin(18.0 * t) * (t / 0.5).min(1.0)
        };
        let options = TimeHistoryOptions {
            motions: vec![GroundMotion {
                direction: [1.0, 0.0, 0.0],
                accelerations: (0..80).map(shake).collect(),
            }],
            time_step: 0.01,
            direct: Some(DirectIntegration::default()),
            nonlinear: Some(NonlinearHistory::default()),
            static_loads: vec![("G".into(), 1.0)],
            members: vec![1, 2, 3, 4],
            ..TimeHistoryOptions::default()
        };
        let results = slab(strength, &["peak1"]).time_history(&options)?;
        let history = results.time_history().ok_or("history")?;
        let mut some = 0;
        for (found, member) in results.concrete_slabs[0]
            .punching
            .iter()
            .zip(&history.members)
        {
            let rows = member.end_forces.iter().enumerate();
            let by_hand: Vec<_> = rows
                .map(|(i, f)| (0.01 * i as f64, stress(&f[6..])))
                .collect();
            compare(
                found.path.as_ref().ok_or("path")?,
                &by_hand,
                strength,
                |p| [p.worst.time, p.first_exceeded.as_ref().and_then(|f| f.time)],
            );
            some += usize::from(by_hand[0].1 < strength && by_hand.iter().any(|p| p.1 > strength));
        }
        assert!(some > 0);
        assert_eq!(warned(&results).len(), 1);
    }
    Ok(())
}
