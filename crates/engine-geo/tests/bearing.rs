//! Bearing capacity (ENG-GEO-008). Values marked "source" are printed in USACE
//! EM 1110-1-1905 (1992); every other expected value is computed here by hand from the
//! closed forms, independently of the module. See provenance/ENG-GEO-008.md.
use engine_core::math;
use engine_core::{EResult, EngineError};
use engine_geo::bearing::*;
use std::f64::consts::PI;

// US customary units of the source, converted exactly.
const KIP: f64 = 4_448.221_615_260_5; // N
const FT: f64 = 0.3048; // m
const KSF: f64 = KIP / (FT * FT); // Pa
const KCF: f64 = KIP / (FT * FT * FT); // N/m³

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

/// Asymmetric case with every term active.
fn base() -> Case {
    Case {
        footing: Footing {
            width: 1.7,
            length: 2.9,
            full_width: 2.1,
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

fn methods() -> [&'static dyn Method; 4] {
    [&Terzaghi, &Meyerhof, &Hansen, &Vesic]
}

/// Prandtl's `N_q` and `N_c`, written here from the closed form.
fn prandtl(phi: f64) -> (f64, f64) {
    let t = math::tan(PI / 4.0 + phi / 2.0);
    let nq = math::exp(PI * math::tan(phi)) * t * t;
    (nq, (nq - 1.0) / math::tan(phi))
}

fn error(r: EResult<Capacity>) -> EngineError {
    r.expect_err("an error was expected")
}

fn rejects(r: EResult<Capacity>, names: &[&str]) {
    let e = error(r);
    assert_eq!(e.code, "ENG-E-0010", "{}", e.message);
    for n in names {
        assert!(e.message.contains(n), "{} should name {n}", e.message);
    }
}

#[test]
fn prandtl_exact_at_zero_friction() {
    let mut case = base();
    case.soil.friction_angle = 0.0;
    for m in [&Meyerhof as &dyn Method, &Hansen, &Vesic] {
        let f = m.capacity(&case).unwrap().factors.bearing;
        assert_eq!(f.cohesion, PI + 2.0, "{}", m.name());
        assert_eq!(f.overburden, 1.0, "{}", m.name());
        assert_eq!(f.weight, 0.0, "{}", m.name());
    }
    case.footing.length = case.footing.width;
    case.footing.depth = 0.0;
    let f = Terzaghi.capacity(&case).unwrap().factors.bearing;
    assert_eq!((f.cohesion, f.overburden), (1.5 * PI + 1.0, 1.0));
    // Continuity: N_c tends to π + 2 as φ → 0, without cancellation in N_q − 1.
    for phi in [1e-12, 1e-8, 1e-5] {
        case.soil.friction_angle = phi;
        let f = Hansen.capacity(&case).unwrap().factors.bearing;
        // Series by hand: N_q − 1 = (π + 2)φ + aφ² + O(φ³), N_c = π + 2 + aφ + O(φ²),
        // with a = π²/2 + 2π + 2 ≈ 13.2, bounded by 14.
        close(f.cohesion, PI + 2.0, 14.0 * phi, "Nc near 0");
        close(
            f.overburden,
            1.0 + (PI + 2.0) * phi,
            14.0 * phi * phi,
            "Nq near 0",
        );
    }
}

#[test]
fn prandtl_exact_nq_at_several_angles() {
    let mut case = base();
    for degrees in [3.0, 17.0, 26.5, 38.0, 49.0] {
        case.soil.friction_angle = rad(degrees);
        case.footing.ground_slope = 0.0;
        let (nq, nc) = prandtl(rad(degrees));
        for m in [&Meyerhof as &dyn Method, &Hansen, &Vesic] {
            let f = m.capacity(&case).unwrap().factors.bearing;
            rel(f.overburden, nq, 1e-13, "Nq");
            rel(f.cohesion, nc, 1e-12, "Nc");
        }
    }
}

/// EM 1110-1-1905 Table 4-4 (source): φ, N_φ, N_c, N_q, N_γ Meyerhof, Hansen, Vesic.
const TABLE_4_4: [[f64; 7]; 26] = [
    [0.0, 1.00, 5.14, 1.00, 0.00, 0.00, 0.00],
    [2.0, 1.07, 5.63, 1.20, 0.01, 0.01, 0.15],
    [4.0, 1.15, 6.18, 1.43, 0.04, 0.05, 0.34],
    [6.0, 1.23, 6.81, 1.72, 0.11, 0.11, 0.57],
    [8.0, 1.32, 7.53, 2.06, 0.21, 0.22, 0.86],
    [10.0, 1.42, 8.34, 2.47, 0.37, 0.39, 1.22],
    [12.0, 1.52, 9.28, 2.97, 0.60, 0.63, 1.69],
    [14.0, 1.64, 10.37, 3.59, 0.92, 0.97, 2.29],
    [16.0, 1.76, 11.63, 4.34, 1.37, 1.43, 3.06],
    [18.0, 1.89, 13.10, 5.26, 2.00, 2.08, 4.07],
    [20.0, 2.04, 14.83, 6.40, 2.87, 2.95, 5.39],
    [22.0, 2.20, 16.88, 7.82, 4.07, 4.13, 7.13],
    [24.0, 2.37, 19.32, 9.60, 5.72, 5.75, 9.44],
    [26.0, 2.56, 22.25, 11.85, 8.00, 7.94, 12.54],
    [28.0, 2.77, 25.80, 14.72, 11.19, 10.94, 16.72],
    [30.0, 3.00, 30.14, 18.40, 15.67, 15.07, 22.40],
    [32.0, 3.25, 35.49, 23.18, 22.02, 20.79, 30.21],
    [34.0, 3.54, 42.16, 29.44, 31.15, 28.77, 41.06],
    [36.0, 3.85, 50.59, 37.75, 44.43, 40.05, 56.31],
    [38.0, 4.20, 61.35, 48.93, 64.07, 56.17, 78.02],
    [40.0, 4.60, 75.31, 64.19, 93.69, 79.54, 109.41],
    [42.0, 5.04, 93.71, 85.37, 139.32, 113.95, 155.54],
    [44.0, 5.55, 118.37, 115.31, 211.41, 165.58, 224.63],
    [46.0, 6.13, 152.10, 158.50, 328.73, 244.64, 330.33],
    [48.0, 6.79, 199.26, 222.30, 526.44, 368.88, 495.99],
    [50.0, 7.55, 266.88, 319.05, 873.84, 568.56, 762.85],
];

#[test]
fn n_factors_match_table_4_4() {
    let mut case = base();
    for row in TABLE_4_4 {
        case.soil.friction_angle = rad(row[0]);
        let n = |m: &dyn Method| m.capacity(&case).unwrap().factors.bearing;
        let (meyerhof, hansen, vesic) = (n(&Meyerhof), n(&Hansen), n(&Vesic));
        // The table rounds or truncates to two decimals, and its entries above 100 to about
        // five significant digits: one unit of the last digit, or 3e-5 relative.
        let tol = |v: f64| (3e-5 * v).max(0.01 + 1e-12);
        close(meyerhof.cohesion, row[2], tol(row[2]), "Nc");
        close(meyerhof.overburden, row[3], tol(row[3]), "Nq");
        close(meyerhof.weight, row[4], tol(row[4]), "Nγ Meyerhof");
        close(vesic.weight, row[6], tol(row[6]), "Nγ Vesic");
        assert_eq!(hansen.cohesion, meyerhof.cohesion);
        assert_eq!(vesic.overburden, meyerhof.overburden);
        if row[0] == 48.0 {
            // Apparent misprint: 1.5(N_q − 1)tanφ with the table's own N_q = 222.30 gives
            // 368.67, not 368.88.
            close(hansen.weight, 368.67, 0.005, "Nγ Hansen 48°");
            close(
                1.5 * (222.30 - 1.0) * math::tan(rad(48.0)),
                368.67,
                0.005,
                "",
            );
        } else {
            close(hansen.weight, row[5], tol(row[5]), "Nγ Hansen");
        }
    }
    // The task's example: at 34° the same Nγ is 31.15 by Meyerhof and 41.06 by Vesic.
    case.soil.friction_angle = rad(34.0);
    let ny = |m: &dyn Method| m.capacity(&case).unwrap().factors.bearing.weight;
    assert!(ny(&Vesic) / ny(&Meyerhof) > 1.3);
}

/// EM 1110-1-1905 Table 4-1 (source): φ, N_q, N_c, N_γ.
const TABLE_4_1: [[f64; 4]; 28] = [
    [0.0, 1.00, 5.70, 0.0],
    [2.0, 1.22, 6.30, 0.2],
    [4.0, 1.49, 6.97, 0.4],
    [6.0, 1.81, 7.73, 0.6],
    [8.0, 2.21, 8.60, 0.9],
    [10.0, 2.69, 9.60, 1.2],
    [12.0, 3.29, 10.76, 1.7],
    [14.0, 4.02, 12.11, 2.3],
    [16.0, 4.92, 13.68, 3.0],
    [18.0, 6.04, 15.52, 3.9],
    [20.0, 7.44, 17.69, 4.9],
    [22.0, 9.19, 20.27, 5.8],
    [24.0, 11.40, 23.36, 7.8],
    [26.0, 14.21, 27.09, 11.7],
    [28.0, 17.81, 31.61, 15.7],
    [30.0, 22.46, 37.16, 19.7],
    [32.0, 28.52, 44.04, 27.9],
    [34.0, 36.50, 52.64, 36.0],
    [35.0, 41.44, 57.75, 42.4],
    [36.0, 47.16, 63.53, 52.0],
    [38.0, 61.55, 77.50, 80.0],
    [40.0, 81.27, 95.66, 100.4],
    [42.0, 108.75, 119.67, 180.0],
    [44.0, 147.74, 151.95, 257.0],
    [45.0, 173.29, 172.29, 297.5],
    [46.0, 204.19, 196.22, 420.0],
    [48.0, 287.85, 258.29, 780.1],
    [50.0, 415.15, 347.51, 1153.2],
];

fn terzaghi_strip() -> Case {
    let mut case = base();
    case.footing.length = 10.0 * case.footing.width;
    case
}

#[test]
fn terzaghi_factors_match_table_4_1() {
    let mut case = terzaghi_strip();
    for row in TABLE_4_1 {
        case.soil.friction_angle = rad(row[0]);
        let f = Terzaghi.capacity(&case).unwrap().factors.bearing;
        // Closed form written here: N_q = a²/(2cos²(45° + φ/2)), a = e^{(3π/4 − φ/2)tanφ}.
        let phi = rad(row[0]);
        let a = math::exp((0.75 * PI - phi / 2.0) * math::tan(phi));
        let c = math::cos(PI / 4.0 + phi / 2.0);
        rel(f.overburden, a * a / (2.0 * c * c), 1e-12, "Terzaghi Nq");
        close(f.overburden, row[1], 0.005 + 1e-12, "Nq table");
        if row[0] == 0.0 {
            // The table prints 5.70 for 1.5π + 1 = 5.712.
            close(f.cohesion, 5.70, 0.015, "Nc at 0");
        } else {
            close(f.cohesion, row[2], 0.005 + 1e-12, "Nc table");
        }
        close(f.weight, row[3], 1e-12, "Nγ table node");
    }
    // Linear interpolation between nodes.
    case.soil.friction_angle = rad(31.0);
    let ny = |c: &Case| Terzaghi.capacity(c).unwrap().factors.bearing.weight;
    close(ny(&case), (19.7 + 27.9) / 2.0, 1e-9, "Nγ 31°");
    case.soil.friction_angle = rad(34.25);
    close(ny(&case), 36.0 + 0.25 * (42.4 - 36.0), 1e-9, "Nγ 34.25°");
    case.soil.friction_angle = MAX_FRICTION_ANGLE;
    close(ny(&case), 1153.2, 1e-9, "Nγ 50°");
}

#[test]
fn terzaghi_shapes_strip_and_square() {
    let case = terzaghi_strip();
    let r = Terzaghi.capacity(&case).unwrap();
    let (s, f) = (&case.soil, &r.factors);
    assert_eq!(f.shape, f.depth);
    let expected = s.cohesion * f.bearing.cohesion
        + s.overburden * f.bearing.overburden
        + 0.5 * s.unit_weight * case.footing.width * f.bearing.weight;
    rel(r.ultimate, expected, 1e-14, "strip");
    let mut square = case;
    square.footing.length = square.footing.width;
    let q = Terzaghi.capacity(&square).unwrap();
    assert_eq!(
        (
            q.factors.shape.cohesion,
            q.factors.shape.overburden,
            q.factors.shape.weight
        ),
        (1.3, 1.0, 0.8)
    );
    rel(q.cohesion_term, 1.3 * r.cohesion_term, 1e-14, "square c");
    rel(q.weight_term, 0.8 * r.weight_term, 1e-14, "square γ");
    assert_eq!(q.overburden_term, r.overburden_term);
}

#[test]
fn usace_example_4_5a_wall_footing_on_clay() {
    // Source: B = 3 ft, D = 0, c = 1.4 ksf, φ = 0, γ = 120 pcf. Terzaghi qu = 8 ksf with
    // Nc = 5.7; Meyerhof qu = 7.196 ksf (= 5.14 × 1.4).
    let case = Case {
        footing: Footing {
            width: 3.0 * FT,
            length: 3e5 * FT,
            full_width: 3.0 * FT,
            depth: 0.0,
            base_tilt: 0.0,
            ground_slope: 0.0,
        },
        soil: Soil {
            cohesion: 1.4 * KSF,
            friction_angle: 0.0,
            unit_weight: 0.120 * KCF,
            overburden: 0.0,
            base_adhesion: 1.4 * KSF,
        },
        load: Load {
            vertical: 12.0 * 3e5 * KIP,
            along_width: 0.0,
            along_length: 0.0,
        },
    };
    let t = Terzaghi.capacity(&case).unwrap();
    // 5.7 is 1.5π + 1 = 5.712 rounded; 8 is 5.7 × 1.4 = 7.98 rounded.
    close(t.ultimate / KSF, 5.7 * 1.4, 0.0125 * 1.4, "Terzaghi");
    close(t.ultimate / KSF, 8.0, 0.05, "Terzaghi rounded");
    assert_eq!(t.weight_term, 0.0);
    let m = Meyerhof.capacity(&case).unwrap();
    // 5.14 is π + 2 rounded: 1.4 × (π + 2 − 5.14) = 0.0022 ksf; L'/B' = 1e5 adds 3e-6.
    close(m.ultimate / KSF, 7.196, 0.0025, "Meyerhof");
}

fn example_b() -> Case {
    // Source §4-5b: B = 3 ft, W = 6 ft, D = 2 ft, φ' = 30°, c = 0, γ'H = 0.08 kip/ft³
    // (rounded by the source from Eq 1-6), σ'D = 0.24 ksf, Q = 10 kips, T = 2 kips along B.
    Case {
        footing: Footing {
            width: 3.0 * FT,
            length: 6.0 * FT,
            full_width: 3.0 * FT,
            depth: 2.0 * FT,
            base_tilt: 0.0,
            ground_slope: 0.0,
        },
        soil: Soil {
            cohesion: 0.0,
            friction_angle: rad(30.0),
            unit_weight: 0.08 * KCF,
            overburden: 0.24 * KSF,
            base_adhesion: 0.0,
        },
        load: Load {
            vertical: 10.0 * KIP,
            along_width: 2.0 * KIP,
            along_length: 0.0,
        },
    }
}

/// Product of the five factors of one term.
fn zeta(f: &Factors, pick: fn(&PerTerm) -> f64) -> f64 {
    [f.shape, f.depth, f.inclination, f.base, f.ground]
        .iter()
        .map(pick)
        .product()
}

fn weight(t: &PerTerm) -> f64 {
    t.weight
}

fn overburden(t: &PerTerm) -> f64 {
    t.overburden
}

#[test]
fn usace_example_4_5b_meyerhof() {
    let r = Meyerhof.capacity(&example_b()).unwrap();
    let f = &r.factors;
    // Source values; a 3-digit factor is good to ±0.0005.
    close(f.bearing.overburden, 18.40, 0.005, "Nq");
    close(f.bearing.weight, 15.67, 0.005, "Nγ");
    close(f.shape.weight, 1.15, 1e-12, "ζγs");
    assert_eq!(f.shape.overburden, f.shape.weight);
    close(f.depth.weight, 1.115, 0.0005, "ζγd");
    // The source takes θ = cos⁻¹(10/10.2) = 11.4° with R rounded to 10.2; the exact
    // θ = atan(2/10) = 11.31° (hand) gives slightly larger inclination factors.
    let theta = math::atan(0.2);
    let source_theta = rad(11.4);
    close(
        f.inclination.weight,
        math::powi(1.0 - theta / rad(30.0), 2),
        1e-12,
        "ζγi",
    );
    close(
        math::powi(1.0 - source_theta / rad(30.0), 2),
        0.384,
        0.0005,
        "source ζγi",
    );
    close(
        f.inclination.overburden,
        math::powi(1.0 - theta / rad(90.0), 2),
        1e-12,
        "ζqi",
    );
    close(
        math::powi(1.0 - source_theta / rad(90.0), 2),
        0.763,
        0.0005,
        "source ζqi",
    );
    // qu: source 5.25 ksf. The θ rounding lowers ζγi by 1% and ζqi by 0.2%, and the
    // source prints ζγ = 0.49 and ζq = 0.98 (±1%, ±0.5%): 0.5% of qu covers them.
    rel(r.ultimate / KSF, 5.25, 0.005, "Meyerhof qu");
    close(r.weight_term / KSF, 0.92, 0.02, "weight term");
    close(r.overburden_term / KSF, 4.33, 0.03, "overburden term");
}

#[test]
fn usace_example_4_5b_hansen() {
    let r = Hansen.capacity(&example_b()).unwrap();
    let f = &r.factors;
    close(f.bearing.weight, 15.07, 0.005, "Nγ");
    close(f.shape.weight, 0.80, 1e-12, "ζγs");
    close(f.inclination.weight, 0.47, 0.005, "ζγi");
    close(zeta(f, weight), 0.376, 0.0005, "ζγ");
    close(f.shape.overburden, 1.289, 0.0005, "ζqs");
    close(f.inclination.overburden, 0.59, 0.005, "ζqi");
    close(f.depth.overburden, 1.192, 0.0005, "ζqd");
    close(zeta(f, overburden), 0.907, 0.0005, "ζq");
    close(r.weight_term / KSF, 0.68, 0.005, "weight term");
    close(r.overburden_term / KSF, 4.01, 0.005, "overburden term");
    close(r.ultimate / KSF, 4.69, 0.005, "Hansen qu");
}

#[test]
fn usace_example_4_5b_vesic() {
    let r = Vesic.capacity(&example_b()).unwrap();
    let f = &r.factors;
    close(f.bearing.weight, 22.40, 0.005, "Nγ");
    // m = (2 + 0.5)/(1 + 0.5) = 5/3; the source rounds it to 1.67, and its 0.551 and
    // 0.689 are 0.8^2.67 and 0.8^1.67. Ours use 5/3 (0.5515 and 0.6894).
    close(math::powf(0.8, 2.67), 0.551, 0.0005, "source ζγi");
    close(math::powf(0.8, 1.67), 0.689, 0.0005, "source ζqi");
    close(
        f.inclination.weight,
        math::powf(0.8, 8.0 / 3.0),
        1e-12,
        "ζγi",
    );
    close(
        f.inclination.overburden,
        math::powf(0.8, 5.0 / 3.0),
        1e-12,
        "ζqi",
    );
    close(f.inclination.overburden, 0.689, 0.0005, "ζqi rounded");
    close(zeta(f, weight), 0.441, 0.0005, "ζγ");
    // The source multiplies factors rounded to 3 digits: ±0.15%.
    rel(zeta(f, overburden), 1.058, 0.0015, "ζq");
    close(r.weight_term / KSF, 1.19, 0.005, "weight term");
    close(r.overburden_term / KSF, 4.67, 0.01, "overburden term");
    close(r.ultimate / KSF, 5.86, 0.005, "Vesic qu");
}

fn example_c() -> Case {
    // Source §4-5c: B = 3 ft, W = 5 ft, B' = 2 ft, W' = 3 ft, average D = 2.26 ft,
    // φ' = 26°, c = 0, γ'H = 0.081 kip/ft³, σ'D = 0.27 ksf, δ = 5°, β = 15°, Q = 10 kips.
    Case {
        footing: Footing {
            width: 2.0 * FT,
            length: 3.0 * FT,
            full_width: 3.0 * FT,
            depth: 2.26 * FT,
            base_tilt: rad(5.0),
            ground_slope: rad(15.0),
        },
        soil: Soil {
            cohesion: 0.0,
            friction_angle: rad(26.0),
            unit_weight: 0.081 * KCF,
            overburden: 0.27 * KSF,
            base_adhesion: 0.0,
        },
        load: Load {
            vertical: 10.0 * KIP,
            along_width: 0.0,
            along_length: 0.0,
        },
    }
}

#[test]
#[allow(clippy::approx_constant)] // 0.318 is the source's ζγ, not 1/π.
fn usace_example_4_5c_hansen() {
    let r = Hansen.capacity(&example_c()).unwrap();
    let f = &r.factors;
    close(f.bearing.overburden, 11.85, 0.005, "Nq");
    close(f.bearing.weight, 7.94, 0.005, "Nγ");
    close(f.shape.weight, 0.733, 0.0005, "ζγs");
    close(f.ground.weight, 0.487, 0.0005, "ζγβ");
    // The source writes 0.047δ° and 0.035δ° for 2.7δ and 2δ in rad (0.0471, 0.0349 per
    // degree); 0.892 is e^{−0.047·5·tan26°} = 0.8917. Ours is 0.8914.
    close(f.base.weight, 0.892, 0.0006, "ζγδ");
    close(f.base.overburden, 0.918, 0.0005, "ζqδ");
    close(zeta(f, weight), 0.318, 0.0005, "ζγ");
    close(f.shape.overburden, 1.325, 0.0005, "ζqs");
    // k = D/B = 2.26/3 with the full width (source).
    close(f.depth.overburden, 1.232, 0.0005, "ζqd");
    close(zeta(f, overburden), 0.730, 0.0005, "ζq");
    close(r.weight_term / KSF, 0.205, 0.0005, "weight term");
    close(r.overburden_term / KSF, 2.335, 0.003, "overburden term");
    // Source 2.54 in the text (2.55 in its summary table).
    close(r.ultimate / KSF, 2.54, 0.005, "Hansen qu");
}

#[test]
fn usace_example_4_5c_vesic() {
    let r = Vesic.capacity(&example_c()).unwrap();
    let f = &r.factors;
    close(f.bearing.weight, 12.54, 0.005, "Nγ");
    close(f.ground.weight, 0.536, 0.0005, "ζγβ");
    assert_eq!(f.ground.overburden, f.ground.weight);
    // The source writes (1 − 0.017δ°·tanφ)² for Vesic's (1 − δ·tanφ)², δ in rad; 0.017
    // is π/180 = 0.01745 rounded. Its 0.919 is reproduced with 0.017:
    let tan26 = math::tan(rad(26.0));
    let source_tilt = math::powi(1.0 - 0.017 * 5.0 * tan26, 2);
    close(source_tilt, 0.919, 0.0005, "source ζδ");
    close(
        f.base.weight,
        math::powi(1.0 - rad(5.0) * tan26, 2),
        1e-12,
        "ζδ",
    );
    // The tilt multiplies both terms (c = 0), so the source's qu is ours times this ratio.
    let ratio = source_tilt / f.base.weight;
    close(zeta(f, weight) * ratio, 0.361, 0.0005, "ζγ");
    close(zeta(f, overburden) * ratio, 0.804, 0.0005, "ζq");
    // Source 2.94 in the text; its summary table prints 3.94, an apparent misprint: its net
    // value 2.67 = 2.94 − 0.27.
    close(r.ultimate * ratio / KSF, 2.94, 0.005, "Vesic qu");
    rel(r.ultimate / KSF, 2.94, 0.003, "Vesic qu with exact π/180");
}

#[test]
fn cbear_example_5_vesic_tilt_and_slope() {
    // Source: CBEAR users manual, Appendix B, Example 5 (Vesic 1975, Table 3): φ = 28°,
    // tanα = tanω = 0.25. Printed: ζqt = ζγt = 0.756, ζct = 0.738, ζqg = ζγg = 0.562,
    // ζcg = 0.530 (0.7387, 0.7565, 0.5306 and 0.5625 on its output screen).
    let mut case = base();
    case.soil.friction_angle = rad(28.0);
    case.footing.base_tilt = math::atan(0.25);
    case.footing.ground_slope = math::atan(0.25);
    let f = Vesic.capacity(&case).unwrap().factors;
    // One unit of the fourth digit: the screen rounds, and the text takes α = 0.245 rad.
    close(f.base.overburden, 0.7565, 1e-4, "ζqδ");
    assert_eq!(f.base.weight, f.base.overburden);
    close(f.base.cohesion, 0.7387, 1e-4, "ζcδ");
    close(f.ground.overburden, 0.5625, 1e-12, "ζqβ");
    close(f.ground.cohesion, 0.5306, 1e-4, "ζcβ");
}

#[test]
fn water_table_unit_weight() {
    // Source §4-5b: γH = 0.130, γw = 0.0625 kip/ft³, B = 3 ft, φ = 30°, water 1 ft below
    // the base: γ'H = 0.0675 + (1/5.2)·0.0625 = 0.08 kip/ft³ (rounded).
    let g = weight_unit_weight(0.130 * KCF, 0.0625 * KCF, 3.0 * FT, rad(30.0), FT).unwrap();
    let h = 3.0 * math::tan(rad(60.0));
    rel(g / KCF, 0.0675 + 1.0 / h * 0.0625, 1e-12, "Eq 1-6");
    close(g / KCF, 0.08, 0.005, "source 0.08");
    // §4-5c reuses H = 3 × 1.73 = 5.2 ft (tan 60°) although φ = 26°, where
    // tan 58° = 1.60 and H = 4.80 ft: its 0.081 is the φ = 30° value.
    let dw = 3.39 - 2.26;
    let at30 = weight_unit_weight(0.130 * KCF, 0.0625 * KCF, 3.0 * FT, rad(30.0), dw * FT);
    close(at30.unwrap() / KCF, 0.081, 0.0005, "source 0.081");
    let at26 = weight_unit_weight(0.130 * KCF, 0.0625 * KCF, 3.0 * FT, rad(26.0), dw * FT);
    let h26 = 3.0 * math::tan(rad(58.0));
    rel(
        at26.unwrap() / KCF,
        0.0675 + dw / h26 * 0.0625,
        1e-12,
        "φ = 26°",
    );
    // The rule is continuous: submerged at the base and above it, moist from H down.
    let (gamma, gw, b, phi) = (19e3, 9.81e3, 1.6, rad(33.0));
    let depth_h = b * math::tan(PI / 4.0 + phi / 2.0);
    let at = |dw: f64| weight_unit_weight(gamma, gw, b, phi, dw).unwrap();
    assert_eq!(at(-0.4), gamma - gw);
    assert_eq!(at(0.0), gamma - gw);
    close(at(1e-9), gamma - gw, 1e-5, "just below the base");
    close(at(depth_h * (1.0 - 1e-12)), gamma, 1e-6, "just above H");
    assert_eq!(at(depth_h), gamma);
    assert_eq!(at(5.0 * depth_h), gamma);
    rel(
        at(0.25 * depth_h),
        gamma - 0.75 * gw,
        1e-12,
        "a quarter of H",
    );
}

#[test]
fn strip_limit() {
    let mut case = base();
    case.footing.length = 1e7 * case.footing.width;
    case.load.vertical *= 1e7;
    let (s, f) = (case.soil, case.footing);
    let (nq, nc) = prandtl(s.friction_angle);
    let tan = math::tan(s.friction_angle);
    let k = f.depth / f.full_width;
    let d_q = 1.0 + 2.0 * tan * math::powi(1.0 - math::sin(s.friction_angle), 2) * k;
    let half_b = 0.5 * s.unit_weight * f.width;
    // Strip by hand: shape factors 1; depth factors of each method.
    let hansen = s.cohesion * nc * (1.0 + 0.4 * k)
        + s.overburden * nq * d_q
        + half_b * 1.5 * (nq - 1.0) * tan;
    let vesic = hansen - half_b * 1.5 * (nq - 1.0) * tan + half_b * 2.0 * (nq + 1.0) * tan;
    let root = math::tan(PI / 4.0 + s.friction_angle / 2.0);
    let meyerhof = s.cohesion * nc * (1.0 + 0.2 * root * k)
        + (s.overburden * nq + half_b * (nq - 1.0) * math::tan(1.4 * s.friction_angle))
            * (1.0 + 0.1 * root * k);
    for (m, q) in [
        (&Meyerhof as &dyn Method, meyerhof),
        (&Hansen, hansen),
        (&Vesic, vesic),
    ] {
        let r = m.capacity(&case).unwrap();
        rel(r.ultimate, q, 1e-6, m.name());
        for v in [
            r.factors.shape.cohesion,
            r.factors.shape.overburden,
            r.factors.shape.weight,
        ] {
            close(v, 1.0, 1e-6, "shape → 1");
        }
    }
}

#[test]
fn load_inclination_both_sides_and_both_axes() {
    let t = 150e3;
    let along = |b: f64, l: f64| {
        let mut c = base();
        c.load.along_width = b;
        c.load.along_length = l;
        c
    };
    let cases = [along(t, 0.0), along(-t, 0.0), along(0.0, t), along(0.0, -t)];
    let q = |m: &dyn Method, c: &Case| m.capacity(c).unwrap();
    let vertical = base().load.vertical;
    let (s, f) = (base().soil, base().footing);
    let tan = math::tan(s.friction_angle);
    let (nq, _) = prandtl(s.friction_angle);
    let chi = t / (vertical + f.width * f.length * s.base_adhesion / tan);

    // Meyerhof: θ = atan(T/Q) in any direction.
    let theta = math::atan(t / vertical);
    let m0 = q(&Meyerhof, &cases[0]);
    for c in &cases[1..] {
        assert_eq!(q(&Meyerhof, c).ultimate, m0.ultimate);
    }
    rel(
        m0.factors.inclination.overburden,
        math::powi(1.0 - theta / (PI / 2.0), 2),
        1e-14,
        "ζqi",
    );
    rel(
        m0.factors.inclination.weight,
        math::powi(1.0 - theta / s.friction_angle, 2),
        1e-14,
        "ζγi",
    );

    // Hansen: along B, either sign on a level base.
    let h0 = q(&Hansen, &cases[0]);
    assert_eq!(q(&Hansen, &cases[1]).ultimate, h0.ultimate);
    let i_q = math::powi(1.0 - 0.5 * chi, 5);
    rel(h0.factors.inclination.overburden, i_q, 1e-14, "Hansen ζqi");
    rel(
        h0.factors.inclination.weight,
        math::powi(1.0 - 0.7 * chi, 5),
        1e-14,
        "Hansen ζγi",
    );
    rel(
        h0.factors.inclination.cohesion,
        i_q - (1.0 - i_q) / (nq - 1.0),
        1e-13,
        "ζci",
    );
    for c in &cases[2..] {
        rejects(
            Hansen.capacity(c),
            &["Hansen", "Meyerhof", "Vesic", "length"],
        );
    }

    // Vesic: m_B along B, m_L along L, either sign; m mixes them by cos²θ, sin²θ.
    let r = f.width / f.length;
    let (m_b, m_l) = ((2.0 + r) / (1.0 + r), (2.0 + 1.0 / r) / (1.0 + 1.0 / r));
    let v = |c: &Case| q(&Vesic, c).factors.inclination;
    for (c, m) in [(0, m_b), (1, m_b), (2, m_l), (3, m_l)] {
        let i = v(&cases[c]);
        rel(i.overburden, math::powf(1.0 - chi, m), 1e-13, "Vesic ζqi");
        rel(i.weight, math::powf(1.0 - chi, m + 1.0), 1e-13, "Vesic ζγi");
    }
    let (sin30, cos30) = (0.5, math::sqrt(3.0) / 2.0);
    let oblique = v(&along(-t * cos30, t * sin30));
    let m = 0.75 * m_b + 0.25 * m_l;
    rel(
        oblique.overburden,
        math::powf(1.0 - chi, m),
        1e-12,
        "Vesic oblique",
    );
}

#[test]
fn hansen_undrained_adds_cohesion_corrections() {
    let mut case = base();
    case.soil.friction_angle = 0.0;
    case.footing.base_tilt = rad(7.0);
    case.footing.ground_slope = rad(12.0);
    case.load.along_width = 0.4 * case.footing.width * case.footing.length * 8e3;
    let r = Hansen.capacity(&case).unwrap();
    assert_eq!(r.combination, Combination::Sum);
    let (f, s) = (case.footing, case.soil);
    let i_c = 0.5 - 0.5 * math::sqrt(1.0 - 0.4);
    let sum = 1.0 + 0.2 * f.width / f.length + 0.4 * f.depth / f.full_width
        - i_c
        - 2.0 * rad(7.0) / (PI + 2.0)
        - 2.0 * rad(12.0) / (PI + 2.0);
    rel(
        r.cohesion_term,
        s.cohesion * (PI + 2.0) * sum,
        1e-14,
        "c term",
    );
    let g = math::powi(1.0 - 0.5 * math::tan(rad(12.0)), 5);
    rel(r.overburden_term, s.overburden * g, 1e-14, "q term");
    assert_eq!(r.weight_term, 0.0);
    rel(
        r.ultimate,
        r.cohesion_term + r.overburden_term,
        1e-15,
        "sum",
    );
    // b'c = δ°/147.3° and g'c = β°/147.3° (source's 147 and 147.3).
    close(1.0 - r.factors.base.cohesion, 7.0 / 147.3, 2e-5, "b'c");
    close(1.0 - r.factors.ground.cohesion, 12.0 / 147.3, 2e-5, "g'c");
}

#[test]
fn vesic_undrained_slope_weight_term_and_continuity() {
    let mut case = base();
    case.soil.friction_angle = 0.0;
    case.footing.ground_slope = rad(20.0);
    case.load.along_width = 24e3;
    case.load.along_length = 10e3;
    let r = Vesic.capacity(&case).unwrap();
    let (f, s) = (case.footing, case.soil);
    let g = math::powi(1.0 - math::tan(rad(20.0)), 2);
    // Nγ = −2 sinβ at φ = 0 (source Table 4-6).
    rel(
        r.factors.bearing.weight,
        -2.0 * math::sin(rad(20.0)),
        1e-15,
        "Nγ",
    );
    rel(
        r.weight_term,
        0.5 * s.unit_weight * f.width * (-2.0 * math::sin(rad(20.0))) * g,
        1e-14,
        "weight",
    );
    let ratio = f.width / f.length;
    let t = math::hypot(24e3, 10e3);
    let m = ((2.0 + ratio) / (1.0 + ratio) * 24e3 * 24e3
        + (2.0 + 1.0 / ratio) / (1.0 + 1.0 / ratio) * 10e3 * 10e3)
        / (t * t);
    let i_c = m * t / (f.width * f.length * s.base_adhesion * (PI + 2.0));
    let sum = 1.0 + 0.2 * ratio + 0.4 * f.depth / f.full_width - i_c - 2.0 * rad(20.0) / (PI + 2.0);
    rel(
        r.cohesion_term,
        s.cohesion * (PI + 2.0) * sum,
        1e-14,
        "c term",
    );

    // Continuity as φ → 0 where it exists: Vesic ζci and both base tilt ζcδ (Δ = O(φ)).
    let mut level = base();
    level.footing.base_tilt = rad(6.0);
    level.load.along_width = 30e3;
    let at = |m: &dyn Method, phi: f64| {
        let mut c = level;
        c.soil.friction_angle = phi;
        m.capacity(&c).unwrap().factors
    };
    let (zero, small) = (at(&Vesic, 0.0), at(&Vesic, 1e-7));
    close(
        small.inclination.cohesion,
        zero.inclination.cohesion,
        1e-5,
        "Vesic ζci",
    );
    close(small.base.cohesion, zero.base.cohesion, 1e-5, "Vesic ζcδ");
    let (zero, small) = (at(&Hansen, 0.0), at(&Hansen, 1e-7));
    close(small.base.cohesion, zero.base.cohesion, 1e-5, "Hansen ζcδ");
    close(
        small.depth.cohesion,
        zero.depth.cohesion,
        1e-15,
        "ζcd = 1 + 0.4k",
    );
    // No continuity for the shape factor: 1 + B'/((π + 2)L') against 1 + 0.2B'/L'.
    let ratio = level.footing.width / level.footing.length;
    close(
        small.shape.cohesion,
        1.0 + ratio / (PI + 2.0),
        1e-6,
        "Hansen ζcs limit",
    );
    close(zero.shape.cohesion, 1.0 + 0.2 * ratio, 1e-15, "s'c");
    // Nor for Hansen's ζci: 1 − 2.5T/((π + 2)B'L'c_a) against 0.5 + 0.5√(1 − T/(B'L'c_a)).
    let x = 30e3 / (level.footing.width * level.footing.length * level.soil.base_adhesion);
    close(
        small.inclination.cohesion,
        1.0 - 2.5 * x / (PI + 2.0),
        1e-5,
        "Hansen ζci limit",
    );
    close(
        zero.inclination.cohesion,
        0.5 + 0.5 * math::sqrt(1.0 - x),
        1e-15,
        "1 − i'c",
    );
}

#[test]
fn meyerhof_interpolates_below_ten_degrees() {
    let mut case = base();
    case.soil.friction_angle = rad(4.0);
    let f = Meyerhof.capacity(&case).unwrap().factors;
    let n10 = math::powi(math::tan(rad(50.0)), 2);
    let (r, d) = (
        case.footing.width / case.footing.length,
        case.footing.depth / case.footing.full_width,
    );
    rel(
        f.shape.overburden,
        1.0 + 0.4 * 0.1 * n10 * r,
        1e-14,
        "ζqs at 4°",
    );
    rel(
        f.depth.weight,
        1.0 + 0.4 * 0.1 * math::sqrt(n10) * d,
        1e-14,
        "ζγd at 4°",
    );
    let n4 = math::powi(math::tan(rad(47.0)), 2);
    rel(f.shape.cohesion, 1.0 + 0.2 * n4 * r, 1e-14, "ζcs at 4°");
    // Both sides of 10°.
    for degrees in [10.0, 10.0 + 1e-9] {
        case.soil.friction_angle = rad(degrees);
        let f = Meyerhof.capacity(&case).unwrap().factors;
        rel(f.shape.weight, 1.0 + 0.1 * n10 * r, 1e-8, "ζγs at 10°");
    }
}

#[test]
fn every_method_rejects_invalid_data() {
    type Edit = fn(&mut Case);
    let edits: [(Edit, &str); 16] = [
        (|c| c.footing.width = 0.0, "width B'"),
        (|c| c.footing.length = 1.6, "length L'"),
        (|c| c.footing.full_width = 1.6, "full width"),
        (|c| c.footing.depth = -0.1, "depth"),
        (|c| c.footing.base_tilt = -0.01, "tilt"),
        (|c| c.footing.ground_slope = -0.01, "slope"),
        (
            |c| {
                c.footing.base_tilt = 0.8;
                c.footing.ground_slope = 0.8;
            },
            "90°",
        ),
        (|c| c.soil.cohesion = -1.0, "cohesion"),
        (|c| c.soil.friction_angle = -1e-9, "friction"),
        (|c| c.soil.friction_angle = rad(50.0) + 1e-9, "50°"),
        (|c| c.soil.unit_weight = -1.0, "unit weight"),
        (|c| c.soil.overburden = -1.0, "overburden"),
        (|c| c.soil.base_adhesion = 12e3 + 1.0, "adhesion"),
        (|c| c.soil.base_adhesion = -1.0, "adhesion"),
        (|c| c.load.vertical = 0.0, "vertical"),
        (|c| c.load.vertical = f64::NAN, "non-finite"),
    ];
    for m in methods() {
        for (edit, what) in edits {
            let mut c = base();
            edit(&mut c);
            let e = error(m.capacity(&c));
            let code = if what == "non-finite" {
                "ENG-E-0008"
            } else {
                "ENG-E-0010"
            };
            assert_eq!(e.code, code, "{} {what}: {}", m.name(), e.message);
            if what != "non-finite" {
                assert!(e.message.contains(what), "{what}: {}", e.message);
            }
        }
        let mut c = base();
        c.footing.depth = f64::INFINITY;
        assert_eq!(error(m.capacity(&c)).code, "ENG-E-0008");
        // Overflow of the result.
        let mut c = terzaghi_strip();
        c.soil.cohesion = 1e308;
        c.soil.base_adhesion = 0.0;
        assert_eq!(error(m.capacity(&c)).code, "ENG-E-0008", "{}", m.name());
    }
    // Both sides of the boundaries: these are accepted.
    let mut c = base();
    c.footing.length = c.footing.width;
    c.footing.full_width = c.footing.width;
    c.soil.base_adhesion = c.soil.cohesion;
    c.soil.friction_angle = MAX_FRICTION_ANGLE;
    for m in [&Meyerhof as &dyn Method, &Hansen, &Vesic] {
        assert!(m.capacity(&c).is_ok(), "{}", m.name());
    }
}

#[test]
fn methods_reject_what_they_do_not_cover() {
    let all = ["Meyerhof", "Hansen", "Vesic"];
    let mut c = terzaghi_strip();
    c.load.along_length = 1.0;
    rejects(Terzaghi.capacity(&c), &all);
    let mut c = terzaghi_strip();
    c.load.along_width = -1.0;
    rejects(Terzaghi.capacity(&c), &all);
    for edit in [
        (|c: &mut Case| c.footing.base_tilt = 0.01) as fn(&mut Case),
        |c| c.footing.ground_slope = 0.01,
    ] {
        let mut c = terzaghi_strip();
        edit(&mut c);
        rejects(Terzaghi.capacity(&c), &["Terzaghi", "Hansen", "Vesic"]);
        rejects(Meyerhof.capacity(&c), &["Meyerhof", "Hansen", "Vesic"]);
        assert!(Hansen.capacity(&c).is_ok());
        assert!(Vesic.capacity(&c).is_ok());
    }
    // Terzaghi: D ≤ B, and strip (L' ≥ 10B') or square only; both sides of each limit.
    let mut c = terzaghi_strip();
    c.footing.depth = c.footing.full_width;
    assert!(Terzaghi.capacity(&c).is_ok());
    c.footing.depth = c.footing.full_width * (1.0 + 1e-12);
    rejects(Terzaghi.capacity(&c), &all);
    let mut c = terzaghi_strip();
    c.footing.length = 10.0 * c.footing.width * (1.0 - 1e-12);
    rejects(Terzaghi.capacity(&c), &all);
    c.footing.length = c.footing.width * (1.0 + 1e-10);
    assert_eq!(Terzaghi.capacity(&c).unwrap().factors.shape.cohesion, 1.3);
    c.footing.length = c.footing.width * (1.0 + 1e-8);
    rejects(Terzaghi.capacity(&c), &all);

    // Hansen: tilt with the load toward −B; Vesic covers it.
    let mut c = base();
    c.footing.base_tilt = 0.05;
    c.load.along_width = -10e3;
    rejects(Hansen.capacity(&c), &["Hansen", "Vesic"]);
    assert!(Vesic.capacity(&c).is_ok());
    c.load.along_width = 10e3;
    assert!(Hansen.capacity(&c).is_ok());

    // Slope not flatter than φ (Hansen, Vesic).
    let mut c = base();
    c.footing.ground_slope = c.soil.friction_angle;
    for m in [&Hansen as &dyn Method, &Vesic] {
        rejects(m.capacity(&c), &["friction angle"]);
    }
    c.footing.ground_slope = c.soil.friction_angle * (1.0 - 1e-12);
    assert!(Hansen.capacity(&c).is_ok() && Vesic.capacity(&c).is_ok());

    // φ = 0: Vesic needs tanβ ≤ 1, Hansen tanβ ≤ 2.
    let mut c = base();
    c.soil.friction_angle = 0.0;
    c.footing.ground_slope = rad(45.0) + 1e-9;
    rejects(Vesic.capacity(&c), &["Vesic", "Hansen"]);
    assert!(Hansen.capacity(&c).is_ok());
    c.footing.ground_slope = math::atan(2.0) + 1e-9;
    rejects(Hansen.capacity(&c), &["Hansen"]);
    c.footing.ground_slope = math::atan(2.0) - 1e-9;
    assert!(Hansen.capacity(&c).is_ok());

    // Vesic: δ·tanφ ≤ 1.
    let mut c = base();
    c.soil.friction_angle = MAX_FRICTION_ANGLE;
    c.footing.base_tilt = 1.0 / math::tan(MAX_FRICTION_ANGLE) + 1e-9;
    rejects(Vesic.capacity(&c), &["Vesic", "Hansen"]);
    assert!(Hansen.capacity(&c).is_ok());

    // Sliding, both sides: T = Q·tanφ + B'L'·c_a.
    let mut c = base();
    let limit = c.load.vertical * math::tan(c.soil.friction_angle)
        + c.footing.width * c.footing.length * c.soil.base_adhesion;
    c.load.along_width = limit * (1.0 - 1e-12);
    assert!(Hansen.capacity(&c).is_ok() && Vesic.capacity(&c).is_ok());
    c.load.along_width = limit * (1.0 + 1e-12);
    for m in [&Hansen as &dyn Method, &Vesic] {
        rejects(m.capacity(&c), &[m.name(), "slides"]);
    }
    assert!(Meyerhof.capacity(&c).is_ok());

    // Vesic: χ = T/(Q + B'L'·c_a·cotφ) > 1 is possible below sliding when φ > 45°.
    let mut c = base();
    c.soil.friction_angle = MAX_FRICTION_ANGLE;
    c.soil.cohesion = 0.0;
    c.soil.base_adhesion = 0.0;
    c.load.along_width = 1.1 * c.load.vertical;
    rejects(Vesic.capacity(&c), &["Vesic", "inclined"]);
    assert!(Hansen.capacity(&c).is_ok());

    // A negative total: Vesic φ = 0 on a slope with little cohesion.
    let mut c = base();
    c.soil.friction_angle = 0.0;
    c.soil.cohesion = 50.0;
    c.soil.base_adhesion = 50.0;
    c.soil.overburden = 0.0;
    c.footing.depth = 0.0;
    c.footing.ground_slope = rad(40.0);
    rejects(Vesic.capacity(&c), &["negative"]);
}

#[test]
fn water_helper_rejects_invalid_data() {
    let ok = weight_unit_weight(19e3, 9.81e3, 1.5, 0.5, 0.3);
    assert!(ok.is_ok());
    let cases = [
        (19e3, 9.81e3, 0.0, 0.5, 0.3, "ENG-E-0010"),
        (19e3, 0.0, 1.5, 0.5, 0.3, "ENG-E-0010"),
        (9e3, 9.81e3, 1.5, 0.5, 0.3, "ENG-E-0010"),
        (19e3, 9.81e3, 1.5, -0.1, 0.3, "ENG-E-0010"),
        (19e3, 9.81e3, 1.5, 0.9, 0.3, "ENG-E-0010"),
        (19e3, 9.81e3, 1.5, 0.5, f64::NAN, "ENG-E-0008"),
    ];
    for (g, w, b, phi, dw, code) in cases {
        assert_eq!(weight_unit_weight(g, w, b, phi, dw).unwrap_err().code, code);
    }
}

#[test]
fn methods_are_interchangeable() {
    let case = terzaghi_strip();
    let names: Vec<&str> = methods().iter().map(|m| m.name()).collect();
    assert_eq!(names, ["Terzaghi", "Meyerhof", "Hansen", "Vesic"]);
    for m in methods() {
        let r = m.capacity(&case).unwrap();
        assert_eq!(r.combination, Combination::Product);
        rel(
            r.ultimate,
            r.cohesion_term + r.overburden_term + r.weight_term,
            1e-15,
            m.name(),
        );
        let f = &r.factors;
        rel(
            r.overburden_term,
            case.soil.overburden * f.bearing.overburden * zeta(f, overburden),
            1e-14,
            "overburden by hand",
        );
    }
}
