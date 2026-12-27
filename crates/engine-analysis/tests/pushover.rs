//! Pushover of fiber bars against closed forms derived in `provenance/ENG-ANL-010.md`.
use engine_analysis::{
    newton::{NewtonElement, NewtonSystem},
    pushover::{Pushover, PushoverOptions, PushoverResults},
};
use engine_assembly::{DofMap, LinearSystem};
use engine_contracts::{CaseRef, ElementCtx, ElementParams, UniaxialLaw};
use engine_core::math;
use engine_core::{Dim, Dof, NodeId};
use engine_elements_frame::FiberFrame2D;
use engine_laws::{
    section::{Fiber, FiberSection},
    uniaxial::{Elastic, ParabolicConcrete, ParabolicConcreteParams, SteelBilinearKinematic},
};
use engine_linalg::ReferenceBackend;
use engine_model::{DofValue, LoadCase, Model, NodalLoad, Node, Support};
use std::sync::Arc;

/// Length over which the concrete of these tests crushes, m.
const CRUSHING: f64 = 0.4;

/// Vertical cantilever of `count` equal bars, with P down and a unit H at the top.
fn cantilever(
    section: &FiberSection,
    height: f64,
    count: u32,
    p: f64,
    second_order: bool,
    targets: &[f64],
    step: f64,
) -> PushoverResults {
    let mut model = Model::new();
    for i in 0..=count {
        let y = height * f64::from(i) / f64::from(count);
        model
            .nodes
            .push(Node::new(NodeId(i), Dim::D2, [0.0, y, 0.0]));
    }
    model.supports.push(Support {
        id: "base".into(),
        node: NodeId(0),
        restrained: vec![Dof::Ux, Dof::Uy, Dof::Rz],
    });
    for (name, dof, value) in [("P", Dof::Uy, -p), ("H", Dof::Ux, 1.0)] {
        model.cases.push(LoadCase {
            name: name.into(),
            loads: vec![NodalLoad {
                node: NodeId(count),
                values: vec![DofValue { dof, value }],
            }],
        });
    }
    let map = DofMap::new(&model.nodes).unwrap();
    let elements = (0..count)
        .map(|i| {
            let ends = [NodeId(i), NodeId(i + 1)];
            let coords = ends.map(|n| map.coordinates(n).unwrap());
            let dofs = [Dof::Ux, Dof::Uy, Dof::Rz];
            let location = ends
                .iter()
                .flat_map(|n| dofs.map(|d| map.global_index(*n, d).unwrap()));
            NewtonElement::new(
                Box::new(
                    FiberFrame2D::new(
                        section.clone(),
                        second_order,
                        height / f64::from(count),
                        CRUSHING,
                    )
                    .unwrap(),
                ),
                location.collect(),
                &ElementCtx {
                    dim: Dim::D2,
                    coords: &coords,
                    params: &ElementParams::default(),
                },
            )
            .unwrap()
        })
        .collect();
    let linear = LinearSystem::from_model(ReferenceBackend, &model, &[], &[]).unwrap();
    let mut system = NewtonSystem::new(linear, elements).unwrap();
    let options = PushoverOptions {
        gravity: vec![(CaseRef("P".into()), 1.0)],
        lateral: vec![(CaseRef("H".into()), 1.0)],
        forces: vec![],
        states: vec![],
        control: vec![(map.global_index(NodeId(count), Dof::Ux).unwrap(), 1.0)],
        targets: targets.to_vec(),
        step,
        tolerance: 1e-9,
        max_iterations: 30,
    };
    Pushover::run_with_check(&mut system, &options, &mut || Ok(())).unwrap()
}

/// Rectangle of width `b` and depth `h` in `n` strips of one law.
fn rectangle(law: Arc<dyn UniaxialLaw>, b: f64, h: f64, n: u32) -> FiberSection {
    let strip = h / f64::from(n);
    let fibers = (0..n)
        .map(|i| Fiber {
            area: b * strip,
            y: (f64::from(i) + 0.5) * strip - h / 2.0,
            law: 0,
        })
        .collect();
    FiberSection::new(vec![law], fibers).unwrap()
}

#[test]
fn elastic_column_matches_the_beam_column_equation() {
    let (e, p, l, sway) = (200e9, 2e5, 3.0, 0.03);
    let section = rectangle(Arc::new(Elastic::new(e).unwrap()), 0.1, 0.1, 40);
    // Σ y² A of the strips: the solid inertia times 1 − 1/n².
    let inertia = 0.1 * 1e-3 / 12.0 * (1.0 - 1.0 / 1600.0);
    let first_order = cantilever(&section, l, 1, p, false, &[sway], sway);
    let expected = 3.0 * e * inertia / (l * l * l) * sway;
    let got = first_order.last.load_factor;
    assert!((got / expected - 1.0).abs() < 1e-9, "{got} {expected}");
    // EI v″ = H (L − x) + P (Δ − v), so Δ = H (tan kL − kL) / (P k) with k² = P/EI.
    // The bar computes its own deflection, so one is enough.
    let k = math::sqrt(p / (e * inertia));
    let expected = sway * p * k / (math::tan(k * l) - k * l);
    let second_order = cantilever(&section, l, 1, p, true, &[sway], sway);
    let got = second_order.last.load_factor;
    assert!((got / expected - 1.0).abs() < 1e-5, "{got} {expected}");
    assert!(second_order.stopped.is_none());
}

#[test]
fn plastic_hinge_loses_lateral_resistance_as_the_axial_load_moves() {
    let (fy, p, l, side) = (250e6, 2e5, 3.0, 0.1);
    let steel = SteelBilinearKinematic::new(200e9, fy, 0.0).unwrap();
    let section = rectangle(Arc::new(steel), side, side, 40);
    let r = cantilever(&section, l, 1, p, true, &[0.3], 0.005);
    assert!(r.stopped.is_none());
    assert_eq!((r.steps.len(), r.steps[60].displacement), (61, 0.3));
    // Fully plastic base: H L + P Δ = fy b h²/4 − P²/(4 b fy).
    let plastic = fy * side * side * side / 4.0 - p * p / (4.0 * side * fy);
    let base = r.last.load_factor * l + p * 0.3;
    assert!((base / plastic - 1.0).abs() < 0.01, "{base} {plastic}");
    // The peak is far above, and load control could not have gone past it.
    assert!(r.peak.load_factor > 10.0 * r.last.load_factor);
}

#[test]
fn cycle_leaves_a_residual_force_and_a_rocking_column_turns_over() {
    let steel = SteelBilinearKinematic::new(200e9, 250e6, 0.02).unwrap();
    let section = rectangle(Arc::new(steel), 0.1, 0.1, 20);
    let targets = [0.15, 0.0, -0.15, 0.15];
    let r = cantilever(&section, 3.0, 4, 0.0, false, &targets, 0.01);
    let at = |i: usize| (r.steps[i].displacement, r.steps[i].load_factor);
    let turns = (r.steps.len(), at(15).0, at(30).0, at(45).0);
    assert_eq!(turns, (76, 0.15, 0.0, -0.15));
    // Everything yielded on the way out comes back elastic, with the first stiffness.
    let expected = at(15).1 - 15.0 * at(1).1;
    assert!(expected < -6e3 && (at(30).1 / expected - 1.0).abs() < 1e-9);
    // Kinematic hardening closes the loop.
    assert!((at(75).1 / at(15).1 - 1.0).abs() < 0.01);

    // Bare concrete resists a moment only while the axial force stays inside the section.
    let concrete = ParabolicConcrete::new(ParabolicConcreteParams {
        fc: 28e6,
        ec0: 0.002,
        fcu: 0.0,
        ecu: 0.006,
    })
    .unwrap();
    let section = rectangle(Arc::new(concrete), 0.4, 0.4, 40);
    let r = cantilever(&section, 3.0, 4, 1e5, true, &[0.5], 0.01);
    let last = r.steps[r.steps.len() - 1];
    // Past Δ = h/2 the lateral force holds the column back: H L + P Δ is still below P h/2.
    let base = last.load_factor * 3.0 + 1e5 * last.displacement;
    assert!(r.stopped.is_none() && last.load_factor < 0.0);
    assert!(base > 0.8 * 1e5 * 0.2 && base < 1e5 * 0.2, "{base}");
    let most = r.steps.iter().fold(0.0, |m: f64, s| m.max(s.load_factor)) * 3.0;
    assert!(most > 0.8 * 1e5 * 0.2 && most < 1.05 * 1e5 * 0.2, "{most}");
}

#[test]
fn concrete_column_does_not_depend_on_the_mesh() {
    let laws: Vec<Arc<dyn UniaxialLaw>> = vec![
        Arc::new(
            ParabolicConcrete::new(ParabolicConcreteParams {
                fc: 28e6,
                ec0: 0.002,
                fcu: 5.6e6,
                ecu: 0.008,
            })
            .unwrap(),
        ),
        Arc::new(SteelBilinearKinematic::new(200e9, 420e6, 0.01).unwrap()),
    ];
    let mut fibers: Vec<_> = (0..20)
        .map(|i| Fiber {
            area: 0.4 * 0.02,
            y: (f64::from(i) + 0.5) * 0.02 - 0.2,
            law: 0,
        })
        .collect();
    fibers.extend([-0.15, 0.15].map(|y| Fiber {
        area: 1.2e-3,
        y,
        law: 1,
    }));
    let section = FiberSection::new(laws, fibers).unwrap();
    // The strength does not depend on the mesh, nor does the curve end early.
    let curve = |count| cantilever(&section, 3.0, count, 4e5, true, &[0.12], 0.004);
    let curves = [1, 2, 5, 12].map(curve);
    let strength = curves[1].peak.load_factor;
    for (r, count) in curves.iter().zip([1, 2, 5, 12]) {
        assert!(r.stopped.is_none(), "{count}: {:?}", r.stopped);
        for (value, reference) in [
            (r.peak.load_factor, strength),
            (r.last.load_factor, curves[1].last.load_factor),
        ] {
            assert!(
                (value / reference - 1.0).abs() < 0.03,
                "{count}: {value} {reference}"
            );
        }
    }
    let r = cantilever(&section, 3.0, 1, 4e5, true, &[0.06, -0.06, 0.06], 0.004);
    let most = r.steps.iter().map(|s| s.iterations).max();
    assert!(r.stopped.is_none() && most < Some(30), "{most:?}");
}
