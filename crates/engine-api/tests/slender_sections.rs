//! `local_buckling` of the profiles in `concreteSections` and `concrete_design`: what the core
//! does not test. See `provenance/ENG-SEC-015.md`.
use engine_api::{run, validate, CancelToken, Results, Structure, UnitSystem};
use engine_core::Dof;
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../fixtures/input/valid/slender-steel-sections.json");

fn input() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn sections(input: &Value) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let document: Value = serde_json::from_str(&outcome.document).unwrap();
    assert_eq!(document["status"], "ok", "{document}");
    document["concrete_sections"].clone()
}

#[track_caller]
fn near(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected}"
    );
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

/// The box without demands of its own, with its walls or whole.
fn tube(slender: bool) -> Value {
    let mut section = input()["analyses"][0]["options"]["sections"][0].clone();
    for key in ["strength", "service"] {
        section[key].as_object_mut().unwrap().remove("demands");
    }
    if !slender {
        let profile = section["profiles"][0].as_object_mut().unwrap();
        profile.remove("local_buckling");
    }
    section
}

/// Column of 3 m with a weight on top and a push along each axis; clamped also there if `both`.
fn column(units: UnitSystem, both: bool, mut design: Value) -> Results {
    let mut s = Structure::space().with_units(units);
    let [m, n] = match units {
        UnitSystem::Si => [1.0, 1.0],
        _ => [1.0, 1e-3],
    };
    s.node(1, [0.0; 3]).node(2, [0.0, 0.0, 3.0 * m]);
    s.material("c", &[("E", 33e9 * n), ("G", 14e9 * n)]);
    s.section(
        "b",
        &[("A", 0.27), ("Iy", 4.5e-3), ("Iz", 8e-3), ("J", 9e-3)],
    );
    s.member(1, [1, 2], "b", "c");
    let all = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];
    s.support(1, &all);
    if both {
        s.support(2, &[Dof::Ux, Dof::Uy, Dof::Rx, Dof::Ry, Dof::Rz]);
    }
    s.point_load(
        "push",
        1,
        0.9,
        [150e3 * n, -60e3 * n, -4e6 * n, 0.0, 0.0, 0.0],
    );
    s.allow_experimental();
    let materials = &input()["analyses"][0]["options"];
    design["concretes"] = materials["concretes"].clone();
    design["steels"] = materials["steels"].clone();
    s.concrete_design(design);
    s.static_linear().unwrap()
}

fn members(section: Value) -> Value {
    json!({"sections": [section], "members": [
        {"members": [1], "section": "box", "strength": ["push"], "service": ["push"]}]})
}

#[test]
fn a_member_loses_the_same_walls_as_its_section() {
    let results = column(UnitSystem::Si, false, members(tube(true)));
    let member = &results.concrete_members[0];
    let worst = member.strength.as_ref().unwrap();
    let service = member.wall_stress.as_ref().unwrap();
    // The same forces, given to the section alone.
    let mut alone = input();
    let own = &mut alone["analyses"][0]["options"]["sections"][0];
    own["strength"]["demands"] = json!([{"id": "x", "force": worst.force}]);
    own["service"]["demands"] = json!([{"id": "x", "force": service.force}]);
    let found = sections(&alone);
    let demand = &found[0]["strength"]["demands"][0];
    near(worst.utilization, number(&demand["utilization"]), 1e-9);
    let wall = worst.resisted.as_ref().unwrap().wall.as_ref().unwrap();
    let same = &demand["resisted"]["wall"];
    assert_eq!(same["id"], wall.id.as_str());
    near(wall.share, number(&same["share"]), 1e-9);
    assert!(wall.share < 0.8, "{wall:?}");
    let state = &found[0]["service"]["demands"][0]["wall"];
    near(service.wall.stress, number(&state["stress"]), 1e-9);
    // Without the walls the section seems to resist more, and says nothing of them.
    let whole = column(UnitSystem::Si, false, members(tube(false)));
    let whole = &whole.concrete_members[0];
    assert!(whole.strength.as_ref().unwrap().utilization < 0.97 * worst.utilization);
    assert!(whole.wall_stress.is_none());
    // In kN and m.
    let other = column(UnitSystem::KilonewtonMeter, false, members(tube(true)));
    let other = &other.concrete_members[0];
    let [a, b] = [member, other].map(|m| m.wall_stress.as_ref().unwrap().wall.clone());
    near(b.stress, a.stress / 1e3, 1e-9);
    near(b.critical, a.critical / 1e3, 1e-9);
    let resisted = other.strength.as_ref().unwrap().resisted.as_ref().unwrap();
    let force = worst.resisted.as_ref().unwrap().force;
    near(resisted.force[0], force[0] / 1e3, 1e-9);
}

#[test]
fn a_hinge_takes_the_profile_whole() {
    // A weaker hinge would load less what is around it.
    let hinges = |slender: bool| {
        let mut section = tube(slender);
        section["hinge"] = json!({"crushing": 0.0035});
        section["webs"] = json!([{"id": "w", "width": 0.45, "lever_arm": 0.5, "concrete": 5e4,
            "strut_stress": 12e6, "strut_cot_range": [1, 2.5],
            "stirrups": {"area": 157e-6, "legs": 2, "spacing": 0.15, "strength": 420e6}}]);
        section["shear"] = json!({"y": "w", "z": "w", "exponent": 1});
        let design = json!({"sections": [section], "members": [
            {"members": [1], "section": "box", "strength": ["push"]}],
            "capacity_shears": [{"id": "c", "members": [1], "axis": "y", "strength": ["push"]}]});
        let results = column(UnitSystem::Si, true, design);
        results.concrete_capacity_shears[0].hinges
    };
    assert_eq!(hinges(true), hinges(false));
}

#[test]
fn mistakes_name_the_wall() {
    let rejected = |edit: &dyn Fn(&mut Value), words: &str| {
        let mut d = input();
        edit(&mut d["analyses"][0]["options"]["sections"][0]["profiles"][0]["local_buckling"]);
        let found = validate(&d.to_string()).unwrap();
        assert!(found[0].cause.contains(words), "{found:?}");
    };
    rejected(&|b| b["walls"][1]["id"] = json!("up"), "up");
    rejected(
        &|b| {
            b["walls"][2].as_object_mut().unwrap().remove("near_share");
        },
        "wall right: With both edges held it needs `near_share`",
    );
    rejected(
        &|b| b["walls"][0]["thickness"] = json!(0.007),
        "must be a part of its profile",
    );
    rejected(&|b| b["poisson"] = json!(0.5), "Poisson");
}
