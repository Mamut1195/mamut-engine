//! Masonry against closed forms, equilibrium, independent searches, published examples, and
//! tests. ENG-MPO-001 lists the sources.
use engine_core::math;
use engine_core::Real;
use engine_design::masonry::pier::{self, Axial, Ends, Joint, Masonry, Mode, Pier, Reinforcement};

use engine_design::masonry::stiffness::{
    replace_bands, Band, Elastic, Opening, Perforated, PierShare, Wall,
};
use engine_design::masonry::{
    arching, bending, building, floors, infill, mechanism, slender, yield_line,
};
use engine_design::section::{Concrete, Section, Shape, StrainLimits};
use std::f64::consts::{FRAC_PI_2, PI};

#[track_caller]
fn close(value: Real, expected: Real, relative: Real) {
    assert!(
        (value - expected).abs() <= relative * expected.abs().max(1e-300),
        "{value} instead of {expected}"
    );
}

const CRUSHING: StrainLimits = StrainLimits {
    crushing: 0.0035,
    uniform: None,
    steel: None,
};

// ---------------------------------------------------------------- bending without bars

#[test]
fn plain_section_keeps_the_resultant_over_its_block() {
    let (length, thickness, stress, depth) = (2.4, 0.19, 2.5e6, 0.8);
    let wall = Section::new(
        Shape::rectangle(thickness, length).unwrap(),
        Concrete::block(stress, depth).unwrap(),
    );
    let strength = bending::unreinforced(wall, CRUSHING).unwrap();
    for share in [0.001, 0.05, 0.3, 0.79] {
        let n = share * stress * length * thickness;
        let in_plane = strength.moment_strength(-n, [0.0, 1.0]).unwrap().unwrap();
        close(
            in_plane.force[2],
            n / 2.0 * (length - n / (stress * thickness)),
            1e-6,
        );
        let across = strength.moment_strength(-n, [1.0, 0.0]).unwrap().unwrap();
        close(
            across.force[1].abs(),
            n / 2.0 * (thickness - n / (stress * length)),
            1e-6,
        );
    }
    // A resultant inside resists and one outside the wall does not.
    assert!(strength.utilization([-1e4, 0.0, 1e4 * 1.1]).unwrap() < 1.0);
    assert!(strength.utilization([-1e4, 0.0, 1e4 * 1.21]).unwrap() > 1e3);
}

#[test]
fn plain_flanged_wall_leans_on_its_flange_or_on_its_web() {
    // T in plan: flange of 1.2 × 0.2 at the +y end of a web of 2.0 × 0.2.
    let points = vec![
        [0.0, -0.1],
        [2.0, -0.1],
        [2.0, -0.6],
        [2.2, -0.6],
        [2.2, 0.6],
        [2.0, 0.6],
        [2.0, 0.1],
        [0.0, 0.1],
    ];
    let shape = Shape::polygon(points).unwrap();
    let (area, first) = (0.4 + 0.24, 0.4 * 1.0 + 0.24 * 2.1);
    let center = first / area;
    let stress = 2e6;
    let wall = Section::new(shape, Concrete::block(stress, 1.0).unwrap()).centered();
    let strength = bending::unreinforced(wall, CRUSHING).unwrap();
    let n = 120e3;
    // Compression at the flange gives a negative y moment of stress, and Mz positive.
    let flange = strength.strength_toward(-n, 0.0).unwrap().unwrap();
    close(
        flange.force[2],
        n * (2.2 - center - n / (stress * 1.2) / 2.0),
        1e-6,
    );
    let web = strength.strength_toward(-n, PI).unwrap().unwrap();
    close(-web.force[2], n * (center - n / (stress * 0.2) / 2.0), 1e-6);
}

// ---------------------------------------------------------------- slender walls

fn strip(height: Real, eccentricities: [Real; 2]) -> slender::Strip {
    slender::Strip {
        height,
        thickness: 0.2,
        modulus: 1e9,
        eccentricities,
    }
}

#[test]
fn slender_wall_buckles_as_euler_and_deflects_as_the_secant() {
    let bending = 1e9 * math::powi(0.2, 3) / 12.0;
    let euler = PI * PI * bending / 36.0;
    let strength = strip(6.0, [1e-6; 2]).compression_strength(1e12).unwrap();
    assert!(strength < euler);
    close(strength, euler, 0.01);
    // Uncracked, with equal eccentricities: e / cos(kh/2).
    let n = 0.4 * euler;
    let state = strip(6.0, [0.005; 2]).state(n, 0.0).unwrap().unwrap();
    let k = math::sqrt(n / bending);
    close(state.eccentricity, 0.005 / math::cos(k * 3.0), 1e-8);
    close(state.at, 3.0, 1e-9);
    // Opposite eccentricities bend it less than equal ones.
    let bent = |e| strip(6.0, e).compression_strength(1e12).unwrap();
    assert!(bent([-0.03, 0.03]) > bent([0.0, 0.03]) && bent([0.0, 0.03]) > bent([0.03; 2]));
}

#[test]
fn cracked_slender_wall_agrees_with_its_first_integral() {
    // With equal ends the equation has the integral e′²/2 = Φ(m) − Φ(e), so half the height
    // is ∫ de / √(2 (Φ(m) − Φ(e))). With e = m − s² the integral is smooth.
    let (t, modulus, e0) = (0.2, 1e9, 0.05);
    let potential = |e: Real| {
        let core = 6.0 / (modulus * t * t * t) * (t / 6.0) * (t / 6.0);
        if e <= t / 6.0 {
            core * (e / (t / 6.0)) * (e / (t / 6.0))
        } else {
            core + 2.0 / (9.0 * modulus) * (1.0 / (t / 2.0 - e) - 3.0 / t)
        }
    };
    for middle in [0.055, 0.062] {
        // Height over 1/√N for this deflection: N = (half / (h/2))².
        let steps = 20_000;
        let end = math::sqrt(middle - e0);
        let mut half = 0.0;
        for i in 0..steps {
            let s = end * (i as Real + 0.5) / steps as Real;
            let gap = potential(middle) - potential(middle - s * s);
            half += 2.0 * s / math::sqrt(2.0 * gap) * end / steps as Real;
        }
        let wall = strip(4.0, [e0; 2]);
        let n = (half / 2.0) * (half / 2.0);
        let state = wall.state(n, 0.0).unwrap().unwrap();
        close(state.eccentricity, middle, 1e-6);
        close(state.stress, 2.0 * n / (3.0 * (t / 2.0 - middle)), 1e-5);
    }
}

#[test]
fn short_wall_crushes_and_pressure_reaches_its_equilibrium() {
    // Very low wall: only its section counts.
    let low = strip(0.05, [0.02, 0.06]);
    close(
        low.compression_strength(2e6).unwrap(),
        1.5 * 2e6 * 0.04,
        1e-3,
    );
    // Stiff masonry that hardly crushes: the resultant goes from the edge to the edge.
    let stiff = slender::Strip {
        modulus: 1e15,
        ..strip(3.0, [-0.04, -0.02])
    };
    let n = 30e3;
    let pressure = stiff.pressure_strength(n, 1e12).unwrap().unwrap();
    // e(x) is a parabola over the line between the ends; its top is at the edge, 0.1 m.
    let rise = |p: Real| {
        let hump = p * 9.0 / (8.0 * n);
        hump - 0.03 + 0.02 * 0.02 / (16.0 * hump)
    };
    close(rise(pressure), 0.1, 3e-3);
    assert!(strip(3.0, [0.0; 2]).state(1e9, 0.0).unwrap().is_none());
}

// ---------------------------------------------------------------- shear in the plane

const PLAIN: Joint = Joint {
    cohesion: 0.2e6,
    friction: 0.4,
    limit: None,
};

fn masonry(joint: Joint) -> Masonry {
    Masonry {
        joint,
        tension: 0.1e6,
        shape_factor: 1.2,
        crushing: 3e6,
    }
}

#[test]
fn sliding_leaves_the_length_that_its_own_moment_compresses() {
    for (span, n, state) in [(0.4, 300e3, 0), (1.5, 100e3, 1), (9.0, 100e3, 2)] {
        let wall = Pier {
            length: 2.0,
            thickness: 0.2,
            height: span,
            ends: Ends::Span(span),
        };
        let axial = Axial {
            top: n,
            weight: 0.0,
        };
        let v = wall.modes(&axial, &masonry(PLAIN)).unwrap().sliding;
        let e = v * span / n;
        let compressed = match state {
            0 => 2.0,
            1 => 3.0 * (1.0 - e),
            _ => 0.0,
        };
        assert!([e <= 2.0 / 6.0, e > 2.0 / 6.0 && e < 1.0, e >= 1.0][state]);
        close(v, 0.2e6 * 0.2 * compressed + 0.4 * n, 1e-12);
        // A limit of the stress in that length.
        let limited = Joint {
            limit: Some(0.25e6),
            ..PLAIN
        };
        let v = wall.modes(&axial, &masonry(limited)).unwrap().sliding;
        if state == 1 {
            close(v, 0.25e6 * 0.2 * 3.0 * (1.0 - v * span / n), 1e-12);
        }
    }
}

#[test]
fn diagonal_crack_comes_with_the_principal_tension() {
    let wall = Pier {
        length: 1.5,
        thickness: 0.25,
        height: 2.0,
        ends: Ends::Fixed,
    };
    let axial = Axial {
        top: 90e3,
        weight: 20e3,
    };
    let modes = wall.modes(&axial, &masonry(PLAIN)).unwrap();
    let area = 1.5 * 0.25;
    let (sigma, tau) = (100e3 / area, 1.2 * modes.diagonal / area);
    let principal = math::hypot(sigma / 2.0, tau) - sigma / 2.0;
    close(principal, 0.1e6, 1e-12);
}

#[test]
fn bending_modes_balance_the_wall_at_both_ends() {
    let mut wall = Pier {
        length: 1.5,
        thickness: 0.25,
        height: 2.0,
        ends: Ends::Fixed,
    };
    let axial = Axial {
        top: 90e3,
        weight: 20e3,
    };
    let toe = |n: Real| n / 2.0 * (1.5 - n / (3e6 * 0.25));
    let modes = wall.modes(&axial, &masonry(PLAIN)).unwrap();
    close(modes.toe_crushing, (toe(110e3) + toe(90e3)) / 2.0, 1e-12);
    // The α P + 0.5 W rule of NZSEE C8, without its 0.9, fixed and as a cantilever.
    close(modes.rocking, (90e3 + 10e3) * 1.5 / 2.0, 1e-12);
    wall.ends = Ends::Span(2.0);
    let modes = wall.modes(&axial, &masonry(PLAIN)).unwrap();
    close(modes.rocking, (45e3 + 10e3) * 1.5 / 2.0, 1e-12);
    // Little restraint at the top: its smaller compression governs there.
    wall.ends = Ends::Span(1.05);
    let modes = wall.modes(&axial, &masonry(PLAIN)).unwrap();
    close(modes.rocking, 90e3 * 0.75 / 0.95, 1e-12);
}

#[test]
fn slender_walls_rock_and_low_walls_do_not() {
    let mode = |height: Real, crushing: Real| {
        let wall = Pier {
            length: 1.0,
            thickness: 0.2,
            height,
            ends: Ends::Span(height),
        };
        let axial = Axial {
            top: 40e3,
            weight: 0.0,
        };
        let masonry = Masonry {
            crushing,
            shape_factor: pier::shape_factor(height).unwrap(),
            ..masonry(PLAIN)
        };
        wall.modes(&axial, &masonry).unwrap().governing().0
    };
    assert_eq!(mode(8.0, 3e6), Mode::ToeCrushing);
    assert!(matches!(mode(0.3, 30e6), Mode::Sliding | Mode::Diagonal));
    // Without compression a plain wall does nothing in bending or sliding.
    let wall = Pier {
        length: 1.0,
        thickness: 0.2,
        height: 2.0,
        ends: Ends::Fixed,
    };
    let none = Axial {
        top: 0.0,
        weight: 0.0,
    };
    let modes = wall.modes(&none, &masonry(PLAIN)).unwrap();
    assert_eq!([modes.sliding, modes.toe_crushing, modes.rocking], [0.0; 3]);
    // And one crushed by its load does nothing in bending.
    let crushed = Axial {
        top: 0.61e6,
        weight: 0.0,
    };
    let modes = wall.modes(&crushed, &masonry(PLAIN)).unwrap();
    assert_eq!(modes.toe_crushing, 0.0);
}

#[test]
fn confined_wall_adds_the_terms_of_the_caller() {
    let wall = Pier {
        length: 3.0,
        thickness: 0.12,
        height: 2.5,
        ends: Ends::Span(2.5),
    };
    let axial = Axial {
        top: 150e3,
        weight: 0.0,
    };
    let plain = wall.modes(&axial, &masonry(PLAIN)).unwrap();
    let mut added = Reinforcement {
        moments: [300e3, 280e3],
        ties: 12e3,
        horizontal: 30e3,
        dowels: 25e3,
        limit: None,
    };
    let modes = wall.reinforced(&plain, &added).unwrap();
    close(modes.diagonal, plain.diagonal + 42e3, 1e-12);
    close(modes.sliding, plain.sliding + 25e3, 1e-12);
    close(modes.flexure, 120e3, 1e-12);
    added.limit = Some(plain.diagonal + 1e3);
    let modes = wall.reinforced(&plain, &added).unwrap();
    assert_eq!(modes.diagonal, plain.diagonal + 1e3);
}

/// Shear tests gathered by Celano et al. (2021), rows 1-R to 53-R of its table 5, all between
/// fixed ends: length, height, and thickness, mm; interlock; compression, tension, compression
/// strength, and cohesion, MPa; friction; and measured shear, kN. The last value is the shear
/// at which the toe crushes in its table 6, kN.
const TESTS: &str = "\
1000 1350 250 0.83 0.60 0.25 6.20 0.23 0.58 75.0 98.5
1000 2000 250 0.83 0.60 0.25 6.20 0.23 0.58 65.0 66.5
1250 2500 175 2.00 1.00 0.27 24.00 0.60 0.54 75.0 104.0
1250 2500 175 2.00 0.50 0.27 24.00 0.60 0.54 50.0 53.3
1250 2500 175 2.00 2.00 0.27 24.00 0.60 0.54 140.0 197.3
1250 2500 175 2.00 1.00 0.27 24.00 0.60 0.54 100.0 104.0
2500 2600 300 1.52 0.68 0.28 9.50 0.60 0.54 309.0 449.1
2500 2600 300 1.52 0.68 0.28 9.50 0.60 0.54 340.0 449.1
1250 2600 300 1.52 0.50 0.28 9.50 0.60 0.54 86.0 84.6
1250 2600 300 1.52 0.50 0.28 9.50 0.60 0.54 72.0 84.6
1100 2700 102 2.19 0.70 0.21 5.93 0.14 0.43 27.7 27.6
1100 2700 102 2.19 0.40 0.21 5.93 0.14 0.43 15.0 16.8
4000 2700 102 2.19 0.50 0.21 5.93 0.14 0.43 119.0 272.2
4000 2700 102 2.19 0.30 0.21 5.93 0.14 0.43 102.0 170.5
1250 2000 350 1.52 0.50 0.41 9.50 0.69 0.77 130.0 128.3
1250 2000 350 1.52 0.70 0.41 9.50 0.69 0.77 166.0 174.8
1250 2000 350 1.52 1.00 0.41 9.50 0.69 0.77 198.0 239.6
2500 2000 350 1.52 0.50 0.41 9.50 0.69 0.77 401.0 513.0
2500 2000 350 1.52 0.70 0.41 9.50 0.69 0.77 500.0 699.3
1000 1430 280 2.01 1.92 0.23 4.88 0.27 0.40 140.6 201.9
1000 1430 280 2.01 0.96 0.23 4.88 0.27 0.40 92.0 144.5
1020 1510 280 1.97 1.71 0.24 4.89 0.26 0.40 133.7 194.2
1020 1510 280 1.97 0.94 0.24 4.89 0.26 0.40 90.9 140.3
1020 1510 280 1.97 1.37 0.24 4.89 0.26 0.40 118.0 177.2
1010 1420 290 1.99 1.67 0.20 4.51 0.20 0.40 128.7 196.3
1010 1420 290 1.99 0.89 0.20 4.51 0.20 0.40 84.2 142.4
990 1420 290 1.14 1.62 0.26 4.76 0.38 0.40 141.7 194.4
990 1420 290 1.14 1.00 0.26 4.76 0.38 0.40 93.9 150.7
1070 1470 250 0.95 1.96 0.23 5.44 0.33 0.40 131.0 219.9
1070 1470 250 0.95 1.10 0.23 5.44 0.33 0.40 91.6 163.2
2600 1800 250 0.52 1.00 0.10 3.60 0.00 0.66 213.2 632.1
1500 1800 250 0.52 1.00 0.10 3.60 0.00 0.66 99.1 210.4
2600 1800 250 0.52 0.50 0.10 3.60 0.00 0.66 157.4 392.7
1500 1800 250 0.52 0.50 0.10 3.60 0.00 0.66 65.5 130.7
1500 1600 150 1.31 0.64 0.25 6.40 0.26 0.48 91.0 119.1
1500 1600 150 1.31 0.96 0.25 6.40 0.26 0.48 103.0 166.8
1550 1600 150 1.52 0.77 0.26 7.70 0.26 0.48 131.0 153.0
1550 1600 150 1.52 1.16 0.26 7.70 0.26 0.48 148.0 214.5
2700 2600 150 1.31 0.58 0.25 6.40 0.26 0.48 141.0 218.0
2700 2600 150 1.31 0.29 0.25 6.40 0.26 0.48 88.0 115.0
2700 2600 150 1.31 0.42 0.25 6.40 0.26 0.48 181.0 162.9
1800 2600 150 1.31 0.58 0.25 6.40 0.26 0.48 67.0 97.1
3600 2600 150 1.31 0.58 0.25 6.40 0.26 0.48 223.0 387.2
2010 2250 200 1.27 1.06 0.50 5.87 0.27 0.94 187.0 299.1
2010 2250 200 1.27 1.06 0.50 5.87 0.27 0.94 178.0 299.1
2010 2250 200 1.27 1.53 0.50 5.87 0.27 0.94 145.0 380.4
2010 2250 200 1.27 0.53 0.50 5.87 0.27 0.94 135.0 169.6
2010 2250 200 1.27 0.53 0.50 5.87 0.27 0.94 154.0 169.6
1350 2140 350 2.04 0.15 0.60 6.20 0.49 1.04 48.0 43.4
1350 2140 350 2.04 0.45 0.60 6.20 0.49 1.04 119.0 122.7
1350 2140 350 2.04 0.65 0.60 6.20 0.49 1.04 164.0 169.9
2700 2140 350 2.04 0.45 0.60 6.20 0.49 1.04 263.0 490.7
2700 2140 350 2.04 0.65 0.60 6.20 0.49 1.04 341.0 679.4";

#[test]
fn walls_tested_in_shear_and_compression() {
    let mut ratios = Vec::new();
    for row in TESTS.lines() {
        let values: Vec<Real> = row.split(' ').map(|v| v.parse().unwrap()).collect();
        let [length, height, thickness, interlock, sigma, ft, fc, cohesion, friction, shear, toe] =
            values[..]
        else {
            panic!("{row}");
        };
        let (l, t) = (length / 1e3, thickness / 1e3);
        let wall = Pier {
            length: l,
            thickness: t,
            height: height / 1e3,
            ends: Ends::Fixed,
        };
        let joint = Joint {
            cohesion: cohesion * 1e6,
            friction,
            limit: None,
        };
        let masonry = Masonry {
            joint: joint.stepped(interlock).unwrap(),
            tension: ft * 1e6,
            shape_factor: pier::shape_factor(height / length).unwrap(),
            crushing: 0.85 * fc * 1e6,
        };
        let axial = Axial {
            top: sigma * 1e6 * l * t,
            weight: 0.0,
        };
        let modes = wall.modes(&axial, &masonry).unwrap();
        // The table rounds its data: the height over the length has two decimals.
        close(modes.toe_crushing, toe * 1e3, 5e-3);
        ratios.push(modes.governing().1 / (shear * 1e3));
    }
    let count = ratios.len() as Real;
    let mean = ratios.iter().sum::<Real>() / count;
    let spread: Real = ratios.iter().map(|r| (r - mean) * (r - mean)).sum();
    let variation = math::sqrt(spread / (count - 1.0)) / mean;
    assert_eq!(ratios.len(), 53);
    assert!((mean - 0.94).abs() < 0.01 && (variation - 0.23).abs() < 0.01);
}

// ---------------------------------------------------------------- stiffness

/// Moduli for which K / (E t) = 1 / (4 r³ + 3 r) in a cantilever, r = h / l.
const USUAL: Elastic = Elastic {
    young: 1.0,
    shear: 0.4,
};

fn solid(height: Real, length: Real) -> Real {
    Wall::rectangle(height, length, 1.0)
        .unwrap()
        .stiffness(&USUAL, false)
        .unwrap()
}

#[test]
fn walls_with_openings_of_the_canadian_guide() {
    // Chapter 4, example 3, tables 2 and 3: walls X1 and Y1.
    let x1 = Band {
        solid: solid(1.6, 30.0),
        piers: 3.0 * solid(1.6, 6.2) + solid(1.6, 3.0),
    };
    close(replace_bands(solid(4.8, 30.0), &[x1]).unwrap(), 1.709, 1e-3);
    let y1 = Band {
        solid: solid(2.4, 18.0),
        piers: solid(2.4, 8.0) + solid(2.4, 9.0),
    };
    close(replace_bands(solid(4.8, 18.0), &[y1]).unwrap(), 1.070, 2e-3);
}

#[test]
fn piers_joined_by_lintels_reach_their_limits() {
    let masonry = Elastic {
        young: 2e9,
        shear: 0.8e9,
    };
    let pier = |height, length, fixed| {
        let wall = Wall::rectangle(height, length, 0.2).unwrap();
        wall.stiffness(&masonry, fixed).unwrap()
    };
    let wall = |height, head| Perforated {
        length: 9.0,
        height,
        thickness: 0.2,
        openings: vec![Opening {
            from: 1.0,
            to: 7.6,
            sill: 0.0,
            head,
        }],
    };
    // A thin lintel hardly joins them: two cantilevers.
    let weak = wall(3.0, 2.99).joined(&masonry).unwrap();
    close(
        weak.stiffness,
        pier(3.0, 1.0, false) + pier(3.0, 1.4, false),
        1e-3,
    );
    // Without openings, one cantilever.
    let plain = Perforated {
        openings: vec![],
        ..wall(3.0, 2.0)
    };
    close(
        plain.joined(&masonry).unwrap().stiffness,
        pier(3.0, 9.0, false),
        1e-12,
    );
}

#[test]
fn piers_joined_by_lintels_against_plane_stress() {
    // Stiffness, MN/m, with a load spread along the top, from a mesh of quadratic elements of
    // 5 cm with E = 2 GPa and G = 0.8 GPa, written apart for this.
    let masonry = Elastic {
        young: 2e9,
        shear: 0.8e9,
    };
    let door = [1.5, 2.4, 0.0, 2.1];
    type Case<'a> = ([Real; 3], &'a [[Real; 4]], Real);
    let cases: [Case<'_>; 6] = [
        ([4.0, 2.5, 0.15], &[], 105.63),
        ([4.0, 2.5, 0.15], &[door], 40.07),
        (
            [7.0, 2.8, 0.15],
            &[[1.2, 2.1, 0.0, 2.1], [3.9, 5.6, 0.9, 2.2]],
            73.01,
        ),
        (
            [6.0, 2.6, 0.15],
            &[[1.0, 2.0, 1.0, 2.0], [4.0, 5.0, 1.0, 2.0]],
            96.28,
        ),
        ([5.0, 2.6, 0.15], &[[1.0, 4.0, 0.0, 2.2]], 11.32),
        (
            [8.0, 2.8, 0.2],
            &[
                [1.0, 3.0, 0.8, 2.0],
                [4.0, 5.0, 0.0, 2.0],
                [6.0, 7.0, 0.8, 2.0],
            ],
            88.98,
        ),
    ];
    for ([length, height, thickness], holes, mesh) in cases {
        let openings = holes.iter().map(|&[from, to, sill, head]| Opening {
            from,
            to,
            sill,
            head,
        });
        let wall = Perforated {
            length,
            height,
            thickness,
            openings: openings.collect(),
        };
        let ratio = wall.joined(&masonry).unwrap().stiffness / 1e6 / mesh;
        assert!((0.90..1.05).contains(&ratio), "{ratio}");
    }
}

#[test]
fn piers_joined_by_lintels_balance_the_load() {
    let masonry = Elastic {
        young: 1.5e9,
        shear: 0.6e9,
    };
    let wall = Perforated {
        length: 7.0,
        height: 2.8,
        thickness: 0.15,
        openings: vec![
            Opening {
                from: 1.2,
                to: 2.1,
                sill: 0.0,
                head: 2.1,
            },
            Opening {
                from: 3.9,
                to: 5.6,
                sill: 0.9,
                head: 2.2,
            },
        ],
    };
    let joined = wall.joined(&masonry).unwrap();
    let sum = |f: &dyn Fn(&PierShare) -> Real| joined.piers.iter().map(f).sum::<Real>();
    close(sum(&|p| p.shear), 1.0, 1e-9);
    assert!(sum(&|p| p.compression).abs() < 1e-9);
    // Overturning about the base: moments at the base plus the couple of the compressions.
    let base = sum(&|p| p.moments[0] + p.shear * p.between[0] + p.compression * p.center);
    close(base, 2.8, 1e-9);
    for pier in joined.piers.iter().chain(&joined.tipped) {
        let height = pier.between[1] - pier.between[0];
        let bent = pier.moments[0] + pier.moments[1];
        assert!((bent - pier.shear * height).abs() < 1e-9);
    }
    // The moment of the story above arrives whole at the base, without shear.
    let sum = |f: &dyn Fn(&PierShare) -> Real| joined.tipped.iter().map(f).sum::<Real>();
    assert!(sum(&|p| p.shear).abs() < 1e-9 && sum(&|p| p.compression).abs() < 1e-9);
    let base = sum(&|p| p.moments[0] + p.shear * p.between[0] + p.compression * p.center);
    close(base, 1.0, 1e-9);
    // Its last pier is compressed, and the first one is lifted.
    assert!(joined.tipped[2].compression > 0.1 && joined.tipped[0].compression < -0.1);
    close(joined.piers[1].between[0], 0.45, 1e-12);
    close(joined.piers[1].between[1], 2.15, 1e-12);
    // The opening order matters, and one cannot touch the end.
    let mut wrong = wall.clone();
    wrong.openings.swap(0, 1);
    assert!(wrong.joined(&masonry).is_err());
    let mut wrong = wall;
    wrong.openings[1].to = 7.0;
    assert!(wrong.joined(&masonry).is_err());
}

// ---------------------------------------------------------------- whole building

const BUILDING: building::Material = building::Material {
    joint: Joint {
        cohesion: 0.2e6,
        friction: 0.4,
        limit: None,
    },
    tension: 0.12e6,
    crushing: 2.5e6,
    shape_factor: Some(1.5),
    elastic: Some(Elastic {
        young: 1.5e9,
        shear: 0.6e9,
    }),
    unit_weight: 15e3,
    factors: [0.6, 0.7, 0.8, 0.9],
};

fn building_wall(name: &str, start: [Real; 2], end: [Real; 2]) -> building::Wall<'_> {
    building::Wall {
        name,
        start,
        end,
        thickness: 0.15,
        material: BUILDING,
        openings: vec![],
        stiffness: None,
        loads: [30e3, 8e3],
        carries: vec![],
        transferred: false,
        strengthening: vec![],
    }
}

/// Two stories; the west wall has a door below, and goes backwards above.
fn two_stories(diaphragm: building::Diaphragm) -> building::Building<'static> {
    let story = |walls| building::Story {
        height: 2.6,
        area: 48.0,
        extent: Some([[8.0, 0.0], [0.0, 6.0]]),
        walls,
    };
    let mut low = vec![
        building_wall("west", [0.0, 0.0], [0.0, 5.0]),
        building_wall("east", [8.0, 2.0], [8.0, 5.0]),
        building_wall("south", [0.0, 0.0], [6.0, 0.0]),
        building_wall("north", [1.0, 6.0], [4.0, 6.0]),
    ];
    let mut high = low.clone();
    for (i, wall) in low.iter_mut().enumerate() {
        wall.carries = vec![i];
    }
    low[0].openings = vec![Opening {
        from: 1.0,
        to: 1.9,
        sill: 0.0,
        head: 2.1,
    }];
    (high[0].start, high[0].end) = (high[0].end, high[0].start);
    building::Building {
        diaphragm,
        torsion_helps: true,
        stories: vec![story(low), story(high)],
    }
}

#[test]
fn building_brings_every_load_to_its_base() {
    for diaphragm in [building::Diaphragm::Rigid, building::Diaphragm::Flexible] {
        let house = two_stories(diaphragm);
        let ready = house.prepare().unwrap();
        let force = |x, y| building::Lateral {
            force: [x, y],
            at: [4.5, 2.7],
            torque: 0.0,
        };
        let case = building::LoadCase {
            gravity: [1.2, 0.5],
            lateral: vec![force(10e3, 40e3), force(-20e3, 60e3)],
        };
        let states = ready.forces(&case).unwrap();
        let low = &states[0].walls;
        close(low[0].shear + low[1].shear, 100e3, 1e-9);
        close(low[2].shear + low[3].shear, -10e3, 1e-9);
        let along_y = low[0].moment + low[1].moment;
        close(along_y, 60e3 * 5.2 + 40e3 * 2.6, 1e-9);
        // The west wall above goes from north to south, and passes its moment all the same.
        assert!(states[1].walls[0].shear < 0.0 && low[0].moment_above > 0.0);
        close(low[0].moment_above, -states[1].walls[0].moment, 1e-12);
        // Gravity of the west wall: two floors, the wall above, and this one without its door.
        let floors = 2.0 * (1.2 * 30e3 + 0.5 * 8e3);
        let above = 1.2 * 15e3 * 0.15 * 5.0 * 2.6;
        close(low[0].compression, floors + above, 1e-12);
        let own = 1.2 * 15e3 * 0.15 * (5.0 * 2.6 - 0.9 * 2.1);
        let piers = ready.compare(0, 0, &low[0]).unwrap();
        // Each one takes the direction that is worse for it, so the sums are of one by one.
        let gravity: Real = [1.0, 3.1]
            .iter()
            .map(|l| (l + 0.45) / 5.0 * (floors + above) + 1.2 * 15e3 * 0.15 * (l * 2.6 + 0.225))
            .sum();
        close(gravity, floors + above + own, 1e-12);
        assert_eq!(piers.len(), 2);
        for pier in &piers {
            close(pier.moments[0] + pier.moments[1], pier.shear * 2.1, 1e-9);
        }
        // A solid wall by hand: V times the height plus the moment above, over V.
        let east = &ready.compare(0, 1, &low[1]).unwrap()[0];
        let alone = Pier {
            length: 3.0,
            thickness: 0.15,
            height: 2.6,
            ends: Ends::Span(low[1].moment / low[1].shear),
        };
        let axial = Axial {
            top: low[1].compression,
            weight: low[1].weight,
        };
        let material = Masonry {
            joint: BUILDING.joint,
            tension: 0.12e6,
            shape_factor: 1.5,
            crushing: 2.5e6,
        };
        let modes = alone.modes(&axial, &material).unwrap();
        let (mode, strength) = modes.scaled(BUILDING.factors).unwrap().governing();
        assert_eq!(east.mode, mode);
        close(east.utilization, low[1].shear / strength, 1e-9);
    }
}

#[test]
fn building_refuses_what_would_lose_a_load() {
    let house = two_stories(building::Diaphragm::Rigid);
    let refused = |change: &dyn Fn(&mut building::Building<'_>)| {
        let mut house = house.clone();
        change(&mut house);
        house.prepare().err().map(|e| e.message)
    };
    assert_eq!(refused(&|_| ()), None);
    let lost = refused(&|h| h.stories[0].walls[1].carries.clear()).unwrap();
    assert!(lost.contains("story 1, wall east"), "{lost}");
    let twice = refused(&|h| h.stories[0].walls[0].carries.push(1)).unwrap();
    assert!(twice.contains("already rests"), "{twice}");
    let across = refused(&|h| {
        h.stories[0].walls[0].carries = vec![2];
        h.stories[0].walls[2].carries = vec![0];
    });
    assert!(across.unwrap().contains("another direction"));
}

// ---------------------------------------------------------------- floors

fn in_plan(center: [Real; 2], angle: Real, stiffness: Real) -> floors::Wall {
    floors::Wall {
        center,
        angle,
        stiffness,
        carries: None,
    }
}

#[test]
fn rigid_diaphragm_example_of_yaw() {
    // Walla Walla University (2022): four walls, in feet and kips.
    let rigidity = |length: Real| {
        let r: Real = 12.0 / length;
        1.0 / (4.0 * r * r * r + 3.0 * r)
    };
    let floor = |force, eccentricity: [Real; 2]| floors::Floor {
        height: 12.0,
        walls: vec![
            in_plan([0.0, 25.0], FRAC_PI_2, rigidity(50.0)),
            in_plan([40.0, 50.0], 0.0, rigidity(50.0)),
            in_plan([80.0, 22.0], FRAC_PI_2, rigidity(44.0)),
            in_plan([70.0, 0.0], 0.0, rigidity(20.0)),
        ],
        force,
        at: [
            11114.0 / 273.8 + eccentricity[0],
            7123.1 / 273.8 + eccentricity[1],
        ],
        torque: 0.0,
    };
    let story = &floors::rigid(&[floor([82.14, 0.0], [0.0; 2])]).unwrap()[0];
    close(story.center[0], 37.037, 1e-4);
    close(story.center[1], 38.729, 1e-4);
    close(story.torsional_stiffness, 4548.7, 1e-4);
    // Table 6 gives the sign as it acts on the wall, against x and y here.
    let direct = [0.0, 63.6238, 0.0, 18.5162];
    let torsion = [-10.9673, -3.3375, 10.9673, 3.3375];
    for (i, wall) in story.walls.iter().enumerate() {
        assert!((wall.direct - direct[i]).abs() < 2e-3, "{wall:?}");
        assert!((wall.torsion - torsion[i]).abs() < 2e-3, "{wall:?}");
        close(wall.moment, 12.0 * (wall.direct + wall.torsion), 1e-12);
    }
    let along_y = |e| floors::rigid(&[floor([0.0, 82.14], [e, 0.0])]).unwrap()[0].clone();
    let direct = [44.1118, 0.0, 38.0282, 0.0];
    for (i, wall) in along_y(4.0).walls.iter().enumerate() {
        assert!((wall.direct - direct[i]).abs() < 2e-3);
    }
    // Accidental torsion alone.
    let added = along_y(4.0).walls[0].torsion - along_y(0.0).walls[0].torsion;
    close(added, -3.4507, 1e-3);
}

#[test]
fn skew_walls_of_two_stories_balance_loads_and_move_together() {
    let walls = |carries: bool| -> Vec<floors::Wall> {
        let places = [
            ([0.0, 3.0], 1.5, 2e8),
            ([7.0, 2.0], 1.9, 1.2e8),
            ([3.0, 0.0], 0.0, 1.5e8),
            ([4.0, 6.5], 0.4, 0.9e8),
        ];
        let wall = |(i, (center, angle, stiffness))| floors::Wall {
            carries: carries.then_some(i),
            ..in_plan(center, angle, stiffness)
        };
        places.into_iter().enumerate().map(wall).collect()
    };
    let floor = |height, walls, force, at, torque| floors::Floor {
        height,
        walls,
        force,
        at,
        torque,
    };
    let building = [
        floor(2.7, walls(true), [20e3, 50e3], [3.4, 3.1], 5e3),
        floor(2.5, walls(false), [15e3, 80e3], [3.0, 3.6], 0.0),
    ];
    let stories = floors::rigid(&building).unwrap();
    let loads = [([35e3, 130e3], 0), ([15e3, 80e3], 1)];
    for (story, (shear, first)) in stories.iter().zip(loads) {
        assert_eq!(story.shear, shear);
        let (mut force, mut torque) = ([0.0; 2], 0.0);
        for (wall, taken) in building[first].walls.iter().zip(&story.walls) {
            let f = taken.direct + taken.torsion;
            let along = [math::cos(wall.angle), math::sin(wall.angle)];
            force = [force[0] + f * along[0], force[1] + f * along[1]];
            torque += f * (wall.center[0] * along[1] - wall.center[1] * along[0]);
            // Force over stiffness is how much the floor moves along the wall.
            let [x, y] = [0, 1].map(|i| wall.center[i] - story.center[i]);
            let moved = [
                story.displacement[0] - story.turn * y,
                story.displacement[1] + story.turn * x,
            ];
            close(
                f / wall.stiffness,
                moved[0] * along[0] + moved[1] * along[1],
                1e-9,
            );
        }
        close(force[0], shear[0], 1e-9);
        close(force[1], shear[1], 1e-9);
        let applied: Real = building[first..]
            .iter()
            .map(|f| f.at[0] * f.force[1] - f.at[1] * f.force[0] + f.torque)
            .sum();
        close(torque, applied, 1e-9);
    }
    let force = |story: usize| stories[story].walls[1].direct + stories[story].walls[1].torsion;
    close(
        stories[0].walls[1].moment,
        force(0) * 2.7 + force(1) * 2.5,
        1e-12,
    );
    // Parallel walls, or all through one point, do not hold a floor.
    let mut loose = building[1].clone();
    loose.walls = vec![in_plan([0.0, 0.0], 0.3, 1e8), in_plan([5.0, 5.0], 0.3, 1e8)];
    assert!(floors::rigid(&[loose.clone()]).is_err());
    loose.walls = vec![
        in_plan([1.0, 1.0], 0.0, 1e8),
        in_plan([1.0, 1.0], 1.0, 1e8),
        in_plan([1.0, 1.0], 2.0, 1e8),
    ];
    assert!(floors::rigid(&[loose]).is_err());
}

#[test]
fn flexible_floors_hang_between_lines_and_go_down() {
    use floors::{FlexibleFloor, FloorLoad, Line};
    let line = |at, walls: &[(Real, Option<(usize, usize)>)]| Line {
        at,
        walls: walls.to_vec(),
    };
    let spread = |from, to, values| FloorLoad::Spread {
        between: [from, to],
        values,
    };
    // Upper story: lines at 1 and 7 m, 2 kN/m from 0 to 9 m. Lower one: lines at 0, 4, and 9.
    let upper = FlexibleFloor {
        height: 2.5,
        lines: vec![line(1.0, &[(1e8, None)]), line(7.0, &[(1e8, None)])],
        loads: vec![spread(0.0, 9.0, [2e3; 2])],
    };
    let lower = FlexibleFloor {
        height: 3.0,
        lines: vec![
            line(0.0, &[(1e8, Some((0, 0)))]),
            line(4.0, &[(1e8, None), (3e8, None)]),
            line(9.0, &[(2e8, None)]),
        ],
        loads: vec![spread(0.0, 6.0, [0.0, 3e3])],
    };
    let stories = floors::flexible(&[lower, upper]).unwrap();
    // 18 kN at 4.5 m between lines at 1 and 7 m.
    close(stories[1][0].total, 18e3 * 2.5 / 6.0, 1e-12);
    close(stories[1][1].total, 18e3 * 3.5 / 6.0, 1e-12);
    // Above: 7.5 kN at 1 m and 10.5 kN at 7 m. Own: 500 x N/m, 4 kN at 8/3 m in the first
    // span, and 5 kN at 76/15 m in the second.
    let own = [4e3 / 3.0, 8e3 / 3.0 + 5e3 * (9.0 - 76.0 / 15.0) / 5.0];
    let first = 7.5e3 * 0.75 + own[0];
    let middle = 7.5e3 * 0.25 + 10.5e3 * 0.4 + own[1];
    close(stories[0][0].total, first, 1e-12);
    close(stories[0][1].total, middle, 1e-12);
    close(stories[0][2].total, 27e3 - first - middle, 1e-12);
    close(stories[0][1].walls[1][0], 0.75 * middle, 1e-12);
    close(stories[0][0].walls[0][1], first * 3.0 + 7.5e3 * 2.5, 1e-12);
}

#[test]
fn density_counts_each_direction() {
    let walls = [(0.0, 1.2), (FRAC_PI_2, 0.8), (PI / 4.0, 0.4)];
    let [x, y] = floors::wall_density(&walls, 50.0).unwrap();
    close(x, 1.4 / 50.0, 1e-12);
    close(y, 1.0 / 50.0, 1e-12);
}

// ---------------------------------------------------------------- infills

const PANEL: infill::Infill = infill::Infill {
    height: 2.6,
    length: 4.1,
    thickness: 0.14,
    modulus: 1.8e9,
};

#[test]
fn strut_braces_a_hinged_frame() {
    // Unit displacement of the beam: the strut shortens cos θ; equilibrium of the loaded joint.
    let width = 0.5;
    let (d, cosine) = (math::hypot(2.6, 4.1), 4.1 / math::hypot(2.6, 4.1));
    let force = 1.8e9 * width * 0.14 * (cosine / d);
    close(
        PANEL.lateral_stiffness(width).unwrap(),
        force * cosine,
        1e-12,
    );
    // Seats of FEMA 356, equations 7-16 to 7-19.
    let seats = PANEL.seats(width).unwrap();
    let column = math::atan((2.6 - seats.column) / 4.1);
    close(seats.column, width / math::cos(column), 1e-12);
    let beam = math::atan(2.6 / (4.1 - seats.beam));
    close(seats.beam, width / math::sin(beam), 1e-12);
    // Mainstone's width, by hand: λ⁴ = E t sin 2θ / (4 EI h).
    let bending = 25e9 * math::powi(0.3, 4) / 12.0;
    let lambda = PANEL.relative_stiffness(bending).unwrap();
    let sine = 2.0 * 2.6 * 4.1 / (d * d);
    close(
        math::powi(lambda, 4) * 4.0 * bending * 2.6,
        1.8e9 * 0.14 * sine,
        1e-12,
    );
    let mainstone = PANEL.mainstone_width(bending, 3.0).unwrap();
    close(mainstone, 0.175 * d / math::powf(3.0 * lambda, 0.4), 1e-12);
    let [along_column, _] = PANEL.contact_lengths(bending, 2.0 * bending).unwrap();
    close(along_column, PI / (2.0 * lambda), 1e-12);
    assert!(PANEL.contact_width(bending, 2.0 * bending).unwrap() > mainstone);
    // A very stiff column does not make the strut wider than a third of the diagonal.
    close(PANEL.mainstone_width(1e15, 3.0).unwrap(), d / 3.0, 1e-12);
}

#[test]
fn strut_modes_are_in_equilibrium() {
    let mut masonry = infill::InfillMasonry {
        compression: 1.1e6,
        corner: 1.6e6,
        cohesion: 0.15e6,
        friction: 0.5,
        weight: 30e3,
        tension: 0.12e6,
        shape_factor: 1.4,
    };
    let contact = [0.6, 1.3];
    let modes = PANEL.strengths(0.5, contact, &masonry).unwrap();
    let area = 4.1 * 0.14;
    let [across, down] = PANEL.components(modes.sliding.unwrap());
    close(across, 0.15e6 * area + 0.5 * (30e3 + down), 1e-12);
    let [across, down] = PANEL.components(modes.diagonal);
    let (tau, sigma) = (1.4 * across / area, (30e3 + down) / area);
    close(math::hypot(sigma / 2.0, tau) - sigma / 2.0, 0.12e6, 1e-12);
    let [across, down] = PANEL.components(modes.corner);
    let used = [across / (1.6e6 * 0.14 * 0.6), down / (1.6e6 * 0.14 * 1.3)];
    close(used[0].max(used[1]), 1.0, 1e-12);
    // A steep panel with much friction does not slide.
    let steep = infill::Infill {
        length: 1.2,
        ..PANEL
    };
    masonry.friction = 0.47;
    let modes = steep.strengths(0.3, contact.map(|c| c / 2.0), &masonry);
    assert_eq!(modes.unwrap().sliding, None);
}

#[test]
fn column_pushed_by_the_strut_keeps_its_ends_fixed() {
    let (l, force) = (2.6, 90e3);
    let member = infill::FixedMember { length: l };
    for [from, to] in [[0.0, 0.55], [0.4, 0.4], [0.3, 2.6]] {
        let ends = member.forces(force, [from, to]).unwrap();
        close(ends.shears[0] + ends.shears[1], force, 1e-12);
        // With fixed ends the curvature has no area and no moment along the member.
        let steps = 40_000;
        let (mut area, mut first) = (0.0, 0.0);
        for i in 0..steps {
            let x = l * (i as Real + 0.5) / steps as Real;
            let loaded = if to > from {
                let part = (x - from).clamp(0.0, to - from);
                force * part / (to - from) * (x - from - part / 2.0)
            } else {
                force * (x - from).max(0.0)
            };
            let moment = ends.shears[0] * x - ends.moments[0] - loaded;
            area += moment * l / steps as Real;
            first += moment * x * l / steps as Real;
        }
        let size = force * l * l;
        assert!(area.abs() < 1e-7 * size && first.abs() < 1e-7 * size * l);
        for i in 0..=26 {
            let x = l * i as Real / 26.0;
            let [shear, moment] = member.inside(force, [from, to], x).unwrap();
            // What is left at the other side of the section, seen from the second end.
            let back = member.forces(force, [l - to, l - from]).unwrap();
            close(back.shears[0], ends.shears[1], 1e-12);
            let [other, same] = member.inside(force, [l - to, l - from], l - x).unwrap();
            if from < to || (x - from).abs() > 1e-9 {
                assert!((shear + other).abs() < 1e-9 * force);
            }
            assert!((moment - same).abs() < 1e-9 * force * l);
        }
        let start = member.inside(force, [from, to], 0.0).unwrap();
        close(start[0], ends.shears[0], 1e-12);
        close(start[1], -ends.moments[0], 1e-12);
    }
}

// ---------------------------------------------------------------- arching

const ARCH: arching::Arch = arching::Arch {
    span: 3.0,
    thickness: 0.15,
    modulus: 1e16,
    stress: 2e6,
    centroid: 0.5,
    contact: None,
    gap: 0.0,
    support: None,
};

#[test]
fn rigid_arches_reach_the_known_factors() {
    // Martens and Vermeltfoort (2017): 2 and 1.5 times f (t/L)² for a block and a triangle.
    let unit = 2e6 * 0.05 * 0.05;
    close(ARCH.strength().unwrap().pressure, 2.0 * unit, 1e-6);
    let triangle = arching::Arch {
        stress: 1e6,
        centroid: 1.0 / 3.0,
        ..ARCH
    };
    close(triangle.strength().unwrap().pressure, 1.5 * unit, 1e-6);
}

#[test]
fn soft_arch_agrees_with_two_inclined_struts() {
    // Exact geometry of two struts that shorten: the most pressure over the deflection.
    let soft = arching::Arch {
        modulus: 0.8e9,
        contact: Some(0.03),
        gap: 0.0005,
        support: Some(40e6),
        ..ARCH
    };
    for stress in [0.8e6, 20e6] {
        let arch = arching::Arch { stress, ..soft };
        let rise = 0.15 - 0.03;
        let chord = math::hypot(1.5, rise);
        let mut most: Real = 0.0;
        for i in 1..200_000 {
            let left = rise * (1.0 - i as Real / 200_000.0);
            // Shortening of both halves = strain + support + gap.
            let short = 2.0 * (chord - math::hypot(1.5, left));
            let sigma = (short - 0.0005) / (3.0 / 0.8e9 + 0.03 / 40e6);
            if sigma > 0.0 && sigma <= stress {
                most = most.max(8.0 * sigma * 0.03 * left / 9.0);
            }
        }
        let found = arch.strength().unwrap();
        close(found.pressure, most, 0.01);
        assert_eq!(found.snaps, stress > 10e6);
    }
    // A gap wider than the rise can close.
    let open = arching::Arch { gap: 0.02, ..soft };
    assert_eq!(open.strength().unwrap().pressure, 0.0);
}

#[test]
fn arching_walls_tested_in_eindhoven() {
    // Table 1: 10.38 and 12.67 kPa with own weight; stress-strain curve of 0.81 and 0.416.
    let wall = arching::Arch {
        span: 3.03,
        thickness: 0.12,
        modulus: 7.2e9,
        stress: 0.81 * 12e6,
        centroid: 0.416,
        ..ARCH
    };
    let best = wall.strength().unwrap();
    // The best contact is an upper bound; a tenth of the thickness is below both.
    assert!(best.pressure > 12.67e3 && best.pressure < 1.12 * 12.67e3);
    let shallow = arching::Arch {
        contact: Some(0.012),
        ..wall
    };
    let shallow = shallow.strength().unwrap();
    assert!(shallow.pressure < 10.38e3);
}

// ---------------------------------------------------------------- yield lines

fn panel(
    length: Real,
    height: Real,
    moments: [Real; 2],
    sides: [Option<Real>; 4],
) -> yield_line::Panel {
    let [left, right, bottom, top] = sides;
    yield_line::Panel {
        length,
        height,
        horizontal: moments[0],
        vertical: moments[1],
        sides: yield_line::Sides {
            left,
            right,
            bottom,
            top,
        },
    }
}

#[test]
fn panels_held_on_four_sides_follow_johansen() {
    // m for a slab with unequal sides, made isotropic by scaling the length.
    let (mh, mv) = (1.7e3, 0.6e3);
    for (length, own) in [
        (6.0, [0.0; 4]),
        (9.0, [1.0, 0.2, 0.9, 0.0]),
        (30.0, [0.5, 1.5, 0.3, 0.7]),
    ] {
        let sides = [own[0] * mh, own[1] * mh, own[2] * mv, own[3] * mv].map(Some);
        let found = panel(length, 2.8, [mh, mv], sides).strength().unwrap();
        let reduced =
            |span: Real, a: Real, b: Real| 2.0 * span / (math::sqrt(1.0 + a) + math::sqrt(1.0 + b));
        let a = reduced(length * math::sqrt(mv / mh), own[0], own[1]);
        let b = reduced(2.8, own[2], own[3]);
        assert!(b <= a);
        let root = math::sqrt(3.0 + (b / a) * (b / a)) - b / a;
        close(found.pressure, 24.0 * mv / (b * b * root * root), 1e-9);
        // Every piece balances about its side, and together they cover the panel.
        let mut covered = 0.0;
        for piece in &found.pieces {
            let (index, far): (usize, &dyn Fn([Real; 2]) -> Real) = match piece.side {
                yield_line::Side::Left => (0, &|p| p[0]),
                yield_line::Side::Right => (1, &|p| length - p[0]),
                yield_line::Side::Bottom => (2, &|p| p[1]),
                yield_line::Side::Top => (3, &|p| 2.8 - p[1]),
            };
            let (m, side) = [(mh, 2.8), (mh, 2.8), (mv, length), (mv, length)][index];
            let mut first = 0.0;
            let c = &piece.corners;
            for k in 2..c.len() {
                let double = (c[k - 1][0] - c[0][0]) * (c[k][1] - c[0][1])
                    - (c[k][0] - c[0][0]) * (c[k - 1][1] - c[0][1]);
                covered += double / 2.0;
                first += double / 6.0 * (far(c[0]) + far(c[k - 1]) + far(c[k]));
            }
            close(found.pressure * first, (1.0 + own[index]) * m * side, 1e-4);
        }
        close(covered, length * 2.8, 1e-9);
    }
}

/// Least of a function of one variable by trying many values.
fn scan(f: impl Fn(Real) -> Real, to: Real) -> Real {
    (1..=100_000)
        .map(|i| f(to * i as Real / 100_000.0))
        .fold(Real::INFINITY, Real::min)
}

#[test]
fn panels_with_free_sides_follow_their_patterns() {
    let (mh, mv, side, foot) = (1.2e3, 0.5e3, 0.8e3, 0.3e3);
    for length in [2.0, 5.0, 14.0] {
        let h: Real = 3.0;
        // Free top. Either the diagonals meet below it, or they reach it.
        let meet = |y: Real| {
            (4.0 * h / length * (mh + side) + length / y * (mv + foot))
                / (length * (h - y) / 2.0 + length * y / 3.0)
        };
        let reach = |x: Real| {
            (2.0 * h / x * (mh + side) + (foot * length + mv * 2.0 * x) / h)
                / (2.0 * x * h / 3.0 + (length - 2.0 * x) * h / 2.0)
        };
        let expected = scan(meet, h).min(scan(reach, length / 2.0));
        let sides = [Some(side), Some(side), Some(foot), None];
        let found = panel(length, h, [mh, mv], sides).strength().unwrap();
        close(found.pressure, expected, 1e-7);
        // Held on the left and at the foot.
        let right = |y: Real| {
            ((side * h + mh * y) / length + length / y * (mv + foot))
                / (length * y / 3.0 + length * (h - y) / 2.0)
        };
        let up = |x: Real| {
            (h / x * (side + mh) + (foot * length + mv * x) / h)
                / (x * h / 3.0 + (length - x) * h / 2.0)
        };
        let expected = scan(right, h).min(scan(up, length));
        let sides = [Some(side), None, Some(foot), None];
        let found = panel(length, h, [mh, mv], sides).strength().unwrap();
        close(found.pressure, expected, 1e-7);
        // Held at foot and head: a strip with unequal ends.
        let sides = [None, None, Some(foot), Some(0.0)];
        let found = panel(length, h, [mh, mv], sides).strength().unwrap();
        let root = math::sqrt(mv + foot) + math::sqrt(mv);
        close(found.pressure, 2.0 * root * root / (h * h), 1e-9);
        // Held only at the foot.
        let sides = [None, None, Some(foot), None];
        let found = panel(length, h, [mh, mv], sides).strength().unwrap();
        close(found.pressure, 2.0 * foot / (h * h), 1e-12);
    }
    assert!(panel(3.0, 3.0, [mh, mv], [None; 4]).strength().is_err());
    let hanging = [None, None, Some(0.0), None];
    assert!(panel(3.0, 3.0, [mh, mv], hanging).strength().is_err());
}

// ---------------------------------------------------------------- mechanisms

use mechanism::{Blocks, Course, Facade, Load, Mechanism};

fn above(at: [Real; 2], weight: Real) -> Load {
    Load {
        upper: true,
        ..Load::weight(at, weight)
    }
}

#[test]
fn overturning_examples_of_vinci_and_marche() {
    // Vinci (2014), example 1, in daN and m.
    let mut wall = Blocks {
        mechanism: Mechanism::Overturning { hinge: [0.5, 0.0] },
        loads: vec![
            Load::weight([0.25, 1.75], 13300.0),
            Load::weight([0.1, 3.5], 5500.0),
        ],
    };
    let start = wall.start().unwrap();
    close(start.multiplier, 0.130, 5e-3);
    close(start.mass_share, 0.90, 0.015);
    // The tie that he asks for a multiplier of 0.227 at 3.30 m.
    wall.loads.push(Load::push([0.5, 3.3], -1251.0));
    close(wall.start().unwrap().multiplier, 0.227, 5e-3);
    // Marche, 2.3.1: only the upper story, and the whole facade with a vault that pushes.
    let upper = Blocks {
        mechanism: Mechanism::Overturning { hinge: [0.65, 3.2] },
        loads: vec![
            Load::weight([0.325, 4.7], 148.8),
            Load::weight([0.1, 6.2], 22.0),
        ],
    };
    close(upper.start().unwrap().multiplier, 0.209, 3e-3);
    // The same facade given by its courses, whole and above its floor.
    let course = |between, faces, weight| Course {
        between,
        faces,
        weight,
    };
    let facade = Facade {
        courses: vec![
            course([0.0, 3.4], [0.0, 0.8], 179.6),
            course([3.4, 6.0], [0.15, 0.8], 148.8),
        ],
        loads: vec![
            Load::weight([0.25, 6.2], 22.0),
            Load::weight([0.0, 3.2], 67.0),
        ],
        inset: 0.05,
    };
    let part = 148.8 + 179.6 * 0.4 / 3.4;
    let held = 148.8 * (0.75 - 0.475) + 179.6 * 0.4 / 3.4 * 0.35 + 22.0 * 0.5;
    let pushed = 148.8 * 1.7 + 179.6 * 0.4 / 3.4 * 0.2 + 22.0 * 3.2;
    let blocks = facade.overturning_at(3.0).unwrap();
    close(
        blocks.loads.iter().map(|l| l.inertia).sum(),
        part + 22.0 + 67.0,
        1e-12,
    );
    close(
        blocks.start().unwrap().multiplier,
        (held + 67.0 * 0.75) / (pushed + 67.0 * 0.2),
        1e-12,
    );
    assert_eq!(facade.overturning_at(3.2).unwrap().loads.len(), 3);
    assert!(facade.overturning_at(6.0).is_err() && facade.overturning_at(0.0).is_ok());
    let whole = Blocks {
        mechanism: Mechanism::Overturning { hinge: [0.8, 0.0] },
        loads: vec![
            Load::weight([0.4, 1.7], 179.6),
            Load::weight([0.475, 4.7], 148.8),
            Load::weight([0.25, 6.2], 22.0),
            Load::weight([0.0, 2.2], 67.0),
            Load::push([0.0, 2.2], 38.6),
        ],
    };
    close(whole.start().unwrap().multiplier, 0.078, 6e-3);
}

#[test]
fn bending_example_of_marche_breaks_where_it_says() {
    // 3.3.1 B: story of 3 m, with the roof 0.08 m from the inner face.
    let story = Facade {
        courses: vec![Course {
            between: [0.0, 3.0],
            faces: [0.0, 0.35],
            weight: 25.40,
        }],
        loads: vec![Load::weight([0.08, 3.0], 6.05)],
        inset: 0.0,
    };
    let (height, blocks) = story.weakest().unwrap();
    close(blocks.start().unwrap().multiplier, 0.423, 2e-3);
    close(height, 2.46, 0.01);
    // 3.3.2: two stories without a tie at the first floor, held at the head.
    let facade = Facade {
        courses: vec![
            Course {
                between: [0.0, 3.2],
                faces: [0.0, 0.50],
                weight: 112.20,
            },
            Course {
                between: [3.2, 6.2],
                faces: [0.15, 0.50],
                weight: 80.08,
            },
        ],
        loads: vec![
            Load::weight([0.08, 3.2], 19.20),
            Load::weight([0.23, 6.2], 22.0),
        ],
        inset: 0.0,
    };
    // By hand at the first floor, with the thinner upper wall over the hinge.
    let ratio = 3.2 / 3.0;
    let held = 112.20 * 0.25
        + 19.20 * 0.42
        + 80.08 * (0.35 + ratio * 0.175)
        + 22.0 * (0.35 + ratio * 0.08);
    let pushed = 112.20 * 1.6 + 19.20 * 3.2 + 80.08 * ratio * 1.5;
    let at_floor = facade.broken_at(3.2).unwrap().start().unwrap().multiplier;
    close(at_floor, held / pushed, 1e-12);
    // The guide puts the lower weight at 1.70 m, because of its door, and gets 0.233.
    close(held / (pushed + 112.20 * 0.1), 0.233, 2e-3);
    // It breaks well above the floor, as the guide says, with less than at any other height.
    let (height, blocks) = facade.weakest().unwrap();
    let least = blocks.start().unwrap().multiplier;
    assert!(height > 4.5 && least < 0.19);
    for i in 1..310 {
        let other = facade.broken_at(6.2 * i as Real / 310.0).unwrap();
        assert!(other
            .start()
            .map_or(true, |start| start.multiplier >= least));
    }
}

#[test]
fn uniform_walls_of_nzsee_start_and_fall() {
    // Table C8.12: hinge at the foot and load at the head, in the middle or at the face.
    let (w, p, t, h) = (12e3, 9e3, 0.03, 3.0);
    for (foot, head) in [(0.0, 0.0), (0.5, 0.0), (0.0, 0.5), (0.5, 0.5)] {
        let blocks = Blocks {
            mechanism: Mechanism::Bending {
                base: [foot * t, 0.0],
                middle: [-t / 2.0, h / 2.0],
                top: [head * t, h],
            },
            loads: vec![
                Load::weight([0.0, h / 4.0], w / 2.0),
                above([0.0, 3.0 * h / 4.0], w / 2.0),
                above([head * t, h], p),
            ],
        };
        // b and a of the table: work of the weights, and what their displacement takes away.
        let b = (w / 2.0 + p + 2.0 * foot * (w / 2.0 + p / 2.0) + 2.0 * head * p / 2.0) * t;
        let a = (w / 2.0 + p) * h;
        close(blocks.start().unwrap().multiplier, 4.0 * b / (w * h), 1e-9);
        let curve = blocks.curve([-t / 2.0, h / 2.0], 5).unwrap();
        close(curve[4].displacement, b * h / (2.0 * a), 2e-3);
    }
}

#[test]
fn curves_agree_with_exact_motion() {
    // A uniform block about its edge: α = tan(atan(t/h) − θ).
    let block = Blocks {
        mechanism: Mechanism::Overturning { hinge: [0.6, 1.0] },
        loads: vec![Load::weight([0.3, 2.2], 30e3)],
    };
    for point in block.curve([0.3, 2.2], 9).unwrap() {
        let expected = math::tan(math::atan(0.25) - point.turn);
        assert!((point.multiplier - expected).abs() < 1e-12);
    }
    // Two blocks: α is the slope of the energy of the constant loads over the forward work,
    // from positions found by the intersection of two circles.
    let (base, middle, top) = ([0.35, 0.0], [0.05, 1.9], [0.3, 3.1]);
    let loads = vec![
        Load::weight([0.2, 1.0], 9e3),
        Load::push([0.2, 1.2], 0.4e3),
        above([0.18, 2.5], 6e3),
        above([0.25, 3.1], 5e3),
        Load {
            upper: true,
            ..Load::push([0.3, 2.8], -0.6e3)
        },
    ];
    let place = |turn: Real, load: &Load| {
        let (s, c) = math::sin_cos(turn);
        let lower = |p: [Real; 2]| {
            let (x, y) = (p[0] - base[0], p[1] - base[1]);
            [base[0] + x * c + y * s, base[1] + y * c - x * s]
        };
        if !load.upper {
            return lower(load.at);
        }
        let joint = lower(middle);
        let reach = math::hypot(top[0] - middle[0], top[1] - middle[1]);
        let across = top[0] - joint[0];
        let head = [
            top[0],
            joint[1] + math::sqrt(reach * reach - across * across),
        ];
        // Coordinates of the point along the line of its hinges and across it.
        let (u, v) = (
            [top[0] - middle[0], top[1] - middle[1]],
            [load.at[0] - middle[0], load.at[1] - middle[1]],
        );
        let along = (u[0] * v[0] + u[1] * v[1]) / (reach * reach);
        let beside = (u[0] * v[1] - u[1] * v[0]) / (reach * reach);
        let n = [head[0] - joint[0], head[1] - joint[1]];
        [
            joint[0] + along * n[0] - beside * n[1],
            joint[1] + along * n[1] + beside * n[0],
        ]
    };
    let blocks = Blocks {
        mechanism: Mechanism::Bending { base, middle, top },
        loads: loads.clone(),
    };
    let curve = blocks.curve(middle, 6).unwrap();
    assert!(curve.windows(2).all(|w| w[1].multiplier < w[0].multiplier));
    for point in curve {
        let step = 1e-5;
        let (mut held, mut pushed) = (0.0, 0.0);
        for load in &loads {
            let (a, b) = (
                place(point.turn - step, load),
                place(point.turn + step, load),
            );
            held -= load.force[0] * (b[0] - a[0]) + load.force[1] * (b[1] - a[1]);
            pushed += load.inertia * (b[0] - a[0]);
        }
        assert!((point.multiplier - held / pushed).abs() < 1e-8);
        let moved = place(point.turn, &Load::weight(middle, 0.0));
        close(point.displacement + 1.0, moved[0] - middle[0] + 1.0, 1e-12);
    }
}

#[test]
fn mechanisms_that_cannot_happen_are_errors() {
    // A tie stronger than the weights, a load below the hinge, and hinges out of order.
    let hinge = Mechanism::Overturning { hinge: [0.4, 0.0] };
    let tied = Blocks {
        mechanism: hinge,
        loads: vec![
            Load::weight([0.2, 1.5], 10e3),
            Load::push([0.4, 3.0], -20e3),
        ],
    };
    assert!(tied.start().unwrap().multiplier > 1.0);
    let held = Blocks {
        mechanism: Mechanism::Bending {
            base: [0.4, 0.0],
            middle: [0.0, 1.5],
            top: [0.4, 3.0],
        },
        loads: vec![
            Load::weight([0.2, 1.0], 10e3),
            Load::push([0.2, 1.5], -90e3),
        ],
    };
    assert!(held.start().is_ok() && held.curve([0.2, 1.0], 5).is_err());
    let below = Blocks {
        mechanism: hinge,
        loads: vec![Load::weight([0.2, -1.0], 10e3)],
    };
    assert!(below.start().is_err());
    let pushed = Blocks {
        mechanism: hinge,
        loads: vec![Load::weight([0.2, 1.5], 10e3), Load::push([0.4, 3.0], 2e3)],
    };
    let curve = pushed.curve([0.2, 1.5], 5).unwrap();
    assert!(curve.len() == 1 && curve[0].multiplier < 0.0);
}

#[test]
fn bad_data_are_errors_with_their_code() {
    let code = |error: engine_core::EngineError| error.code;
    let wall = Pier {
        length: 1.0,
        thickness: Real::NAN,
        height: 2.0,
        ends: Ends::Fixed,
    };
    let axial = Axial {
        top: 1e3,
        weight: 0.0,
    };
    let modes = wall.modes(&axial, &masonry(PLAIN));
    assert_eq!(code(modes.unwrap_err()), "ENG-E-0008");
    let light = Axial {
        weight: -1e3,
        ..axial
    };
    let wall = Pier {
        thickness: 0.2,
        ..wall
    };
    let modes = wall.modes(&light, &masonry(PLAIN));
    assert_eq!(code(modes.unwrap_err()), "ENG-E-0010");
    let out = strip(3.0, [0.0, 0.1]).compression_strength(1e6);
    assert_eq!(code(out.unwrap_err()), "ENG-E-0010");
    let deep = arching::Arch {
        contact: Some(0.15),
        ..ARCH
    };
    assert_eq!(code(deep.strength().unwrap_err()), "ENG-E-0010");
    assert_eq!(code(PANEL.seats(2.7).unwrap_err()), "ENG-E-0010");
    let member = infill::FixedMember { length: 2.0 };
    let past = member.forces(1.0, [1.0, 2.1]);
    assert_eq!(code(past.unwrap_err()), "ENG-E-0010");
    let lines = |places: [Real; 2]| {
        floors::flexible(&[floors::FlexibleFloor {
            height: 3.0,
            lines: places
                .map(|at| floors::Line {
                    at,
                    walls: vec![(1e8, None)],
                })
                .to_vec(),
            loads: vec![],
        }])
    };
    assert!(lines([0.0, 5.0]).is_ok());
    assert_eq!(code(lines([5.0, 0.0]).unwrap_err()), "ENG-E-0010");
    let mut lost = in_plan([0.0, 0.0], 0.0, 1e8);
    lost.carries = Some(3);
    let floor = floors::Floor {
        height: 3.0,
        walls: vec![
            lost,
            in_plan([0.0, 4.0], 0.0, 1e8),
            in_plan([5.0, 0.0], 1.5, 1e8),
        ],
        force: [1e3, 0.0],
        at: [2.0, 2.0],
        torque: 0.0,
    };
    assert_eq!(code(floors::rigid(&[floor]).unwrap_err()), "ENG-E-0010");
}
