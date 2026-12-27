//! `steelMembers` against hand calculations; see `provenance/ENG-STL-001.md`. The mechanics have
//! their own tests in `engine-design`. No value of the rules is that of a real code.
use engine_api::{run, validate, CancelToken, Status, Structure, UnitSystem};
use engine_core::math;
use serde_json::{json, Value};
use std::f64::consts::PI;

const FIXTURE: &str = include_str!("../fixtures/input/valid/steel-members.json");
const E: f64 = 2.1e11;
const FY: f64 = 3.55e8;

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn outcome(input: &Value, status: Status) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert_eq!(outcome.status, status, "{}", outcome.document);
    serde_json::from_str(&outcome.document).unwrap()
}

/// The fixture with one member, changed.
fn alone(id: &str, change: impl Fn(&mut Value)) -> Value {
    let mut input = fixture();
    let members = &mut input["analyses"][0]["options"]["members"];
    let mut member = members
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == id)
        .unwrap()
        .clone();
    change(&mut member);
    *members = json!([member]);
    input
}

fn member(input: &Value) -> Value {
    outcome(input, Status::Ok)["steel_members"][0].take()
}

fn check<'v>(member: &'v Value, name: &str) -> &'v Value {
    let mut checks = member["checks"].as_array().unwrap().iter();
    checks.find(|c| c["check"] == name).unwrap()
}

fn near(actual: &Value, expected: f64, relative: f64) {
    let actual = actual.as_f64().unwrap();
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected}"
    );
}

/// `run` and `validate` reject it with the same code and the same words.
fn rejected(input: &Value, code: &str, words: &str) {
    let found = outcome(input, Status::Invalid);
    assert!(found.get("steel_members").is_none());
    let report = validate(&input.to_string()).unwrap();
    assert_eq!(report[0].code, code, "{report:?}");
    for text in [report[0].cause.clone(), found.to_string()] {
        assert!(text.contains(words), "{text}\nhas no\n{words}");
    }
}

/// Tube with factors on the material: Euler, Perry, the growth of the moments, and the sum of
/// the ratios, all by hand from its two diameters.
#[test]
fn a_column_by_hand() {
    let found = member(&alone("post", |_| {}));
    let (d, t) = (0.1683, 0.008);
    let hole = d - 2.0 * t;
    let area = PI / 4.0 * (d * d - hole * hole);
    let inertia = PI / 64.0 * (math::powi(d, 4) - math::powi(hole, 4));
    let euler = PI * PI * E * inertia / (5.2 * 5.2);
    let yielding = 0.9 * FY * area;
    let x = math::sqrt(yielding / euler);
    let half = 0.5 * (1.0 + 0.2 * (x - 0.2) + x * x);
    let weaker = 0.5 * (1.0 + 0.35 * (x - 0.2) + x * x);
    let reduction = |half: f64| 1.0 / (half + math::sqrt(half * half - x * x));
    assert!(reduction(weaker) < reduction(half));
    let strength = reduction(weaker) * yielding;
    let compression = check(&found, "compression");
    near(&compression["slenderness"], x, 1e-3);
    near(&compression["resisted"], strength, 1e-3);
    near(&compression["utilization"], 3e5 / strength, 1e-3);
    assert_eq!(compression["mode"], "weak");
    // Plastic modulus of a tube, and the moments of the most loaded end.
    let plastic = (math::powi(d, 3) - math::powi(hole, 3)) / 6.0;
    let slender = d / t * FY / E;
    assert!(slender < 0.07);
    let bent = 0.9 * FY * plastic;
    let growth = 1.0 / (1.0 - 3e5 / (0.9 * euler));
    let joint = check(&found, "interaction");
    let sum = 3e5 / strength + growth * (5e4 + 3e4) / bent;
    near(&joint["utilization"], sum, 5e-3);
    assert_eq!(joint["position"], 1.0);
    // A round section resists the resultant moment, and shear and torsion take little.
    let section = check(&found, "section")["utilization"].as_f64().unwrap();
    let least = math::hypot(5e4, 3e4) / bent;
    assert!(least < section && section < sum);
    near(
        &check(&found, "shear_y")["resisted"],
        0.00257 * 0.9 * FY / math::sqrt(3.0),
        1e-9,
    );
    assert_eq!(found["cause"], "interaction");
    assert_eq!(found["utilization"], joint["utilization"]);
}

/// Net area, and two spans: the largest forces of one do not load the other.
#[test]
fn braces_and_spans() {
    let found = member(&alone("brace", |_| {}));
    let area = (0.1 + 0.075 - 0.008) * 0.008 + (1.0 - PI / 4.0) * 1e-4;
    let tension = check(&found, "tension");
    near(&tension["resisted"], 0.75 * 4.9e8 * 0.8 * area, 2e-4);
    assert_eq!(
        (&tension["from"], &found["spans"][0]["mode"]),
        (&json!("pull"), &json!("twist"))
    );

    let gravity = |member: &mut Value| {
        member["profiles"] = json!(["I400"]);
        member["loads"] = json!([{"id": "one", "points": [
            {"position": 0, "force": [0, 0, 0, 0, 0, 1e5]},
            {"position": 0.5, "force": [0, 0, 0, 0, 0, 2e4]},
            {"position": 1, "force": [-1e5, 0, 0, 0, 0, 2e4]}]}]);
    };
    let found = member(&alone("beam", gravity));
    let bending = check(&found, "bending_strong");
    assert_eq!(
        (&bending["position"], &bending["range"]),
        (&json!(0.0), &json!([0.0, 0.5]))
    );
    // The axial force is in the other span: there, with its own moment.
    let joint = check(&found, "interaction");
    near(
        &joint["utilization"],
        bending["utilization"].as_f64().unwrap(),
        1e-9,
    );
}

/// Real supports against the closed form of the same beam, and what holding it in the middle
/// adds.
#[test]
fn supports_give_the_critical_loads() {
    let plain = |member: &mut Value, buckling: Value| {
        member["profiles"] = json!(["I400"]);
        member["length"] = json!(6.0);
        member["buckling"] = buckling;
        member["loads"] = json!([{"id": "one", "points": [{"force": [-1e5, 0, 0, 0, 0, -5e4]}]}]);
    };
    let ends = |more: Value| {
        let fork = |x: f64| json!({"position": x, "holds": ["strong", "weak", "twist"]});
        let mut supports = vec![fork(0.0), fork(1.0)];
        supports.extend(more.as_array().unwrap().iter().cloned());
        json!({"supports": supports})
    };
    let spans = json!({"spans": [{"length_factors": {"strong": 1, "weak": 1, "twist": 1}}]});
    let run = |buckling: Value| member(&alone("beam", |m| plain(m, buckling.clone())));
    let closed = run(spans)["spans"][0].take();
    let real = run(ends(json!([])))["spans"][0].take();
    for (key, k) in [
        ("critical_forces", 0),
        ("critical_forces", 1),
        ("critical_forces", 2),
        ("critical_moments", 1),
    ] {
        near(&real[key][k], closed[key][k].as_f64().unwrap(), 2e-3);
    }
    let braced = json!([{"position": 0.5, "holds": ["weak", "twist"]}]);
    let braced = run(ends(braced))["spans"][0].take();
    near(
        &braced["critical_forces"][1],
        4.0 * closed["critical_forces"][1].as_f64().unwrap(),
        2e-3,
    );
    near(
        &braced["critical_forces"][0],
        closed["critical_forces"][0].as_f64().unwrap(),
        2e-3,
    );
}

/// The lightest profile that resists, which each lighter one confirms, or the heaviest.
#[test]
fn takes_the_lightest_profile_that_resists() {
    let options = |names: Value, share: f64| {
        member(&alone("beam", |m| {
            m["profiles"] = names.clone();
            for load in m["loads"].as_array_mut().unwrap() {
                for point in load["points"].as_array_mut().unwrap() {
                    for force in point["force"].as_array_mut().unwrap() {
                        *force = json!(force.as_f64().unwrap() * share);
                    }
                }
            }
        }))
    };
    let all = json!(["I400", "I240", "I300"]);
    let used = |found: &Value| found["utilization"].as_f64().unwrap();
    let mut taken = Vec::new();
    for share in [0.3, 0.7, 1.0, 3.0] {
        let found = options(all.clone(), share);
        let name = found["profile"].as_str().unwrap().to_owned();
        let lighter: &[&str] = match name.as_str() {
            "I240" => &[],
            "I300" => &["I240"],
            _ => &["I240", "I300"],
        };
        for other in lighter {
            assert!(
                used(&options(json!([other]), share)) > 1.0,
                "{other} {share}"
            );
        }
        assert_eq!(found["enough"], json!(used(&found) <= 1.0));
        let same = options(json!([name]), share);
        assert!(same.get("enough").is_none());
        assert_eq!(same["checks"], found["checks"]);
        taken.push(name);
        if share == 1.0 {
            assert_eq!(found["enough"], true);
        }
    }
    assert_eq!(taken, ["I240", "I300", "I400", "I400"]);
}

#[test]
fn results_in_other_units() {
    let method = &fixture()["analyses"][0];
    let results = |units| {
        let mut s = Structure::space().with_units(units);
        s.allow_experimental();
        s.run(method.clone()).unwrap()
    };
    let (si, kn) = (
        results(UnitSystem::Si),
        results(UnitSystem::KilonewtonMeter),
    );
    let close = |a: f64, b: f64| assert!((a - b).abs() <= 1e-12 * b.abs(), "{a} is not {b}");
    for (a, b) in si.steel_members.iter().zip(&kn.steel_members) {
        assert_eq!((&a.id, a.utilization), (&b.id, b.utilization));
        for (a, b) in a.checks.iter().zip(&b.checks) {
            for (a, b) in a.force.iter().zip(&b.force) {
                close(b * 1e3, *a);
            }
            assert_eq!(a.demand.is_some(), b.demand.is_some());
            close(b.resisted.unwrap_or(0.0) * 1e3, a.resisted.unwrap_or(0.0));
        }
    }
}

#[test]
fn rejects_what_it_cannot_check() {
    let change = |change: &dyn Fn(&mut Value)| {
        let mut input = fixture();
        change(&mut input["analyses"][0]["options"]);
        input
    };
    rejected(
        &change(&|o| o["members"][0]["profiles"][1] = json!("I500")),
        "ENG-E-0003",
        "member beam: profile I500 is missing",
    );
    rejected(
        &change(&|o| o["members"][0]["loads"] = json!([])),
        "ENG-E-0010",
        "no loads to choose",
    );
    rejected(
        &change(&|o| o["members"][0]["buckling"]["spans"][1]["range"][0] = json!(0.6)),
        "ENG-E-0010",
        "member beam: spans[1]: its `range` has to start at x/L = 0.5",
    );
    rejected(
        &change(&|o| o["members"][2]["buckling"] = json!({})),
        "ENG-E-0010",
        "`buckling` needs `spans`",
    );
    rejected(
        &change(&|o| o["rules"][0]["interaction"][1]["axial_from"] = json!(0.3)),
        "ENG-E-0010",
        "rules member_factor: `interaction` leaves some axial ratios",
    );
    rejected(
        &change(&|o| o["rules"][1]["bending"]["walls"]["internal"][0] = json!([-1, 5, 4])),
        "ENG-E-0010",
        "rules material_factor: The bending limits of internal walls",
    );
    rejected(
        &change(&|o| o["profiles"][0]["wall_widths"] = json!([0.09])),
        "ENG-E-0010",
        "profile I400: it has 5 flat walls",
    );
    rejected(
        &change(&|o| o["steels"][0]["shear_modulus"] = json!(2e11)),
        "ENG-E-0010",
        "steel S355:",
    );

    // Only running it says that a wall is slender.
    let input = change(&|o| {
        o["rules"][1]
            .as_object_mut()
            .unwrap()
            .remove("effective_width");
        o["members"] = json!([o["members"][4].clone()]);
    });
    let found = outcome(&input, Status::Invalid).to_string();
    assert!(
        found.contains("In member purlin, profile lipped"),
        "{found}"
    );
    assert!(found.contains("effective_width"), "{found}");
}

#[test]
fn profiles_give_their_shear_areas_when_asked() {
    let input = include_str!("../fixtures/input/valid/profile-properties.json");
    let mut input: Value = serde_json::from_str(input).unwrap();
    let found = outcome(&input, Status::Ok)["steel_profiles"].take();
    let beam = &found[1];
    // Bending about z uses the height, and about y, the width.
    near(&beam["iz"], 0.3 * math::powi(0.6, 3) / 12.0, 1e-12);
    near(&beam["iy"], 0.6 * math::powi(0.3, 3) / 12.0, 1e-12);
    near(&beam["torsion"], 0.22868 * 0.6 * math::powi(0.3, 3), 1e-4);
    for k in 0..2 {
        near(&beam["elastic_shear_areas"]["along"][k], 0.15, 1e-9);
    }
    // The web takes the shear along y, which goes with the strong axis.
    let areas = &found[0]["elastic_shear_areas"];
    assert_eq!(areas["along"], areas["principal"]);
    near(&areas["along"][0], 0.0071 * 0.2893, 0.05);
    near(&areas["along"][1], 5.0 / 6.0 * 2.0 * 0.15 * 0.0107, 1e-9);
    // Nobody asked for them: the results do not grow.
    let profiles = &mut input["analyses"][0]["options"]["profiles"];
    for profile in profiles.as_array_mut().unwrap() {
        profile
            .as_object_mut()
            .unwrap()
            .remove("elastic_shear_areas");
    }
    let plain = outcome(&input, Status::Ok)["steel_profiles"].take();
    assert!(plain[0].get("elastic_shear_areas").is_none());

    let mut s = Structure::space().with_units(UnitSystem::NewtonMillimeter);
    let analysis = include_str!("../fixtures/input/valid/profile-properties.json");
    let analysis: Value = serde_json::from_str(analysis).unwrap();
    s.allow_experimental();
    let typed = s.run(analysis["analyses"][0].clone()).unwrap();
    let area = typed.steel_profiles[1].elastic_shear_areas.unwrap().along[0];
    assert!((area - 150e3).abs() < 1e-3, "{area}");
}

/// Both axes of a round tube are the same, so its table can give them equal.
#[test]
fn a_round_tube_takes_equal_inertias() {
    let input = |iy: f64, iz: f64| {
        let mut input = fixture();
        input["analyses"][0]["options"] = json!({"profiles": [{"id": "p",
            "shape": {"kind": "tube", "diameter": 0.2, "thickness": 0.01},
            "properties": {"iy": iy, "iz": iz}}]});
        input
    };
    let inertia = PI / 64.0 * (0.2_f64 * 0.2 * 0.2 * 0.2 - 0.18 * 0.18 * 0.18 * 0.18);
    for own in [inertia, 0.95 * inertia] {
        outcome(&input(own, own), Status::Ok);
    }
}
