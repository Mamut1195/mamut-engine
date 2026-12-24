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

fn force(truss: &ConcreteTruss) -> [f64; 3] {
    truss.force.unwrap()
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
    assert_eq!([&t.truss, &t.from], ["t", "both"]);
    assert_eq!(t.strip.as_deref(), Some("wall"));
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
    for (a, b) in force(t).iter().zip([0, 2, 4].map(|i| start.forces[i])) {
        near(*a, b);
    }
    near(force(t)[0], -180e3);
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
    near(force(y)[1], force(z)[1]);
    // Mz = −∫ N y and My = ∫ N z.
    near(force(y)[2], -force(z)[2]);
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
    near(force(t)[1], 600.0);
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

/// A grid of two columns, with nodes of 0.4 m at 1.8 m from the axis.
fn drawn(edge: &[f64]) -> Value {
    json!({"id": "t", "strips": ["wall"], "across": "z", "strength": ["both"],
        "grid": {"planes": [1.5, 3.0], "columns": 2, "size": [0.4, 0.4], "edge": "edge", "floor": "floor"},
        "concrete": {"thickness": 0.2, "faces": [-2.0, 2.0], "strut_stress": 20e6, "node_stress": 20e6},
        "ties": [{"id": "edge", "stress": 400e6, "areas": edge},
            {"id": "floor", "stress": 400e6, "areas": [2e-3]}]})
}

#[test]
fn a_grid_takes_the_least_steel_that_resists() {
    let mut s = wall(UnitSystem::KilonewtonMeter);
    let needed = lower_tie(1.0) / 400e6;
    // In any order; the first one is just too small.
    let areas = [3.0 * needed, 0.999 * needed, 1.001 * needed];
    let results = found(&mut s, &[drawn(&areas)]);
    let t = &results.concrete_trusses[0];
    near(bar(t, "edge0.1"), lower_tie(1.0) / 1e3);
    near(t.utilization, 1.0 / 1.001);
    // The floor takes half of its load and all that comes from above.
    near(bar(t, "floor0.1"), 500.0);
    let chosen = t.chosen.as_ref().unwrap();
    assert!(chosen.enough);
    assert_eq!([chosen.ties[0].option, chosen.ties[1].option], [2, 0]);
    near(chosen.volume, 1.001 * needed * 6.0 + 2e-3 * 7.2);
    // The strut of the lower panel pushes on the foot with 600 kN along the wall.
    let foot = t.nodes.iter().find(|n| n.id == "node1.0").unwrap();
    near(foot.at.unwrap()[1], ARM);
    near(foot.utilization, 600e3 / (0.4 * 0.2 * 20e6));

    let results = found(&mut s, &[drawn(&[0.3 * needed, 0.5 * needed])]);
    let t = &results.concrete_trusses[0];
    let chosen = t.chosen.as_ref().unwrap();
    assert_eq!((chosen.enough, chosen.ties[0].option), (false, 1));
    near(t.utilization, 2.0);
}

/// Forces on the nodes by hand, with the tie at `arm` from the axis.
#[test]
fn a_grid_chooses_the_least_sides_that_hold_the_steel_and_the_push() {
    let mut s = wall(UnitSystem::KilonewtonMeter);
    let mut one = drawn(&[0.8e-3, 0.9e-3, 2e-3]);
    one["grid"].as_object_mut().unwrap().remove("size");
    one["grid"]["steel_ratio"] = json!(0.031);
    one["ties"][1]["areas"] = json!([1.3e-3]);
    one["concrete"]["node_stress"] = json!(19e6);
    let arm = |size: f64| (4.0 - size) / 2.0;
    let tie = |arm: f64| (1500e3 - 72e3 * arm - 108e3 * (arm - 1.0)) / (2.0 * arm);
    #[track_caller]
    fn sides(t: &ConcreteTruss, rows: [f64; 3], outer: f64) {
        for (row, along) in rows.into_iter().enumerate() {
            for column in 0..2 {
                let id = format!("node{column}.{row}");
                let node = t.nodes.iter().find(|n| n.id == id).unwrap();
                let size = node.size.unwrap();
                near(size[0], along);
                near(size[1], outer);
            }
        }
    }
    let results = found(&mut s, std::slice::from_ref(&one));
    let t = &results.concrete_trusses[0];
    let chosen = t.chosen.as_ref().unwrap();
    // The edge needs 0.9e-3 / (0.031 · 0.2) = 0.145 m and the floors 0.21 m. The foot takes
    // 600 kN on its side: 0.158 m.
    sides(t, [0.2, 0.25, 0.25], 0.15);
    assert_eq!((chosen.enough, chosen.ties[0].option), (true, 1));
    near(bar(t, "edge0.1"), tie(arm(0.15)) / 1e3);
    // With 7.3 MPa: 600 kN at the foot and where its strut starts, 400 kN at the top, and all
    // the compression of the edge, 537 kN with 0.4 m and 530 kN with 0.35 m, 0.363 m.
    one["concrete"]["node_stress"] = json!(7.3e6);
    let results = found(&mut s, std::slice::from_ref(&one));
    let t = &results.concrete_trusses[0];
    sides(t, [0.45, 0.45, 0.3], 0.4);
    let foot = t.nodes.iter().find(|n| n.id == "node1.0").unwrap();
    near(
        foot.utilization,
        (tie(arm(0.4)) + 180e3) / (0.4 * 0.2 * 7.3e6),
    );
    // No node that fits holds so little steel per area.
    one["grid"]["steel_ratio"] = json!(1e-3);
    let results = found(&mut s, std::slice::from_ref(&one));
    assert!(!results.concrete_trusses[0].chosen.as_ref().unwrap().enough);
}

/// Wall also pushed out of its plane with 10 kN at an upper corner.
fn pushed_out() -> Structure {
    let mut s = wall(UnitSystem::Si);
    s.node_load("push", node(4, 4), [0.0, 10e3, 0.0, 0.0, 0.0, 0.0]);
    s
}

#[test]
fn what_the_truss_leaves_out_goes_to_a_section_or_to_a_warning() {
    let mut s = pushed_out();
    let mut one = truss("t", "wall", "z", 2, 500e3);
    let results = found(&mut s, std::slice::from_ref(&one));
    let t = &results.concrete_trusses[0];
    let left = t.outside.as_ref().unwrap();
    near(left.shear, 10e3);
    near(left.moment, 30e3);
    near(left.torsion, 20e3);
    let warned = |r: &Results| r.to_json().contains("API-W-UNCHECKED-SHEAR");
    assert!(warned(&results));
    near(t.utilization, lower_tie(1.0) / 500e3);
    // In its plane alone there is nothing to warn about.
    assert!(!warned(&found(
        &mut wall(UnitSystem::Si),
        std::slice::from_ref(&one)
    )));

    one["section"] = json!("face");
    let bars = |y: f64| json!([[y, -1.0], [y, 1.0]]);
    let mut design = json!({"trusses": [one],
        "concretes": [{"id": "c", "curve": {"kind": "block", "stress": 20e6, "depth_ratio": 0.8}}],
        "steels": [{"id": "s", "curve": {"kind": "elastic_plastic", "modulus": 2e11, "yield_stress": 4e8}}],
        "sections": [{"id": "face", "concrete": "c", "centered": true,
            "shape": {"kind": "rectangle", "width": 4.0, "height": 0.2},
            "bars": [{"steel": "s", "area": 5e-4, "layout": {"kind": "points", "points": bars(-0.06)}},
                {"steel": "s", "area": 5e-4, "layout": {"kind": "points", "points": bars(0.06)}}],
            "strength": {"crushing": 0.003},
            "shear": {"plain": {"y": 40e3, "torsion": 100e3}}}]});
    s.concrete_design(design.clone());
    let results = s.static_linear().unwrap();
    assert!(!warned(&results));
    let strip = &results.concrete_strips[0];
    assert_eq!(
        (strip.truss.as_deref(), &*strip.section),
        (Some("t"), "face")
    );
    // Only the moment out of the plane: the truss has the axial force.
    let bending = strip.strength.as_ref().unwrap();
    near(bending.force[2].abs(), 30e3);
    assert_eq!(bending.force[..2], [0.0, 0.0]);
    // Both add up: 10 / 40 + 20 / 100.
    near(strip.plain.as_ref().unwrap().utilization, 0.45);
    assert_eq!(strip.unresisted.as_ref().unwrap().shear, [0.0, 0.0]);
    // The truss and the busiest check of the section share the bars, so their uses add up.
    let used = bending.utilization.max(0.45);
    let t = &results.concrete_trusses[0];
    near(t.outside.as_ref().unwrap().utilization.unwrap(), used);
    near(t.utilization, lower_tie(1.0) / 500e3 + used);

    // The ties take what the section leaves: 0.45 with much bending steel.
    for bars in design["sections"][0]["bars"].as_array_mut().unwrap() {
        bars["area"] = json!(5e-3);
    }
    let needed = lower_tie(1.0) / 400e6;
    let mut grid = drawn(&[1.1 * needed, needed / 0.549, needed / 0.551]);
    grid["section"] = json!("face");
    grid["ties"][1]["areas"] = json!([4e-3]);
    grid["concrete"]["strut_stress"] = json!(40e6);
    grid["concrete"]["node_stress"] = json!(40e6);
    design["trusses"] = json!([grid]);
    s.concrete_design(design.clone());
    let results = s.static_linear().unwrap();
    let t = &results.concrete_trusses[0];
    assert_eq!(t.chosen.as_ref().unwrap().ties[0].option, 1);
    near(t.utilization, 0.549 + 0.45);

    // With options, the least steel of both, as when each section is tried alone.
    design["trusses"][0]["ties"][0]["areas"] = json!([1.1, 1.5, 1.9, 2.5, 4.0].map(|k| k * needed));
    let areas = [4e-4, 6e-4, 9e-4, 2e-3];
    let mut solve = |set: &dyn Fn(&mut Value, usize)| {
        let mut design = design.clone();
        for (i, group) in design["sections"][0]["bars"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            set(group, i);
        }
        s.concrete_design(design);
        let results = s.static_linear().unwrap();
        let options = results.concrete_strips[0].chosen.clone();
        (results.concrete_trusses[0].clone(), options)
    };
    let mut least = (f64::INFINITY, [0; 2], 0);
    for i in 0..4 {
        for j in 0..4 {
            let (t, _) = solve(&|group, k| group["area"] = json!(areas[[i, j][k]]));
            let ties = t.chosen.unwrap();
            let all = 2.0 * (areas[i] + areas[j]) * 3.0 + ties.volume;
            if ties.enough && all < least.0 - 1e-12 {
                least = (all, [i, j], ties.ties[0].option);
            }
        }
    }
    let (t, options) = solve(&|group, _| {
        let group = group.as_object_mut().unwrap();
        let layout = group.remove("layout").unwrap();
        group.remove("area");
        let option = |area: &f64| json!({"area": area, "layout": layout});
        group.insert("options".into(), areas.iter().map(option).collect());
    });
    let options = options.unwrap();
    assert!(options.enough && t.utilization <= 1.0);
    let taken: f64 = options.bar_area;
    near(taken, 2.0 * (areas[least.1[0]] + areas[least.1[1]]));
    assert_eq!(t.chosen.unwrap().ties[0].option, least.2);
    // Neither the least section nor the least ties.
    assert!(least.1 != [0, 0] || least.2 > 0, "{least:?}");
}

/// Compression of 180 kN with a bow of 2 cm, and twice the length of the wall to buckle.
#[test]
fn slenderness_bends_the_section_out_of_the_plane() {
    let mut s = wall(UnitSystem::Si);
    let mut one = truss("t", "wall", "z", 2, 500e3);
    one["section"] = json!("face");
    let stiffness = 4.0 * 180e3 * 36.0 / (std::f64::consts::PI * std::f64::consts::PI);
    one["slenderness"] = json!({"stiffness": stiffness, "length_factor": 2, "bow": 0.02});
    let design = json!({"trusses": [one],
        "concretes": [{"id": "c", "curve": {"kind": "block", "stress": 20e6, "depth_ratio": 0.8}}],
        "steels": [{"id": "s", "curve": {"kind": "elastic_plastic", "modulus": 2e11, "yield_stress": 4e8}}],
        "sections": [{"id": "face", "concrete": "c", "centered": true,
            "shape": {"kind": "rectangle", "width": 4.0, "height": 0.2},
            "bars": [{"steel": "s", "area": 5e-4, "layout": {"kind": "points",
                "points": [[-0.06, -1.0], [-0.06, 1.0], [0.06, -1.0], [0.06, 1.0]]}}],
            "strength": {"crushing": 0.003}}]});
    s.concrete_design(design.clone());
    let results = s.static_linear().unwrap();
    let t = &results.concrete_trusses[0];
    let outside = t.outside.as_ref().unwrap();
    // The load is a quarter of that of buckling.
    near(outside.moment, 180e3 * 0.02 / (1.0 - 0.25));
    let strength = results.concrete_strips[0].strength.as_ref().unwrap();
    assert_eq!(strength.position, 0.5);
    near(t.utilization, lower_tie(1.0) / 500e3 + strength.utilization);
    assert!(strength.utilization > 0.05);

    let mut fails = |text: &str, change: &dyn Fn(&mut Value)| {
        let mut design = design.clone();
        change(&mut design["trusses"][0]);
        s.concrete_design(design);
        let fault = format!("{:?}", s.static_linear().unwrap_err());
        assert!(fault.contains(text), "{text}: {fault}");
    };
    fails("buckling load", &|t| {
        t["slenderness"]["stiffness"] = json!(0.24 * stiffness);
    });
    fails("needs `section`", &|t| {
        t.as_object_mut().unwrap().remove("section");
    });
    let ends = Strip {
        shells: (101..117).collect(),
        from: [2.0, 0.0, 0.0],
        to: [2.0, 0.0, 3.0],
        positions: vec![0.0, 1.0],
        ..Strip::default()
    };
    s.strip("ends", &ends);
    let mut design = design.clone();
    let one = &mut design["trusses"][0];
    one["strips"] = json!(["ends"]);
    one["loads"] = json!([{"nodes": ["l2", "r2"]}]);
    s.concrete_design(design);
    let fault = s.static_linear().unwrap_err().to_string();
    assert!(fault.contains("between 0.25 and 0.75"), "{fault}");
}

/// The corbel of the example: 0.45 m out and 0.45 m deep.
#[test]
fn a_truss_works_without_a_structure() {
    let fixture = include_str!("../fixtures/input/valid/concrete-sections.json");
    let mut input: Value = serde_json::from_str(fixture).unwrap();
    let options = &mut input["analyses"][0]["options"];
    let alone = options["trusses"].clone();
    *options = json!({"trusses": alone});
    let solve = |input: &Value| {
        let outcome = engine_api::run(&input.to_string(), &engine_api::CancelToken::new(), |_| {});
        serde_json::from_str::<Value>(&outcome.document).unwrap()
    };
    let results = solve(&input);
    let [gravity, pull] = [0, 1].map(|i| &results["concrete_trusses"][i]);
    let number = |v: &Value| v.as_f64().unwrap();
    assert_eq!([&gravity["from"], &pull["from"]], ["gravity", "pull"]);
    near(number(&gravity["bars"][1]["force"]), 200e3);
    // 280 kN by the strut at 45° and 40 kN pulled: 320 kN need 914 mm².
    near(number(&pull["bars"][1]["force"]), 320e3);
    assert_eq!(pull["chosen"]["ties"][0]["area"], 1e-3);
    // The face of the loaded node has 0.15 · 0.4 m² and 10 MPa, less than the strut.
    near(number(&pull["nodes"][2]["utilization"]), 280e3 / 600e3);
    near(number(&pull["utilization"]), 320.0 / 350.0);
    assert!(pull.get("strip").is_none() && pull.get("outside").is_none());

    for (change, text) in [
        (json!({"demands": []}), "needs `demands`"),
        (json!({"section": "x"}), "need a structure"),
        (
            json!({"ties": [{"id": "main", "stress": 0, "areas": [1]}]}),
            "positive",
        ),
        (
            json!({"concrete": {"thickness": 0.4, "faces": [0.0, 0.5], "strut_stress": 1e7, "node_stress": 1e7}}),
            "does not fit",
        ),
        (
            json!({"demands": [{"id": "a", "forces": [{"node": "foot", "force": [1, 0]}]}]}),
            "outside the supports",
        ),
    ] {
        let mut wrong = input.clone();
        for (key, value) in change.as_object().unwrap() {
            wrong["analyses"][0]["options"]["trusses"][0][key] = value.clone();
        }
        let document = solve(&wrong).to_string();
        assert!(document.contains(text), "{text}: {document}");
    }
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
    check("ENG-E-0010", "no bar has tie x", &|t| {
        t["ties"] = json!([{"id": "x", "stress": 1.0, "areas": [1.0]}]);
    });
    check("ENG-E-0010", "`grid` replaces", &|t| {
        t["grid"] = json!({"size": [0.4, 0.4], "edge": "x", "floor": "x"});
        t["concrete"] = drawn(&[1e-3])["concrete"].clone();
    });
    for size in [json!({}), json!({"size": [0.4, 0.4], "steel_ratio": 0.02})] {
        check("ENG-E-0010", "`grid` needs `size`, or", &|t| {
            *t = drawn(&[1e-3]);
            let grid = t["grid"].as_object_mut().unwrap();
            grid.remove("size");
            grid.extend(size.as_object().unwrap().clone());
        });
    }
    check("ENG-E-0010", "`strut` needs `concrete`", &|t| {
        t["bars"][0] = json!({"id": "a", "nodes": ["l0", "l1"], "strut": true});
    });
    check("ENG-E-0003", "section x", &|t| t["section"] = json!("x"));
    // Without the strut of its sense, nothing takes the shear.
    check("ENG-E-0007", "work in both senses", &|t| {
        let bars = t["bars"].as_array_mut().unwrap();
        bars.retain(|b| b["id"] != "strut-l0");
    });
}
