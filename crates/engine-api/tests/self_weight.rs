//! Own weight and the mass that comes from it, against volumes computed by hand.
use engine_api::{run, CancelToken, Dof, Results, Structure};
use engine_core::math;
use serde_json::{json, Value};

const G: f64 = 9.8;
const RHO: f64 = 2500.0;
const STEEL: f64 = 7850.0;

fn near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-9 * expected.abs().max(1.0),
        "{actual} != {expected}"
    );
}

fn list(value: &Value) -> &Vec<Value> {
    value.as_array().unwrap()
}

fn document(results: &Results) -> Value {
    serde_json::from_str(results.to_json()).unwrap()
}

/// Sum over the nodes of the reactions of the first case.
fn reactions(document: &Value) -> [f64; 3] {
    let mut sum = [0.0; 3];
    for node in list(&document["cases"][0]["nodes"]) {
        for (axis, sum) in sum.iter_mut().enumerate() {
            *sum += node["reactions"][axis].as_f64().unwrap();
        }
    }
    sum
}

/// Column with a rigid arm, inclined beam, slab, and inclined brace that carries only
/// axial force: one element of each family, none of them parallel to the others.
fn building() -> Structure {
    let mut s = Structure::space();
    s.node(1, [0.0, 0.0, 0.0])
        .node(2, [0.0, 0.0, 3.0])
        .node(3, [4.0, 0.0, 4.0])
        .node(4, [4.0, 5.0, 4.0])
        .node(5, [0.0, 5.0, 3.0])
        .node(6, [4.0, 5.0, 0.0]);
    s.material("concrete", &[("E", 3e10), ("G", 1.25e10), ("rho", RHO)])
        .material("steel", &[("E", 2e11), ("G", 8e10), ("rho", STEEL)])
        .section(
            "bar",
            &[("A", 0.09), ("J", 1e-3), ("Iy", 7e-4), ("Iz", 7e-4)],
        )
        .section("brace", &[("A", 0.002)]);
    s.member(1, [1, 2], "bar", "concrete")
        .offsets([0.0; 3], [0.0, 0.0, -0.4]);
    s.member(2, [2, 3], "bar", "concrete");
    s.truss(3, [3, 6], "brace", "steel");
    s.shell(4, [2, 3, 4, 5], 0.2, "concrete", None);
    s.fixed(1).pinned(6).pinned(5);
    s
}

#[test]
fn reactions_balance_the_volume_of_every_family() {
    let mut s = building();
    s.self_weight("dead", G);
    let beam = math::sqrt(17.0_f64);
    let brace = math::sqrt(41.0_f64);
    let concrete = 0.09 * (2.6 + beam) + 0.2 * 5.0 * beam;
    let expected = G * (RHO * concrete + STEEL * 0.002 * brace);
    let [x, y, z] = reactions(&document(&s.static_linear().unwrap()));
    assert!(x.abs() < 1e-6 && y.abs() < 1e-6, "{x} {y}");
    near(z, expected);
}

#[test]
fn a_beam_weighs_as_the_same_uniform_load() {
    let beam = |weigh: bool| {
        let mut s = Structure::plane();
        s.node(1, [0.0, 0.0, 0.0]).node(2, [3.0, 4.0, 0.0]);
        s.material("m", &[("E", 3e10), ("rho", RHO)])
            .section("s", &[("A", 0.08), ("I", 1e-3)]);
        s.member(1, [1, 2], "s", "m");
        s.fixed(1);
        if weigh {
            s.self_weight("D", G);
        } else {
            s.uniform_load("D", 1, [0.0, -RHO * 0.08 * G, 0.0]);
        }
        document(&s.static_linear().unwrap())["cases"].clone()
    };
    assert_eq!(beam(true), beam(false));
}

/// Two equal inclined bars hanging from the top: each one carries its own axial weight,
/// and the joint, half of both.
#[test]
fn an_inclined_truss_bar_varies_with_its_own_weight() {
    for space in [false, true] {
        let mut s = if space {
            Structure::space()
        } else {
            Structure::plane()
        };
        let at = |x: f64, up: f64| if space { [x, 0.0, up] } else { [x, up, 0.0] };
        s.node(1, at(-3.0, 4.0))
            .node(2, at(0.0, 0.0))
            .node(3, at(3.0, 4.0));
        s.material("steel", &[("E", 2e11), ("G", 8e10), ("rho", STEEL)])
            .section("s", &[("A", 0.01)]);
        s.truss(1, [1, 2], "s", "steel")
            .truss(2, [2, 3], "s", "steel");
        s.pinned(1).pinned(3);
        if space {
            s.support(2, &[Dof::Uy]);
        }
        s.self_weight("D", G);
        let document = document(&s.static_linear().unwrap());
        let weight = STEEL * 0.01 * G * 5.0;
        // At the lower joint each bar balances half of its weight: N·0.8 = W/2.
        let mean = weight / 2.0 / 0.8;
        let stations = list(&document["cases"][0]["members"][0]["stations"]);
        for station in stations {
            let x = station["position"].as_f64().unwrap();
            // Statics of the hanging part: N changes by the weight along the bar.
            let expected = mean + 0.8 * weight * (0.5 - x);
            near(station["forces_local"][0].as_f64().unwrap(), expected);
        }
        near(
            reactions(&document)[if space { 2 } else { 1 }],
            2.0 * weight,
        );
    }
}

/// The bar on two hinges is also a frame with its end moments released: same actions at
/// every station, whatever the slope and the direction of gravity.
#[test]
fn a_truss_bends_under_its_weight_as_a_frame_on_two_hinges() {
    let bar = |space: bool, end: [f64; 3], gravity: [f64; 3], truss: bool| {
        let mut s = if space {
            Structure::space()
        } else {
            Structure::plane()
        };
        // The spring is only there because a model needs a free DOF.
        s.node(1, [0.0; 3])
            .node(2, end)
            .node(3, [9.0, 9.0, 0.0])
            .spring(9, &[3], Dof::Ux, 1.0);
        s.material("m", &[("E", 2e11), ("G", 8e10), ("rho", STEEL)]);
        if truss {
            s.section("s", &[("A", 0.01)]);
            s.truss(1, [1, 2], "s", "m").pinned(1).pinned(2);
        } else if space {
            s.section("s", &[("A", 0.01), ("J", 1e-5), ("Iy", 1e-5), ("Iz", 2e-5)]);
            // One end keeps its torsion.
            s.member(1, [1, 2], "s", "m")
                .release_i([false, true, true])
                .release_j([false, true, true]);
            s.fixed(1).fixed(2);
        } else {
            s.section("s", &[("A", 0.01), ("I", 1e-5)]);
            s.member(1, [1, 2], "s", "m")
                .release_i([false, false, true])
                .release_j([false, false, true]);
            s.fixed(1).fixed(2);
        }
        s.case("D");
        let mut input = s.document(json!({"method": "linearStatic"}));
        input["cases"][0]["self_weight"] = json!(gravity);
        let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
        let document: Value = serde_json::from_str(&outcome.document).unwrap();
        assert_eq!(document["status"], "ok", "{document}");
        list(&document["cases"][0]["members"][0]["stations"])
            .iter()
            .map(|s| {
                let mut row = vec![s["position"].as_f64().unwrap()];
                row.extend(list(&s["forces_local"]).iter().map(|f| f.as_f64().unwrap()));
                row
            })
            .collect::<Vec<_>>()
    };
    let down = [0.0, 0.0, -G];
    for (space, end, gravity) in [
        (false, [3.0, 4.0, 0.0], [0.0, -G, 0.0]),
        (false, [-5.0, 1.0, 0.0], [2.0, -G, 0.0]),
        (true, [6.0, 0.0, 0.0], down),
        (true, [3.0, -2.0, 4.0], down),
        (true, [-1.0, 5.0, -2.0], [1.5, 3.0, -G]),
        (true, [0.0, 0.0, 4.0], [1.5, 3.0, -G]),
        (true, [0.0, 0.0, -4.0], [1.5, 3.0, -G]),
        (true, [0.002, -0.003, 4.0], [1.5, 3.0, -G]),
    ] {
        let truss = bar(space, end, gravity, true);
        let frame = bar(space, end, gravity, false);
        let at = |rows: &[Vec<f64>], x: f64| {
            let found = rows.iter().find(|row| row[0] == x);
            found.unwrap().clone()
        };
        for x in [0.0, 0.25, 0.5, 0.75, 1.0] {
            for (a, b) in at(&truss, x).into_iter().zip(at(&frame, x)) {
                assert!((a - b).abs() < 1e-6, "{end:?} at {x}: {a} != {b}");
            }
        }
        let bent = at(&truss, 0.5);
        assert!(bent[5].abs().max(bent[6].abs()) > 1.0, "{end:?}: no moment");
    }
}

fn frequency(s: &Structure) -> f64 {
    document(&s.modal(1).unwrap())["modes"][0]["frequency_hz"]
        .as_f64()
        .unwrap()
}

#[test]
fn the_weight_gives_the_mass_of_the_structure_with_part_of_the_live_load() {
    let cantilever = || {
        let mut s = Structure::plane();
        s.node(1, [0.0, 0.0, 0.0]).node(2, [0.0, 3.0, 0.0]);
        s.material("m", &[("E", 3e10), ("rho", RHO)])
            .section("s", &[("A", 0.08), ("I", 1e-3)]);
        s.member(1, [1, 2], "s", "m");
        s.fixed(1);
        s
    };
    let half = RHO * 0.08 * 3.0 / 2.0;
    let mut by_hand = cantilever();
    let total = half + 0.25 * 4000.0;
    by_hand.mass(2, [total, total, 0.0, 0.0, 0.0, 0.0]);
    let mut by_load = cantilever();
    by_load
        .self_weight("D", G)
        .node_load("L", 2, [0.0, -4000.0 * G, 0.0, 0.0, 0.0, 0.0])
        .mass_from_cases(("D", 1.0), &[("L", 0.25)], G);
    near(frequency(&by_load), frequency(&by_hand));

    // The mass of the structure cannot enter through two cases.
    by_load.self_weight("L", G);
    let fault = by_load.modal(1).unwrap_err().to_string();
    assert!(fault.contains("count twice"), "{fault}");
    by_load.mass_from_cases(("D", 1.0), &[("D", 0.25)], G);
    let fault = by_load.modal(1).unwrap_err().to_string();
    assert!(fault.contains("repeated"), "{fault}");
}

#[test]
fn a_material_without_density_or_a_multiplier_instead_of_gravity_warns() {
    let mut s = Structure::space();
    s.node(1, [0.0, 0.0, 0.0])
        .node(2, [1.0, 0.0, 0.0])
        .node(3, [1.0, 1.0, 0.0])
        .node(4, [0.0, 1.0, 0.0]);
    s.material("m", &[("E", 3e10), ("G", 1.25e10)]);
    s.shell(1, [1, 2, 3, 4], 0.2, "m", None);
    s.fixed(1).fixed(2);
    s.self_weight("D", G);
    let warned = |s: &Structure, text: &str| {
        let results = s.static_linear().unwrap();
        let found = results.warnings().any(|w| w.contains(text));
        found
    };
    assert!(warned(&s, "no density"));

    let mut s = building();
    s.self_weight("D", 1.0);
    assert!(warned(&s, "multiplier"));
    s.self_weight("D", G);
    assert!(s.static_linear().unwrap().warnings().next().is_none());
}
