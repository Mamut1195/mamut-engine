//! Drains, lifts, goals and secondary compression of `consolidation1d` as a document.
use engine_api::{run, CancelToken, Status};
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../fixtures/input/valid/vertical-drains.json");

fn solve(change: impl FnOnce(&mut Value)) -> (Status, Value) {
    let mut document: Value = serde_json::from_str(FIXTURE).unwrap();
    change(&mut document["analyses"][0]["options"]);
    let out = run(&document.to_string(), &CancelToken::new(), |_| {});
    (out.status, serde_json::from_str(&out.document).unwrap())
}

#[test]
fn a_staged_embankment_with_a_surcharge() {
    let (status, found) = solve(|_| {});
    assert_eq!(status, Status::Ok, "{found}");
    let ground = &found["geotechnical"];
    let last = &ground["states"][4];
    let at = |v: &Value| v.as_f64().unwrap();
    // Twenty years later all of the stress is effective: mv·Δσ, layer by layer, with the 80 kPa
    // that stay. Under the crest, before any depth, it is all of them.
    let (depths, stress) = (&ground["depths_m"], &last["lift_stress_kpa"]);
    assert!((at(&stress[0]) - 80.0).abs() < 1e-12);
    let settled: f64 = (0..24)
        .map(|i| {
            let mv = if i < 6 { 0.0004 } else { 0.0009 };
            mv * (at(&depths[i + 1]) - at(&depths[i])) * (at(&stress[i]) + at(&stress[i + 1])) / 2.0
        })
        .sum();
    assert!((at(&last["settlement_m"]) - settled).abs() < 1e-9 * settled);
    // 3 m at 0.002 and 9 m at 0.006 for each tenfold time.
    let (day, end) = (86400.0, at(&ground["primary_end_s"]));
    let decades = engine_core::math::log10((7300.0 - 60.0) * day / (end - 60.0 * day));
    assert!((at(&last["secondary_m"]) - 0.06 * decades).abs() < 1e-12);
    let goals = ground["goals"].as_array().unwrap();
    assert!(goals.len() == 3 && at(&goals[0]) < end);
    assert_eq!(ground["states"][0]["secondary_m"], 0.0);
}

#[test]
fn what_is_missing_or_left_over_is_said() {
    type Change = fn(&mut Value);
    let cases: [(Change, &str); 6] = [
        (
            |o| {
                o["layers"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("kh_m_s")
                    .map_or((), |_| ())
            },
            "`kh_m_s`",
        ),
        (
            |o| {
                o.as_object_mut()
                    .unwrap()
                    .remove("secondary")
                    .map_or((), |_| ())
            },
            "`secondary_ratio` of a layer",
        ),
        (
            |o| o["drains"]["influence_m"] = json!(1.5),
            "`influence_m` alone",
        ),
        (|o| o["drains"]["diameter_m"] = json!(0.05), "`band_m`"),
        (
            |o| o["goals"][0]["settlement_m"] = json!(0.1),
            "Each of `goals`",
        ),
        (
            |o| o["lifts"][0]["placed_s"] = json!([0, 1e12]),
            "end the history later",
        ),
    ];
    for (change, says) in cases {
        let (status, found) = solve(change);
        assert_eq!(status, Status::Invalid);
        let text = found["diagnostics"].to_string();
        assert!(text.contains(says), "{says}: {text}");
    }
}
