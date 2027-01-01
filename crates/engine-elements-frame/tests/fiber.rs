//! `frame2d.fiber`: consistency of the tangent, elastic limit, and equilibrium.
use engine_contracts::conformance::check_element;
use engine_contracts::{Element, ElementCtx, ElementParams, MemberLoad, UniaxialLaw};
use engine_core::Dim;
use engine_elements_frame::{EulerFrame2D, FiberFrame2D, MomentReleases, RigidOffsets};
use engine_laws::section::{Fiber, FiberSection};
use engine_laws::uniaxial::{
    Elastic, ParabolicConcrete, ParabolicConcreteParams, SteelBilinearKinematic,
};
use std::sync::Arc;

const COORDS: [[f64; 3]; 2] = [[0.0; 3], [2.4, 3.2, 0.0]];

fn strips(b: f64, h: f64, n: u32) -> Vec<Fiber> {
    let strip = h / f64::from(n);
    let y = |i: u32| (f64::from(i) + 0.5) * strip - h / 2.0;
    let fiber = |i| Fiber {
        area: b * strip,
        y: y(i),
        law: 0,
    };
    (0..n).map(fiber).collect()
}

fn reinforced() -> FiberSection {
    let concrete = ParabolicConcrete::new(ParabolicConcreteParams {
        fc: 28e6,
        ec0: 0.002,
        fcu: 5.6e6,
        ecu: 0.008,
    })
    .unwrap();
    let mut fibers = strips(0.4, 0.4, 20);
    // Unequal steel: nothing cancels by symmetry.
    for (area, y) in [(2e-3, -0.15), (1e-3, 0.15)] {
        fibers.push(Fiber { area, y, law: 1 });
    }
    let steel = SteelBilinearKinematic::new(200e9, 420e6, 0.01).unwrap();
    let laws: Vec<Arc<dyn UniaxialLaw>> = vec![Arc::new(concrete), Arc::new(steel)];
    FiberSection::new(laws, fibers).unwrap()
}

fn context(params: &ElementParams) -> ElementCtx<'_> {
    ElementCtx {
        dim: Dim::D2,
        coords: &COORDS,
        params,
    }
}

#[test]
fn cracked_and_yielded_bar_has_a_consistent_tangent() {
    let params = ElementParams::default();
    let ctx = context(&params);
    for second_order in [false, true] {
        let bar = FiberFrame2D::new(reinforced(), second_order, 4.0, 0.4).unwrap();
        // Crushed at one end and cracked at the other.
        let displacements = vec![0.001, -0.002, 0.004, 0.021, -0.0205, 0.0023];
        if !second_order {
            let sample = displacements.clone();
            let issues = check_element(&bar, &ctx, &[sample], 1e-7);
            let messages: Vec<_> = issues.iter().map(|i| &i.message).collect();
            assert!(messages.is_empty(), "{messages:?}");
        }
        // The whole damage at once, from rest.
        let history = bar.initial_state();
        let response = bar.respond(&ctx, &displacements, &history).unwrap();
        let sections = bar
            .section_states(&ctx, &displacements, &history, &[])
            .unwrap();
        // The concrete crushes, the steel yields, and every section carries the same force.
        let [concrete, steel] = [sections[6].strains[0], sections[6].strains[1]];
        assert!(concrete[0] < -0.008 && steel[0] < -0.0021, "{sections:?}");
        assert!(sections[0].strains[0][1] > 0.0, "{sections:?}");
        let axial = sections[0].axial_force;
        for section in &sections {
            assert!((section.axial_force - axial).abs() < 1e-3, "{sections:?}");
        }
        let force = |j: usize, change: f64| {
            let mut u = displacements.clone();
            u[j] += change;
            let response = bar.respond(&ctx, &u, &history).unwrap();
            response.internal_force
        };
        for j in 0..6 {
            let (more, less) = (force(j, 1e-8), force(j, -1e-8));
            for i in 0..6 {
                let k = response.tangent.get(i, j).unwrap();
                let slope = (more[i] - less[i]) / 2e-8;
                assert!(
                    (k - slope).abs() < 1e4,
                    "{second_order} {i} {j} {k} {slope}"
                );
            }
        }
    }
}

#[test]
fn elastic_fibers_reproduce_the_euler_bar_with_span_loads_and_arms() {
    let (b, h, n) = (0.3, 0.6, 50);
    let e = 30e9;
    let inertia = b * h * h * h / 12.0 * (1.0 - 1.0 / f64::from(n * n));
    let euler = EulerFrame2D::new(e, b * h, inertia, 0.0, MomentReleases::default()).unwrap();
    let law: Arc<dyn UniaxialLaw> = Arc::new(Elastic::new(e).unwrap());
    let section = FiberSection::new(vec![law], strips(b, h, n)).unwrap();
    let arms = [[0.1, 0.2, 0.0], [-0.2, 0.0, 0.0]];
    let length = engine_core::math::hypot(2.4 - 0.3, 3.2 - 0.2);
    let fiber = FiberFrame2D::new(section, false, length, h).unwrap();
    let fiber = RigidOffsets::new(Box::new(fiber), arms).unwrap();
    let euler = RigidOffsets::new(Box::new(euler), arms).unwrap();
    let params = ElementParams::default();
    let ctx = context(&params);
    let u = [0.001, -0.002, 0.003, 0.002, 0.0015, -0.004];
    let loads = [
        MemberLoad::Uniform {
            force_per_length: [1e3, -2e4, 0.0],
            moment_per_length: [0.0, 0.0, 500.0],
        },
        MemberLoad::Trapezoidal {
            start: 0.2,
            end: 0.7,
            force_per_length_start: [0.0, -5e3, 0.0],
            force_per_length_end: [2e3, -9e3, 0.0],
        },
        MemberLoad::Point {
            position: 0.4,
            force: [3e3, -1e4, 0.0],
            moment: [0.0, 0.0, 2e3],
        },
        MemberLoad::InitialStrain {
            axial: 1e-4,
            curvature: [0.0, -7e-4],
        },
    ];
    for load in &loads {
        let expected = euler.load_vector(&ctx, load).unwrap();
        for (a, b) in fiber.load_vector(&ctx, load).unwrap().iter().zip(expected) {
            assert!((a - b).abs() < 1e-7, "{a} {b}");
        }
    }
    let at = [0.0, 0.3, 0.55, 1.0];
    let state = fiber.initial_state();
    let a = fiber.recover(&ctx, &u, &state, &loads, &at).unwrap();
    let b = euler.recover(&ctx, &u, &[], &loads, &at).unwrap();
    for (a, b) in a.stations.iter().zip(&b.stations) {
        for (a, b) in a.forces_local.iter().zip(b.forces_local) {
            assert!((a - b).abs() < 1e-4, "{a} {b}");
        }
    }
}

#[test]
fn second_order_diagram_closes_with_the_axial_force_on_the_deflection() {
    let params = ElementParams::default();
    let ctx = context(&params);
    let bar = FiberFrame2D::new(reinforced(), true, 4.0, 0.4).unwrap();
    let u = [0.0, 0.0, 0.001, 0.02, -0.018, 0.012];
    let out = bar
        .recover(&ctx, &u, &bar.initial_state(), &[], &[0.0, 1.0])
        .unwrap();
    let ends = &out.end_forces_local;
    let moments = [0, 1].map(|i| out.stations[i].forces_local[5]);
    assert!(ends[0].abs() > 1e4 && ends[5].abs() > 1e3, "{ends:?}");
    assert!((moments[0] + ends[2]).abs() < 1e-6 * ends[5].abs());
    assert!(
        (moments[1] - ends[5]).abs() < 1e-6 * ends[5].abs(),
        "{moments:?} {ends:?}"
    );
}

#[test]
fn loaded_bar_feels_its_span_loads_and_their_rate() {
    let params = ElementParams::default();
    let ctx = context(&params);
    let bar = FiberFrame2D::new(reinforced(), true, 4.0, 0.4).unwrap();
    let (u, state) = ([0.0, 0.0, 0.001, 0.001, -0.001, 0.0], bar.initial_state());
    let loads = |factor: f64| {
        [
            MemberLoad::Uniform {
                force_per_length: [2e3, -3e4, 0.0],
                moment_per_length: [0.0, 0.0, 500.0],
            },
            MemberLoad::Point {
                position: 0.4,
                force: [3e3, -1e4, 0.0],
                moment: [0.0, 0.0, 2e3],
            },
            MemberLoad::InitialStrain {
                axial: 2e-5,
                curvature: [0.0, 3e-4],
            },
        ]
        .map(|load| load.scaled(factor).unwrap())
    };
    let respond = |u: &[f64], factor: f64| {
        bar.respond_loaded(&ctx, u, &state, &loads(factor), &loads(1.0))
            .unwrap()
    };
    let (response, rate) = respond(&u, 1.0);
    let force = |u: &[f64], factor: f64| respond(u, factor).0.internal_force;
    let (more, less) = (force(&u, 1.0 + 1e-6), force(&u, 1.0 - 1e-6));
    let largest = rate.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    assert!(
        largest > 1e3,
        "the cracked bar must notice the load: {rate:?}"
    );
    for i in 0..6 {
        let slope = (more[i] - less[i]) / 2e-6;
        assert!(
            (rate[i] - slope).abs() < 1e-3 * largest,
            "{i} {rate:?} {slope}"
        );
        for j in 0..6 {
            let (mut a, mut b) = (u, u);
            a[j] += 1e-8;
            b[j] -= 1e-8;
            let slope = (force(&a, 1.0)[i] - force(&b, 1.0)[i]) / 2e-8;
            let k = response.tangent.get(i, j).unwrap();
            assert!((k - slope).abs() < 1e4, "{i} {j} {k} {slope}");
        }
    }
    // What the fibers resist is what equilibrium asks for, at every section.
    let sections = bar.section_states(&ctx, &u, &state, &loads(1.0)).unwrap();
    let at: Vec<_> = sections.iter().map(|s| s.position).collect();
    let out = bar.recover(&ctx, &u, &state, &loads(1.0), &at).unwrap();
    for (section, station) in sections.iter().zip(&out.stations) {
        let (n, m) = (station.forces_local[0], station.forces_local[5]);
        assert!((section.axial_force - n).abs() < 1e-3, "{section:?} {n}");
        assert!((section.moment - m).abs() < 1e-3, "{section:?} {m}");
    }
}
