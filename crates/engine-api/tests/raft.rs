//! Slabs on layered ground through `Structure`, against statics by hand and against each half
//! on its own: the slab under the pressures found, and the ground under them. The coupling is
//! tested in `engine-geo`. See `provenance/ENG-ELM-015.md`.
use engine_api::{
    CaseResults, Consolidation, Dof, GroundLayer, RaftOptions, RaftResults, Structure, UnitSystem,
};
use engine_core::math;
use engine_geo::settlement::{Elastic, Footing, Ground, SoilLayer};
use engine_geo::{Layer, Parameter, Provenance, StratifiedProfile};

/// Slab of 6×4 m in shells of 0.75×1 m.
const SIDES: [f64; 2] = [6.0, 4.0];
const CELLS: [u32; 2] = [8, 4];
const LAYERS: [[f64; 2]; 2] = [[3.0, 20e6], [7.0, 60e6]];

#[track_caller]
fn near(actual: f64, expected: f64, error: f64) {
    assert!(
        (actual - expected).abs() <= error,
        "{actual} is not {expected}"
    );
}

fn at(i: u32, j: u32) -> u32 {
    1 + i + 10 * j
}

fn shells() -> Vec<u32> {
    (0..CELLS[0] * CELLS[1]).map(|c| 100 + c).collect()
}

/// Center of a shell before turning the slab.
fn center(shell: u32) -> [f64; 2] {
    let c = shell - 100;
    [c % CELLS[0], c / CELLS[0]].map(f64::from).map(|v| v + 0.5)
}

/// The slab turned by an angle, with every third normal down.
fn slab(modulus: f64, thickness: f64, angle: f64, units: UnitSystem) -> Structure {
    let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
    let mut s = Structure::space().with_units(units);
    s.material("c", &[("E", modulus * kilo), ("G", modulus / 2.4 * kilo)]);
    let (sin, cos) = (math::sin(angle), math::cos(angle));
    for j in 0..=CELLS[1] {
        for i in 0..=CELLS[0] {
            let x = SIDES[0] * f64::from(i) / f64::from(CELLS[0]);
            let y = SIDES[1] * f64::from(j) / f64::from(CELLS[1]);
            s.node(at(i, j), [cos * x - sin * y, sin * x + cos * y, -1.0]);
        }
    }
    for id in shells() {
        let (i, j) = ((id - 100) % CELLS[0], (id - 100) / CELLS[0]);
        let mut nodes = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
        if id % 3 == 0 {
            nodes.reverse();
        }
        s.shell(id, nodes, thickness, "c", None);
    }
    s.allow_experimental();
    s
}

fn options(units: UnitSystem) -> RaftOptions {
    let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
    let layer = |[thickness, modulus]: [f64; 2]| GroundLayer {
        thickness,
        modulus: modulus * kilo,
        poisson: 0.3,
        unit_weight: 19e3 * kilo,
        consolidation: None,
    };
    RaftOptions {
        shells: shells(),
        layers: LAYERS.map(layer).to_vec(),
        overburden: 0.0,
        friction: 2e6 * kilo,
    }
}

fn found(case: &CaseResults) -> &RaftResults {
    case.raft.as_ref().unwrap()
}

/// Vertical force of the ground and its moments about the first corner.
fn resultant(raft: &RaftResults) -> [f64; 3] {
    let area = SIDES[0] * SIDES[1] / f64::from(CELLS[0] * CELLS[1]);
    let mut sum = [0.0; 3];
    for shell in &raft.shells {
        let [i, j] = center(shell.id);
        let [x, y] = [0, 1].map(|k| [i, j][k] * SIDES[k] / f64::from(CELLS[k]));
        let force = shell.pressure * area;
        sum = [sum[0] + force, sum[1] + force * x, sum[2] + force * y];
    }
    sum
}

/// 1 MN down at the middle, and a moment that takes it `away` along x.
fn loaded(mut s: Structure, away: f64, angle: f64, kilo: f64) -> Structure {
    let moment = 1e6 * away * kilo;
    let turn = [-math::sin(angle) * moment, math::cos(angle) * moment];
    s.node_load(
        "P",
        at(4, 2),
        [0.0, 0.0, -1e6 * kilo, turn[0], turn[1], 0.0],
    );
    s.combination("U", &[("P", 1.5)]);
    s
}

#[test]
fn a_rigid_slab_lifts_when_the_load_leaves_the_core() {
    // The core of the base reaches 1 m along x. Off it, no plane of pressures without tension
    // covers the base.
    for (away, whole) in [(0.3, true), (1.5, false)] {
        let s = loaded(slab(2e14, 0.5, 0.0, UnitSystem::Si), away, 0.0, 1.0);
        let results = s.raft(&options(UnitSystem::Si)).unwrap();
        assert!(results.cases.is_empty());
        let case = results.combination("U").unwrap();
        let raft = found(case);
        assert_eq!(raft.contact == 1.0, whole, "{}", raft.contact);
        // Force and moments of the load.
        let [force, x, y] = resultant(raft);
        // So stiff a slab leaves eight digits in its settlements.
        near(force, 1.5e6, 0.1);
        near(raft.force[2], 1.5e6, 0.1);
        near(x / force, 3.0 + away, 1e-7);
        near(y / force, 2.0, 1e-7);
        // The slab stays plane, and is above the ground where it lifts.
        let settled = |i: u32, j: u32| raft.shells[(i + 8 * j) as usize].settlement;
        let slope = (settled(7, 0) - settled(0, 0)) / 7.0;
        for shell in &raft.shells {
            let [i, j] = center(shell.id).map(|v| (v - 0.5) as u32);
            near(shell.settlement, settled(0, 0) + slope * f64::from(i), 5e-7);
            assert_eq!(shell.gap > 0.0, shell.pressure == 0.0, "{j}");
            if shell.pressure > 0.0 {
                near(shell.modulus * shell.settlement, shell.pressure, 1e-6);
            }
        }
    }
}

/// Mean settlement of each cell under the pressures found, without the slab.
fn settled(raft: &RaftResults) -> Vec<f64> {
    let measured = |v| Some(Parameter::new(v, Provenance::Measured));
    let layer = Layer::new(20.0, measured(19.0), None);
    let profile = StratifiedProfile::new(vec![layer], measured(20.0), measured(9.81)).unwrap();
    let layer = |[thickness, modulus]: [f64; 2]| SoilLayer {
        thickness,
        elastic: Elastic {
            modulus,
            poisson: 0.3,
        },
        compressibility: None,
    };
    let ground = Ground::new(LAYERS.map(layer).to_vec(), &profile, 0.0).unwrap();
    let cells: Vec<Footing> = raft
        .shells
        .iter()
        .map(|s| {
            let [x, y] = center(s.id);
            Footing {
                x: 0.75 * x,
                y,
                width_x: 0.75,
                width_y: 1.0,
                pressure: s.pressure,
            }
        })
        .collect();
    let away = 0.5 / math::sqrt(3.0);
    let mean = |c: &Footing| {
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        let points = corners.map(|(x, y)| {
            let (x, y) = (c.x + x * away * c.width_x, c.y + y * away * c.width_y);
            ground.settlement_at(&cells, x, y).unwrap().total
        });
        points.iter().sum::<f64>() / 4.0
    };
    cells.iter().map(mean).collect()
}

#[test]
fn slab_and_ground_agree_each_one_on_its_own() {
    // Without friction, whose force is on the base and bends the slab.
    let mut s = loaded(slab(3e10, 0.35, 0.0, UnitSystem::Si), 1.4, 0.0, 1.0);
    let corners = [at(0, 0), at(8, 0), at(0, 4)];
    s.support(corners[0], &[Dof::Ux, Dof::Uy]);
    s.support(corners[1], &[Dof::Uy]);
    let smooth = RaftOptions {
        friction: 0.0,
        ..options(UnitSystem::Si)
    };
    let results = s.raft(&smooth).unwrap();
    let case = results.combination("U").unwrap();
    let raft = found(case);
    assert!(raft.contact < 0.9 && raft.contact > 0.4);
    let largest = raft.max_settlement.settlement;
    for (shell, ground) in raft.shells.iter().zip(settled(raft)) {
        near(shell.settlement + shell.gap, ground, 1e-8 * largest);
    }
    // The slab alone under the load and those pressures, on supports that only place it: they
    // take nothing, and the slab bends the same.
    let mut alone = loaded(slab(3e10, 0.35, 0.0, UnitSystem::Si), 1.4, 0.0, 1.5);
    for shell in &raft.shells {
        alone.surface_load("P", shell.id, [0.0, 0.0, shell.pressure]);
    }
    alone.support(corners[0], &[Dof::Ux, Dof::Uy, Dof::Uz]);
    alone.support(corners[1], &[Dof::Uy, Dof::Uz]);
    alone.support(corners[2], &[Dof::Uz]);
    let alone = alone.static_linear().unwrap();
    let alone = alone.case("P").unwrap();
    let uz = |case: &CaseResults, node| case.node(node).unwrap().uz();
    let base = corners.map(|n| uz(case, n));
    for n in corners {
        near(alone.node(n).unwrap().reactions[2], 0.0, 1e-2);
    }
    for j in 0..=4 {
        for i in 0..=8 {
            let (x, y) = (f64::from(i) / 8.0, f64::from(j) / 4.0);
            let plane = base[0] + x * (base[1] - base[0]) + y * (base[2] - base[0]);
            let bent = uz(case, at(i, j)) - plane;
            near(bent, uz(alone, at(i, j)), 1e-8 * largest);
        }
    }
    for id in shells() {
        let [a, b] = [case, alone].map(|c| c.shell(id).unwrap().points[0].resultants);
        for (a, b) in a.iter().zip(b) {
            near(*a, b, 1e-3);
        }
    }
}

#[test]
fn turned_slabs_and_other_units_give_the_same() {
    let base = loaded(slab(3e10, 0.35, 0.0, UnitSystem::Si), 1.4, 0.0, 1.0);
    let base = base.raft(&options(UnitSystem::Si)).unwrap();
    let base = found(base.combination("U").unwrap()).clone();
    let kilonewton = UnitSystem::KilonewtonMeter;
    for (angle, units, kilo) in [(0.6, UnitSystem::Si, 1.0), (0.0, kilonewton, 1e-3)] {
        let s = loaded(slab(3e10, 0.35, angle, units), 1.4, angle, kilo);
        let results = s.raft(&options(units)).unwrap();
        let raft = found(results.combination("U").unwrap());
        near(raft.contact, base.contact, 1e-12);
        for (a, b) in raft.shells.iter().zip(&base.shells) {
            near(
                a.pressure / kilo,
                b.pressure,
                1e-6 * base.max_pressure.pressure,
            );
            near(a.settlement, b.settlement, 1e-7 * b.settlement.abs());
            near(a.modulus / kilo, b.modulus, 1e-5 * b.modulus.abs());
        }
    }
}

#[test]
fn each_combination_is_solved_on_its_own_and_clay_yields_more() {
    let mut s = loaded(slab(3e10, 0.35, 0.0, UnitSystem::Si), 0.0, 0.0, 1.0);
    s.node_load("H", at(4, 2), [2e5, 0.0, 0.0, 0.0, 1.2e6, 0.0]);
    s.combination("H", &[("P", 1.0), ("H", 1.0)]);
    s.combination("-H", &[("P", 1.0), ("H", -1.0)]);
    let elastic = s.raft(&options(UnitSystem::Si)).unwrap();
    let [a, b] = ["H", "-H"].map(|id| found(elastic.combination(id).unwrap()));
    // The mirror image: with linear results the contact would be whole or the same sum.
    assert!(a.contact < 1.0);
    near(a.force[0], -2e5, 1e-3);
    near(b.force[0], 2e5, 1e-3);
    for shell in &a.shells {
        let place = shell.id - 100;
        let mirrored = 8 * (place / 8) + 7 - place % 8;
        let other = &b.shells[mirrored as usize];
        near(
            shell.pressure,
            other.pressure,
            1e-6 * a.max_pressure.pressure,
        );
    }
    let mut soft = options(UnitSystem::Si);
    soft.overburden = 20e3;
    soft.layers[0].consolidation = Some(Consolidation::Indices {
        compression: 0.2,
        recompression: 0.03,
        void_ratio: 0.9,
        overconsolidation_ratio: 1.5,
    });
    let clay = s.raft(&soft).unwrap();
    let clay = found(clay.combination("U").unwrap());
    let elastic = found(elastic.combination("U").unwrap());
    assert!(clay.iterations > 1 && elastic.iterations == 1);
    assert!(clay.max_settlement.settlement > 1.5 * elastic.max_settlement.settlement);
    near(resultant(clay)[0], 1.5e6, 1e-3);
}

#[test]
fn what_a_raft_cannot_be_says_why() {
    let fails = |s: &Structure, options: &RaftOptions, code: &str, parts: &[&str]| {
        let fault = s.raft(options).unwrap_err().to_string();
        assert!(fault.contains(code), "{fault}");
        for part in parts {
            assert!(fault.contains(part), "{part}: {fault}");
        }
    };
    let good = options(UnitSystem::Si);
    let new = || loaded(slab(3e10, 0.35, 0.0, UnitSystem::Si), 0.0, 0.0, 1.0);
    let s = new();
    let with = |change: &dyn Fn(&mut RaftOptions)| {
        let mut options = good.clone();
        change(&mut options);
        options
    };
    fails(
        &s,
        &with(&|o| o.shells.clear()),
        "ENG-E-0010",
        &["`shells`"],
    );
    fails(
        &s,
        &with(&|o| o.shells.push(100)),
        "ENG-E-0010",
        &["shell 100 is twice"],
    );
    fails(&s, &with(&|o| o.shells.push(7)), "ENG-E-0003", &["shell 7"]);
    fails(&s, &with(&|o| o.layers.clear()), "ENG-E-0010", &["layers"]);
    fails(
        &s,
        &with(&|o| o.friction = 0.0),
        "ENG-E-0006",
        &["`friction`"],
    );
    // The load leaves the base.
    let away = loaded(slab(3e10, 0.35, 0.0, UnitSystem::Si), 3.2, 0.0, 1.0);
    fails(&away, &good, "ENG-E-000", &["Combination U"]);
    let none = slab(3e10, 0.35, 0.0, UnitSystem::Si);
    fails(&none, &good, "ENG-E-0010", &["`combinations`"]);
    // A node out of its line, one out of the level, a triangle, and one shell over another.
    let more = with(&|o| o.shells.push(200));
    for (points, parts) in [
        (
            vec![
                [6.0, 0.0, -1.0],
                [7.0, 0.2, -1.0],
                [7.0, 1.0, -1.0],
                [6.0, 1.0, -1.0],
            ],
            vec!["shell 200", "rectangle", "from node 201 to node 202"],
        ),
        (
            vec![
                [6.0, 0.0, -1.0],
                [7.0, 0.0, -0.9],
                [7.0, 1.0, -0.9],
                [6.0, 1.0, -1.0],
            ],
            vec!["node 202", "level"],
        ),
        (
            vec![[6.0, 0.0, -1.0], [7.0, 0.0, -1.0], [7.0, 1.0, -1.0]],
            vec!["shell 200", "3 nodes"],
        ),
        (
            vec![
                [5.0, 0.0, -1.0],
                [7.0, 0.0, -1.0],
                [7.0, 1.0, -1.0],
                [5.0, 1.0, -1.0],
            ],
            vec!["106", "200", "one over the other"],
        ),
    ] {
        let mut s = new();
        let mut nodes = Vec::new();
        for (point, id) in points.into_iter().zip(201..) {
            s.node(id, point);
            nodes.push(id);
        }
        match nodes.as_slice() {
            [a, b, c, d] => s.shell(200, [*a, *b, *c, *d], 0.35, "c", None),
            other => s.shell(200, [other[0], other[1], other[2]], 0.35, "c", None),
        };
        fails(&s, &more, "ENG-E-0010", &parts);
    }
    let mut both = new();
    both.shell_bed(
        "bed",
        &engine_api::ShellBed {
            shells: vec![103],
            modulus: 1e7,
            ..Default::default()
        },
    );
    fails(&both, &good, "ENG-E-0010", &["shell 103", "`shell_beds`"]);
}

#[test]
fn ground_that_would_have_to_pull_warns() {
    let supported = |away: f64| {
        let mut s = loaded(slab(3e10, 0.5, 0.0, UnitSystem::Si), away, 0.0, 1.0);
        s.shell_bed(
            "bed",
            &engine_api::ShellBed {
                shells: shells(),
                modulus: 1e7,
                friction: 2e6,
                ..Default::default()
            },
        );
        s
    };
    let warned = |results: &engine_api::Results| {
        let mut found = results.warnings();
        found.find(|w| w.starts_with("API-W-GROUND-TENSION"))
    };
    let warning = warned(&supported(1.5).static_linear().unwrap()).unwrap();
    for part in ["bed", "combination U", "method raft"] {
        assert!(warning.contains(part), "{warning}");
    }
    // The dead load holds the slab down in the combination, and the case alone is only a part.
    let mut held = supported(0.0);
    held.node_load("M", at(4, 2), [0.0, 0.0, 0.0, 0.0, 1e6, 0.0]);
    held.combination("M", &[("P", 1.0), ("M", 0.3)]);
    assert_eq!(warned(&held.static_linear().unwrap()), None);
}
