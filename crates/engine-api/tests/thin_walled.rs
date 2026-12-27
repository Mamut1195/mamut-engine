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
