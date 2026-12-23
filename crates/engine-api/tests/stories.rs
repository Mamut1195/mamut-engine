//! Results by story against statics by hand: `provenance/ENG-ANL-011.md`.
use engine_api::{
    CaseResults, Dof, GroundMotion, Results, Structure, TimeHistoryOptions, UnitSystem,
};
use engine_core::math;

const H: [f64; 3] = [0.0, 4.0, 7.0];

fn near(actual: f64, expected: f64, scale: f64) {
    assert!(
        (actual - expected).abs() <= 1e-8 * scale,
        "{actual} != {expected}"
    );
}

/// Global force and moment at a point, moved to another one.
fn moved(force: [f64; 6], from: [f64; 3], to: [f64; 3]) -> [f64; 6] {
    let [x, y, z] = [0, 1, 2].map(|i| from[i] - to[i]);
    let [fx, fy, fz, mx, my, mz] = force;
    [
        fx,
        fy,
        fz,
        mx + y * fz - z * fy,
        my + z * fx - x * fz,
        mz + x * fy - y * fx,
    ]
}

/// Two stories with columns, beams, a wall in two shells per story, and a brace. The wall is
/// off center and nothing is symmetric. Node `10 f + k` is in floor `f`.
fn building() -> Structure {
    let mut s = Structure::space();
    s.material("concrete", &[("E", 3e10), ("G", 1.25e10), ("rho", 2500.0)])
        .section(
            "bar",
            &[("A", 0.16), ("J", 3e-3), ("Iy", 2e-3), ("Iz", 3e-3)],
        )
        .section("brace", &[("A", 0.002)]);
    let plan = [
        [0.0, 0.0],
        [6.0, 0.0],
        [6.0, 5.0],
        [0.0, 5.0],
        [2.0, 5.0],
        [4.0, 5.0],
    ];
    for (floor, z) in H.into_iter().enumerate() {
        for (k, [x, y]) in plan.into_iter().enumerate() {
            s.node((10 * floor + k) as u32, [x, y, z]);
        }
    }
    for floor in 0..2u32 {
        let (low, high) = (10 * floor, 10 * floor + 10);
        for k in 0..4 {
            s.member(high + k, [low + k, high + k], "bar", "concrete");
        }
        for (k, [i, j]) in [[0, 1], [1, 2], [0, 3], [3, 4], [5, 2]]
            .into_iter()
            .enumerate()
        {
            s.member(
                high + 100 + k as u32,
                [high + i, high + j],
                "bar",
                "concrete",
            );
        }
        s.truss(high + 200, [low, high + 1], "brace", "concrete");
        s.shell(
            high + 300,
            [low + 4, low + 5, high + 5, high + 4],
            0.2,
            "concrete",
            None,
        );
        s.diaphragm(high + 2, &[high, high + 1, high + 3, high + 4, high + 5]);
    }
    for k in 0..6 {
        s.fixed(k);
    }
    s.story("P1", H[0], H[1]).story("P2", H[1], H[2]);
    s.group("frames", &[10, 11, 12, 13, 20, 21, 22, 23], &[])
        .group("wall", &[], &[310, 320])
        .group("braces", &[210, 220], &[])
        .group("upper", &[20], &[]);
    s
}

/// Checks the forces of every story against the loads above it, `(point, force)`, and the
/// sum of the groups against the whole.
fn balance(results: &Results, case: &CaseResults, loads: &[([f64; 3], [f64; 6])]) {
    let scale = loads
        .iter()
        .flat_map(|(_, f)| f)
        .fold(1.0, |s: f64, v| s.max(v.abs()))
        * 10.0;
    for (story, found) in results.stories.iter().zip(&case.stories) {
        // The loads at the upper level enter below its cut, so only the lower one has them.
        let point = story.bottom_point.unwrap();
        let mut expected = [0.0; 6];
        for (at, load) in loads.iter().filter(|(at, _)| at[2] > story.bottom) {
            for (sum, v) in expected.iter_mut().zip(moved(*load, *at, point)) {
                *sum += v;
            }
        }
        for (a, b) in found.bottom.iter().zip(expected) {
            near(*a, b, scale);
        }
        let mut sums = [[0.0; 6]; 2];
        for (group, points) in found.groups.iter().zip(&story.groups) {
            if group.id == "upper" {
                continue;
            }
            for (sum, force, from, to) in [
                (0, group.bottom, points.bottom_point, story.bottom_point),
                (1, group.top, points.top_point, story.top_point),
            ] {
                let all = moved(force, from.unwrap(), to.unwrap());
                for (sum, v) in sums[sum].iter_mut().zip(all) {
                    *sum += v;
                }
            }
        }
        for (sum, whole) in sums.iter().zip([found.bottom, found.top]) {
            for (a, b) in sum.iter().zip(whole) {
                near(*a, b, scale);
            }
        }
    }
}

#[test]
fn story_forces_balance_the_loads_above_and_the_groups_add_up() {
    let mut s = building();
    let roof = [5e4, -3e4, -2e5, 1e4, -7e3, 9e3];
    s.node_load("L", 21, roof);
    // On the floor of P2: it belongs to P1.
    s.node_load("L", 13, [8e4, 0.0, -1e5, 0.0, 0.0, 0.0]);
    // Along a column of P2, and a wall load.
    s.uniform_load("L", 22, [2e3, 1e3, 0.0]);
    s.surface_load("G", 320, [0.0, 4e3, -5e3]);
    s.combination("C", &[("L", 1.5), ("G", -2.0)]);
    let results = s.static_linear().unwrap();
    let load = |f: [f64; 3]| [f[0], f[1], f[2], 0.0, 0.0, 0.0];
    let l = [
        ([6.0, 0.0, 7.0], roof),
        ([0.0, 5.0, 4.0], load([8e4, 0.0, -1e5])),
        // The cut above the lower level carries the whole load of the column.
        ([6.0, 5.0, 5.5], load([6e3, 3e3, 0.0])),
    ];
    balance(&results, results.case("L").unwrap(), &l);
    let l: Vec<_> = l.iter().map(|(at, f)| (*at, f.map(|v| 1.5 * v))).collect();
    let combined = results.combination("C").unwrap();
    let found = combined.story("P1").unwrap().bottom;
    // The surface load is on 6 m², with factor −2.
    let l_sum: f64 = l.iter().map(|(_, f)| f[1]).sum();
    near(found[1], l_sum - 2.0 * 4e3 * 6.0, 1e6);
    let wall = combined.story("P2").unwrap().group("wall").unwrap();
    assert!(wall.bottom[1] != 0.0 && wall.top[1] != wall.bottom[1]);
    // A group that starts above does not reach the first story.
    assert!(combined.story("P1").unwrap().group("upper").is_none());
    assert!(combined.story("P2").unwrap().group("upper").is_some());
}

#[test]
fn a_heated_brace_leaves_no_story_force() {
    let mut s = building();
    s.temperature_load("T", 210, 1e-5, 40.0, [0.0; 2]);
    let results = s.static_linear().unwrap();
    let case = results.case("T").unwrap();
    balance(&results, case, &[]);
    let brace = case.story("P1").unwrap().group("braces").unwrap();
    // In compression it pushes its lower end down and outward.
    assert!(brace.bottom[0].abs() > 1e3, "{:?}", brace.bottom);
    let n = case.member(210).unwrap().stations[0].forces[0];
    let length = math::sqrt(52.0);
    near(brace.bottom[0], n * 6.0 / length, n.abs());
    near(brace.bottom[2], n * 4.0 / length, n.abs());
}

#[test]
fn drifts_are_those_of_the_vertical_lines() {
    let mut s = building();
    s.node_load("L", 21, [5e4, 9e4, 0.0, 0.0, 0.0, 0.0]);
    let results = s.static_linear().unwrap();
    let case = results.case("L").unwrap();
    let u = |id: u32, axis: usize| case.node(id).unwrap().displacements[axis];
    let story = case.story("P2").unwrap();
    for (axis, range) in [story.drift_x, story.drift_y].into_iter().enumerate() {
        let range = range.unwrap();
        let all: Vec<_> = (0..6)
            .map(|k| (u(20 + k, axis) - u(10 + k, axis)) / 3.0)
            .collect();
        let max = all.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let min = all.iter().copied().fold(f64::INFINITY, f64::min);
        assert_eq!([range.max.value, range.min.value], [max, min]);
        assert_eq!(all[range.max.node as usize - 20], max);
        assert_eq!(all[range.min.node as usize - 20], min);
        assert!(max > min);
        assert_eq!(range.peak().value, max);
    }
}

/// Four cantilever columns under a floor that is only rigid in its plane.
fn table() -> Structure {
    let mut s = Structure::space();
    s.material("m", &[("E", 2e11), ("G", 8e10), ("rho", 0.0)]);
    for (name, iy, iz) in [("a", 1e-4, 3e-4), ("b", 2e-4, 5e-4)] {
        s.section(name, &[("A", 0.01), ("J", 1e-6), ("Iy", iy), ("Iz", iz)]);
    }
    for (k, [x, y]) in [[1.0, 1.0], [9.0, 1.0], [9.0, 5.0], [1.0, 5.0]]
        .into_iter()
        .enumerate()
    {
        let k = k as u32;
        s.node(k + 1, [x, y, 0.0]).node(k + 5, [x, y, 3.0]);
        s.member(k + 1, [k + 1, k + 5], if k == 1 { "b" } else { "a" }, "m");
        s.fixed(k + 1);
    }
    s.diaphragm(5, &[6, 7, 8]);
    s.story("P1", 0.0, 3.0);
    s
}

#[test]
fn centers_match_the_stiffness_and_the_mass_of_each_column() {
    let mut s = table();
    s.mass(5, [100.0, 100.0, 0.0, 0.0, 0.0, 0.0])
        .mass(7, [300.0, 300.0, 0.0, 0.0, 0.0, 0.0])
        // At the base: outside the story.
        .mass(1, [900.0, 900.0, 0.0, 0.0, 0.0, 0.0]);
    s.case("L");
    for results in [s.static_linear().unwrap(), s.modal(2).unwrap()] {
        let story = &results.stories[0];
        assert_eq!(story.mass, [400.0, 400.0]);
        assert_eq!(story.center_of_mass, Some([7.0, 4.0]));
        let [x, y] = story.center_of_rigidity.unwrap();
        // Local z is X: along X the columns bend about y, and along Y about z.
        near(
            x,
            (3.0 * 1.0 + 5.0 * 9.0 + 3.0 * 9.0 + 3.0 * 1.0) / 14.0,
            10.0,
        );
        near(
            y,
            (1.0 * 1.0 + 2.0 * 1.0 + 1.0 * 5.0 + 1.0 * 5.0) / 5.0,
            10.0,
        );
    }
    // A force through the center does not turn the floor.
    let [x, _] = s.static_linear().unwrap().stories[0]
        .center_of_rigidity
        .unwrap();
    s.node_load("L", 5, [0.0, 1e4, 0.0, 0.0, 0.0, 1e4 * (x - 1.0)]);
    let results = s.static_linear().unwrap();
    let turned = results.case("L").unwrap().node(5).unwrap();
    assert!(turned.rz().abs() < 1e-12 && turned.uy() > 1e-5);
}

#[test]
fn second_order_moments_include_the_weight_on_the_drift() {
    let mut s = Structure::plane();
    s.node(1, [0.0; 3]).node(2, [0.0, 4.0, 0.0]);
    s.material("m", &[("E", 2e11)])
        .section("s", &[("A", 0.01), ("I", 1e-5)]);
    s.member(1, [1, 2], "s", "m");
    s.fixed(1).story("P1", 0.0, 4.0);
    s.node_load("P", 2, [0.0, -1e5, 0.0, 0.0, 0.0, 0.0]);
    s.node_load("H", 2, [1e3, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let results = s.p_delta(("P", 1.0), ("H", 1.0)).unwrap();
    let case = results.combination("pDelta").unwrap();
    let story = case.story("P1").unwrap();
    let u = case.node(2).unwrap().ux();
    near(story.bottom[0], 1e3, 1e5);
    near(story.bottom[1], -1e5, 1e5);
    // Global moment about Z of forces applied at the height, on the deflected top.
    near(story.bottom[5], -(1e3 * 4.0 + 1e5 * u), 1e5);
    near(story.drift_x.unwrap().max.value, u / 4.0, 1.0);
    assert!(u > 1.2 * 1e3 * 64.0 / (3.0 * 2e6), "{u}");
}

#[test]
fn ground_motion_gives_the_extremes_of_each_story_in_time() {
    let mut s = table();
    s.mass(6, [4e3, 7e3, 0.0, 0.0, 0.0, 1e3]);
    s.allow_experimental();
    let accelerations: Vec<_> = (0..60).map(|i| f64::from((i * 7) % 11) - 5.0).collect();
    let motion = |direction| GroundMotion {
        direction,
        accelerations: accelerations.clone(),
    };
    let results = s
        .time_history(&TimeHistoryOptions {
            modes: 3,
            motions: vec![motion([1.0, 0.0, 0.0]), motion([0.0, 0.5, 0.0])],
            time_step: 0.05,
            damping: 0.05,
            nodes: vec![5, 6, 7, 8],
            ..Default::default()
        })
        .unwrap();
    let history = results.time_history().unwrap();
    let step = (history.peaks[0].time / 0.05).round() as usize;
    let peak = results.case("peak1").unwrap().story("P1").unwrap();
    for axis in 0..2 {
        near(peak.bottom[axis], history.base_shear[step][axis], 1e5);
    }
    let [max, min] = ["maximum", "minimum"].map(|c| results.case(c).unwrap().story("P1").unwrap());
    let record = |axis: usize| {
        let nodes = history.nodes.iter();
        nodes
            .flat_map(|n| n.displacements.iter().map(|u| u[axis] / 3.0))
            .fold([f64::NEG_INFINITY, f64::INFINITY], |[a, b], v| {
                [a.max(v), b.min(v)]
            })
    };
    for (axis, [high, low]) in [
        (0, [max.drift_x, min.drift_x]),
        (1, [max.drift_y, min.drift_y]),
    ] {
        let [a, b] = record(axis);
        // The extremes also look between the points of the record.
        let (high, low) = (high.unwrap().max.value, low.unwrap().min.value);
        assert!(high >= a - 1e-15 && high < 1.2 * a, "{high} {a}");
        assert!(low <= b + 1e-15 && low > 1.2 * b, "{low} {b}");
    }
}

#[test]
fn units_convert_and_errors_name_the_story() {
    let mut si = table();
    si.node_load("L", 6, [5e4, 0.0, -1e5, 0.0, 0.0, 0.0]);
    si.mass(6, [1e3, 1e3, 0.0, 0.0, 0.0, 0.0]);
    let si = si.static_linear().unwrap();
    let mut s = Structure::space().with_units(UnitSystem::NewtonMillimeter);
    s.node(1, [0.0; 3]).node(2, [0.0, 0.0, 3000.0]);
    s.material("m", &[("E", 2e5), ("G", 8e4)]);
    s.section("a", &[("A", 1e4), ("J", 1e6), ("Iy", 1e8), ("Iz", 1e8)]);
    s.member(1, [1, 2], "a", "m");
    s.fixed(1).story("P1", 0.0, 3000.0);
    s.node_load("L", 2, [5e4, 0.0, 0.0, 0.0, 0.0, 0.0]);
    s.mass(2, [2.0, 2.0, 0.0, 0.0, 0.0, 0.0]);
    let results = s.static_linear().unwrap();
    let story = results.case("L").unwrap().story("P1").unwrap();
    near(story.bottom[0], 5e4, 5e4);
    near(story.bottom[4], 1.5e8, 1.5e8);
    near(results.stories[0].top, 3000.0, 3000.0);
    near(results.stories[0].mass[0], 2.0, 1.0);
    // P L³/(3 E I) over the height: a drift has no units.
    near(
        story.drift_x.unwrap().max.value,
        5e4 * 9e6 / (6e5 * 1e8),
        1.0,
    );
    assert_eq!(si.stories[0].groups, []);
    near(
        si.case("L").unwrap().story("P1").unwrap().bottom[2],
        -1e5,
        1e5,
    );

    type Edit = fn(&mut Structure);
    let cases: [(Edit, &str); 8] = [
        (|s| _ = s.story("P1", 0.0, 3.0), "ENG-E-0002"),
        (|s| _ = s.story("P2", 3.0, 3.0), "ENG-E-0010"),
        (|s| _ = s.story("P2", 3.0, 6.0), "ENG-E-0010"),
        (|s| _ = s.group("g", &[77], &[]), "ENG-E-0003"),
        (|s| _ = s.group("g", &[], &[1]), "ENG-E-0003"),
        (|s| _ = s.group("g", &[1, 1], &[]), "ENG-E-0002"),
        (|s| _ = s.group("g", &[], &[]), "ENG-E-0010"),
        (
            |s| _ = s.group("g", &[1], &[]).group("g", &[2], &[]),
            "ENG-E-0002",
        ),
    ];
    for (edit, code) in cases {
        let mut s = table();
        s.support(5, &[Dof::Uz]).case("L");
        edit(&mut s);
        let error = s.static_linear().unwrap_err();
        assert!(format!("{error:?}").contains(code), "{error:?}");
    }
}
