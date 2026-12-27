//! `recordSpectrum`: spectra of records against accounts by hand; see
//! `provenance/ENG-ANL-015.md`, section 10.
use engine_api::{CancelToken, RecordSpectrum, Status, Structure, UnitSystem};
use engine_core::math;
use serde_json::{json, Value};
use std::f64::consts::{PI, TAU};

mod support;

fn solve(options: Value) -> (Status, Value) {
    let mut s = Structure::space();
    s.allow_experimental();
    let document = s.document(json!({"method": "recordSpectrum", "options": options}));
    let output = support::checked_run(&document.to_string(), &CancelToken::new(), |_| {});
    let found: Value = serde_json::from_str(&output.document).unwrap();
    (output.status, found)
}

#[track_caller]
fn near(actual: &Value, expected: f64, tolerance: f64) {
    let actual = actual.as_f64().unwrap();
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs(),
        "{actual} is not {expected}"
    );
}

#[test]
fn a_sudden_acceleration_that_stays_doubles_its_static_response() {
    // Under a constant a, u = a/ω²(1 − cos ωt): twice the static displacement without damping,
    // and 1 + exp(−πζ/√(1−ζ²)) with it.
    let (step, acceleration) = (0.01, 1.5);
    let damping = [0.0, 0.05];
    let options = json!({"records": [
            {"id": "step", "time_step": step, "accelerations": vec![acceleration; 401]},
            {"id": "double", "time_step": step, "accelerations": vec![acceleration; 401],
                "factor": -2.0}],
        "damping": damping, "periods": [0.0, 0.5, 1.0]});
    let (status, found) = solve(options);
    assert_eq!(status, Status::Ok);
    let spectra = found["record_spectra"].as_array().unwrap();
    assert_eq!(spectra.len(), 4);
    for (k, found) in spectra.iter().enumerate() {
        let (scale, damping) = ([1.0, 2.0][k / 2], damping[k % 2]);
        assert_eq!(found["record"], ["step", "double"][k / 2]);
        assert_eq!(found["damping"], damping);
        let points = found["points"].as_array().unwrap();
        // A rigid body goes with the ground.
        near(&points[0]["acceleration"], scale * acceleration, 1e-12);
        assert_eq!(points[0]["displacement"], 0.0);
        for (point, period) in points[1..].iter().zip([0.5, 1.0]) {
            let omega = TAU / period;
            let over = math::exp(-PI * damping / math::sqrt(1.0 - damping * damping));
            let pseudo = scale * acceleration * (1.0 + over);
            near(&point["period"], period, 1e-15);
            near(&point["pseudo_acceleration"], pseudo, 1e-5);
            near(&point["displacement"], pseudo / (omega * omega), 1e-5);
        }
        if damping == 0.0 {
            near(&points[2]["velocity"], scale * acceleration / TAU, 1e-5);
            near(&points[2]["acceleration"], 2.0 * scale * acceleration, 1e-5);
        }
    }
}

#[test]
fn spectra_follow_the_units() {
    let options = json!({"records": [{"id": "a", "time_step": 0.02,
            "accelerations": [0.0, 1.0, -2.0, 0.5, 0.0]}],
        "damping": [0.05], "periods": [0.3]});
    let method = json!({"method": "recordSpectrum", "options": options});
    let [a, b] = [UnitSystem::Si, UnitSystem::NewtonMillimeter].map(|units| {
        let mut s = Structure::space().with_units(units);
        s.allow_experimental();
        let found: Vec<RecordSpectrum> = s.run(method.clone()).unwrap().record_spectra;
        found[0].points[0]
    });
    assert_eq!(a.period, b.period);
    for (a, b) in [
        (a.displacement, b.displacement),
        (a.velocity, b.velocity),
        (a.acceleration, b.acceleration),
        (a.pseudo_acceleration, b.pseudo_acceleration),
    ] {
        assert!((b / a - 1e3).abs() < 1e-9, "{a} {b}");
    }
}

#[test]
fn mistakes_say_what_to_change() {
    let good = json!({"records": [{"id": "a", "time_step": 0.02, "accelerations": [0.0, 1.0]}],
        "damping": [0.05], "periods": [0.3]});
    for (pointer, value, text) in [
        ("/damping", json!([1.0]), "less than 1"),
        ("/periods", json!([-0.1]), "negative"),
        ("/periods", json!([]), "periods"),
        ("/periods", json!([1e-12]), "too much work"),
        ("/records/0/accelerations", json!([1.0]), "two"),
        ("/records/0/time_step", json!(0.0), "record a"),
    ] {
        let mut options = good.clone();
        *options.pointer_mut(pointer).unwrap() = value;
        let (status, found) = solve(options);
        assert_eq!(status, Status::Invalid, "{pointer}");
        let cause = found["diagnostics"][0]["cause"].as_str().unwrap();
        assert!(cause.contains(text), "{cause}");
    }
}
