//! Loads on panels and pressure with depth, against statics by hand:
//! `provenance/ENG-LOAD-005.md`.
use engine_api::{Dof, Results, Structure};

fn near(actual: f64, expected: f64, scale: f64) {
    assert!(
        (actual - expected).abs() <= 1e-9 * scale,
        "{actual} != {expected}"
    );
}

/// Force and moment about the origin of the reactions of a case.
fn reactions(results: &Results, case: &str, nodes: &[(u32, [f64; 3])]) -> [f64; 6] {
    let mut sum = [0.0; 6];
    for &(id, [x, y, z]) in nodes {
        let r = results.case(case).unwrap().node(id).unwrap().reactions;
        for (sum, v) in sum.iter_mut().zip([
            r[0],
            r[1],
            r[2],
            r[3] + y * r[2] - z * r[1],
            r[4] + z * r[0] - x * r[2],
            r[5] + x * r[1] - y * r[0],
        ]) {
            *sum += v;
        }
    }
    sum
}

fn balanced(results: &Results, case: &str, nodes: &[(u32, [f64; 3])], f: [f64; 3], at: [f64; 3]) {
    let [x, y, z] = at;
    let moment = [
        y * f[2] - z * f[1],
        z * f[0] - x * f[2],
        x * f[1] - y * f[0],
    ];
    let scale = f.iter().fold(1.0, |s: f64, v| s.max(v.abs())) * 10.0;
    let found = reactions(results, case, nodes);
    for (a, b) in found.iter().zip(f.iter().chain(&moment)) {
        near(*a, -b, scale);
    }
}

const FLOOR: [[f64; 3]; 4] = [
    [0.0, 0.0, 3.0],
    [6.0, 0.0, 3.0],
    [6.0, 4.0, 3.0],
    [0.0, 4.0, 3.0],
];

/// A floor of 6 × 4 m: two beams in two parts, one of them against the edge and with
/// rigid arms, a beam, and a wall of two shells instead of the fourth one.
fn floor() -> (Structure, Vec<(u32, [f64; 3])>) {
    let mut s = Structure::space();
    s.material("m", &[("E", 3e10), ("G", 1.25e10)])
        .section("b", &[("A", 0.1), ("J", 1e-3), ("Iy", 1e-3), ("Iz", 1e-3)]);
    let mut base = vec![];
    for (k, [x, y, z]) in FLOOR.into_iter().enumerate() {
        let k = k as u32 + 1;
        s.node(k, [x, y, z]).node(k + 10, [x, y, 0.0]);
        s.fixed(k + 10);
        base.push((k + 10, [x, y, 0.0]));
    }
    s.node(5, [2.5, 0.0, 3.0]);
    s.node(6, [0.0, 1.0, 3.0]).node(16, [0.0, 1.0, 0.0]);
    s.fixed(16);
    base.push((16, [0.0, 1.0, 0.0]));
    s.member(21, [1, 5], "b", "m")
        .offsets([0.3, 0.0, 0.0], [0.0; 3]);
    s.member(22, [2, 5], "b", "m")
        .offsets([-0.5, 0.0, 0.0], [0.1, 0.0, 0.0]);
    s.member(23, [2, 3], "b", "m");
    s.member(24, [4, 3], "b", "m");
    for k in 1..4 {
        s.member(30 + k, [10 + k, k], "b", "m");
    }
    s.shell(41, [11, 16, 6, 1], 0.2, "m", None);
    s.shell(42, [16, 14, 4, 6], 0.2, "m", None);
    (s, base)
}

#[test]
fn a_floor_reaches_the_ground_whole_through_beams_arms_and_walls() {
    let (mut s, base) = floor();
    let q = [300.0, -200.0, -5e3];
    s.area_load("two", &[1, 2, 3, 4], q, None);
    s.area_load("x", &[4, 3, 2, 1], q, Some([1.0, 0.0, 0.0]));
    s.area_load("y", &[2, 3, 4, 1], q, Some([0.0, 2.0, 0.0]));
    s.area_load("skew", &[1, 2, 3, 4], q, Some([1.0, 1.0, 0.0]));
    s.area_load("triangle", &[2, 3, 4], q, Some([1.0, 0.0, 0.0]));
    let missing = s.static_linear().unwrap_err();
    // The diagonal 4-2 has no beam.
    assert!(format!("{missing:?}").contains("4-2"), "{missing:?}");

    let (mut s, _) = floor();
    s.area_load("two", &[1, 2, 3, 4], q, None);
    s.area_load("x", &[4, 3, 2, 1], q, Some([1.0, 0.0, 0.0]));
    s.area_load("y", &[2, 3, 4, 1], q, Some([0.0, 2.0, 0.0]));
    s.area_load("skew", &[1, 2, 3, 4], q, Some([1.0, 1.0, 0.0]));
    // On top of a load that the node of the wall already has.
    s.node_load("joined", 6, [0.0, 0.0, -24.0 * 5e3, 0.0, 0.0, 0.0]);
    s.area_load("joined", &[1, 2, 3, 4], q, Some([1.0, 0.0, 0.0]));
    let results = s.static_linear().unwrap();
    let total = q.map(|v| 24.0 * v);
    for case in ["two", "x", "y", "skew"] {
        balanced(&results, case, &base, total, [3.0, 2.0, 3.0]);
    }
    let [.., z] = [0, 1, 2].map(|i| reactions(&results, "joined", &base)[i]);
    near(z, 2.0 * 24.0 * 5e3, 1e6);
    // Spanning along Y, the beams along X carry two meters each and the others nothing.
    let y = results.case("y").unwrap();
    let shear = |id: u32| {
        let stations = &y.member(id).unwrap().stations;
        let [first, last] = [&stations[0], &stations[stations.len() - 1]];
        last.forces[2] - first.forces[2]
    };
    near(shear(24).abs(), 6.0 * 2.0 * 5e3, 1e5);
    near(shear(23), 0.0, 1e5);
    // Without its arms: 2.5 − 0.3 m.
    near(shear(21).abs(), 2.2 * 2.0 * 5e3, 1e5);
}

#[test]
fn a_two_way_floor_bends_its_beams_like_the_textbook() {
    // Four simply supported beams around 6 × 4 m, on their own corner supports.
    let mut s = Structure::space();
    s.material("m", &[("E", 2e11), ("G", 8e10)])
        .section("b", &[("A", 0.01), ("J", 1e-5), ("Iy", 1e-4), ("Iz", 1e-4)]);
    for (k, p) in FLOOR.into_iter().enumerate() {
        s.node(k as u32 + 1, p);
    }
    for k in 1..=4u32 {
        s.member(k, [k, k % 4 + 1], "b", "m");
        s.support(k, &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rz]);
    }
    s.area_load("q", &[1, 2, 3, 4], [0.0, 0.0, -1e3], None);
    let results = s.static_linear().unwrap();
    // The torsion of the crossing beam holds the corner a little: compare the sagging
    // relative to the ends, which statics alone gives.
    for (id, length) in [(1, 6.0), (2, 4.0)] {
        let stations = &results.case("q").unwrap().member(id).unwrap().stations;
        let at = |x: f64| {
            let found = stations.iter().find(|s| (s.position - x).abs() < 1e-12);
            found.unwrap().forces[4]
        };
        let relative = at(0.5) - (at(0.0) + at(1.0)) / 2.0;
        let q: f64 = 1e3 * 2.0;
        // q (3 L² − 4 a²)/24 with a = 2 m; for the triangle, q L²/12.
        let expected = q * (3.0 * length * length - 4.0 * 4.0) / 24.0;
        near(relative.abs(), expected, 1e5);
    }
}

#[test]
fn water_pushes_a_wall_with_its_whole_depth() {
    // Tank wall of 5 × 3 m, 4 × 5 shells, with water up to 2.2 m, inside an element.
    let mut s = Structure::space();
    s.material("c", &[("E", 3e10), ("G", 1.25e10)]);
    let mut base = vec![];
    for j in 0..=5u32 {
        for i in 0..=4u32 {
            let p = [1.0, 1.25 * f64::from(i), 0.6 * f64::from(j)];
            s.node(10 * j + i, p);
            if j == 0 {
                s.fixed(i);
                base.push((i, p));
            }
        }
    }
    let mut ids = vec![];
    for j in 0..5 {
        for i in 0..4 {
            let a = 10 * j + i;
            ids.push(100 + a);
            s.shell(100 + a, [a, a + 1, a + 11, a + 10], 0.25, "c", None);
        }
    }
    let (level, water) = (2.2, 9806.65);
    s.pressure_load("water", &ids, level, water, 0.0);
    s.pressure_load("soil", &ids, level, -6e3, -4e3);
    s.combination("both", &[("water", 1.5), ("soil", 1.0)]);
    let results = s.static_linear().unwrap();
    let force = water * level * level / 2.0 * 5.0;
    balanced(
        &results,
        "water",
        &base,
        [force, 0.0, 0.0],
        [1.0, 2.5, level / 3.0],
    );
    let triangle = 6e3 * level * level / 2.0 * 5.0;
    let surcharge = 4e3 * level * 5.0;
    let height = (triangle * level / 3.0 + surcharge * level / 2.0) / (triangle + surcharge);
    balanced(
        &results,
        "soil",
        &base,
        [-triangle - surcharge, 0.0, 0.0],
        [1.0, 2.5, height],
    );
    let both: f64 = base
        .iter()
        .map(|(id, _)| {
            results
                .combination("both")
                .unwrap()
                .node(*id)
                .unwrap()
                .reactions[0]
        })
        .sum();
    near(both, -1.5 * force + triangle + surcharge, 1e6);
}

#[test]
fn a_floor_gives_mass_and_wrong_references_are_named() {
    let (mut s, _) = floor();
    s.area_load("live", &[1, 2, 3, 4], [0.0, 0.0, -2e3], None);
    s.mass_from_case("live", 0.25, 9.8);
    s.story("P1", 0.0, 3.0);
    let results = s.modal(3).unwrap();
    near(results.stories[0].mass[0], 0.25 * 2e3 * 24.0 / 9.8, 1e4);
    let text = |s: &Structure| format!("{:?}", s.static_linear().unwrap_err());
    let (mut bad, _) = floor();
    bad.area_load("q", &[1, 2, 99], [0.0, 0.0, -1.0], Some([1.0, 0.0, 0.0]));
    assert!(text(&bad).contains("99"));
    let (mut bad, _) = floor();
    bad.pressure_load("q", &[21], 1.0, 1.0, 0.0);
    assert!(text(&bad).contains("missing shell 21"));
}
