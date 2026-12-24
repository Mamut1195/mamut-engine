//! Settlement of shallow footings: stress, elastic and consolidation settlement.
//!
//! Expected values come from closed forms worked by hand, numeric integration written here,
//! limits, and a worked example of FHWA NHI-06-088 (see provenance/ENG-GEO-009.md).
use engine_core::math;
use engine_core::{EngineError, Real};
use engine_geo::consolidation::{
    ConsolidationLayer, ConsolidationOptions, ConsolidationProfile, Drainage, LoadPoint,
};
use engine_geo::settlement::{
    rigid_disc, stress_at, Compressibility, Elastic, Footing, Ground, PointLoad, Preconsolidation,
    SoilLayer,
};
use engine_geo::{Layer, Parameter, Provenance, StratifiedProfile};
use std::f64::consts::{LN_10, PI};

const SOIL: Elastic = Elastic {
    modulus: 25e6,
    poisson: 0.3,
};

fn footing(x: Real, y: Real, width_x: Real, width_y: Real, pressure: Real) -> Footing {
    Footing {
        x,
        y,
        width_x,
        width_y,
        pressure,
    }
}

fn close(actual: Real, expected: Real, tolerance: Real) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs(),
        "actual {actual}, expected {expected}, relative tolerance {tolerance}"
    );
}

fn code<T: std::fmt::Debug>(result: Result<T, EngineError>) -> &'static str {
    result.unwrap_err().code
}

/// ∫∫ f over the footing by five-point Gauss–Legendre on `panels × panels` cells per part.
/// The rectangle is cut at the point's plan position so a peaked integrand peaks on a corner.
fn integrate(f: &dyn Fn(Real, Real) -> Real, area: &Footing, at: [Real; 2]) -> Real {
    const NODES: [Real; 5] = [
        -0.906_179_845_938_664,
        -0.538_469_310_105_683_1,
        0.0,
        0.538_469_310_105_683_1,
        0.906_179_845_938_664,
    ];
    const WEIGHTS: [Real; 5] = [
        0.236_926_885_056_189_1,
        0.478_628_670_499_366_5,
        0.568_888_888_888_888_9,
        0.478_628_670_499_366_5,
        0.236_926_885_056_189_1,
    ];
    let panels = 80;
    let cuts = |a: Real, b: Real, p: Real| {
        if p > a && p < b {
            vec![a, p, b]
        } else {
            vec![a, b]
        }
    };
    let xs = cuts(
        area.x - area.width_x / 2.0,
        area.x + area.width_x / 2.0,
        at[0],
    );
    let ys = cuts(
        area.y - area.width_y / 2.0,
        area.y + area.width_y / 2.0,
        at[1],
    );
    let mut total = 0.0;
    for xp in xs.windows(2) {
        for yp in ys.windows(2) {
            let hx = (xp[1] - xp[0]) / panels as Real;
            let hy = (yp[1] - yp[0]) / panels as Real;
            for i in 0..panels {
                for j in 0..panels {
                    let cx = xp[0] + (i as Real + 0.5) * hx;
                    let cy = yp[0] + (j as Real + 0.5) * hy;
                    for (u, wu) in NODES.iter().zip(WEIGHTS) {
                        for (v, wv) in NODES.iter().zip(WEIGHTS) {
                            let value = f(cx + 0.5 * hx * u, cy + 0.5 * hy * v);
                            total += wu * wv * value * hx * hy / 4.0;
                        }
                    }
                }
            }
        }
    }
    total
}

/// Boussinesq point-load stress integrated numerically over the footing.
fn numeric_stress(f: &Footing, px: Real, py: Real, z: Real) -> Real {
    let kernel = |x: Real, y: Real| {
        let r2 = (x - px) * (x - px) + (y - py) * (y - py) + z * z;
        3.0 * z * z * z / (2.0 * PI * r2 * r2 * math::sqrt(r2))
    };
    f.pressure * integrate(&kernel, f, [px, py])
}

/// Boussinesq point-load displacement integrated numerically over the footing, z > 0.
fn numeric_displacement(f: &Footing, px: Real, py: Real, z: Real, soil: Elastic) -> Real {
    let nu = soil.poisson;
    let kernel = |x: Real, y: Real| {
        let r2 = (x - px) * (x - px) + (y - py) * (y - py) + z * z;
        let r = math::sqrt(r2);
        (1.0 + nu) / (2.0 * PI * soil.modulus * r) * (z * z / r2 + 2.0 * (1.0 - nu))
    };
    f.pressure * integrate(&kernel, f, [px, py])
}

/// `x asinh(y/x) + y asinh(x/y)` for x, y > 0, by logarithms: ∫∫ 1/r over [0,x]×[0,y].
fn surface_corner(x: Real, y: Real) -> Real {
    let r = math::hypot(x, y);
    x * math::ln((y + r) / x) + y * math::ln((x + r) / y)
}

fn measured(value: Real) -> Option<Parameter> {
    Some(Parameter::new(value, Provenance::Measured))
}

/// One soil of unit weight `gamma` kN/m³ (saturated `gamma_sat`), water at `zw` m.
fn profile(depth: Real, gamma: Real, gamma_sat: Real, zw: Real) -> StratifiedProfile {
    StratifiedProfile::new(
        vec![Layer::new(depth, measured(gamma), measured(gamma_sat))],
        measured(zw),
        measured(9.81),
    )
    .unwrap()
}

fn elastic_layer(thickness: Real, soil: Elastic) -> SoilLayer {
    SoilLayer {
        thickness,
        elastic: soil,
        compressibility: None,
    }
}

const CLAY: Compressibility = Compressibility::Indices {
    compression: 0.4,
    recompression: 0.05,
    void_ratio: 1.0,
    preconsolidation: Preconsolidation::Ratio(1.0),
};

// ---------------------------------------------------------------- stress

#[test]
fn square_centre_and_corner_match_hand_values_and_integration() {
    // m = n = 1: corner factor (π/6 + 1/√3) / (2π) = 0.175 22 (hand; Newmark tables 0.1752).
    let corner = (PI / 6.0 + 1.0 / math::sqrt(3.0)) / (2.0 * PI);
    close(corner, 0.175_22, 2e-5);
    let q = 100e3;
    let square = footing(1.0, -2.0, 2.0, 2.0, q);
    close(
        square.stress_at(1.0, -2.0, 1.0).unwrap(),
        4.0 * corner * q,
        1e-14,
    );
    close(square.stress_at(2.0, -1.0, 2.0).unwrap(), corner * q, 1e-14);
    for (x, y, z) in [(1.0, -2.0, 1.0), (2.0, -1.0, 2.0)] {
        close(
            square.stress_at(x, y, z).unwrap(),
            numeric_stress(&square, x, y, z),
            1e-9,
        );
    }
}

#[test]
fn rectangle_centre_and_corner_match_integration() {
    let rectangle = footing(0.4, 0.3, 2.0, 3.5, 180e3);
    for (x, y, z) in [(0.4, 0.3, 1.7), (1.4, 2.05, 0.9), (-0.6, -1.45, 3.0)] {
        close(
            rectangle.stress_at(x, y, z).unwrap(),
            numeric_stress(&rectangle, x, y, z),
            1e-9,
        );
    }
}

/// Corner factor as tables print it: (1/4π)[2mn√V/(V+V1)·(V+1)/V + atan(2mn√V/(V−V1))].
fn table_corner_factor(b: Real, l: Real, z: Real) -> Real {
    let (m, n) = (b / z, l / z);
    let v = m * m + n * n + 1.0;
    let v1 = m * m * n * n;
    let s = 2.0 * m * n * math::sqrt(v);
    (s / (v + v1) * (v + 1.0) / v + math::atan(s / (v - v1))) / (4.0 * PI)
}

#[test]
fn corner_formula_holds_on_both_sides_of_the_branch_change_and_outside() {
    // Corner of a 2 m × 3 m rectangle: m²n² = V where z⁴ + 13 z² − 36 = 0, z = 1.532 m.
    let q = 1.0;
    let area = footing(1.0, 1.5, 2.0, 3.0, q);
    let branch = math::sqrt((-13.0 + math::sqrt(13.0 * 13.0 + 4.0 * 36.0)) / 2.0);
    close(branch, 1.532, 1e-3);
    for z in [1.0, branch - 0.01, branch + 0.01, 2.5] {
        let exact = area.stress_at(0.0, 0.0, z).unwrap();
        close(exact, numeric_stress(&area, 0.0, 0.0, z), 1e-9);
        let table = table_corner_factor(2.0, 3.0, z);
        // Above the change the printed form loses π/(4π) = 1/4 of the pressure.
        let jump = if z < branch { 0.25 } else { 0.0 };
        assert!((table + jump - exact).abs() < 1e-12, "z = {z}");
    }
    // Inside, off-centre, shallow, where several corner terms are past the branch change.
    close(
        area.stress_at(0.3, 0.4, 0.5).unwrap(),
        numeric_stress(&area, 0.3, 0.4, 0.5),
        1e-9,
    );
    // Outside, beside and diagonal.
    for (x, y, z) in [(-1.5, 1.0, 1.2), (3.1, 4.4, 0.6), (5.0, -2.0, 4.0)] {
        close(
            area.stress_at(x, y, z).unwrap(),
            numeric_stress(&area, x, y, z),
            1e-9,
        );
    }
}

#[test]
fn surface_values_are_the_limits_from_below() {
    let q = 75e3;
    let area = footing(0.0, 0.0, 2.0, 4.0, q);
    assert_eq!(area.stress_at(0.2, -0.7, 0.0).unwrap(), q);
    close(area.stress_at(1.0, 0.5, 0.0).unwrap(), q / 2.0, 1e-15);
    close(area.stress_at(-1.0, 2.0, 0.0).unwrap(), q / 4.0, 1e-15);
    assert_eq!(area.stress_at(1.5, 0.0, 0.0).unwrap(), 0.0);
    // Continuous with a very small depth.
    close(area.stress_at(1.0, 0.5, 1e-9).unwrap(), q / 2.0, 1e-8);
}

#[test]
fn point_load_on_its_axis_and_far_from_a_footing() {
    let load = PointLoad {
        x: 1.0,
        y: 2.0,
        force: 500e3,
    };
    close(
        load.stress_at(1.0, 2.0, 3.0).unwrap(),
        3.0 * 500e3 / (2.0 * PI * 9.0),
        1e-15,
    );
    assert_eq!(load.stress_at(4.0, 2.0, 0.0).unwrap(), 0.0);
    // A 1 m × 2 m footing seen from far away: the difference falls as (size/R)².
    let area = footing(0.0, 0.0, 1.0, 2.0, 200e3);
    let same = PointLoad {
        x: 0.0,
        y: 0.0,
        force: 400e3,
    };
    let gap = |scale: Real| {
        let (x, y, z) = (4.0 * scale, 3.0 * scale, 6.0 * scale);
        let exact = area.stress_at(x, y, z).unwrap();
        (exact - same.stress_at(x, y, z).unwrap()).abs() / exact
    };
    assert!(gap(5.0) < 2e-3);
    let ratio = gap(5.0) / gap(10.0);
    assert!((3.8..4.2).contains(&ratio), "ratio {ratio}");
    assert!(gap(40.0) < 2e-5);
}

#[test]
fn a_rectangle_split_in_two_unequal_parts_gives_the_same() {
    let whole = footing(1.5, 1.0, 3.0, 2.0, 120e3);
    let parts = [
        footing(0.625, 1.0, 1.25, 2.0, 120e3),
        footing(2.125, 1.0, 1.75, 2.0, 120e3),
    ];
    for (x, y, z) in [
        (0.5, 0.5, 0.7),
        (1.25, 1.0, 0.3),
        (1.25, 1.0, 0.0),
        (5.0, -1.0, 2.0),
        (3.0, 2.0, 1.1),
    ] {
        close(
            stress_at(&parts, x, y, z).unwrap(),
            whole.stress_at(x, y, z).unwrap(),
            1e-12,
        );
        let split: Real = parts
            .iter()
            .map(|p| p.displacement_at(x, y, z, SOIL).unwrap())
            .sum();
        close(split, whole.displacement_at(x, y, z, SOIL).unwrap(), 1e-12);
    }
}

// ---------------------------------------------------------------- elastic settlement

#[test]
fn flexible_rectangle_on_a_half_space_matches_closed_forms() {
    let (q, b) = (150e3, 2.0);
    let unit = q * b * (1.0 - 0.09) / SOIL.modulus;
    let square = footing(3.0, 1.0, b, b, q);
    let asinh1 = math::ln(1.0 + math::sqrt(2.0));
    // Centre 4 asinh(1)/π = 1.122, corner 2 asinh(1)/π = 0.561 (classic table values).
    close(4.0 * asinh1 / PI, 1.122, 1e-3);
    close(
        square.displacement_at(3.0, 1.0, 0.0, SOIL).unwrap(),
        4.0 * asinh1 / PI * unit,
        1e-14,
    );
    close(
        square.displacement_at(4.0, 2.0, 0.0, SOIL).unwrap(),
        2.0 * asinh1 / PI * unit,
        1e-14,
    );
    // L = 2B, centre: 4 G(B/2, B) / (π B) = 1.532 (classic 1.53).
    let long = footing(0.0, 0.0, b, 2.0 * b, q);
    let factor = 4.0 * surface_corner(b / 2.0, b) / (PI * b);
    close(factor, 1.53, 3e-3);
    close(
        long.displacement_at(0.0, 0.0, 0.0, SOIL).unwrap(),
        factor * unit,
        1e-14,
    );
    // Outside, 1 m beyond the side: difference of two corner integrals, by hand.
    let outside = q * (1.0 - 0.09) / (PI * SOIL.modulus)
        * 2.0
        * (surface_corner(3.0, 2.0) - surface_corner(1.0, 2.0));
    close(
        long.displacement_at(2.0, 0.0, 0.0, SOIL).unwrap(),
        outside,
        1e-13,
    );
}

#[test]
fn displacement_at_depth_matches_integration() {
    let area = footing(0.0, 0.0, 2.0, 3.0, 100e3);
    for (x, y, z) in [(0.0, 0.0, 0.8), (0.7, -1.2, 2.5), (2.5, 1.0, 1.5)] {
        close(
            area.displacement_at(x, y, z, SOIL).unwrap(),
            numeric_displacement(&area, x, y, z, SOIL),
            1e-8,
        );
    }
}

#[test]
fn layered_settlement_sums_half_space_strains() {
    let q = 100e3;
    let loads = [footing(0.0, 0.0, 2.0, 2.0, q)];
    let deep = profile(20_000.0, 18.0, 20.0, 1.0);
    // A very thick layer tends to the half space; the missing part is w(H) ≈ P(1+ν)(3−2ν)/(2πEH).
    let thick = Ground::new(vec![elastic_layer(10_000.0, SOIL)], &deep, 0.0).unwrap();
    let s = thick.settlement_at(&loads, 0.0, 0.0).unwrap();
    let half_space = loads[0].displacement_at(0.0, 0.0, 0.0, SOIL).unwrap();
    let tail = 4.0 * q * 1.3 * 2.4 / (2.0 * PI * SOIL.modulus * 10_000.0);
    close(s.immediate, half_space - tail, 1e-6);
    assert_eq!(s.consolidation, 0.0);
    // Splitting a layer changes nothing; doubling a layer's modulus halves its part.
    let one = Ground::new(vec![elastic_layer(6.0, SOIL)], &deep, 0.0).unwrap();
    let stiff = Elastic {
        modulus: 2.0 * SOIL.modulus,
        ..SOIL
    };
    let split = Ground::new(
        vec![elastic_layer(1.7, SOIL), elastic_layer(4.3, SOIL)],
        &deep,
        0.0,
    )
    .unwrap();
    let mixed = Ground::new(
        vec![elastic_layer(1.7, SOIL), elastic_layer(4.3, stiff)],
        &deep,
        0.0,
    )
    .unwrap();
    let whole = one.settlement_at(&loads, 0.3, 0.2).unwrap();
    let parts = split.settlement_at(&loads, 0.3, 0.2).unwrap();
    let blend = mixed.settlement_at(&loads, 0.3, 0.2).unwrap();
    close(parts.immediate, whole.immediate, 1e-13);
    close(blend.layers[0].immediate, parts.layers[0].immediate, 1e-15);
    close(
        blend.layers[1].immediate,
        parts.layers[1].immediate / 2.0,
        1e-13,
    );
    close(
        blend.immediate,
        blend.layers[0].immediate + blend.layers[1].immediate,
        1e-15,
    );
    assert_eq!((parts.layers[1].top, parts.layers[1].bottom), (1.7, 6.0));
    // A rigid base reduces the settlement of the half space.
    assert!(whole.immediate < loads[0].displacement_at(0.3, 0.2, 0.0, SOIL).unwrap());
}

#[test]
fn rigid_disc_and_rigid_rectangle_estimate() {
    let (force, radius) = (1e6, 1.5);
    let expected = force * (1.0 - 0.09) / (2.0 * radius * SOIL.modulus);
    close(rigid_disc(force, radius, SOIL).unwrap(), expected, 1e-15);
    // USACE EM 1110-1-1904 writes it q B (1 − ν²) Iw / E with Iw = π/4.
    let q = force / (PI * radius * radius);
    close(
        expected,
        q * 2.0 * radius * 0.91 * (PI / 4.0) / SOIL.modulus,
        1e-14,
    );
    // Rigid square estimate: equal-area disc, (√π/2) q B (1 − ν²)/E.
    let square = footing(0.0, 0.0, 2.0, 2.0, 150e3);
    let unit = 150e3 * 2.0 * 0.91 / SOIL.modulus;
    let rigid = square.rigid_settlement(SOIL).unwrap();
    close(rigid, math::sqrt(PI) / 2.0 * unit, 1e-14);
    assert!(rigid < square.displacement_at(0.0, 0.0, 0.0, SOIL).unwrap());
    assert!(rigid > square.displacement_at(1.0, 1.0, 0.0, SOIL).unwrap());
}

// ---------------------------------------------------------------- consolidation

#[test]
fn consolidation_strain_in_the_three_cases() {
    // Cc = 0.4, Cr = 0.05, 1 + e0 = 2.
    let log2 = math::log10(2.0);
    let normal = CLAY;
    close(normal.strain(100e3, 100e3).unwrap(), 0.2 * log2, 1e-15);
    let over = Compressibility::Indices {
        compression: 0.4,
        recompression: 0.05,
        void_ratio: 1.0,
        preconsolidation: Preconsolidation::Stress(200e3),
    };
    // Below, at, and beyond σ'p = 200 kPa from σ'0 = 50 kPa.
    close(over.strain(50e3, 50e3).unwrap(), 0.025 * log2, 1e-15);
    close(over.strain(50e3, 150e3).unwrap(), 0.025 * 2.0 * log2, 1e-15);
    close(
        over.strain(50e3, 350e3).unwrap(),
        0.025 * 2.0 * log2 + 0.2 * log2,
        1e-15,
    );
    // Both sides of σ'p: continuous, slope Cr/(1+e0) below and Cc/(1+e0) above per decade.
    let at = |stress: Real| over.strain(50e3, stress - 50e3).unwrap();
    let step = 1.0 + 1e-6;
    let below = (at(200e3) - at(200e3 / step)) / math::log10(step);
    let above = (at(200e3 * step) - at(200e3)) / math::log10(step);
    close(below, 0.025, 1e-6);
    close(above, 0.2, 1e-6);
    // An overconsolidation ratio of 4 at σ'0 = 50 kPa is the same soil.
    let ratio = Compressibility::Indices {
        compression: 0.4,
        recompression: 0.05,
        void_ratio: 1.0,
        preconsolidation: Preconsolidation::Ratio(4.0),
    };
    close(
        ratio.strain(50e3, 350e3).unwrap(),
        over.strain(50e3, 350e3).unwrap(),
        1e-15,
    );
    close(
        Compressibility::Volume(1e-7).strain(30e3, 80e3).unwrap(),
        8e-3,
        1e-15,
    );
    assert_eq!(normal.strain(100e3, 0.0).unwrap(), 0.0);
}

#[test]
fn fhwa_example_7_3_wide_embankment_on_normally_consolidated_clay() {
    // FHWA NHI-06-088, Example 7-3 (pp. 7-37 and 7-38): H = 10 ft, Cc = 0.5, e0 = 1.0,
    // p0 = 600 psf at mid-layer, Δp = 2400 psf; printed ΔH = 1.75 ft = 21 in (0.53 m).
    let (foot, psf) = (0.3048, 47.880_258_98);
    let clay = Compressibility::Indices {
        compression: 0.5,
        recompression: 0.05,
        void_ratio: 1.0,
        preconsolidation: Preconsolidation::Ratio(1.0),
    };
    let settlement = 10.0 * foot * clay.strain(600.0 * psf, 2400.0 * psf).unwrap();
    close(settlement, 2.5 * math::log10(5.0) * foot, 1e-14);
    // Printed to 0.01 ft and 0.01 m.
    assert!((settlement / foot - 1.75).abs() < 0.005);
    assert!((settlement - 0.53).abs() < 0.005);
}

/// Wide load q on NC clay from the surface, dry, σ'0 = γz: closed-form integral of
/// Cc/(1+e0) log₁₀(1 + q/(γz)) over [D, D + H], with a = q/γ.
fn wide_load_exact(compression: Real, h: Real, d: Real, a: Real) -> Real {
    let f = |z: Real| {
        let below = if z == 0.0 { 0.0 } else { z * math::ln(z) };
        (z + a) * math::ln(z + a) - below
    };
    compression / 2.0 / LN_10 * (f(d + h) - f(d))
}

#[test]
fn subdivision_converges_and_its_error_estimate_holds() {
    // FHWA Example 7-3 integrated over depth instead of at mid-layer, in SI: γ = 120 pcf.
    let gamma = 120.0 * 0.157_087_463_844_7; // kN/m³
    let q = 2400.0 * 47.880_258_98;
    let h = 10.0 * 0.3048;
    let ground_profile = profile(20.0, gamma, gamma + 1.0, 30.0);
    let clay = Compressibility::Indices {
        compression: 0.5,
        recompression: 0.05,
        void_ratio: 1.0,
        preconsolidation: Preconsolidation::Ratio(1.0),
    };
    let wide = [footing(0.0, 0.0, 1e5, 1e5, q)];
    let a = q / (gamma * 1e3);
    let mut previous = Real::INFINITY;
    for (base, pieces) in [(0.0, 1), (0.0, 2), (0.0, 4), (0.0, 8), (1.0, 1), (1.0, 4)] {
        let layers = vec![
            SoilLayer {
                thickness: h / pieces as Real,
                elastic: SOIL,
                compressibility: Some(clay),
            };
            pieces
        ];
        let ground = Ground::new(layers, &ground_profile, base).unwrap();
        let s = ground.settlement_at(&wide, 0.0, 0.0).unwrap();
        let exact = wide_load_exact(0.5, h, base, a);
        let error = (s.consolidation - exact).abs();
        // The wide load is not quite uniform: Δσ/q = 1 − O(z/B), about 1e-5 here.
        assert!(
            error <= 1.05 * s.error + 1e-5 * exact,
            "error {error}, estimate {}",
            s.error
        );
        if base == 0.0 {
            // First order: twice the sublayers, half the error.
            assert!(error < 0.6 * previous, "error {error}, previous {previous}");
            previous = error;
            assert!(s.layers.iter().all(|l| l.sublayers == 32));
        } else {
            // Away from σ'0 = 0, second order: h² ε''/24 summed, about 1e-4 here.
            assert!(error < 2e-4 * exact, "error {error}");
        }
    }
    // The mid-layer value of the example is 16 % below the integral.
    close(wide_load_exact(0.5, h, 0.0, a) / 0.3048, 2.0733, 1e-4);
}

#[test]
fn sublayer_count_follows_the_narrowest_footing() {
    let ground_profile = profile(30.0, 18.0, 19.0, 2.0);
    let layer = SoilLayer {
        thickness: 9.0,
        elastic: SOIL,
        compressibility: Some(CLAY),
    };
    let ground = Ground::new(vec![layer], &ground_profile, 1.0).unwrap();
    let loads = [
        footing(0.0, 0.0, 1.5, 2.0, 150e3),
        footing(5.0, 0.0, 2.0, 2.0, 150e3),
    ];
    let s = ground.settlement_at(&loads, 0.0, 0.0).unwrap();
    // 8 · 9 / 1.5 = 48 sublayers.
    assert_eq!(s.layers[0].sublayers, 48);
    assert!(s.error < 2e-3 * s.consolidation);
    // Eight thinner layers of the same clay refine it; the estimate covers the change.
    let thin = Ground::new(
        vec![
            SoilLayer {
                thickness: 9.0 / 8.0,
                ..layer
            };
            8
        ],
        &ground_profile,
        1.0,
    )
    .unwrap();
    let fine = thin.settlement_at(&loads, 0.0, 0.0).unwrap();
    assert!((fine.consolidation - s.consolidation).abs() <= s.error);
    assert!(fine.error < 0.1 * s.error);
}

// ---------------------------------------------------------------- footings together

#[test]
fn two_unequal_footings_load_each_other() {
    let ground_profile = profile(40.0, 18.0, 19.5, 1.5);
    let clay = Compressibility::Indices {
        compression: 0.3,
        recompression: 0.04,
        void_ratio: 0.9,
        preconsolidation: Preconsolidation::Ratio(1.5),
    };
    let layers = vec![
        elastic_layer(
            2.0,
            Elastic {
                modulus: 40e6,
                poisson: 0.3,
            },
        ),
        SoilLayer {
            thickness: 6.0,
            elastic: Elastic {
                modulus: 8e6,
                poisson: 0.45,
            },
            compressibility: Some(clay),
        },
        elastic_layer(12.0, SOIL),
    ];
    let ground = Ground::new(layers, &ground_profile, 1.2).unwrap();
    let a = footing(0.0, 0.0, 2.0, 2.0, 150e3);
    let b = footing(4.5, 1.0, 3.0, 1.5, 220e3);
    let both = ground.under_footings(&[a, b]).unwrap();
    let a_alone = ground.settlement_at(&[a], 0.0, 0.0).unwrap();
    let b_on_a = ground.settlement_at(&[b], 0.0, 0.0).unwrap();
    // Elastic: exact superposition. Consolidation: more, but less than the sum (log₁₀ is concave).
    close(
        both[0].immediate,
        a_alone.immediate + b_on_a.immediate,
        1e-12,
    );
    assert!(b_on_a.immediate > 0.0);
    // Consolidation is not linear, so it does not superpose, but B adds to it.
    assert!(both[0].consolidation > a_alone.consolidation + 1e-6);
    // B's surface displacement at A's centre, by hand, bounds its effect on a half space.
    let outer = |x: Real, y: Real| surface_corner(x, y);
    let by_hand = 220e3 * 0.91 / (PI * 25e6)
        * (outer(6.0, 1.75) - outer(3.0, 1.75) - outer(6.0, 0.25) + outer(3.0, 0.25));
    close(
        b.displacement_at(0.0, 0.0, 0.0, SOIL).unwrap(),
        by_hand,
        1e-13,
    );
    // Results per footing: the layers add up and the differential follows.
    for s in &both {
        let sum: Real = s.layers.iter().map(|l| l.immediate + l.consolidation).sum();
        close(s.total, sum, 1e-14);
        assert_eq!(s.layers[0].consolidation, 0.0);
        assert_eq!(s.layers[0].sublayers, 0);
    }
    assert_eq!((both[1].x, both[1].y), (4.5, 1.0));
    let d = both[0].differential(&both[1]).unwrap();
    let distance = math::hypot(4.5, 1.0);
    close(d.distance, distance, 1e-15);
    close(d.settlement, both[0].total - both[1].total, 1e-15);
    close(d.angular_distortion, d.settlement.abs() / distance, 1e-15);
    let back = both[1].differential(&both[0]).unwrap();
    assert_eq!(back.settlement, -d.settlement);
}

#[test]
fn layer_settlement_feeds_the_consolidation_in_time() {
    // A wide load on a layer given by mv: the equivalent mv is mv, and the time solution
    // tends to the same final settlement.
    let mv = 2e-7; // 1/Pa
    let q = 80e3;
    let ground_profile = profile(10.0, 18.0, 20.0, 0.0);
    let layer = SoilLayer {
        thickness: 4.0,
        elastic: SOIL,
        compressibility: Some(Compressibility::Volume(mv)),
    };
    let ground = Ground::new(vec![layer], &ground_profile, 0.0).unwrap();
    let s = ground
        .settlement_at(&[footing(0.0, 0.0, 1e5, 1e5, q)], 0.0, 0.0)
        .unwrap();
    let equivalent = s.layers[0].volume_compressibility(q).unwrap();
    close(equivalent, mv, 1e-4);
    assert!(s.layers[0].error < 1e-12 * s.consolidation);
    let mv_kpa = equivalent * 1e3;
    let k = 1e-9;
    let measured = |v: Real| Some(Parameter::new(v, Provenance::Measured));
    let profile_in_time = ConsolidationProfile::new(
        vec![ConsolidationLayer {
            thickness_m: Parameter::new(4.0, Provenance::Measured),
            cv_m2_s: measured(k / (mv_kpa * 9.81)),
            mv_per_kpa: measured(mv_kpa),
            k_m_s: measured(k),
            elements: 20,
        }],
        measured(9.81),
        Drainage::Double,
    )
    .unwrap();
    let load = |time_s| LoadPoint {
        time_s,
        delta_stress_kpa: measured(q / 1e3),
    };
    let end = 1e10;
    let result = profile_in_time
        .solve(
            &[load(0.0), load(end)],
            &[end],
            ConsolidationOptions {
                theta: 1.0,
                max_step_s: end / 200.0,
            },
        )
        .unwrap();
    close(result.states[0].settlement_m, s.consolidation, 1e-4);
}

// ---------------------------------------------------------------- errors

#[test]
fn every_error() {
    let good = footing(0.0, 0.0, 1.0, 1.0, 1e5);
    let nan = Real::NAN;
    // Footing data.
    assert_eq!(
        code(footing(nan, 0.0, 1.0, 1.0, 1e5).stress_at(0.0, 0.0, 1.0)),
        "ENG-E-0008"
    );
    assert_eq!(
        code(footing(0.0, 0.0, 0.0, 1.0, 1e5).stress_at(0.0, 0.0, 1.0)),
        "ENG-E-0010"
    );
    assert_eq!(
        code(footing(0.0, 0.0, 1.0, -1.0, 1e5).stress_at(0.0, 0.0, 1.0)),
        "ENG-E-0010"
    );
    assert_eq!(
        code(footing(0.0, 0.0, 1.0, 1.0, Real::INFINITY).stress_at(0.0, 0.0, 1.0)),
        "ENG-E-0008"
    );
    // Point of query.
    assert_eq!(code(good.stress_at(0.0, 0.0, -1e-9)), "ENG-E-0010");
    assert_eq!(code(good.stress_at(nan, 0.0, 1.0)), "ENG-E-0008");
    assert_eq!(code(stress_at(&[good], 0.0, 0.0, nan)), "ENG-E-0008");
    // Overflow of the result.
    let huge = footing(0.0, 0.0, 1.0, 1.0, Real::MAX);
    assert_eq!(code(stress_at(&[huge, huge], 0.0, 0.0, 1e-3)), "ENG-E-0008");
    assert_eq!(
        code(huge.displacement_at(0.0, 0.0, 0.0, SOIL)),
        "ENG-E-0008"
    );
    // Point load.
    let load = PointLoad {
        x: 0.0,
        y: 0.0,
        force: 1e5,
    };
    assert_eq!(code(load.stress_at(0.0, 0.0, 0.0)), "ENG-E-0010");
    assert_eq!(code(load.stress_at(0.0, 0.0, -1.0)), "ENG-E-0010");
    assert_eq!(
        code(PointLoad { force: nan, ..load }.stress_at(1.0, 0.0, 1.0)),
        "ENG-E-0008"
    );
    // Elastic soil.
    let bad = |modulus, poisson| Elastic { modulus, poisson };
    assert_eq!(
        code(good.displacement_at(0.0, 0.0, 0.0, bad(0.0, 0.3))),
        "ENG-E-0010"
    );
    assert_eq!(
        code(good.displacement_at(0.0, 0.0, 0.0, bad(nan, 0.3))),
        "ENG-E-0008"
    );
    assert_eq!(
        code(good.displacement_at(0.0, 0.0, 0.0, bad(1e7, 0.51))),
        "ENG-E-0010"
    );
    assert_eq!(
        code(good.displacement_at(0.0, 0.0, 0.0, bad(1e7, -0.1))),
        "ENG-E-0010"
    );
    assert_eq!(code(good.rigid_settlement(bad(1e7, nan))), "ENG-E-0008");
    assert_eq!(code(rigid_disc(1e5, 0.0, SOIL)), "ENG-E-0010");
    assert_eq!(code(rigid_disc(nan, 1.0, SOIL)), "ENG-E-0008");
    // Compressibility.
    let indices =
        |compression, recompression, void_ratio, preconsolidation| Compressibility::Indices {
            compression,
            recompression,
            void_ratio,
            preconsolidation,
        };
    let nc = Preconsolidation::Ratio(1.0);
    assert_eq!(code(CLAY.strain(1e5, -1.0)), "ENG-E-0010");
    assert_eq!(code(CLAY.strain(nan, 1.0)), "ENG-E-0008");
    assert_eq!(code(CLAY.strain(0.0, 1.0)), "ENG-E-0010");
    assert_eq!(
        code(indices(0.0, 0.0, 1.0, nc).strain(1e5, 1.0)),
        "ENG-E-0010"
    );
    assert_eq!(
        code(indices(0.3, 0.0, 1.0, nc).strain(1e5, 1.0)),
        "ENG-E-0010"
    );
    assert_eq!(
        code(indices(0.3, 0.4, 1.0, nc).strain(1e5, 1.0)),
        "ENG-E-0010"
    );
    assert_eq!(
        code(indices(0.3, 0.03, 0.0, nc).strain(1e5, 1.0)),
        "ENG-E-0010"
    );
    assert_eq!(
        code(indices(0.3, 0.03, nan, nc).strain(1e5, 1.0)),
        "ENG-E-0008"
    );
    let ratio = |r| indices(0.3, 0.03, 1.0, Preconsolidation::Ratio(r));
    assert_eq!(code(ratio(0.99).strain(1e5, 1.0)), "ENG-E-0010");
    assert_eq!(code(ratio(nan).strain(1e5, 1.0)), "ENG-E-0008");
    let past = |s| indices(0.3, 0.03, 1.0, Preconsolidation::Stress(s));
    assert_eq!(code(past(0.0).strain(1e5, 1.0)), "ENG-E-0010");
    assert_eq!(code(past(0.99e5).strain(1e5, 1.0)), "ENG-E-0010");
    assert!(past(1e5).strain(1e5, 1.0).is_ok());
    assert_eq!(
        code(Compressibility::Volume(0.0).strain(1e5, 1.0)),
        "ENG-E-0010"
    );
    assert_eq!(
        code(Compressibility::Volume(nan).strain(1e5, 1.0)),
        "ENG-E-0008"
    );
    // Ground.
    let soil_profile = profile(10.0, 18.0, 20.0, 2.0);
    let layer = elastic_layer(4.0, SOIL);
    assert_eq!(
        code(Ground::new(vec![], &soil_profile, 0.0).map(|_| ())),
        "ENG-E-0010"
    );
    assert_eq!(
        code(Ground::new(vec![layer], &soil_profile, -1.0).map(|_| ())),
        "ENG-E-0010"
    );
    assert_eq!(
        code(Ground::new(vec![layer], &soil_profile, nan).map(|_| ())),
        "ENG-E-0008"
    );
    assert_eq!(
        code(Ground::new(vec![layer], &soil_profile, 6.5).map(|_| ())),
        "ENG-E-0010"
    );
    assert!(Ground::new(vec![layer], &soil_profile, 6.0).is_ok());
    assert_eq!(
        code(Ground::new(vec![elastic_layer(0.0, SOIL)], &soil_profile, 0.0).map(|_| ())),
        "ENG-E-0010"
    );
    assert_eq!(
        code(Ground::new(vec![elastic_layer(1.0, bad(1e7, 0.6))], &soil_profile, 0.0).map(|_| ())),
        "ENG-E-0010"
    );
    let ground = Ground::new(vec![layer], &soil_profile, 0.0).unwrap();
    assert_eq!(code(ground.settlement_at(&[], 0.0, 0.0)), "ENG-E-0010");
    assert_eq!(code(ground.settlement_at(&[good], nan, 0.0)), "ENG-E-0008");
    // Unloading a consolidating layer; the message names the layer and depth.
    let clay_layer = SoilLayer {
        compressibility: Some(CLAY),
        ..layer
    };
    let clay_ground = Ground::new(vec![clay_layer], &soil_profile, 0.0).unwrap();
    let error = clay_ground
        .settlement_at(&[footing(0.0, 0.0, 1.0, 1.0, -1e4)], 0.0, 0.0)
        .unwrap_err();
    assert_eq!(error.code, "ENG-E-0010");
    assert!(
        error.message.contains("layer 0 at depth"),
        "{}",
        error.message
    );
    // Differential between coincident points; equivalent mv with no increase.
    let s = ground.settlement_at(&[good], 0.0, 0.0).unwrap();
    assert_eq!(code(s.differential(&s.clone())), "ENG-E-0010");
    assert_eq!(code(s.layers[0].volume_compressibility(0.0)), "ENG-E-0010");
    assert_eq!(code(s.layers[0].volume_compressibility(nan)), "ENG-E-0008");
}

// ---------------------------------------------------------------- many footings

/// Three layers: mv, overconsolidated and crossing σ'p, and not consolidating.
fn three_layers() -> Vec<SoilLayer> {
    vec![
        SoilLayer {
            thickness: 1.5,
            elastic: SOIL,
            compressibility: Some(Compressibility::Volume(1e-7)),
        },
        SoilLayer {
            thickness: 5.0,
            elastic: Elastic {
                modulus: 8e6,
                poisson: 0.45,
            },
            compressibility: Some(Compressibility::Indices {
                compression: 0.3,
                recompression: 0.04,
                void_ratio: 0.9,
                preconsolidation: Preconsolidation::Ratio(1.4),
            }),
        },
        elastic_layer(8.0, SOIL),
    ]
}

/// 9 × 8 footings of two sizes with different pressures; shifted ones share no distances.
fn many_footings(shifted: bool) -> Vec<Footing> {
    (0..72)
        .map(|i| {
            let (column, row) = ((i % 9) as Real, (i / 9) as Real);
            let shift = if shifted {
                0.37 * math::sin(i as Real)
            } else {
                0.0
            };
            let size = if i % 5 == 0 { 2.3 } else { 1.7 };
            footing(
                5.1 * column + shift,
                4.7 * row - 2.0 * shift,
                size,
                1.9 + 0.1 * shift,
                1e3 * (90 + i) as Real,
            )
        })
        .collect()
}

/// Consolidation of a layer by the documented midpoint rule, footing by footing and point by point.
fn plain_consolidation(
    layer: &SoilLayer,
    top: Real,
    n: usize,
    loads: &[Footing],
    at: [Real; 2],
    initial: &dyn Fn(Real) -> Real,
) -> Real {
    let soil = layer.compressibility.unwrap();
    let step = layer.thickness / n as Real;
    let mut total = 0.0;
    for i in 0..n {
        let z = top + (i as Real + 0.5) * step;
        let increase = stress_at(loads, at[0], at[1], z).unwrap();
        total += soil.strain(initial(z), increase).unwrap() * step;
    }
    total
}

#[test]
fn many_footings_equal_the_plain_sums_bit_for_bit() {
    let soil_profile = profile(40.0, 18.0, 19.5, 2.0);
    let ground = Ground::new(three_layers(), &soil_profile, 1.2).unwrap();
    let initial = |z: Real| {
        use engine_geo::StressProfile;
        soil_profile.effective_vertical_stress_at(1.2 + z).unwrap() * 1e3
    };
    for shifted in [false, true] {
        let loads = many_footings(shifted);
        let together = ground.under_footings(&loads).unwrap();
        assert_eq!(together.len(), loads.len());
        for (i, (settlement, own)) in together.iter().zip(&loads).enumerate() {
            assert_eq!((settlement.x, settlement.y), (own.x, own.y));
            if i % 7 != 0 {
                continue;
            }
            let alone = ground.settlement_at(&loads, own.x, own.y).unwrap();
            assert_eq!(*settlement, alone);
            for (layer, found) in three_layers().iter().zip(&settlement.layers) {
                let mut immediate = 0.0;
                for load in &loads {
                    let at = |z| {
                        load.displacement_at(own.x, own.y, z, layer.elastic)
                            .unwrap()
                    };
                    immediate += at(found.top) - at(found.bottom);
                }
                assert_eq!(found.immediate.to_bits(), immediate.to_bits());
                if layer.compressibility.is_some() {
                    let n = found.sublayers;
                    let sum = |n| {
                        plain_consolidation(layer, found.top, n, &loads, [own.x, own.y], &initial)
                    };
                    let (fine, coarse) = (sum(n), sum(n / 2));
                    assert_eq!(found.consolidation.to_bits(), fine.to_bits());
                    assert_eq!(found.error.to_bits(), (fine - coarse).abs().to_bits());
                }
            }
        }
    }
    assert!(ground.under_footings(&[]).unwrap().is_empty());
}

#[test]
fn slope_of_the_strain_on_both_sides_of_the_past_stress() {
    // Cc = 0.4, Cr = 0.05, 1 + e0 = 2, σ'p = 200 kPa: C / (2 ln 10 σ'f).
    let soil = Compressibility::Indices {
        compression: 0.4,
        recompression: 0.05,
        void_ratio: 1.0,
        preconsolidation: Preconsolidation::Stress(200e3),
    };
    let slope = |last: Real| soil.tangent(50e3, last - 50e3).unwrap();
    close(slope(100e3), 0.025 / (LN_10 * 100e3), 1e-14);
    close(slope(199e3), 0.025 / (LN_10 * 199e3), 1e-14);
    close(slope(200e3), 0.2 / (LN_10 * 200e3), 1e-14);
    close(slope(350e3), 0.2 / (LN_10 * 350e3), 1e-14);
    let volume = Compressibility::Volume(3e-7);
    assert_eq!(volume.tangent(30e3, 80e3).unwrap(), 3e-7);
    assert_eq!(code(soil.tangent(50e3, -1.0)), "ENG-E-0010");
    assert_eq!(code(soil.tangent(Real::NAN, 1.0)), "ENG-E-0008");
    assert_eq!(code(volume.tangent(1.0, Real::INFINITY)), "ENG-E-0008");
}

#[test]
fn flexibility_matches_finite_differences_of_the_settlement() {
    let soil_profile = profile(40.0, 18.0, 19.5, 2.0);
    let ground = Ground::new(three_layers(), &soil_profile, 1.2).unwrap();
    // 72 shifted footings are worked out in two blocks: look at rows of both.
    for (loads, rows, columns) in [
        (
            vec![
                footing(0.0, 0.0, 2.0, 1.5, 160e3),
                footing(3.5, 0.6, 1.8, 2.4, 210e3),
                footing(1.0, 4.0, 3.0, 2.0, 120e3),
            ],
            vec![0, 1, 2],
            vec![0, 1, 2],
        ),
        (many_footings(true), vec![3, 70], vec![4, 70]),
    ] {
        let flexibility = ground.flexibility(&loads).unwrap();
        assert_eq!(flexibility.len(), loads.len());
        for &i in &rows {
            assert_eq!(flexibility[i].len(), loads.len());
            for &j in &columns {
                let moved = |force: Real| {
                    let mut loads = loads.clone();
                    loads[j].pressure += force / loads[j].area();
                    let at = ground.settlement_at(&loads, loads[i].x, loads[i].y);
                    at.unwrap().total
                };
                let step = 50.0;
                let slope = (moved(step) - moved(-step)) / (2.0 * step);
                close(flexibility[i][j], slope, 1e-6);
            }
        }
    }
    assert!(ground.flexibility(&[]).unwrap().is_empty());
}

#[test]
fn flexibility_of_elastic_ground_gives_the_whole_settlement() {
    // Linear ground: w = F P, whatever the state.
    let soil_profile = profile(20.0, 18.0, 19.5, 2.0);
    let mut layers = three_layers();
    layers[1].compressibility = None;
    let ground = Ground::new(layers, &soil_profile, 0.0).unwrap();
    let loads = [
        footing(0.0, 0.0, 2.0, 1.5, 160e3),
        footing(3.5, 0.6, 1.8, 2.4, 0.0),
        footing(1.0, 4.0, 3.0, 2.0, 120e3),
    ];
    let flexibility = ground.flexibility(&loads).unwrap();
    let settlements = ground.under_footings(&loads).unwrap();
    for (row, settlement) in flexibility.iter().zip(&settlements) {
        let forces = loads.iter().map(|f| f.pressure * f.area());
        let total: Real = row.iter().zip(forces).map(|(f, p)| f * p).sum();
        close(total, settlement.total, 1e-12);
    }
    // Not symmetric: footings 0 and 1 have different sides.
    assert!((flexibility[0][1] / flexibility[1][0] - 1.0).abs() > 1e-3);
}

#[test]
fn flexibility_converges_in_few_steps_with_a_stiff_beam_on_three_footings() {
    // Continuous beam of two spans L = 6 m, EI = 4e8 N·m²: settlements w change its reactions
    // by −k v (v·w) with v = (1, −2, 1) and k = 3EI / (2L³), by hand.
    let v = [1.0, -2.0, 1.0];
    let k = 1.5 * 4e8 / (6.0 * 6.0 * 6.0);
    let fixed = [600e3, 1700e3, 750e3];
    let soil_profile = profile(40.0, 18.0, 19.5, 2.0);
    let ground = Ground::new(three_layers(), &soil_profile, 1.2).unwrap();
    let sides = [(2.0, 2.0), (3.0, 2.6), (2.2, 2.0)];
    let loads = |forces: [Real; 3]| -> Vec<Footing> {
        (0..3)
            .map(|i| {
                let (a, b) = sides[i];
                footing(6.0 * i as Real, 0.0, a, b, forces[i] / (a * b))
            })
            .collect()
    };
    let bend = |values: &dyn Fn(usize) -> Real| (0..3).map(|i| v[i] * values(i)).sum::<Real>();
    // What the reactions lack to agree with the settlements that they cause.
    let residual = |forces: [Real; 3]| {
        let settlements = ground.under_footings(&loads(forces)).unwrap();
        let bent = bend(&|i| settlements[i].total);
        [0, 1, 2].map(|i| fixed[i] - k * v[i] * bent - forces[i])
    };
    let size = |gap: [Real; 3]| gap.iter().fold(0.0, |m: Real, g| m.max(g.abs()));
    let mut forces = fixed;
    let mut sizes = vec![size(residual(forces))];
    for _ in 0..4 {
        // (I + k v vᵀF) ΔR = gap, by Sherman and Morrison.
        let flexibility = ground.flexibility(&loads(forces)).unwrap();
        let a = [0, 1, 2].map(|j| bend(&|i| flexibility[i][j]));
        let gap = residual(forces);
        let along: Real = (0..3).map(|j| a[j] * gap[j]).sum();
        let factor = 1.0 + k * (0..3).map(|j| a[j] * v[j]).sum::<Real>();
        // Passing the settlements back without the matrix would diverge.
        assert!(factor > 2.0, "factor {factor}");
        forces = [0, 1, 2].map(|i| forces[i] + gap[i] - k * v[i] * along / factor);
        sizes.push(size(residual(forces)));
    }
    assert!(sizes[4] < 1e-3, "{sizes:?}");
}
