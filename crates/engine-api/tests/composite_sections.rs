//! Tendons, stages, profiles, and concrete cast later in `concreteSections`: what the core
//! does not test. See `provenance/ENG-SEC-012.md` and `provenance/ENG-SEC-014.md`.
use engine_api::{run, validate, CancelToken, Status};
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../fixtures/input/valid/composite-sections.json");

fn input() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn sections(input: &Value) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert_eq!(outcome.status, Status::Ok, "{}", outcome.document);
    let document: Value = serde_json::from_str(&outcome.document).unwrap();
    document["concrete_sections"].clone()
}

#[track_caller]
fn close(actual: &Value, expected: f64, relative: f64) {
    let actual = actual.as_f64().unwrap();
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected}"
    );
}

#[test]
fn the_transfer_of_a_pretensioned_beam_uses_its_transformed_section() {
    let found = sections(&input());
    let transfer = &found[0]["construction"][0];
    // Concrete of 0.4 x 0.8 m with y up, less five strands that count as steel.
    let (es, ec, strand, stress) = (195e9, 34e9, 1.4e-4, 1.35e9);
    let ys = [-0.35, -0.35, -0.35, -0.3, -0.3];
    let more = strand * (es - ec);
    let ea = 0.32 * ec + 5.0 * more;
    let first: f64 = ys.iter().map(|y| more * y).sum();
    let second = 0.4 * 0.512 / 12.0 * ec + ys.iter().map(|y| more * y * y).sum::<f64>();
    let axis = first / ea;
    let (axial, about) = (
        -5.0 * strand * stress,
        -strand * stress * ys.iter().map(|y| y - axis).sum::<f64>(),
    );
    // ∫σ(y − axis) dA is −Mz, and the weight gives Mz = 120 kN·m.
    let slope = (about - 120e3) / (second - ea * axis * axis);
    let at = |y: f64| axial / ea + slope * (y - axis);
    let part = &transfer["parts"][0];
    assert_eq!(part["id"], "section");
    close(&part["stress"][0], ec * at(-0.4), 1e-10);
    close(&part["stress"][1], ec * at(0.4), 1e-9);
    let strands = &transfer["parts"][1]["stress"];
    close(&strands[0], stress + es * at(-0.35), 1e-12);
    close(&strands[1], stress + es * at(-0.3), 1e-12);
}

#[test]
fn a_section_does_not_depend_on_where_its_shapes_are_drawn() {
    let base = sections(&input());
    let mut moved = input();
    let section = &mut moved["analyses"][0]["options"]["sections"][0];
    section["centered"] = json!(true);
    let shift = |points: &mut Value| {
        for p in points.as_array_mut().unwrap() {
            p[0] = json!(p[0].as_f64().unwrap() + 0.3);
            p[1] = json!(p[1].as_f64().unwrap() - 0.7);
        }
    };
    shift(&mut section["shape"]["points"]);
    shift(&mut section["additions"][0]["shape"]["points"]);
    for i in 0..2 {
        shift(&mut section["bars"][i]["layout"]["points"]);
    }
    let found = sections(&moved);
    for i in 0..4 {
        let stage = |s: &Value| s[0]["construction"][i].clone();
        let (a, b) = (stage(&base), stage(&found));
        for k in [0, 2] {
            close(&b["strains"][k], a["strains"][k].as_f64().unwrap(), 1e-9);
        }
        let last = a["parts"].as_array().unwrap().len() - 1;
        for k in [0, 2] {
            let strain = a["parts"][last]["initial"][k].as_f64().unwrap();
            close(&b["parts"][last]["initial"][k], strain, 1e-9);
        }
    }
    let share = |s: &Value| s[0]["strength"]["demands"][0]["utilization"].clone();
    close(&share(&found), share(&base).as_f64().unwrap(), 1e-9);
    let stress = |s: &Value| s[0]["service"]["demands"][1]["concrete_stress"][1].clone();
    close(&stress(&found), stress(&base).as_f64().unwrap(), 1e-6);
}

#[test]
fn a_tendon_without_bond_keeps_the_stress_that_it_is_given() {
    let mut d = input();
    let section = &mut d["analyses"][0]["options"]["sections"][0];
    section["construction"] = json!([]);
    section["additions"] = json!([]);
    section["bars"] = json!([{"steel": "strand", "area": 7e-4, "stress": 1.1e9, "bonded": false,
        "strength_stress": 1.25e9, "layout": {"kind": "points", "points": [[-0.33, 0]]}}]);
    let found = sections(&d);
    close(
        &found[0]["service"]["demands"][0]["bars"][0]["stress"],
        1.1e9,
        1e-15,
    );
    close(&found[0]["strength"]["pure_tension"], 7e-4 * 1.25e9, 1e-12);
}

#[test]
fn mistakes_name_the_part() {
    let rejected = |edit: &dyn Fn(&mut Value), words: &str| {
        let mut d = input();
        edit(&mut d["analyses"][0]["options"]["sections"][0]);
        let found = validate(&d.to_string()).unwrap();
        assert!(found[0].cause.contains(words), "{found:?}");
    };
    rejected(
        &|s| s["construction"][1]["add"] = json!(["deck"]),
        "part deck of a stage",
    );
    rejected(
        &|s| {
            let creep = s["construction"][1]["interval"][0].as_object_mut().unwrap();
            creep.remove("ageing");
        },
        "part section creeps",
    );
    rejected(
        &|s| s["additions"][0]["initial"] = json!([0, 0, 0]),
        "do not give both",
    );
    rejected(
        &|s| {
            s["bars"][1]["bonded"] = json!(false);
        },
        "without bond need `stress`",
    );
    rejected(
        &|s| {
            s["regions"] = json!([{"concrete": "slab",
            "shape": {"kind": "rectangle", "width": 0.1, "height": 0.1}}])
        },
        "make them `additions`",
    );
}
