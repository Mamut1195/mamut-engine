//! `concrete.parabolic` and `fiber_section`, against `provenance/ENG-SEC-003.md`.
use engine_contracts::{SectionLaw, UniaxialLaw};
use engine_laws::{
    section::{Fiber, FiberSection},
    uniaxial::{ParabolicConcrete, ParabolicConcreteParams, SteelBilinearKinematic},
};
use std::sync::Arc;

const PARAMS: ParabolicConcreteParams = ParabolicConcreteParams {
    fc: 30e6,
    ec0: 0.002,
    fcu: 6e6,
    ecu: 0.006,
};

fn close(a: f64, b: f64, scale: f64) {
    assert!((a - b).abs() <= 1e-12 * scale, "{a} {b}");
}

#[test]
fn concrete_follows_the_envelope_and_unloads_along_the_initial_modulus() {
    let law = ParabolicConcrete::new(PARAMS).unwrap();
    let virgin = law.initial_state();
    for (strain, stress, tangent) in [
        (0.0, 0.0, 30e9),
        (0.001, 0.0, 0.0),
        (-0.001, -22.5e6, 15e9),
        (-0.002, -30e6, 0.0),
        (-0.004, -18e6, -6e9),
        (-0.01, -6e6, 0.0),
    ] {
        let r = law.respond(strain, &virgin).unwrap();
        close(r.stress, stress, 30e6);
        close(r.tangent, tangent, 30e9);
    }
    // 18 MPa at −0.004 unload in 18e6/30e9 = 0.0006.
    let crushed = law.respond(-0.004, &virgin).unwrap().trial_state;
    for (strain, stress) in [
        (-0.004, -18e6),
        (-0.0037, -9e6),
        (-0.0033, 0.0),
        (0.002, 0.0),
    ] {
        let r = law.respond(strain, &crushed).unwrap();
        close(r.stress, stress, 30e6);
        assert_eq!(r.trial_state, crushed);
    }
    // Past the greatest compression it is the envelope again, not the elastic line.
    close(law.respond(-0.005, &crushed).unwrap().stress, -12e6, 30e6);
}

#[test]
fn concrete_rejects_signs_and_order_that_do_not_describe_it() {
    let with = |change: fn(&mut ParabolicConcreteParams)| {
        let mut params = PARAMS;
        change(&mut params);
        ParabolicConcrete::new(params).err().map(|e| e.code)
    };
    assert_eq!(with(|_| ()), None);
    assert_eq!(with(|p| p.fc = -30e6), Some("ENG-E-0010"));
    assert_eq!(with(|p| p.fcu = 31e6), Some("ENG-E-0010"));
    assert_eq!(with(|p| p.ecu = 0.002), Some("ENG-E-0010"));
    assert_eq!(with(|p| p.ec0 = f64::NAN), Some("ENG-E-0008"));
}

#[test]
fn section_integrates_the_parabola_with_the_moment_on_the_right_side() {
    let (b, h, n) = (0.3, 0.5, 400_u32);
    let strip = h / f64::from(n);
    let mut fibers: Vec<_> = (0..n)
        .map(|i| Fiber {
            area: b * strip,
            y: (f64::from(i) + 0.5) * strip - h / 2.0,
            law: 0,
        })
        .collect();
    fibers.push(Fiber {
        area: 1e-3,
        y: -0.2,
        law: 1,
    });
    let laws: Vec<Arc<dyn UniaxialLaw>> = vec![
        Arc::new(ParabolicConcrete::new(PARAMS).unwrap()),
        Arc::new(SteelBilinearKinematic::new(200e9, 420e6, 0.0).unwrap()),
    ];
    let section = FiberSection::new(laws, fibers).unwrap();
    // Zero strain at the bottom and ec0 at the top: ε = −ec0 (y + h/2)/h.
    let e = [-PARAMS.ec0 / 2.0, PARAMS.ec0 / h];
    let r = section.respond(&e, &section.initial_state()).unwrap();
    // The bar is at a tenth of the depth, elastic: σ = −E ec0/10.
    let bar = 200e9 * PARAMS.ec0 / 10.0 * 1e-3;
    let axial = -(2.0 / 3.0 * PARAMS.fc * b * h + bar);
    let moment = PARAMS.fc * b * h * h / 12.0 - bar * 0.2;
    assert!((r.resultants[0] / axial - 1.0).abs() < 1e-5);
    assert!((r.resultants[1] / moment - 1.0).abs() < 1e-5);
    let ranges = section.strain_range(e[0], e[1]);
    close(ranges[1][0], -PARAMS.ec0 / 10.0, 1.0);
    close(ranges[0][0], -PARAMS.ec0 * (1.0 - 0.5 / 400.0), 1.0);
}
