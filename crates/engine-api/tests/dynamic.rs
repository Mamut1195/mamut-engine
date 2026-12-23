//! In-house oracles: oscillator and beam-column equation, without external sources.
use engine_api::{canonical_json, CancelToken, Outcome, Status};
use engine_core::math;
use serde_json::{json, Value};
mod support;
use support::checked_run as run;

fn oscillator() -> Value {
    json!({"schema":"engine-input/1","units":"SI","options":{},
        "model":{"axes":"Z-up","nodes":[
            {"id":1,"dim":"D2","coordinates":[0.0,0.0,0.0],"dofs":["Ux","Uy"]},
            {"id":2,"dim":"D2","coordinates":[4.0,0.0,0.0],"dofs":["Ux","Uy"]}],
            "members":[{"id":1,"nodes":[1,2],"section":"s","law":"elastic","element":"truss2d.linear"}],
            "sections":[{"id":"s","properties":[{"name":"A","value":2.0}]}],
            "laws":[{"name":"elastic","parameters":[{"name":"E","value":200.0},{"name":"rho","value":0.0}]}],
            "supports":[{"id":"fixed","node":1,"restrained":["Ux","Uy"]},{"id":"guide","node":2,"restrained":["Uy"]}],
            "masses":[{"id":"m","node":2,"values":[{"dof":"Ux","value":5.0}]}]},
        "cases":[],"combinations":[],"analyses":[{"method":"modal","options":{
            "mode_count":1,"mass_kind":"lumped","directions":[[1.0,0.0,0.0]]}}]})
}
fn spectrum() -> Value {
    let mut v = oscillator();
    v["analyses"] = json!([{"method":"responseSpectrum","options":{
        "mode_count":1,"mass_kind":"lumped","modal_combination":"srss",
        "directional_combination":"srss","directional_factors":[1.0],
        "directions":[{"direction":[1.0,0.0,0.0],"spectra":[{
            "pairs":[[0.0,3.0],[10.0,3.0]],"units":"periodSecondsAccelerationMetersPerSecondSquared",
            "damping":0.05,"interpolation":"linear","extrapolation":"error"}]}]}}]);
    v
}
// Euler column E=200, I=3, L=4, ρ=0; only m=5 in tip Uy.
// Free axial displacement and rotation are massless: k=3EI/L³=28.125, λ=k/m=5.625.
fn massless_column(spectral: bool) -> Value {
    let mut v = column(1, 0.0);
    v["model"]["masses"] = json!([{"id":"m","node":2,"values":[{"dof":"Uy","value":5.0}]}]);
    v["cases"] = json!([]);
    v["analyses"] = if spectral {
        spectrum()["analyses"].clone()
    } else {
        oscillator()["analyses"].clone()
    };
    if spectral {
        v["analyses"][0]["options"]["directions"][0]["direction"] = json!([0.0, 1.0, 0.0]);
    } else {
        v["analyses"][0]["options"]["directions"] = json!([[0.0, 1.0, 0.0]]);
    }
    v
}

#[test]
fn guyan_nodal_mass_period_participation_and_spectrum_recovery() {
    for combination in [None, Some("srss"), Some("cqc")] {
        let spectral = combination.is_some();
        let mut v = massless_column(spectral);
        if let Some(combination) = combination {
            v["analyses"][0]["options"]["modal_combination"] = json!(combination);
        }
        let (outcome, document) = solve(&v);
        assert_eq!(outcome.status, Status::Ok, "{}", outcome.document);
        let mode = &document["modes"][0];
        close(&mode["eigenvalue"], 5.625);
        close(
            &mode["period"],
            std::f64::consts::TAU * math::sqrt(5.0 / 28.125),
        );
        close(&mode["participation"][0]["effective_mass"], 5.0);
        close(&mode["participation"][0]["mass_fraction"], 1.0);
        let shape = &mode["shape"][1]["displacements"];
        close(&shape[5], 0.375 * num(&shape[1]));
        if spectral {
            let nodes = &document["envelopes"][0]["nodes"];
            close(&nodes[1]["displacements"][1], 15.0 / 28.125);
            close(&nodes[1]["displacements"][5], 0.375 * 15.0 / 28.125);
            close(&document["envelopes"][0]["base_shear"], 15.0);
        }
    }
}

/// Column along Z with the same inertia both ways and two masses: its four modes are pairs.
fn symmetric_column(analysis: Value) -> Value {
    let node = |id: u32, z: f64| {
        json!({"id":id,"dim":"D3","coordinates":[0.0,0.0,z],
            "dofs":["Ux","Uy","Uz","Rx","Ry","Rz"]})
    };
    let mass = |node: u32, m: f64| {
        json!({"id":format!("m{node}"),"node":node,
            "values":[{"dof":"Ux","value":m},{"dof":"Uy","value":m}]})
    };
    let member = |id: u32| {
        json!({"id":id,"nodes":[id,id+1],"section":"s","law":"e",
            "element":"frame3d.euler_elastic","orientation":[1.0,0.0,0.0]})
    };
    json!({"schema":"engine-input/1","units":"SI","options":{"allow_experimental":true},
        "model":{"axes":"Z-up","nodes":[node(1,0.0),node(2,3.0),node(3,6.0)],
            "members":[member(1),member(2)],
            "sections":[{"id":"s","properties":[{"name":"A","value":0.16},{"name":"J","value":4e-3},
                {"name":"Iy","value":2e-3},{"name":"Iz","value":2e-3}]}],
            "laws":[{"name":"e","parameters":[{"name":"E","value":2.5e10},
                {"name":"G","value":1e10},{"name":"rho","value":0.0}]}],
            "supports":[{"id":"b","node":1,"restrained":["Ux","Uy","Uz","Rx","Ry","Rz"]}],
            "masses":[mass(2,2e4),mass(3,1e4)]},
        "cases":[],"combinations":[],"analyses":[analysis]})
}

#[test]
fn a_mode_brings_those_of_the_same_frequency() {
    let table = |damping: f64, a: f64| {
        json!({"pairs":[[0.0,a],[10.0,a]],"damping":damping,"interpolation":"linear",
            "units":"periodSecondsAccelerationMetersPerSecondSquared","extrapolation":"error"})
    };
    let modal = |count: usize| {
        json!({"method":"modal","options":{"mode_count":count,"mass_kind":"lumped",
            "directions":[[1.0,0.0,0.0],[0.0,1.0,0.0]]}})
    };
    // One table per mode; the added one takes the last.
    let spectrum = |count: usize| {
        let tables = [
            table(0.02, 3.0),
            table(0.02, 3.0),
            table(0.07, 5.0),
            table(0.07, 5.0),
        ];
        json!({"method":"responseSpectrum","options":{"mode_count":count,"mass_kind":"lumped",
            "modal_combination":"cqc","directional_combination":"srss","directional_factors":[1.0],
            "directions":[{"direction":[1.0,0.0,0.0],"spectra":tables[..count]}]}})
    };
    let history = |count: usize| {
        json!({"method":"timeHistory","options":{"mode_count":count,"mass_kind":"lumped",
            "damping":0.05,"time_step":0.02,
            "motions":[{"direction":[0.6,0.8,0.0],"accelerations":[0.0,2.0,-1.0,3.0,0.5]}],"history_nodes":[3]}})
    };
    let warned = |document: &Value| {
        let list = document["diagnostics"].as_array().unwrap();
        list.iter().any(|d| d["code"] == "API-W-MODES-ADDED")
    };
    for (short, whole) in [
        (modal(1), modal(2)),
        (modal(3), modal(4)),
        (spectrum(3), spectrum(4)),
        (history(1), history(2)),
        (history(3), history(4)),
    ] {
        let mut last = (0, 0);
        let input = symmetric_column(short.clone()).to_string();
        let outcome = engine_api::run(&input, &CancelToken::new(), |p| {
            assert!(p.completed >= last.0 && p.completed <= p.total, "{p:?}");
            last = (p.completed, p.total);
        });
        assert_eq!(last.0, last.1);
        assert_eq!(outcome.status, Status::Warning, "{}", outcome.document);
        let (_, added) = solve(&symmetric_column(short));
        let (outcome, asked) = solve(&symmetric_column(whole));
        assert_eq!(outcome.status, Status::Ok, "{}", outcome.document);
        assert!(warned(&added) && !warned(&asked));
        assert_eq!(
            added["modes"].as_array().map(Vec::len),
            asked["modes"].as_array().map(Vec::len)
        );
        // Each mode of a pair may point anywhere; what they give together may not.
        for field in ["envelopes", "cases"] {
            same(&added[field], &asked[field], field);
        }
        if let Some(modes) = added["modes"].as_array().filter(|m| !m.is_empty()) {
            let first = &modes[1]["participation"][0]["cumulative_effective_mass"];
            let expected = &asked["modes"][1]["participation"][0]["cumulative_effective_mass"];
            close(first, num(expected));
        }
    }
}

/// Equal numbers to 1e-9 of the greatest one, whatever the axes of the modes.
fn same(a: &Value, b: &Value, path: &str) {
    match (a, b) {
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len(), "{path}");
            x.iter().zip(y).for_each(|(x, y)| same(x, y, path));
        }
        (Value::Object(x), Value::Object(y)) => {
            // Where a flat diagram is greatest is a matter of rounding.
            let keys = x
                .iter()
                .filter(|(k, _)| !k.starts_with("at_") && *k != "concurrent");
            keys.for_each(|(k, v)| same(v, &y[k], &format!("{path}.{k}")));
        }
        (Value::Number(_), Value::Number(_)) => {
            let (x, y) = (num(a), num(b));
            assert!((x - y).abs() <= 1e-9 * x.abs().max(1.0), "{path}: {x} {y}");
        }
        _ => assert_eq!(a, b, "{path}"),
    }
}

#[test]
fn guyan_massless_mechanism_returns_unstable_with_node_and_dof() {
    let mut v = oscillator();
    v["model"]["supports"].as_array_mut().unwrap().pop();
    let (outcome, document) = solve(&v);
    assert_eq!(outcome.status, Status::Unstable);
    assert_eq!(document["diagnostics"][0]["code"], "ENG-E-0014");
    let cause = document["diagnostics"][0]["cause"].as_str().unwrap();
    assert!(cause.contains("Node 2, DOF Uy (global 3)."), "{cause}");
    assert_eq!(
        document["diagnostics"][0]["entities"],
        json!([{"kind":"node","id":2},{"kind":"dof","id":3}])
    );
    assert_eq!(document["modes"], json!([]));
}

fn two_oscillators(mut v: Value) -> Value {
    // Two independent members from the support, L=4 and L=1, EA=400,
    // masses 5: eigenvalues 20 and 80; participation 50% per mode.
    v["model"]["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":3,"dim":"D2","coordinates":[1.0,0.0,0.0],"dofs":["Ux","Uy"]}));
    v["model"]["members"].as_array_mut().unwrap().push(
        json!({"id":2,"nodes":[1,3],"section":"s","law":"elastic","element":"truss2d.linear"}),
    );
    v["model"]["supports"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"guide2","node":3,"restrained":["Uy"]}));
    v["model"]["masses"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"m2","node":3,"values":[{"dof":"Ux","value":5.0}]}));
    v["analyses"][0]["options"]["mode_count"] = json!(2);
    v
}
fn column(mesh: usize, ratio: f64) -> Value {
    let p = ratio * math::powi(std::f64::consts::PI, 2) * 600.0 / (4.0 * 16.0);
    let mut v = oscillator();
    v["model"]["nodes"] = json!((0..=mesh)
        .map(|i| json!({"id":i+1,"dim":"D2",
        "coordinates":[4.0*i as f64/mesh as f64,0.0,0.0],"dofs":["Ux","Uy","Rz"]}))
        .collect::<Vec<_>>());
    v["model"]["members"] = json!((0..mesh)
        .map(|i| json!({"id":i+1,"nodes":[i+1,i+2],"section":"s","law":"elastic"}))
        .collect::<Vec<_>>());
    v["model"]["sections"][0]["properties"] =
        json!([{"name":"A","value":2.0},{"name":"I","value":3.0}]);
    v["model"]["supports"] = json!([{"id":"base","node":1,"restrained":["Ux","Uy","Rz"]}]);
    v["model"]["masses"] = json!([]);
    v["cases"] = json!([
        {"name":"G","loads":[{"node":mesh+1,"values":[{"dof":"Ux","value":-p}]}]},
        {"name":"H","loads":[{"node":mesh+1,"values":[{"dof":"Uy","value":1.0}]}]}]);
    v["analyses"] = json!([{"method":"pDelta","options":{
        "gravity":{"case":"G","factor":1.0},"lateral":{"case":"H","factor":1.0},
        "tolerance":1e-10,"max_iterations":100,"displacement_scale":1.0,"rotation_scale":1.0}}]);
    v
}
fn solve(v: &Value) -> (Outcome, Value) {
    let o = run(&v.to_string(), &CancelToken::new(), |_| {});
    let d = serde_json::from_str(&o.document).unwrap();
    (o, d)
}
fn num(v: &Value) -> f64 {
    v.as_f64().unwrap()
}
fn close(v: &Value, expected: f64) {
    assert!(
        (num(v) - expected).abs() < 1e-9 * expected.abs().max(1.0),
        "{v} != {expected}"
    );
}
#[test]
fn single_dof_modal_frequency_period_mass_normalization_and_full_participation() {
    // EA/L=k=100; m u''+k u=0 → ω²=k/m=20, T=2π/ω.
    for kind in ["lumped", "consistent"] {
        let mut v = oscillator();
        v["analyses"][0]["options"]["mass_kind"] = json!(kind);
        let (o, d) = solve(&v);
        assert_eq!(o.exit_code(), 0, "{}", o.document);
        let m = &d["modes"][0];
        let omega = math::sqrt(20.0_f64);
        close(&m["eigenvalue"], 20.0);
        close(&m["angular_frequency"], omega);
        close(&m["period"], std::f64::consts::TAU / omega);
        close(&m["frequency_hz"], omega / std::f64::consts::TAU);
        close(
            &m["shape"][1]["displacements"][0],
            1.0 / math::sqrt(5.0_f64),
        );
        close(&m["participation"][0]["effective_mass"], 5.0);
        close(&m["participation"][0]["mass_fraction"], 1.0);
        close(&m["participation"][0]["cumulative_mass_fraction"], 1.0);
        assert_eq!(m["normalization"], "mass");
        close(&m["shape"][0]["displacements"][0], 0.0);
    }
}
#[test]
fn constant_spectrum_single_dof_displacement_and_base_shear() {
    // Γ=√m, φ=1/√m → u=Sa/ω²=3/20, V=m Sa=15.
    for method in ["srss", "cqc"] {
        let mut v = spectrum();
        v["analyses"][0]["options"]["modal_combination"] = json!(method);
        let (o, d) = solve(&v);
        assert_eq!(o.exit_code(), 0, "{}", o.document);
        close(
            &d["envelopes"][1]["nodes"][1]["displacements"][0],
            3.0 / 20.0,
        );
        close(&d["envelopes"][1]["base_shear"], 15.0);
        close(
            &d["modes"][0]["spectrum_responses"][0]["spectral_acceleration"],
            3.0,
        );
        close(
            &d["modes"][0]["spectrum_responses"][0]["nodes"][0]["reactions"][0],
            -15.0,
        );
    }
}
#[test]
fn pdelta_cantilever_mesh_convergence_and_euler_amplification() {
    // EI y''''+P y''=0, y(0)=y'(0)=0, y''(L)=0,
    // EI y'''(L)+P y'(L)=−H → A=3(tan α−α)/α³, α=L√(P/EI).
    // First pole α=π/2 → Pcr=π²EI/(4L²).
    let ratio = 0.2_f64;
    let alpha = std::f64::consts::FRAC_PI_2 * math::sqrt(ratio);
    let exact = 3.0 * (math::tan(alpha) - alpha) / math::powi(alpha, 3);
    let mut errors = Vec::new();
    for mesh in [4, 8] {
        let (o, d) = solve(&column(mesh, ratio));
        assert_eq!(o.exit_code(), 0, "{}", o.document);
        let amp = num(&d["cases"][0]["nodes"][mesh]["displacements"][1]) / (64.0 / (3.0 * 600.0));
        errors.push((amp - exact).abs() / exact);
        // First-pole approximation differs by <0.4%; a mesh of 8 separately limits
        // discretization error to 1e−5 against the exact solution.
        assert!((amp - 1.0 / (1.0 - ratio)).abs() / (1.0 / (1.0 - ratio)) < 0.004);
        assert_eq!(d["cases"][0]["members"], json!([]));
        assert_eq!(d["convergence"]["status"], "ok");
        close(&d["cases"][0]["nodes"][0]["reactions"][1], -1.0);
        let steps = d["convergence"]["iterations"].as_array().unwrap();
        assert!(steps.len() > 1);
        let last = steps.last().unwrap();
        assert!(num(&last["residual_convergence_ratio"]) <= 1.0);
        assert!(num(&last["relative_displacement_change"]) <= 1e-10);
    }
    assert!(errors[1] < errors[0], "{errors:?}");
    assert!(errors[1] < 1e-5, "{errors:?}");
}
#[test]
fn pdelta_nonconvergence_and_instability_return_four_with_iteration_report() {
    let mut v = column(8, 0.2);
    v["analyses"][0]["options"]["max_iterations"] = json!(1);
    let (o, d) = solve(&v);
    assert_eq!(o.status, Status::NotConverged);
    assert_eq!(o.exit_code(), 4);
    assert_eq!(d["convergence"]["iterations"].as_array().unwrap().len(), 1);
    assert_eq!(d["cases"], json!([]));
    let (o, d) = solve(&column(8, 1.2));
    assert_eq!(o.status, Status::Unstable, "{}", o.document);
    assert_eq!(o.exit_code(), 4);
    assert_eq!(d["convergence"]["iterations"], json!([]));
    assert_eq!(d["modes"], json!([]));
}
#[test]
fn inertia_two_by_two_followup_is_visible_even_on_failure() {
    let mut observed = false;
    for ratio in [1.2, 2.0, 5.0, 10.0, 20.0, 50.0] {
        let (o, d) = solve(&column(2, ratio));
        if d["convergence"]["inertia_uses_2x2"] == true {
            observed = true;
            assert_eq!(o.exit_code(), 4);
            assert!(d["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["code"] == "API-W-PDELTA-INERTIA"));
        }
    }
    assert!(
        observed,
        "The fixture must activate 2×2 blocks; does not validate copysign from #78"
    );
}
#[test]
fn masses_from_nodal_case_respect_factor_gravity_and_reject_suction() {
    let mut v = oscillator();
    v["model"]["masses"] = json!([]);
    v["cases"] =
        json!([{"name":"weight","loads":[{"node":2,"values":[{"dof":"Ux","value":20.0}]}]}]);
    v["analyses"][0]["options"]["mass_source"] = json!({"method":"masses_from_case","case":"weight","factor":0.5,"direction":[1.0,0.0,0.0],"gravity":2.0});
    let (o, d) = solve(&v);
    assert_eq!(o.exit_code(), 1, "{}", o.document);
    close(&d["modes"][0]["eigenvalue"], 20.0);
    assert_eq!(d["diagnostics"][0]["code"], "API-W-MASS-PROJECTION");
    v["cases"][0]["loads"][0]["values"][0]["value"] = json!(-20.0);
    let (o, d) = solve(&v);
    assert_eq!(o.exit_code(), 2, "{}", o.document);
    assert!(d["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["code"] == "ENG-E-0010"));
    assert!(d["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["code"] == "API-W-MASS-PROJECTION"));
    assert_eq!(d["modes"], json!([]));
}
#[test]
fn masses_from_system_case_include_member_equivalent_forces() {
    let mut v = oscillator();
    for n in v["model"]["nodes"].as_array_mut().unwrap() {
        n["dofs"] = json!(["Ux", "Uy", "Rz"]);
    }
    v["model"]["members"][0]["element"] = json!("frame2d.euler_elastic");
    v["model"]["sections"][0]["properties"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"I","value":3.0}));
    v["model"]["supports"][0]["restrained"] = json!(["Ux", "Uy", "Rz"]);
    v["model"]["supports"][1]["restrained"] = json!(["Uy", "Rz"]);
    v["model"]["masses"] = json!([]);
    v["cases"] = json!([{"name":"weight","loads":[],"member_loads":[{"member":1,"force_per_length":[5.0,0.0,0.0],"moment_per_length":[0.0,0.0,0.0]}]}]);
    v["analyses"][0]["options"]["mass_source"] = json!({"method":"system_case","case":"weight","factor":1.0,"direction":[1.0,0.0,0.0],"gravity":2.0});
    let (o, d) = solve(&v);
    assert_eq!(o.exit_code(), 1, "{}", o.document);
    // q L/2=10 per node, m=10/g=5; the support contributes to the global denominator.
    close(&d["modes"][0]["eigenvalue"], 20.0);
    close(&d["modes"][0]["participation"][0]["mass_fraction"], 0.5);
    v["analyses"][0]["options"]["mass_source"]["method"] = json!("masses_from_case");
    assert_eq!(solve(&v).0.exit_code(), 4); // Empty nodal case → M_ff=0.
}
#[test]
fn two_modes_and_directional_factors_preserve_analytical_responses() {
    let (o, d) = solve(&two_oscillators(oscillator()));
    assert_eq!(o.exit_code(), 0, "{}", o.document);
    for (n, eigenvalue) in [20.0, 80.0].iter().enumerate() {
        close(&d["modes"][n]["eigenvalue"], *eigenvalue);
        close(&d["modes"][n]["participation"][0]["mass_fraction"], 0.5);
    }
    close(
        &d["modes"][1]["participation"][0]["cumulative_mass_fraction"],
        1.0,
    );
    let mut v = two_oscillators(spectrum());
    let direction = v["analyses"][0]["options"]["directions"][0].clone();
    v["analyses"][0]["options"]["directions"]
        .as_array_mut()
        .unwrap()
        .push(direction);
    v["analyses"][0]["options"]["directional_combination"] = json!("weightedSum");
    v["analyses"][0]["options"]["directional_factors"] = json!([1.0, 2.0]);
    let (o, d) = solve(&v);
    assert_eq!(o.exit_code(), 0, "{}", o.document);
    close(
        &d["envelopes"][2]["nodes"][1]["displacements"][0],
        3.0 * 3.0 / 20.0,
    );
    close(
        &d["envelopes"][2]["nodes"][2]["displacements"][0],
        3.0 * 3.0 / 80.0,
    );
}

#[test]
fn mass_projection_off_axis_warns_and_ambiguous_sources_are_invalid() {
    let mut v = oscillator();
    v["cases"] = json!([{"name":"G","loads":[{"node":2,"values":[{"dof":"Ux","value":20.0}]}]}]);
    v["analyses"][0]["options"]["mass_source"] = json!({"method":"masses_from_case","case":"G","factor":0.5,"direction":[1.0,1.0,0.0],"gravity":2.0});
    assert_eq!(solve(&v).0.exit_code(), 2); // No mixing with declared masses.
    v["model"]["masses"] = json!([]);
    let (o, d) = solve(&v);
    assert_eq!(o.exit_code(), 1, "{}", o.document);
    close(
        &d["modes"][0]["eigenvalue"],
        100.0 / (5.0 / math::sqrt(2.0_f64)),
    );
    assert!(d["diagnostics"][0]["cause"]
        .as_str()
        .unwrap()
        .contains("rounding"));
    v["analyses"][0]["options"]["mass_source"] = Value::Null;
    assert_eq!(solve(&v).0.exit_code(), 2);
}

#[test]
fn dynamic_determinism_canonical_bytes_and_input_sha() {
    for v in [oscillator(), spectrum(), column(4, 0.2)] {
        let (a, d) = solve(&v);
        let (b, _) = solve(&v);
        assert_eq!(a, b);
        assert_eq!(a.document, canonical_json(&a.document).unwrap());
        assert_eq!(
            d["input_sha256"],
            mamut_canon::fingerprint_value(&v).unwrap().value
        );
        let pretty = serde_json::to_string_pretty(&v).unwrap();
        assert_eq!(a, run(&pretty, &CancelToken::new(), |_| {}));
    }
}
#[test]
fn cancellation_at_every_dynamic_boundary_discards_all_responses() {
    let mut multi = spectrum();
    let direction = multi["analyses"][0]["options"]["directions"][0].clone();
    multi["analyses"][0]["options"]["directions"]
        .as_array_mut()
        .unwrap()
        .push(direction);
    multi["analyses"][0]["options"]["directional_factors"] = json!([1.0, 2.0]);
    for v in [
        oscillator(),
        spectrum(),
        two_oscillators(oscillator()),
        two_oscillators(spectrum()),
        multi,
        massless_column(false),
        massless_column(true),
        column(4, 0.2),
    ] {
        let mut stages = Vec::new();
        let done = run(&v.to_string(), &CancelToken::new(), |p| stages.push(p));
        assert_eq!(done.exit_code(), 0, "{}", done.document);
        assert!(stages.windows(2).all(|p| p[0].completed < p[1].completed));
        assert!(stages.iter().all(|p| p.completed <= p.total));
        for boundary in 0..=stages.len() {
            let c = CancelToken::new();
            if boundary == 0 {
                c.cancel();
            }
            let mut n = 0;
            let o = run(&v.to_string(), &c, |_| {
                n += 1;
                if n == boundary {
                    c.cancel();
                }
            });
            assert_eq!(o.exit_code(), 5, "{boundary}: {}", o.document);
            assert_eq!(n, boundary);
            let d: Value = serde_json::from_str(&o.document).unwrap();
            for k in [
                "nodes",
                "members",
                "cases",
                "combinations",
                "modes",
                "envelopes",
            ] {
                assert_eq!(d[k], json!([]));
            }
            assert!(d["convergence"].is_null());
        }
    }
}
#[test]
fn invalid_dynamic_options_masses_spectra_and_cases() {
    for (mut v, pointer, replacement) in [
        (oscillator(), "/analyses/0/options/mode_count", json!(0)),
        (oscillator(), "/analyses/0/options/mode_count", json!(2)),
        (
            oscillator(),
            "/analyses/0/options/mass_kind",
            json!("unknown"),
        ),
        (
            oscillator(),
            "/analyses/0/options/directions",
            json!([[0.0, 0.0, 0.0]]),
        ),
        (oscillator(), "/model/masses/0/values/0/value", json!(-1.0)),
        (
            spectrum(),
            "/analyses/0/options/directions/0/spectra/0/pairs",
            json!([[1.0, 1.0], [0.0, 1.0]]),
        ),
        (
            spectrum(),
            "/analyses/0/options/directions/0/spectra/0/damping",
            json!(1.0),
        ),
        (
            spectrum(),
            "/analyses/0/options/directions/0/spectra/0/units",
            json!("g"),
        ),
        (
            spectrum(),
            "/analyses/0/options/directions/0/spectra/0/pairs",
            json!([[8.0, 1.0], [10.0, 1.0]]),
        ),
        (
            spectrum(),
            "/analyses/0/options/directional_factors",
            json!([-1.0]),
        ),
        (
            column(2, 0.2),
            "/analyses/0/options/gravity/case",
            json!("missing"),
        ),
        (column(2, 0.2), "/analyses/0/options/tolerance", json!(0.0)),
        (
            column(2, 0.2),
            "/analyses/0/options/max_iterations",
            json!(16385),
        ),
    ] {
        *v.pointer_mut(pointer).unwrap() = replacement;
        let (o, d) = solve(&v);
        assert_eq!(o.exit_code(), 2, "{pointer}: {}", o.document);
        assert_eq!(d["modes"], json!([]));
        assert_eq!(d["cases"], json!([]));
    }
    let mut v = oscillator();
    v["model"]["masses"] = json!([]);
    assert_eq!(solve(&v).0.exit_code(), 4);
    for code in ["API-W-MASS-PROJECTION", "API-W-PDELTA-INERTIA"] {
        assert!(!engine_api::explain(code).unwrap().is_empty());
    }
}
