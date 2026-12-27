//! `concreteSections` against forces worked by hand; see `provenance/ENG-SEC-004.md`.
use engine_api::{run, validate, CancelToken, Status};
use engine_core::math;
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../fixtures/input/valid/concrete-sections.json");

fn input() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn results(input: &Value) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert_eq!(outcome.status, Status::Ok, "{}", outcome.document);
    serde_json::from_str(&outcome.document).unwrap()
}

/// `run` and `validate` reject it with the same code and the same words.
fn rejected(input: &Value, code: &str, words: &str) {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert_eq!(outcome.status, Status::Invalid, "{}", outcome.document);
    let found = validate(&input.to_string()).unwrap();
    assert_eq!(found[0].code, code, "{found:?}");
    for text in [found[0].cause.clone(), outcome.document] {
        assert!(text.contains(words), "{text}");
    }
}

fn close(actual: &Value, expected: f64, tolerance: f64) {
    let actual = actual.as_f64().unwrap();
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs(),
        "{actual} is not {expected}"
    );
}

/// In uniform strain every concrete and every steel has its own stress on its own area.
#[test]
fn each_zone_and_bar_takes_its_own_material() {
    let d = results(&input());
    let column = &d["concrete_sections"][0]["strength"];
    let (mild, strong) = (10.0 * 500e-6, 300e-6);
    // Both steels at the limit strain of 0.05: the strong one ends at 600 MPa.
    close(
        &column["pure_tension"],
        mild * 420e6 + strong * 600e6,
        1e-12,
    );
    // At 0.002 the cover has 20 MPa, the core 24 MPa, and both steels 400 MPa.
    // All the bars, at 0.14 and 0.24 m, are in the core of 0.3 by 0.5 m.
    let cover = 0.24 - 0.15;
    let core = 0.15 - mild - strong;
    close(
        &column["pure_compression"],
        -(20e6 * cover + 24e6 * core + 400e6 * (mild + strong)),
        1e-12,
    );
    let demands = column["demands"].as_array().unwrap();
    assert_eq!(demands[2]["utilization"], 0.0);
    assert!(demands[2].get("resisted").is_none());
    let force = &demands[1]["resisted"]["force"];
    for (i, asked) in [-1.2e6, 1.1e5, -3.2e5].into_iter().enumerate() {
        close(
            &json!(force[i].as_f64().unwrap() * demands[1]["utilization"].as_f64().unwrap()),
            asked,
            1e-9,
        );
    }
    let diagrams = column["diagrams"].as_array().unwrap();
    assert_eq!(diagrams[0]["points"].as_array().unwrap().len(), 9);
    close(
        &diagrams[1]["points"][4]["force"][0],
        column["pure_compression"].as_f64().unwrap(),
        1e-12,
    );
}

/// Two layers and an axial force; the ratio of the concrete alone is that of the formula.
#[test]
fn balanced_state_and_its_ratio() {
    let section = |balanced: Value| {
        let mut input = input();
        input["analyses"][0]["options"] = json!({
            "concretes": [{"id": "c",
                "curve": {"kind": "block", "stress": 23.8e6, "depth_ratio": 0.85}}],
            "steels": [{"id": "s",
                "curve": {"kind": "elastic_plastic", "modulus": 200e9, "yield_stress": 420e6}}],
            "sections": [{"id": "beam", "concrete": "c",
                "shape": {"kind": "rectangle", "width": 0.3, "height": 0.6},
                "bars": [{"steel": "s", "area": 5e-4, "layout": {"kind": "points",
                    "points": [[0.24, 0.0], [-0.24, 0.1], [-0.24, -0.1]]}}],
                "strength": {"crushing": 0.003, "balanced": balanced}}]});
        input
    };
    let d = results(&section(
        json!([{"angle": 0.0}, {"angle": 0.0, "axial": -2e5},
        {"angle": 0.0, "axial": -5e6}]),
    ));
    let states = &d["concrete_sections"][0]["strength"]["balanced"];
    let formula = 0.85 * 23.8 / 420.0 * 0.003 / 0.0051;
    close(&states[0]["neutral_axis"], 0.54 * 0.003 / 0.0051, 1e-12);
    let steel = &states[0]["steel"];
    close(&steel["ratio"], 10e-4 / (0.3 * 0.54), 1e-12);
    close(&steel["concrete_ratio"], formula, 1e-10);
    // The bar in compression yields, and takes the place of concrete.
    let pressed = 5e-4 * (420e6 - 23.8e6);
    for (state, axial) in [(&states[0], 0.0), (&states[1], -2e5)] {
        let needed = formula + (pressed + axial) / 420e6 / (0.3 * 0.54);
        close(&state["steel"]["balanced_ratio"], needed, 1e-10);
    }
    assert!(states[2]["steel"]["balanced_ratio"].is_null());
    // Without asking, nothing new.
    let quiet = results(&section(json!([])));
    assert!(quiet["concrete_sections"][0]["strength"]
        .get("balanced")
        .is_none());
    let wrong = section(json!([{"angle": 0.0}, {"angle": 0.0, "yield_strain": -1.0}]));
    let outcome = run(&wrong.to_string(), &CancelToken::new(), |_| {});
    assert_ne!(outcome.status, Status::Ok);
    let named = outcome.document.contains("Section beam, balanced 1");
    assert!(named, "{}", outcome.document);
}

/// Bars that end 0.3 m beyond a section and need 0.6 m work with half their area.
#[test]
fn bars_that_are_not_fully_anchored() {
    const ANCHORED: &str = include_str!("../fixtures/input/valid/anchored-bars.json");
    let base: Value = serde_json::from_str(ANCHORED).unwrap();
    let solved = |change: &dyn Fn(&mut Value)| {
        let mut input = base.clone();
        change(&mut input["analyses"][0]["options"]["sections"][0]);
        results(&input)["concrete_sections"][0].take()
    };
    // Block of 23.8 MPa and 0.3 m, tension steel at 0.54 m that yields.
    let moment = |area: f64| area * 420e6 * (0.54 - area * 420e6 / (2.0 * 23.8e6 * 0.3));
    let at = |available: f64| {
        solved(&move |s| s["bars"][1]["anchorage"]["available"] = json!(available))
    };
    for (available, share) in [(0.0, 0.0), (0.15, 0.25), (0.3, 0.5), (0.6, 1.0), (2.0, 1.0)] {
        let used = &at(available)["strength"]["demands"][0]["utilization"];
        close(used, 250e3 / moment(1e-3 + share * 5e-4), 1e-9);
    }
    let without = |s: &mut Value| {
        s["bars"][1].as_object_mut().unwrap().remove("anchorage");
    };
    assert_eq!(at(0.6), solved(&without));
    // In service too, it is the section with that area.
    let half = solved(&|s| {
        without(s);
        s["bars"][1]["area"] = json!(2.5e-4);
    });
    assert_eq!(at(0.3), half);
    assert_eq!(
        at(0.0)["service"]["demands"][0]["bars"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // 600 mm² whole do not resist 150 kN·m; of 1500 mm² work half, which do.
    let chosen = &results(&base)["concrete_sections"][1];
    assert_eq!(chosen["chosen"]["bars"][0]["option"], 1);
    close(&chosen["chosen"]["bar_area"], 1.5e-3, 1e-12);
    let used = &chosen["strength"]["demands"][0]["utilization"];
    close(used, 150e3 / moment(7.5e-4), 1e-9);
    assert!(150e3 > moment(6e-4));

    let wrong = |path: &str, value: Value, words: &str| {
        let mut input = base.clone();
        let sections = &mut input["analyses"][0]["options"]["sections"];
        let (at, field) = path.rsplit_once('/').unwrap();
        sections.pointer_mut(at).unwrap()[field] = value;
        rejected(&input, "ENG-E-0010", words);
    };
    let own = json!({"available": 0.3, "needed": 0.6});
    wrong(
        "/0/bars/1/anchorage/available",
        json!(-1),
        "group 1: `available` of `anchorage`",
    );
    wrong(
        "/0/bars/1/anchorage/needed",
        json!(0),
        "`needed` must be strictly positive",
    );
    wrong(
        "/0/bars/1/stress",
        json!(1e8),
        "is for bars without `stress`",
    );
    wrong("/1/bars/0/anchorage", own, "goes in each one");
    wrong(
        "/1/bars/0/options/0/anchorage/available",
        json!(0),
        "an option needs",
    );
    wrong(
        "/0/bars",
        json!([{"steel": "s", "area": 5e-4, "layout": {"kind": "points", "points": [[-0.24, 0]]},
            "anchorage": {"available": 0, "needed": 0.6}}]),
        "no bar of the section works",
    );
}

/// Cracked beam with bars in both faces, from its quadratic for the neutral axis.
#[test]
fn service_uses_the_moduli_and_gives_the_crack_width() {
    let d = results(&input());
    let state = &d["concrete_sections"][3]["service"]["demands"][0];
    let (b, bottom, top, below, above) = (0.3, 1.5e-3, 1e-3, 0.54, 0.06);
    let n = 200.0 / 26.0;
    // b x²/2 + (n − 1) A' (x − d') = n A (d − x)
    let slope = (n - 1.0) * top + n * bottom;
    let level = (n - 1.0) * top * above + n * bottom * below;
    let x = (-slope + math::sqrt(slope * slope + 2.0 * b * level)) / b;
    let square = |v: f64| v * v;
    let inertia =
        b * x * x * x / 3.0 + (n - 1.0) * top * square(x - above) + n * bottom * square(below - x);
    let curvature = 1.4e5 / (26e9 * inertia);
    close(&state["concrete_stress"][0], 26e9 * curvature * x, 1e-8);
    close(
        &state["bars"][0]["stress"],
        200e9 * curvature * (below - x),
        1e-8,
    );
    close(&state["stiffness"], 26e9 * inertia, 1e-8);
    close(
        &state["crack_width"]["bar"],
        0.2 * (curvature * (below - x) - 2e-4),
        1e-8,
    );
}

#[test]
fn webs_add_shear_and_torsion() {
    let d = results(&input());
    let web = &d["concrete_sections"][3]["webs"][0];
    let steel = 157e-6 * 420e6 / 0.15 * 0.48 * 1.2;
    close(&web["shear"]["total"], 9e4 + steel, 1e-12);
    // The tube is 0.2 by 0.5 m.
    let torsion = 2.0 * 0.1 * (157e-6 / 2.0) * 420e6 / 0.15 * 1.2;
    close(&web["torsion"]["stirrups"], torsion, 1e-12);
    let used = &web["demands"];
    close(
        &used[0]["stirrups"],
        (2.1e5 - 9e4) / steel + 1.5e4 / torsion,
        1e-12,
    );
    close(&used[1]["longitudinal"], 1e4 * 1.2, 1e-12);
}

#[test]
fn mistakes_say_where_they_are() {
    let change = |pointer: &str, value: Value| {
        let mut input = input();
        *input
            .pointer_mut(&format!("/analyses/0/options/{pointer}"))
            .unwrap() = value;
        input
    };
    let bars = "sections/0/bars/0";
    for (input, code, words) in [
        (
            change(&format!("{bars}/steel"), json!("missing")),
            "ENG-E-0003",
            "Section column: Material missing",
        ),
        // The strong steel has no modulus for service loads.
        (
            change("sections/3/bars/0/steel", json!("strong")),
            "ENG-E-0003",
            "Section beam: Steel strong: It needs `service_modulus`.",
        ),
        (
            change("sections/0/regions/0/shape/width", json!(0.5)),
            "ENG-E-0010",
            "Section column: A region must be inside",
        ),
        (
            change("sections/3/webs/0/demands/1/shear", json!(-1.0)),
            "ENG-E-0010",
            "Section beam: web vertical: ",
        ),
        (
            change("sections/3/service/cracks/spacing", json!(-1.0)),
            "ENG-E-0010",
            "Section beam: Crack spacing",
        ),
        (
            change("sections/1/id", json!("column")),
            "ENG-E-0002",
            "Duplicate section column",
        ),
        (
            change("sections/0/strength/diagrams/0/points", json!(1_000_000)),
            "API-E-SFC-OPTIONS",
            "MAX_RESULT_ROWS",
        ),
    ] {
        rejected(&input, code, words);
    }
    let mut asked = input();
    let sections = &mut asked["analyses"][0]["options"]["sections"];
    sections[0].as_object_mut().unwrap().remove("strength");
    rejected(&asked, "ENG-E-0010", "Section column: it needs `strength`");
    let mut structure = input();
    structure["cases"] = json!([{"name": "dead", "loads": []}]);
    rejected(&structure, "ENG-E-0010", "empty structural model");
}

/// The name of a shape or a curve is text: its position in the list of names is an error.
#[test]
fn a_number_does_not_name_a_kind() {
    fn numbered(value: &Value, found: &mut Vec<String>, path: String) {
        if let Some(object) = value.as_object() {
            for (key, child) in object {
                let path = format!("{path}/{key}");
                if key == "kind" {
                    found.push(path.clone());
                }
                numbered(child, found, path);
            }
        }
        for (i, child) in value.as_array().into_iter().flatten().enumerate() {
            numbered(child, found, format!("{path}/{i}"));
        }
    }
    let mut kinds = Vec::new();
    numbered(&input(), &mut kinds, String::new());
    assert!(!kinds.is_empty());
    for path in kinds {
        let mut changed = input();
        *changed.pointer_mut(&path).unwrap() = json!(0);
        let outcome = run(&changed.to_string(), &CancelToken::new(), |_| {});
        assert_eq!(outcome.status, Status::Invalid, "{path}");
        assert!(
            outcome.document.contains("integer `0`"),
            "{path}: {}",
            outcome.document
        );
    }
}
