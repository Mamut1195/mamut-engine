//! Warping, shear center, and height of the loads of members in space, through `Structure`. The
//! mechanics are compared in `engine-elements-frame3d`; see `provenance/ENG-ANL-019.md`.
use engine_api::*;
use engine_design::member::Piece;
use engine_design::steel::{Diagrams, Elasticity, Flange, Profile, Support, ThinBar};
use serde_json::{json, Value};

const E: f64 = 210e9;
const G: f64 = 81e9;
/// Local z of a member along X whose local y goes up.
const UPRIGHT: [f64; 3] = [0.0, -1.0, 0.0];
const HEIGHT: f64 = 0.35;

/// I with a wide upper flange and a narrow lower one.
fn uneven() -> Value {
    json!({"kind": "i_section", "height": HEIGHT, "flange_width": 0.2, "flange_thickness": 0.012,
        "bottom_width": 0.1, "web_thickness": 0.008})
}

fn walls() -> Profile {
    let flange = |width| Flange {
        width,
        thickness: 0.012,
    };
    Profile::i_section(HEIGHT, flange(0.2), flange(0.1), 0.008, 0.0).unwrap()
}

/// Beam of 6 m between forks.
fn beam(load_point: Option<[f64; 2]>, section: impl FnOnce(&mut Structure)) -> Structure {
    let mut s = Structure::space();
    s.material("steel", &[("E", E), ("G", G)]);
    section(&mut s);
    s.node(1, [0.0; 3]).node(2, [6.0, 0.0, 0.0]);
    let member = s.member(1, [1, 2], "beam", "steel").orientation(UPRIGHT);
    if let Some(point) = load_point {
        member.load_point(point);
    }
    s.support(1, &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx]);
    s.support(2, &[Dof::Uy, Dof::Uz, Dof::Rx]);
    s.allow_experimental();
    s
}

fn staged(factor: f64, parts: Option<usize>) -> StagedOptions {
    StagedOptions {
        stages: vec![ConstructionStage {
            id: "end".into(),
            add: vec![1],
            loads: vec![StageLoad {
                case: "p".into(),
                factor,
                only_new: false,
            }],
            ..Default::default()
        }],
        member_parts: parts,
        second_order: true,
        ..Default::default()
    }
}

#[test]
fn a_beam_turns_over_at_the_load_of_the_bar_with_warping() {
    let p = *walls().properties();
    let (length, centroid) = (6.0, p.gross.centroid);
    let exact = |mz: Vec<Piece>, height: f64| {
        let bar = ThinBar {
            material: Elasticity { e: E, g: G },
            properties: p,
            length,
            supports: vec![Support::fork(0.0), Support::fork(length)],
        };
        let load_point = Some([centroid[0] + height, centroid[1]]);
        let loads = Diagrams {
            mz,
            load_point,
            ..Default::default()
        };
        bar.buckling(&loads).unwrap().unwrap().factor
    };
    let piece = |from, to, values| Piece { from, to, values };
    for down in [1.0, -1.0] {
        let m = 1e3 * down;
        let halves = |m: f64| {
            vec![
                piece(0.0, 3.0, [0.0, m / 2.0, m]),
                piece(3.0, 6.0, [m, m / 2.0, 0.0]),
            ]
        };
        let mut cases = vec![(vec![piece(0.0, 6.0, [m; 3])], None)];
        for height in [-0.5 * HEIGHT, 0.0, 0.5 * HEIGHT] {
            cases.push((halves(m), Some(height)));
        }
        for (diagram, height) in cases {
            let real = exact(diagram, height.unwrap_or(0.0));
            let mut s = beam(height.map(|y| [y, 0.0]), |s| {
                s.profile_section("beam", uneven(), &[]);
            });
            if height.is_some() {
                s.point_load("p", 1, 0.5, [0.0, 0.0, -4.0 * m / length, 0.0, 0.0, 0.0]);
            } else {
                s.node_load("p", 1, [0.0, 0.0, 0.0, 0.0, m, 0.0]);
                s.node_load("p", 2, [0.0, 0.0, 0.0, 0.0, -m, 0.0]);
            }
            let holds = |share: f64| s.staged_construction(&staged(share * real, Some(4)));
            assert!(holds(0.97).is_ok(), "{down} {height:?}");
            let fault = holds(1.03).unwrap_err().to_string();
            assert!(fault.contains("ENG-E-0006"), "{down} {height:?}: {fault}");
        }
    }
}

/// A column between forks that cannot bend turns as sin(πx/L), and its rate as (π/L) cos(πx/L).
#[test]
fn a_column_that_twists_gives_how_fast_it_turns_along_it() {
    let (length, rate) = (4.0, std::f64::consts::PI / 4.0);
    let (area, iy, iz, j, warping) = (53.8e-4, 6.04e-6, 83.6e-6, 2.01e-7, 1.26e-7);
    let exact = (G * j + rate * rate * E * warping) * area / (1e3 * (iy + iz));
    // Inclined, and the same one drawn from the other end.
    let axis = [2.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0];
    let mode = |units: UnitSystem, parts: usize, turned: bool, warps: bool| {
        let long = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
        let mut s = Structure::space().with_units(units);
        s.allow_experimental();
        let stress = 1.0 / (long * long);
        s.material("steel", &[("E", E / stress), ("G", G / stress)]);
        // So stiff that it does not bend first.
        let inertia = long * long * long * long;
        let mut all = vec![("A", area / (long * long)), ("J", j / inertia)];
        all.extend([("Iy", 1e3 * iy / inertia), ("Iz", 1e3 * iz / inertia)]);
        if warps {
            all.push(("Iw", warping / (inertia * long * long)));
        }
        s.section("s", &all);
        s.node(1, [0.0; 3]).node(2, axis.map(|v| v * length / long));
        let nodes = if turned { [2, 1] } else { [1, 2] };
        s.member(1, nodes, "s", "steel")
            .orientation([0.0, 1.0, 0.0]);
        s.fixed(1);
        // The head only comes down along the column.
        s.support(2, &[Dof::Rx, Dof::Ry, Dof::Rz]);
        s.node_load("N", 2, [-axis[0], -axis[1], -axis[2], 0.0, 0.0, 0.0]);
        let options = json!({"mode_count": 1, "member_parts": parts,
            "reference": {"case": "N", "factor": 1.0}});
        let found = s.run(json!({"method": "buckling.linear", "options": options}));
        let mode = found.unwrap().buckling_modes()[0].clone();
        (mode.factor, mode.members[0].clone(), long)
    };
    let per_radian = |member: &MemberShape, long: f64| {
        let points = &member.points;
        let turn = |p: &ShapePoint| {
            (0..3)
                .map(|k| p.displacements[3 + k] * axis[k])
                .sum::<f64>()
        };
        let middle = turn(&points[points.len() / 2 - usize::from(points.len() % 2 == 0)]);
        let ends = member.end_twist_rates.unwrap();
        let mut all = vec![(0.0, ends[0])];
        all.extend(points.iter().map(|p| (p.position, p.twist_rate.unwrap())));
        all.push((1.0, ends[1]));
        all.iter()
            .map(|(x, v)| (*x, v / middle / long))
            .collect::<Vec<_>>()
    };
    for (parts, error) in [(4, 6e-3), (8, 2e-3)] {
        for turned in [false, true] {
            let (factor, member, long) = mode(UnitSystem::Si, parts, turned, true);
            assert!((factor / exact - 1.0).abs() < error, "{factor} {exact}");
            let sign = if turned { -1.0 } else { 1.0 };
            for (x, found) in per_radian(&member, long) {
                // From the other end, the axis turns around too.
                let hand = sign * rate * engine_core::math::cos(std::f64::consts::PI * x);
                assert!((found - hand).abs() < error * rate, "{x}: {found} {hand}");
            }
        }
    }
    let (factor, member, long) = mode(UnitSystem::Si, 4, false, true);
    let (same, other, small) = mode(UnitSystem::NewtonMillimeter, 4, false, true);
    assert!((same / factor - 1.0).abs() < 1e-9);
    let both = per_radian(&member, long)
        .into_iter()
        .zip(per_radian(&other, small));
    for ((_, a), (_, b)) in both {
        assert!((a - b).abs() < 1e-9 * rate, "{a} {b}");
    }
    let (_, plain, _) = mode(UnitSystem::Si, 4, false, false);
    assert!(plain.end_twist_rates.is_none() && plain.points[0].twist_rate.is_none());
}

#[test]
fn a_profile_gives_the_values_that_a_table_can_replace() {
    let p = *walls().properties();
    let [ys, zs] = [0, 1].map(|k| p.shear_center[k] - p.gross.centroid[k]);
    let own = [
        ("A", p.gross.area),
        ("J", 1.1 * p.torsion),
        ("Iy", p.gross.iy),
        ("Iz", p.gross.iz),
        ("Iw", p.warping),
        ("ys", ys),
        ("zs", zs),
        ("beta_y", p.monosymmetry[0]),
        ("beta_z", p.monosymmetry[1]),
    ];
    let load = |s: &mut Structure| {
        s.uniform_load("p", 1, [0.0, 2e3, -5e3]);
    };
    let run = |mut s: Structure| {
        load(&mut s);
        let results = s.staged_construction(&staged(1.0, Some(4))).unwrap();
        results.case("end").unwrap().member(1).unwrap().clone()
    };
    let point = Some([0.1, -0.05]);
    let by_hand = run(beam(point, |s| {
        s.section("beam", &own);
    }));
    let by_shape = run(beam(point, |s| {
        s.profile_section("beam", uneven(), &own[1..2]);
    }));
    assert_eq!(by_hand, by_shape);

    // The same profile in N and mm.
    let mut s = Structure::space().with_units(UnitSystem::NewtonMillimeter);
    s.profile_section(
        "beam",
        json!({"kind": "i_section", "height": 350, "flange_width": 200, "flange_thickness": 12,
            "bottom_width": 100, "web_thickness": 8}),
        &[("Iw", 1e12)],
    );
    let section = &s.document(json!({"method": "linearStatic"}))["model"]["sections"][0];
    assert_eq!(section["profile"], uneven());
    assert_eq!(
        section["properties"],
        json!([{"name": "Iw", "value": 1e-6}])
    );
}

#[test]
fn few_parts_warn_when_the_section_has_one_axis_of_symmetry() {
    let warns = |shape: Value, parts: Option<usize>| {
        let mut s = beam(None, |s| {
            s.profile_section("beam", shape, &[]);
        });
        s.node_load("p", 1, [0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        let results = s.staged_construction(&staged(1.0, parts)).unwrap();
        let few = |w: &String| w.contains("API-W-LATERAL-PARTS");
        let found = results.warnings().find(few);
        found.unwrap_or_default()
    };
    let even = json!({"kind": "i_section", "height": 0.3, "flange_width": 0.15,
        "flange_thickness": 0.0107, "web_thickness": 0.0071});
    assert!(warns(uneven(), None).contains("13 %"));
    assert!(warns(uneven(), Some(4)).contains("2 %"));
    assert_eq!(warns(uneven(), Some(8)), "");
    assert_eq!(warns(even.clone(), None), "");
    assert!(warns(even, Some(1)).contains("one part"));
}

#[test]
fn what_cannot_use_the_data_names_the_member() {
    let fails = |s: &Structure, text: &str| {
        let fault = s.static_linear().unwrap_err().to_string();
        assert!(fault.contains(text), "{fault}");
    };
    // An angle has its principal axes turned from its legs.
    let angle = json!({"kind": "angle", "height": 0.2, "width": 0.1, "thickness": 0.012});
    let mut s = beam(None, |s| {
        s.profile_section("beam", angle, &[]);
    });
    s.uniform_load("p", 1, [0.0, 0.0, -1e3]);
    fails(&s, "Section beam: the principal axes of this profile");
    let mut s = beam(Some([0.1, 0.0]), |s| {
        s.profile_section("beam", uneven(), &[]);
    });
    s.uniform_load("p", 1, [0.0, 0.0, -1e3]);
    assert!(s.static_linear().is_ok());
    let fault = s.static_second_order("p", &[1.0], 1e3).unwrap_err();
    let fault = fault.to_string();
    assert!(
        fault.contains("Member 1: `load_point` cannot go with"),
        "{fault}"
    );
    s.node(3, [0.0, 3.0, 0.0]);
    s.fixed(3);
    s.truss(2, [3, 1], "beam", "steel");
    fails(&s, "Member 2: the `profile` of its section");
}
