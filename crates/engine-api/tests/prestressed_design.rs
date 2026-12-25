//! `concrete_design` with the forces of `stagedConstruction`: tendons as steel of the sections
//! of members and strips, and composite sections. See `provenance/ENG-SEC-012.md`.
use engine_api::*;
use engine_core::math;
use serde_json::{json, Value};

#[track_caller]
fn near(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected}"
    );
}

fn materials(sections: Value, members: Value) -> Value {
    json!({
        "concretes": [{"id": "c", "curve": {"kind": "block", "stress": 25e6, "depth_ratio": 0.8},
            "service_modulus": 32e9}],
        "steels": [
            {"id": "bars", "curve": {"kind": "elastic_plastic", "modulus": 200e9,
                "yield_stress": 420e6}, "service_modulus": 200e9},
            {"id": "strand", "curve": {"kind": "elastic_plastic", "modulus": 195e9,
                "yield_stress": 1600e6}, "service_modulus": 195e9}],
        "sections": sections, "members": members})
}

const FLANGE: [f64; 2] = [0.8, 0.15];
const WEB: [f64; 2] = [0.25, 0.65];
const HEIGHT: f64 = 0.8;
const SPAN: f64 = 12.0;
const FORCE: f64 = 0.9e6;
const STRANDS: f64 = 8e-4;

/// Part of the tendon along the beam in the middle: the last of 64 chords leans a little.
fn lean() -> f64 {
    let chord = SPAN / 64.0;
    chord / math::hypot(chord, 0.35 / 1024.0)
}

/// Area, height of the centroid, and second moment of the T.
fn tee() -> [f64; 3] {
    let parts = [(WEB, WEB[1] / 2.0), (FLANGE, WEB[1] + FLANGE[1] / 2.0)];
    let area: f64 = parts.iter().map(|([b, h], _)| b * h).sum();
    let level = parts.iter().map(|([b, h], z)| b * h * z).sum::<f64>() / area;
    let own =
        |([b, h], z): &([f64; 2], f64)| b * h * h * h / 12.0 + b * h * (z - level) * (z - level);
    [area, level, parts.iter().map(own).sum()]
}

fn stage(id: &str, time: f64) -> ConstructionStage {
    ConstructionStage {
        id: id.into(),
        time,
        ..Default::default()
    }
}

fn acts(case: &str) -> StageLoad {
    StageLoad {
        case: case.into(),
        factor: 1.0,
        only_new: false,
    }
}

fn combination(id: &str, stage: &str, factors: [f64; 3]) -> StageCombination {
    StageCombination {
        id: id.into(),
        stage: stage.into(),
        factor: factors[0],
        prestress_factor: factors[1],
        loads: vec![("live".into(), factors[2])],
        primary: false,
    }
}

/// Simple T beam with a parabolic tendon.
fn beam() -> (Structure, StagedOptions, Value) {
    let [area, _, inertia] = tee();
    let mut s = Structure::space();
    s.material("c", &[("E", 32e9), ("G", 13e9)]);
    s.section(
        "t",
        &[("A", area), ("Iy", inertia), ("Iz", 7e-3), ("J", 5e-3)],
    );
    s.node(1, [0.0, 0.0, 0.0]).node(2, [SPAN, 0.0, 0.0]);
    s.member(1, [1, 2], "t", "c");
    s.support(1, &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx]);
    s.support(2, &[Dof::Uy, Dof::Uz]);
    s.uniform_load("dead", 1, [0.0, 0.0, -12e3]);
    s.uniform_load("live", 1, [0.0, 0.0, -7e3]);
    s.allow_experimental();
    let tendon = StagedTendon {
        id: "t".into(),
        line: TendonLine::Members(vec![1]),
        start: [0.0, 0.0],
        pieces: vec![TendonPiece {
            to: SPAN,
            offset: [0.0, 0.0],
            shape: TendonShape::Parabola([0.0, -0.35]),
        }],
        area: STRANDS,
        modulus: 195e9,
        stressing: Stressing::Force(FORCE),
        bonded: true,
        relaxation: None,
        chords: Some(64),
    };
    let options = StagedOptions {
        stages: vec![ConstructionStage {
            add: vec![1],
            loads: vec![acts("dead")],
            tendons: vec!["t".into()],
            ..stage("now", 0.0)
        }],
        tendons: vec![tendon],
        combinations: vec![
            combination("U", "now", [1.2, 0.9, 1.6]),
            combination("S", "now", [1.0, 1.0, 1.0]),
        ],
        member_parts: Some(8),
        ..Default::default()
    };
    // Drawn from its lower face, and centered.
    let ([half, wide], top) = ([WEB[0] / 2.0, FLANGE[0] / 2.0], WEB[1]);
    let section = json!({"id": "t", "concrete": "c", "centered": true,
        "shape": {"kind": "polygon", "points": [[-half, 0], [half, 0], [half, top], [wide, top],
            [wide, HEIGHT], [-wide, HEIGHT], [-wide, top], [-half, top]]},
        "bars": [{"steel": "bars", "area": 5e-4, "layout": {"kind": "points",
            "points": [[-0.08, 0.05], [0.08, 0.05]]}}],
        "strength": {"crushing": 0.0035}, "service": {}});
    let design = materials(
        json!([section]),
        json!([{"members": [1], "section": "t", "strength": ["U"], "service": ["S"],
            "tendons": [{"id": "t", "steel": "strand"}]}]),
    );
    (s, options, design)
}

#[test]
fn a_beam_counts_its_tendon_as_steel() {
    let (mut s, options, design) = beam();
    s.concrete_design(design);
    let results = s.staged_construction(&options).unwrap();
    let found = &results.concrete_members[0];
    let [area, level, inertia] = tee();
    let arm = 0.35;
    // Concrete at the tendon in the stage, with the bars and without the hole of the tendon.
    let (ec, low) = (32e9, level - 0.05);
    let sum = |tendon: f64| {
        // Axial, first, and second moments, z up from the centroid of the T.
        let (bars, strand) = (1e-3 * (200e9 - ec), STRANDS * lean() * tendon);
        [
            ec * area + bars + strand,
            -bars * low - strand * arm,
            ec * inertia + bars * low * low + strand * arm * arm,
        ]
    };
    // Strain at a depth of `arm` for an axial force and a sagging moment.
    let strain = |[a, b, c]: [f64; 3], n: f64, sagging: f64| {
        let m = -sagging;
        let det = a * c - b * b;
        let (origin, slope) = ((n * c - m * b) / det, (m * a - n * b) / det);
        origin - slope * arm
    };
    let moment = |q: f64| q * SPAN * SPAN / 8.0;
    let before = strain(
        sum(-ec),
        -FORCE * lean(),
        moment(12e3) - FORCE * lean() * arm,
    );
    let free = FORCE / STRANDS - 195e9 * before;
    let worst = found.strength.as_ref().unwrap();
    assert_eq!((worst.position, worst.tendons.len()), (0.5, 1));
    near(worst.tendons[0].stress, 0.9 * free, 1e-9);
    near(worst.tendons[0].at[1], -arm, 1e-12);
    // The live load strains the whole section, the tendon with it.
    let gained = 195e9 * strain(sum(195e9 - ec), 0.0, moment(7e3));
    let stress = found.tendon_stress.as_ref().unwrap();
    assert_eq!(stress.position, 0.5);
    near(stress.stress, FORCE / STRANDS + gained, 1e-9);
    // Both steels yield and the block stays in the flange.
    let (strands, bars) = (STRANDS * lean() * 1600e6, 1e-3 * 420e6);
    let depth = (strands + bars) / (25e6 * FLANGE[0]);
    let top = HEIGHT - level - depth / 2.0;
    let resisted = strands * (top + arm) + bars * (top + low);
    let ultimate = moment(1.2 * 12e3 + 1.6 * 7e3);
    near(worst.force[1], -ultimate, 1e-9);
    near(worst.utilization, ultimate / resisted, 1e-8);
    // The first chord carries part of the shear.
    let chord = SPAN / 64.0;
    let fall = 0.35 * 4.0 * chord * (SPAN - chord) / (SPAN * SPAN);
    let carried = 0.9 * FORCE * fall / math::hypot(chord, fall);
    let shear = (1.2 * 12e3 + 1.6 * 7e3) * SPAN / 2.0;
    near(
        found.unresisted.as_ref().unwrap().shear[1],
        shear - carried,
        1e-7,
    );
}

#[test]
fn a_tendon_without_bond_keeps_its_stress() {
    let (mut s, mut options, mut design) = beam();
    options.tendons[0].bonded = false;
    design["members"][0]["tendons"][0]["strength_stress"] = json!(1250e6);
    s.concrete_design(design);
    let results = s.staged_construction(&options).unwrap();
    let found = &results.concrete_members[0];
    near(
        found.tendon_stress.as_ref().unwrap().stress,
        FORCE / STRANDS,
        1e-9,
    );
    let level = tee()[1];
    let (strands, bars) = (STRANDS * lean() * 1250e6, 1e-3 * 420e6);
    let depth = (strands + bars) / (25e6 * FLANGE[0]);
    let top = HEIGHT - level - depth / 2.0;
    let resisted = strands * (top + 0.35) + bars * (top + level - 0.05);
    let ultimate = (1.2 * 12e3 + 1.6 * 7e3) * SPAN * SPAN / 8.0;
    near(
        found.strength.as_ref().unwrap().utilization,
        ultimate / resisted,
        1e-8,
    );
}

#[test]
fn a_continuous_beam_finds_the_forces_of_its_stage_again() {
    // Two unequal spans, a tendon to one side, friction, and creep: without more load than that
    // of the stage, each section has to give back the stress of its chord.
    let (area, iy, iz) = (0.24, 7.2e-3, 3.2e-3);
    let mut s = Structure::space();
    s.material("c", &[("E", 32e9), ("G", 13e9)]);
    s.section("b", &[("A", area), ("Iy", iy), ("Iz", iz), ("J", 7e-3)]);
    for (id, x) in [(1, 0.0), (2, 10.0), (3, 18.0)] {
        s.node(id, [x, 0.0, 0.0]);
    }
    s.member(1, [1, 2], "b", "c");
    s.member(2, [2, 3], "b", "c");
    s.support(1, &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx]);
    s.support(2, &[Dof::Uy, Dof::Uz]);
    s.support(3, &[Dof::Uy, Dof::Uz]);
    for member in [1, 2] {
        s.uniform_load("dead", member, [0.0, 0.0, -9e3]);
        s.uniform_load("live", member, [0.0, 0.0, -1e3]);
    }
    s.allow_experimental();
    let piece = |to, offset, joint| TendonPiece {
        to,
        offset: [0.03, offset],
        shape: TendonShape::Smooth(joint),
    };
    let options = StagedOptions {
        stages: vec![
            ConstructionStage {
                add: vec![1, 2],
                age: Some(10.0),
                loads: vec![acts("dead")],
                tendons: vec!["t".into()],
                ..stage("stress", 10.0)
            },
            stage("old", 5000.0),
        ],
        materials: vec![AgeingMaterial {
            id: "c40".into(),
            parts: vec![1, 2],
            creep: Some(CreepCoefficient::Terms(vec![CreepTerm {
                factor: 2.0,
                age_shift: 0.0,
                age_power: 0.0,
                delay: 500.0,
                power: 1.0,
                exponent: 0.3,
            }])),
            ..Default::default()
        }],
        tendons: vec![StagedTendon {
            id: "t".into(),
            line: TendonLine::Members(vec![1, 2]),
            start: [0.03, 0.0],
            pieces: vec![
                piece(4.0, -0.12, 0.0),
                piece(10.0, 0.12, 0.8),
                piece(14.0, -0.1, 0.2),
                piece(18.0, 0.0, 1.0),
            ],
            area: STRANDS,
            modulus: 195e9,
            stressing: Stressing::Jacks {
                pulls: vec![(true, 1.1e6, 0.0)],
                friction: 0.19,
                wobble: 0.001,
            },
            bonded: true,
            relaxation: None,
            chords: None,
        }],
        combinations: vec![combination("S", "old", [1.0, 1.0, 0.0])],
        member_parts: Some(8),
        ..Default::default()
    };
    let section = json!({"id": "b", "concrete": "c",
        "shape": {"kind": "rectangle", "width": 0.6, "height": 0.4},
        "bars": [{"steel": "bars", "area": 5e-4, "layout": {"kind": "points",
            "points": [[-0.15, -0.25], [0.15, -0.25], [0.15, 0.25]]}}], "service": {}});
    s.concrete_design(materials(
        json!([section]),
        json!([{"members": [1, 2], "section": "b", "service": ["S"],
            "tendons": [{"id": "t", "steel": "strand"}]}]),
    ));
    let results = s.staged_construction(&options).unwrap();
    let forces = results.tendon_forces("old", "t").unwrap();
    let parts = &results.staged.as_ref().unwrap().tendons[0].parts;
    for member in &results.concrete_members {
        let own = forces
            .iter()
            .zip(parts)
            .filter(|(_, p)| **p == member.member);
        let most = own.map(|(f, _)| *f).fold(0.0, f64::max);
        let stress = member.tendon_stress.as_ref().unwrap();
        // Where two chords meet, the one with less force counts, so the ends of the largest one
        // can both be left to its neighbours.
        near(stress.stress, most / STRANDS, 6e-3);
        let near_chord = forces
            .iter()
            .any(|f| (f / STRANDS - stress.stress).abs() < 1e-6 * stress.stress);
        assert!(near_chord, "{}", stress.stress);
    }
}

#[test]
fn a_strip_of_a_slab_counts_the_tendons_that_cross_it() {
    let mut s = Structure::space();
    s.material("c", &[("E", 32e9), ("G", 13e9)]);
    let at = |i: u32, j: u32| 1 + i + 100 * j;
    let (n, m) = (16, 6);
    for j in 0..=m {
        for i in 0..=n {
            s.node(at(i, j), [f64::from(i) * 0.5, f64::from(j) * 0.5, 0.0]);
        }
        let line: &[Dof] = if j == 0 {
            &[Dof::Ux, Dof::Uy, Dof::Uz]
        } else {
            &[Dof::Ux, Dof::Uz]
        };
        s.support(at(0, j), line);
        s.support(at(n, j), &[Dof::Uz]);
    }
    let mut shells = vec![];
    for j in 0..m {
        for i in 0..n {
            let id = 1000 + i + 100 * j;
            let corners = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            s.shell(id, corners, 0.25, "c", None);
            s.surface_load("dead", id, [0.0, 0.0, -8e3]);
            s.surface_load("live", id, [0.0, 0.0, -5e3]);
            shells.push(id);
        }
    }
    s.strip(
        "all",
        &Strip {
            shells: shells.clone(),
            from: [0.0, 1.5, 0.0],
            to: [8.0, 1.5, 0.0],
            positions: vec![0.3, 0.5],
            ..Default::default()
        },
    );
    s.allow_experimental();
    // Not the same on both sides of the strip.
    let places = [0.4, 1.7, 2.3];
    let tendons = places.map(|y| StagedTendon {
        id: format!("y{y}"),
        line: TendonLine::Shells {
            shells: shells.clone(),
            from: [0.0, y, 0.0],
            to: [8.0, y, 0.0],
        },
        start: [0.0, 0.0],
        pieces: vec![TendonPiece {
            to: 8.0,
            offset: [0.0, 0.0],
            shape: TendonShape::Parabola([0.0, -0.08]),
        }],
        area: 4e-4,
        modulus: 195e9,
        stressing: Stressing::Force(4.4e5),
        bonded: true,
        relaxation: None,
        chords: Some(16),
    });
    let options = StagedOptions {
        stages: vec![ConstructionStage {
            add: shells,
            loads: vec![acts("dead")],
            tendons: tendons.iter().map(|t| t.id.clone()).collect(),
            ..stage("now", 0.0)
        }],
        combinations: vec![
            combination("U", "now", [1.2, 1.0, 1.6]),
            combination("D", "now", [1.0, 1.0, 0.0]),
        ],
        tendons: tendons.to_vec(),
        ..Default::default()
    };
    let steel = |id: &String| json!({"id": id, "steel": "strand"});
    let section = json!({"id": "slab", "concrete": "c",
        "shape": {"kind": "rectangle", "width": 0.25, "height": 3.0},
        "bars": [{"steel": "bars", "area": 4e-4, "layout": {"kind": "points",
            "points": [[-1.4, -0.09], [1.4, -0.09]]}}],
        "strength": {"crushing": 0.0035}});
    let counted: Vec<_> = tendons.iter().map(|t| steel(&t.id)).collect();
    let mut design = materials(
        json!([section]),
        json!([{"strips": ["all"], "section": "slab", "strength": ["U"], "tendons": counted}]),
    );
    design["slabs"] = json!([{"id": "points", "shells": options.stages[0].add,
        "along": [1, 0, 0], "strength": ["D"]}]);
    s.concrete_design(design);
    let results = s.staged_construction(&options).unwrap();
    let worst = results.concrete_strips[0].strength.as_ref().unwrap();
    assert_eq!(worst.position, 0.5);
    let ultimate = (1.2 * 8e3 + 1.6 * 5e3) * 3.0 * 64.0 / 8.0;
    near(worst.force[1], -ultimate, 1e-6);
    for (tendon, y) in worst.tendons.iter().zip(places) {
        near(tendon.at[0], y - 1.5, 1e-9);
        near(tendon.at[1], -0.08, 1e-9);
    }
    // One tendon of each side does not balance: the section turns a little, less than 1 %.
    let (strands, bars) = (12e-4 * 1600e6, 8e-4 * 420e6);
    let depth = (strands + bars) / (25e6 * 3.0);
    let top = 0.125 - depth / 2.0;
    let resisted = strands * (top + 0.08) + bars * (top + 0.09);
    near(worst.utilization, ultimate / resisted, 0.01);
    // Point by point the tendons are loads: they balance part of the dead one.
    let balanced = 3.0 * 8.0 * 4.4e5 * 0.08 / 64.0;
    let left = (8e3 * 3.0 - balanced) * 64.0 / 8.0 / 3.0;
    let needs = &results.concrete_slabs[0].required;
    let bottom = needs
        .iter()
        .find(|m| m.face == "bottom" && m.direction == "along");
    near(bottom.unwrap().moment, left, 0.2);
}

#[test]
fn a_composite_section_takes_the_forces_of_the_stages() {
    // Steel beam at the axis with a slab over it, propped, in one stage.
    let mut s = Structure::space();
    s.material("c", &[("E", 210e9), ("G", 81e9)]);
    s.section("b", &[("A", 0.03), ("Iy", 6e-4), ("Iz", 3e-4), ("J", 1e-5)]);
    s.node(1, [0.0, 0.0, 0.0]).node(2, [10.0, 0.0, 0.0]);
    s.member(1, [1, 2], "b", "c");
    s.support(1, &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx]);
    s.support(2, &[Dof::Uy, Dof::Uz]);
    s.uniform_load("dead", 1, [0.0, 0.0, -20e3]);
    s.uniform_load("live", 1, [0.0, 0.0, -10e3]);
    s.allow_experimental();
    let options = StagedOptions {
        stages: vec![ConstructionStage {
            add: vec![1],
            loads: vec![acts("dead")],
            ..stage("now", 0.0)
        }],
        combinations: vec![combination("U", "now", [1.2, 1.0, 1.6])],
        ..Default::default()
    };
    let section = json!({"id": "mixed", "concrete": "c",
        "shape": {"kind": "polygon", "points": [[-1, 0.2], [1, 0.2], [1, 0.32], [-1, 0.32]]},
        "profiles": [{"steel": "bars", "shape": {"kind": "rectangle", "width": 0.4, "height": 0.02}}],
        "strength": {"crushing": 0.02}});
    s.concrete_design(materials(
        json!([section]),
        json!([{"members": [1], "section": "mixed", "strength": ["U"]}]),
    ));
    let results = s.staged_construction(&options).unwrap();
    let worst = results.concrete_members[0].strength.as_ref().unwrap();
    let steel = 0.4 * 0.02 * 420e6;
    let resisted = steel * (0.32 - steel / (25e6 * 2.0) / 2.0);
    let ultimate = (1.2 * 20e3 + 1.6 * 10e3) * 100.0 / 8.0;
    // The steel near the slab does not reach its yield: the rest is the plastic moment.
    near(worst.utilization, ultimate / resisted, 1e-3);
}

#[test]
fn mistakes_name_what_is_wrong() {
    let fails = |change: &dyn Fn(&mut Value), text: &str| {
        let (mut s, options, mut design) = beam();
        change(&mut design);
        s.concrete_design(design);
        let fault = s.staged_construction(&options).unwrap_err().to_string();
        assert!(fault.contains(text), "{fault}");
    };
    let member =
        |key: &'static str, value: Value| move |d: &mut Value| d["members"][0][key] = value.clone();
    fails(&member("strength", json!(["now"])), "`primary` = false");
    fails(
        &member("tendons", json!([{"id": "x", "steel": "strand"}])),
        "tendon x is missing",
    );
    fails(
        &member("tendons", json!([{"id": "t", "steel": "x"}])),
        "Material x",
    );
    fails(
        &member(
            "tendons",
            json!([{"id": "t", "steel": "strand", "strength_stress": 1.2e9}]),
        ),
        "without bond",
    );
    fails(
        &|d| d["sections"][0]["bars"][0]["stress"] = json!(1e8),
        "of its own",
    );
    fails(
        &|d| {
            let concrete = d["concretes"][0].as_object_mut().unwrap();
            concrete.remove("service_modulus");
            let section = d["sections"][0].as_object_mut().unwrap();
            section.remove("service");
            d["members"][0]["service"] = json!([]);
        },
        "needs `service_modulus`",
    );
}
