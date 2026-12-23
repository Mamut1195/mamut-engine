//! `concrete_design.trusses` against equilibrium by hand; see `provenance/ENG-SEC-009.md`.
use engine_api::{
    ConcreteTruss, Results, Spectrum, SpectrumCombination, SpectrumOptions, Strip, Structure,
};
use engine_core::units::UnitSystem;
use engine_core::Dof;
use serde_json::{json, Value};

const ALL: [Dof; 6] = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];
/// Half of the distance between the edge ties, m.
const ARM: f64 = 1.8;

#[track_caller]
fn near(actual: f64, expected: f64) {
    let error = (actual - expected).abs();
    assert!(error <= 1e-7 * expected.abs(), "{actual} is not {expected}");
}

fn node(i: u32, k: u32) -> u32 {
    1 + i + 5 * k
}

/// Wall of 4 m along X and 3 m high, in shells, with floors at 1.5 and 3 m. `push` acts at a
/// corner of each floor and `gravity` off the center of the lower one.
fn wall(units: UnitSystem) -> Structure {
    let kilo = if units == UnitSystem::Si { 1e3 } else { 1.0 };
    let mut s = Structure::space().with_units(units);
    s.material("c", &[("E", 25e6 * kilo), ("G", 1e7 * kilo)]);
    for k in 0..=4 {
        for i in 0..=4 {
            s.node(node(i, k), [f64::from(i), 0.0, 0.75 * f64::from(k)]);
        }
    }
    let mut shells = Vec::new();
    for k in 0..4 {
        for i in 0..4 {
            let id = 101 + i + 4 * k;
            let corners = [
                node(i, k),
                node(i + 1, k),
                node(i + 1, k + 1),
                node(i, k + 1),
            ];
            s.shell(id, corners, 0.2, "c", None);
            shells.push(id);
        }
    }
    for i in 0..=4 {
        s.support(node(i, 0), &ALL);
    }
    let force = |x: f64, z: f64| [x * kilo, 0.0, z * kilo, 0.0, 0.0, 0.0];
    s.node_load("push", node(0, 4), force(400.0, 0.0));
    s.node_load("push", node(0, 2), force(200.0, 0.0));
    s.node_load("gravity", node(3, 2), force(0.0, -120.0));
    s.node_load("gravity", node(2, 4), force(0.0, -80.0));
    s.combination("both", &[("push", 1.0), ("gravity", 0.9)]);
    s.combination("back", &[("push", -1.0), ("gravity", 0.9)]);
    let strip = |orientation, shells: &[u32], top| Strip {
        shells: shells.to_vec(),
        from: [2.0, 0.0, 0.0],
        to: [2.0, 0.0, top],
        orientation,
        ..Strip::default()
    };
    s.strip("wall", &strip(None, &shells, 3.0));
    // Local z along Y, so local y is Y × Z = X.
    s.strip("turned", &strip(Some([0.0, 1.0, 0.0]), &shells, 3.0));
    s.strip("lower", &strip(None, &shells[..8], 1.5));
    s.allow_experimental();
    s
}

/// Panels of 1.5 m with edges, a floor, and a strut in each sense; `tie` is the strength of
/// the edges in tension, and nothing else governs.
fn truss(id: &str, strip: &str, across: &str, panels: usize, tie: f64) -> Value {
    let mut nodes = vec![];
    let mut bars = vec![];
    let name = |side: &str, k: usize| format!("{side}{k}");
    for k in 0..=panels {
        for (side, z) in [("l", -ARM), ("r", ARM)] {
            nodes.push(json!({"id": name(side, k), "at": [1.5 * k as f64, z]}));
        }
    }
    let mut add = |id: String, a: String, b: String, compression: f64, tension: f64| {
        bars.push(json!({"id": id, "nodes": [a, b],
            "compression": compression, "tension": tension}));
    };
    for k in 0..panels {
        let up = k + 1;
        for side in ["l", "r"] {
            add(
                format!("edge-{side}{k}"),
                name(side, k),
                name(side, up),
                1e8,
                tie,
            );
        }
        add(format!("floor{up}"), name("l", up), name("r", up), 1e8, 1e8);
        add(format!("strut-l{k}"), name("r", k), name("l", up), 1e8, 0.0);
        add(format!("strut-r{k}"), name("l", k), name("r", up), 1e8, 0.0);
    }
    let loads: Vec<_> = (1..=panels)
        .map(|k| json!({"nodes": [name("l", k), name("r", k)]}))
        .collect();
    json!({"id": id, "strips": [strip], "across": across, "nodes": nodes, "bars": bars,
        "supports": ["l0", "r0"], "loads": loads, "strength": ["both"]})
}

fn found(s: &mut Structure, trusses: &[Value]) -> Results {
    s.concrete_design(json!({"trusses": trusses}));
    s.static_linear().unwrap()
}

fn bar(truss: &ConcreteTruss, id: &str) -> f64 {
    truss.bars.iter().find(|b| b.id == id).unwrap().force
}

/// The tie of the lower panel, by moments about the foot of its strut: the push at 3 and
/// 1.5 m, less the gravity, that of the lower floor 1 m beyond the center.
fn lower_tie(push: f64) -> f64 {
    let [upper, lower] = [0.9 * 80e3, 0.9 * 120e3];
    let sense = push.signum();
    let overturning = push.abs() * (400e3 * 3.0 + 200e3 * 1.5);
    (overturning - upper * ARM - lower * (ARM - sense)) / (2.0 * ARM)
}

#[test]
fn a_low_wall_takes_the_loads_of_each_floor() {
    let mut s = wall(UnitSystem::Si);
    let results = found(&mut s, &[truss("t", "wall", "z", 2, 500e3)]);
    let t = &results.concrete_trusses[0];
    assert_eq!([&t.truss, &t.strip, &t.from], ["t", "wall", "both"]);
    let tie = lower_tie(1.0);
    near(t.utilization, tie / 500e3);
    near(bar(t, "edge-l0"), tie);
    // Upper panel: only the upper floor.
    near(bar(t, "edge-l1"), (400e3 * 1.5 - 72e3 * ARM) / (2.0 * ARM));
    // The shear of each panel goes down its strut, whose slope is 3.6 to 1.5.
    let slope = 3.9 / 3.6;
    near(bar(t, "strut-l1"), -400e3 * slope);
    near(bar(t, "strut-l0"), -600e3 * slope);
    // Everything about the start of the strip, with the signs of its stations.
    let start = &results
        .combination("both")
        .unwrap()
        .strip("wall")
        .unwrap()
        .stations[0];
    for (a, b) in t.force.iter().zip([0, 2, 4].map(|i| start.forces[i])) {
        near(*a, b);
    }
    near(t.force[0], -180e3);
}

#[test]
fn the_worst_case_and_the_local_axis_do_not_matter_to_the_truss() {
    let mut s = wall(UnitSystem::Si);
    let mut first = truss("z", "wall", "z", 2, 500e3);
    first["strength"] = json!(["gravity", "both", "back"]);
    let mut second = first.clone();
    second["id"] = json!("y");
    second["strips"] = json!(["turned"]);
    second["across"] = json!("y");
    let results = found(&mut s, &[first, second]);
    let [z, y] = &results.concrete_trusses[..] else {
        panic!("one record per truss")
    };
    // Gravity helps less when it is nearer to the compressed foot.
    assert!(lower_tie(1.0) > lower_tie(-1.0));
    near(z.utilization, lower_tie(1.0) / 500e3);
    assert_eq!([&z.from, &y.from], ["both", "both"]);
    near(y.utilization, z.utilization);
    near(bar(z, "edge-l0"), lower_tie(1.0));
    near(bar(y, "edge-l0"), lower_tie(1.0));
    near(y.force[1], z.force[1]);
    // Mz = −∫ N y and My = ∫ N z.
    near(y.force[2], -z.force[2]);
    // The push back pulls the other edge.
    let mut back = truss("t", "wall", "z", 2, 500e3);
    back["strength"] = json!(["back"]);
    let results = found(&mut s, &[back]);
    near(
        bar(&results.concrete_trusses[0], "edge-r0"),
        lower_tie(-1.0),
    );
}

#[test]
fn a_story_alone_carries_what_comes_from_above() {
    let mut s = wall(UnitSystem::Si);
    let results = found(&mut s, &[truss("t", "lower", "z", 1, 500e3)]);
    let t = &results.concrete_trusses[0];
    near(bar(t, "edge-l0"), lower_tie(1.0));
    near(t.utilization, lower_tie(1.0) / 500e3);
}

#[test]
fn units_of_the_structure_reach_the_results() {
    let mut s = wall(UnitSystem::KilonewtonMeter);
    let results = found(&mut s, &[truss("t", "wall", "z", 2, 500e3)]);
    let t = &results.concrete_trusses[0];
    near(t.utilization, lower_tie(1.0) / 500e3);
    near(bar(t, "edge-l0"), lower_tie(1.0) / 1e3);
    near(t.force[1], 600.0);
}

/// Loads far from the gates of a truss keep their moment.
#[test]
fn a_gate_away_from_the_load_keeps_the_moment_at_the_start() {
    let mut s = wall(UnitSystem::Si);
    // One panel of 1.5 m takes the loads of both floors.
    let results = found(&mut s, &[truss("t", "wall", "z", 1, 500e3)]);
    near(bar(&results.concrete_trusses[0], "edge-l0"), lower_tie(1.0));
}

#[test]
fn a_spectrum_joins_the_extremes_on_the_safe_side() {
    let mut s = wall(UnitSystem::Si);
    for (k, mass) in [(2, 10e3), (4, 20e3)] {
        s.mass(node(2, k), [mass, mass, 0.0, 0.0, 0.0, 0.0]);
    }
    let mut one = truss("t", "wall", "z", 1, 500e3);
    // The only gate is at the top: one panel of 3 m.
    for n in one["nodes"].as_array_mut().unwrap() {
        n["at"][0] = json!(2.0 * n["at"][0].as_f64().unwrap());
    }
    one["strength"] = json!(["D+E"]);
    s.concrete_design(json!({"trusses": [one]}));
    let options = SpectrumOptions {
        modes: 2,
        spectra: vec![Spectrum {
            direction: [1.0, 0.0, 0.0],
            points: vec![(0.0, 8.0), (4.0, 8.0)],
            damping: 0.05,
            residual_acceleration: 8.0,
            minimum_base_shear: 0.0,
            eccentricity: 0.0,
            torsion_amplification: None,
        }],
        combinations: vec![SpectrumCombination {
            id: "D+E".into(),
            static_loads: vec![("gravity".into(), 1.0)],
            spectrum_factor: 1.0,
        }],
        ..SpectrumOptions::default()
    };
    let results = s.response_spectrum(&options).unwrap();
    let t = &results.concrete_trusses[0];
    let c = results.seismic_combination("D+E").unwrap();
    let [most, least] = [&c.maximum, &c.minimum].map(|r| r.strip("wall").unwrap());
    let last = most.stations.len() - 1;
    // Largest shear with the least compression, and the moment at the top against both edges.
    let shear = [most, least].map(|r| r.stations[0].forces[2].abs());
    let top = [most, least].map(|r| r.stations[last].forces[4].abs());
    let axial = most.stations[0].forces[0].max(least.stations[0].forces[0]);
    let moment = shear[0].max(shear[1]) * 3.0 + top[0].max(top[1]);
    near(t.utilization, (moment / (2.0 * ARM) + axial / 2.0) / 500e3);
    // It covers the moment that the spectrum gives at the start.
    let base = [most, least].map(|r| r.stations[0].forces[4].abs());
    assert!(moment >= base[0].max(base[1]) * (1.0 - 1e-9));
    assert!(base[0] > 100e3);

    let mut two = truss("t", "wall", "z", 2, 500e3);
    two["strength"] = json!(["D+E"]);
    s.concrete_design(json!({"trusses": [two]}));
    let fault = s.response_spectrum(&options).unwrap_err().to_string();
    assert!(fault.contains("one entry in `loads`"), "{fault}");
}

#[test]
fn wrong_trusses_say_what_is_wrong() {
    let check = |code: &str, text: &str, change: &dyn Fn(&mut Value)| {
        let mut s = wall(UnitSystem::Si);
        let mut design = json!({"trusses": [truss("t", "wall", "z", 2, 500e3)]});
        change(&mut design["trusses"][0]);
        s.concrete_design(design);
        let fault = s.static_linear().unwrap_err();
        let message = format!("{fault:?}");
        assert!(
            message.contains(code) && message.contains(text),
            "{message}"
        );
    };
    check("ENG-E-0003", "strip x is missing", &|t| {
        t["strips"] = json!(["x"])
    });
    check("ENG-E-0003", "node x is missing", &|t| {
        t["supports"] = json!(["x"])
    });
    check("ENG-E-0003", "is called x", &|t| {
        t["strength"] = json!(["x"])
    });
    check("ENG-E-0002", "bar edge-l0", &|t| {
        let first = t["bars"][0].clone();
        t["bars"].as_array_mut().unwrap().push(first);
    });
    check("ENG-E-0010", "a support and a load", &|t| {
        t["loads"][0] = json!({"nodes": ["l0", "r0"]});
    });
    check("ENG-E-0010", "same distance", &|t| {
        t["loads"][0] = json!({"nodes": ["l1", "r2"]});
    });
    // The gravity of a floor off its center needs two nodes.
    check("ENG-E-0010", "two nodes apart", &|t| {
        t["loads"][0] = json!({"nodes": ["l1"]});
    });
    // Without the strut of its sense, nothing takes the shear.
    check("ENG-E-0007", "work in both senses", &|t| {
        let bars = t["bars"].as_array_mut().unwrap();
        bars.retain(|b| b["id"] != "strut-l0");
    });
}
