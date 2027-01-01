//! `retainingWalls` against forces worked by hand or integrated apart; see
//! `provenance/ENG-GEO-016.md`.
use engine_api::{run, validate, CancelToken, Status, Structure, UnitSystem};
use engine_core::math;
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../fixtures/input/valid/retaining-walls.json");
const PHI: f64 = std::f64::consts::FRAC_PI_6;

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn document(options: &Value) -> Value {
    let mut input = fixture();
    input["analyses"][0]["options"] = options.clone();
    input
}

fn outcome(input: &Value, status: Status) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert_eq!(outcome.status, status, "{}", outcome.document);
    serde_json::from_str(&outcome.document).unwrap()
}

/// First wall of some options that leave something out.
fn wall(options: &Value) -> Value {
    outcome(&document(options), Status::Warning)["retaining_walls"][0].take()
}

/// `run` and `validate` reject it with the same code and the same words.
fn rejected(options: &Value, code: &str, words: &str) {
    let input = document(options);
    let found = outcome(&input, Status::Invalid);
    assert!(found.get("retaining_walls").is_none());
    let report = validate(&input.to_string()).unwrap();
    assert_eq!(report[0].code, code, "{report:?}");
    for text in [report[0].cause.clone(), found.to_string()] {
        assert!(text.contains(words), "{text}\nhas no\n{words}");
    }
}

fn close(actual: &Value, expected: f64) {
    near(actual, expected, 1e-9);
}

fn near(actual: &Value, expected: f64, tolerance: f64) {
    let actual = actual.as_f64().unwrap();
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1.0),
        "{actual} is not {expected}"
    );
}

fn factors(values: [f64; 11]) -> Value {
    let names = [
        "concrete",
        "heel_soil",
        "toe_soil",
        "surcharge_weight",
        "earth",
        "surcharge",
        "water",
        "seismic",
        "inertia",
        "uplift",
        "passive",
    ];
    let pairs = names.iter().zip(values);
    Value::Object(pairs.map(|(k, v)| ((*k).into(), json!(v))).collect())
}

/// Straight wall of 4 m on a base of 3.4 × 0.5 m, with dry level sand of 18 kN/m³ and Ka = 1/3.
fn plain() -> Value {
    json!({
        "walls": [{"id": "W", "toe": 0.9, "heel": 2.1, "base_thickness": 0.5,
            "stem": {"height": 4, "top": 0.4}, "unit_weight": 24e3,
            "backfill": {"height": 4, "layers": [
                {"thickness": 6, "unit_weight": 18e3, "friction_angle": PHI}]},
            "plane_pressure": {"method": "rankine"}, "strength": ["all"]}],
        "cases": [{"id": "all", "factors": factors([1.0; 11])}]
    })
}

/// Section with the thickness `t` and bars of `area` at both sides, 0.05 m from each face.
fn section(id: &str, t: f64, area: f64) -> Value {
    let bars = |z: f64| {
        json!({"steel": "s", "area": area,
            "layout": {"kind": "points", "points": [[-0.25, z], [0.25, z]]}})
    };
    json!({"id": id, "concrete": "c", "shape": {"kind": "rectangle", "width": t, "height": 1},
        "bars": [bars(t / 2.0 - 0.05), bars(0.05 - t / 2.0)],
        "strength": {"crushing": 0.003}, "service": {"cracks": {"spacing": 0.2, "stiffening": 0}},
        "shear": {"z": "web"},
        "webs": [{"id": "web", "width": 1, "lever_arm": 0.9 * (t - 0.05), "concrete": 10e3,
            "strut_stress": 8e6, "strut_cot": 1.5,
            "stirrups": {"area": 5e-5, "legs": 2, "spacing": 0.25, "strength": 420e6}}]})
}

fn with_concrete(mut options: Value, concrete: Value, sections: Value) -> Value {
    options["walls"][0]["concrete"] = concrete;
    let mut design = fixture()["analyses"][0]["options"]["concrete_design"].take();
    design["sections"] = sections;
    options["concrete_design"] = design;
    options
}

/// What `concreteSections` says of the same section with these forces.
fn alone(options: &Value, section: &str, force: [f64; 3]) -> Value {
    let mut design = options["concrete_design"].clone();
    let sections = design["sections"].as_array_mut().unwrap();
    sections.retain(|s| s["id"] == section);
    sections[0]["strength"]["demands"] = json!([{"id": "d", "force": force}]);
    sections[0]["service"]["demands"] = json!([{"id": "d", "force": force}]);
    let mut input = document(&design);
    input["analyses"][0]["method"] = json!("concreteSections");
    outcome(&input, Status::Ok)["concrete_sections"][0].take()
}

fn integrate(from: f64, to: f64, f: impl Fn(f64) -> f64) -> f64 {
    let step = (to - from) / 20_000.0;
    (0..20_000)
        .map(|i| f(from + (f64::from(i) + 0.5) * step))
        .sum::<f64>()
        * step
}

const WEIGHTS: [[f64; 2]; 3] = [
    // N/m and its place: base, stem, and soil on the heel.
    [3.4 * 0.5 * 24e3, 1.7],
    [0.4 * 4.0 * 24e3, 1.1],
    [2.1 * 4.0 * 18e3, 2.35],
];
/// Push on the virtual plane, 4.5 m high.
const PUSH: f64 = 18e3 / 3.0 * 4.5 * 4.5 / 2.0;

#[test]
fn whole_contact_and_the_signs_of_the_toe_and_the_heel() {
    let options = with_concrete(
        plain(),
        json!({"strength": ["all"], "stem": [{}], "toe": {"shear_distance": 0.4}, "heel": {}}),
        json!([section("s", 0.5, 1e-3)]),
    );
    let w = wall(&options);
    let n: f64 = WEIGHTS.iter().map(|w| w[0]).sum();
    let holds: f64 = WEIGHTS.iter().map(|w| w[0] * w[1]).sum();
    let x = (holds - PUSH * 1.5) / n;
    let e = 1.7 - x;
    let mean = n / 3.4;
    let [toe, heel] = [mean * (1.0 + 6.0 * e / 3.4), mean * (1.0 - 6.0 * e / 3.4)];
    let case = &w["cases"][0];
    close(&case["vertical"], n);
    close(&case["horizontal"], PUSH);
    close(&case["passive"], 0.0);
    close(&case["from_toe"], x);
    close(&case["pressures"][0], toe);
    close(&case["pressures"][1], heel);
    close(&case["fraction"], 1.0);
    close(&w["pressure"]["pressure"], toe);
    close(&w["pressure"]["from_toe"], 0.0);
    close(&w["overturning"]["demand"], PUSH * 1.5);
    close(&w["overturning"]["resisted"], holds);
    close(&w["coefficients"]["plane"][0], 1.0 / 3.0);
    assert!(w.get("unstable").is_none() && w.get("uplift").is_none());

    let slope = (heel - toe) / 3.4;
    let [stem, front, back] = [0, 1, 2].map(|i| &w["concrete"][i]);
    // Stem: 4 m of triangular push stretch the face of the soil. The weight has no arm.
    assert_eq!(stem["bending"].as_array().unwrap().len(), 1);
    assert_eq!(stem["bending"][0]["face"], "back");
    close(&stem["bending"][0]["moment"], 6e3 * 64.0 / 6.0);
    close(&stem["bending"][0]["axial"], -WEIGHTS[1][0]);
    close(&stem["shear"]["force"], 6e3 * 8.0);
    // Toe: the ground pushes up more than the 12 kPa of the concrete.
    let up = |x: f64| toe + slope * x - 12e3;
    assert_eq!(front["bending"][0]["face"], "bottom");
    let moment = integrate(0.0, 0.9, |x| up(x) * (0.9 - x));
    near(&front["bending"][0]["moment"], moment, 1e-7);
    near(&front["shear"]["force"], integrate(0.0, 0.5, up), 1e-7);
    // Heel: the soil pushes down more than the ground pushes up.
    let down = |x: f64| 12e3 + 72e3 - toe - slope * x;
    assert_eq!(back["bending"][0]["face"], "top");
    let moment = integrate(1.3, 3.4, |x| down(x) * (x - 1.3));
    near(&back["bending"][0]["moment"], moment, 1e-7);
    near(&back["shear"]["force"], integrate(1.3, 3.4, down), 1e-7);
}

#[test]
fn breakdown_of_a_cohesive_backfill_with_a_surcharge() {
    let mut options = plain();
    // Ka = 1/3 and c = 6 kPa: the soil pulls −2c√Ka down to z0 = (2c/√Ka − q)/γ.
    options["walls"][0]["backfill"] = json!({"height": 4, "surcharge": 3e3, "layers": [
        {"thickness": 6, "unit_weight": 18e3, "friction_angle": PHI, "cohesion": 6e3}]});
    options["cases"][0]["factors"] =
        factors([0.9, 0.9, 0.0, 1.5, 1.5, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0]);
    assert!(wall(&options).get("breakdown").is_none());
    options["walls"][0]["breakdown"] = json!(true);
    options["walls"][0]["stations"] = json!(5);
    let w = wall(&options);
    let found = &w["breakdown"];
    let root = math::sqrt(3.0);
    let (with, without) = ((12e3 * root - 3e3) / 18e3, 12e3 * root / 18e3);
    for (face, height) in [("plane", 4.5), ("stem", 4.0)] {
        let face = &found["pressures"][face];
        close(&face["crack_depth"], with);
        let force = |i: usize| {
            let all = face["actions"][i]["segments"].as_array().unwrap();
            let value = |s: &Value, key: &str| s[key].as_f64().unwrap();
            close(&all[all.len() - 1]["bottom"], height);
            let area = |s: &Value| {
                (value(s, "bottom") - value(s, "top"))
                    * (value(s, "at_top") + value(s, "at_bottom"))
                    / 2.0
            };
            all.iter().map(area).sum::<f64>()
        };
        let soil = 3e3 * math::powi(height - without, 2);
        near(&json!(force(0)), soil, 1e-9);
        near(
            &json!(force(0) + force(1)),
            3e3 * math::powi(height - with, 2),
            1e-9,
        );
    }
    // Foot of the stem: the triangle of both, and the weight without arm.
    let case = &found["cases"][0];
    let (deep, shear) = (4.0 - with, 1.5 * 3e3 * math::powi(4.0 - with, 2));
    near(&case["stem"]["shear"], shear, 1e-9);
    near(&case["stem"]["moment"], shear * deep / 3.0, 1e-9);
    near(&case["stem"]["compression"], 0.9 * WEIGHTS[1][0], 1e-9);
    // The toe takes the ground less the base; the total agrees with the plane.
    let [a, b] = [0, 1].map(|i| case["plane"][i].as_f64().unwrap());
    let ground = |x: f64| (a + b * x).max(0.0);
    near(
        &json!(integrate(0.0, 3.4, ground)),
        case["vertical"].as_f64().unwrap(),
        1e-6,
    );
    near(
        &json!(integrate(0.0, 3.4, |x| x * ground(x))),
        case["moment"].as_f64().unwrap(),
        1e-6,
    );
    near(
        &case["toe"]["contact"]["force"],
        integrate(0.0, 0.9, ground),
        1e-6,
    );
    let toe = integrate(0.0, 0.9, |x| (0.9 - x) * (ground(x) - 0.9 * 12e3));
    near(&case["toe"]["total"]["moment"], toe, 1e-6);
    let down = 0.9 * (12e3 + 72e3) + 1.5 * 3e3;
    let heel = integrate(1.3, 3.4, |x| (x - 1.3) * (ground(x) - down));
    near(&case["heel"]["total"]["moment"], heel, 1e-6);
    // Along each part, what is beyond the section.
    let along = |part: &str| case[part].as_array().unwrap().clone();
    let value = |s: &Value, key: &str| s[key].as_f64().unwrap();
    let stem = along("stem_stations");
    assert_eq!(stem.len(), 5);
    for s in &stem {
        let deep = (4.0 - value(s, "height") - with).max(0.0);
        let shear = 1.5 * 3e3 * deep * deep;
        assert!((value(s, "shear") - shear).abs() < 1e-6);
        assert!((value(s, "moment") - shear * deep / 3.0).abs() < 1e-6);
    }
    assert_eq!(stem[0]["moment"], case["stem"]["moment"]);
    for (part, length, root, side, down) in [
        ("toe", 0.9, 0.9, -1.0, 0.9 * 12e3),
        ("heel", 2.1, 1.3, 1.0, down),
    ] {
        let stations = along(&format!("{part}_stations"));
        for (i, s) in stations.iter().enumerate() {
            let from = length * i as f64 / 4.0;
            assert!((value(s, "from_face") - from).abs() < 1e-12);
            let net = |x: f64| ground(root + side * x) - down;
            let force = integrate(from, length, net);
            let moment = integrate(from, length, |x| (x - from) * net(x));
            assert!((value(s, "force") - force).abs() < 0.1, "{part} {from}");
            assert!((value(s, "moment") - moment).abs() < 0.1, "{part} {from}");
        }
        assert_eq!(stations[0]["moment"], case[part]["total"]["moment"]);
    }
    let tip = &case["overturning"]["toe"];
    close(&w["overturning"]["demand"], tip["demand"].as_f64().unwrap());
    close(
        &w["overturning"]["resisted"],
        tip["resisting"].as_f64().unwrap(),
    );
}

#[test]
fn partial_contact() {
    let mut options = with_concrete(
        plain(),
        json!({"strength": ["all"], "toe": {}, "heel": {}}),
        json!([section("s", 0.5, 1e-3)]),
    );
    for (i, bars) in [
        (0, [[-0.25, -0.2], [0.25, -0.2]]),
        (1, [[-0.25, 0.2], [0.25, 0.2]]),
    ] {
        let option =
            |area: f64| json!({"area": area, "layout": {"kind": "points", "points": bars}});
        options["concrete_design"]["sections"][0]["bars"][i] =
            json!({"steel": "s", "options": [option(1e-3), option(2e-3)]});
    }
    options["cases"][0]["factors"]["earth"] = json!(3.2);
    let w = wall(&options);
    let n: f64 = WEIGHTS.iter().map(|w| w[0]).sum();
    let holds: f64 = WEIGHTS.iter().map(|w| w[0] * w[1]).sum();
    let x = (holds - 3.2 * PUSH * 1.5) / n;
    // A triangle with its middle third on the resultant.
    let (length, most) = (3.0 * x, 2.0 * n / (3.0 * x));
    assert!(length < 3.4 && length > 1.3);
    close(&w["contact"]["fraction"], length / 3.4);
    close(&w["pressure"]["pressure"], most);
    close(&w["cases"][0]["pressures"][1], 0.0);
    let ground = |x: f64| most * (1.0 - x / length).max(0.0);
    let toe = integrate(0.0, 0.9, |x| (ground(x) - 12e3) * (0.9 - x));
    near(&w["concrete"][0]["bending"][0]["moment"], toe, 1e-6);
    let heel = integrate(1.3, 3.4, |x| (84e3 - ground(x)) * (x - 1.3));
    near(&w["concrete"][1]["bending"][0]["moment"], heel, 1e-6);

    options["cases"][0]["factors"]["earth"] = json!(6.0);
    let w = wall(&options);
    assert_eq!(w["unstable"], json!(["all"]));
    assert!(w.get("pressure").is_none() && w["cases"][0].get("fraction").is_none());
    assert!(w["overturning"]["utilization"].as_f64().unwrap() > 1.0);
    // Nothing says what bars its base needs.
    for part in [&w["concrete"][0], &w["concrete"][1]] {
        assert_eq!(part["bending"], json!([]));
        assert!(part.get("chosen").is_none() && part.get("section").is_none());
    }
}

/// A wall with every action, whose forces come one by one from the difference between two cases.
#[test]
fn each_action_has_its_factor() {
    let mut options = plain();
    let w = &mut options["walls"][0];
    w["backfill"] = json!({"height": 4, "surcharge": 9e3, "water_depth": 2, "layers": [
        {"thickness": 5, "unit_weight": 18e3, "saturated_unit_weight": 20e3,
            "friction_angle": PHI}]});
    w["front"] = json!({"height": 0.6, "layers": [{"thickness": 1, "unit_weight": 17e3}]});
    w["water_unit_weight"] = json!(10e3);
    w["uplift"] = json!([5e3, 25e3]);
    w["seismic"] = json!({"horizontal": 0.1, "height_ratio": 0.5, "surcharge": 0});
    w["plane_pressure"]["seismic_increments"] = json!([0.09]);
    // Vertical force and horizontal one, and the moment that holds the wall on its toe.
    let soil = 2.1 * 2.0 * (18e3 + 20e3);
    let earth = [
        36e3 / 3.0,        // over the water, 2 m
        36e3 / 3.0 * 2.5,  // under it, 2.5 m
        25e3 / 3.0 * 1.25, // 10 kN/m³ effective
    ];
    let below = 2.5 * 2.5 / 2.0;
    // Effective vertical force on the plane, for the increment.
    let stress = 36e3 + 36e3 * 2.5 + 10e3 * below;
    let concrete = WEIGHTS[0][0] + WEIGHTS[1][0];
    let expected = [
        [concrete, 0.0, WEIGHTS[0][0] * 1.7 + WEIGHTS[1][0] * 1.1],
        [soil, 0.0, soil * 2.35],
        [0.9 * 0.6 * 17e3, 0.0, 0.9 * 0.6 * 17e3 * 0.45],
        [2.1 * 9e3, 0.0, 2.1 * 9e3 * 2.35],
        [
            0.0,
            earth.iter().sum(),
            -(earth[0] * (2.5 + 2.0 / 3.0) + earth[1] * 1.25 + earth[2] * 2.5 / 3.0),
        ],
        [0.0, 3e3 * 4.5, -3e3 * 4.5 * 2.25],
        [0.0, 10e3 * below, -10e3 * below * 2.5 / 3.0],
        [0.0, 0.09 * stress, -0.09 * stress * 2.25],
        [
            0.0,
            0.1 * (concrete + soil),
            -0.1 * (WEIGHTS[0][0] * 0.25
                + WEIGHTS[1][0] * 2.5
                + 2.1 * 2.0 * (20e3 * 1.5 + 18e3 * 3.5)),
        ],
        [
            -15e3 * 3.4,
            0.0,
            -(5e3 * 3.4 * 1.7 + 20e3 * 3.4 / 2.0 * 3.4 * 2.0 / 3.0),
        ],
    ];
    let base = [3.0, 1.0, 1.0, 1.0, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.0];
    let mut cases = vec![json!({"id": "base", "factors": factors(base)})];
    for i in 0..10 {
        let mut other = base;
        other[i] += 0.25;
        cases.push(json!({"id": format!("{i}"), "factors": factors(other)}));
    }
    let names: Vec<_> = cases.iter().map(|c| c["id"].clone()).collect();
    options["cases"] = json!(cases);
    options["walls"][0]["strength"] = json!(names);
    options["walls"][0]["breakdown"] = json!(true);
    let w = wall(&options);
    // The breakdown gives the same actions without their factors.
    let order = [
        "concrete",
        "heel_soil",
        "toe_soil",
        "surcharge_weight",
        "earth",
        "surcharge",
        "water",
        "seismic",
        "inertia",
        "uplift",
    ];
    for (name, action) in order.iter().zip(&expected) {
        let mut sum = [0.0; 3];
        for a in w["breakdown"]["base"].as_array().unwrap() {
            let own = a["action"].as_str().unwrap();
            if own == *name || (*name == "inertia" && own.ends_with("_inertia")) {
                let value = |key: &str| a[key].as_f64().unwrap();
                sum[0] += value("vertical");
                sum[1] += value("horizontal");
                sum[2] += value("restoring") - value("overturning");
            }
        }
        for k in 0..3 {
            near(&json!(sum[k]), action[k], 1e-9);
        }
    }
    let state = |i: usize| {
        let case = &w["cases"][i];
        let [n, h, x] = ["vertical", "horizontal", "from_toe"].map(|k| case[k].as_f64().unwrap());
        [n, h, n * x]
    };
    for (i, action) in expected.iter().enumerate() {
        let (with, without) = (state(i + 1), state(0));
        for k in 0..3 {
            near(&json!(with[k] - without[k]), 0.25 * action[k], 1e-8);
        }
    }
    // Uplift against every weight, in the case where it is worst.
    assert_eq!(w["uplift"]["from"], "9");
    close(&w["uplift"]["demand"], 0.75 * 15e3 * 3.4);
}

#[test]
fn water_in_front_pushes_back_and_the_uplift_is_asked_for() {
    let mut options = plain();
    options["walls"][0]["front"] = json!({"height": 1.5, "water_depth": 0.5,
        "layers": [{"thickness": 2, "unit_weight": 17e3, "saturated_unit_weight": 20e3}]});
    options["walls"][0]["water_unit_weight"] = json!(10e3);
    rejected(
        &options,
        "ENG-E-0003",
        "wall W: there is water above the underside",
    );
    options["walls"][0]["uplift"] = json!([0, 0]);
    let options = with_concrete(
        options,
        json!({"strength": ["all"], "stem": [{}]}),
        json!([section("s", 0.4, 1e-3)]),
    );
    let w = wall(&options);
    // 1.5 m of water over the underside of the base, and 1 m over the foot of the stem.
    close(&w["cases"][0]["horizontal"], PUSH - 10e3 * 1.5 * 1.5 / 2.0);
    let n: f64 = WEIGHTS.iter().map(|w| w[0]).sum();
    close(&w["cases"][0]["vertical"], n + 0.9 * (0.5 * 17e3 + 20e3));
    let stem = &w["concrete"][0];
    close(&stem["shear"]["force"], 6e3 * 8.0 - 5e3);
    close(&stem["bending"][0]["moment"], 64e3 - 5e3 / 3.0);
}

/// Coulomb on an inclined back with friction and a slope: the forces of the stem at two heights
/// from an integral over its back face.
#[test]
fn stem_with_an_inclined_back() {
    let mut options = plain();
    let w = &mut options["walls"][0];
    w["stem"] = json!({"height": 4, "top": 0.3, "back_batter": 0.4});
    w["backfill"]["slope"] = json!(0.1);
    w["stem_pressure"] = json!({"method": "coulomb", "wall_friction": 0.3});
    let options = with_concrete(
        options,
        json!({"strength": ["all"], "stem": [{}, {"height": 1.5}]}),
        json!([section("s", 0.5, 1e-3)]),
    );
    let w = wall(&options);
    let batter = math::atan(0.1);
    // Coulomb with the face at `batter` from the vertical, friction 0.3 and slope 0.1.
    let k = {
        let c = math::cos(PHI - batter);
        let root = math::sqrt(
            math::sin(PHI + 0.3) * math::sin(PHI - 0.1)
                / (math::cos(0.3 + batter) * math::cos(0.1 - batter)),
        );
        c * c
            / (math::cos(batter)
                * math::cos(batter)
                * math::cos(0.3 + batter)
                * (1.0 + root)
                * (1.0 + root))
    };
    near(&w["coefficients"]["stem"][0], k, 1e-12);
    let (sin, cos) = math::sin_cos(0.3 + batter);
    for (i, height) in [0.0, 1.5].into_iter().enumerate() {
        let part = &w["concrete"][i];
        let thick = |y: f64| 0.7 - 0.1 * y;
        let middle = thick(height) / 2.0;
        let push = |y: f64| k * 18e3 * (4.0 - y);
        let over = |f: &dyn Fn(f64) -> f64| integrate(height, 4.0, f);
        let weight = |y: f64| 24e3 * thick(y);
        let axial = over(&|y| weight(y) + push(y) * sin);
        // The front face is vertical: x goes from it to the back.
        let moment = over(&|y| {
            push(y) * cos * (y - height) - push(y) * sin * (thick(y) - middle)
                + weight(y) * (middle - thick(y) / 2.0)
        });
        assert_eq!(part["bending"][0]["face"], "back");
        near(&part["bending"][0]["axial"], -axial, 1e-7);
        near(&part["bending"][0]["moment"], moment, 1e-7);
        near(&part["shear"]["force"], over(&|y| push(y) * cos), 1e-7);
    }
}

/// Fewer bars from 1.5 m up: there the section is closer to its strength than at the foot.
#[test]
fn the_cut_bars_govern_above_the_foot() {
    let mut options = with_concrete(
        plain(),
        json!({"strength": ["all"], "service": ["all"], "shear_tension": true,
            "stem": [{"section": "foot", "shear_distance": 0.35}, {"height": 1.5, "section": "half"}]}),
        json!([section("foot", 0.4, 1e-3), section("half", 0.4, 1.5e-4)]),
    );
    let w = wall(&options);
    let [foot, half] = [0, 1].map(|i| &w["concrete"][i]);
    let use_of = |part: &Value| part["bending"][0]["utilization"].as_f64().unwrap();
    assert!(use_of(half) > use_of(foot));
    assert_eq!(half["height"], 1.5);
    let entry = &half["bending"][0];
    // At the section itself, with the tension of its own shear.
    let (moment, shear) = (1e3 * 2.5_f64 * 2.5 * 2.5, 3e3 * 2.5 * 2.5);
    close(&entry["moment"], moment);
    close(&half["shear"]["force"], shear);
    close(&entry["axial"], -0.4 * 2.5 * 24e3);
    let tension = entry["tension"].as_f64().unwrap();
    close(&entry["tension"], 1.5 * (shear - 10e3));
    let same = alone(&options, "half", [tension - 24e3, moment, 0.0]);
    near(
        &entry["utilization"],
        same["strength"]["demands"][0]["utilization"]
            .as_f64()
            .unwrap(),
        1e-9,
    );
    // Service takes the axial force and no tension of the shear.
    let same = alone(&options, "foot", [-0.4 * 4.0 * 24e3, 64e3, 0.0]);
    let state = &same["service"]["demands"][0];
    let most = |list: &Value, key: usize| {
        let list = list.as_array().unwrap().iter();
        list.map(|v| [v, &v["stress"]][key].as_f64().unwrap())
            .fold(0.0, f64::max)
    };
    close(
        &foot["concrete_stress"]["stress"],
        most(&state["concrete_stress"], 0),
    );
    near(
        &foot["steel_stress"]["stress"],
        most(&state["bars"], 1),
        1e-8,
    );
    let width = &state["crack_width"];
    let width = [&width["bar"], &width["face"]].map(|w| w.as_f64().unwrap());
    close(&foot["crack_width"]["width"], width[0].max(width[1]));

    // The struts fan out only at the foot.
    options["walls"][0]["concrete"]["stem"][1]["shear_distance"] = json!(0.3);
    rejected(
        &options,
        "ENG-E-0010",
        "wall W: concrete, stem at 1.5 m: `shear_distance` is only for the foot",
    );
}

#[test]
fn takes_the_least_bars_that_resist() {
    let mut strip = section("s", 0.4, 0.0);
    let option = |area: f64| json!({"area": area, "layout": {"kind": "points", "points": [[-0.25, 0.15], [0.25, 0.15]]}});
    strip["bars"] = json!([{"steel": "s", "options": [option(8e-4), option(1e-4), option(3e-4)]}]);
    let concrete = json!({"strength": ["all"], "stem": [{"section": "s"}]});
    let mut options = with_concrete(plain(), concrete, json!([strip]));
    let stem = wall(&options)["concrete"][0].take();
    assert_eq!(stem["chosen"]["enough"], true);
    assert_eq!(stem["chosen"]["bars"][0]["option"], 2);
    assert!(stem["bending"][0]["utilization"].as_f64().unwrap() <= 1.0);
    // With the least one alone it does not, and the result says it.
    options["concrete_design"]["sections"][0]["bars"][0]["options"] = json!([option(1e-4)]);
    let stem = wall(&options)["concrete"][0].take();
    assert_eq!(stem["chosen"]["enough"], false);
    assert!(stem["bending"][0]["utilization"].as_f64().unwrap() > 1.0);
}

/// Kp = 3 on 1.5 m of soil in front of the base, without its first 0.5 m, and on a key.
#[test]
fn passive_pressure_holds_the_wall_and_bends_its_key() {
    let mut options = plain();
    let w = &mut options["walls"][0];
    w["key"] = json!({"from_toe": 1.0, "width": 0.4, "depth": 0.6});
    w["front"] = json!({"height": 1, "layers": [
            {"thickness": 3, "unit_weight": 18e3, "friction_angle": PHI}],
        "passive": {"pressure": {"method": "rankine"}, "ignored_depth": 0.5, "factor": 0.4}});
    w["soil"] = json!("sand");
    options["soils"] = json!([{"id": "sand", "sliding": {"friction": 0.5}}]);
    options["resistance_factors"] = json!({"sliding": 0.8});
    options["cases"][0]["factors"]["passive"] = json!(1.5);
    let mut options = with_concrete(
        options,
        json!({"strength": ["all"], "toe": {}, "heel": {},
            "key": {"section": "key", "shear_distance": 0.2}}),
        json!([section("key", 0.4, 1e-3)]),
    );
    let w = wall(&options);
    let push = |z: f64| 54e3 * z;
    let base = integrate(0.5, 1.5, push);
    let key = integrate(1.5, 2.1, push);
    let moment = integrate(1.5, 2.1, |z| push(z) * (z - 1.5));
    let n = WEIGHTS.iter().map(|w| w[0]).sum::<f64>() + 0.24 * 24e3 + 0.9 * 18e3;
    near(&w["cases"][0]["passive"], 0.4 * (base + key), 1e-8);
    near(
        &w["sliding"]["resisted"],
        0.8 * (0.5 * n + 0.4 * (base + key)),
        1e-8,
    );
    close(&w["sliding"]["demand"], PUSH);
    // The key stretches its face of the toe, and its moment tips the wall.
    let at = &w["concrete"][2];
    assert_eq!(
        (&at["part"], &at["bending"][0]["face"]),
        (&json!("key"), &json!("front"))
    );
    near(&at["bending"][0]["moment"], 1.5 * moment, 1e-8);
    near(&at["shear"]["force"], 1.5 * integrate(1.7, 2.1, push), 1e-8);
    near(&w["overturning"]["demand"], PUSH * 1.5 + 1.5 * moment, 1e-8);

    // Without the load on the key: the same moment goes out of the base and of the heel, that
    // has none, since the key is under the stem.
    let pressures = |w: &Value| [0, 1].map(|i| w["cases"][0]["pressures"][i].as_f64().unwrap());
    let [toe, heel] = pressures(&w);
    options["cases"][0]["factors"]["passive"] = json!(0);
    let other = wall(&options);
    let [less, more] = pressures(&other);
    let added = 6.0 * 1.5 * moment / (3.4 * 3.4);
    near(&json!(toe - less), added, 1e-7);
    near(&json!(more - heel), added, 1e-7);
    assert_eq!(other["concrete"][2]["bending"], json!([]));
    // Water that pushes back would find no passive pressure behind the toe.
    options["cases"][0]["factors"]["earth"] = json!(-0.1);
    close(&wall(&options)["cases"][0]["passive"], 0.0);
}

/// A typed force, typed pressures and typed coefficients, against each other and by hand.
#[test]
fn a_typed_passive_resistance() {
    let mut options = plain();
    options["walls"][0]["soil"] = json!("sand");
    options["soils"] = json!([{"id": "sand", "sliding": {"friction": 0.5}}]);
    options["resistance_factors"] = json!({"sliding": 0.8});
    options["cases"][0]["factors"]["passive"] = json!(1.5);
    let bare = wall(&options);
    let rubbing = bare["sliding"]["resisted"].as_f64().unwrap();
    options["walls"][0]["passive"] = json!(30e3);
    let typed = wall(&options);
    close(&typed["cases"][0]["passive"], 30e3);
    close(&typed["sliding"]["resisted"], rubbing + 0.8 * 30e3);
    // Nothing else changes, not even with a key.
    for field in ["overturning", "contact", "uplift"] {
        assert_eq!(typed[field], bare[field]);
    }
    options["walls"][0]["key"] = json!({"from_toe": 1.0, "width": 0.4, "depth": 0.6});
    close(&wall(&options)["cases"][0]["passive"], 30e3);
    options["cases"][0]["factors"]["earth"] = json!(-0.1);
    close(&wall(&options)["cases"][0]["passive"], 0.0);
    options["cases"][0]["factors"]["earth"] = json!(1);

    // 18 kN/m³ and K = 1.5 from 0.5 m down to the bottom of the key, at 2.1 m.
    let coefficients = json!({"method": "coefficients", "coefficients": [1.5]});
    let front = |passive: Value| {
        json!({"height": 1, "layers": [{"thickness": 3, "unit_weight": 18e3}],
        "passive": passive})
    };
    let straight = json!([{"top": 0.2, "bottom": 2.1, "at_top": 5400, "at_bottom": 56700}]);
    let both = options.clone();
    options["walls"][0]
        .as_object_mut()
        .unwrap()
        .remove("passive");
    let mut solved = |passive: Value| {
        options["walls"][0]["front"] = front(passive);
        wall(&options)
    };
    let by_coefficient =
        solved(json!({"pressure": coefficients, "ignored_depth": 0.5, "factor": 0.4}));
    let by_pressure = solved(json!({"pressures": straight, "ignored_depth": 0.5, "factor": 0.4}));
    let force = (13.5e3 + 56.7e3) / 2.0 * 1.6;
    for w in [&by_coefficient, &by_pressure] {
        close(&w["cases"][0]["passive"], 0.4 * force);
    }
    for field in ["cases", "sliding", "overturning"] {
        let (a, b) = (&by_coefficient[field], &by_pressure[field]);
        let (a, b) = if field == "cases" {
            (&a[0], &b[0])
        } else {
            (a, b)
        };
        for (name, value) in a.as_object().unwrap() {
            if let Some(value) = value.as_f64() {
                close(&b[name], value);
            }
        }
    }

    let mut wrong = |passive: Value, code: &str, words: &str| {
        options["walls"][0]["front"] = front(passive);
        rejected(&options, code, words);
    };
    let (shape, lost) = ("ENG-E-0010", "ENG-E-0003");
    wrong(
        json!({}),
        lost,
        "front.passive: it needs `pressure` or `pressures`",
    );
    wrong(
        json!({"pressure": coefficients, "pressures": straight}),
        lost,
        "and not both",
    );
    wrong(
        json!({"pressures": [{"top": 0, "bottom": 1, "at_top": 0, "at_bottom": -1}]}),
        shape,
        "pressures: `at_bottom` cannot be negative",
    );
    let mut options = both;
    options["walls"][0]["front"] = front(json!({"pressures": straight}));
    rejected(&options, shape, "`passive` is the whole resistance");
}

/// The key ahead of the face of the stem: its moment also goes through the toe.
#[test]
fn key_under_the_toe() {
    let mut options = plain();
    let w = &mut options["walls"][0];
    w["key"] = json!({"from_toe": 0, "width": 0.4, "depth": 0.6});
    w["front"] = json!({"height": 0, "layers": [
            {"thickness": 3, "unit_weight": 18e3, "friction_angle": PHI}],
        "passive": {"pressure": {"method": "rankine"}}});
    let options = with_concrete(
        options,
        json!({"strength": ["all"], "toe": {}}),
        json!([section("s", 0.4, 1e-3)]),
    );
    let w = wall(&options);
    let [toe, heel] = [0, 1].map(|i| w["cases"][0]["pressures"][i].as_f64().unwrap());
    let ground = |x: f64| toe + (heel - toe) / 3.4 * x - 12e3;
    let key = integrate(0.5, 1.1, |z| 54e3 * z * (z - 0.5));
    let weight = 0.24 * 24e3 * 0.7;
    let moment = integrate(0.0, 0.9, |x| ground(x) * (0.9 - x)) - weight - key;
    near(&w["concrete"][0]["bending"][0]["moment"], moment, 1e-7);
}

/// Strip under an inclined and eccentric load, by the published formulas of Meyerhof and Vesic
/// without cohesion.
#[test]
fn bearing_is_that_of_a_strip() {
    let mut options = plain();
    let w = &mut options["walls"][0];
    w["soil"] = json!("sand");
    w["depth"] = json!(0.5);
    w["overburden"] = json!(9e3);
    options["soils"] = json!([{"id": "sand", "pressure": 100e3, "bearing": {
        "methods": ["meyerhof", "vesic"], "cohesion": 0, "friction_angle": 0.6,
        "unit_weight": 18e3}}]);
    options["resistance_factors"] = json!({"bearing": 0.5});
    let w = wall(&options);
    let case = &w["cases"][0];
    let [n, h, x] = ["vertical", "horizontal", "from_toe"].map(|k| case[k].as_f64().unwrap());
    let width = 2.0 * x;
    let tan = math::tan(0.6);
    let kp = (1.0 + math::sin(0.6)) / (1.0 - math::sin(0.6));
    let nq = math::exp(std::f64::consts::PI * tan) * kp;
    let slant = math::atan(h / n);
    let lean = 1.0 - slant / std::f64::consts::FRAC_PI_2;
    let deep = 1.0 + 0.1 * math::sqrt(kp) * 0.5 / width;
    let meyerhof = 9e3 * nq * deep * lean * lean
        + 0.5
            * 18e3
            * width
            * (nq - 1.0)
            * math::tan(1.4 * 0.6)
            * deep
            * (1.0 - slant / 0.6)
            * (1.0 - slant / 0.6);
    let ratio = 1.0 - h / n;
    let vesic = 9e3
        * nq
        * ratio
        * ratio
        * (1.0 + 2.0 * tan * (1.0 - math::sin(0.6)) * (1.0 - math::sin(0.6)) * 0.5 / 3.4)
        + 0.5 * 18e3 * width * 2.0 * (nq + 1.0) * tan * ratio * ratio * ratio;
    for (found, expected) in w["bearing"]
        .as_array()
        .unwrap()
        .iter()
        .zip([meyerhof, vesic])
    {
        near(&found["area"], width, 1e-9);
        // The formulas of the shape tend to 1 with the length of the wall.
        near(
            &json!(found["pressure"].as_f64().unwrap() / expected),
            1.0,
            0.03,
        );
        let resisted = 0.5 * found["pressure"].as_f64().unwrap() * width;
        close(&found["resisted"], resisted);
        close(&found["utilization"], n / resisted);
    }
    let pressure = w["pressure"]["pressure"].as_f64().unwrap();
    close(&w["pressure"]["utilization"], pressure / 100e3);
}

/// Appendix A of the USACE report on cantilever walls (ADA408335), as in
/// `engine-geo/tests/retaining.rs`: 20 ft, φ' mobilized 25°, 125 pcf, and concrete of 150 pcf.
#[test]
fn published_example() {
    const FT: f64 = 0.3048;
    const LB: f64 = 4.448_221_615_260_5;
    let pcf = LB / (FT * FT * FT);
    let options = json!({
        "walls": [{"id": "A", "toe": 3.0 * FT, "heel": 8.0 * FT, "base_thickness": 2.0 * FT,
            "stem": {"height": 18.0 * FT, "top": 1.5 * FT, "front_batter": 0.5 * FT},
            "unit_weight": 150.0 * pcf,
            "backfill": {"height": 18.0 * FT, "layers": [{"thickness": 20.0 * FT,
                "unit_weight": 125.0 * pcf, "friction_angle": 25_f64.to_radians()}]},
            "plane_pressure": {"method": "rankine"}, "strength": ["still"]}],
        "cases": [{"id": "still",
            "factors": {"concrete": 1, "heel_soil": 1, "earth": 1}}]});
    let w = wall(&options);
    let case = &w["cases"][0];
    near(
        &json!(case["vertical"].as_f64().unwrap() / (LB / FT)),
        26_625.0,
        1e-9,
    );
    let horizontal = case["horizontal"].as_f64().unwrap() / (LB / FT);
    assert!((horizontal / 10_137.5 - 1.0).abs() < 1.5e-3, "{horizontal}");
    let tipping = w["overturning"]["demand"].as_f64().unwrap() / LB;
    assert!((tipping / 67_583.0 - 1.0).abs() < 1.5e-3, "{tipping}");
    close(&w["overturning"]["resisted"], 206_812.5 * LB);
    // 206 812.5 less 67 583, over the weight.
    let from_toe = case["from_toe"].as_f64().unwrap() / FT;
    assert!((from_toe / 5.229 - 1.0).abs() < 1e-3, "{from_toe}");
}

#[test]
fn an_earthquake_adds_mononobe_okabe() {
    let mut options = plain();
    let w = &mut options["walls"][0];
    w["plane_pressure"] = json!({"method": "coulomb", "wall_friction": 0.2});
    w["seismic"] = json!({"horizontal": 0.2, "vertical": 0.1, "height_ratio": 0.6, "inertia": 0});
    options["cases"][0]["factors"]["earth"] = json!(0);
    let w = wall(&options);
    let theta = math::atan(0.2 / 0.9);
    let c = math::cos(PHI - theta);
    let lean = math::cos(0.2 + theta);
    let root = math::sqrt(math::sin(PHI + 0.2) * math::sin(PHI - theta) / lean);
    let k = c * c / (math::cos(theta) * lean * (1.0 + root) * (1.0 + root));
    let still = w["coefficients"]["plane"][0].as_f64().unwrap();
    let added = 0.9 * k - still;
    near(&w["coefficients"]["plane_increments"][0], added, 1e-12);
    let force = added * 18e3 * 4.5 * 4.5 / 2.0;
    near(&w["cases"][0]["horizontal"], force * math::cos(0.2), 1e-8);
    near(
        &w["overturning"]["demand"],
        force * math::cos(0.2) * 0.6 * 4.5,
        1e-8,
    );
}

#[test]
fn says_what_it_does_not_compare() {
    let mut options = with_concrete(
        plain(),
        json!({"strength": ["all"], "stem": [{"section": "s"}], "toe": {}}),
        json!([section("s", 0.4, 1e-3)]),
    );
    let web = &mut options["concrete_design"]["sections"][0];
    web.as_object_mut().unwrap().remove("shear");
    let w = &mut options["walls"][0];
    w["front"] = json!({"height": 0, "layers": [
            {"thickness": 1, "unit_weight": 18e3, "friction_angle": 0.5}],
        "passive": {"pressure": {"method": "coulomb", "wall_friction": 0.2}}});
    let input = document(&options);
    let found = outcome(&input, Status::Warning);
    let causes: Vec<_> = found["diagnostics"].as_array().unwrap().iter().collect();
    assert_eq!(causes[0]["code"], "API-W-PASSIVE-FRICTION");
    assert_eq!(causes[1]["code"], "API-W-UNCHECKED-WALL");
    let text = causes[1]["cause"].as_str().unwrap();
    for words in [
        "Wall W: not compared: sliding",
        "strength of the ground",
        "the shear of the stem at 0 m, without `shear` along z in section s",
        "the toe, without `section`",
        "the heel, which is not in `concrete`",
    ] {
        assert!(text.contains(words), "{text}");
    }
    assert_eq!(validate(&input.to_string()).unwrap().len(), 2);
    options["walls"][0]["front"]["passive"]["pressure"]["wall_friction"] = json!(0.16);
    let found = outcome(&document(&options), Status::Warning);
    assert_eq!(found["diagnostics"].as_array().unwrap().len(), 1);
}

/// In N and mm: N/mm, MPa, and N·mm/mm.
#[test]
fn units_of_the_facade() {
    let mut s = Structure::space().with_units(UnitSystem::NewtonMillimeter);
    s.allow_experimental();
    let found = s.run(fixture()["analyses"][0].take()).unwrap();
    let si = outcome(&fixture(), Status::Ok);
    let (wall, plain) = (&found.retaining_walls[0], &si["retaining_walls"][0]);
    let same = |actual: f64, size: f64, value: &Value| {
        near(&json!(actual * size), value.as_f64().unwrap(), 1e-12);
    };
    let (case, plain_case) = (&wall.cases[1], &plain["cases"][1]);
    same(case.vertical, 1e3, &plain_case["vertical"]);
    same(case.from_toe.unwrap(), 1e-3, &plain_case["from_toe"]);
    same(case.pressures.unwrap()[0], 1e6, &plain_case["pressures"][0]);
    let sliding = wall.sliding.as_ref().unwrap();
    same(sliding.resisted, 1e3, &plain["sliding"]["resisted"]);
    let tipping = wall.overturning.as_ref().unwrap();
    same(tipping.demand, 1.0, &plain["overturning"]["demand"]);
    same(wall.bearing[0].demand, 1e3, &plain["bearing"][0]["demand"]);
    same(wall.bearing[0].area, 1e-3, &plain["bearing"][0]["area"]);
    let (part, plain) = (&wall.concrete[0], &plain["concrete"][0]);
    same(part.bending[0].moment, 1.0, &plain["bending"][0]["moment"]);
    same(part.bending[0].axial, 1e3, &plain["bending"][0]["axial"]);
    let steel = part.steel_stress.as_ref().unwrap();
    same(steel.stress, 1e6, &plain["steel_stress"]["stress"]);
    let area = part.chosen.as_ref().unwrap().bar_area;
    same(area, 1e-6, &plain["chosen"]["bar_area"]);
    assert!(wall.unstable.is_empty());
}

#[test]
fn errors_name_the_wall_and_the_field() {
    let bad = |path: &str, value: Value, code: &str, words: &str| {
        let mut options = with_concrete(
            plain(),
            json!({"strength": ["all"], "stem": [{"section": "s"}]}),
            json!([section("s", 0.4, 1e-3)]),
        );
        let at = path.rsplit_once('/').unwrap();
        options.pointer_mut(at.0).unwrap()[at.1] = value;
        rejected(&options, code, words);
    };
    let (shape, lost) = ("ENG-E-0010", "ENG-E-0003");
    let layer = json!([{"thickness": 1, "unit_weight": 18e3, "friction_angle": PHI}]);
    for (path, value, code, words) in [
        (
            "/walls/0/toe",
            json!(-1),
            shape,
            "wall W: `toe` cannot be negative",
        ),
        (
            "/walls/0/stem/top",
            json!(0),
            shape,
            "wall W: `stem.top` must be strictly positive",
        ),
        (
            "/walls/0/backfill/height",
            json!(5),
            shape,
            "wall W: backfill: Retaining wall: the fill",
        ),
        (
            "/walls/0/backfill/layers",
            layer,
            shape,
            "wall W: backfill: the layers are 1 m thick and must reach 4.5 m",
        ),
        (
            "/walls/0/backfill/layers",
            json!([{"thickness": 6, "unit_weight": 18e3}]),
            lost,
            "wall W: plane_pressure: layer 1: `friction_angle` is missing",
        ),
        (
            "/walls/0/backfill/water_depth",
            json!(1),
            lost,
            "wall W: backfill: `water_unit_weight`",
        ),
        (
            "/walls/0/plane_pressure/method",
            json!("jaky"),
            shape,
            "plane_pressure: method jaky",
        ),
        (
            "/walls/0/plane_pressure/method",
            json!("coulomb"),
            lost,
            "`wall_friction` is missing",
        ),
        (
            "/walls/0/plane_pressure/method",
            json!("coefficients"),
            shape,
            "one value per layer",
        ),
        (
            "/walls/0/plane_pressure/wall_friction",
            json!(0.1),
            shape,
            "is for coulomb",
        ),
        (
            "/walls/0/stem_pressure",
            json!({"method": "coefficients", "coefficients": [0.3, 0.3]}),
            shape,
            "wall W: stem_pressure: `coefficients` needs one value per layer",
        ),
        (
            "/walls/0/seismic",
            json!({"horizontal": 0.1, "height_ratio": 0.9}),
            shape,
            "wall W: seismic: `height_ratio` must be between 1/3 and 2/3",
        ),
        (
            "/walls/0/strength",
            json!(["none"]),
            lost,
            "wall W: no case or combination is called none",
        ),
        (
            "/walls/0/soil",
            json!("clay"),
            lost,
            "wall W: soil clay is missing",
        ),
        (
            "/cases/0/factors",
            json!({"concrete": 1, "earth": 1}),
            lost,
            "wall W: case all has no factor `heel_soil`",
        ),
        ("/walls/0/concrete/service", json!(["all"]), shape, ""),
        (
            "/walls/0/concrete/stem",
            json!([]),
            shape,
            "`concrete` needs `stem`",
        ),
        (
            "/walls/0/concrete/stem",
            json!([{}, {}]),
            shape,
            "stem at 0 m: it appears twice",
        ),
        (
            "/walls/0/concrete/stem",
            json!([{"height": 4}]),
            shape,
            "below its top",
        ),
        (
            "/walls/0/concrete/stem",
            json!([{"section": "t"}]),
            lost,
            "section t is missing",
        ),
        (
            "/walls/0/concrete/key",
            json!({}),
            shape,
            "concrete, key: it needs the `key`",
        ),
        (
            "/walls/0/stem/top",
            json!(0.2),
            shape,
            "section s is 0.400 m thick along z, and the wall there, 0.200 m",
        ),
        (
            "/soils",
            json!([{"id": "a", "bearing": {"methods": ["terzaghi"], "cohesion": 0,
            "friction_angle": 0.5, "unit_weight": 18e3}}]),
            shape,
            "soil a: terzaghi does not cover the inclined load",
        ),
        ("/concrete_design/slabs", json!([]), "API-E-INPUT", ""),
    ] {
        if !words.is_empty() {
            bad(path, value, code, words);
        }
    }
    // It needs the opt-in and no structure.
    let mut input = document(&plain());
    input["options"]["allow_experimental"] = json!(false);
    outcome(&input, Status::Invalid);
    let mut input = document(&plain());
    input["cases"] = json!([{"name": "G", "loads": []}]);
    let found = outcome(&input, Status::Invalid);
    assert!(
        found.to_string().contains("empty structural model"),
        "{found}"
    );
}

/// The fixture has every field; its walls stand and their chosen bars resist.
#[test]
fn the_fixture_resists() {
    let found = outcome(&fixture(), Status::Ok);
    // The last wall holds clay with a crack full of water.
    let ka = {
        let sin = math::sin(0.42);
        (1.0 - sin) / (1.0 + sin)
    };
    let crack = 12e3 / (18e3 * math::sqrt(ka));
    let push = ka * 18e3 * (3.4 - crack) * (3.4 - crack) / 2.0 + 9.81e3 * crack * crack / 2.0;
    near(
        &found["retaining_walls"][2]["cases"][0]["horizontal"],
        push,
        1e-9,
    );
    for wall in found["retaining_walls"].as_array().unwrap() {
        assert!(wall.get("unstable").is_none(), "{wall}");
        let sliding = wall["sliding"]["utilization"].as_f64().unwrap();
        assert!(sliding <= 1.0, "{wall}");
        for part in wall["concrete"].as_array().into_iter().flatten() {
            assert_eq!(part["chosen"]["enough"], true, "{part}");
            assert!(
                part["shear"]["utilization"].as_f64().unwrap() <= 1.0,
                "{part}"
            );
        }
    }
}

const NEW: &str = include_str!("../fixtures/input/valid/gravity-walls.json");

/// `plain` with a load on the top and the force of ties, 1 in its case unless told.
fn with_more_factors(mut options: Value) -> Value {
    for name in ["top_load", "tie"] {
        options["cases"][0]["factors"][name] = json!(1.0);
    }
    options
}

/// Three courses of gabions, with the soil on their steps: the joint over the first, by hand.
#[test]
fn a_joint_between_gabions() {
    let mut options = plain();
    let w = &mut options["walls"][0];
    w.as_object_mut().unwrap().remove("stem");
    w["toe"] = json!(0.5);
    w["heel"] = json!(0.3);
    w["backfill"]["height"] = json!(3);
    w["courses"] = json!([{"height": 1, "width": 2}, {"height": 1, "width": 1.5, "setback": 0.2},
        {"height": 1, "width": 1, "setback": 0.2, "unit_weight": 15e3}]);
    w["unit_weight"] = json!(16e3);
    w["joints"] = json!([{"height": 1, "friction": 0.7, "compression": 200e3}]);
    let found = wall(&options);
    let joint = &found["joints"][0];
    let n = 24e3 + 15e3 + 0.3 * 18e3;
    let m = 15e3 * 0.05 - 5.4e3 * 0.6 + 6e3 * 8.0 / 6.0;
    let most = n / 1.5 + 6.0 * m / 2.25;
    close(&joint["thickness"], 1.5);
    close(&joint["eccentricity"]["eccentricity"], m / n);
    close(&joint["eccentricity"]["length"], 1.5);
    close(&joint["compression"]["stress"], most);
    close(&joint["compression"]["utilization"], most / 200e3);
    close(&joint["shear"]["demand"], 12e3);
    close(&joint["shear"]["resisted"], 0.7 * n);
    // Without soil on the steps the force leaves the middle third, and the section opens or pulls.
    options["cases"][0]["factors"]["heel_soil"] = json!(0);
    options["cases"][0]["factors"]["earth"] = json!(2);
    let (n, m) = (39e3, 750.0 + 16e3);
    let edge = 0.75 - m / n;
    let joint = &wall(&options)["joints"][0];
    close(&joint["eccentricity"]["length"], 3.0 * edge);
    close(&joint["compression"]["stress"], 2.0 * n / (3.0 * edge));
    options["walls"][0]["joints"][0]["tension"] = json!(50e3);
    let joint = &wall(&options)["joints"][0];
    close(&joint["tension"]["stress"], 6.0 * m / 2.25 - n / 1.5);
    close(&joint["compression"]["stress"], 6.0 * m / 2.25 + n / 1.5);
    options["walls"][0]["stem"] = json!({"height": 3, "top": 1});
    rejected(&options, "ENG-E-0003", "`stem` or `courses`, and not both");
}

/// A tie of 40 kN/m, 30° below the horizontal at 3 m, and 25 kN/m on the top toward the soil.
#[test]
fn a_tie_and_a_load_on_the_top() {
    let mut options = with_more_factors(with_concrete(
        plain(),
        json!({"strength": ["all"], "stem": [{}]}),
        json!([section("s", 0.4, 1e-3)]),
    ));
    options["walls"][0]["ties"] = json!([{"height": 3, "inclination": PHI, "force": 40e3}]);
    options["walls"][0]["top_load"] = json!({"force": 25e3, "eccentricity": -0.1});
    options["walls"][0]["breakdown"] = json!(true);
    let w = wall(&options);
    let along = 20e3 * math::sqrt(3.0);
    let n: f64 = WEIGHTS.iter().map(|w| w[0]).sum::<f64>() + 45e3;
    let holds: f64 = WEIGHTS.iter().map(|w| w[0] * w[1]).sum::<f64>() + 25e3 * 1.2 + 20e3 * 0.9;
    let case = &w["cases"][0];
    close(&case["vertical"], n);
    close(&case["horizontal"], PUSH - along);
    close(&case["from_toe"], (holds - PUSH * 1.5 + along * 3.5) / n);
    let moment = 64e3 - along * 3.0 + 20e3 * 0.2 - 25e3 * 0.1;
    let stem = &w["concrete"][0]["bending"][0];
    assert_eq!(stem["face"], "front");
    close(&stem["moment"], -moment);
    close(&stem["axial"], -WEIGHTS[1][0] - 45e3);
    let base = w["breakdown"]["base"].as_array().unwrap();
    let tie = base.iter().find(|a| a["action"] == "tie").unwrap();
    close(&tie["horizontal"], -along);
    options["cases"][0]["factors"]
        .as_object_mut()
        .unwrap()
        .remove("tie");
    rejected(&options, "ENG-E-0003", "case all has no factor `tie`");
}

/// Counterforts of 0.4 m each 3 m, triangular from the top to the tip of the heel.
#[test]
fn forces_of_a_counterfort() {
    let mut options = plain();
    options["walls"][0]["counterforts"] =
        json!({"spacing": 3, "thickness": 0.4, "poisson": 0.2, "heights": [0, 1]});
    let w = wall(&options);
    let found = &w["counterforts"];
    // The triangle weighs 24 instead of the 18 of the soil whose place it takes.
    let more = 0.4 * (2.1 * 4.0 / 2.0) / 3.0 * 6e3;
    let n = WEIGHTS.iter().map(|w| w[0]).sum::<f64>() + more;
    close(&w["cases"][0]["vertical"], n);
    let [foot, up] = [0, 1].map(|i| &found["sections"][i]);
    close(&foot["depth"], 2.5);
    close(&foot["shear"], 3.0 * 48e3);
    close(&up["shear"], 3.0 * 27e3);
    near(&up["pull"], 2.6 * 18e3, 1e-6);
    // The heel hangs from the counterfort with what its load has over the ground, most at its tip.
    let heel = w["cases"][0]["pressures"][1].as_f64().unwrap();
    let toe = w["cases"][0]["pressures"][0].as_f64().unwrap();
    let from = 3.4 - 1.3 - found["heel_pull"]["from_stem"].as_f64().unwrap();
    let ground = heel + (toe - heel) * from / 3.4;
    near(&found["heel_pull"]["pull"], 2.6 * (84e3 - ground), 1e-6);
    let faces = |slab: &str| -> Vec<Value> {
        let all = found[slab].as_array().unwrap();
        all.iter().map(|m| json!([m["place"], m["face"]])).collect()
    };
    let expected = |held: &str, free: &str| {
        [
            ("counterfort", held),
            ("middle", free),
            ("foot", held),
            ("along", free),
        ]
        .map(|(place, face)| json!([place, face]))
    };
    assert_eq!(faces("stem"), expected("back", "front"));
    assert_eq!(faces("heel"), expected("top", "bottom"));
    options["walls"][0]["ties"] = json!([{"height": 3, "force": 1e3}]);
    options = with_more_factors(options);
    rejected(&options, "ENG-E-0010", "do not take the point forces");
}

/// Five geogrids 4.2 m long in 6 m of sand with φ = 34° and 20 kN/m³ behind panels of 0.15 m.
fn geogrids() -> Value {
    let mut options = plain();
    let w = &mut options["walls"][0];
    for (key, value) in [
        ("toe", json!(0)),
        ("heel", json!(4.2)),
        ("base_thickness", json!(0)),
        ("stem", json!({"height": 6, "top": 0.15})),
    ] {
        w[key] = value;
    }
    w["backfill"]["height"] = json!(6);
    w["backfill"]["surcharge"] = json!(12e3);
    let layer = |depth: f64| {
        json!({"depth": depth, "strength": 30e3,
            "connection": 25e3, "pullout": [0.9, 0.9]})
    };
    let layers = [0.6, 1.8, 3.0, 4.2, 5.4].map(layer);
    w["reinforcement"] = json!({"unit_weight": 20e3, "friction_angle": 34.0_f64.to_radians(),
        "kind": "extensible", "method": "simplified", "stress_ratio": [1, 1],
        "strength": ["all"], "layers": layers});
    options["cases"][0]["factors"]["heel_soil"] = json!(1.35);
    options["cases"][0]["factors"]["surcharge_weight"] = json!(1.75);
    options
}

#[test]
fn layers_of_reinforced_soil() {
    let mut options = geogrids();
    let w = wall(&options);
    let run = math::tan(28.0_f64.to_radians());
    let ka = run * run;
    let layer = &w["reinforcement"]["layers"][2];
    let (active, embedded) = (3.0 * run, 4.2 - 3.0 * run);
    close(&layer["active_length"], active);
    close(&layer["embedded_length"], embedded);
    let pull = ka * (1.35 * 60e3 + 1.75 * 12e3) * 1.2;
    close(&layer["tension"]["demand"], pull);
    close(&layer["tension"]["utilization"], pull / 30e3);
    close(&layer["connection"]["utilization"], pull / 25e3);
    close(&layer["pullout"]["resisted"], 0.9 * 60e3 * embedded);
    // As a block: the facing, the sand and its load against 18 kN/m³ and Ka = 1/3.
    let loads = [
        [0.15 * 6.0 * 24e3, 0.075],
        [1.35 * 4.2 * 120e3, 2.25],
        [1.75 * 4.2 * 12e3, 2.25],
    ];
    let n: f64 = loads.iter().map(|l| l[0]).sum();
    let holds: f64 = loads.iter().map(|l| l[0] * l[1]).sum();
    let x = (holds - 6e3 * 36.0 - 4e3 * 18.0) / n;
    close(&w["cases"][0]["vertical"], n);
    close(&w["cases"][0]["horizontal"], 108e3 + 24e3);
    close(&w["cases"][0]["from_toe"], x);
    close(&w["reinforcement"]["base"]["pressure"], n / (2.0 * x));

    // The earthquake adds the inertia of the wedge, shared, and weakens the pullout.
    let own = &mut options["walls"][0];
    own["seismic"] = json!({"horizontal": 0.1, "height_ratio": 0.5});
    rejected(&options, "ENG-E-0003", "`seismic_pullout` is missing");
    options["walls"][0]["reinforcement"]["seismic_pullout"] = json!(0.8);
    let layer = wall(&options)["reinforcement"]["layers"][2].take();
    let shaken = pull + 0.1 * 20e3 * 18.0 * run / 5.0;
    close(&layer["tension"]["demand"], shaken);
    close(&layer["pullout"]["resisted"], 0.72 * 60e3 * embedded);

    // A layer that does not reach the soil that holds it.
    let own = &mut options["walls"][0];
    own["reinforcement"]["layers"][0]["length"] = json!(2);
    assert_eq!(wall(&options)["unstable"], json!(["all"]));
}

/// Steel strips, whose coefficient falls from 1.7 to 1.2 of the active one in 6 m, with the tilt
/// that the thrust above each of them gives.
#[test]
fn strips_in_a_coherent_mass() {
    let mut options = geogrids();
    let own = &mut options["walls"][0]["reinforcement"];
    own["kind"] = json!("inextensible");
    own["method"] = json!("coherent_gravity");
    own["stress_ratio"] = json!([1.7, 1.2]);
    rejected(&options, "ENG-E-0003", "`transition_depth` is missing");
    options["walls"][0]["reinforcement"]["transition_depth"] = json!(6);
    let w = wall(&options);
    let layer = &w["reinforcement"]["layers"][3];
    let k = (1.7 - 0.5 * 0.7) * math::powi(math::tan(28.0_f64.to_radians()), 2);
    let force = (1.35 * 84e3 + 21e3) * 4.2;
    let moment = 6e3 * math::powi(4.2, 3) / 6.0 + 4e3 * 4.2 * 4.2 / 2.0;
    let stress = force / (4.2 - 2.0 * moment / force);
    close(&layer["coefficient"], k);
    close(&layer["active_length"], 0.6 * 1.8);
    close(&layer["tension"]["demand"], k * stress * 1.2);
}

/// Wall of 4 m fixed at its foot and held at its top by a floor of 20 kN/m, 0.1 m off its middle;
/// a triangle of 36 kPa: wL/10, wL²/15, and the couple M, of which the foot takes half.
fn held() -> Value {
    json!({
        "propped_walls": [{"id": "B", "pieces": [{"height": 4, "thickness": 0.3}],
            "unit_weight": 24e3, "foot": "fixed",
            "supports": [{"depth": 0, "load": 20e3, "eccentricity": 0.1}],
            "backfill": {"layers": [
                {"thickness": 5, "unit_weight": 18e3, "friction_angle": PHI}]},
            "pressure": {"method": "at_rest"},
            "footing": {"front": 1, "back": 0.5, "thickness": 0.5},
            "soil": "s", "strength": ["all"],
            "concrete": {"strength": ["all"], "sections": [{"depth": 4, "shear_distance": 1}]}}],
        "cases": [{"id": "all", "factors": factors([1.0; 11])}],
        "soils": [{"id": "s", "pressure": 300e3, "sliding": {"friction": 0.6, "adhesion": 0}}]
    })
}

fn propped(options: &Value) -> Value {
    outcome(&document(options), Status::Warning)["propped_walls"][0].take()
}

#[test]
fn a_basement_wall_and_its_strip() {
    let options = with_more_factors(held());
    let w = propped(&options);
    let case = &w["cases"][0];
    close(&w["coefficients"][0], 0.5);
    let (top, foot, moment) = (14.4e3 + 750.0, 57.6e3 - 750.0, 38.4e3 - 1e3);
    close(&case["supports"][0]["reaction"], top);
    close(&case["foot"]["horizontal"], foot);
    close(&case["foot"]["moment"], moment);
    close(&case["foot"]["vertical"], 48.8e3);
    close(&case["spans"][0]["back"]["moment"], moment);
    // Shear 1 m above the foot: the triangle leaves 9 kPa·3 m/2 of its 27 kPa.
    let near_foot = &w["concrete"][0];
    assert_eq!(near_foot["part"], "wall");
    assert_eq!(near_foot["bending"][0]["face"], "back");
    close(&near_foot["shear"]["force"], 27e3 * 1.5 - top);
    let n = 48.8e3 + 21.6e3 + 36e3;
    let holds = 48.8e3 * 1.15 + 21.6e3 * 0.9 + 36e3 * 1.55;
    let x = (holds - moment - foot * 0.5) / n;
    close(&case["footing"]["vertical"], n);
    close(&case["footing"]["from_front"], x);
    let most = n / 1.8 * (1.0 + 6.0 * (0.9 - x) / 1.8);
    close(&w["pressure"]["pressure"], most);
    close(&w["pressure"]["utilization"], most / 300e3);
    close(&w["sliding"]["demand"], foot);
    close(&w["sliding"]["resisted"], 0.6 * n);
}

/// Every method of the earthquake, with the whole force that its author gives and the inertia of
/// the wall; and halfway between the active and the at-rest pressure.
#[test]
fn a_basement_with_an_earthquake() {
    let mut options = with_more_factors(held());
    let w = &mut options["propped_walls"][0];
    w["pressure"] = json!({"method": "intermediate", "rest_share": 0.5});
    w["seismic"] = json!({"horizontal": 0.2, "height_ratio": 0.6, "methods":
        ["wood", "seed_whitman", "candia_sitar", "mononobe_okabe"]});
    let w = propped(&options);
    let share = (0.5 + 1.0 / 3.0) / 2.0;
    close(&w["coefficients"][0], share);
    let still = share * 18e3 * 8.0 + 0.2 * 24e3 * 0.3 * 4.0;
    // tan θ = 0.2 and Kae = cos²(φ − θ) / (cos θ·cos θ·(1 + √(sin φ·sin(φ − θ)/cos θ))²).
    let theta = math::atan2(0.2, 1.0);
    let root = math::sqrt(0.5 * math::sin(PHI - theta) / math::cos(theta));
    let kae = math::powi(math::cos(PHI - theta) / math::cos(theta) / (1.0 + root), 2);
    let whole = 0.2 * 18e3 * 16.0;
    let more = [
        whole,
        0.375 * whole,
        0.34 * whole,
        (kae - 1.0 / 3.0) * 18e3 * 8.0,
    ];
    let cases = w["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 4);
    for (case, more) in cases.iter().zip(more) {
        let sum = case["supports"][0]["reaction"].as_f64().unwrap()
            + case["foot"]["horizontal"].as_f64().unwrap();
        near(&json!(sum), still + more, 1e-9);
    }
    options["propped_walls"][0]["seismic"]["methods"] = json!(["ostadan"]);
    rejected(&options, "ENG-E-0003", "`spectral` is missing");
    let w = options["propped_walls"][0].as_object_mut().unwrap();
    w.remove("seismic");
    w["backfill"]["water_depth"] = json!(2);
    w["backfill"]["layers"][0]["saturated_unit_weight"] = json!(20e3);
    w.insert("water_unit_weight".into(), json!(9810));
    rejected(&options, "ENG-E-0003", "`uplift` is missing");
}

/// With the whole push of the earthquake the strip tips; with a third of it, it does not. The case
/// falls, so its pressure with the second method is not the one of a wall that stands.
#[test]
fn a_basement_that_tips_with_one_method_does_not_stand_with_the_other() {
    let mut options = with_more_factors(held());
    let mut calm = options["cases"][0].clone();
    calm["id"] = json!("calm");
    calm["factors"]["seismic"] = json!(0);
    calm["factors"]["inertia"] = json!(0);
    options["cases"].as_array_mut().unwrap().push(calm);
    let w = &mut options["propped_walls"][0];
    w["strength"] = json!(["all", "calm"]);
    w["seismic"] = json!({"horizontal": 0.3, "height_ratio": 0.5,
        "methods": ["wood", "candia_sitar"]});
    let w = propped(&options);
    let pressed = |i: usize| w["cases"][i]["footing"].get("pressures").is_some();
    assert!(!pressed(0) && pressed(1));
    assert_eq!(w["unstable"], json!(["all"]));
    // That of the wall without an earthquake.
    assert_eq!(w["pressure"]["from"], "calm");
    let n = 48.8e3 + 21.6e3 + 36e3;
    let holds = 48.8e3 * 1.15 + 21.6e3 * 0.9 + 36e3 * 1.55;
    let x = (holds - 37.4e3 - 56.85e3 * 0.5) / n;
    close(
        &w["pressure"]["pressure"],
        n / 1.8 * (1.0 + 6.0 * (0.9 - x) / 1.8),
    );
}

/// The example in N and mm.
#[test]
fn units_of_the_new_walls() {
    let input: Value = serde_json::from_str(NEW).unwrap();
    let si = outcome(&input, Status::Warning);
    let mut s = Structure::space().with_units(UnitSystem::NewtonMillimeter);
    s.allow_experimental();
    let found = s.run(input["analyses"][0].clone()).unwrap();
    let same = |actual: f64, size: f64, value: &Value| {
        near(&json!(actual * size), value.as_f64().unwrap(), 1e-12);
    };
    let [gabions, _, held, _] = [0, 1, 2, 3].map(|i| &found.retaining_walls[i]);
    let plain = &si["retaining_walls"][0]["joints"][0];
    let joint = &gabions.joints[0];
    let pressed = joint.compression.as_ref().unwrap();
    same(pressed.stress, 1e6, &plain["compression"]["stress"]);
    same(joint.thickness, 1e-3, &plain["thickness"]);
    let sheared = joint.shear.as_ref().unwrap();
    same(sheared.demand, 1e3, &plain["shear"]["demand"]);
    let plain = &si["retaining_walls"][2]["counterforts"];
    let held = held.counterforts.as_ref().unwrap();
    same(held.stem[0].moment, 1.0, &plain["stem"][0]["moment"]);
    let up = held.stem[0].height.unwrap();
    same(up, 1e-3, &plain["stem"][0]["height"]);
    same(
        held.sections[0].moment,
        1e-3,
        &plain["sections"][0]["moment"],
    );
    same(held.sections[0].pull, 1e3, &plain["sections"][0]["pull"]);
    let (wall, plain) = (&found.propped_walls[0], &si["propped_walls"][0]);
    let (case, plain_case) = (&wall.cases[0], &plain["cases"][0]);
    let reaction = &plain_case["supports"][1]["reaction"];
    same(case.supports[1].reaction, 1e3, reaction);
    let span = &plain_case["spans"][1];
    same(case.spans[1].front.moment, 1.0, &span["front"]["moment"]);
    same(case.spans[1].front.depth, 1e-3, &span["front"]["depth"]);
    same(case.spans[1].shear.force, 1e3, &span["shear"]["force"]);
    let ground = wall.pressure.as_ref().unwrap();
    same(ground.pressure, 1e6, &plain["pressure"]["pressure"]);
    let part = &wall.concrete[1];
    same(part.depth.unwrap(), 1e-3, &plain["concrete"][1]["depth"]);
    assert_eq!(wall.cases.len(), 6);
}
