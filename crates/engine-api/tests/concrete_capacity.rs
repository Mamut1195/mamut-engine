//! `capacity_shears` and `joints` of `concrete_design` against equilibrium by hand; see
//! `provenance/ENG-SEC-007.md`.
use engine_api::{Results, Structure};
use engine_core::math;
use engine_core::units::UnitSystem;
use engine_core::Dof;
use engine_design::capacity::{Hinge, Yielded};
use engine_design::section::{
    Bar, Concrete, Reduction, Section, SectionStrength, Shape, Steel, StrainLimits,
};
use serde_json::{json, Value};

const FY: f64 = 420e6;
const LIKELY: f64 = 525e6;

/// Beam of 0.3 by 0.6 m, with its height along local z, and steel at the top and the bottom.
fn beam_bars(top: f64, bottom: f64) -> [[f64; 3]; 4] {
    let (y, z) = (0.09, 0.24);
    [
        [-y, z, top / 2.0],
        [y, z, top / 2.0],
        [-y, -z, bottom / 2.0],
        [y, -z, bottom / 2.0],
    ]
}

fn column_bars() -> [[f64; 3]; 4] {
    [
        [-0.14, -0.24, 9e-4],
        [0.14, -0.24, 9e-4],
        [-0.14, 0.24, 9e-4],
        [0.14, 0.24, 9e-4],
    ]
}

fn section(id: &str, [height, width]: [f64; 2], bars: [[f64; 3]; 4]) -> Value {
    let bars: Vec<_> = bars
        .iter()
        .map(|[y, z, area]| {
            json!({"steel": "s", "area": area,
                "layout": {"kind": "points", "points": [[y, z]]}})
        })
        .collect();
    json!({"id": id, "concrete": "c", "bars": bars,
        "shape": {"kind": "rectangle", "width": width, "height": height},
        "strength": {"crushing": 0.003, "factors": [[0.002, 0.65], [0.005, 0.9]],
            "compression_cap": 0.8},
        "hinge": {"crushing": 0.003, "factor": 1.1},
        "shear": {"plain": {"y": 3e5, "z": 4e5}}})
}

fn parts([height, width]: [f64; 2], bars: [[f64; 3]; 4], fy: f64) -> Section {
    let bars = bars.map(|[y, z, area]| Bar { area, y, z });
    let shape = Shape::rectangle(width, height).unwrap();
    Section::new(shape, Concrete::block(21e6, 0.85).unwrap())
        .with_bars(bars.to_vec(), Steel::elastic_plastic(200e9, fy).unwrap())
        .unwrap()
}

const LIMITS: StrainLimits = StrainLimits {
    crushing: 0.003,
    uniform: None,
    steel: None,
};
const BEAM: [f64; 2] = [0.3, 0.6];
const COLUMN: [f64; 2] = [0.4, 0.6];

fn hinge(bars: [[f64; 3]; 4], my: f64) -> Yielded {
    let hinge = Hinge::new(parts(BEAM, bars, LIKELY), LIMITS, 1.1).unwrap();
    hinge.at(0.0, [my, 0.0]).unwrap().unwrap()
}

fn strength(size: [f64; 2], bars: [[f64; 3]; 4], axial: f64, direction: [f64; 2]) -> f64 {
    let whole = SectionStrength::new(parts(size, bars, FY), LIMITS, Reduction::none()).unwrap();
    let point = whole.moment_strength(axial, direction).unwrap().unwrap();
    math::hypot(point.force[1], point.force[2])
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-8 * expected.abs(),
        "{actual} is not {expected}"
    );
}

/// Columns 1 and 2 through node 2. Beam 3 comes from −x, and 4 and 5 leave in a row to +x,
/// with a rigid end of 0.3 m in the joint; the far end can turn freely.
fn frame(fixed: bool) -> Structure {
    let mut s = Structure::space();
    s.node(1, [0.0; 3])
        .node(2, [0.0, 0.0, 3.0])
        .node(3, [0.0, 0.0, 6.5])
        .node(4, [-5.0, 0.0, 3.0])
        .node(5, [2.0, 0.0, 3.0])
        .node(6, [6.0, 0.0, 3.0]);
    s.material("c", &[("E", 26e9), ("G", 11e9)]);
    let square = [("A", 0.2), ("J", 4e-3), ("Iy", 5e-3), ("Iz", 3e-3)];
    s.section("b", &square);
    for (id, nodes) in [(1, [1, 2]), (2, [2, 3])] {
        s.member(id, nodes, "b", "c").orientation([1.0, 0.0, 0.0]);
    }
    for (id, nodes) in [(3, [4, 2]), (4, [2, 5]), (5, [5, 6])] {
        let start = if id == 4 { 0.3 } else { 0.0 };
        s.member(id, nodes, "b", "c")
            .orientation([0.0, 0.0, 1.0])
            .offsets([start, 0.0, 0.0], [0.0; 3])
            .release_j([false, id == 5 && !fixed, false]);
    }
    let all = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];
    s.support(1, &all)
        .support(6, &[Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz])
        .support(4, &[Dof::Uy, Dof::Uz, Dof::Rx, Dof::Rz]);
    s.uniform_load("dead", 4, [0.0, 0.0, -30e3])
        .uniform_load("dead", 5, [0.0, 0.0, -30e3])
        .node_load("axial", 3, [0.0, 0.0, -900e3, 0.0, 0.0, 0.0])
        .node_load("turn", 2, [0.0, 0.0, 0.0, 0.0, 80e3, 0.0]);
    s.combination("low", &[("dead", 1.0)])
        .combination("high", &[("dead", 1.0), ("axial", 1.0)])
        .combination("turned", &[("dead", 1.0), ("turn", 1.0)]);
    s.allow_experimental();
    s
}

const NEAR: [f64; 2] = [2.0e-3, 1.2e-3];
const FAR: [f64; 2] = [2.6e-3, 0.8e-3];

fn design() -> Value {
    json!({
        "concretes": [{"id": "c", "curve": {"kind": "block", "stress": 21e6, "depth_ratio": 0.85}}],
        "steels": [{"id": "s",
            "curve": {"kind": "elastic_plastic", "modulus": 200e9, "yield_stress": FY},
            "hinge_curve": {"kind": "elastic_plastic", "modulus": 200e9, "yield_stress": LIKELY}}],
        "sections": [section("column", COLUMN, column_bars()),
            section("near", BEAM, beam_bars(NEAR[0], NEAR[1])),
            section("far", BEAM, beam_bars(FAR[0], FAR[1]))],
        "members": [{"members": [1, 2], "section": "column"},
            {"members": [3, 4], "section": "near"},
            {"members": [5], "section": "near", "range": [0.0, 0.5]},
            {"members": [5], "section": "far", "range": [0.5, 1.0]}]})
}

fn solve(change: impl FnOnce(&mut Value)) -> Results {
    let mut design = design();
    change(&mut design);
    let mut s = frame(true);
    s.concrete_design(design);
    s.static_linear().unwrap()
}

#[test]
fn a_row_with_hinges_adds_the_loads_along_it() {
    let found = |name: &str| {
        let results = solve(|d| {
            d["capacity_shears"] = json!([{"id": "right", "members": [4, 5], "axis": "y",
                "strength": [name]}]);
        });
        results.concrete_capacity_shears[0].clone()
    };
    let row = found("low");
    let length = 5.7;
    close(row.length, length);
    // Positive My pulls the top. The loads add to the shear at the end whose top yields.
    let [near, far] = [NEAR, FAR].map(|[top, bottom]| beam_bars(top, bottom));
    let start = [hinge(near, 1.0).moment, hinge(far, -1.0).moment];
    let end = [hinge(near, -1.0).moment, hinge(far, 1.0).moment];
    let simple = 30e3 * length / 2.0;
    let sums = [start, end].map(|m| simple + (m[0] + m[1]) / length);
    assert!(sums[1] > 1.02 * sums[0], "{sums:?}");
    assert_eq!((row.member, row.position), (5, 1.0));
    assert_eq!(row.section, "far");
    close(row.shear.abs(), sums[1]);
    close(row.loads.abs(), simple);
    close(row.hinges[0], end[0]);
    close(row.hinges[1], end[1]);
    close(row.utilization, sums[1] / 4e5);
    // The moments of the analysis at the ends do not count.
    let turned = found("turned");
    close(turned.shear, row.shear);
    // A free end has no hinge.
    let mut s = frame(false);
    let mut design = design();
    design["capacity_shears"] = json!([{"id": "right", "members": [4, 5], "axis": "y",
        "strength": ["low"]}]);
    s.concrete_design(design);
    let free = s.static_linear().unwrap().concrete_capacity_shears[0].clone();
    assert_eq!((free.member, free.position), (4, 0.0));
    close(free.shear.abs(), simple + start[0] / length);
}

#[test]
fn hinges_give_their_moments_in_both_senses_and_every_case() {
    let results = solve(|d| {
        d["capacity_shears"] = json!([{"id": "right", "members": [4, 5], "axis": "y",
            "strength": ["low", "high"], "hinge_moments": true}]);
    });
    let hinges = &results.concrete_capacity_shears[0].hinge_moments;
    let [near, far] = [NEAR, FAR].map(|[top, bottom]| beam_bars(top, bottom));
    let expected = [
        ("low", 4, 0, near),
        ("low", 5, 1, far),
        ("high", 4, 0, near),
        ("high", 5, 1, far),
    ];
    assert_eq!(hinges.len(), expected.len());
    for (given, (from, member, end, bars)) in hinges.iter().zip(expected) {
        assert_eq!(
            (given.from.as_str(), given.member, given.end),
            (from, member, end)
        );
        close(given.moments[0], -hinge(bars, -1.0).moment);
        close(given.moments[1], hinge(bars, 1.0).moment);
    }
}

#[test]
fn a_joint_compares_columns_with_beams() {
    let results = solve(|d| {
        d["joints"] = json!([{"node": 2, "strength": ["low", "high"], "directions": [
            {"toward": [1.0, 0.0, 0.0], "shear_strength": 1.5e6},
            {"toward": [2.0, 2.0, 0.0]}, {"toward": [0.0, 1.0, 0.0]}]}]);
    });
    let [along, diagonal, across] = results.concrete_joints.as_slice() else {
        panic!("one per direction");
    };
    let near = beam_bars(NEAR[0], NEAR[1]);
    let beam = |my: f64| strength(BEAM, near, 0.0, [my, 0.0]);
    // One beam pulls its top and the other its bottom, so both senses are equal.
    let beams = beam(1.0) + beam(-1.0);
    let columns = |name: &str, direction: [f64; 2]| {
        let axial = |member: u32, end: usize| {
            let m = results.combination(name).unwrap().member(member).unwrap();
            m.stations[if end == 0 { 0 } else { m.stations.len() - 1 }].forces[0]
        };
        let below = strength(COLUMN, column_bars(), axial(1, 1), direction);
        below + strength(COLUMN, column_bars(), axial(2, 0), direction)
    };
    let low = columns("low", [1.0, 0.0]);
    assert!(columns("high", [1.0, 0.0]) > 1.1 * low);
    let found = along.strength.as_ref().unwrap();
    assert_eq!(found.from, "low");
    close(found.beams, beams);
    close(found.columns, low);
    close(found.ratio, low / beams);
    let half = math::sqrt(0.5);
    let found = diagonal.strength.as_ref().unwrap();
    close(found.beams, half * beams);
    close(found.columns, columns("low", [half, half]));
    assert!(diagonal.shear.is_none() && across.strength.is_none() && across.shear.is_none());
    // Chords of both beams less the shear of columns bent to zero at their middle.
    let [top, bottom] = [hinge(near, 1.0), hinge(near, -1.0)];
    let shear = along.shear.as_ref().unwrap();
    let push = |y: &Yielded| y.tension.max(y.compression);
    close(shear.chords, push(&top) + push(&bottom));
    close(shear.chords, 1.1 * LIKELY * (NEAR[0] + NEAR[1]));
    close(shear.columns, (top.moment + bottom.moment) / (1.5 + 1.75));
    close(shear.shear, shear.chords - shear.columns);
    close(shear.utilization, shear.shear / 1.5e6);
}

#[test]
fn units_and_planes_follow_the_structure() {
    // The same steel in a plane frame: vertical is Y, and members bend about z.
    let mut s = Structure::plane().with_units(UnitSystem::KilonewtonMeter);
    s.node(1, [0.0; 3]).node(2, [0.0, 3.0, 0.0]);
    s.node(3, [6.0, 3.0, 0.0]);
    s.material("c", &[("E", 26e6)]);
    s.section("b", &[("A", 0.2), ("I", 5e-3)]);
    s.member(1, [1, 2], "b", "c");
    s.member(2, [2, 3], "b", "c");
    s.support(1, &[Dof::Ux, Dof::Uy, Dof::Rz]);
    s.support(3, &[Dof::Ux, Dof::Uy, Dof::Rz]);
    // So small that the axial forces do not change the hinges.
    s.node_load("push", 2, [0.0, 0.0, 0.0, 0.0, 0.0, 1e-3]);
    s.allow_experimental();
    let mut design = design();
    // Height along local y: a quarter turn from the space frame.
    let turn = |bars: [[f64; 3]; 4]| bars.map(|[y, z, area]| [z, -y, area]);
    design["sections"] = json!([
        section("column", [COLUMN[1], COLUMN[0]], turn(column_bars())),
        section(
            "beam",
            [BEAM[1], BEAM[0]],
            turn(beam_bars(NEAR[0], NEAR[1]))
        )
    ]);
    design["members"] =
        json!([{"members": [1], "section": "column"}, {"members": [2], "section": "beam"}]);
    design["joints"] = json!([{"node": 2, "strength": ["push"], "directions": [
        {"toward": [1.0, 0.0, 0.0], "shear_strength": 1e6}]}]);
    design["capacity_shears"] =
        json!([{"id": "beam", "members": [2], "axis": "z", "strength": ["push"]}]);
    s.concrete_design(design);
    let results = s.static_linear().unwrap();
    let near = beam_bars(NEAR[0], NEAR[1]);
    let row = &results.concrete_capacity_shears[0];
    let sum = hinge(near, 1.0).moment + hinge(near, -1.0).moment;
    let small = |a: f64, b: f64| assert!((a - b).abs() < 1e-5 * b, "{a} is not {b}");
    small(row.shear.abs(), sum / 6.0 / 1e3);
    small(row.length, 6.0);
    small(row.hinges[0] + row.hinges[1], sum / 1e3);
    // The only beam pulls its top in the worse sense.
    let found = results.concrete_joints[0].strength.as_ref().unwrap();
    small(found.beams, strength(BEAM, near, 0.0, [1.0, 0.0]) / 1e3);
    let shear = results.concrete_joints[0].shear.as_ref().unwrap();
    small(shear.chords, 1.1 * LIKELY * NEAR[0] / 1e3);
}

#[test]
fn what_is_missing_is_named() {
    let fault = |change: &dyn Fn(&mut Value)| {
        let mut design = design();
        change(&mut design);
        let mut s = frame(true);
        s.concrete_design(design);
        format!("{:?}", s.static_linear().unwrap_err())
    };
    let shears = |members: Value, axis: &str, name: &str| json!([{"id": "a", "members": members, "axis": axis, "strength": [name]}]);
    let joint = |node: u32, toward: Value| json!([{"node": node, "strength": ["low"], "directions": [{"toward": toward, "shear_strength": 1e6}]}]);
    for (key, value, text) in [
        (
            "capacity_shears",
            shears(json!([5, 4]), "y", "low"),
            "capacity_shears[0]",
        ),
        (
            "capacity_shears",
            shears(json!([4, 5]), "y", "other"),
            "called other",
        ),
        ("joints", joint(2, json!([0.0, 0.0, 1.0])), "horizontal"),
        ("joints", joint(3, json!([1.0, 0.0, 0.0])), "no beam"),
        (
            "joints",
            joint(9, json!([1.0, 0.0, 0.0])),
            "node 9 is missing",
        ),
    ] {
        let found = fault(&|d| d[key] = value.clone());
        assert!(found.contains(text), "{found}");
    }
    let found = fault(&|d| {
        d["sections"][1].as_object_mut().unwrap().remove("hinge");
        d["joints"] = joint(2, json!([1.0, 0.0, 0.0]));
    });
    assert!(
        found.contains("`hinge` covers the end of member 3"),
        "{found}"
    );
    let found = fault(&|d| {
        d["sections"][2]["shear"] = json!({"plain": {"y": 1.0}});
        d["capacity_shears"] = shears(json!([4, 5]), "y", "low");
    });
    assert!(found.contains("member 5 from x/L 0.5 to 1"), "{found}");
}

/// The torsion of the analysis takes its part of the strength, only if the row asks for it.
#[test]
fn torsion_adds_to_the_shear_of_the_hinges() {
    let solve = |torsion: Value, plain: Value| {
        let mut design = design();
        for section in design["sections"].as_array_mut().unwrap() {
            section["shear"] = json!({"plain": plain});
        }
        design["capacity_shears"] = json!([{"id": "right", "members": [4, 5], "axis": "y",
            "strength": ["twisted"]}]);
        if !torsion.is_null() {
            design["capacity_shears"][0]["torsion"] = torsion;
        }
        let mut s = frame(true);
        s.node_load("twist", 5, [0.0, 0.0, 0.0, 60e3, 0.0, 0.0]);
        s.combination("twisted", &[("dead", 1.0), ("twist", -1.0)]);
        s.concrete_design(design);
        s.static_linear()
    };
    let both = json!({"y": 3e5, "z": 4e5, "torsion": 2e5});
    let without = solve(Value::Null, both.clone()).unwrap();
    let without = without.concrete_capacity_shears[0].clone();
    assert_eq!(without.torsion, None);
    close(without.utilization, without.shear.abs() / 4e5);
    let results = solve(json!(true), both).unwrap();
    let row = &results.concrete_capacity_shears[0];
    let member = results.combination("twisted").unwrap().member(row.member);
    let member = member.unwrap();
    let mut there = member.stations.iter();
    let there = there.find(|s| s.position == row.position).unwrap();
    let torsion = there.forces[3];
    assert!(torsion.abs() > 10e3, "{torsion}");
    close(row.torsion.unwrap(), torsion);
    close(row.utilization, row.shear.abs() / 4e5 + torsion.abs() / 2e5);
    assert!(row.utilization > without.utilization);
    let fault = format!(
        "{:?}",
        solve(json!(true), json!({"y": 3e5, "z": 4e5})).unwrap_err()
    );
    assert!(fault.contains("resists torsion"), "{fault}");
}
