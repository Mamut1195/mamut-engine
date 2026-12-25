//! Sections of layers, ribs, and known stiffness, temperature, and loads that change inside a
//! shell, through `Structure` and against solutions by hand; the elements are tested in
//! `engine-elements-shell`. See `provenance/ENG-ELM-015.md`.
use engine_api::{Results, StiffnessSection};
use engine_api::{RibbedSection, ShellDeck, ShellLayer, ShellMaterial, ShellRibs, Structure};
use engine_core::units::UnitSystem;
use engine_core::Dof;
use serde_json::json;
use std::f64::consts::{FRAC_PI_2, PI};

const LENGTH: f64 = 4.0;
const WIDTH: f64 = 1.0;
const CELLS: u32 = 16;

#[track_caller]
fn near(actual: f64, expected: f64, relative: f64) {
    let error = (actual - expected).abs();
    assert!(
        error <= relative * expected.abs(),
        "{actual} is not {expected}"
    );
}

fn kilo(units: UnitSystem) -> f64 {
    if units == UnitSystem::Si {
        1.0
    } else {
        1e-3
    }
}

fn cube(x: f64) -> f64 {
    x * x * x
}

fn at(i: u32, j: u32) -> u32 {
    1 + i + 100 * j
}

const ALONG: Option<[f64; 3]> = Some([1.0, 0.0, 0.0]);

/// Strip of 4×1 m along X at Z = 0, with `triangles` in two cells of each three, ends included. `add` makes each shell from its id and its nodes.
fn strip(
    units: UnitSystem,
    triangles: bool,
    add: impl Fn(&mut Structure, u32, &[u32]),
) -> Structure {
    let mut s = Structure::space().with_units(units);
    for i in 0..=CELLS {
        let x = LENGTH * f64::from(i) / f64::from(CELLS);
        s.node(at(i, 0), [x, 0.0, 0.0]);
        s.node(at(i, 1), [x, WIDTH, 0.0]);
    }
    for i in 0..CELLS {
        let [a, b, c, d] = [at(i, 0), at(i + 1, 0), at(i + 1, 1), at(i, 1)];
        if triangles && i % 3 != 1 {
            add(&mut s, 1000 + i, &[a, b, c]);
            add(&mut s, 2000 + i, &[a, c, d]);
        } else {
            add(&mut s, 1000 + i, &[a, b, c, d]);
        }
    }
    s.allow_experimental();
    s
}

fn ids(triangles: bool) -> Vec<u32> {
    let halves = (0..CELLS).filter(|i| triangles && i % 3 != 1);
    (1000..1000 + CELLS)
        .chain(halves.map(|i| 2000 + i))
        .collect()
}

fn sections(s: &mut Structure, units: UnitSystem) {
    let k = kilo(units);
    let timber = ShellMaterial {
        modulus: 11e9 * k,
        modulus_across: Some(0.4e9 * k),
        shear_modulus: Some(0.69e9 * k),
        transverse_shear: Some([0.69e9 * k, 0.05e9 * k]),
        density: 450.0 * k,
        expansion: Some([5e-6, 35e-6]),
        ..ShellMaterial::default()
    };
    s.shell_material("timber", &timber);
    let plain = |modulus: f64, density: f64| ShellMaterial {
        modulus: modulus * k,
        density: density * k,
        ..ShellMaterial::default()
    };
    s.shell_material("concrete", &plain(30e9, 2400.0));
    s.shell_material("steel", &plain(210e9, 7850.0));
    let layer = |thickness, angle| ShellLayer {
        material: "timber".into(),
        thickness,
        angle,
    };
    let layers = [layer(0.04, 0.0), layer(0.02, FRAC_PI_2), layer(0.04, 0.0)];
    s.layered_section("clt", &layers, None);
    let ribbed = RibbedSection {
        slab: ShellLayer {
            material: "concrete".into(),
            thickness: 0.08,
            angle: 0.0,
        },
        ribs: [
            Some(ShellRibs {
                material: "concrete".into(),
                width: 0.12,
                depth: 0.2,
                spacing: 0.6,
            }),
            None,
        ],
        deck: Some(ShellDeck {
            material: "steel".into(),
            area: 1.2e-3,
            inertia: 6e-7,
            depth: 0.03,
        }),
        middle: 0.0,
        ribs_above: false,
    };
    s.ribbed_section("ribbed", &ribbed);
    let [d, a, g] = [2e6 * k, 6e9 * k, 1e9 * k];
    let three = |v: f64| [[v, 0.0, 0.0], [0.0, v, 0.0], [0.0, 0.0, v / 2.0]];
    s.stiffness_section(
        "given",
        &StiffnessSection {
            thickness: 0.2,
            membrane: three(a),
            bending: three(d),
            shear: [[g, 0.0], [0.0, g]],
            mass_per_area: 500.0 * k,
            ..StiffnessSection::default()
        },
    );
}

#[test]
fn a_moment_turns_each_section_as_a_beam_of_its_stiffness() {
    let clt = (11e9 * (cube(0.1) - cube(0.02)) + 0.4e9 * cube(0.02)) / 12.0;
    // Per meter, about the middle of the solid slab and downwards: E·A, height, and E·I.
    let parts = [
        (30e9 * 0.08, 0.0, 30e9 * cube(0.08) / 12.0),
        (30e9 * 0.2 * 0.2, 0.14, 30e9 * 0.2 * cube(0.2) / 12.0),
        (210e9 * 1.2e-3, 0.07, 210e9 * 6e-7),
    ];
    let area: f64 = parts.iter().map(|p| p.0).sum();
    let middle = parts.iter().map(|p| p.0 * p.1).sum::<f64>() / area;
    let ribbed: f64 = parts
        .iter()
        .map(|p| p.2 + p.0 * (p.1 - middle) * (p.1 - middle))
        .sum();
    let weight = |s: &str| match s {
        "clt" => 450.0 * 0.1,
        "ribbed" => 2400.0 * (0.08 + 0.2 * 0.2) + 7850.0 * 1.2e-3,
        _ => 500.0,
    };
    for units in [UnitSystem::Si, UnitSystem::KilonewtonMeter] {
        let k = kilo(units);
        for (section, stiffness) in [("clt", clt), ("ribbed", ribbed), ("given", 2e6)] {
            for triangles in [false, true] {
                let mut s = strip(units, triangles, |s, id, nodes| {
                    s.section_shell(id, nodes, section, ALONG);
                });
                sections(&mut s, units);
                s.fixed(at(0, 0)).fixed(at(0, 1));
                for j in 0..2 {
                    s.node_load("M", at(CELLS, j), [0.0, 0.0, 0.0, 0.0, 5e3 * k, 0.0]);
                }
                s.self_weight("own", 10.0);
                let results = s.static_linear().unwrap();
                let turn = results.case("M").unwrap().node(at(CELLS, 0)).unwrap();
                near(turn.displacements[4], 10e3 * LENGTH / stiffness, 1e-6);
                let own = results.case("own").unwrap();
                let held: f64 = own.nodes.iter().map(|n| n.reactions[2]).sum();
                near(held, weight(section) * 10.0 * LENGTH * k, 1e-9);
            }
        }
    }
}

/// Strip of concrete that is held along X at both ends when `held`, and free if not.
fn heated(triangles: bool, held: bool, thickness: f64) -> Structure {
    let mut s = strip(UnitSystem::Si, triangles, |s, id, nodes| {
        s.shell(id, nodes, thickness, "c", ALONG);
    });
    s.material("c", &[("E", 30e9), ("G", 15e9)]);
    if held {
        for node in [at(0, 0), at(0, 1), at(CELLS, 0), at(CELLS, 1)] {
            // It widens and curves across freely, and its sides at the ends stay straight.
            s.support(node, &[Dof::Ux, Dof::Uz, Dof::Ry, Dof::Rz]);
        }
        s.support(at(0, 0), &[Dof::Uy]);
    } else {
        s.support(at(0, 0), &[Dof::Ux, Dof::Uy, Dof::Uz]);
        s.support(at(0, 1), &[Dof::Ux, Dof::Uz]);
        s.support(at(CELLS, 0), &[Dof::Uz]);
    }
    s.shell_temperature("T", &ids(triangles), 30.0, 100.0, Some(1e-5));
    s
}

fn resultants(results: &Results) -> Vec<[f64; 8]> {
    let shells = &results.combination("U").unwrap().shells;
    let points = shells.iter().flat_map(|s| &s.points);
    points.map(|p| p.resultants).collect()
}

#[test]
fn heat_deforms_a_free_strip_and_pushes_a_held_one() {
    let thickness = 0.2;
    for triangles in [false, true] {
        let mut s = heated(triangles, false, thickness);
        s.combination("U", &[("T", 1.5)]);
        let results = s.static_linear().unwrap();
        let end = results
            .case("T")
            .unwrap()
            .node(at(CELLS, 1))
            .unwrap()
            .displacements;
        near(end[0], 1e-5 * 30.0 * LENGTH, 1e-9);
        // The hot face is the upper one: the strip rises between its supports.
        let middle = results.case("T").unwrap().node(at(CELLS / 2, 0)).unwrap();
        near(
            middle.displacements[2],
            1e-5 * 100.0 * LENGTH * LENGTH / 8.0,
            1e-9,
        );
        for forces in resultants(&results) {
            // Against E·t·α·ΔT.
            assert!(forces.iter().all(|f| f.abs() < 1e-6 * 1.8e6), "{forces:?}");
        }
        let mut s = heated(triangles, true, thickness);
        s.combination("U", &[("T", 1.5)]);
        for [nx, .., mx, _, _, _, _] in resultants(&s.static_linear().unwrap()) {
            near(nx, -1.5 * 30e9 * thickness * 1e-5 * 30.0, 1e-9);
            let stiffness = 30e9 * thickness * thickness * thickness / 12.0;
            near(mx, -1.5 * stiffness * 1e-5 * 100.0, 1e-9);
        }
    }
}

#[test]
fn a_held_strip_buckles_with_heat() {
    let thickness = 0.05;
    // Fixed at both ends, with shear strain.
    let stiffness = 30e9 * thickness * thickness * thickness / 12.0;
    let k = 4.0 * PI * PI / (LENGTH * LENGTH);
    let critical = stiffness * k / (1.0 + stiffness * k / (5.0 / 6.0 * 15e9 * thickness));
    for triangles in [false, true] {
        let mut s = heated(triangles, true, thickness);
        let found = s.buckling(("T", 1.0), 1).unwrap();
        let expected = critical / (30e9 * thickness * 1e-5 * 30.0);
        near(found.buckling_modes()[0].factor, expected, 5e-2);
        // Half of the critical heat and a push at the middle: the strip gives way twice as much.
        for j in 0..2 {
            s.node_load("push", at(CELLS / 2, j), [0.0, 0.0, -100.0, 0.0, 0.0, 0.0]);
        }
        s.combination("both", &[("T", expected / 2.0), ("push", 1.0)]);
        s.combination("U", &[("push", 1.0)]);
        let sag = |r: &Results, id: &str| {
            let nodes = r.combination(id).unwrap();
            nodes.node(at(CELLS / 2, 0)).unwrap().displacements[2]
        };
        let first = sag(&s.static_linear().unwrap(), "U");
        let second = s.p_delta_combinations().unwrap();
        near(sag(&second, "both"), 2.0 * first, 6e-2);
    }
}

#[test]
fn loads_that_change_inside_match_water_and_a_pull() {
    for triangles in [false, true] {
        let mut s = strip(UnitSystem::KilonewtonMeter, triangles, |s, id, nodes| {
            s.shell(id, nodes, 0.2, "c", ALONG);
            // Pressure of 3 kPa per meter of X.
            let x = |n: &u32| LENGTH * f64::from((n - 1) % 100) / f64::from(CELLS);
            let pressure: Vec<_> = nodes.iter().map(|n| 3.0 * x(n)).collect();
            s.varying_pressure("up", id, &pressure);
            let force: Vec<_> = pressure.iter().map(|p| [0.0, 0.0, *p]).collect();
            s.varying_load("global", id, &force);
            // The first and the last cell have the ends of the strip.
            for (i, sense) in [(0, -1.0), (CELLS, 1.0)] {
                let ends = [at(i, 0), at(i, 1)];
                if ends.iter().all(|n| nodes.contains(n)) {
                    s.edge_load("pull", id, ends, [[sense * 40.0, 0.0, 0.0]; 2]);
                }
            }
        });
        s.material("c", &[("E", 30e6), ("G", 12e6)]);
        s.support(at(0, 0), &[Dof::Ux, Dof::Uy, Dof::Uz]);
        s.support(at(0, 1), &[Dof::Uz]);
        s.support(at(CELLS, 0), &[Dof::Uy, Dof::Uz]);
        s.support(at(CELLS, 1), &[Dof::Uz]);
        let results = s.static_linear().unwrap();
        for case in ["up", "global"] {
            let nodes = &results.case(case).unwrap().nodes;
            let held: f64 = nodes.iter().map(|n| n.reactions[2]).sum();
            near(held, -3.0 * LENGTH * LENGTH / 2.0, 1e-9);
            let moment: f64 = nodes
                .iter()
                .map(|n| n.reactions[2] * LENGTH * f64::from((n.id - 1) % 100) / f64::from(CELLS))
                .sum();
            near(moment, -LENGTH * LENGTH * LENGTH, 1e-9);
        }
        for shell in &results.case("pull").unwrap().shells {
            for point in &shell.points {
                near(point.resultants[0], 40.0, 1e-8);
                assert!(point.resultants[1..3].iter().all(|n| n.abs() < 1e-6));
            }
        }
    }
}

#[test]
fn wrong_sections_and_loads_say_what_is_wrong() {
    let build = || {
        let mut s = strip(UnitSystem::Si, false, |s, id, nodes| {
            if id == 1000 {
                s.shell(id, nodes, 0.2, "c", None);
            } else {
                s.section_shell(id, nodes, "ribbed", ALONG);
            }
        });
        s.material("c", &[("E", 30e9), ("G", 12e9)]);
        sections(&mut s, UnitSystem::Si);
        s.fixed(at(0, 0)).fixed(at(0, 1));
        s.document(json!({"method": "linearStatic"}))
    };
    let case = |key: &str, load: serde_json::Value| {
        let mut d = build();
        d["cases"] = json!([{"name": "x", "loads": [], key: [load]}]);
        d
    };
    let shell = |key: &str, value: serde_json::Value| {
        let mut d = build();
        d["model"]["shells"][1][key] = value;
        d
    };
    let section = |key: &str, value: serde_json::Value| {
        let mut d = build();
        d["model"]["shell_sections"][0][key] = value;
        d
    };
    let force = json!([[1, 0, 0], [1, 0, 0]]);
    let mut bare = build();
    let material = bare["model"]["shell_materials"][0].as_object_mut().unwrap();
    material.remove("transverse_shear");
    for (document, text) in [
        (shell("thickness", json!(0.2)), "or only `section`"),
        (shell("section", json!("none")), "section none is not in"),
        (
            section("layers", json!([])),
            "Shell section clt: it needs exactly one",
        ),
        (
            section("layers", json!([{"material": "glass", "thickness": 0.1}])),
            "Shell section clt: the material glass",
        ),
        (bare, "Shell material timber: with `modulus_across`"),
        (
            case(
                "shell_temperatures",
                json!({"shells": [1000], "delta_t_kelvin": 9}),
            ),
            "needs `alpha_per_kelvin`",
        ),
        (
            case(
                "shell_temperatures",
                json!({"shells": [1001], "delta_t_kelvin": 9}),
            ),
            "needs `expansion`",
        ),
        (
            case(
                "shell_temperatures",
                json!({"shells": [1001], "delta_t_kelvin": 9, "alpha_per_kelvin": 1e-5}),
            ),
            "leave `alpha_per_kelvin` out",
        ),
        (
            case("varying_loads", json!({"shell": 1000, "pressure": [1, 2]})),
            "one per node",
        ),
        (case("varying_loads", json!({"shell": 1000})), "one of them"),
        (
            case("varying_loads", json!({"shell": 7, "pressure": []})),
            "missing shell 7",
        ),
        (
            case(
                "edge_loads",
                json!({"shell": 1000, "nodes": [at(0, 0), at(1, 1)], "force_per_length": force}),
            ),
            "not the ends of a side",
        ),
    ] {
        let found = format!("{:?}", engine_api::validate(&document.to_string()));
        assert!(found.contains(text), "{text}: {found}");
    }
}
