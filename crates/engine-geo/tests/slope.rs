//! Slope stability against closed solutions, published hand calculations, and independent sums
//! and searches written here.
use engine_core::math;
use engine_core::EResult;
use engine_geo::earth_pressure::Seismic;
use engine_geo::slope::*;

const COMPLETE: [Method; 3] = [
    Method::Janbu,
    Method::Spencer,
    Method::MorgensternPrice(SideForce::HalfSine),
];

fn soil(unit_weight: f64, cohesion: f64, degrees: f64) -> Soil {
    let friction_angle = degrees.to_radians();
    Soil::new(
        unit_weight,
        Strength::MohrCoulomb {
            cohesion,
            friction_angle,
        },
    )
}

fn ground(regions: &[(&[Point], Soil)]) -> EResult<Ground> {
    let region = |(outline, soil): &(&[Point], Soil)| Region {
        outline: outline.to_vec(),
        soil: *soil,
    };
    Ground::new(regions.iter().map(region).collect())
}

fn square(value: f64) -> f64 {
    value * value
}

fn close(value: f64, expected: f64, tolerance: f64) {
    assert!(
        (value - expected).abs() <= tolerance * expected.abs(),
        "{value} instead of {expected}"
    );
}

/// Problem 1(a) of the ACADS survey, in SI.
fn acads() -> EResult<Slope> {
    let outline = [
        [20.0, 20.0],
        [70.0, 20.0],
        [70.0, 35.0],
        [50.0, 35.0],
        [30.0, 25.0],
        [20.0, 25.0],
    ];
    Ok(Slope::new(ground(&[(&outline, soil(20e3, 3e3, 19.6))])?))
}

/// Without friction the circle is exact: moment of the strength on the arc over that of the
/// weight, with the strength growing with depth, for any number of slices.
#[test]
fn undrained_circle_is_exact() -> EResult<()> {
    let undrained = |strength, gradient, from| {
        let strength = Strength::Undrained {
            strength,
            gradient,
            from,
        };
        Soil::new(18e3, strength)
    };
    let outline = [
        [-20.0, -15.0],
        [50.0, -15.0],
        [50.0, 8.0],
        [16.0, 8.0],
        [0.0, 0.0],
        [-20.0, 0.0],
    ];
    let ([xc, yc], r) = ([5.0, 14.0], 21.0);
    let circle = SlipSurface::circle([xc, yc], r)?;
    let top = |x: f64| (0.5 * x).clamp(0.0, 8.0);
    let (from, to) = (
        -math::cos(math::asin(14.0 / r)) * r,
        math::sqrt(r * r - 36.0),
    );
    for (own, strength) in [
        (undrained(30e3, 0.0, DepthFrom::Surface), 30e3),
        (undrained(20e3, 1.5e3, DepthFrom::Level(8.0)), 20e3),
    ] {
        // Thin strips: none of the code under test.
        let (mut drive, mut hold) = (0.0, 0.0);
        let n = 400_000;
        for i in 0..n {
            let x = from + (to - from) * (i as f64 + 0.5) / n as f64;
            let u: f64 = x;
            let y = yc - math::sqrt(r * r - u * u);
            let dx = (to - from) / n as f64;
            drive += 18e3 * (top(xc + u) - y) * u * dx;
            let su = if strength == 30e3 {
                30e3
            } else {
                20e3 + 1.5e3 * (8.0 - y)
            };
            hold += su * r * r / math::sqrt(r * r - u * u) * dx;
        }
        let slope = Slope::new(ground(&[(&outline, own)])?);
        for slices in [3, 50] {
            let body = slope.body(&circle, slices)?;
            close(body.bishop()?.factor, hold / drive, 2e-7);
            close(body.fellenius()?.factor, hold / drive, 2e-7);
        }
        // With full equilibrium the moments about the center are the same.
        let body = slope.body(&circle, 200)?;
        close(body.spencer()?.factor, hold / drive, 1e-4);
    }
    Ok(())
}

/// A plane slip surface is a wedge with one solution, whatever the forces between slices.
#[test]
fn wedge_with_crack_earthquake_and_anchors() -> EResult<()> {
    let (gamma, c, phi) = (19e3, 6e3, 25f64.to_radians());
    let (height, alpha) = (10.0, 30f64.to_radians());
    let (crack, water) = (1.5, 1.2);
    let (kh, kv) = (0.1, -0.05);
    let (force, down) = (60e3, 15f64.to_radians());
    let (sin, cos) = (math::sin(alpha), math::cos(alpha));
    let weight =
        0.5 * gamma * ((height * height - crack * crack) / math::tan(alpha) - height * height);
    let length = (height - crack) / sin;
    let push = 0.5 * 9.81e3 * water * water;
    let normal = weight * (1.0 - kv) * cos - (weight * kh + push) * sin;
    let drive = weight * (1.0 - kv) * sin + (weight * kh + push) * cos;
    let (press, pull) = (
        force * math::sin(alpha + down),
        force * math::cos(alpha + down),
    );
    let f = math::tan(phi);
    let active = (c * length + (normal + press) * f) / (drive - pull);
    // F·drive − pull = c·L + (N + press/F)·f, a quadratic in F.
    let b = c * length + normal * f + pull;
    let passive = (b + math::sqrt(b * b + 4.0 * drive * press * f)) / (2.0 * drive);

    // Seen from both sides.
    for side in [1.0, -1.0] {
        let turn = |p: Point| [side * p[0] + 7.0, p[1]];
        let outline = [
            [-10.0, -5.0],
            [40.0, -5.0],
            [40.0, height],
            [height, height],
            [0.0, 0.0],
            [-10.0, 0.0],
        ]
        .map(turn);
        let plane = [[0.0, 0.0], [height / math::tan(alpha), height]].map(turn);
        let mut slope = Slope::new(ground(&[(&outline, soil(gamma, c, 25.0))])?);
        slope.crack = Some(Crack {
            depth: crack,
            water,
            water_unit_weight: 9.81e3,
        });
        slope.seismic = Some(Seismic {
            horizontal: kh,
            vertical: kv,
        });
        let surface = SlipSurface::polyline(plane.to_vec())?;
        for (action, expected) in [(Action::Active, active), (Action::Passive, passive)] {
            // Half of the force comes from an anchor held by its bond beyond the plane.
            let head = [4.0, 4.0];
            let crossing = (4.0 - 4.0 * math::tan(alpha))
                / (math::sin(down) + math::cos(down) * math::tan(alpha));
            let end = |l: f64| turn([head[0] + l * math::cos(down), head[1] - l * math::sin(down)]);
            let anchor = |length, force, bond| Anchor {
                head: turn(head),
                end: end(length),
                force,
                bond,
                head_strength: None,
                action,
            };
            let bond = Bond {
                length: 3.0,
                resistance: force / 4.0,
            };
            slope.anchors = vec![
                anchor(15.0, force / 2.0, None),
                anchor(crossing + 2.0, force, Some(bond)),
                // Too short to cross the plane.
                anchor(0.9 * crossing, 1e9, None),
            ];
            let body = slope.body(&surface, 12)?;
            for method in &COMPLETE {
                close(body.factor(method)?, expected, 1e-9);
            }
        }
        // The coefficient that brings it to 1, from the closed solution without anchors.
        slope.anchors.clear();
        let critical = slope.critical_acceleration(&surface, 12, &Method::Janbu);
        let held = c * length + (weight * (1.0 - kv) * cos - push * sin) * f;
        let pushed = weight * (1.0 - kv) * sin + push * cos;
        let expected = (held - pushed) / (weight * (cos + sin * f));
        if expected > 0.0 {
            close(critical?, expected, 1e-9);
        } else {
            assert!(critical.is_err());
        }
    }
    Ok(())
}

/// Archimedes: a slope under still water has the factor of a dry one with buoyant weights. It
/// has a vertical face and two soils, and the water stands at three levels.
#[test]
fn submerged_slope_is_a_buoyant_one() -> EResult<()> {
    let gw = 9.81e3;
    let build = |weights: [f64; 2]| {
        let upper = [
            [0.0, 0.0],
            [40.0, 3.0],
            [40.0, 9.0],
            [14.0, 8.0],
            [4.0, 3.0],
            [0.0, 3.0],
        ];
        let lower = [
            [-20.0, -20.0],
            [40.0, -20.0],
            [40.0, 3.0],
            [0.0, 0.0],
            [-20.0, -1.0],
        ];
        ground(&[
            (&upper, soil(weights[0], 5e3, 28.0)),
            (&lower, soil(weights[1], 12e3, 22.0)),
        ])
    };
    let circle = SlipSurface::circle([3.0, 16.0], 19.0)?;
    let dry = Slope::new(build([19e3 - gw, 20.5e3 - gw])?).body(&circle, 400)?;
    for level in [9.0, 12.0] {
        let mut wet = Slope::new(build([19e3, 20.5e3])?);
        wet.water = Some(Water {
            line: vec![[-20.0, level], [40.0, level]],
            unit_weight: gw,
            pressure: WaterPressure::Piezometric,
        });
        let wet = wet.body(&circle, 400)?;
        close(wet.bishop()?.factor, dry.bishop()?.factor, 1e-5);
        close(wet.janbu()?.factor, dry.janbu()?.factor, 2e-5);
        // Here the water is part of the forces between slices, whose inclination changes.
        close(wet.spencer()?.factor, dry.spencer()?.factor, 5e-3);
    }
    Ok(())
}

/// The forces of a complete solution balance the weight, computed apart, and its moment about any
/// point.
#[test]
fn complete_solutions_balance_forces_and_moments() -> EResult<()> {
    let slope = acads()?;
    let points = vec![[29.0, 25.0], [34.0, 24.0], [43.0, 27.0], [52.0, 35.0]];
    let body = slope.body(&SlipSurface::polyline(points.clone())?, 60)?;
    let outline = [points, vec![[50.0, 35.0], [30.0, 25.0]]].concat();
    // Area and its first moment, by the shoelace formula.
    let (mut area, mut first) = (0.0, 0.0);
    for i in 0..outline.len() {
        let (p, q) = (outline[i], outline[(i + 1) % outline.len()]);
        let cross = p[0] * q[1] - q[0] * p[1];
        area += cross / 2.0;
        first += cross * (p[0] + q[0]) / 6.0;
    }
    let weight = 20e3 * area.abs();
    let pole = [first / area + 11.0, 60.0];
    let ramp = SideForce::Points(vec![[0.0, 0.2], [0.3, 1.0], [1.0, 0.4]]);
    for sides in [SideForce::Constant, SideForce::HalfSine, ramp] {
        let solution = body.morgenstern_price(&sides)?;
        let (mut horizontal, mut vertical, mut moment) = (0.0, 0.0, 0.0);
        for (base, ends) in solution.bases.iter().zip(body.surface().windows(2)) {
            let at = [
                0.5 * (ends[0][0] + ends[1][0]),
                0.5 * (ends[0][1] + ends[1][1]),
            ];
            let (sin, cos) = math::sin_cos(base.inclination);
            // The mass slides to the left.
            let force = [
                base.shear * cos - base.normal * sin,
                base.shear * sin + base.normal * cos,
            ];
            horizontal += force[0];
            vertical += force[1];
            moment += (at[0] - pole[0]) * force[1] - (at[1] - pole[1]) * force[0];
            let strength = 3e3 * base.length + base.normal * math::tan(19.6f64.to_radians());
            close(base.shear * solution.factor, strength, 1e-9);
        }
        assert!(horizontal.abs() < 1e-9 * weight);
        close(vertical, weight, 1e-10);
        close(moment, -11.0 * weight, 1e-7);
    }
    Ok(())
}

/// Fredlund and Krahn (1977), cases 1 and 3: slope of 40 ft at 2:1, in ft and lb.
#[test]
fn published_comparison_of_methods() -> EResult<()> {
    let outline = [
        [0.0, 0.0],
        [180.0, 0.0],
        [180.0, 20.0],
        [140.0, 20.0],
        [60.0, 60.0],
        [0.0, 60.0],
    ];
    let circle = SlipSurface::circle([120.0, 90.0], 80.0)?;
    // Fellenius, Bishop, Spencer, Morgenstern-Price with half a sine, Janbu corrected.
    for (ratio, table) in [
        (0.0, [1.928, 2.080, 2.073, 2.076, 2.041]),
        (0.25, [1.607, 1.766, 1.761, 1.764, 1.735]),
    ] {
        let mut own = soil(120.0, 600.0, 20.0);
        own.pore_pressure = PorePressure::Ratio(ratio);
        let body = Slope::new(ground(&[(&outline, own)])?).body(&circle, 227)?;
        close(body.fellenius()?.factor, table[0], 1e-3);
        // The paper does not say what it does with the tension at the crest. Without tension this
        // case gives 2.082 and 1.769, and with it 2.076 and 1.759.
        close(body.bishop()?.factor, table[1], 4e-3);
        close(body.spencer()?.factor, table[2], 3e-3);
        let half_sine = body.morgenstern_price(&SideForce::HalfSine)?;
        close(half_sine.factor, table[3], 5e-3);
        close(
            body.janbu()?.factor * body.janbu_correction(),
            table[4],
            1.5e-2,
        );
        let tension = |w: &Warning| matches!(w, Warning::BaseTension { .. });
        assert!(half_sine.warnings.iter().any(tension));
    }
    Ok(())
}

/// Hand calculations of USACE EM 1110-2-1902, appendix F, in ft and lb: end of construction
/// (F-11) and steady seepage with water at the toe (F-17).
#[test]
fn usace_hand_calculations() -> EResult<()> {
    let foundation = [
        [-100.0, -100.0],
        [400.0, -100.0],
        [400.0, 0.0],
        [-100.0, 0.0],
    ];
    let dam = [
        [0.0, 0.0],
        [400.0, 0.0],
        [400.0, 57.7],
        [301.0, 91.0],
        [257.0, 91.0],
        [174.0, 58.0],
    ];
    let slope = Slope::new(ground(&[
        (&dam, soil(135.0, 1780.0, 5.0)),
        (&foundation, soil(127.0, 1600.0, 2.0)),
    ])?);
    let body = slope.body(&SlipSurface::circle([101.0, 259.0], 278.0)?, 10)?;
    close(body.bishop()?.factor, 1.33, 8e-3);

    let dam = [
        [0.0, 0.0],
        [400.0, 0.0],
        [400.0, 88.0],
        [371.0, 99.5],
        [340.0, 112.0],
        [319.0, 112.0],
        [205.0, 67.9],
    ];
    let mut slope = Slope::new(ground(&[
        (&dam, soil(130.0, 0.0, 34.0)),
        (&foundation, soil(125.0, 0.0, 35.0)),
    ])?);
    // Levels of the piezometric heights of the table, over the base of its slices.
    let line = [
        [-100.0, 22.5],
        [240.0, 22.5],
        [251.5, 33.7],
        [291.0, 63.6],
        [329.5, 81.8],
        [355.5, 95.8],
        [371.0, 99.5],
        [400.0, 99.5],
    ];
    slope.water = Some(Water {
        line: line.to_vec(),
        unit_weight: 62.4,
        pressure: WaterPressure::Piezometric,
    });
    let body = slope.body(&SlipSurface::circle([131.0, 248.0], 280.5)?, 9)?;
    let bishop = body.bishop()?;
    close(bishop.factor, 2.01, 3e-3);
    assert!(bishop.warnings.is_empty());
    Ok(())
}

/// Factor of Bishop with thin strips, written apart from the code under test; `None` if the
/// circle does not fit.
fn strips(center: Point, r: f64) -> Option<f64> {
    let top = |x: f64| (25.0 + (x - 30.0) / 2.0).clamp(25.0, 35.0);
    let base = |x: f64| center[1] - math::sqrt(r * r - square(x - center[0]));
    let toe = center[0] - math::sqrt(r * r - square(center[1] - 25.0));
    let crest = center[0] + math::sqrt(r * r - square(center[1] - 35.0));
    if !(20.0..=30.0).contains(&toe) || !(50.0..=70.0).contains(&crest) || center[1] < 35.0 {
        return None;
    }
    let n = 60;
    let b = (crest - toe) / n as f64;
    let (tan, mut factor) = (math::tan(19.6f64.to_radians()), 1.0);
    if center[1] - r < 20.0 {
        return None;
    }
    for _ in 0..12 {
        let (mut hold, mut drive) = (0.0, 0.0);
        for i in 0..n {
            let x = toe + b * (i as f64 + 0.5);
            let w = 20e3 * (top(x) - base(x)) * b;
            let sin = (x - center[0]) / r;
            hold += (3e3 * b + w * tan) / (math::sqrt(1.0 - sin * sin) + sin * tan / factor);
            drive += w * sin;
        }
        factor = hold / drive;
    }
    Some(factor)
}

/// The search finds what a fine grid of centers and radii finds, and the referee's value of the
/// ACADS survey, 1.00.
#[test]
fn critical_circle_against_brute_force() -> EResult<()> {
    let slope = acads()?;
    let search = CircleSearch {
        toe: [22.0, 40.0],
        crest: [45.0, 65.0],
        ..CircleSearch::default()
    };
    let found = slope.critical_circle(&search, &Method::Bishop)?;
    let mut lowest = f64::INFINITY;
    for i in 0..45 {
        for j in 0..45 {
            for k in 0..60 {
                let center = [20.0 + 0.5 * f64::from(i), 40.0 + 0.6 * f64::from(j)];
                let radius = 15.0 + 0.5 * f64::from(k);
                lowest = lowest.min(strips(center, radius).unwrap_or(f64::INFINITY));
            }
        }
    }
    assert!(found.factor <= lowest + 5e-4, "{} {lowest}", found.factor);
    close(found.factor, lowest, 3e-3);
    close(found.factor, 1.0, 2e-2);
    assert_eq!(found.at_limit, [false, false]);
    assert_eq!(slope.critical_circle(&search, &Method::Bishop)?, found);

    // A polyline of seven points comes back to it.
    let options = Refinement {
        vertices: 7,
        slices: 25,
        ..Refinement::default()
    };
    let refined = slope.refine(&found.surface, &options, &Method::Spencer)?;
    assert!(refined.factor < refined.initial - 3e-3);
    close(refined.factor, found.factor, 1e-2);
    Ok(())
}

/// Soft clay over hard clay: the critical circle is tangent to their contact, and a search along
/// fixed axes stops before the lowest of the tangent circles. Those are tried one by one here.
#[test]
fn critical_circle_tangent_to_a_hard_layer() -> EResult<()> {
    let soft = [
        [-40.0, -3.0],
        [60.0, -3.0],
        [60.0, 8.0],
        [16.0, 8.0],
        [0.0, 0.0],
        [-40.0, 0.0],
    ];
    let hard = [[-40.0, -20.0], [60.0, -20.0], [60.0, -3.0], [-40.0, -3.0]];
    let slope = Slope::new(ground(&[
        (&soft, soil(18e3, 30e3, 0.0)),
        (&hard, soil(18e3, 300e3, 0.0)),
    ])?);
    let mut lowest = f64::INFINITY;
    for i in 0..60 {
        for j in 0..80 {
            let radius = 11.5 + 0.25 * f64::from(j);
            let center = [0.25 * f64::from(i), radius - 3.0];
            let circle = SlipSurface::circle(center, radius)?;
            if let Ok(body) = slope.body(&circle, 25) {
                lowest = lowest.min(body.factor(&Method::Bishop).unwrap_or(f64::INFINITY));
            }
        }
    }
    for divisions in [3, 5, 8] {
        let search = CircleSearch {
            toe: [-20.0, 4.0],
            crest: [15.0, 45.0],
            slices: 25,
            divisions,
            ..CircleSearch::default()
        };
        let found = slope.critical_circle(&search, &Method::Bishop)?;
        close(found.factor, lowest, 2e-3);
    }
    Ok(())
}

/// A thin weak seam: the refined surface follows it and gets well below the best circle.
#[test]
fn refined_surface_finds_a_weak_seam() -> EResult<()> {
    let upper = [
        [-10.0, 0.0],
        [40.0, 0.0],
        [40.0, 10.0],
        [20.0, 10.0],
        [0.0, 0.0],
    ];
    let seam = [[-10.0, 0.0], [40.0, 0.0], [40.0, -0.5], [-10.0, -0.5]];
    let lower = [[-10.0, -10.0], [40.0, -10.0], [40.0, -0.5], [-10.0, -0.5]];
    let slope = Slope::new(ground(&[
        (&upper, soil(19e3, 10e3, 30.0)),
        (&seam, soil(19e3, 0.0, 10.0)),
        (&lower, soil(19e3, 10e3, 30.0)),
    ])?);
    let search = CircleSearch {
        toe: [-6.0, 4.0],
        crest: [16.0, 35.0],
        slices: 25,
        divisions: 8,
        ..CircleSearch::default()
    };
    let circle = slope.critical_circle(&search, &Method::Janbu)?;
    let start = SlipSurface::polyline(vec![
        [-1.0, 0.0],
        [0.0, -0.3],
        [8.0, -0.3],
        [16.0, -0.2],
        [26.0, 10.0],
    ])?;
    let options = Refinement {
        slices: 25,
        ..Refinement::default()
    };
    let refined = slope.refine(&start, &options, &Method::Janbu)?;
    assert!(refined.factor <= refined.initial);
    assert!(
        refined.factor < 0.9 * circle.factor,
        "{} {}",
        refined.factor,
        circle.factor
    );
    Ok(())
}

/// Closed forms of USACE EM 1110-2-1902, equations C-26 to C-30, and the critical coefficient.
#[test]
fn infinite_slope() -> EResult<()> {
    let (beta, phi) = (20f64.to_radians(), 34f64.to_radians());
    let slope = |cohesion, pore_pressure, seismic| InfiniteSlope {
        inclination: beta,
        depth: 3.0,
        unit_weight: 20e3,
        cohesion,
        friction_angle: phi,
        pore_pressure,
        seismic,
    };
    let dry = math::tan(phi) / math::tan(beta);
    close(slope(0.0, 0.0, None).factor()?, dry, 1e-12);
    let ru = 0.3;
    let expected = (1.0 - ru * (1.0 + square(math::tan(beta)))) * dry;
    close(slope(0.0, ru * 60e3, None).factor()?, expected, 1e-12);
    for flow in [0.0, beta, -0.3] {
        let u = seepage_pressure(beta, 3.0, 9.81e3, flow)?;
        let expected = (10.19 - 9.81 * math::tan(flow) * math::tan(beta)) / 20.0 * dry;
        close(slope(0.0, u, None).factor()?, expected, 1e-12);
    }
    // Two critical coefficients: with the base in compression and lifted.
    for cohesion in [4e3, 400e3] {
        let seismic = |horizontal| {
            Some(Seismic {
                horizontal,
                vertical: 0.2,
            })
        };
        let k = slope(cohesion, 5e3, seismic(0.0)).critical_acceleration()?;
        close(slope(cohesion, 5e3, seismic(k)).factor()?, 1.0, 1e-12);
    }
    Ok(())
}

/// Sliding block against its closed solutions.
#[test]
fn newmark_block() -> EResult<()> {
    // Constant acceleration for one second, with a ramp too short to matter.
    let (a, critical, step) = (3.0, 1.0, 1e-4);
    let pulse = vec![a; 10_001];
    let slide = newmark_displacement(&pulse, step, critical)?;
    let v = a - critical;
    close(slide.peak_velocity, v, 1e-9);
    close(slide.total, v / 2.0 + v * v / (2.0 * critical), 1e-9);
    // One triangle, against small steps.
    let triangle = newmark_displacement(&[0.0, 4.0, 0.0], 1.0, 2.0)?;
    let mut fine = (0.0, 0.0, 0.0f64);
    let n = 400_000;
    let dt = 4.0 / f64::from(n);
    for i in 0..n {
        let t = (f64::from(i) + 0.5) * dt;
        let ground = (4.0 - 4.0 * (t - 1.0).abs()).max(0.0);
        let next: f64 = (fine.0 + (ground - 2.0) * dt).max(0.0);
        fine.1 += 0.5 * (fine.0 + next) * dt;
        fine.0 = next;
        fine.2 = fine.2.max(next);
    }
    close(triangle.total, fine.1, 1e-5);
    close(triangle.peak_velocity, 1.0, 1e-12);
    // Below the critical acceleration nothing moves, and two pulses add up.
    assert_eq!(newmark_displacement(&[0.0, 2.0, 0.0], 1.0, 2.0)?.total, 0.0);
    let twice = newmark_displacement(&[0.0, 4.0, 0.0, -9.0, 0.0, 4.0, 0.0], 1.0, 2.0)?;
    assert!(twice.total < 2.0 * triangle.total && twice.total > 1.6 * triangle.total);
    Ok(())
}

#[test]
fn invalid_data_say_what_to_change() -> EResult<()> {
    let slope = acads()?;
    let fails = |surface: EResult<SlipSurface>, text: &str| {
        let error = surface.and_then(|s| slope.body(&s, 20)).err();
        let error = error.unwrap_or_else(|| panic!("no error about {text}"));
        assert_eq!(error.code, "ENG-E-0010");
        assert!(error.message.contains(text), "{}", error.message);
    };
    fails(SlipSurface::circle([40.0, 90.0], 10.0), "below the ground");
    fails(SlipSurface::circle([42.0, 45.0], 26.0), "add the soil");
    fails(
        SlipSurface::circle([68.0, 45.0], 19.0),
        "side of the ground",
    );
    fails(
        SlipSurface::circle([38.0, 30.0], 9.0),
        "ends inside the ground",
    );
    let floating = vec![[32.0, 25.0], [40.0, 27.0]];
    fails(SlipSurface::polyline(floating), "ends inside the ground");
    let gap = ground(&[
        (
            &[[0.0, 0.0], [10.0, 0.0], [10.0, 5.0], [0.0, 5.0]],
            soil(1.0, 1.0, 0.0),
        ),
        (
            &[[0.0, 5.0], [10.0, 6.0], [10.0, 9.0], [0.0, 9.0]],
            soil(1.0, 1.0, 0.0),
        ),
    ]);
    assert!(gap.is_err_and(|e| e.message.contains("leave a hole")));
    let overlap = ground(&[
        (
            &[[0.0, 0.0], [10.0, 0.0], [10.0, 5.0], [0.0, 5.0]],
            soil(1.0, 1.0, 0.0),
        ),
        (
            &[[0.0, 5.0], [10.0, 4.0], [10.0, 9.0], [0.0, 9.0]],
            soil(1.0, 1.0, 0.0),
        ),
    ]);
    assert!(overlap.is_err_and(|e| e.message.contains("overlap")));
    let polyline = SlipSurface::polyline(vec![[30.0, 25.0], [52.0, 35.0]])?;
    let body = slope.body(&polyline, 20)?;
    assert!(body.bishop().is_err_and(|e| e.message.contains("axis")));
    // An axis far away, across the plane, gives the balance of forces along it.
    let far = polyline.with_axis([41.0 - 10e6, 30.0 + 22e6])?;
    close(
        slope.body(&far, 20)?.bishop()?.factor,
        body.janbu()?.factor,
        1e-5,
    );
    Ok(())
}

/// A nail 10 m long through a plane, by hand at three heads: what its head holds with the bond in
/// front, its bar, and its bond behind.
#[test]
fn a_nail_and_what_limits_it() -> EResult<()> {
    let (height, alpha, down) = (6.0, 55.0_f64.to_radians(), 15.0_f64.to_radians());
    let outline = [
        [-10.0, -10.0],
        [30.0, -10.0],
        [30.0, 6.0],
        [0.0, 6.0],
        [0.0, 0.0],
        [-10.0, 0.0],
    ];
    let run = height / math::tan(alpha);
    let mut slope = Slope::new(ground(&[(&outline, soil(19e3, 8e3, 32.0))])?);
    let plane = SlipSurface::polyline(vec![[0.0, 0.0], [run, height]])?;
    let length = height / math::sin(alpha);
    let weight = 19e3 * run * height / 2.0;
    let friction = math::tan(32.0_f64.to_radians());
    // Resistance of 20 kN/m along each metre of nail.
    for (level, bar, head, limit) in [
        (5.0, 95e3, 30e3, Limit::Head),
        (5.0, 60e3, 30e3, Limit::Tendon),
        (5.0, 500e3, 200e3, Limit::Pullout),
    ] {
        slope.anchors = vec![Anchor {
            head: [0.0, level],
            end: [10.0 * math::cos(down), level - 10.0 * math::sin(down)],
            force: bar,
            bond: Some(Bond {
                length: 10.0,
                resistance: 20e3,
            }),
            head_strength: Some(head),
            action: Action::Active,
        }];
        let front = level / (math::sin(down) + math::cos(down) * math::tan(alpha));
        let force = bar.min(head + 20e3 * front).min(20e3 * (10.0 - front));
        let body = slope.body(&plane, 8)?;
        let pull = body.pulls()[0];
        assert_eq!((pull.anchor, pull.limit), (0, limit));
        close(pull.force, force, 1e-12);
        close(pull.beyond, 10.0 - front, 1e-12);
        let normal = weight * math::cos(alpha) + force * math::sin(alpha + down);
        let pushed = weight * math::sin(alpha) - force * math::cos(alpha + down);
        let expected = (8e3 * length + normal * friction) / pushed;
        close(body.factor(&Method::Janbu)?, expected, 1e-9);
    }
    Ok(())
}

/// Undrained strength of a soil consolidated all around, to failure, and halfway, by hand; with
/// c' = 0 and φ' = 30° the ratio at failure is 3.
#[test]
fn undrained_strength_by_its_consolidation() {
    let own = Undrained {
        cohesion: 1200.0,
        friction_angle: 16.0_f64.to_radians(),
    };
    let phi = 30.0_f64.to_radians();
    let tan = math::tan(phi);
    let at = |shear| own.strength(2000.0, shear, 0.0, phi);
    // Appendix G of EM 1110-2-1902: d = 1379 psf and ψ = 18.2°.
    let even = 1379.0 + 2000.0 * math::tan(18.2_f64.to_radians());
    close(at(0.0), even, 1e-3);
    close(at(2000.0 * tan), 2000.0 * tan, 1e-12);
    close(at(9000.0), 2000.0 * tan, 1e-12);
    // A shear for a ratio of 2: (σ + √3 τ)/(σ − τ/√3) = 2.
    let shear = 2000.0 / (math::sqrt(3.0) + 2.0 / math::sqrt(3.0));
    close(at(shear), (at(0.0) + 2000.0 * tan) / 2.0, 1e-12);
    // A cohesion that would put the minor stress in tension: the lower of both.
    let found = own.strength(100.0, 0.0, 500.0, phi);
    close(found, 500.0 + 100.0 * tan, 1e-12);
}

/// Embankment of appendix G of EM 1110-2-1902, in feet and pounds, whose pool falls from 103 to
/// 24 ft: 2.20 before, 1.52 with undrained strengths, and 1.44 at the end.
fn pool_that_falls() -> EResult<(Slope, SlipSurface)> {
    let outline = [
        [-200.0, -20.0],
        [500.0, -20.0],
        [500.0, 110.0],
        [312.0, 110.0],
        [222.0, 74.0],
        [0.0, 0.0],
        [-200.0, 0.0],
    ];
    let water = |level: f64| Water {
        line: vec![[-200.0, level], [500.0, level]],
        unit_weight: 62.4,
        pressure: WaterPressure::Piezometric,
    };
    let mut slope = Slope::new(ground(&[(&outline, soil(135.0, 0.0, 30.0))])?);
    slope.water = Some(water(24.0));
    slope.consolidated = Some(Consolidated {
        water: Some(water(103.0)),
        undrained: vec![Some(Undrained {
            cohesion: 1200.0,
            friction_angle: 16.0_f64.to_radians(),
        })],
    });
    Ok((slope, SlipSurface::circle([169.5, 210.0], 210.0)?))
}

#[test]
fn rapid_drawdown_of_the_usace() -> EResult<()> {
    let (mut slope, circle) = pool_that_falls()?;
    let found = slope.stages(&circle, 60, &Method::Bishop)?;
    close(found.before, 2.20, 1e-2);
    close(found.undrained, 1.52, 1e-2);
    close(found.last.factor, 1.44, 1e-2);
    let spencer = slope.solve(&circle, 60, &Method::Spencer)?;
    close(spencer.factor, 1.44, 1e-2);
    // Drained where the normal stress is low: at both ends, and not in the middle.
    let kept = &found.kept;
    assert!(!kept[0] && !kept[kept.len() - 1] && kept[kept.len() / 2]);

    // Undrained strengths that never govern leave the drained slope with the water after.
    let after = Slope {
        consolidated: None,
        ..slope.clone()
    };
    let drained = after.solve(&circle, 60, &Method::Spencer)?.factor;
    let own = slope.consolidated.as_mut().unwrap();
    own.undrained[0].as_mut().unwrap().cohesion = 1e6;
    close(
        slope.solve(&circle, 60, &Method::Spencer)?.factor,
        drained,
        1e-5,
    );
    Ok(())
}

/// A clay that keeps its water weighs as before: the same as giving it one weight.
#[test]
fn what_does_not_drain_keeps_its_weight() -> EResult<()> {
    let (mut slope, circle) = pool_that_falls()?;
    let region = &slope.ground.regions()[0];
    let mut wet = region.soil;
    wet.unit_weight = 115.0;
    // The ground over the old level is at the crest, 7 ft: give it as another layer.
    let low = [
        [-200.0, -20.0],
        [500.0, -20.0],
        [500.0, 103.0],
        [294.5, 103.0],
        [222.0, 74.0],
        [0.0, 0.0],
        [-200.0, 0.0],
    ];
    let high = [
        [294.5, 103.0],
        [500.0, 103.0],
        [500.0, 110.0],
        [312.0, 110.0],
    ];
    let dry = soil(115.0, 0.0, 30.0);
    let own = slope.consolidated.as_mut().unwrap();
    own.undrained.push(own.undrained[0]);
    let regions = |lower: Soil| ground(&[(&low, lower), (&high, dry)]);
    slope.ground = regions(wet)?;
    let kept = slope.solve(&circle, 40, &Method::Bishop)?.factor;
    slope.ground = regions(soil(135.0, 0.0, 30.0))?;
    close(
        slope.solve(&circle, 40, &Method::Bishop)?.factor,
        kept,
        1e-9,
    );
    Ok(())
}
