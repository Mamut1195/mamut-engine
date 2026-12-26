//! `stagedConstruction` through `Structure`: what the core does not test, which is the parts of
//! the model, tendons over members and shells, the design with the names of the stages, and
//! units. See `provenance/ENG-ANL-019.md` and the two after it.
use engine_api::*;
use serde_json::json;

#[track_caller]
fn near(actual: f64, expected: f64, error: f64) {
    assert!(
        (actual - expected).abs() <= error,
        "{actual} is not {expected}"
    );
}

fn all(s: &Structure) -> Vec<u32> {
    let document = s.document(json!({"method": "linearStatic"}));
    let lists = ["members", "springs", "shells"];
    let ids = lists
        .iter()
        .flat_map(|l| document["model"][l].as_array().cloned());
    ids.flatten()
        .map(|m| m["id"].as_u64().unwrap() as u32)
        .collect()
}

fn acts(case: &str) -> StageLoad {
    StageLoad {
        case: case.into(),
        factor: 1.0,
        only_new: false,
    }
}

/// Two floors on columns and a wall, without symmetry, with a load `q` times its values.
fn building(scale: f64) -> Structure {
    let mut s = Structure::space();
    s.material("c", &[("E", 28e9), ("G", 11.6e9)]);
    s.section(
        "col",
        &[("A", 0.16), ("Iy", 2.1e-3), ("Iz", 2.3e-3), ("J", 3.6e-3)],
    );
    s.section("bar", &[("A", 2e-3)]);
    let plan = [[0.0, 0.0], [6.0, 0.0], [7.0, 5.0], [0.0, 4.0]];
    for (floor, z) in [0.0, 3.0, 6.5].into_iter().enumerate() {
        for (i, [x, y]) in plan.iter().enumerate() {
            s.node((10 * floor + i + 1) as u32, [*x, *y, z]);
        }
    }
    for floor in 0..2u32 {
        for i in [2, 3] {
            let ends = [10 * floor + i, 10 * floor + 10 + i];
            s.member(10 * floor + i, ends, "col", "c");
        }
        let below = 10 * floor;
        s.shell(
            100 + floor,
            [below + 1, below + 4, below + 14, below + 11],
            0.2,
            "c",
            None,
        );
        let level = below + 10;
        s.shell(
            200 + floor,
            [level + 1, level + 2, level + 3, level + 4],
            0.15,
            "c",
            None,
        );
        s.surface_load("q", 200 + floor, [0.0, 0.0, -6e3 * scale]);
        s.diaphragm(level + 1, &[level + 2, level + 3, level + 4]);
        s.node_load("q", level + 1, [90e3, 20e3, 0.0, 0.0, 0.0, 30e3]);
        s.story(
            &format!("p{floor}"),
            if floor == 0 { 0.0 } else { 3.0 },
            if floor == 0 { 3.0 } else { 6.5 },
        );
    }
    s.truss(50, [2, 13], "bar", "c");
    s.temperature_load("t", 50, 1e-5, 25.0, [0.0, 0.0]);
    s.temperature_load("t", 12, 1e-5, 15.0, [40.0, -20.0]);
    s.shell_temperature("t", &[200], 10.0, 30.0, Some(1e-5));
    for node in 1..=4 {
        s.fixed(node);
    }
    s.combination("U", &[("q", 1.0), ("t", 1.0)])
        .allow_experimental();
    s
}

/// The same results of both, with an error per unit of displacement and of force.
fn same(staged: &CaseResults, whole: &CaseResults, [move_, force]: [f64; 2]) {
    for (a, b) in staged.nodes.iter().zip(&whole.nodes) {
        assert_eq!(a.id, b.id);
        for i in 0..6 {
            near(a.displacements[i], b.displacements[i], move_);
            near(a.reactions[i], b.reactions[i], force);
        }
    }
    for (a, b) in staged.shells.iter().zip(&whole.shells) {
        for (a, b) in a.points.iter().zip(&b.points) {
            for (a, b) in a.resultants.iter().zip(&b.resultants) {
                near(*a, *b, force);
            }
        }
    }
    for (a, b) in staged.members.iter().zip(&whole.members) {
        for (a, b) in a.stations.iter().zip(&b.stations) {
            near(a.position, b.position, 1e-6);
            for i in 0..6 {
                near(a.forces[i], b.forces[i], force);
            }
        }
    }
    for (a, b) in staged.stories.iter().zip(&whole.stories) {
        assert_eq!(a.id, b.id);
        for i in 0..6 {
            near(a.bottom[i], b.bottom[i], 10.0 * force);
        }
    }
}

#[test]
fn a_building_in_one_stage_is_the_linear_solution() {
    let s = building(1.0);
    let whole = s.static_linear().unwrap();
    let whole = whole.combination("U").unwrap();
    let options = StagedOptions {
        stages: vec![ConstructionStage {
            id: "end".into(),
            add: all(&s),
            loads: vec![acts("q"), acts("t")],
            ..Default::default()
        }],
        ..Default::default()
    };
    let results = s.staged_construction(&options).unwrap();
    let staged = results.case("end").unwrap();
    same(staged, whole, [1e-12, 1e-4]);
    near(
        results.staged.as_ref().unwrap().stages[0].load[2],
        -6e3 * 2.0 * 29.0,
        1e-6,
    );
}

#[test]
fn second_order_in_one_stage_is_p_delta() {
    let s = building(300.0);
    let whole = s.p_delta_combinations().unwrap();
    let whole = whole.combination("U").unwrap();
    let options = StagedOptions {
        stages: vec![ConstructionStage {
            id: "end".into(),
            add: all(&s),
            loads: vec![acts("q"), acts("t")],
            ..Default::default()
        }],
        second_order: true,
        ..Default::default()
    };
    let staged = s.staged_construction(&options).unwrap();
    let staged = staged.case("end").unwrap();
    // In space the stages have also the second order of moments, shears, and torsion, which
    // moves by a millimeter the sections where a diagram turns.
    let bare = |case: &CaseResults| CaseResults {
        members: vec![],
        ..case.clone()
    };
    same(&bare(staged), &bare(whole), [2e-5, 500.0]);
    // It is not the linear solution.
    let linear = s.static_linear().unwrap();
    let linear = linear.combination("U").unwrap();
    let side = |c: &CaseResults| c.nodes.iter().find(|n| n.id == 23).unwrap().displacements[0];
    assert!((side(staged) / side(linear) - 1.0).abs() > 0.02);
}

#[test]
fn in_a_plane_second_order_in_one_stage_is_exactly_p_delta() {
    let mut s = Structure::plane();
    s.material("c", &[("E", 28e9)]);
    s.section("col", &[("A", 0.16), ("I", 2.1e-3)]);
    for (i, place) in [[0.0, 0.0], [0.5, 4.0], [7.0, 5.0], [8.0, -1.0]]
        .into_iter()
        .enumerate()
    {
        s.node(i as u32 + 1, [place[0], place[1], 0.0]);
    }
    for (id, ends) in [(1, [1, 2]), (2, [2, 3]), (3, [4, 3])] {
        s.member(id, ends, "col", "c");
    }
    s.fixed(1);
    s.support(4, &[Dof::Ux, Dof::Uy]);
    s.node_load("q", 2, [90e3, -2e6, 0.0, 0.0, 0.0, 0.0]);
    s.node_load("q", 3, [0.0, -3e6, 0.0, 0.0, 0.0, 0.0]);
    s.uniform_load("q", 2, [0.0, -40e3, 0.0]);
    s.combination("U", &[("q", 1.0)]).allow_experimental();
    let whole = s.p_delta_combinations().unwrap();
    let options = StagedOptions {
        stages: vec![ConstructionStage {
            id: "end".into(),
            add: all(&s),
            loads: vec![acts("q")],
            ..Default::default()
        }],
        second_order: true,
        ..Default::default()
    };
    let staged = s.staged_construction(&options).unwrap();
    let whole = whole.combination("U").unwrap();
    same(staged.case("end").unwrap(), whole, [1e-9, 0.1]);
    let linear = s.static_linear().unwrap();
    let side = |c: &CaseResults| c.nodes[1].displacements[0];
    let grows = side(whole) / side(linear.combination("U").unwrap());
    assert!((grows - 1.0).abs() > 0.05, "{grows}");
}

#[test]
fn a_spring_with_length_pushes_sideways_in_space() {
    // A vertical spring only along Z: its head has u = H / (ky + N/L), and a story sees it.
    let (length, k, soft, share) = (2.5, 8e6, 3e5, 0.7);
    let mut s = Structure::space();
    s.node(1, [1.0, 2.0, 0.0]).node(2, [1.0, 2.0, length]);
    s.support(1, &[Dof::Ux, Dof::Uy, Dof::Uz]);
    s.spring(1, &[1, 2], Dof::Uz, k);
    s.spring(2, &[2], Dof::Ux, 5.0 * soft);
    s.spring(3, &[2], Dof::Uy, soft);
    s.story("one", 0.0, length);
    let down = share * soft * length;
    s.node_load("q", 2, [0.0, 700.0, -down, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    let options = StagedOptions {
        stages: vec![ConstructionStage {
            id: "end".into(),
            add: all(&s),
            loads: vec![acts("q")],
            ..Default::default()
        }],
        second_order: true,
        ..Default::default()
    };
    let results = s.staged_construction(&options).unwrap();
    let case = results.case("end").unwrap();
    let side = 700.0 / (soft * (1.0 - share));
    near(case.nodes[1].displacements[1], side, 1e-10);
    near(case.nodes[0].reactions[1], down / length * side, 1e-6);
    near(case.stories[0].bottom[1].abs(), down / length * side, 1e-6);
    near(case.stories[0].bottom[2].abs(), down, 1e-6);
}

#[test]
fn creep_that_will_buckle_a_column_warns_with_its_critical_load() {
    // Euler for a cantilever, with E / (1 + 1.6), at both sides of it.
    let (l, inertia) = (6.0, 4e-4);
    let critical = 9.869_604_401_089_358 * 30e9 * inertia / (4.0 * l * l);
    let run = |share: f64| {
        let mut s = Structure::plane();
        s.material("c", &[("E", 30e9)]);
        s.section("col", &[("A", 0.09), ("I", inertia)]);
        s.node(1, [0.0; 3]).node(2, [0.0, l, 0.0]);
        s.member(1, [1, 2], "col", "c");
        s.fixed(1);
        s.node_load("p", 2, [50.0, -share * critical / 2.6, 0.0, 0.0, 0.0, 0.0]);
        s.allow_experimental();
        let options = StagedOptions {
            member_parts: Some(8),
            stages: vec![
                ConstructionStage {
                    id: "built".into(),
                    add: vec![1],
                    age: Some(28.0),
                    loads: vec![acts("p")],
                    ..Default::default()
                },
                ConstructionStage {
                    id: "year".into(),
                    time: 365.0,
                    ..Default::default()
                },
            ],
            materials: vec![AgeingMaterial {
                id: "c".into(),
                parts: vec![1],
                creep: Some(CreepCoefficient::Terms(vec![CreepTerm {
                    factor: 1.6,
                    age_shift: 0.0,
                    age_power: 0.0,
                    delay: 200.0,
                    power: 1.0,
                    exponent: 1.0,
                }])),
                ..Default::default()
            }],
            second_order: true,
            ..Default::default()
        };
        s.staged_construction(&options).unwrap()
    };
    let code = "API-W-LONG-TERM-BUCKLING";
    assert!(!run(0.99).to_json().contains(code));
    let results = run(1.25);
    let warned: Vec<_> = results
        .warnings()
        .filter(|w| w.contains("creep will make"))
        .collect();
    assert_eq!(warned.len(), 1);
    let cause = &warned[0];
    assert!(cause.contains("Stage built"), "{cause}");
    assert!(cause.contains("0.800 times"), "{cause}");
    assert!(cause.contains("in 1 more"), "{cause}");
}

#[test]
fn large_rotations_warn_and_say_where() {
    // A cantilever whose tip turns H L²/(2 EI), and a post that leans without a rotation.
    let run = |turn: f64, lean: f64| {
        let mut s = Structure::plane();
        s.material("c", &[("E", 30e9)]);
        s.section("bar", &[("A", 0.09), ("I", 1e-4)]);
        s.node(1, [0.0; 3]).node(2, [4.0, 0.0, 0.0]);
        s.node(3, [0.0, 9.0, 0.0]).node(4, [0.0, 11.0, 0.0]);
        s.member(1, [1, 2], "bar", "c");
        s.section("rod", &[("A", 0.09)]);
        s.truss(2, [3, 4], "rod", "c");
        s.fixed(1);
        s.support(3, &[Dof::Ux, Dof::Uy]);
        s.spring(3, &[4], Dof::Ux, 1e6);
        s.node_load("p", 2, [0.0, -turn * 2.0 * 3e6 / 16.0, 0.0, 0.0, 0.0, 0.0]);
        s.node_load("p", 4, [lean * 2.0 * 1e6, 0.0, 0.0, 0.0, 0.0, 0.0]);
        s.allow_experimental();
        let options = StagedOptions {
            stages: vec![ConstructionStage {
                id: "end".into(),
                add: vec![1, 2, 3],
                loads: vec![acts("p")],
                ..Default::default()
            }],
            second_order: true,
            ..Default::default()
        };
        let results = s.staged_construction(&options).unwrap();
        let small = |w: &String| w.contains("small rotations");
        let found = results.warnings().find(small);
        found.unwrap_or_default()
    };
    assert_eq!(run(0.09, -0.09), "");
    let warning = run(0.12, 0.0);
    assert!(
        warning.contains("node 2 in \"end\" turns 0.120 rad"),
        "{warning}"
    );
    assert!(warning.contains("error of 1 %"), "{warning}");
    let warning = run(0.12, -0.3);
    assert!(
        warning.contains("member 2 in \"end\" turns 0.300 rad"),
        "{warning}"
    );
    assert!(warning.contains("error of 5 %"), "{warning}");
}

/// Strip of shells of 6 m by 0.6 m by 0.12 m held at one end, turned in plan, with a tendon in
/// its middle, a load `push` along it at its end, and another one `down`.
fn blade(tension: Option<f64>, push: f64, down: f64) -> Result<Results, AnalysisFault> {
    let mut s = Structure::space();
    s.material("c", &[("E", 30e9), ("G", 15e9)]);
    let turn = |x: f64, y: f64| [0.8 * x - 0.6 * y, 0.6 * x + 0.8 * y, 2.0];
    let (n, m) = (12u32, 2u32);
    let at = |i: u32, j: u32| 1 + j + 100 * i;
    for i in 0..=n {
        for j in 0..=m {
            s.node(at(i, j), turn(0.5 * f64::from(i), 0.3 * f64::from(j)));
        }
    }
    let mut shells = vec![];
    for i in 0..n {
        for j in 0..m {
            let id = 1 + j + 10 * i;
            let corners = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            s.shell(id, corners, 0.12, "c", None);
            shells.push(id);
        }
    }
    for j in 0..=m {
        s.fixed(at(0, j));
        let share = if j == 1 { 0.5 } else { 0.25 };
        let push = push * share;
        s.node_load(
            "p",
            at(n, j),
            [-0.8 * push, -0.6 * push, -down * share, 0.0, 0.0, 0.0],
        );
    }
    s.allow_experimental();
    let tendon = |force| StagedTendon {
        id: "t".into(),
        line: TendonLine::Shells {
            shells: shells.clone(),
            from: turn(0.0, 0.3),
            to: turn(6.0, 0.3),
        },
        start: [0.0, 0.0],
        pieces: vec![TendonPiece {
            to: 6.0,
            offset: [0.0, 0.0],
            shape: TendonShape::Line,
        }],
        area: 1e-3,
        modulus: 195e9,
        stressing: Stressing::Force(force),
        bonded: true,
        relaxation: None,
        chords: Some(5),
    };
    s.staged_construction(&StagedOptions {
        stages: vec![ConstructionStage {
            id: "end".into(),
            add: shells.clone(),
            loads: vec![acts("p")],
            tendons: tension.iter().map(|_| "t".to_string()).collect(),
            ..Default::default()
        }],
        tendons: tension.map(tendon).into_iter().collect(),
        second_order: true,
        ..Default::default()
    })
}

#[test]
fn a_tendon_inside_shells_does_not_make_them_buckle() {
    // π²EI/(2L)² of the strip as a beam, a little below the one of a plate.
    let critical = 9.869_604_401_089_358 * 30e9 * 0.6 * 0.001_728 / 12.0 / 144.0;
    let tip = |tension, push| {
        let r = blade(tension, push, 500.0).unwrap();
        let nodes = &r.case("end").unwrap().nodes;
        nodes.iter().find(|n| n.id == 1202).unwrap().displacements[2]
    };
    let free = tip(None, 1.0);
    near(tip(Some(3.0 * critical), 1.0) / free, 1.0, 3e-3);
    let loaded = tip(None, 0.6 * critical);
    assert!(loaded / free > 2.0);
    near(
        tip(Some(3.0 * critical), 0.6 * critical) / loaded,
        1.0,
        1e-2,
    );
    let fault = blade(None, 1.1 * critical, 500.0).unwrap_err().to_string();
    assert!(fault.contains("Stage end: at time 0"), "{fault}");
    assert!(fault.contains("buckles"), "{fault}");
    assert!(blade(Some(3.0 * critical), 1.1 * critical, 500.0).is_err());
}

/// Slab of 8 m by 3 m on its short sides, turned in plan.
fn slab(units: UnitSystem) -> (Structure, Vec<u32>) {
    let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
    let mut s = Structure::space().with_units(units);
    s.material("c", &[("E", 30e9 * kilo), ("G", 15e9 * kilo)]);
    let turn = |x: f64, y: f64| [0.8 * x - 0.6 * y, 0.6 * x + 0.8 * y, 2.0];
    let (n, m) = (16u32, 6u32);
    let at = |i: u32, j: u32| 1 + i + 100 * j;
    for j in 0..=m {
        for i in 0..=n {
            s.node(at(i, j), turn(f64::from(i) * 0.5, f64::from(j) * 0.5));
        }
    }
    let mut shells = vec![];
    for j in 0..m {
        for i in 0..n {
            let id = 1000 + i + 100 * j;
            let corners = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            s.shell(id, corners, 0.25, "c", None);
            shells.push(id);
        }
    }
    for j in 0..=m {
        s.support(
            at(0, j),
            if j == 0 {
                &[Dof::Ux, Dof::Uy, Dof::Uz]
            } else {
                &[Dof::Uz]
            },
        );
        s.support(at(n, j), &[Dof::Uz]);
    }
    s.spring(5000, &[at(n, 0)], Dof::Ux, 1e3 * kilo);
    s.spring(5001, &[at(n, 0)], Dof::Uy, 1e3 * kilo);
    for shell in &shells {
        s.surface_load("dead", *shell, [0.0, 0.0, -8e3 * kilo]);
    }
    s.allow_experimental();
    (s, shells)
}

fn slab_options(shells: &[u32], units: UnitSystem) -> StagedOptions {
    let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
    // Three tendons that do not follow the mesh balance 8 kN/m² over 3 m: 8 P e / L² = 24.
    let e = 0.08;
    let force = 24e3 * 64.0 / (8.0 * e) / 3.0 * kilo;
    let turn = |x: f64, y: f64| [0.8 * x - 0.6 * y, 0.6 * x + 0.8 * y, 2.0];
    let tendons = [0.4, 1.5, 2.6].map(|y| StagedTendon {
        id: format!("y{y}"),
        line: TendonLine::Shells {
            shells: shells.to_vec(),
            from: turn(0.0, y),
            to: turn(8.0, y),
        },
        start: [0.0, 0.0],
        pieces: vec![TendonPiece {
            to: 8.0,
            offset: [0.0, 0.0],
            shape: TendonShape::Parabola([0.0, -e]),
        }],
        area: 1.2e-3,
        modulus: 195e9 * kilo,
        stressing: Stressing::Force(force),
        bonded: true,
        relaxation: None,
        chords: Some(16),
    });
    StagedOptions {
        stages: vec![
            ConstructionStage {
                id: "stress".into(),
                time: 7.0,
                add: shells.iter().copied().chain([5000, 5001]).collect(),
                age: Some(7.0),
                loads: vec![acts("dead")],
                tendons: tendons.iter().map(|t| t.id.clone()).collect(),
                ..Default::default()
            },
            ConstructionStage {
                id: "old".into(),
                time: 10000.0,
                ..Default::default()
            },
        ],
        materials: vec![AgeingMaterial {
            id: "slab".into(),
            parts: shells.to_vec(),
            creep: Some(CreepCoefficient::Table {
                ages: vec![1.0, 28.0],
                durations: vec![0.0, 10000.0],
                values: vec![vec![0.0, 3.0], vec![0.0, 2.0]],
            }),
            ageing_coefficient: Some(0.8),
            ..Default::default()
        }],
        tendons: tendons.to_vec(),
        ..Default::default()
    }
}

#[test]
fn tendons_over_a_slab_balance_its_load_and_lose_force_with_creep() {
    let (s, shells) = slab(UnitSystem::Si);
    let options = slab_options(&shells, UnitSystem::Si);
    let results = s.staged_construction(&options).unwrap();
    let case = results.case("stress").unwrap();
    let middle = |case: &CaseResults| {
        let shells = case.shells.iter().filter(|s| (s.id - 1000) % 100 == 7);
        let mean = |i: usize| {
            shells
                .clone()
                .map(|s| s.points[0].resultants[i])
                .sum::<f64>()
                / 6.0
        };
        [mean(0), mean(3)]
    };
    let force = 24e3 * 64.0 / (8.0 * 0.08);
    let [axial, moment] = middle(case);
    near(axial, -force / 3.0, 2e-3 * force / 3.0);
    // The load alone gives 64 kN·m/m.
    assert!(moment.abs() < 1.5e3, "{moment}");
    // Uniform compression creeps: the loss of a bonded tendon with the age-adjusted modulus.
    let phi = 3.0 - 6.0 / 27.0 * 1.0;
    let flexible = 1.0 / (30e9 * 0.75) * 3.0;
    let stiffness = 195e9 * 1.2e-3;
    let p = force / 3.0;
    let lost = phi * p * flexible / (1.0 / stiffness + (1.0 + 0.8 * phi) * flexible);
    let forces = results.tendon_forces("old", "y1.5").unwrap();
    let mean = forces.iter().sum::<f64>() / forces.len() as f64;
    near(p - mean, lost, 0.08 * lost);
    assert!(results.tendon_forces("stress", "y1.5").unwrap()[0] == p);
}

#[test]
fn units_do_not_change_a_staged_structure() {
    let (s, shells) = slab(UnitSystem::Si);
    let base = s
        .staged_construction(&slab_options(&shells, UnitSystem::Si))
        .unwrap();
    let units = UnitSystem::KilonewtonMeter;
    let (s, shells) = slab(units);
    let same = s
        .staged_construction(&slab_options(&shells, units))
        .unwrap();
    let forces = |r: &Results| r.tendon_forces("old", "y0.4").unwrap().to_vec();
    for (a, b) in forces(&base).iter().zip(forces(&same)) {
        near(a / 1e3, b, 1e-6);
    }
    let load = |r: &Results| r.staged.as_ref().unwrap().stages[1].load[2];
    near(load(&base) / 1e3, load(&same), 1e-9);
}

/// Beam of two spans of 10 m and 8 m with a tendon, in the vertical plane of X.
fn beam() -> (Structure, StagedOptions) {
    let mut s = Structure::space();
    s.material("c", &[("E", 32e9), ("G", 13e9)]);
    s.section(
        "b",
        &[("A", 0.24), ("Iy", 7.2e-3), ("Iz", 3.2e-3), ("J", 7e-3)],
    );
    for (id, x) in [(1, 0.0), (2, 10.0), (3, 18.0)] {
        s.node(id, [x, 0.0, 0.0]);
    }
    s.member(1, [1, 2], "b", "c");
    s.member(2, [2, 3], "b", "c");
    s.support(1, &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx]);
    s.support(2, &[Dof::Uy, Dof::Uz]);
    s.support(3, &[Dof::Uy, Dof::Uz]);
    for member in [1, 2] {
        s.uniform_load("dead", member, [0.0, 0.0, -12e3]);
        s.uniform_load("live", member, [0.0, 0.0, -9e3]);
    }
    s.allow_experimental();
    let piece = |to, offset, joint| TendonPiece {
        to,
        offset: [0.0, offset],
        shape: TendonShape::Smooth(joint),
    };
    let tendon = StagedTendon {
        id: "t".into(),
        line: TendonLine::Members(vec![1, 2]),
        start: [0.0, 0.0],
        pieces: vec![
            piece(4.0, -0.2, 0.0),
            piece(10.0, 0.2, 0.8),
            piece(14.0, -0.15, 0.2),
            piece(18.0, 0.0, 1.0),
        ],
        area: 8e-4,
        modulus: 195e9,
        stressing: Stressing::Jacks {
            pulls: vec![(true, 1.1e6, 0.005), (false, 1.1e6, 0.0)],
            friction: 0.19,
            wobble: 0.001,
        },
        bonded: true,
        relaxation: Some((
            1860e6,
            RelaxationLaw::Logarithmic {
                time: 0.0417,
                divisor: 45.0,
                threshold: 0.5,
            },
        )),
        chords: None,
    };
    let combination =
        |id: &str, factor: f64, prestress_factor: f64, live: f64, primary| StageCombination {
            id: id.into(),
            stage: "old".into(),
            factor,
            prestress_factor,
            loads: vec![("live".into(), live)],
            primary,
        };
    let options = StagedOptions {
        stages: vec![
            ConstructionStage {
                id: "stress".into(),
                time: 10.0,
                add: vec![1, 2],
                age: Some(10.0),
                loads: vec![acts("dead")],
                tendons: vec!["t".into()],
                ..Default::default()
            },
            ConstructionStage {
                id: "old".into(),
                time: 5000.0,
                ..Default::default()
            },
        ],
        materials: vec![AgeingMaterial {
            id: "c40".into(),
            parts: vec![1, 2],
            modulus: Some(AgeCurve::Exponential {
                rate: 0.08,
                reference: 28.0,
                power: 0.5,
            }),
            creep: Some(CreepCoefficient::Terms(vec![CreepTerm {
                factor: 4.0,
                age_shift: 0.1,
                age_power: 0.2,
                delay: 500.0,
                power: 1.0,
                exponent: 0.3,
            }])),
            shrinkage: Some(AgeCurve::Growth {
                value: -3.5e-4,
                start: 5.0,
                delay: 100.0,
                power: 1.0,
                exponent: 1.0,
            }),
            ageing_coefficient: None,
        }],
        tendons: vec![tendon],
        combinations: vec![
            combination("U", 1.2, 1.0, 1.6, false),
            combination("S", 1.0, 1.0, 1.0, true),
        ],
        member_parts: Some(8),
        changes: true,
        ..Default::default()
    };
    (s, options)
}

#[test]
fn combinations_of_a_stage_follow_statics() {
    let (s, options) = beam();
    // Moments of the ultimate combination, by statics of each span.
    let results = s.staged_construction(&options).unwrap();
    let member = |case: &CaseResults, id: u32, x: f64| {
        let m = case.members.iter().find(|m| m.id == id).unwrap();
        let near = |s: &&Station| (s.position - x).abs() < 1e-9;
        m.stations.iter().find(near).unwrap().forces
    };
    let u = results.combination("U").unwrap();
    let middle = member(u, 1, 0.5)[4];
    let over = member(u, 1, 1.0)[4];
    let q = 1.2 * 12e3 + 1.6 * 9e3;
    // Without the primary part, only loads and a line of reactions are left.
    near(middle.abs(), q * 100.0 / 8.0 - over.abs() / 2.0, 200.0);
    let axial = member(u, 1, 0.5)[0];
    near(axial, 0.0, 1.0);
    let service = member(results.combination("S").unwrap(), 1, 0.5)[0];
    let forces = results.tendon_forces("old", "t").unwrap();
    assert!(service < -0.95 * forces[10] && service > -1.1 * forces[10]);
    let first = results.tendon_forces("stress", "t").unwrap();
    let share = (first[10] - forces[10]) / first[10];
    assert!(share > 0.08 && share < 0.3, "{share}");
    let staged = results.staged.as_ref().unwrap();
    assert!(staged.tendons[0].elongation.unwrap() > 0.05);
    let change = staged.stages[1].change.as_ref().unwrap();
    let moved = |c: &CaseResults| c.nodes[2].displacements[0];
    let cases = [
        results.case("old").unwrap(),
        results.case("stress").unwrap(),
    ];
    near(moved(change), moved(cases[0]) - moved(cases[1]), 1e-12);
}

#[test]
fn mistakes_name_what_is_wrong() {
    let (mut s, options) = beam();
    let fails = |s: &Structure, options: &StagedOptions, text: &str| {
        let fault = s.staged_construction(options).unwrap_err().to_string();
        assert!(fault.contains(text), "{fault}");
    };
    let mut wrong = options.clone();
    wrong.tendons[0].pieces[3].to = 17.0;
    fails(&s, &wrong, "its last piece ends at 17 m");
    let mut wrong = options.clone();
    wrong.stages[0].loads[0].case = "wind".into();
    fails(&s, &wrong, "case wind does not exist");
    let mut wrong = options.clone();
    wrong.stages[0].age = None;
    fails(&s, &wrong, "needs the age");
    let mut wrong = options.clone();
    wrong.combinations[0].id = "old".into();
    fails(&s, &wrong, "is repeated");
    // The slenderness of the design counts only what the analysis leaves out.
    let mut slender = |strength: &str| {
        s.concrete_design(json!({
            "concretes": [{"id": "c", "curve": {"kind": "block", "stress": 21e6, "depth_ratio": 0.85}}],
            "steels": [{"id": "s", "curve": {"kind": "elastic_plastic", "modulus": 200e9,
                "yield_stress": 420e6}}],
            "sections": [{"id": "x", "concrete": "c", "strength": {"crushing": 0.003},
                "shape": {"kind": "rectangle", "width": 0.8, "height": 0.4},
                "bars": [{"steel": "s", "area": 1e-3,
                    "layout": {"kind": "points", "points": [[0.1, 0.0], [-0.1, 0.0]]}}]}],
            "members": [{"members": [1], "section": "x", "strength": [strength],
                "slenderness": {"stiffness": [1e8, 1e8]}}]}));
        s.clone()
    };
    fails(&slender("old"), &options, "`primary` = false");
    let mut bent = options.clone();
    bent.second_order = true;
    fails(&slender("old"), &bent, "it would count twice");
    s.settlement(3, Dof::Uz, -0.01);
    fails(&s, &options, "`settlements` of a stage");
}
