//! `model.strips` and the axes of `model.groups` against equilibrium by hand, against members,
//! and against the same structure turned in the plan; see `provenance/ENG-ANL-014.md`.
use engine_api::{
    run, CancelToken, Results, Spectrum, SpectrumCombination, SpectrumOptions, Strip, Structure,
};
use engine_core::math;
use engine_core::units::UnitSystem;
use engine_core::Dof;
use serde_json::{json, Value};

const ALL: [Dof; 6] = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];

#[track_caller]
fn near(actual: f64, expected: f64, scale: f64) {
    assert!(
        (actual - expected).abs() <= 1e-7 * scale,
        "{actual} is not {expected}"
    );
}

/// Turn in the plan that a building can have.
#[derive(Clone, Copy)]
struct Turn(f64);

impl Turn {
    fn of(self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        let (s, c) = (math::sin(self.0), math::cos(self.0));
        [c * x - s * y, s * x + c * y, z]
    }
}

/// Mesh of a vertical wall along `along` with its corner at `corner`: nodes and shells from
/// `first`, `nx` by `nz` of `size`, without those that `hole` takes.
struct Mesh {
    corner: [f64; 3],
    along: [f64; 3],
    first: u32,
    counts: [u32; 2],
    size: [f64; 2],
}

impl Mesh {
    fn node(&self, i: u32, k: u32) -> u32 {
        self.first + k * (self.counts[0] + 1) + i
    }

    fn build(
        &self,
        s: &mut Structure,
        turn: Turn,
        hole: impl Fn(u32, u32) -> bool,
    ) -> Vec<(u32, [u32; 2])> {
        let [nx, nz] = self.counts;
        let mut used = Vec::new();
        let mut shells = Vec::new();
        for k in 0..nz {
            for i in 0..nx {
                if hole(i, k) {
                    continue;
                }
                let nodes = [
                    self.node(i, k),
                    self.node(i + 1, k),
                    self.node(i + 1, k + 1),
                    self.node(i, k + 1),
                ];
                used.extend(nodes);
                shells.push((self.first + k * nx + i, [i, k], nodes));
            }
        }
        used.sort_unstable();
        used.dedup();
        for id in used {
            let (i, k) = ((id - self.first) % (nx + 1), (id - self.first) / (nx + 1));
            let along = self.along.map(|v| v * f64::from(i) * self.size[0]);
            let point = [0, 1, 2].map(|a| self.corner[a] + along[a]);
            let point = [point[0], point[1], point[2] + f64::from(k) * self.size[1]];
            s.node(id, turn.of(point));
        }
        for (id, _, nodes) in &shells {
            s.shell(*id, *nodes, 0.25, "c", None);
        }
        shells.into_iter().map(|(id, at, _)| (id, at)).collect()
    }
}

/// Two walls of 3 m joined by a coupling beam of 2 m by 0.6 m over an opening, as shells, with
/// a push at its top corner and its weight.
fn coupled(units: UnitSystem) -> (Structure, Vec<u32>) {
    let mut s = Structure::space().with_units(units);
    let force = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
    s.material("c", &[("E", 25e9 * force), ("G", 1e10 * force)]);
    let mesh = Mesh {
        corner: [0.0; 3],
        along: [1.0, 0.0, 0.0],
        first: 1,
        counts: [16, 10],
        size: [0.5, 0.3],
    };
    // Between x = 3 and 5, below z = 2.4.
    let hole = |i: u32, k: u32| (6..10).contains(&i) && k < 8;
    let shells = mesh.build(&mut s, Turn(0.0), hole);
    for i in (0..=6).chain(10..=16) {
        s.support(mesh.node(i, 0), &ALL);
    }
    let mut beam = Vec::new();
    for (id, [i, k]) in shells {
        if (6..10).contains(&i) && k >= 8 {
            beam.push(id);
            s.surface_load("push", id, [0.0, 0.0, -40e3 * force]);
        }
    }
    s.node_load(
        "push",
        mesh.node(0, 10),
        [300e3 * force, 20e3 * force, 0.0, 0.0, 0.0, 0.0],
    );
    s.combination("back", &[("push", -0.5)]);
    s.strip(
        "beam",
        &Strip {
            shells: beam.clone(),
            from: [3.0, 0.0, 2.7],
            to: [5.0, 0.0, 2.7],
            ..Strip::default()
        },
    );
    s.allow_experimental();
    (s, beam)
}

/// The strip balances its own loads from end to end, in every component that they have.
#[test]
fn a_coupling_beam_of_shells_is_in_equilibrium() {
    let (s, _) = coupled(UnitSystem::Si);
    let results = s.static_linear().unwrap();
    let strip = results.case("push").unwrap().strip("beam").unwrap();
    let positions: Vec<_> = strip.stations.iter().map(|s| s.position).collect();
    assert_eq!(positions, [0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0]);
    let (first, last) = (strip.stations[0].forces, strip.stations[7].forces);
    let load: f64 = 40e3 * 0.6 * 2.0;
    let scale = 300e3;
    // Local z is Z, so y is −X × Z… = Y; the load goes down.
    near(last[0], first[0], scale);
    near(last[1], first[1], scale);
    near(last[2] - first[2], load, scale);
    near(last[3], first[3], scale);
    // My′ = Vz, with a shear that grows in a line; Mz′ = −Vy.
    near(last[4] - first[4], first[2] * 2.0 + load, scale);
    near(last[5] - first[5], -first[1] * 2.0, scale);
    assert!(first[2].abs() > 5e3 && first[4].abs() > 5e3 && first[1].abs() > 500.0);
    // Nothing acts on the nodes, so both sides of a cut are alike.
    for pair in strip.stations[1..7].chunks_exact(2) {
        let x = pair[0].position * 2.0;
        near(pair[1].forces[2], first[2] + load / 2.0 * x, scale);
        near(pair[0].forces[2], first[2] + load / 2.0 * x, scale);
        near(pair[1].forces[4], pair[0].forces[4], scale);
        near(
            pair[0].forces[4],
            first[4] + first[2] * x + load / 4.0 * x * x,
            scale,
        );
    }
    let back = &results
        .combination("back")
        .unwrap()
        .strip("beam")
        .unwrap()
        .stations[3];
    for (a, b) in back.forces.iter().zip(strip.stations[3].forces) {
        near(*a, -0.5 * b, scale);
    }
    let kn = coupled(UnitSystem::KilonewtonMeter)
        .0
        .static_linear()
        .unwrap();
    let strip = kn.case("push").unwrap().strip("beam").unwrap();
    near(strip.stations[7].forces[4], last[4] / 1e3, scale / 1e3);
}

/// A bent member read as a strip gives its own diagram, whatever its direction and local axes.
#[test]
fn a_strip_of_members_gives_their_forces() {
    let mut s = Structure::space();
    s.node(1, [1.0, 2.0, 0.5]).node(2, [2.0, 3.0, 1.5]);
    s.node(3, [3.0, 4.0, 2.5]);
    s.material("c", &[("E", 2e10), ("G", 8e9)]);
    s.section("w", &[("A", 0.1), ("J", 2e-3), ("Iy", 1e-3), ("Iz", 3e-3)]);
    let up = [0.2, -0.5, 1.0];
    s.member(1, [1, 2], "w", "c").orientation(up);
    // The second one goes the other way: the strip does not mind.
    s.member(2, [3, 2], "w", "c").orientation(up);
    s.support(1, &ALL);
    s.node_load("p", 3, [3e3, -5e3, 8e3, 1e3, 2e3, -4e3]);
    s.node_load("p", 2, [1e3, 1e3, -9e3, 0.0, 500.0, 0.0]);
    s.strip(
        "both",
        &Strip {
            members: vec![1, 2],
            from: [1.0, 2.0, 0.5],
            to: [3.0, 4.0, 2.5],
            orientation: Some(up),
            ..Strip::default()
        },
    );
    let results = s.static_linear().unwrap();
    let case = results.case("p").unwrap();
    let strip = &case.strip("both").unwrap().stations;
    let first = &case.member(1).unwrap().stations;
    let second = &case.member(2).unwrap().stations;
    assert_eq!(strip.len(), 4);
    let ends = [(&strip[0], &first[0]), (&strip[1], first.last().unwrap())];
    for (a, b) in ends {
        for (a, b) in a.forces.iter().zip(b.forces) {
            near(*a, b, 1e4);
        }
    }
    // Reversed, with the same z: x and y change sign, and so does the face.
    for (a, b) in [(&strip[2], second.last().unwrap()), (&strip[3], &second[0])] {
        for (i, sign) in [1.0, 1.0, -1.0, 1.0, 1.0, -1.0].into_iter().enumerate() {
            near(a.forces[i], sign * b.forces[i], 1e4);
        }
    }
}

/// Floor on three walls, the first one along the axes of the building, that turn with it.
fn building(turn: Turn) -> Results {
    let mut s = Structure::space();
    s.material("c", &[("E", 25e9), ("G", 1e10)]);
    let mut walls = Vec::new();
    for (i, (corner, along)) in [
        ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ([8.0, 1.0, 0.0], [0.0, 1.0, 0.0]),
        ([2.0, 6.0, 0.0], [1.0, 0.0, 0.0]),
    ]
    .into_iter()
    .enumerate()
    {
        let mesh = Mesh {
            corner,
            along,
            first: 100 * (i as u32 + 1),
            counts: [4, 4],
            size: [1.0, 1.5],
        };
        let shells = mesh.build(&mut s, turn, |_, _| false);
        for i in 0..=4 {
            s.support(mesh.node(i, 0), &ALL);
        }
        walls.push((mesh, shells));
    }
    let slaves: Vec<_> = walls
        .iter()
        .flat_map(|(mesh, _)| (0..=4).map(|i| mesh.node(i, 4)))
        .collect();
    // Uneven masses, so that the building twists.
    let masters: Vec<_> = slaves.iter().copied().filter(|n| *n != 122).collect();
    s.diaphragm(122, &masters);
    for (node, mass) in [(122, 20e3), (222, 30e3), (322, 40e3)] {
        s.mass(node, [mass, mass, 0.0, 0.0, 0.0, 0.0]);
    }
    s.story("whole", 0.0, 6.0);
    let shells: Vec<_> = walls[0].1.iter().map(|(id, _)| *id).collect();
    let along = turn.of([1.0, 0.0, 0.0]);
    s.group("wall", &[], &shells);
    s.group_axis("wall", along);
    s.strip(
        "wall",
        &Strip {
            shells,
            from: turn.of([2.0, 0.0, 0.0]),
            to: turn.of([2.0, 0.0, 6.0]),
            orientation: Some(turn.of([0.0, 1.0, 0.0])),
            positions: vec![0.0, 1.0],
            ..Strip::default()
        },
    );
    s.node_load("dead", 217, [0.0, 0.0, -400e3, 0.0, 0.0, 0.0]);
    let top = turn.of([5e3, 2e3, 0.0]);
    s.node_load("dead", 122, [top[0], top[1], -300e3, 0.0, 0.0, 0.0]);
    let spectra = [([1.0, 0.0, 0.0], 1.0), ([0.0, 1.0, 0.0], 0.6)].map(|(direction, size)| {
        let points = [(0.0, 6.0), (0.05, 6.0), (1.0, 1.5)];
        Spectrum {
            direction: turn.of(direction),
            points: points.map(|(t, a)| (t, a * size)).to_vec(),
            damping: 0.05,
            residual_acceleration: 0.0,
            minimum_base_shear: 0.0,
            eccentricity: 0.0,
            torsion_amplification: None,
        }
    });
    let options = SpectrumOptions {
        modes: 3,
        spectra: spectra.to_vec(),
        combinations: vec![SpectrumCombination {
            id: "D+E".into(),
            static_loads: vec![("dead".into(), 1.0)],
            spectrum_factor: 1.0,
        }],
        ..SpectrumOptions::default()
    };
    s.response_spectrum(&options).unwrap()
}

/// A building turned in the plan has the same forces in its walls, in the axes of the group and
/// in those of a strip.
#[test]
fn a_turned_wall_keeps_its_shear_in_a_spectrum() {
    let straight = building(Turn(0.0));
    let turned = building(Turn(0.6));
    let sides = |r: &Results| {
        let c = r.seismic_combination("D+E").unwrap();
        [c.maximum.clone(), c.minimum.clone()]
    };
    for (a, b) in sides(&straight).iter().zip(&sides(&turned)) {
        let [x, y] = [a, b].map(|c| c.story("whole").unwrap().groups[0].clone());
        let size = x.bottom.iter().fold(0.0, |m: f64, v| m.max(v.abs()));
        for (x, y) in [(x.bottom, y.bottom), (x.top, y.top)] {
            for (x, y) in x.iter().zip(y) {
                near(y, *x, size);
            }
        }
        let [p, q] = [&x, &y].map(|g| g.concurrent.unwrap().bottom);
        // The earthquake gives no axial force, so nothing goes with the first row.
        for (p, q) in p[1..].iter().flatten().zip(q[1..].iter().flatten()) {
            near(*q, *p, size);
        }
        let [s, t] = [a, b].map(|c| c.strip("wall").unwrap().stations.clone());
        for (s, t) in s.iter().zip(&t) {
            for (s, t) in s.forces.iter().zip(t.forces) {
                near(t, *s, size);
            }
        }
        // Local x points up, y along the wall, and z across it.
        let base = &s[0];
        near(base.forces[0], x.bottom[2], size);
        near(base.forces[1], x.bottom[0], size);
        near(base.forces[2], x.bottom[1], size);
    }
}

/// The same section, demands, and options for a member and for a strip that is that member.
#[test]
fn the_design_reads_a_strip_as_a_member() {
    let mut s = Structure::space();
    s.node(1, [0.0; 3])
        .node(2, [3.0, 0.0, 0.0])
        .node(3, [6.0, 0.0, 0.0]);
    s.material("c", &[("E", 25e9), ("G", 10e9)]);
    s.section("w", &[("A", 0.15), ("J", 2e-3), ("Iy", 1e-3), ("Iz", 3e-3)]);
    s.member(1, [1, 2], "w", "c").orientation([0.0, 1.0, 0.0]);
    s.member(2, [2, 3], "w", "c").orientation([0.0, 1.0, 0.0]);
    s.support(1, &ALL);
    s.node_load("p", 3, [-200e3, 5e3, -40e3, 1e3, 0.0, 0.0]);
    s.node_load("p", 2, [0.0, 0.0, -30e3, 0.0, 0.0, 0.0]);
    s.strip(
        "first",
        &Strip {
            members: vec![1, 2],
            from: [0.0; 3],
            to: [3.0, 0.0, 0.0],
            orientation: Some([0.0, 1.0, 0.0]),
            positions: vec![0.0, 0.5, 1.0],
            ..Strip::default()
        },
    );
    s.allow_experimental();
    let check = |part: &str, id: Value| {
        json!({part: [id], "section": "b", "strength": ["p"], "service": ["p"],
            "shear_tension": true, "slenderness": {"stiffness": [2e6, 6e6], "bow": [0.01, 0.0]}})
    };
    let design = json!({
        "concretes": [{"id": "c", "service_modulus": 25e9,
            "curve": {"kind": "block", "stress": 21e6, "depth_ratio": 0.85}}],
        "steels": [{"id": "s", "service_modulus": 200e9, "curve": {"kind": "elastic_plastic",
            "modulus": 200e9, "yield_stress": 420e6}}],
        "sections": [{"id": "b", "concrete": "c",
            "shape": {"kind": "rectangle", "width": 0.3, "height": 0.5},
            "bars": [{"steel": "s", "area": 5e-4, "layout": {"kind": "points",
                "points": [[0.2, 0.1], [0.2, -0.1], [-0.2, 0.1], [-0.2, -0.1]]}}],
            "strength": {"crushing": 0.003}, "service": {},
            "webs": [{"id": "w", "width": 0.3, "lever_arm": 0.4, "concrete": 5e4,
                "strut_stress": 9e6, "strut_cot": 1.0,
                "stirrups": {"area": 5e-5, "legs": 2, "spacing": 0.2, "strength": 420e6}}],
            "shear": {"y": "w"}}],
        "members": [check("members", json!(1)), check("strips", json!("first"))]});
    s.concrete_design(design.clone());
    let results = s.static_linear().unwrap();
    let (member, strip) = (&results.concrete_members[0], &results.concrete_strips[0]);
    assert_eq!(
        (
            results.concrete_members.len(),
            results.concrete_strips.len()
        ),
        (1, 1)
    );
    assert_eq!((&*strip.strip, &*strip.section), ("first", "b"));
    let share = |found: [f64; 2]| near(found[0], found[1], found[1].abs());
    let bending = [
        strip.strength.as_ref().unwrap(),
        member.strength.as_ref().unwrap(),
    ];
    share(bending.map(|b| b.utilization));
    share(bending.map(|b| b.force[0]));
    let hoops = [
        strip.stirrups.as_ref().unwrap(),
        member.stirrups.as_ref().unwrap(),
    ];
    share(hoops.map(|h| h.utilization));
    let steel = [
        strip.steel_stress.as_ref().unwrap(),
        member.steel_stress.as_ref().unwrap(),
    ];
    share(steel.map(|h| h.stress));
    assert!(results
        .warnings()
        .any(|w| w.contains("strip first") || w.contains("member 1")));

    let document = s.document(json!({"method": "linearStatic"}));
    for (change, code) in [
        (json!({"shells": [1]}), "shell 1 is missing"),
        (json!({"members": [9]}), "member 9 is missing"),
        (json!({"members": [1, 1]}), "part 1 is repeated"),
        (json!({"members": []}), "has no parts"),
        (json!({"to": [0.0, 0.0, 0.0]}), "no length"),
        (
            json!({"orientation": [2.0, 0.0, 0.0]}),
            "parallel to its axis",
        ),
        (json!({"positions": [0.5, 0.2]}), "increasing order"),
        (json!({"to": [9.0, 0.0, 0.0]}), "none of its parts crosses"),
        (json!({"positions": [0.0, 0.5]}), "positions 0 and 1"),
        (json!({"positions": [0.0, 1.0]}), "between 0.25 and 0.75"),
        (json!({"id": "other"}), "strip first is missing"),
    ] {
        let mut wrong = document.clone();
        for (key, value) in change.as_object().unwrap() {
            wrong["model"]["strips"][0][key] = value.clone();
        }
        let outcome = run(&wrong.to_string(), &CancelToken::new(), |_| {});
        assert!(
            outcome.document.contains(code),
            "{code}: {}",
            outcome.document
        );
    }
}

/// A group has its own axes only in the plan.
#[test]
fn a_group_turns_only_in_the_plan() {
    let (mut s, beam) = coupled(UnitSystem::Si);
    s.story("low", 0.0, 2.4).group("beam", &[], &beam);
    s.group_axis("beam", [1.0, 0.0, 0.5]);
    let fault = s.static_linear().unwrap_err().to_string();
    assert!(fault.contains("horizontal direction"), "{fault}");
}

/// A cut between nodes has the loads beyond it: the same as the diagram of the member, with
/// every type of load, on a skew member with rigid arms.
#[test]
fn a_cut_between_nodes_counts_the_loads_along_a_member() {
    let mut s = Structure::space();
    s.material("c", &[("E", 25e9), ("G", 1e10)]);
    s.section("b", &[("A", 0.2), ("J", 4e-3), ("Iy", 5e-3), ("Iz", 3e-3)]);
    let end = [3.0, 4.0, 2.0];
    s.node(1, [0.0; 3]).node(2, end);
    s.member(1, [1, 2], "b", "c");
    s.support(1, &ALL).support(2, &[Dof::Ux, Dof::Uy, Dof::Uz]);
    s.uniform_load("w", 1, [2e3, -5e3, -20e3]);
    s.trapezoidal_load("w", 1, [0.1, 0.6], [0.0, 1e3, -9e3], [4e3, 0.0, 6e3]);
    s.point_load("w", 1, 0.4, [7e3, 0.0, -11e3, 3e3, -2e3, 5e3]);
    s.point_load("w", 1, 0.8, [0.0, 5e3, 0.0, 0.0, 0.0, 0.0]);
    s.strip(
        "same",
        &Strip {
            members: vec![1],
            to: end,
            positions: vec![0.0, 0.25, 0.5, 0.75, 1.0],
            ..Strip::default()
        },
    );
    s.allow_experimental();
    same_when_nonlinear(&s, "w", "same");
    s.combination("twice", &[("w", -2.0)]);
    let results = s.static_linear().unwrap();
    let case = results.case("w").unwrap();
    let member = case.member(1).unwrap();
    let combined = results.combination("twice").unwrap();
    let stations = &case.strip("same").unwrap().stations;
    assert_eq!(stations.len(), 8);
    for (i, station) in stations.iter().enumerate() {
        let mut own = member.stations.iter();
        let own = own.find(|s| (s.position - station.position).abs() < 1e-9);
        let twice = combined.strip("same").unwrap().stations[i].forces;
        for (k, value) in station.forces.iter().enumerate() {
            near(*value, own.unwrap().forces[k], 1e5);
            near(twice[k], -2.0 * value, 1e5);
        }
    }
}

/// `nonlinearStatic` of a linear structure cuts a strip as `linearStatic`, at half its load.
fn same_when_nonlinear(s: &Structure, case: &str, strip: &str) {
    let linear = s.static_linear().unwrap();
    let steps = s.static_nonlinear(case, &[0.5], 1e5).unwrap();
    let [linear, half] = [&linear, &steps].map(|r| {
        let stations = &r.case(case).unwrap().strip(strip).unwrap().stations;
        stations.iter().map(|s| s.forces).collect::<Vec<_>>()
    });
    assert_eq!(linear.len(), half.len());
    for (linear, half) in linear.iter().flatten().zip(half.iter().flatten()) {
        near(*half, 0.5 * linear, 1e5);
    }
}

/// Cantilever wall of one column of shells under wind, its weight, and water, cut between
/// nodes.
#[test]
fn a_cut_between_nodes_counts_the_loads_on_shells() {
    let mut s = Structure::space();
    s.material("c", &[("E", 25e9), ("G", 1e10)]);
    let turn = Turn(0.6);
    let mesh = Mesh {
        corner: [0.0; 3],
        along: [1.0, 0.0, 0.0],
        first: 1,
        counts: [2, 4],
        size: [0.8, 1.0],
    };
    let shells: Vec<_> = mesh.build(&mut s, turn, |_, _| false);
    let shells: Vec<_> = shells.into_iter().map(|(id, _)| id).collect();
    for i in 0..=2 {
        s.support(mesh.node(i, 0), &ALL);
    }
    let across = turn.of([0.0, 1.0, 0.0]);
    for id in &shells {
        s.surface_load("wind", *id, [600.0 * across[0], 600.0 * across[1], -5e3]);
    }
    s.pressure_load("water", &shells, 4.0, 1e4, 0.0);
    let base = turn.of([0.8, 0.0, 0.0]);
    s.strip(
        "wall",
        &Strip {
            shells,
            from: base,
            to: [base[0], base[1], 4.0],
            orientation: Some(across),
            positions: vec![0.1, 0.6],
            ..Strip::default()
        },
    );
    s.allow_experimental();
    let results = s.static_linear().unwrap();
    for (name, station) in [("wind", 0), ("wind", 2), ("water", 0), ("water", 2)] {
        let stations = &results.case(name).unwrap().strip("wall").unwrap().stations;
        let [before, after] = [stations[station].forces, stations[station + 1].forces];
        let above = 4.0 * (1.0 - stations[station].position);
        let width = 1.6;
        let (axial, shear, moment) = if name == "wind" {
            let shear = 600.0 * width * above;
            (-5e3 * width * above, shear, shear * above / 2.0)
        } else {
            let shear = 1e4 * width * above * above / 2.0;
            (0.0, shear, shear * above / 3.0)
        };
        for found in [before, after] {
            near(found[0], axial, 1e5);
            near(found[1], 0.0, 1e5);
            near(found[2].abs(), shear, 1e5);
            // My′ = Vz and it is zero at the top.
            near(found[4], -moment.copysign(found[2]), 1e5);
            near(found[5], 0.0, 1e5);
            near(found[3], 0.0, 1e5);
        }
    }
    same_when_nonlinear(&s, "wind", "wall");
    same_when_nonlinear(&s, "water", "wall");
}
