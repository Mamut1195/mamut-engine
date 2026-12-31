//! `deflections` of the slabs of `concrete_design`; see `provenance/ENG-SEC-010.md`.
use engine_api::{run, CancelToken, Results, SlabDeflection, Structure};
use engine_core::math;
use engine_core::units::UnitSystem;
use engine_core::Dof;
use serde_json::{json, Value};

const THICKNESS: f64 = 0.2;
const DEPTH: f64 = 0.16;
/// Bars per meter near one face.
const STEEL: f64 = 8e-4;
const CONCRETE: f64 = 25e9;
const TENSILE: f64 = 2.5e6;
const LENGTH: f64 = 4.0;
const PARTS: u32 = 8;
/// The rounds stop when a deflection changes ten times less.
const SETTLED: f64 = 1e-5;

#[track_caller]
fn near(actual: f64, expected: f64, tolerance: f64) {
    let error = (actual - expected).abs();
    assert!(
        error <= tolerance * expected.abs(),
        "{actual} is not {expected}"
    );
}

/// Strip of 1 m along X, or along Y with `turned`, fixed at its start, with a force at the
/// tip in each case. A quarter of the shells starts at each of its corners.
fn cantilever(turned: bool, units: UnitSystem, tips: &[(&str, f64)]) -> Structure {
    let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
    let mut s = Structure::space().with_units(units);
    s.material("c", &[("E", CONCRETE * kilo), ("G", CONCRETE / 2.0 * kilo)]);
    let at = |i: u32, j: u32| 1 + i + (PARTS + 1) * j;
    for j in 0..3 {
        for i in 0..=PARTS {
            let (x, y) = (LENGTH / f64::from(PARTS) * f64::from(i), 0.5 * f64::from(j));
            let place = if turned { [-y, x, 0.0] } else { [x, y, 0.0] };
            s.node(at(i, j), place);
        }
        s.support(
            at(0, j),
            &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz],
        );
    }
    for j in 0..2 {
        for i in 0..PARTS {
            let mut nodes = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            nodes.rotate_left((i % 4) as usize);
            s.shell(100 + i + PARTS * j, nodes, THICKNESS, "c", None);
        }
    }
    for (case, force) in tips {
        for (j, share) in [(0, 0.25), (1, 0.5), (2, 0.25)] {
            let down = -share * force * kilo;
            s.node_load(case, at(PARTS, j), [0.0, 0.0, down, 0.0, 0.0, 0.0]);
        }
    }
    s.allow_experimental();
    s
}

/// Bars near the top face, `STEEL` per meter, in both directions.
fn design(turned: bool, deflections: Value) -> Value {
    let along = if turned { [0, 1, 0] } else { [1, 0, 0] };
    json!({
        "slabs": [{"id": "s", "along": along, "strength": ["dead"], "sections": ["strip", "strip"],
            "shells": (100..100 + 2 * PARTS).collect::<Vec<_>>(), "deflections": deflections}],
        "concretes": [{"id": "c", "service_modulus": CONCRETE,
            "curve": {"kind": "block", "stress": 20e6, "depth_ratio": 0.8}}],
        "steels": [{"id": "s", "service_modulus": 2e11,
            "curve": {"kind": "elastic_plastic", "modulus": 2e11, "yield_stress": 4e8}}],
        "sections": [{"id": "strip", "concrete": "c",
            "shape": {"kind": "rectangle", "width": THICKNESS, "height": 0.5},
            "bars": [{"steel": "s", "area": STEEL / 4.0,
                "layout": {"kind": "points", "points": [[-0.125, 0.06], [0.125, 0.06]]}}],
            "strength": {"crushing": 0.003},
            "service": {"curvature": {"tensile_strength": TENSILE, "persistence": 1.0}}}]})
}

fn solve(s: &mut Structure, design: Value) -> Results {
    s.concrete_design(design);
    s.static_linear().unwrap()
}

fn found<'a>(results: &'a Results, id: &str) -> &'a SlabDeflection {
    let mut all = results.concrete_slabs[0].deflections.iter();
    all.find(|d| d.id == id).unwrap()
}

/// Section of 1 m by hand, with `bars` per meter: stiffness and centroid from the compressed face, and what cracks it.
struct Hand {
    whole: f64,
    centroid: f64,
    broken: f64,
    cracking: f64,
}

fn hand(creep: f64, bars: f64) -> Hand {
    let modulus = CONCRETE / (1.0 + creep);
    let ratio = 2e11 / modulus;
    let extra = (ratio - 1.0) * bars;
    let area = THICKNESS + extra;
    let centroid = (THICKNESS * THICKNESS / 2.0 + extra * DEPTH) / area;
    let inertia = math::powi(THICKNESS, 3) / 12.0
        + THICKNESS * math::powi(centroid - THICKNESS / 2.0, 2)
        + extra * math::powi(DEPTH - centroid, 2);
    let steel = ratio * bars;
    let x = -steel + math::sqrt(steel * steel + 2.0 * steel * DEPTH);
    let cracked = math::powi(x, 3) / 3.0 + steel * math::powi(DEPTH - x, 2);
    Hand {
        whole: modulus * inertia,
        centroid,
        broken: modulus * cracked,
        cracking: TENSILE * inertia / (THICKNESS - centroid),
    }
}

/// Tip deflection of the strip when each shell bends as its center: the moments of a
/// cantilever do not depend on its stiffness. Without the part of the shear.
fn tip(curvature: impl Fn(f64) -> f64) -> f64 {
    let size = LENGTH / f64::from(PARTS);
    let arms = (0..PARTS).map(|i| LENGTH - size * (f64::from(i) + 0.5));
    arms.map(|arm| curvature(arm) * size * arm).sum()
}

/// Of the elastic strip, with 5/6 of its thickness and the modulus that `whole` has.
fn shear(force: f64, whole: f64) -> f64 {
    let modulus = whole * 12.0 / math::powi(THICKNESS, 3);
    force * LENGTH / (5.0 / 6.0 * modulus / 2.0 * THICKNESS)
}

#[test]
fn a_strip_deflects_as_its_cracked_sections_by_hand() {
    let (dead, all) = (5e3, 14e3);
    let states = json!({"states": [
        {"id": "short", "load": "all"},
        {"id": "before", "load": "dead"},
        {"id": "after", "load": "dead", "cracked_by": ["short"]},
        {"id": "long", "load": "dead", "creep": 2.0, "persistence": 0.5, "cracked_by": ["short"]}
    ], "sums": [{"id": "late", "terms": [
        {"state": "long", "factor": 1.0}, {"state": "before", "factor": -1.0}]}]});
    let (now, late) = (hand(0.0, STEEL), hand(2.0, STEEL));
    let mean = |hand: &Hand, moment: f64, share: f64| {
        moment * ((1.0 - share) / hand.whole + share / hand.broken)
    };
    let share = |hand: &Hand, moment: f64, persistence: f64| {
        if moment > hand.cracking {
            1.0 - persistence * math::powi(hand.cracking / moment, 2)
        } else {
            0.0
        }
    };
    let short = tip(|x| mean(&now, all * x, share(&now, all * x, 1.0))) + shear(all, now.whole);
    let before = tip(|x| mean(&now, dead * x, share(&now, dead * x, 1.0))) + shear(dead, now.whole);
    let after = tip(|x| mean(&now, dead * x, share(&now, all * x, 1.0))) + shear(dead, now.whole);
    let long = tip(|x| {
        let open = share(&now, all * x, 1.0).max(share(&now, dead * x, 0.5));
        mean(&late, dead * x, open)
    }) + shear(dead, late.whole);
    assert!(before < after && after < long);
    for units in [UnitSystem::Si, UnitSystem::KilonewtonMeter] {
        for turned in [false, true] {
            let mut s = cantilever(turned, units, &[("dead", dead), ("all", all)]);
            let results = solve(&mut s, design(turned, states.clone()));
            for (id, expected) in [
                ("short", short),
                ("before", before),
                ("after", after),
                ("long", long),
                ("late", long - before),
            ] {
                near(found(&results, id).deflection, expected, SETTLED);
            }
            // The first shell cracks along the strip, and not across it.
            let near_support = found(&results, "short").shells[0].cracked;
            near(near_support[0], share(&now, all * 3.75, 1.0), SETTLED);
            assert_eq!(near_support[1], 0.0);
        }
    }
}

#[test]
fn slabs_crack_together_each_with_its_bars() {
    let force = 14e3;
    let (few, many) = (hand(1.0, STEEL), hand(1.0, 2.0 * STEEL));
    let fresh = [hand(0.0, STEEL), hand(0.0, 2.0 * STEEL)];
    // The cracks open without creep.
    let bent = |old: &Hand, fresh: &Hand, moment: f64| {
        let open = (1.0 - math::powi(fresh.cracking / moment, 2)).max(0.0);
        moment * ((1.0 - open) / old.whole + open / old.broken)
    };
    let inner = |arm: f64| arm > LENGTH / 2.0;
    let expected = tip(|x| {
        if inner(x) {
            bent(&few, &fresh[0], force * x)
        } else {
            bent(&many, &fresh[1], force * x)
        }
    }) + 0.5 * (shear(force, few.whole) + shear(force, many.whole));
    let half = |from: u32| {
        let row = |j: u32| (0..PARTS / 2).map(move |i| 100 + from + i + PARTS * j);
        json!(row(0).chain(row(1)).collect::<Vec<_>>())
    };
    // The line ends at a node of the other slab.
    let mut design = design(
        false,
        json!({"states": [{"id": "now", "load": "dead", "creep": 1.0}],
            "with_slabs": ["tip"], "chords": [{"id": "side", "nodes": [1, 1 + PARTS]}]}),
    );
    let mut section = design["sections"][0].clone();
    section["id"] = json!("more");
    section["bars"][0]["area"] = json!(STEEL / 2.0);
    design["sections"].as_array_mut().unwrap().push(section);
    design["slabs"][0]["shells"] = half(0);
    // After the one that asks for it.
    let tip = json!({"id": "tip", "along": [1, 0, 0], "strength": ["dead"],
        "sections": ["more", "more"], "shells": half(PARTS / 2)});
    design["slabs"].as_array_mut().unwrap().push(tip);
    let mut s = cantilever(false, UnitSystem::Si, &[("dead", force)]);
    let results = solve(&mut s, design);
    let own = found(&results, "now");
    assert_eq!((own.nodes.len(), own.shells.len()), (27, 16));
    near(own.deflection, expected, SETTLED);
    near(own.chords[0].length, LENGTH, 1e-12);
}

#[test]
fn shrinkage_bends_a_strip_toward_the_face_without_bars() {
    let strain = 4e-4;
    let states = json!({"states": [
        {"id": "with", "load": "dead", "creep": 1.5, "shrinkage": strain},
        {"id": "without", "load": "dead", "creep": 1.5}
    ], "sums": [{"id": "own", "terms": [
        {"state": "with", "factor": 1.0}, {"state": "without", "factor": -1.0}]}],
        "chords": [{"id": "side", "nodes": [1, 1 + PARTS]}]});
    let hand = hand(1.5, STEEL);
    let curvature = 2e11 * STEEL * strain * (DEPTH - hand.centroid) / hand.whole;
    // Bars at the top hold it back there, so the bottom shortens more and the tip goes down.
    let expected = curvature * LENGTH * LENGTH / 2.0;
    for turned in [false, true] {
        let mut s = cantilever(turned, UnitSystem::Si, &[("dead", 1.0)]);
        let results = solve(&mut s, design(turned, states.clone()));
        let own = found(&results, "own");
        // It also bends across, so the corners go lower than the middle. The mean with the
        // shares of a load at the tip, which only bends it along, does not have that part.
        let at = |j: u32| {
            let id = 1 + PARTS + (PARTS + 1) * j;
            own.nodes.iter().find(|n| n.id == id).unwrap().deflection
        };
        near(0.25 * at(0) + 0.5 * at(1) + 0.25 * at(2), expected, SETTLED);
        // From the line between its ends, a parabola goes up a quarter of that at the middle.
        let chord = &own.chords[0];
        assert_eq!((chord.node, chord.position), (1 + PARTS / 2, LENGTH / 2.0));
        near(chord.deflection, -expected / 4.0, 0.03);
    }
}

/// Square slab of 6 m with a load, N/m², on supports along its sides.
fn plate(parts: u32, load: f64) -> (Structure, Vec<u32>) {
    let mut s = Structure::space();
    s.material("c", &[("E", CONCRETE), ("G", CONCRETE / 2.0)]);
    let at = |i: u32, j: u32| 1 + i + (parts + 1) * j;
    let size = 6.0 / f64::from(parts);
    for j in 0..=parts {
        for i in 0..=parts {
            s.node(at(i, j), [size * f64::from(i), size * f64::from(j), 0.0]);
            let edge = i == 0 || j == 0 || i == parts || j == parts;
            match (i, j) {
                (0, 0) => s.support(at(i, j), &[Dof::Ux, Dof::Uy, Dof::Uz]),
                (_, 0) if i == parts => s.support(at(i, j), &[Dof::Uy, Dof::Uz]),
                _ if edge => s.support(at(i, j), &[Dof::Uz]),
                _ => &mut s,
            };
        }
    }
    let mut shells = Vec::new();
    for j in 0..parts {
        for i in 0..parts {
            let nodes = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            let id = 1000 + i + parts * j;
            s.shell(id, nodes, THICKNESS, "c", None);
            s.surface_load("dead", id, [0.0, 0.0, -load]);
            shells.push(id);
        }
    }
    s.allow_experimental();
    (s, shells)
}

/// Without tension in the concrete, the element of `nonlinearStatic` that integrates the
/// thickness in strips finds the same: it knows nothing of sections nor of their torsion.
#[test]
fn a_slab_that_twists_deflects_as_one_made_of_strips() {
    let area = 5e-4;
    for angle in [0.0, std::f64::consts::FRAC_PI_4] {
        let (mut s, shells) = plate(8, 12e3);
        let mut asked = design(false, json!({"states": [{"id": "now", "load": "dead"}]}));
        asked["slabs"][0]["shells"] = json!(shells);
        asked["slabs"][0]["along"] = json!([math::cos(angle), math::sin(angle), 0.0]);
        let section = &mut asked["sections"][0];
        section["bars"] = json!([{"steel": "s", "area": area / 4.0, "layout": {"kind": "points",
            "points": [[-0.125, 0.07], [0.125, 0.07], [-0.125, -0.07], [0.125, -0.07]]}}]);
        section["service"]["curvature"] = json!({"tensile_strength": 1.0, "persistence": 0.0});
        let results = solve(&mut s, asked);

        let (s, _) = plate(8, 12e3);
        let mut other = s.document(json!({"method": "nonlinearStatic", "options": {
            "case": "dead", "load_factors": [0.5, 1.0], "tolerance": 1e-6,
            "max_iterations": 200, "force_scale": 1e3, "displacement_tolerance": 1e-8,
            "displacement_scale": 0.01}}));
        let model = &mut other["model"];
        let laws = model["laws"].as_array_mut().unwrap();
        laws.push(json!({"name": "b", "kind": "elastic",
            "parameters": [{"name": "E", "value": 2e11}]}));
        let bars: Vec<_> = [angle, angle + std::f64::consts::FRAC_PI_2]
            .into_iter()
            .flat_map(|angle| {
                [0.07, -0.07].map(|z| json!({"law": "b", "area": area, "z": z, "angle": angle}))
            })
            .collect();
        // So strong that it stays on the straight part of its curve.
        model["shell_sections"] = json!([{"id": "r", "reinforced": {"thickness": THICKNESS,
            "strips": 20, "bars": bars, "concrete": {"fc": 0.1 * CONCRETE, "ec0": 0.2,
            "fcu": 0.09 * CONCRETE, "ecu": 0.4}}}]);
        for shell in model["shells"].as_array_mut().unwrap() {
            let shell = shell.as_object_mut().unwrap();
            shell.remove("thickness");
            shell.remove("law");
            shell.insert("section".into(), json!("r"));
        }
        let text = run(&other.to_string(), &CancelToken::new(), |_| {}).document;
        let other: Value = serde_json::from_str(&text).unwrap();
        let steps = other["convergence"]["steps"].as_array().unwrap();
        let nodes = steps.last().unwrap()["results"]["nodes"]
            .as_array()
            .unwrap();
        let down = nodes
            .iter()
            .map(|n| -n["displacements"][2].as_f64().unwrap());
        near(
            found(&results, "now").deflection,
            down.fold(0.0, f64::max),
            0.08,
        );
    }
}

/// Just over the load that cracks it, a slab without help between its cracks bends eight times
/// as much. The value is that of the rounds one by one, which come closer slowly.
#[test]
fn a_slab_settles_with_a_load_just_over_the_one_that_cracks_it() {
    let (mut s, shells) = plate(8, 14e3);
    let mut asked = design(false, json!({"states": [{"id": "now", "load": "dead"}]}));
    asked["slabs"][0]["shells"] = json!(shells);
    let section = &mut asked["sections"][0];
    section["bars"] = json!([{"steel": "s", "area": 1.25e-4, "layout": {"kind": "points",
        "points": [[-0.125, 0.07], [0.125, 0.07], [-0.125, -0.07], [0.125, -0.07]]}}]);
    section["service"]["curvature"]["persistence"] = json!(0.0);
    let results = solve(&mut s, asked);
    let own = found(&results, "now");
    near(own.deflection, 33.805e-3, 1e-3);
    assert!(own.iterations.unwrap() < 100);
}

/// The pull opens cracks where the moment alone would not, and does not bend the strip.
#[test]
fn a_pull_in_the_plane_opens_cracks() {
    let (force, pull) = (3e3, 300e3);
    let hand = hand(0.0, STEEL);
    let area = THICKNESS + (2e11 / CONCRETE - 1.0) * STEEL;
    let opened = |moment: f64| {
        // At the middle of the thickness, farther from the stretched face than the centroid.
        let bent = moment - pull * (hand.centroid - THICKNESS / 2.0);
        let tension = pull / area + bent * TENSILE / hand.cracking;
        (1.0 - math::powi(TENSILE / tension, 2)).max(0.0)
    };
    let expected = tip(|x| {
        let (moment, open) = (force * x, opened(force * x));
        moment * ((1.0 - open) / hand.whole + open / hand.broken)
    }) + shear(force, hand.whole);
    assert!(force * LENGTH < hand.cracking && opened(force * LENGTH) > 0.2);
    let mut s = cantilever(false, UnitSystem::Si, &[("dead", force)]);
    for (j, share) in [(0, 0.25), (1, 0.5), (2, 0.25)] {
        let at = 1 + PARTS + (PARTS + 1) * j;
        s.node_load("dead", at, [share * pull, 0.0, 0.0, 0.0, 0.0, 0.0]);
    }
    let states = json!({"states": [{"id": "now", "load": "dead"}]});
    let results = solve(&mut s, design(false, states));
    near(found(&results, "now").deflection, expected, 0.02);
}

/// Shrinkage bends a cracked zone to the side of its moment, which changes sense along a strip
/// with fixed ends that a pull cracks all over.
#[test]
fn a_cracked_strip_settles_where_its_moment_changes_sense() {
    let mut s = cantilever(false, UnitSystem::Si, &[]);
    for j in 0..3 {
        let end = 1 + PARTS + (PARTS + 1) * j;
        s.support(end, &[Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz]);
        s.node_load("dead", end, [400e3, 0.0, 0.0, 0.0, 0.0, 0.0]);
        s.node_load("dead", end - 3, [0.0, 0.0, -8e3, 0.0, 0.0, 0.0]);
    }
    let state = json!({"id": "now", "load": "dead", "creep": 2.0, "shrinkage": 4e-4});
    let mut design = design(false, json!({"states": [state]}));
    design["sections"][0]["bars"][0]["layout"]["points"] = json!([[-0.125, 0.002], [0.125, 0.002]]);
    let results = solve(&mut s, design);
    let own = found(&results, "now");
    assert!(own.shells.iter().all(|shell| shell.cracked[0] > 0.5));
    assert!(own.deflection > 0.0 && own.iterations.unwrap() < 100);
}

/// Curvature by hand of a strip of 1 m whose bars yield at `stress`, or `None` before that.
fn yielded(moment: f64, stress: f64) -> Option<f64> {
    let pull = stress * STEEL;
    let steel = 2e11 / CONCRETE * STEEL;
    let elastic = -steel + math::sqrt(steel * steel + 2.0 * steel * DEPTH);
    (moment > pull * (DEPTH - elastic / 3.0)).then(|| {
        let x = 3.0 * (DEPTH - moment / pull);
        2.0 * pull / (CONCRETE * x * x)
    })
}

#[test]
fn bars_that_yield_bend_a_strip_much_more() {
    let (force, stress) = (9.3e3, 280e6);
    let hand = hand(0.0, STEEL);
    let curvature = |moment: f64| {
        let share = (1.0 - math::powi(hand.cracking / moment, 2)).max(0.0);
        let broken = yielded(moment, stress).unwrap_or(moment / hand.broken);
        (1.0 - share) * moment / hand.whole + share * broken
    };
    let expected = tip(|x| curvature(force * x)) + shear(force, hand.whole);
    // Only the first shell yields.
    let arm = |i: f64| LENGTH - (i + 0.5) * LENGTH / f64::from(PARTS);
    assert!(yielded(force * arm(0.0), stress).is_some());
    assert!(yielded(force * arm(1.0), stress).is_none());
    let mut s = cantilever(false, UnitSystem::Si, &[("dead", force)]);
    let state = json!({"id": "now", "load": "dead"});
    let mut design = design(false, json!({"states": [state]}));
    let elastic = {
        let results = solve(&mut s, design.clone());
        found(&results, "now").deflection
    };
    design["steels"][0]["service_yield"] = json!(stress);
    let results = solve(&mut s, design.clone());
    // Each round takes away a smaller part of what is left once bars yield.
    near(found(&results, "now").deflection, expected, 10.0 * SETTLED);
    assert!(expected > 1.2 * elastic);
    // Past what the bars resist nothing balances it.
    design["steels"][0]["service_yield"] = json!(0.8 * stress);
    s.concrete_design(design);
    let error = s.static_linear().unwrap_err().to_string();
    assert!(error.contains("do not settle"), "{error}");
}

/// The load of a strip with fixed ends grows past the one that first yields its bars, up to the
/// one that yields them at both ends and under it.
#[test]
fn a_strip_with_fixed_ends_holds_until_its_bars_yield_in_three_places() {
    let stress = 280e6;
    // With both layers pulled to the yield, which only an endless curvature gives.
    let resisted = stress * STEEL * THICKNESS;
    // By hand, between the centers of the shells: 1 m on one side of the load, 2 m on the other.
    let most = 2.0 * resisted / 1.0 + 2.0 * resisted / 2.0;
    let deflect = |force: f64, yields: Option<f64>| {
        let mut s = cantilever(false, UnitSystem::Si, &[]);
        for (j, share) in [(0, 0.25), (1, 0.5), (2, 0.25)] {
            let first = 1 + (PARTS + 1) * j;
            s.support(
                first + PARTS,
                &[Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz],
            );
            let down = -share * force;
            s.node_load("dead", first + 3, [0.0, 0.0, down, 0.0, 0.0, 0.0]);
        }
        let mut design = design(false, json!({"states": [{"id": "now", "load": "dead"}]}));
        design["sections"][0]["bars"][0]["layout"]["points"] = json!([
            [-0.125, 0.06],
            [0.125, 0.06],
            [-0.125, -0.06],
            [0.125, -0.06]
        ]);
        if let Some(stress) = yields {
            design["steels"][0]["service_yield"] = json!(stress);
        }
        s.concrete_design(design);
        let results = s.static_linear().map_err(|error| error.to_string())?;
        Ok::<_, String>(found(&results, "now").deflection)
    };
    // The elastic moment at the fixed end is 0.415 of the load, over what yields its bars.
    let force = 0.85 * most;
    assert!(0.415 * force > resisted);
    let (soft, elastic) = (deflect(force, Some(stress)), deflect(force, None));
    assert!(soft.unwrap() > 1.2 * elastic.unwrap());
    let error = deflect(1.03 * most, Some(stress)).unwrap_err();
    assert!(error.contains("do not settle"), "{error}");
}

/// Beam as wide as a strip, 0.5 m, in `parts` members from a fixed node to the corner of a
/// shell that nothing else holds. It ends `arm` before that node, which does not turn if it is
/// `held`.
fn on_a_beam(
    (parts, arm): (u32, f64),
    held: bool,
    loads: impl Fn(&mut Structure, &[u32]),
) -> Structure {
    let mut s = Structure::space();
    s.material("c", &[("E", CONCRETE), ("G", CONCRETE / 2.0)]);
    // Another stiffness than that of the section, which is the one that counts.
    let inertia = [0.4 * 0.5 * math::powi(THICKNESS, 3) / 12.0, 1e-3];
    s.section(
        "beam",
        &[
            ("A", 0.1),
            ("Iy", inertia[0]),
            ("Iz", inertia[1]),
            ("J", 1e-3),
        ],
    );
    let every = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];
    for i in 0..=parts {
        let x = LENGTH * f64::from(i) / f64::from(parts);
        s.node(200 + i, [x, 0.0, 0.0]);
    }
    s.support(200, &every);
    let last = 200 + parts;
    if held {
        s.support(last, &[Dof::Ry]);
    }
    let corners = [[0.5, 0.0], [0.5, 0.5], [0.0, 0.5]];
    for (i, [x, y]) in corners.into_iter().enumerate() {
        s.node(300 + i as u32, [LENGTH + x, y, 0.0]);
    }
    s.shell(100, [last, 300, 301, 302], THICKNESS, "c", None);
    let members: Vec<u32> = (0..parts).collect();
    for &i in &members {
        let end = if i + 1 == parts { -arm } else { 0.0 };
        s.member(1 + i, [200 + i, 201 + i], "beam", "c")
            .offsets([0.0; 3], [end, 0.0, 0.0]);
    }
    loads(&mut s, &members.iter().map(|i| 1 + i).collect::<Vec<_>>());
    s.allow_experimental();
    s
}

/// The same bars in the beam and in the slab.
fn beam_design(members: &[u32], states: Value) -> Value {
    let mut asked = design(false, json!({"states": states, "with_members": members}));
    asked["slabs"][0]["shells"] = json!([100]);
    asked["members"] = json!([{"members": members, "section": "strip"}]);
    asked
}

#[test]
fn members_crack_with_the_slab_as_their_sections_by_hand() {
    const SHRINKAGE: f64 = 3e-4;
    let (tip_force, line) = (2e3, 1.5e3);
    let states = json!([
        {"id": "short", "load": "both"},
        {"id": "before", "load": "dead"},
        {"id": "long", "load": "dead", "creep": 2.0, "shrinkage": SHRINKAGE,
            "cracked_by": ["short"]}
    ]);
    let (now, late) = (hand(0.0, STEEL), hand(2.0, STEEL));
    let open = |moment: f64| (1.0 - math::powi(now.cracking / moment, 2)).max(0.0);
    let bent = |hand: &Hand, moment: f64, open: f64| {
        moment * ((1.0 - open) / hand.whole + open / hand.broken)
    };
    // The bars shorten with the concrete, which bends more for the same pull.
    let shrunk = |moment: f64, open: f64| {
        let modulus = CONCRETE / 3.0;
        let push = 2e11 * STEEL * SHRINKAGE * (DEPTH - late.centroid);
        let (mut low, mut high) = (1e-6, DEPTH);
        for _ in 0..60 {
            let x = 0.5 * (low + high);
            let pull = moment / (DEPTH - x / 3.0);
            let curvature = 2.0 * pull / (modulus * x * x);
            if curvature * (DEPTH - x) > SHRINKAGE + pull / (2e11 * STEEL) {
                low = x;
            } else {
                high = x;
            }
        }
        let broken = 2.0 * moment / (DEPTH - low / 3.0) / (modulus * low * low);
        (1.0 - open) * (moment + push) / late.whole + open * broken
    };
    let loads = |s: &mut Structure, members: &[u32]| {
        let last = 200 + members.len() as u32;
        s.node_load("dead", last, [0.0, 0.0, -tip_force, 0.0, 0.0, 0.0]);
        for &member in members {
            s.uniform_load("dead", member, [0.0, 0.0, -line]);
        }
        s.combination("both", &[("dead", 2.0)]);
    };
    for (parts, arm) in [(1, 0.0), (3, 0.0), (1, 0.6)] {
        // Per metre of width: at `x` from the node, with the line load up to the arm.
        let moment = |x: f64| 2.0 * (tip_force * x + line * math::powi(x - arm, 2) / 2.0);
        let short = along([arm, LENGTH], &|x| {
            bent(&now, 2.0 * moment(x), open(2.0 * moment(x))) * x
        });
        let before = along([arm, LENGTH], &|x| {
            bent(&now, moment(x), open(moment(x))) * x
        });
        let long = along([arm, LENGTH], &|x| {
            shrunk(moment(x), open(2.0 * moment(x))) * x
        });
        let mut s = on_a_beam((parts, arm), false, loads);
        let members: Vec<u32> = (1..=parts).collect();
        let results = solve(&mut s, beam_design(&members, states.clone()));
        for (id, expected) in [("short", short), ("before", before), ("long", long)] {
            let nodes = &found(&results, id).nodes;
            let end = nodes.iter().find(|n| n.id == 200 + parts).unwrap();
            near(end.deflection, expected, 2e-3);
        }
        let members = &found(&results, "short").members;
        assert_eq!(members.len(), parts as usize);
        near(members[0].cracked, open(2.0 * moment(LENGTH)), 0.02);
    }
}

/// Integral over a stretch.
fn along([from, to]: [f64; 2], value: &dyn Fn(f64) -> f64) -> f64 {
    let step = (to - from) / 4000.0;
    let places = (0..4000).map(|i| from + step * (f64::from(i) + 0.5));
    places.map(|x| value(x) * step).sum()
}

/// The end next to the slab moves down without turning, so the moments depend on the cracks.
#[test]
fn a_member_with_held_ends_shares_its_moments_as_it_cracks() {
    let force = 9e3;
    // Bars near both faces, those of the pressed one inside the concrete or out of it.
    let ratio = 2e11 / CONCRETE;
    let other = THICKNESS - DEPTH;
    let inside = |x: f64| if x > other { ratio - 1.0 } else { ratio };
    let (mut low, mut high) = (0.0, DEPTH);
    for _ in 0..60 {
        let x = 0.5 * (low + high);
        let pressed = x * x / 2.0 + inside(x) * STEEL * (x - other);
        if pressed < ratio * STEEL * (DEPTH - x) {
            low = x;
        } else {
            high = x;
        }
    }
    let arm = DEPTH - THICKNESS / 2.0;
    let whole = math::powi(THICKNESS, 3) / 12.0 + 2.0 * (ratio - 1.0) * STEEL * arm * arm;
    let hand = Hand {
        whole: CONCRETE * whole,
        centroid: THICKNESS / 2.0,
        broken: CONCRETE
            * (math::powi(low, 3) / 3.0
                + inside(low) * STEEL * math::powi(low - other, 2)
                + ratio * STEEL * math::powi(DEPTH - low, 2)),
        cracking: TENSILE * whole / (THICKNESS / 2.0),
    };
    let curvature = |moment: f64| {
        let open = 1.0 - math::powi(hand.cracking / moment.abs().max(hand.cracking), 2);
        moment * ((1.0 - open) / hand.whole + open / hand.broken)
    };
    // A line load leaves other moments at each end. The one at the slab makes both ends keep
    // their turn.
    let moment = |x: f64, end: f64| 2.0 * force * x * x / 2.0 - end;
    let (mut less, mut more) = (0.0, force * LENGTH * LENGTH);
    for _ in 0..60 {
        let end = 0.5 * (less + more);
        if along([0.0, LENGTH], &|x| curvature(moment(x, end))) > 0.0 {
            less = end;
        } else {
            more = end;
        }
    }
    let expected = along([0.0, LENGTH], &|x| curvature(moment(x, less)) * x);
    let elastic = force * LENGTH * LENGTH / 3.0;
    assert!((less / elastic - 1.0).abs() > 0.03);
    for parts in [1, 4] {
        let mut s = on_a_beam((parts, 0.0), true, |s, members| {
            for &member in members {
                s.uniform_load("dead", member, [0.0, 0.0, -force]);
            }
        });
        let members: Vec<u32> = (1..=parts).collect();
        let mut asked = beam_design(&members, json!([{"id": "now", "load": "dead"}]));
        asked["sections"][0]["bars"][0]["layout"]["points"] = json!([
            [-0.125, 0.06],
            [0.125, 0.06],
            [-0.125, -0.06],
            [0.125, -0.06]
        ]);
        let results = solve(&mut s, asked);
        near(found(&results, "now").deflection, expected, 3e-3);
    }
}

#[test]
fn members_that_cannot_crack_say_why() {
    let fault = |members: Value, change: &dyn Fn(&mut Value)| {
        let mut s = on_a_beam((1, 0.0), false, |s, _| {
            s.node_load("dead", 201, [0.0, 0.0, -1e3, 0.0, 0.0, 0.0]);
        });
        let mut asked = beam_design(&[1], json!([{"id": "now", "load": "dead"}]));
        asked["slabs"][0]["deflections"]["with_members"] = members;
        asked["members"][0]["strength"] = json!(["dead"]);
        change(&mut asked);
        s.concrete_design(asked);
        s.static_linear().unwrap_err().to_string()
    };
    let half = |d: &mut Value| d["members"][0]["range"] = json!([0.0, 0.5]);
    let twice = |d: &mut Value| {
        d["slabs"][0]["deflections"]["states"][0]["member_stiffness"] =
            json!([{"members": [1], "factor": 0.5}]);
    };
    let same = |_: &mut Value| ();
    for (members, change, expected) in [
        (
            json!([7]),
            &same as &dyn Fn(&mut Value),
            "member 7 is missing",
        ),
        (json!([1, 1]), &same, "already there"),
        (json!([1]), &half, "from x/L 0.5 to 1"),
        (json!([1]), &twice, "which gives its stiffness"),
        (
            json!([1]),
            &|d: &mut Value| d["concretes"][0]["service_yield"] = json!(1e6),
            "only for steel",
        ),
    ] {
        let found = fault(members, change);
        assert!(found.contains(expected), "{found}");
    }
}

#[test]
fn members_keep_the_part_of_their_stiffness_that_a_state_gives() {
    let table = |modulus: f64, stiffness: Value| {
        let mut s = cantilever(false, UnitSystem::Si, &[("dead", 100.0)]);
        s.material("m", &[("E", modulus), ("G", modulus / 2.0)]);
        s.section(
            "post",
            &[("A", 0.01), ("Iy", 1e-5), ("Iz", 1e-5), ("J", 2e-5)],
        );
        s.node(500, [LENGTH, 0.5, -3.0]);
        s.support(500, &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz]);
        s.member(1, [500, 1 + PARTS + PARTS + 1], "post", "m");
        let state = json!({"id": "now", "load": "dead", "member_stiffness": stiffness});
        let results = solve(&mut s, design(false, json!({"states": [state]})));
        found(&results, "now").deflection
    };
    let soft = table(2e9, json!([{"members": [1], "factor": 0.25}]));
    near(soft, table(5e8, json!([])), 1e-9);
    assert!(soft > 1.5 * table(2e9, json!([])));
}

#[test]
fn wrong_deflections_say_what_is_wrong() {
    let fault = |loads: f64, deflections: Value, change: &dyn Fn(&mut Value)| {
        let mut s = cantilever(false, UnitSystem::Si, &[("dead", loads), ("up", -1e3)]);
        let mut design = design(false, deflections);
        change(&mut design);
        s.concrete_design(design);
        s.static_linear().unwrap_err().to_string()
    };
    let now = json!({"id": "now", "load": "dead"});
    let same = &|_: &mut Value| ();
    for (load, deflections, change, expected) in [
        (
            1e3,
            json!({"states": []}),
            same as &dyn Fn(&mut Value),
            "at least one of `states`",
        ),
        (
            1e3,
            json!({"states": [{"id": "now", "load": "live"}]}),
            same,
            "is called live",
        ),
        (
            1e3,
            json!({"states": [{"id": "now", "load": "dead", "cracked_by": ["later"]}, {"id": "later", "load": "dead"}]}),
            same,
            "no state before it is called later",
        ),
        (
            1e3,
            json!({"states": [now], "chords": [{"id": "c", "nodes": [1, 11]}]}),
            same,
            "no node of the slab lies between",
        ),
        (
            1e3,
            json!({"states": [now]}),
            &|d: &mut Value| d["sections"][0]["service"] = json!({}),
            "`service.curvature`",
        ),
        (
            1e3,
            json!({"states": [now], "with_slabs": ["zone"]}),
            same,
            "no slab has that name",
        ),
        (
            1e3,
            json!({"states": [now], "with_slabs": ["zone"]}),
            &|d: &mut Value| {
                let mut other = d["slabs"][0].clone();
                other["id"] = json!("zone");
                other.as_object_mut().unwrap().remove("deflections");
                d["slabs"].as_array_mut().unwrap().push(other)
            },
            "shell 100 is in another",
        ),
        // The bars are at the other face.
        (
            14e3,
            json!({"states": [now]}),
            &|d: &mut Value| {
                d["slabs"][0]["strength"] = json!(["up"]);
                d["sections"][0]["bars"][0]["layout"]["points"] =
                    json!([[-0.125, -0.099], [0.125, -0.099]])
            },
            "shell 100, bars along",
        ),
    ] {
        let found = fault(load, deflections, change);
        assert!(found.contains(expected), "{found}");
    }
}
