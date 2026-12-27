//! `model.rigid_links` and `model.edge_moments` in `stagedConstruction`. The arms of a member,
//! `offset_i` and `offset_j`, are the same mechanics inside the element, so they are the
//! comparison of the links; the moments are those of statics. See `provenance/ENG-ASM-002.md`
//! and `provenance/ENG-ANL-024.md`.
use engine_api::*;
use serde_json::json;

#[track_caller]
fn close(a: &[f64], b: &[f64], tolerance: f64) {
    let size = b.iter().fold(1e-300_f64, |m, v| m.max(v.abs()));
    for (x, y) in a.iter().zip(b) {
        assert!((x - y).abs() <= tolerance * size, "{a:?} is not {b:?}");
    }
}

fn acts(case: &str, only_new: bool) -> StageLoad {
    StageLoad {
        case: case.into(),
        factor: 1.0,
        only_new,
    }
}

fn stage(id: &str, time: f64, add: &[u32], loads: Vec<StageLoad>) -> ConstructionStage {
    ConstructionStage {
        id: id.into(),
        time,
        add: add.to_vec(),
        age: (!add.is_empty()).then_some(7.0),
        loads,
        ..Default::default()
    }
}

/// Creeps, shrinks, and hardens.
fn concrete(parts: &[u32]) -> AgeingMaterial {
    AgeingMaterial {
        id: "c".into(),
        parts: parts.to_vec(),
        modulus: Some(AgeCurve::Exponential {
            rate: 0.1,
            reference: 28.0,
            power: 0.5,
        }),
        creep: Some(CreepCoefficient::Terms(vec![CreepTerm {
            factor: 5.0,
            age_shift: 0.1,
            age_power: 0.2,
            delay: 400.0,
            power: 1.0,
            exponent: 0.3,
        }])),
        shrinkage: Some(AgeCurve::Growth {
            value: -4e-4,
            start: 1.0,
            delay: 90.0,
            power: 1.0,
            exponent: 1.0,
        }),
        ageing_coefficient: None,
    }
}

/// Portal whose left column ends 0.5 m below its top and whose beam, which comes later, hangs
/// below and beside both. With links, the beam has nodes of its own.
fn portal(space: bool, links: bool) -> Structure {
    let mut s = if space {
        Structure::space()
    } else {
        Structure::plane()
    };
    s.material("c", &[("E", 30e9), ("G", 12.5e9)]);
    let inertia: &[(&str, f64)] = if space {
        &[("A", 0.16), ("J", 3e-3), ("Iy", 2.1e-3), ("Iz", 1.6e-3)]
    } else {
        &[("A", 0.16), ("I", 2.1e-3)]
    };
    s.section("s", inertia);
    let p = |x: f64, side: f64, up: f64| if space { [x, side, up] } else { [x, up, 0.0] };
    s.node(1, [0.0; 3]).node(2, p(6.0, 0.0, 0.0));
    s.node(3, p(0.0, 0.0, 4.0)).node(4, p(6.0, 0.0, 4.0));
    s.fixed(1).fixed(2);
    s.member(2, [2, 4], "s", "c");
    if links {
        s.node(5, p(0.3, 0.2, 3.6)).node(6, p(5.7, 0.2, 3.6));
        s.node(7, p(0.0, 0.0, 3.5));
        s.member(1, [1, 7], "s", "c");
        s.member(3, [5, 6], "s", "c");
        s.rigid_link(3, &[5, 7], &[]).rigid_link(4, &[6], &[]);
    } else {
        s.member(1, [1, 3], "s", "c")
            .offsets([0.0; 3], p(0.0, 0.0, -0.5));
        s.member(3, [3, 4], "s", "c")
            .offsets(p(0.3, 0.2, -0.4), p(-0.3, 0.2, -0.4));
    }
    let load = |along: f64, side: f64, up: f64| {
        let [x, y, z] = p(along, side, up);
        [x, y, z, 0.0, 0.0, 0.0]
    };
    s.node_load("columns", 3, load(9e3, 4e3, -6e5));
    s.node_load("columns", 4, load(0.0, -3e3, -4e5));
    s.uniform_load("beam", 3, p(0.0, 0.0, -2e4));
    s.node_load("wind", 3, load(2e4, 5e3, 0.0));
    if space {
        s.story("one", 0.0, 4.0);
    }
    s.allow_experimental();
    s
}

fn life(second_order: bool) -> StagedOptions {
    let mut windy = stage("windy", 300.0, &[], vec![acts("wind", false)]);
    windy.settlements = vec![(2, Dof::Uy, -0.004)];
    let mut gone = stage("gone", 6000.0, &[], vec![]);
    gone.remove = vec![3];
    let mut stages = vec![
        stage("columns", 10.0, &[1, 2], vec![acts("columns", false)]),
        stage("beam", 40.0, &[3], vec![acts("beam", true)]),
        windy,
        stage("old", 5000.0, &[], vec![]),
        gone,
    ];
    for stage in &mut stages {
        // A beam between offsets starts on the turned ends only in this way.
        stage.deformed = second_order;
    }
    StagedOptions {
        stages,
        materials: vec![concrete(&[1, 2, 3])],
        combinations: vec![StageCombination {
            id: "U".into(),
            stage: "old".into(),
            factor: 1.3,
            prestress_factor: 1.0,
            loads: vec![("wind".into(), 1.5)],
            primary: false,
        }],
        steps: Some(6),
        changes: true,
        second_order,
        ..Default::default()
    }
}

/// Movements, then forces, of the nodes that both models have.
fn nodes(case: &CaseResults) -> [Vec<f64>; 2] {
    let all: Vec<_> = (1..=4).map(|id| case.node(id).unwrap()).collect();
    [
        all.iter().flat_map(|n| n.displacements).collect(),
        all.iter().flat_map(|n| n.reactions).collect(),
    ]
}

#[test]
fn links_that_appear_in_other_stages_are_the_arms_of_members() {
    for (space, second_order) in [(true, false), (false, false), (false, true)] {
        let options = life(second_order);
        let [linked, whole] = [true, false].map(|links| {
            let s = portal(space, links);
            s.staged_construction(&options).unwrap()
        });
        let mut pairs: Vec<_> = linked.cases.iter().zip(&whole.cases).collect();
        pairs.push((
            linked.combination("U").unwrap(),
            whole.combination("U").unwrap(),
        ));
        let changes = |r: &Results| {
            let stages = r.staged.as_ref().unwrap().stages.clone();
            stages
                .into_iter()
                .filter_map(|s| s.change)
                .collect::<Vec<_>>()
        };
        let [a, b] = [&linked, &whole].map(changes);
        assert_eq!(a.len(), 5);
        pairs.extend(a.iter().zip(&b));
        for (a, b) in pairs {
            for (a, b) in nodes(a).iter().zip(&nodes(b)) {
                close(a, b, 1e-7);
            }
            if space {
                // The beam with its own nodes hangs inside the story, and its load with it: only
                // the horizontal force of the top is the same.
                let [a, b] = [a, b].map(|c| {
                    let story = c.story("one").unwrap();
                    // And its size: with time alone the loads do not change.
                    [&story.bottom[..], &story.top[..2], &[1e4]].concat()
                });
                close(&a, &b, 1e-7);
            }
        }
    }
}

#[test]
fn a_levelled_slave_follows_its_master_from_then_on() {
    let r = portal(true, true)
        .staged_construction(&life(false))
        .unwrap();
    let at = |name: &str, node: u32| {
        let found = r.case(name).unwrap().node(node).unwrap();
        found.displacements
    };
    let arm = [0.3, 0.2, -0.4];
    // Since it appeared: the movements of the master before that are not its own.
    let before = r.staged.as_ref().unwrap().stages[1].change.as_ref();
    assert!(before.is_some() && at("columns", 5) == [0.0; 6] && at("columns", 3)[2] < -1e-5);
    let [first, last] = ["beam", "old"].map(|n| (at(n, 3), at(n, 5)));
    let moved = |k: usize| last.0[k] - first.0[k];
    let [rx, ry, rz] = [3, 4, 5].map(moved);
    let turned = [
        ry * arm[2] - rz * arm[1],
        rz * arm[0] - rx * arm[2],
        rx * arm[1] - ry * arm[0],
    ];
    let expected: Vec<_> = (0..3).map(|k| moved(k) + turned[k]).collect();
    let found: Vec<_> = (0..3).map(|k| last.1[k] - first.1[k]).collect();
    close(&found, &expected, 1e-9);
}

/// A column that has already bent receives a bracket at the place of the drawings, with a post
/// and a load on it. The moment of its base is, by statics, that of each load where it is.
#[test]
fn the_arm_of_a_late_link_counts_what_its_master_had_moved() {
    let mut s = Structure::plane();
    s.material("c", &[("E", 30e9)]);
    s.section("s", &[("A", 0.16), ("I", 1e-3)]);
    s.node(1, [0.0; 3]).node(2, [0.0, 6.0, 0.0]);
    s.node(3, [0.8, 6.0, 0.0]).node(4, [0.8, 7.5, 0.0]);
    s.fixed(1);
    s.member(1, [1, 2], "s", "c");
    s.member(2, [3, 4], "s", "c");
    s.rigid_link(2, &[3], &[]);
    let (push, weight, late) = (2e3, 3e4, 2e4);
    s.node_load("first", 2, [push, -weight, 0.0, 0.0, 0.0, 0.0]);
    s.node_load("late", 4, [0.0, -late, 0.0, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    let options = StagedOptions {
        stages: vec![
            stage("first", 10.0, &[1], vec![acts("first", false)]),
            stage("late", 200.0, &[2], vec![acts("late", false)]),
            stage("old", 5000.0, &[], vec![]),
        ],
        materials: vec![concrete(&[1])],
        second_order: true,
        ..Default::default()
    };
    let r = s.staged_construction(&options).unwrap();
    for name in ["late", "old"] {
        let case = r.case(name).unwrap();
        let along = |id: u32| case.node(id).unwrap().displacements[0];
        let expected = push * 6.0 + weight * along(2) + late * (0.8 + along(4));
        close(&[case.node(1).unwrap().reactions[5]], &[expected], 1e-4);
        // Leaving out what the top had moved before the bracket would be this far off.
        let first = r.case("first").unwrap().node(2).unwrap();
        assert!(late * first.displacements[0] > 1e-3 * expected);
    }
}

#[test]
fn an_arm_and_a_floor_take_loads_and_settlements() {
    // Columns under a floor; from one of them an arm goes to a node that nothing else reaches,
    // and a hanger appears later from the floor. All of it in one stage is the static solution.
    let build = || {
        let mut s = portal(true, true);
        for (i, y) in [(11, 5.0), (12, 9.0)] {
            s.node(i, [0.0, y, 4.0]).node(i + 10, [0.0, y, 0.0]);
            s.member(i, [i + 10, i], "s", "c");
            s.fixed(i + 10);
        }
        s.node(30, [1.0, 9.0, 4.6]).node(31, [2.0, 9.5, 4.6]);
        s.rigid_link(12, &[30], &[]).rigid_link(30, &[31], &[]);
        s.diaphragm(3, &[4, 11, 12]);
        s.node_load("wind", 31, [3e3, -2e3, -5e3, 0.0, 0.0, 100.0]);
        s
    };
    let s = build();
    let one = StagedOptions {
        stages: vec![stage(
            "all",
            0.0,
            &[1, 2, 3, 11, 12],
            ["columns", "beam", "wind"].map(|c| acts(c, false)).to_vec(),
        )],
        ..Default::default()
    };
    let staged = s.staged_construction(&one).unwrap();
    let mut whole = build();
    whole.combination("U", &[("columns", 1.0), ("beam", 1.0), ("wind", 1.0)]);
    let whole = whole.static_linear().unwrap();
    let ids = [1, 2, 3, 4, 5, 6, 7, 11, 12, 21, 22, 30, 31];
    let read = |case: &CaseResults, forces: bool| -> Vec<f64> {
        let nodes = ids.iter().map(|id| case.node(*id).unwrap());
        nodes
            .flat_map(|n| if forces { n.reactions } else { n.displacements })
            .collect()
    };
    for forces in [false, true] {
        close(
            &read(staged.case("all").unwrap(), forces),
            &read(whole.combination("U").unwrap(), forces),
            1e-9,
        );
    }
    // A master that settles takes its slaves along.
    let mut s = Structure::plane();
    s.material("c", &[("E", 30e9)]);
    s.section("s", &[("A", 0.16), ("I", 1e-3)]);
    s.node(1, [0.0; 3]).node(2, [0.5, 1.0, 0.0]);
    s.node(3, [0.5, 4.0, 0.0]);
    s.fixed(1).member(1, [2, 3], "s", "c");
    s.rigid_link(1, &[2], &[]);
    s.allow_experimental();
    let mut only = stage("s", 0.0, &[1], vec![]);
    only.settlements = vec![(1, Dof::Uy, -0.01), (1, Dof::Rz, 0.002)];
    let options = StagedOptions {
        stages: vec![only],
        ..Default::default()
    };
    let r = s.staged_construction(&options).unwrap();
    let top = r.case("s").unwrap().node(3).unwrap().displacements;
    close(&top, &[-0.008, -0.009, 0.0, 0.0, 0.0, 0.002], 1e-9);
}

/// Cantilever slab 1 m wide in two pours, without Poisson.
#[test]
fn a_support_has_the_moment_of_the_load_after_each_pour() {
    let mut s = Structure::space();
    s.material("c", &[("E", 30e9), ("G", 15e9)]);
    for i in 0..=4 {
        for j in 0..2 {
            s.node(1 + i + 10 * j, [f64::from(i), f64::from(j), 0.0]);
        }
    }
    for i in 1..=4 {
        s.shell(i, [i, i + 1, i + 11, i + 10], 0.2, "c", None);
        // At the free side of each element.
        for node in [i + 1, i + 11] {
            let force = [0.0, 0.0, -5e3, 0.0, 0.0, 0.0];
            s.node_load(&format!("p{i}"), node, force);
        }
    }
    s.fixed(1).fixed(11);
    s.edge_moments(&[1, 2, 3, 4]);
    s.allow_experimental();
    let combination = StageCombination {
        id: "U".into(),
        stage: "old".into(),
        factor: 1.35,
        prestress_factor: 1.0,
        loads: vec![("p4".into(), 1.5)],
        primary: false,
    };
    let mut options = StagedOptions {
        stages: vec![
            stage("first", 10.0, &[1, 2], vec![acts("p2", false)]),
            stage("second", 60.0, &[3, 4], vec![]),
            stage("loaded", 90.0, &[], vec![acts("p4", false)]),
            stage("old", 5000.0, &[], vec![]),
        ],
        materials: vec![concrete(&[1, 2, 3, 4])],
        combinations: vec![combination],
        changes: true,
        ..Default::default()
    };
    // Mx of a corner at the start of a shell; the second is 1 m further.
    let start = |case: &CaseResults, shell: u32, corner: usize| {
        let found = case.shells.iter().find(|s| s.id == shell).unwrap();
        found.points[corner].resultants[3].abs()
    };
    for second_order in [false, true] {
        options.second_order = second_order;
        let r = s.staged_construction(&options).unwrap();
        let case = |name: &str| r.case(name).unwrap();
        let p = 1e4;
        for (name, shell, expected) in [
            ("first", 1, 2.0 * p),
            ("first", 2, p),
            ("second", 1, 2.0 * p),
            ("loaded", 1, 6.0 * p),
            ("loaded", 2, 4.0 * p),
            ("loaded", 3, 2.0 * p),
            ("old", 1, 6.0 * p),
            ("old", 4, p),
        ] {
            for corner in [1, 4] {
                close(&[start(case(name), shell, corner)], &[expected], 1e-6);
            }
        }
        let u = 1.35 * 6.0 * p + 1.5 * 4.0 * p;
        close(&[start(r.combination("U").unwrap(), 1, 1)], &[u], 1e-6);
        let change = |i: usize| {
            let stages = &r.staged.as_ref().unwrap().stages;
            start(stages[i].change.as_ref().unwrap(), 1, 1)
        };
        close(&[change(1) + p], &[p], 1e-6);
        close(&[change(2)], &[4.0 * p], 1e-6);
    }
}

/// A plate that twists, in two halves: the second, without load, changes nothing in the first.
/// In a single stage it is the static solution.
#[test]
fn a_new_pour_without_load_leaves_the_moments_of_its_neighbours() {
    let n = 4_u32;
    let mut s = Structure::space();
    s.material("c", &[("E", 30e9), ("G", 12e9)]);
    for j in 0..=n {
        for i in 0..=n {
            let id = 1 + i + 10 * j;
            s.node(id, [f64::from(i) * 0.7, f64::from(j) * 0.6, 0.0]);
        }
    }
    let mut halves = [vec![], vec![]];
    for j in 0..n {
        for i in 0..n {
            let (id, a) = (100 + i + 10 * j, 1 + i + 10 * j);
            s.shell(id, [a, a + 1, a + 11, a + 10], 0.18, "c", None);
            s.surface_load("q", id, [0.0, 0.0, -8e3]);
            halves[usize::from(i >= n / 2)].push(id);
        }
    }
    for id in [1, 11, 21, 31, 41, 2, 3, 5] {
        s.fixed(id);
    }
    let all = halves.concat();
    s.edge_moments(&all).allow_experimental();
    let run = |stages: Vec<ConstructionStage>| {
        let options = StagedOptions {
            stages,
            changes: true,
            ..Default::default()
        };
        s.staged_construction(&options).unwrap()
    };
    let moments = |case: &CaseResults, ids: &[u32]| -> Vec<f64> {
        let shells = case.shells.iter().filter(|s| ids.contains(&s.id));
        let points = shells.flat_map(|s| &s.points);
        points.flat_map(|p| p.resultants[3..6].to_vec()).collect()
    };
    let whole = s.static_linear().unwrap();
    let one = run(vec![stage("one", 0.0, &all, vec![acts("q", false)])]);
    close(
        &moments(one.case("one").unwrap(), &all),
        &moments(whole.case("q").unwrap(), &all),
        1e-9,
    );
    let two = run(vec![
        stage("first", 0.0, &halves[0], vec![acts("q", true)]),
        stage("cast", 0.0, &halves[1], vec![]),
        stage("loaded", 0.0, &[], vec![acts("q", false)]),
    ]);
    let [first, cast, loaded] =
        ["first", "cast", "loaded"].map(|n| moments(two.case(n).unwrap(), &halves[0]));
    close(&cast, &first, 1e-9);
    // What a load does on the whole plate does not depend on what was there before.
    let change = two.staged.as_ref().unwrap().stages[2].change.as_ref();
    let change = moments(change.unwrap(), &halves[0]);
    close(
        &change,
        &moments(whole.case("q").unwrap(), &halves[0]),
        1e-9,
    );
    let sum: Vec<_> = cast.iter().zip(&change).map(|(a, b)| a + b).collect();
    close(&loaded, &sum, 1e-9);
}

#[test]
fn columns_find_the_levels_that_links_bring() {
    let s = portal(true, true);
    let mut options = life(false);
    options.stages.pop();
    options.shortening = Some(ShorteningOptions {
        columns: vec![("left".into(), vec![1, 3]), ("right".into(), vec![2, 4])],
        reference: "right".into(),
        stage: "old".into(),
    });
    let r = s.staged_construction(&options).unwrap();
    let columns = &r.staged.as_ref().unwrap().columns;
    let down = -r.case("old").unwrap().node(3).unwrap().displacements[2];
    close(&[columns[0].levels[1].after], &[down], 1e-12);
    assert_eq!(json!(columns[0].levels[1].stage), json!("columns"));
}
