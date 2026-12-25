//! `walls` of `concrete_design` against members with the same section and against equilibrium
//! by hand; see `provenance/ENG-SEC-008.md`.
use engine_api::{run, CancelToken, ConcreteWall, Results, Structure};
use engine_core::math;
use engine_core::units::UnitSystem;
use engine_core::Dof;
use serde_json::{json, Value};

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-8 * expected.abs().max(1e-6),
        "{actual} is not {expected}"
    );
}

/// L-shaped wall in the axes of its own drawing, with its corner at the origin.
const OUTLINE: [[f64; 2]; 6] = [
    [0.0, 0.0],
    [2.4, 0.0],
    [2.4, 0.3],
    [0.3, 0.3],
    [0.3, 1.5],
    [0.0, 1.5],
];
/// Centroid of its two rectangles.
const CENTROID: [f64; 2] = [
    (0.72 * 1.2 + 0.36 * 0.15) / 1.08,
    (0.72 * 0.15 + 0.36 * 0.9) / 1.08,
];

fn section(id: &str, centered: bool) -> Value {
    let bars = [[2.3, 0.15], [0.15, 0.15], [0.15, 1.4], [1.2, 0.15]];
    let web = |id: &str, width: f64, arm: f64| {
        json!({"id": id, "width": width, "lever_arm": arm, "concrete": 2e5, "strut_stress": 9e6,
            "strut_cot": 1.0, "torsion": {"thickness": 0.1, "longitudinal_area": 4e-3,
                "longitudinal_strength": 420e6},
            "stirrups": {"area": 157e-6, "legs": 2, "spacing": 0.2, "strength": 420e6}})
    };
    json!({"id": id, "concrete": "c", "centered": centered,
        "shape": {"kind": "polygon", "points": OUTLINE},
        "bars": [{"steel": "s", "area": 2e-3, "layout": {"kind": "points", "points": bars}}],
        "strength": {"crushing": 0.003, "factors": [[0.002, 0.65], [0.005, 0.9]],
            "compression_cap": 0.8},
        "service": {"cracks": {"spacing": 0.2, "stiffening": 0.0}},
        "webs": [web("y", 0.3, 2.0), web("z", 0.3, 1.2)],
        "shear": {"y": "y", "z": "z", "exponent": 1.0}})
}

fn design() -> Value {
    json!({
        "concretes": [{"id": "c", "service_modulus": 26e9,
            "curve": {"kind": "block", "stress": 21e6, "depth_ratio": 0.85}}],
        "steels": [{"id": "s", "service_modulus": 200e9, "curve": {"kind": "elastic_plastic",
            "modulus": 200e9, "yield_stress": 420e6}}],
        "sections": [section("wall", true)]})
}

/// Direction of the long leg in the plan.
const ALONG: [f64; 3] = [0.8, 0.6, 0.0];
/// Local z that goes with it.
const ACROSS: [f64; 3] = [-0.6, 0.8, 0.0];

/// Wall of two stories as one member in each one, with load in every direction.
fn stick(units: UnitSystem) -> Structure {
    let mut s = Structure::space().with_units(units);
    let force = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
    let at = |z: f64| [2.0, -1.0, z];
    s.node(1, at(0.0)).node(2, at(3.5)).node(3, at(6.5));
    s.material("c", &[("E", 26e9 * force), ("G", 11e9 * force)]);
    s.section("w", &[("A", 1.08), ("J", 0.03), ("Iy", 0.2), ("Iz", 0.6)]);
    for (id, nodes) in [(1, [1, 2]), (2, [2, 3])] {
        s.member(id, nodes, "w", "c").orientation(ACROSS);
    }
    s.support(1, &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz]);
    let load = |v: [f64; 6]| v.map(|v| v * force);
    s.node_load("push", 3, load([210e3, -90e3, -900e3, 40e3, -70e3, 60e3]))
        .node_load("push", 2, load([120e3, 50e3, -700e3, 0.0, 30e3, -20e3]));
    s.combination("back", &[("push", -0.4)]);
    s.story("low", 0.0, 3.5).story("high", 3.5, 6.5);
    s.group("core", &[1, 2], &[]);
    s.allow_experimental();
    s
}

fn wall(change: impl FnOnce(&mut Value)) -> Value {
    let mut wall = json!({"group": "core", "section": "wall", "along": ALONG,
        "strength": ["push", "back"], "service": ["push"]});
    change(&mut wall);
    wall
}

fn solve(mut s: Structure, change: impl FnOnce(&mut Value)) -> Results {
    let mut design = design();
    change(&mut design);
    s.concrete_design(design);
    s.static_linear().unwrap()
}

/// The group reads its forces from the other side of the model, and gives those of the member.
#[test]
fn a_wall_of_members_matches_the_members() {
    for slenderness in [
        None,
        Some(json!({"stiffness": [3e8, 9e8], "bow": [0.01, 0.0]})),
    ] {
        let results = solve(stick(UnitSystem::Si), |d| {
            let mut members = json!({"members": [1, 2], "section": "wall",
                "strength": ["push", "back"], "service": ["push"], "shear_tension": true});
            let mut walls = wall(|w| w["shear_tension"] = json!(true));
            if let Some(slenderness) = &slenderness {
                members["slenderness"] = slenderness.clone();
                walls["slenderness"] = slenderness.clone();
            }
            d["members"] = json!([members]);
            d["walls"] = json!([walls]);
        });
        assert_eq!(results.concrete_walls.len(), 2);
        for (wall, member) in results.concrete_walls.iter().zip(&results.concrete_members) {
            let story = if member.member == 1 { "low" } else { "high" };
            assert_eq!((&*wall.group, &*wall.story), ("core", story));
            let (a, b) = (
                wall.strength.as_ref().unwrap(),
                member.strength.as_ref().unwrap(),
            );
            close(a.utilization, b.utilization);
            assert_eq!((&a.from, a.position), (&b.from, b.position));
            for i in 0..3 {
                close(a.force[i], b.force[i]);
            }
            for (a, b) in [
                (&wall.stirrups, &member.stirrups),
                (&wall.struts, &member.struts),
            ] {
                let (a, b) = (a.as_ref().unwrap(), b.as_ref().unwrap());
                close(a.utilization, b.utilization);
                close(a.shear[0], b.shear[0]);
                close(a.shear[1], b.shear[1]);
                close(a.torsion, b.torsion);
            }
            let widths = [&wall.crack_width, &member.crack_width];
            let [a, b] = widths.map(|c| c.as_ref().unwrap().width);
            assert!(a > 0.0);
            close(a, b);
        }
    }
}

/// The section can be drawn in the plan of the building, about any origin.
#[test]
fn the_origin_places_the_section() {
    let corner = |axis: usize| {
        let centroid = [2.0, -1.0, 0.0][axis];
        centroid - CENTROID[0] * ALONG[axis] - CENTROID[1] * ACROSS[axis]
    };
    let results = solve(stick(UnitSystem::Si), |d| {
        d["sections"] = json!([section("wall", true), section("corner", false)]);
        d["walls"] = json!([
            wall(|w| w["sway"] = json!([[1.0, 0.0, 0.0]])),
            wall(|w| {
                w["section"] = json!("corner");
                w["origin"] = json!([corner(0), corner(1)]);
                w["stories"] = json!(["low"]);
                w["sway"] = json!([[1.0, 0.0, 0.0]]);
            })
        ]);
    });
    let [low, _, moved] = &results.concrete_walls[..] else {
        panic!("two stories and one");
    };
    assert_eq!(moved.story, "low");
    let share = |w: &ConcreteWall| w.strength.as_ref().unwrap().utilization;
    close(share(moved), share(low));
    let stress = |w: &ConcreteWall| w.gross_compression.as_ref().unwrap().stress;
    close(stress(moved), stress(low));
    for (a, b) in moved.sway.iter().zip(&low.sway) {
        assert_eq!((a.toward, a.axial), (b.toward, b.axial));
        close(a.depth, b.depth);
        // The moment is about the origin of each one.
        assert!((a.moment - b.moment).abs() > 1e3);
    }
    // At the base: the vertical force over the area, and both moments by hand.
    let (p, height) = (1.6e6, [3.5, 6.5]);
    let force = [
        210e3 * height[1] + 120e3 * height[0],
        -90e3 * height[1] + 50e3 * height[0],
    ];
    let (mx, my) = (-force[1] + 40e3, force[0] - 70e3 + 30e3);
    let bending = low.gross_compression.as_ref().unwrap();
    assert_eq!((&*bending.from, bending.position), ("push", 0.0));
    close(bending.force[0], -p);
    close(bending.force[1], mx * ALONG[0] + my * ALONG[1]);
    close(bending.force[2], mx * ACROSS[0] + my * ACROSS[1]);
}

/// Shells: a wall of 4 by 3 m with an eccentric load on its top.
#[test]
fn a_wall_of_shells_is_in_equilibrium() {
    let mut s = Structure::space();
    s.material("c", &[("E", 26e9), ("G", 11e9)]);
    for (row, z) in [0.0, 1.5, 3.0].into_iter().enumerate() {
        for column in 0..5 {
            let id = (10 * row + column + 1) as u32;
            s.node(id, [column as f64, 7.0, z]);
            if row == 0 {
                s.fixed(id);
            }
        }
    }
    let mut shells = vec![];
    for row in 0..2 {
        for column in 0..4 {
            let (id, n) = (100 + 10 * row + column, 10 * row + column + 1);
            s.shell(id, [n, n + 1, n + 11, n + 10], 0.25, "c", None);
            shells.push(id);
        }
    }
    s.node_load("top", 25, [300e3, 20e3, -500e3, 0.0, 0.0, 0.0]);
    s.story("only", 0.0, 3.0).group("core", &[], &shells);
    s.allow_experimental();
    let results = solve(s, |d| {
        let mut section = section("wall", true);
        section["shape"] = json!({"kind": "rectangle", "height": 4.0, "width": 0.25});
        section["bars"][0]["layout"] = json!({"kind": "rectangle", "height": 4.0, "width": 0.25,
            "cover": 0.05, "along_width": 2, "along_height": 8});
        section["webs"][0]["torsion"] = json!(null);
        section["webs"][0]
            .as_object_mut()
            .unwrap()
            .remove("torsion");
        section["webs"][1]
            .as_object_mut()
            .unwrap()
            .remove("torsion");
        d["sections"] = json!([section]);
        d["walls"] = json!([{"group": "core", "section": "wall", "along": [-1.0, 0.0, 0.0],
            "strength": ["top"], "shear_factor": 1.5, "sway": [[1.0, 0.0, 0.0]]}]);
    });
    let [found] = &results.concrete_walls[..] else {
        panic!("one story");
    };
    let bending = found.gross_compression.as_ref().unwrap();
    // About the centroid: 300 kN at 3 m and 500 kN at 2 m, both toward +X, that is −y.
    close(bending.force[0], -500e3);
    close(bending.force[1], 20e3 * 3.0);
    close(bending.force[2], -(300e3 * 3.0 + 500e3 * 2.0));
    let (iy, iz) = (4.0 * 0.25 * 0.0625 / 12.0, 0.25 * 64.0 / 12.0);
    close(bending.stress, 0.5e6 + 1.9e6 * 2.0 / iz + 60e3 * 0.125 / iy);
    let shear = found.stirrups.as_ref().unwrap();
    close(shear.shear[0], -1.5 * 300e3);
    close(shear.shear[1], -1.5 * 20e3);
    close(found.unresisted.unwrap().torsion, 20e3 * 2.0);
    assert!(results
        .warnings()
        .any(|w| w.contains("group core, story only")));
    // Both ways are alike in a symmetric wall.
    let [there, back] = &found.sway[..] else {
        panic!("both ways");
    };
    assert_eq!(back.toward, [-1.0, 0.0, 0.0]);
    close(there.depth, back.depth);
    close(there.length, 4.0);
}

/// The compressed zone is deep in the end of the long leg and shallow at the short one.
#[test]
fn sway_compresses_the_side_it_goes_to() {
    let results = solve(stick(UnitSystem::Si), |d| {
        d["walls"] = json!([wall(|w| w["sway"] = json!([ALONG]))]);
    });
    let [there, back] = &results.concrete_walls[0].sway[..] else {
        panic!("both ways");
    };
    assert_eq!(there.toward, ALONG);
    close(there.length, 2.4);
    assert!(there.depth > 2.0 * back.depth);
    // The largest compression counts, at its lower level.
    assert_eq!((&*there.from, there.position), ("push", 0.0));
    close(there.axial, -1.6e6);
    // Bars: the one at the end yields in compression if its strain says so.
    let strain = |y: f64| 0.003 * (y - (2.4 - there.depth)) / there.depth;
    let block = 0.85 * there.depth;
    let (mut force, mut moment) = (21e6 * 0.3 * block, 21e6 * 0.3 * block * (2.4 - block / 2.0));
    for y in [2.3, 0.15, 0.15, 1.2] {
        let stress = (200e9 * strain(y)).clamp(-420e6, 420e6);
        let taken = if y > 2.4 - block { 21e6 } else { 0.0 };
        force += 2e-3 * (stress - taken);
        moment += 2e-3 * (stress - taken) * y;
    }
    close(force, 1.6e6);
    close(there.moment, moment - 1.6e6 * CENTROID[0]);
}

#[test]
fn units_change_every_value() {
    let ask = |d: &mut Value| d["walls"] = json!([wall(|w| w["sway"] = json!([ALONG]))]);
    let si = solve(stick(UnitSystem::Si), ask);
    let kn = solve(stick(UnitSystem::KilonewtonMeter), ask);
    let (a, b) = (&si.concrete_walls[1], &kn.concrete_walls[1]);
    let stress = |w: &ConcreteWall| w.gross_compression.as_ref().unwrap().stress;
    close(stress(b), stress(a) / 1e3);
    close(
        b.strength.as_ref().unwrap().force[2],
        a.strength.as_ref().unwrap().force[2] / 1e3,
    );
    close(b.sway[0].axial, a.sway[0].axial / 1e3);
    close(b.sway[0].moment, a.sway[0].moment / 1e3);
    close(b.sway[0].depth, a.sway[0].depth);
}

/// With a spectrum, a group of one column gives what the column does.
#[test]
fn a_spectrum_uses_the_concurrent_forces_of_the_group() {
    let text = include_str!("../fixtures/input/valid/spectrum-gravity.json");
    let mut input: Value = serde_json::from_str(text).unwrap();
    let ids: Vec<_> = input["analyses"][0]["options"]["combinations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].clone())
        .collect();
    input["model"]["groups"] = json!([{"id": "core", "members": [11, 21]},
        {"id": "wall", "shells": [101, 102]}]);
    // The columns have local z along X, so local y is −Y.
    let mut design = design();
    design["members"] =
        json!([{"members": [11, 21], "section": "wall", "strength": ids, "shear_tension": true}]);
    let straight = json!({"group": "core", "section": "wall", "along": [0.0, -1.0, 0.0],
        "strength": ids, "shear_tension": true});
    design["walls"] = json!([straight, {"group": "wall", "section": "wall",
        "along": [0.6, 0.8, 0.0], "strength": ids, "sway": [[0.0, 1.0, 0.0]]}]);
    input["concrete_design"] = design;
    input["options"]["allow_experimental"] = json!(true);
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let d: Value = serde_json::from_str(&outcome.document).unwrap();
    assert_eq!(d["status"], "warning", "{}", d["diagnostics"]);
    let number = |v: &Value| v.as_f64().unwrap();
    for i in 0..2 {
        let (wall, member) = (&d["concrete_walls"][i], &d["concrete_members"][i]);
        for key in ["strength", "stirrups", "struts"] {
            close(
                number(&wall[key]["utilization"]),
                number(&member[key]["utilization"]),
            );
        }
        assert_eq!(wall["stirrups"]["side"], member["stirrups"]["side"]);
        for k in 0..2 {
            close(
                number(&wall["stirrups"]["shear"][k]),
                number(&member["stirrups"]["shear"][k]),
            );
        }
    }
    // Turned, the shear is bounded by the extremes of both components.
    let shear = number(&d["concrete_walls"][2]["stirrups"]["shear"][0]).abs();
    let mut bound: f64 = 0.0;
    for c in d["seismic_combinations"].as_array().unwrap() {
        for level in ["bottom", "top"] {
            let at = |side: &str, k: usize| number(&c[side]["stories"][0]["groups"][1][level][k]);
            let high = 0.6 * at("maximum", 0) + 0.8 * at("maximum", 1);
            let low = 0.6 * at("minimum", 0) + 0.8 * at("minimum", 1);
            bound = bound.max(high.abs()).max(low.abs());
        }
    }
    close(shear, bound);
    assert_eq!(d["concrete_walls"][2]["sway"].as_array().unwrap().len(), 2);

    // With the axes of the wall, the spectrum gives its own shear, and the rest does not change.
    input["model"]["groups"][1]["along"] = json!([0.6, 0.8, 0.0]);
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let own: Value = serde_json::from_str(&outcome.document).unwrap();
    let found = &own["concrete_walls"][2];
    let mut largest: f64 = 0.0;
    for c in own["seismic_combinations"].as_array().unwrap() {
        for side in ["maximum", "minimum"] {
            let group = &c[side]["stories"][0]["groups"][1];
            for level in ["bottom", "top"] {
                largest = largest.max(number(&group[level][0]).abs());
            }
        }
    }
    close(number(&found["stirrups"]["shear"][0]).abs(), largest);
    assert!(largest < 0.99 * bound, "{largest} {bound}");
}

/// Between floors the diagram of a spectrum is not known: the largest moment of both levels
/// is taken as constant, and its second-order moment has an exact value.
#[test]
fn a_slender_wall_with_a_spectrum_is_on_the_safe_side() {
    let text = include_str!("../fixtures/input/valid/spectrum-gravity.json");
    let mut input: Value = serde_json::from_str(text).unwrap();
    let id = input["analyses"][0]["options"]["combinations"][0]["id"].clone();
    input["model"]["groups"] = json!([{"id": "core", "members": [11, 21]}]);
    let stiffness = [3e6, 4e6];
    let mut design = design();
    design["walls"] = json!([{"group": "core", "stories": ["P1"], "section": "wall",
        "along": [0.0, -1.0, 0.0], "strength": [id], "slenderness": {"stiffness": stiffness}}]);
    input["concrete_design"] = design;
    input["options"]["allow_experimental"] = json!(true);
    let story = input["model"]["stories"][0].clone();
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let d: Value = serde_json::from_str(&outcome.document).unwrap();
    let number = |v: &Value| v.as_f64().unwrap();
    let found = &d["concrete_walls"][0]["strength"];
    assert_eq!(found["position"], 0.5, "{}", d["diagnostics"]);
    let height = number(&story["top"]) - number(&story["bottom"]);
    let c = &d["seismic_combinations"][0];
    // The section has its local y along −Y, so z is X: My of the wall is minus that about Y.
    let mut rows = Vec::new();
    for side in ["maximum", "minimum"] {
        for level in ["bottom", "top"] {
            let group = &c[side]["stories"][0]["groups"][0]["concurrent"][level];
            for row in group.as_array().unwrap() {
                rows.push([0, 1, 2].map(|i| number(&row[i])));
            }
        }
    }
    let axial = number(&found["force"][0]);
    let grown =
        |stiffness: f64| 1.0 / math::cos(math::sqrt(-axial / stiffness) * height / 2.0) - 1.0;
    let largest = |i: usize| rows.iter().fold(0.0, |m: f64, r| m.max(r[i].abs()));
    let added = [
        largest(2) * grown(stiffness[0]),
        largest(1) * grown(stiffness[1]),
    ];
    let [y, z] = [1, 2].map(|i| number(&found["force"][i]).abs());
    let same = |a: f64, b: f64| (a - b).abs() < 1e-6 * b.abs().max(1.0);
    assert!(
        rows.iter().any(|r| same(r[0], axial)
            && same(y - added[0], r[2].abs())
            && same(z - added[1], r[1].abs())),
        "{found} {rows:?} {added:?}"
    );
}

#[test]
fn mistakes_say_where_they_are() {
    let fault = |change: fn(&mut Value), spoil: fn(&mut Value)| {
        let mut s = stick(UnitSystem::Si);
        let mut design = design();
        design["walls"] = json!([wall(change)]);
        spoil(&mut design);
        s.concrete_design(design);
        format!("{:?}", s.static_linear().unwrap_err())
    };
    let same = |_: &mut Value| {};
    for (change, expected) in [
        (
            (|w| w["group"] = json!("x")) as fn(&mut Value),
            "group x is missing",
        ),
        (|w| w["stories"] = json!(["x"]), "story x is missing"),
        (
            |w| w["stories"] = json!(["low", "low"]),
            "story low appears twice",
        ),
        (|w| w["section"] = json!("x"), "section x is missing"),
        (
            |w| w["along"] = json!([0, 0, 1]),
            "`along` needs a horizontal",
        ),
        (
            |w| w["sway"] = json!([[0, 0, 0]]),
            "`sway` needs a horizontal",
        ),
        (|w| w["strength"] = json!(["x"]), "is called x"),
        (|w| w["shear_factor"] = json!(0), "shear_factor"),
        (
            |w| {
                w["strength"] = json!([]);
                w["service"] = json!([]);
            },
            "`strength` or `service`",
        ),
    ] {
        let text = fault(change, same);
        assert!(text.contains(expected), "{text}");
        assert!(text.contains("concrete_design.walls[0]"), "{text}");
    }
    let text = fault(same, |d| d["sections"][0]["centered"] = json!(false));
    assert!(text.contains("`origin`"), "{text}");
    let text = fault(same, |d| d["walls"] = json!([]));
    assert!(
        text.contains("`members`, `walls`, `trusses`, `slabs`, `footings`, or `straps`"),
        "{text}"
    );
}
