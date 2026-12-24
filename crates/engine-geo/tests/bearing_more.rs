//! Beyond the four methods (ENG-GEO-012): general Hansen, two layers, seismic factors, and
//! local shear. Values marked "source" are printed in the documents listed in
//! provenance/ENG-GEO-012.md; the rest are computed here, independently of the module.
use engine_core::math;
use engine_core::{EResult, EngineError};
use engine_geo::bearing::*;
use std::f64::consts::PI;

fn rad(degrees: f64) -> f64 {
    degrees * PI / 180.0
}

fn close(actual: f64, expected: f64, tol: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tol,
        "{what}: {actual} vs {expected} (tol {tol})"
    );
}

fn rel(actual: f64, expected: f64, tol: f64, what: &str) {
    close(actual, expected, tol * expected.abs(), what);
}

fn rejects<T: std::fmt::Debug>(r: EResult<T>, code: &str, words: &str) {
    let e: EngineError = r.expect_err("an error was expected");
    assert_eq!(e.code, code, "{}", e.message);
    assert!(e.message.contains(words), "{} / {words}", e.message);
}

const INVALID: &str = "ENG-E-0010";
const NOT_FINITE: &str = "ENG-E-0008";

/// Level rectangular footing with every term active.
fn base() -> Case {
    Case {
        footing: Footing {
            width: 1.7,
            length: 2.9,
            full_width: 1.9,
            depth: 1.3,
            base_tilt: 0.0,
            ground_slope: 0.0,
        },
        soil: Soil {
            cohesion: 12e3,
            friction_angle: rad(27.0),
            unit_weight: 17.5e3,
            overburden: 22e3,
            base_adhesion: 8e3,
        },
        load: Load {
            vertical: 900e3,
            along_width: 0.0,
            along_length: 0.0,
        },
    }
}

fn prandtl(phi: f64) -> (f64, f64) {
    let t = math::tan(PI / 4.0 + phi / 2.0);
    let nq = math::exp(PI * math::tan(phi)) * t * t;
    (nq, (nq - 1.0) / math::tan(phi))
}

// ---------------------------------------------------------------------------------------
// Hansen's general formula

const GENERAL: HansenGeneral = HansenGeneral { full_length: 3.2 };

fn pushed(mut case: Case, along_width: f64, along_length: f64) -> Case {
    case.load.along_width = along_width;
    case.load.along_length = along_length;
    case
}

#[test]
fn general_hansen_without_load_along_the_length_is_hansen() {
    let mut tilted = pushed(base(), 90e3, 0.0);
    tilted.footing.base_tilt = 0.08;
    tilted.footing.ground_slope = 0.12;
    let mut clay = pushed(base(), -20e3, 0.0);
    clay.soil.friction_angle = 0.0;
    for case in [
        base(),
        pushed(base(), 150e3, 0.0),
        pushed(base(), -150e3, 0.0),
        tilted,
        clay,
    ] {
        let g = GENERAL.governing(&case).unwrap();
        assert_eq!(g.capacity, Hansen.capacity(&case).unwrap());
        assert_eq!((g.strength_side, g.weight_side), (Side::Width, Side::Width));
        assert_eq!(GENERAL.capacity(&case).unwrap(), g.capacity);
    }
    assert_eq!(GENERAL.name(), "HansenGeneral");
}

#[test]
fn general_hansen_square_does_not_care_about_the_axis() {
    // Turning the axes of a square cannot change the result, with and without friction.
    let method = HansenGeneral { full_length: 1.9 };
    for phi in [0.0, rad(8.0), rad(27.0), rad(41.0)] {
        let mut square = base();
        square.footing.length = square.footing.width;
        square.soil.friction_angle = phi;
        for t in [5e3, 15e3, 21e3] {
            let b = Hansen.capacity(&pushed(square, t, 0.0)).unwrap();
            for sign in [1.0, -1.0] {
                let l = method.capacity(&pushed(square, 0.0, sign * t)).unwrap();
                rel(l.ultimate, b.ultimate, 1e-13, "square");
                rel(l.cohesion_term, b.cohesion_term, 1e-13, "square c");
            }
            let one = method.capacity(&pushed(square, t, 0.4 * t)).unwrap();
            let two = method.capacity(&pushed(square, 0.4 * t, t)).unwrap();
            rel(one.ultimate, two.ultimate, 1e-13, "square, both sides");
        }
    }
}

/// `(ζ_q, ζ_c·N_c, i_γ)` of set L by hand.
fn length_set(case: &Case, full_length: f64) -> (f64, f64, f64) {
    let (f, s) = (case.footing, case.soil);
    let tan = math::tan(s.friction_angle);
    let (nq, nc) = prandtl(s.friction_angle);
    let chi = case.load.along_length.abs()
        / (case.load.vertical + f.width * f.length * s.base_adhesion / tan);
    let i = math::powi(1.0 - 0.5 * chi, 5);
    let rho = (f.width / f.length).max(i * f.length / f.width);
    let k = f.depth / full_length;
    let sin = math::sin(s.friction_angle);
    (
        (1.0 + rho * tan) * (1.0 + 2.0 * tan * (1.0 - sin) * (1.0 - sin) * k) * i,
        nc * (1.0 + rho * nq / nc) * (1.0 + 0.4 * k) * (i - (1.0 - i) / (nq - 1.0)),
        math::powi(1.0 - 0.7 * chi, 5),
    )
}

#[test]
fn general_hansen_by_hand_when_each_side_governs() {
    let (s, f) = (base().soil, base().footing);
    let tan = math::tan(s.friction_angle);
    let n_gamma = 1.5 * (prandtl(s.friction_angle).0 - 1.0) * tan;
    // A strong push along L': set L governs both parts.
    let case = pushed(base(), 0.0, -400e3);
    let g = GENERAL.governing(&case).unwrap();
    assert_eq!(
        (g.strength_side, g.weight_side),
        (Side::Length, Side::Length)
    );
    let (zq, zc, i_l) = length_set(&case, 3.2);
    let (nq, _) = prandtl(s.friction_angle);
    rel(
        g.capacity.overburden_term,
        s.overburden * nq * zq,
        1e-13,
        "q",
    );
    rel(g.capacity.cohesion_term, s.cohesion * zc, 1e-12, "c");
    assert!(f.length * i_l < f.width);
    rel(
        g.capacity.weight_term,
        0.5 * s.unit_weight * f.length * n_gamma * 0.6 * i_l,
        1e-13,
        "weight with L'",
    );
    // A moderate one: B' still governs the weight term, with a lower shape factor.
    let case = pushed(base(), 0.0, 100e3);
    let g = GENERAL.governing(&case).unwrap();
    let (_, _, i_l) = length_set(&case, 3.2);
    assert_eq!(g.weight_side, Side::Width);
    let shape = 1.0 - 0.4 * f.width / (f.length * i_l);
    assert!(shape > 0.6);
    rel(
        g.capacity.weight_term,
        0.5 * s.unit_weight * f.width * n_gamma * shape,
        1e-13,
        "weight with B'",
    );
    // A small push along L' with a large one along B': set B governs.
    let g = GENERAL.governing(&pushed(base(), 300e3, 20e3)).unwrap();
    assert_eq!((g.strength_side, g.weight_side), (Side::Width, Side::Width));
    let across = Hansen.capacity(&pushed(base(), 300e3, 0.0)).unwrap();
    assert_eq!(g.capacity.overburden_term, across.overburden_term);
    assert!(g.capacity.weight_term < across.weight_term);
}

#[test]
fn general_hansen_undrained_by_hand() {
    let mut case = base();
    case.soil.friction_angle = 0.0;
    let (f, s) = (case.footing, case.soil);
    let slide = f.width * f.length * s.base_adhesion;
    // Half the sliding load along L': shape 0.2·max(B/L, √0.5·L/B), depth 0.4·D/L.
    let root = math::sqrt(0.5);
    let rho = (f.width / f.length).max(root * f.length / f.width);
    let set_l = 1.0 + 0.2 * rho + 0.4 * f.depth / 3.2 - (0.5 - 0.5 * root);
    let set_b = 1.0 + 0.2 * f.width / f.length + 0.4 * f.depth / f.full_width;
    let c = GENERAL.capacity(&pushed(case, 0.0, 0.5 * slide)).unwrap();
    assert_eq!(c.combination, Combination::Sum);
    rel(
        c.cohesion_term,
        s.cohesion * (PI + 2.0) * set_l.min(set_b),
        1e-14,
        "undrained",
    );
    rel(c.overburden_term, s.overburden, 1e-15, "q");
    assert_eq!(c.weight_term, 0.0);
    assert!(set_l < set_b);
    // Close to sliding only half of N_c is left, plus shape and depth.
    let last = slide * (1.0 - 1e-15);
    let c = GENERAL.governing(&pushed(case, 0.0, last)).unwrap();
    assert_eq!(c.strength_side, Side::Length);
    close(
        c.capacity.factors.inclination.cohesion,
        0.5,
        1e-7,
        "sliding",
    );
}

#[test]
fn general_hansen_falls_steadily_with_the_load() {
    let mut clay = base();
    clay.soil.friction_angle = 0.0;
    for (case, top) in [(base(), 480e3), (clay, 38e3)] {
        for across in [0.0, 0.15 * top] {
            let q = |t: f64| GENERAL.capacity(&pushed(case, across, t)).unwrap().ultimate;
            let steps = 400;
            let mut last = q(0.0);
            // Nothing jumps when the load along L' appears, nor when the side changes.
            rel(q(1e-3), last, 1e-6, "start");
            for i in 1..=steps {
                let next = q(top * f64::from(i) / f64::from(steps));
                assert!(next <= last * (1.0 + 1e-14), "step {i}");
                assert!(next > 0.96 * last, "step {i} jumps: {last} {next}");
                last = next;
            }
        }
    }
}

#[test]
fn general_hansen_errors() {
    let case = pushed(base(), 0.0, 50e3);
    let short = HansenGeneral { full_length: 2.8 };
    rejects(short.capacity(&case), INVALID, "full length L");
    assert!(HansenGeneral { full_length: 2.9 }.capacity(&case).is_ok());
    let nan = HansenGeneral {
        full_length: f64::NAN,
    };
    rejects(nan.capacity(&case), NOT_FINITE, "non-finite");
    for edit in [
        (|c: &mut Case| c.footing.base_tilt = 0.05) as fn(&mut Case),
        |c| c.footing.ground_slope = 0.05,
    ] {
        let mut c = case;
        edit(&mut c);
        rejects(GENERAL.capacity(&c), INVALID, "Vesic");
        assert!(Vesic.capacity(&c).is_ok());
    }
    // Sliding uses the resultant: each component alone is fine.
    let (s, f) = (case.soil, case.footing);
    let limit =
        case.load.vertical * math::tan(s.friction_angle) + f.width * f.length * s.base_adhesion;
    let part = 0.8 * limit;
    assert!(GENERAL.capacity(&pushed(case, 0.0, part)).is_ok());
    assert!(GENERAL.capacity(&pushed(case, part, 0.0)).is_ok());
    rejects(
        GENERAL.capacity(&pushed(case, part, part)),
        INVALID,
        "slides",
    );
    let mut bad = case;
    bad.footing.width = 0.0;
    rejects(GENERAL.capacity(&bad), INVALID, "width B'");
}

// ---------------------------------------------------------------------------------------
// Two layers

/// Surface footing (the depth only as overburden), as in Meyerhof and Hanna.
fn layers(
    (width, length): (f64, f64),
    overburden: f64,
    upper: (f64, f64, f64),
    thickness: f64,
    lower: (f64, f64, f64),
) -> TwoLayers {
    TwoLayers {
        case: Case {
            footing: Footing {
                width,
                length,
                full_width: width,
                depth: 0.0,
                base_tilt: 0.0,
                ground_slope: 0.0,
            },
            soil: Soil {
                cohesion: upper.0,
                friction_angle: upper.1,
                unit_weight: upper.2,
                overburden,
                base_adhesion: 0.0,
            },
            load: Load {
                vertical: 100e3,
                along_width: 0.0,
                along_length: 0.0,
            },
        },
        thickness,
        lower: LowerSoil {
            cohesion: lower.0,
            friction_angle: lower.1,
            unit_weight: lower.2,
        },
    }
}

fn sand_on_clay(thickness: f64) -> TwoLayers {
    layers(
        (2.0, 2e7),
        1.2 * 17.5e3,
        (0.0, rad(40.0), 17.5e3),
        thickness,
        (30e3, 0.0, 16.5e3),
    )
}

const SAND_SIDES: Punching = Punching {
    coefficient: 2.5,
    adhesion: 0.0,
};

#[test]
fn punching_published_examples() {
    // Source, strip on sand over clay: 154.2 + 107.4 + 21 = 282.6 kPa, and qt = 3262.7.
    let q = sand_on_clay(1.5).punching(&Vesic, &SAND_SIDES).unwrap();
    close(q.ultimate / 1e3, 282.6, 0.1, "sand over clay");
    close(q.upper.ultimate / 1e3, 3262.7, 0.4, "qt");
    // Source, stiff clay over soft clay: 279.6 + 360 + 16.8 = 656.4 kPa, and qt = 715.8.
    let clays = layers(
        (1.0, 1.5),
        16.8e3,
        (120e3, 0.0, 16.8e3),
        1.0,
        (48e3, 0.0, 16.2e3),
    );
    let sides = Punching {
        coefficient: 0.0,
        adhesion: 108e3,
    };
    // The source rounds π + 2 to 5.14, which is 0.09 kPa of qu and 0.22 of qt.
    let q = clays.punching(&Hansen, &sides).unwrap();
    close(q.ultimate / 1e3, 656.4, 0.12, "clay over clay");
    close(q.upper.ultimate / 1e3, 715.8, 0.27, "qt");
}

#[test]
fn punching_is_the_equilibrium_of_the_block() {
    // Rectangle, both soils with cohesion and friction, and a depth of footing.
    let mut g = layers(
        (1.6, 2.5),
        20e3,
        (15e3, rad(36.0), 19e3),
        0.9,
        (8e3, rad(20.0), 17e3),
    );
    g.case.footing.depth = 1.0;
    let sides = Punching {
        coefficient: 3.0,
        adhesion: 11e3,
    };
    let q = g.punching(&Hansen, &sides).unwrap();
    // Shear on the sides, integrated down the block: ca + σ'v(z)·Ks·tanφ.
    let (n, dz) = (2000, 0.9 / 2000.0);
    let force: f64 = (0..n)
        .map(|i| {
            let stress = 20e3 + 19e3 * (f64::from(i) + 0.5) * dz;
            (11e3 + stress * 3.0 * math::tan(rad(36.0))) * dz * 2.0 * (1.6 + 2.5)
        })
        .sum();
    let weight = 19e3 * 0.9 * 1.6 * 2.5;
    let area = 1.6 * 2.5;
    rel(
        q.ultimate * area + weight,
        q.lower.ultimate * area + force,
        1e-9,
        "block",
    );
    assert!(q.ultimate < q.upper.ultimate);
    // The lower soil carries the footing under the stress at its own level.
    let mut below = g.case;
    below.soil = Soil {
        cohesion: 8e3,
        friction_angle: rad(20.0),
        unit_weight: 17e3,
        overburden: 20e3 + 19e3 * 0.9,
        base_adhesion: 0.0,
    };
    assert_eq!(q.lower, Hansen.capacity(&below).unwrap());
}

#[test]
fn punching_limit_is_where_the_upper_soil_takes_over() {
    let limit = sand_on_clay(0.0)
        .punching_limit(&Vesic, &SAND_SIDES)
        .unwrap()
        .unwrap();
    let at = |h: f64| sand_on_clay(h).punching(&Vesic, &SAND_SIDES).unwrap();
    let below = at(limit * (1.0 - 1e-6));
    assert!(below.ultimate < below.upper.ultimate);
    rel(below.ultimate, below.upper.ultimate, 1e-5, "just above");
    for h in [limit * (1.0 + 1e-6), 3.0 * limit] {
        assert_eq!(at(h).ultimate, below.upper.ultimate);
    }
    // With no upper layer only the lower soil is left, and it grows from there.
    assert_eq!(at(0.0).ultimate, at(0.0).lower.ultimate);
    let mut last = 0.0;
    for i in 0..=60 {
        let q = at(limit * f64::from(i) / 50.0).ultimate;
        assert!(q >= last);
        last = q;
    }
    // More resistance on the sides, less thickness.
    let more = Punching {
        coefficient: 5.0,
        ..SAND_SIDES
    };
    let shorter = sand_on_clay(0.0).punching_limit(&Vesic, &more).unwrap();
    assert!(shorter.unwrap() < limit);
    // A lower soil with friction gains with depth, so sides without resistance are enough.
    let none = Punching {
        coefficient: 0.0,
        adhesion: 0.0,
    };
    let sands = layers(
        (2.0, 3.0),
        10e3,
        (0.0, rad(40.0), 18e3),
        1.0,
        (0.0, rad(30.0), 17e3),
    );
    let h = sands.punching_limit(&Vesic, &none).unwrap().unwrap();
    let thick = TwoLayers {
        thickness: h * (1.0 + 1e-9),
        ..sands
    };
    let q = thick.punching(&Vesic, &none).unwrap();
    rel(q.ultimate, q.upper.ultimate, 1e-8, "no sides");
    // Over clay nothing grows: no thickness is enough.
    assert_eq!(
        sand_on_clay(1.0).punching_limit(&Vesic, &none).unwrap(),
        None
    );
}

#[test]
fn equal_layers_are_one_soil() {
    for soil in [
        (40e3, 0.0, 18e3),
        (0.0, rad(33.0), 18e3),
        (9e3, rad(24.0), 18e3),
    ] {
        for thickness in [0.0, 0.3, 1.0, 5.0] {
            let mut g = layers((1.4, 1.4), 15e3, soil, thickness, soil);
            g.case.footing.depth = 0.8;
            let methods: [&dyn Method; 4] = [&Terzaghi, &Meyerhof, &Hansen, &Vesic];
            for m in methods {
                let one = m.capacity(&g.case).unwrap().ultimate;
                for coefficient in [0.0, 4.0] {
                    let sides = Punching {
                        coefficient,
                        adhesion: 0.0,
                    };
                    let q = g.punching(m, &sides).unwrap().ultimate;
                    rel(q, one, 1e-14, m.name());
                    assert_eq!(g.punching_limit(m, &sides).unwrap(), Some(0.0));
                }
                rel(g.projected_area(m).unwrap().ultimate, one, 1e-14, m.name());
                assert_eq!(g.weak_over_strong(m, 1.4).unwrap().ultimate, one);
            }
        }
    }
}

#[test]
fn projected_area_by_hand() {
    let (b, l, h) = (1.5, 2.0, 0.8);
    let g = layers((b, l), 14e3, (0.0, rad(38.0), 18e3), h, (25e3, 0.0, 16e3));
    let q = g.projected_area(&Hansen).unwrap();
    // Net pressure on the clay: (π + 2)·c·(1 + 0.2·(B + H)/(L + H)).
    let net = (PI + 2.0) * 25e3 * (1.0 + 0.2 * (b + h) / (l + h));
    let expected = 14e3 + net * (b + h) * (l + h) / (b * l);
    rel(q.ultimate, expected, 1e-13, "projected");
    assert!(q.ultimate < q.upper.ultimate);
    // It grows with the thickness up to the capacity of the upper soil.
    let at = |thickness: f64| {
        TwoLayers { thickness, ..g }
            .projected_area(&Hansen)
            .unwrap()
    };
    assert!(at(0.4).ultimate < at(0.8).ultimate);
    assert_eq!(at(20.0).ultimate, q.upper.ultimate);
    rel(at(0.0).ultimate, at(0.0).lower.ultimate, 1e-14, "no layer");
}

#[test]
fn weak_over_strong_by_hand() {
    let g = |h: f64| layers((1.5, 3.0), 18e3, (32e3, 0.0, 16e3), h, (80e3, 0.0, 18e3));
    let bed = |c: f64| (PI + 2.0) * 1.1 * c + 18e3;
    let q = |h: f64| g(h).weak_over_strong(&Vesic, 1.5).unwrap();
    // A third of the failure depth: (2/3)² = 4/9 of the difference.
    rel(
        q(0.5).ultimate,
        bed(32e3) + 4.0 / 9.0 * (bed(80e3) - bed(32e3)),
        1e-13,
        "H = Hf/3",
    );
    // Each end is one soil: the strong one at the base, the weak one from Hf down.
    rel(q(0.0).ultimate, bed(80e3), 1e-13, "H = 0");
    for h in [1.5, 1.6, 90.0] {
        assert_eq!(q(h).ultimate, q(h).upper.ultimate);
    }
    let mut last = f64::INFINITY;
    for i in 0..=40 {
        let r = q(0.05 * f64::from(i));
        assert!(r.ultimate <= last);
        assert!(r.ultimate >= r.upper.ultimate && r.ultimate <= r.lower.ultimate);
        last = r.ultimate;
    }
}

#[test]
fn two_layers_errors() {
    let g = sand_on_clay(1.0);
    let turned = layers(
        (2.0, 4.0),
        20e3,
        (30e3, 0.0, 16e3),
        1.0,
        (0.0, rad(40.0), 18e3),
    );
    let sides = SAND_SIDES;
    rejects(turned.punching(&Vesic, &sides), INVALID, "weak_over_strong");
    rejects(
        turned.punching_limit(&Vesic, &sides),
        INVALID,
        "weak_over_strong",
    );
    rejects(turned.projected_area(&Vesic), INVALID, "weak_over_strong");
    assert!(turned.weak_over_strong(&Vesic, 2.0).is_ok());
    rejects(g.weak_over_strong(&Vesic, 2.0), INVALID, "punching");
    rejects(
        turned.weak_over_strong(&Vesic, 0.0),
        INVALID,
        "failure depth",
    );
    rejects(
        turned.weak_over_strong(&Vesic, f64::NAN),
        NOT_FINITE,
        "non-finite",
    );
    type Edit = fn(&mut TwoLayers);
    let edits: [(Edit, &str, &str); 8] = [
        (|g| g.thickness = -0.1, INVALID, "thickness"),
        (|g| g.thickness = f64::INFINITY, NOT_FINITE, "non-finite"),
        (|g| g.case.load.along_width = 1.0, INVALID, "vertical load"),
        (
            |g| g.case.load.along_length = -1.0,
            INVALID,
            "vertical load",
        ),
        (|g| g.case.footing.base_tilt = 0.1, INVALID, "level base"),
        (|g| g.case.footing.ground_slope = 0.1, INVALID, "level base"),
        (|g| g.lower.cohesion = -1.0, INVALID, "cohesion"),
        (|g| g.lower.unit_weight = f64::NAN, NOT_FINITE, "non-finite"),
    ];
    for (edit, code, words) in edits {
        let mut c = g;
        edit(&mut c);
        rejects(c.punching(&Vesic, &sides), code, words);
        rejects(c.punching_limit(&Vesic, &sides), code, words);
        rejects(c.projected_area(&Vesic), code, words);
        let mut c = turned;
        edit(&mut c);
        rejects(c.weak_over_strong(&Vesic, 2.0), code, words);
    }
    let stiff = layers((2.0, 4.0), 20e3, (90e3, 0.0, 18e3), 1.0, (30e3, 0.0, 16e3));
    for (coefficient, adhesion, code, words) in [
        (-0.1, 0.0, INVALID, "coefficient"),
        (1.0, -1.0, INVALID, "adhesion"),
        (1.0, 90e3 + 1.0, INVALID, "adhesion"),
        (f64::NAN, 0.0, NOT_FINITE, "non-finite"),
        (1.0, f64::NAN, NOT_FINITE, "non-finite"),
    ] {
        let sides = Punching {
            coefficient,
            adhesion,
        };
        rejects(stiff.punching(&Vesic, &sides), code, words);
        rejects(stiff.punching_limit(&Vesic, &sides), code, words);
    }
    let full = Punching {
        coefficient: 0.0,
        adhesion: 90e3,
    };
    assert!(stiff.punching(&Vesic, &full).is_ok());
    // A method that does not cover the footing says so.
    rejects(stiff.punching(&Terzaghi, &full), INVALID, "Terzaghi");
}

// ---------------------------------------------------------------------------------------
// Seismic factors

fn quake(horizontal: f64, vertical: f64) -> SeismicCoefficients {
    SeismicCoefficients {
        horizontal,
        vertical,
    }
}

fn soil(cohesion: f64, friction_angle: f64) -> Soil {
    Soil {
        cohesion,
        friction_angle,
        ..base().soil
    }
}

/// Smallest value of `f` in `(a, b)` and where it is, by golden section.
fn minimum(f: impl Fn(f64) -> f64, mut a: f64, mut b: f64) -> (f64, f64) {
    let g = (math::sqrt(5.0) - 1.0) / 2.0;
    for _ in 0..200 {
        let (x, y) = (b - g * (b - a), a + g * (b - a));
        if f(x) < f(y) {
            b = y;
        } else {
            a = x;
        }
    }
    let x = (a + b) / 2.0;
    (x, f(x))
}

/// `(N_qE, N_γE)` of two wedges with loads tilted by `theta`: the slip planes are searched,
/// not taken from the closed form.
fn wedge_factors(phi: f64, theta: f64) -> (f64, f64) {
    let delta = phi / 2.0;
    let cot = |x: f64| 1.0 / math::tan(x);
    // Force triangle of a wedge on a plane at `x` from the horizontal.
    let active = |x: f64| {
        cot(x) * math::sin(x - phi + theta) / (math::cos(x - phi - delta) * math::cos(theta))
    };
    let passive = |x: f64| {
        cot(x) * math::sin(x + phi - theta) / (math::cos(x + phi + delta) * math::cos(theta))
    };
    let (slope, ka) = minimum(|x| -active(x), phi - theta, PI / 2.0);
    let (_, kp) = minimum(passive, 1e-6, PI / 2.0 - phi - delta - 1e-6);
    let nq = kp / -ka;
    (nq, math::tan(slope) * (nq - 1.0))
}

#[test]
fn no_earthquake_changes_nothing() {
    for phi in [rad(1.0), rad(25.0), rad(50.0)] {
        for r in [
            quake(0.0, 0.0).soil_inertia(&soil(0.0, phi)).unwrap(),
            quake(0.0, 0.0)
                .soil_and_load_inertia(&soil(5e3, phi))
                .unwrap(),
        ] {
            let t = r.terms;
            assert_eq!((t.cohesion, t.overburden, t.weight), (1.0, 1.0, 1.0));
            let q = Vesic.capacity(&base()).unwrap();
            assert_eq!(q.reduced(&[r]).unwrap().ultimate, q.ultimate);
        }
    }
}

#[test]
fn soil_inertia_follows_the_published_formula() {
    // Paolucci and Pecker 1997, eq 10, written as an exponential.
    let t = quake(0.2, 0.0)
        .soil_inertia(&soil(0.0, rad(30.0)))
        .unwrap()
        .terms;
    let expected = math::exp(0.35 * math::ln(1.0 - 0.2 * math::sqrt(3.0)));
    rel(t.weight, expected, 1e-13, "eq 10");
    assert_eq!(t.overburden, t.weight);
    // Source: up to kh = 0.3 the loss is no more than about 15 to 20 % (chart from 30°).
    let t = quake(0.3, 0.0)
        .soil_inertia(&soil(0.0, rad(40.0)))
        .unwrap()
        .terms;
    assert!(t.weight > 0.8 && t.weight < 0.9);
}

#[test]
fn wedges_match_a_search_of_the_slip_planes() {
    for (phi, k) in [(25.0, 0.25), (30.0, 0.1), (38.0, 0.5), (12.0, 0.2)] {
        let phi = rad(phi);
        let (nq, ny) = wedge_factors(phi, 0.0);
        let (nqe, nye) = wedge_factors(phi, math::atan(k));
        let t = quake(k, 0.0)
            .soil_and_load_inertia(&soil(5e3, phi))
            .unwrap()
            .terms;
        rel(t.overburden, nqe / nq, 1e-9, "NqE/Nq");
        rel(t.cohesion, (nqe - 1.0) / (nq - 1.0), 1e-9, "NcE/Nc");
        rel(t.weight, nye / ny, 1e-6, "NγE/Nγ");
    }
    // Source, static wedges at 25° and 40°: Nq, Nγ.
    for (phi, nq, ny) in [(25.0, 9.67, 11.92), (40.0, 59.03, 111.96)] {
        let (q, y) = wedge_factors(rad(phi), 0.0);
        close(q, nq, 0.006, "static Nq");
        close(y, ny, 0.006, "static Nγ");
    }
}

#[test]
fn soil_and_load_inertia_published_example() {
    // Source: strip B = 1.5 m, D = 1 m, γ = 17 kN/m³, φ = 25°, c = 30 kPa, kh = 0.25:
    // 874.14 kPa falls to 335.28 kPa.
    let phi = rad(25.0);
    let t = quake(0.25, 0.0)
        .soil_and_load_inertia(&soil(30e3, phi))
        .unwrap()
        .terms;
    let (nq, ny) = wedge_factors(phi, 0.0);
    let nc = (nq - 1.0) / math::tan(phi);
    let q = |c: f64, o: f64, w: f64| 30.0 * nc * c + 17.0 * nq * o + 0.5 * 17.0 * 1.5 * ny * w;
    close(q(1.0, 1.0, 1.0), 874.14, 0.006, "static");
    close(
        q(t.cohesion, t.overburden, t.weight),
        335.28,
        0.006,
        "seismic",
    );
}

#[test]
fn vertical_coefficient_scales_the_weight() {
    let s = soil(0.0, rad(32.0));
    for kv in [0.15, -0.15] {
        let flat = quake(0.2 / (1.0 - kv), 0.0);
        for (with, without) in [
            (
                quake(0.2, kv).soil_inertia(&s).unwrap(),
                flat.soil_inertia(&s).unwrap(),
            ),
            (
                quake(0.2, kv).soil_and_load_inertia(&s).unwrap(),
                flat.soil_and_load_inertia(&s).unwrap(),
            ),
        ] {
            let (a, b) = (with.terms, without.terms);
            rel(a.weight, (1.0 - kv) * b.weight, 1e-14, "weight");
            rel(a.overburden, (1.0 - kv) * b.overburden, 1e-14, "overburden");
            rel(a.cohesion, b.cohesion, 1e-14, "cohesion has no weight");
        }
    }
}

#[test]
fn seismic_factors_fall_steadily() {
    let s = soil(0.0, rad(30.0));
    let (mut soil_only, mut both) = (1.0, [1.0; 3]);
    for i in 1..=57 {
        let k = quake(0.01 * f64::from(i), 0.0);
        let a = k.soil_inertia(&s).unwrap().terms.weight;
        let t = k.soil_and_load_inertia(&s).unwrap().terms;
        let next = [t.cohesion, t.overburden, t.weight];
        assert!(a < soil_only && a > 0.0);
        for (n, l) in next.iter().zip(both) {
            assert!(*n < l && *n > 0.0);
        }
        assert!(t.weight < a, "both effects take more than one");
        (soil_only, both) = (a, next);
    }
}

#[test]
fn load_inclination_is_not_counted_twice() {
    let mut case = base();
    case.soil.cohesion = 0.0;
    case.soil.base_adhesion = 0.0;
    let k = quake(0.15, 0.0);
    let both = k.soil_and_load_inertia(&case.soil).unwrap();
    let ground = k.soil_inertia(&case.soil).unwrap();
    let still = Vesic.capacity(&case).unwrap();
    let inclined = Vesic
        .capacity(&pushed(case, 0.15 * case.load.vertical, 0.0))
        .unwrap();
    rejects(inclined.reduced(&[both]), INVALID, "soil_inertia");
    rejects(inclined.reduced(&[ground, both]), INVALID, "soil_inertia");
    let a = inclined.reduced(&[ground]).unwrap().ultimate;
    let b = still.reduced(&[both]).unwrap().ultimate;
    // Two routes to the same physical case: both well below the static capacity.
    assert!(a < inclined.ultimate && b < still.ultimate);
    assert!(a < 0.8 * still.ultimate && b < 0.8 * still.ultimate);
}

#[test]
fn seismic_errors() {
    let sand = soil(0.0, rad(30.0));
    let both = |k: SeismicCoefficients, s: &Soil| [k.soil_inertia(s), k.soil_and_load_inertia(s)];
    let limit = math::tan(rad(30.0));
    let mut bad: Vec<(SeismicCoefficients, Soil, &str, &str)> = vec![
        (quake(-0.1, 0.0), sand, INVALID, "horizontal"),
        (quake(0.1, 1.0), sand, INVALID, "vertical"),
        (quake(limit, 0.0), sand, INVALID, "tanφ"),
        (quake(0.8 * limit * 1.0001, 0.2), sand, INVALID, "tanφ"),
        (quake(0.1, 0.0), soil(0.0, 0.0), INVALID, "above zero"),
        (quake(0.1, 0.0), soil(0.0, rad(51.0)), INVALID, "50°"),
        (quake(0.1, 0.0), soil(-1.0, 0.5), INVALID, "cohesion"),
    ];
    bad.push((quake(f64::NAN, 0.0), sand, NOT_FINITE, "non-finite"));
    bad.push((quake(0.1, f64::NAN), sand, NOT_FINITE, "non-finite"));
    bad.push((
        quake(0.1, 0.0),
        soil(0.0, f64::NAN),
        NOT_FINITE,
        "non-finite",
    ));
    for (k, s, code, words) in bad {
        for r in both(k, &s) {
            rejects(r, code, words);
        }
    }
    for k in [quake(limit * 0.9999, 0.0), quake(0.8 * limit * 0.9999, 0.2)] {
        for r in both(k, &sand) {
            assert!(r.is_ok());
        }
    }
    let clayey = soil(1.0, rad(30.0));
    rejects(
        quake(0.1, 0.0).soil_inertia(&clayey),
        INVALID,
        "soil_and_load_inertia",
    );
}

// ---------------------------------------------------------------------------------------
// Local shear

/// Rigidity for a wanted index: a footing of ratio `B/L` on a soil with friction `phi`.
fn rigidity(ratio: f64, phi: f64, index: f64, strain: f64) -> EResult<Rigidity> {
    let mut case = base();
    case.footing.width = 1.0;
    case.footing.length = 1.0 / ratio;
    case.soil.friction_angle = phi;
    let s = case.soil;
    let strength = s.cohesion + (s.overburden + 0.5 * s.unit_weight) * math::tan(phi);
    Stiffness {
        shear_modulus: index * strength,
        volumetric_strain: strain,
    }
    .rigidity(&case)
}

#[test]
fn compressibility_published_example() {
    // Source: 10 × 30 ft at 15 ft on sand, φ = 35°, γ = 120 pcf, G = 88 tsf:
    // Ir = 105, critical 212, factor 0.71. The source rounds tan 35° to 0.70.
    let (foot, tsf) = (0.3048, 95_760.517_96);
    let pcf = tsf / 2000.0 / foot;
    let mut case = base();
    case.footing.width = 10.0 * foot;
    case.footing.full_width = 10.0 * foot;
    case.footing.length = 30.0 * foot;
    case.footing.depth = 15.0 * foot;
    case.soil = Soil {
        cohesion: 0.0,
        friction_angle: rad(35.0),
        unit_weight: 120.0 * pcf,
        overburden: 15.0 * 120.0 * pcf * foot,
        base_adhesion: 0.0,
    };
    let r = Stiffness {
        shear_modulus: 88.0 * tsf,
        volumetric_strain: 0.0,
    }
    .rigidity(&case)
    .unwrap();
    close(r.index, 105.0, 0.5, "Ir");
    close(r.critical, 212.0, 0.5, "critical");
    close(r.reduction.terms.overburden, 0.71, 0.005, "factor");
    assert_eq!(r.reduction.terms.weight, r.reduction.terms.overburden);
}

#[test]
fn compressibility_published_tables() {
    // Source, critical index (its decimals are cut or rounded): φ, strip, square.
    for (phi, strip, square) in [
        (0.0, 13.0, 8.0),
        (10.0, 25.0, 15.0),
        (25.0, 89.0, 44.0),
        (35.0, 283.0, 120.0),
        (45.0, 1442.0, 486.0),
        (50.0, 4330.0, 1258.0),
    ] {
        for (ratio, value) in [(1e-9, strip), (1.0, square)] {
            let r = rigidity(ratio, rad(phi), 10.0, 0.0).unwrap();
            close(r.critical, value, 1.0 + 1e-3 * value, "critical");
        }
    }
    // Source, factors of the overburden and weight terms: B/L, φ, Ir, value.
    for (ratio, phi, index, value) in [
        (1.0, 5.0, 10.0, 0.988),
        (1.0, 20.0, 2.5, 0.433),
        (1.0, 30.0, 50.0, 0.863),
        (1.0, 45.0, 250.0, 0.692),
        (1e-9, 10.0, 25.0, 0.996),
        (1e-9, 25.0, 10.0, 0.421),
        (1e-9, 35.0, 100.0, 0.603),
        (1e-9, 40.0, 500.0, 0.916),
    ] {
        let t = rigidity(ratio, rad(phi), index, 0.0)
            .unwrap()
            .reduction
            .terms;
        close(t.overburden, value, 0.0015, "ζqc");
        let (nq, _) = prandtl(rad(phi));
        let expected = t.overburden - (1.0 - t.overburden) / (nq - 1.0);
        rel(t.cohesion, expected, 1e-12, "ζcc");
    }
    // Source, cohesion factor without friction.
    for (ratio, index, value) in [
        (1.0, 1.0, 0.440),
        (1.0, 5.0, 0.859),
        (1e-9, 2.5, 0.559),
        (1e-9, 10.0, 0.919),
    ] {
        let t = rigidity(ratio, 0.0, index, 0.0).unwrap().reduction.terms;
        close(t.cohesion, value, 0.0011, "ζcc");
        assert_eq!((t.overburden, t.weight), (1.0, 1.0));
    }
}

#[test]
fn rigid_ground_fails_in_general_shear() {
    for phi in [0.0, rad(18.0), rad(42.0)] {
        for ratio in [0.2, 1.0] {
            let critical = rigidity(ratio, phi, 5.0, 0.0).unwrap().critical;
            for index in [critical * (1.0 + 1e-9), 1e12] {
                let r = rigidity(ratio, phi, index, 0.0).unwrap();
                let t = r.reduction.terms;
                assert_eq!((t.cohesion, t.overburden, t.weight), (1.0, 1.0, 1.0));
            }
            // The two published fits meet at the critical index.
            let t = rigidity(ratio, phi, critical * (1.0 - 1e-9), 0.0)
                .unwrap()
                .reduction
                .terms;
            close(t.overburden, 1.0, 2e-4, "ζqc at the critical index");
            close(t.cohesion, 1.0, 1e-3, "ζcc at the critical index");
            assert!(t.cohesion <= 1.0 && t.overburden <= 1.0);
            // Stiffer ground, larger factors.
            let mut last = 0.0;
            for i in 2..=20 {
                let r = rigidity(ratio, phi, critical * f64::from(i) / 20.0, 0.0);
                let c = r.unwrap().reduction.terms.cohesion;
                assert!(c >= last);
                last = c;
            }
        }
    }
}

#[test]
fn volumetric_strain_lowers_the_index() {
    let r = rigidity(0.5, rad(30.0), 100.0, 0.01).unwrap();
    rel(r.index, 100.0, 1e-13, "Ir");
    rel(r.reduced, 50.0, 1e-13, "Irr = 100/(1 + 0.01·100)");
    let direct = rigidity(0.5, rad(30.0), 50.0, 0.0).unwrap();
    rel(
        r.reduction.terms.weight,
        direct.reduction.terms.weight,
        1e-13,
        "the reduced index rules",
    );
}

#[test]
fn reductions_multiply_each_term() {
    let q = Vesic.capacity(&base()).unwrap();
    let factor = |cohesion, overburden, weight| Reduction {
        terms: PerTerm {
            cohesion,
            overburden,
            weight,
        },
        includes_load_inclination: false,
    };
    let r = q
        .reduced(&[factor(0.5, 0.7, 0.9), factor(0.4, 1.0, 0.0)])
        .unwrap();
    rel(r.cohesion_term, 0.2 * q.cohesion_term, 1e-15, "c");
    rel(r.overburden_term, 0.7 * q.overburden_term, 1e-15, "q");
    assert_eq!(r.weight_term, 0.0);
    assert_eq!(r.ultimate, r.cohesion_term + r.overburden_term);
    assert_eq!(q.reduced(&[]).unwrap().ultimate, q.ultimate);
    // The weight term of an undrained slope pushes: it stays whole, or grows.
    let mut slope = base();
    slope.soil.friction_angle = 0.0;
    slope.footing.ground_slope = 0.2;
    let s = Vesic.capacity(&slope).unwrap();
    assert!(s.weight_term < 0.0);
    let half = s.reduced(&[factor(1.0, 1.0, 0.5)]).unwrap();
    assert_eq!(half.weight_term, s.weight_term);
    let more = s.reduced(&[factor(1.0, 1.0, 1.2)]).unwrap();
    rel(more.weight_term, 1.2 * s.weight_term, 1e-15, "heavier");
    rejects(s.reduced(&[factor(0.0, 0.0, 1.0)]), INVALID, "negative");
    rejects(q.reduced(&[factor(-0.1, 1.0, 1.0)]), INVALID, "nonnegative");
    rejects(
        q.reduced(&[factor(1.0, f64::NAN, 1.0)]),
        NOT_FINITE,
        "non-finite",
    );
}

#[test]
fn terzaghi_local_shear_strength() {
    let s = base().soil;
    let weak = s.local_shear().unwrap();
    rel(weak.cohesion, 8e3, 1e-15, "c* = 2c/3");
    rel(weak.base_adhesion, 16e3 / 3.0, 1e-15, "adhesion");
    rel(
        math::tan(weak.friction_angle),
        2.0 / 3.0 * math::tan(s.friction_angle),
        1e-14,
        "tanφ*",
    );
    assert_eq!(
        (weak.unit_weight, weak.overburden),
        (s.unit_weight, s.overburden)
    );
    // Clay on the surface: the capacity falls to exactly two thirds.
    let mut clay = base();
    clay.soil.friction_angle = 0.0;
    clay.soil.overburden = 0.0;
    clay.footing.length = clay.footing.width;
    let full = Terzaghi.capacity(&clay).unwrap().ultimate;
    clay.soil = clay.soil.local_shear().unwrap();
    rel(
        Terzaghi.capacity(&clay).unwrap().ultimate,
        full * 2.0 / 3.0,
        1e-14,
        "clay",
    );
    for (edit, code, words) in [
        (
            (|s: &mut Soil| s.cohesion = -1.0) as fn(&mut Soil),
            INVALID,
            "nonnegative",
        ),
        (|s| s.base_adhesion = -1.0, INVALID, "nonnegative"),
        (|s| s.friction_angle = 1.0, INVALID, "50°"),
        (|s| s.cohesion = f64::NAN, NOT_FINITE, "non-finite"),
    ] {
        let mut bad = s;
        edit(&mut bad);
        rejects(bad.local_shear(), code, words);
    }
}

#[test]
fn rigidity_errors() {
    let stiff = |shear_modulus, volumetric_strain| Stiffness {
        shear_modulus,
        volumetric_strain,
    };
    rejects(stiff(0.0, 0.0).rigidity(&base()), INVALID, "shear modulus");
    rejects(stiff(1e6, -0.1).rigidity(&base()), INVALID, "strain");
    rejects(
        stiff(f64::NAN, 0.0).rigidity(&base()),
        NOT_FINITE,
        "non-finite",
    );
    rejects(
        stiff(1e6, f64::NAN).rigidity(&base()),
        NOT_FINITE,
        "non-finite",
    );
    let mut none = base();
    none.soil.cohesion = 0.0;
    none.soil.base_adhesion = 0.0;
    none.soil.friction_angle = 0.0;
    rejects(stiff(1e6, 0.0).rigidity(&none), INVALID, "strength");
    let mut bad = base();
    bad.footing.width = -1.0;
    rejects(stiff(1e6, 0.0).rigidity(&bad), INVALID, "width B'");
    // 0.32 + 0.6·log10(Ir) = 0 at Ir = 0.293 for a strip.
    rejects(rigidity(1e-9, 0.0, 0.29, 0.0), INVALID, "compressible");
    assert!(rigidity(1e-9, 0.0, 0.30, 0.0).is_ok());
}
