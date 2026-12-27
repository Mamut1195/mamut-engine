//! `soilStructure` and `model.base_springs`: the period of a mass on its ground by the method, and
//! by the modes of a column on the same springs; see `provenance/ENG-GEO-029.md`.
use engine_api::{CancelToken, CoupledStructure, FootingBase, Status, Structure, UnitSystem};
use engine_core::Dof;
use serde_json::{json, Value};

mod support;

const MODEL: &str = include_str!("../fixtures/input/valid/base-springs.json");

fn near(found: f64, expected: f64, tolerance: f64) {
    assert!(
        (found - expected).abs() <= tolerance * expected.abs(),
        "{found} is not {expected}"
    );
}

/// EI = 30 GPa by 0.02 m⁴, 8 m high, with 150 t at the top.
const STIFFNESS: f64 = 3.0 * 30e9 * 0.02 / 512.0;

fn coupled(units: UnitSystem, direction: &str) -> CoupledStructure {
    let mut s = Structure::space().with_units(units);
    s.allow_experimental();
    let mass = json!({"id": "S", "direction": direction, "mass": 150e3, "height": 8.0,
        "stiffness": STIFFNESS, "damping": 0.05});
    let found = s.run(
        json!({"method": "soilStructure", "options": {"foundations": [{
        "id": "F", "width_x": 4.0, "width_y": 3.0, "depth": 1.0, "shear_modulus": 25e6,
        "poisson": 0.35, "density": 1800.0, "soil_damping": 0.04, "structures": [mass]}]}}),
    );
    found.unwrap().soil_structure[0].structures[0].clone()
}

#[test]
fn a_column_on_the_springs_has_the_same_period() {
    for (direction, axis) in [("x", Dof::Ux), ("y", Dof::Uy)] {
        let own = coupled(UnitSystem::KilonewtonMeter, direction);
        let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
        s.material("concrete", &[("E", 30e6), ("G", 12.5e6), ("rho", 0.0)]);
        s.section(
            "column",
            &[("A", 1.0), ("J", 0.04), ("Iy", 0.02), ("Iz", 0.02)],
        );
        s.node(1, [0.0; 3]).node(2, [0.0, 0.0, 8.0]);
        s.member(1, [1, 2], "column", "concrete");
        let base = FootingBase {
            width_x: 4.0,
            width_y: 3.0,
            depth: 1.0,
            shear_modulus: 25e3,
            poisson: 0.35,
            shaking: Some([1.8, 1.0 / own.period]),
            rotation: None,
        };
        s.base_springs(10, &[1], &base);
        s.mass(2, [150.0, 150.0, 150.0, 0.0, 0.0, 0.0]);
        // The mode of the other direction is another one.
        let modes = s.modal(2).unwrap().modes;
        let far = |period: f64| (period - own.period).abs();
        let periods = modes.iter().filter_map(|m| m.period);
        let period = periods.min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap();
        near(period, own.period, 1e-6);

        // The spring of the ground is that of the results, in the same units.
        s.node_load("push", 1, [100.0, 100.0, 0.0, 0.0, 0.0, 0.0]);
        let moved = s.static_linear().unwrap();
        let moved = moved.case("push").unwrap().node(1).unwrap().displacements[axis as usize];
        let spring = own.ground.springs.iter().find(|s| s.dof == axis).unwrap();
        near(moved, 100.0 / spring.stiffness, 1e-9);
    }
    let own = coupled(UnitSystem::Si, "x");
    let same = coupled(UnitSystem::KilonewtonMeter, "x");
    near(
        own.ground.springs[4].dashpot,
        1e3 * same.ground.springs[4].dashpot,
        1e-12,
    );
    near(own.damping, same.damping, 1e-12);
    assert!(own.damping > 0.05 * 0.5 && own.foundation_damping < own.damping);
}

#[test]
fn what_is_wrong_says_where() {
    let run = |document: Value| {
        let output = support::checked_run(&document.to_string(), &CancelToken::new(), |_| {});
        (output.status, output.document)
    };
    let model: Value = serde_json::from_str(MODEL).unwrap();
    assert_eq!(run(model.clone()).0, Status::Ok);
    // Its springs go from 100 to 105.
    let mut taken = model.clone();
    taken["model"]["members"][0]["id"] = json!(105);
    let (status, found) = run(taken);
    assert_eq!(status, Status::Invalid);
    assert!(found.contains("ENG-E-0002"), "{found}");

    let mut s = Structure::space();
    s.allow_experimental();
    let footing = |more: Value| {
        let mut f = json!({"id": "F", "width_x": 4.0, "width_y": 3.0, "shear_modulus": 25e6,
            "poisson": 0.35, "density": 1800.0});
        for (key, value) in more.as_object().unwrap() {
            f[key] = value.clone();
        }
        s.document(json!({"method": "soilStructure", "options": {"foundations": [f]}}))
    };
    for (more, says) in [
        (json!({}), "`frequencies` or `structures`"),
        (json!({"frequencies": [0.0]}), "`frequencies`"),
        (
            json!({"structures": [{"id": "S", "direction": "x", "mass": 1e5, "height": 8.0,
                "damping": 0.05}]}),
            "structure S",
        ),
    ] {
        let (status, found) = run(footing(more));
        assert_eq!(status, Status::Invalid);
        assert!(
            found.contains("foundation F") && found.contains(says),
            "{found}"
        );
    }
}
