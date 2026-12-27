//! Earth pressure against closed forms by hand, a search of the critical wedge and numeric
//! integration written here, and an example of USACE EM 1110-2-2502 (1989).
use engine_core::math;
use engine_geo::earth_pressure::*;
use std::f64::consts::{FRAC_PI_2, PI};

fn rad(degrees: f64) -> f64 {
    degrees * PI / 180.0
}

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1.0),
        "{actual} vs {expected}"
    );
}

fn fails<T: std::fmt::Debug>(result: engine_core::EResult<T>, code: &str, text: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.code, code);
    assert!(error.message.contains(text), "{}", error.message);
}

fn backfill(phi: f64, delta: f64, batter: f64, slope: f64) -> Backfill {
    Backfill {
        friction_angle: rad(phi),
        wall_friction: rad(delta),
        batter: rad(batter),
        slope: rad(slope),
    }
}

/// Force on the wall over `½γ(1 − kv)h²` for a wedge above a plane at `alpha`, from the
/// equilibrium of its weight, inertia, wall force and plane reaction. `side` is 1 for a wedge
/// that slides down and −1 for one pushed up. `None` if the plane does not reach the surface or
/// the force has no finite value.
fn wedge(b: &Backfill, kh: f64, kv: f64, alpha: f64, side: f64) -> Option<f64> {
    let (ta, tb, tw) = (math::tan(alpha), math::tan(b.slope), math::tan(b.batter));
    // Foot at the origin, top of the face at (−tan ω, 1), and the plane meets the surface at s.
    let sx = (1.0 + tw * tb) / (ta - tb);
    if alpha <= b.slope || sx <= -tw {
        return None;
    }
    let area = (sx + sx * ta * tw) / 2.0;
    let reaction = alpha - side * b.friction_angle;
    let wall = b.wall_friction + side * b.batter;
    // Σx: P cos(wall) = R sin(reaction) + side·kh·W; Σy: R cos(reaction) + side·P sin(wall) = (1−kv)W.
    let below =
        math::cos(reaction) * math::cos(wall) + side * math::sin(wall) * math::sin(reaction);
    if below <= 1e-9 {
        return None;
    }
    let push = area * ((1.0 - kv) * math::sin(reaction) + side * kh * math::cos(reaction)) / below;
    Some(push / (0.5 * (1.0 - kv)))
}

/// Largest (active) or smallest (passive) wedge force over all planes.
fn critical(b: &Backfill, kh: f64, kv: f64, side: f64) -> f64 {
    let better = |a: f64, b: f64| if side > 0.0 { a.max(b) } else { a.min(b) };
    let search = |from: f64, to: f64| {
        let n = 4000;
        let mut best = (-side * f64::INFINITY, from);
        for i in 1..n {
            let alpha = from + (to - from) * f64::from(i) / f64::from(n);
            if let Some(k) = wedge(b, kh, kv, alpha, side) {
                if better(k, best.0) != best.0 {
                    best = (k, alpha);
                }
            }
        }
        (best, (to - from) / f64::from(n))
    };
    let ((_, near), step) = search(b.slope, FRAC_PI_2);
    search((near - step).max(b.slope), near + step).0 .0
}

#[test]
fn at_rest_follows_the_overconsolidation_up_to_the_passive_limit() {
    close(at_rest(rad(30.0), 1.0).unwrap(), 0.5, 1e-15);
    close(at_rest(rad(30.0), 4.0).unwrap(), 1.0, 1e-14); // 0.5·√4
    assert_eq!(at_rest(0.0, 5.0).unwrap(), 1.0);
    // K₀ = Kp = 3 at OCR = (3/0.5)² = 36.
    close(at_rest(rad(30.0), 35.999).unwrap(), 3.0, 1e-4);
    fails(
        at_rest(rad(30.0), 36.001),
        "ENG-E-0010",
        "exceeds the passive",
    );
    fails(at_rest(rad(30.0), 0.99), "ENG-E-0010", "at least 1");
    fails(at_rest(FRAC_PI_2, 1.0), "ENG-E-0010", "radians");
    fails(at_rest(-0.1, 1.0), "ENG-E-0010", "negative");
    fails(at_rest(f64::NAN, 1.0), "ENG-E-0008", "friction angle");
    fails(
        at_rest(0.5, f64::INFINITY),
        "ENG-E-0008",
        "overconsolidation",
    );
}

#[test]
fn rankine_level_sloping_and_at_its_limit() {
    close(rankine_active(rad(30.0), 0.0).unwrap(), 1.0 / 3.0, 1e-14);
    close(rankine_passive(rad(30.0), 0.0).unwrap(), 3.0, 1e-14);
    assert_eq!(rankine_active(0.0, 0.0).unwrap(), 1.0);
    // cos²β = 0.9, cos²φ = 0.75, by hand.
    let slope = math::atan(1.0 / 3.0);
    let (c, r) = (0.948_683_298_050_514, 0.387_298_334_620_742);
    close(
        rankine_active(rad(30.0), slope).unwrap(),
        c * (c - r) / (c + r),
        1e-13,
    );
    close(
        rankine_passive(rad(30.0), -slope).unwrap(),
        c * (c + r) / (c - r),
        1e-13,
    );
    // Slope equal to the friction angle: both are cos β. Just above it there is no solution.
    let phi = rad(25.0);
    close(rankine_active(phi, phi).unwrap(), math::cos(phi), 1e-14);
    close(rankine_passive(phi, phi).unwrap(), math::cos(phi), 1e-14);
    assert!(rankine_active(phi, phi - 1e-6).is_ok());
    fails(rankine_active(phi, phi + 1e-6), "ENG-E-0010", "no solution");
    fails(
        rankine_passive(phi, -phi - 1e-6),
        "ENG-E-0010",
        "no solution",
    );
    fails(rankine_active(phi, f64::NAN), "ENG-E-0008", "slope");
}

#[test]
fn rankine_with_slope_is_coulomb_with_the_friction_along_the_slope() {
    // On a vertical plane with δ = β both have the same stress state in the active case.
    let b = backfill(33.0, 14.0, 0.0, 14.0);
    let rankine = rankine_active(rad(33.0), rad(14.0)).unwrap();
    close(coulomb_active(&b).unwrap(), rankine, 1e-13);
}

#[test]
fn coulomb_without_wall_friction_or_angles_is_rankine() {
    for phi in [0.0, 12.0, 30.0, 41.0] {
        let b = backfill(phi, 0.0, 0.0, 0.0);
        close(
            coulomb_active(&b).unwrap(),
            rankine_active(rad(phi), 0.0).unwrap(),
            1e-13,
        );
        close(
            coulomb_passive(&b).unwrap(),
            rankine_passive(rad(phi), 0.0).unwrap(),
            1e-12,
        );
    }
}

#[test]
fn coefficients_match_the_critical_wedge() {
    let (mut cases, mut unbounded) = (0, 0);
    for (phi, delta) in [(28.0, 0.0), (35.0, 12.0), (40.0, 26.0)] {
        for batter in [-12.0, 0.0, 9.0] {
            for slope in [-10.0, 0.0, 13.0] {
                for (kh, kv) in [(0.0, 0.0), (0.15, 0.08), (0.2, -0.1)] {
                    let b = backfill(phi, delta, batter, slope);
                    let seismic = Seismic {
                        horizontal: kh,
                        vertical: kv,
                    };
                    let active = mononobe_okabe_active(&b, &seismic).unwrap();
                    close(active, critical(&b, kh, kv, 1.0), 2e-6);
                    let search = critical(&b, kh, kv, -1.0);
                    // Without solution the search finds no plane that slides either.
                    if phi + delta + slope - batter >= 90.0 {
                        fails(
                            mononobe_okabe_passive(&b, &seismic),
                            "ENG-E-0010",
                            "any force",
                        );
                        assert_eq!(search, f64::INFINITY);
                        unbounded += 1;
                        continue;
                    }
                    let passive = mononobe_okabe_passive(&b, &seismic).unwrap();
                    assert!(
                        (passive / search - 1.0).abs() < 2e-6,
                        "{passive} vs {search}"
                    );
                    if kh == 0.0 {
                        assert_eq!(active, coulomb_active(&b).unwrap());
                        assert_eq!(passive, coulomb_passive(&b).unwrap());
                    } else {
                        assert!(active > coulomb_active(&b).unwrap());
                        assert!(passive < coulomb_passive(&b).unwrap());
                    }
                    cases += 1;
                }
            }
        }
    }
    assert_eq!((cases, unbounded), (78, 3));
}

#[test]
fn seismic_limit_angle_on_both_sides() {
    // Level ground, φ = 30°: solution up to kh = (1 − kv)·tan 30°.
    let b = backfill(30.0, 10.0, 0.0, 0.0);
    let kv = 0.1;
    let limit = 0.9 * math::tan(rad(30.0));
    let at = |kh: f64| Seismic {
        horizontal: kh,
        vertical: kv,
    };
    // At the limit the root is zero: K = 1/(cos ψ·cos(ψ + δ)) with ψ = 30°.
    let expected = 1.0 / (math::cos(rad(30.0)) * math::cos(rad(40.0)));
    close(
        mononobe_okabe_active(&b, &at(limit)).unwrap(),
        expected,
        1e-5,
    );
    close(
        mononobe_okabe_passive(&b, &at(limit)).unwrap(),
        expected,
        1e-5,
    );
    fails(
        mononobe_okabe_active(&b, &at(limit + 1e-6)),
        "ENG-E-0010",
        "no solution",
    );
    fails(
        mononobe_okabe_passive(&b, &at(limit + 1e-6)),
        "ENG-E-0010",
        "no solution",
    );
    // The slope takes its part in the active case and gives it back in the passive one.
    let sloping = backfill(30.0, 0.0, 0.0, 12.0);
    let (low, high) = (math::tan(rad(18.0)), math::tan(rad(42.0)));
    let still = |kh: f64| Seismic {
        horizontal: kh,
        vertical: 0.0,
    };
    assert!(mononobe_okabe_active(&sloping, &still(low - 1e-6)).is_ok());
    assert!(mononobe_okabe_active(&sloping, &still(low + 1e-6)).is_err());
    assert!(mononobe_okabe_passive(&sloping, &still(high - 1e-6)).is_ok());
    assert!(mononobe_okabe_passive(&sloping, &still(high + 1e-6)).is_err());
}

#[test]
fn coulomb_rejects_what_has_no_wedge() {
    let phi = 30.0;
    assert!(coulomb_active(&backfill(phi, 0.0, 0.0, phi)).is_ok());
    fails(
        coulomb_active(&backfill(phi, 0.0, 0.0, 30.001)),
        "ENG-E-0010",
        "no solution",
    );
    fails(
        coulomb_passive(&backfill(phi, 0.0, 0.0, -30.001)),
        "ENG-E-0010",
        "no solution",
    );
    fails(
        coulomb_active(&backfill(phi, 0.0, -60.001, 0.0)),
        "ENG-E-0010",
        "leans",
    );
    assert!(coulomb_active(&backfill(phi, 0.0, -59.999, 0.0)).unwrap() < 1e-6);
    fails(
        coulomb_active(&backfill(phi, 20.0, 70.001, 0.0)),
        "ENG-E-0010",
        "add up",
    );
    fails(
        coulomb_active(&backfill(phi, 20.0, -50.0, 40.0)),
        "ENG-E-0010",
        "flat",
    );
    fails(
        coulomb_passive(&backfill(phi, 0.0, 60.001, 0.0)),
        "ENG-E-0010",
        "too large",
    );
    // Level, vertical, δ = φ: the root is sin 2φ·sin φ/cos φ = 2 sin²φ, 1 at φ = 45°.
    assert!(coulomb_passive(&backfill(44.9, 44.9, 0.0, 0.0)).unwrap() > 1e4);
    fails(
        coulomb_passive(&backfill(45.1, 45.1, 0.0, 0.0)),
        "ENG-E-0010",
        "any force",
    );
    fails(
        coulomb_active(&backfill(phi, 30.001, 0.0, 0.0)),
        "ENG-E-0010",
        "exceed",
    );
    fails(
        coulomb_active(&backfill(phi, -1.0, 0.0, 0.0)),
        "ENG-E-0010",
        "negative",
    );
    fails(
        coulomb_active(&backfill(phi, 0.0, 91.0, 0.0)),
        "ENG-E-0010",
        "radians",
    );
    fails(
        coulomb_active(&backfill(phi, 0.0, f64::NAN, 0.0)),
        "ENG-E-0008",
        "batter",
    );
    fails(
        coulomb_passive(&backfill(phi, 0.0, 0.0, f64::NAN)),
        "ENG-E-0008",
        "slope",
    );
    let b = backfill(phi, 0.0, 0.0, 0.0);
    let s = |horizontal, vertical| Seismic {
        horizontal,
        vertical,
    };
    fails(
        mononobe_okabe_active(&b, &s(-0.1, 0.0)),
        "ENG-E-0010",
        "negative",
    );
    fails(
        mononobe_okabe_active(&b, &s(0.1, 1.0)),
        "ENG-E-0010",
        "below 1",
    );
    fails(
        mononobe_okabe_passive(&b, &s(0.1, f64::NAN)),
        "ENG-E-0008",
        "vertical",
    );
}

fn layer(thickness: f64, dry: f64, wet: f64, lateral: Lateral) -> Layer {
    Layer {
        thickness,
        unit_weight: dry,
        saturated_unit_weight: wet,
        lateral,
    }
}

fn value(d: &Distribution, z: f64) -> f64 {
    d.segments()
        .iter()
        .find(|s| z >= s.top && z <= s.bottom)
        .map_or(0.0, |s| {
            s.at_top + (s.at_bottom - s.at_top) * (z - s.top) / (s.bottom - s.top)
        })
}

/// Force of `p` above `depth` and its moment there, by the midpoint rule.
fn integrate(p: impl Fn(f64) -> f64, depth: f64, n: u32) -> [f64; 2] {
    let h = depth / f64::from(n);
    (0..n).fold([0.0, 0.0], |[f, m], i| {
        let z = (f64::from(i) + 0.5) * h;
        [f + p(z) * h, m + p(z) * h * (depth - z)]
    })
}

#[test]
fn layers_water_and_surcharge() {
    let (sand, clay) = (
        Lateral::cohesionless(0.3),
        Lateral {
            cohesion: -8e3,
            ..Lateral::cohesionless(0.5)
        },
    );
    let ground = Ground {
        layers: vec![layer(2.0, 17e3, 19e3, sand), layer(3.0, 18e3, 20e3, clay)],
        water: Some(Water {
            depth: 3.0,
            unit_weight: 10e3,
        }),
        surcharge: 12e3,
    };
    let p = ground.pressure(Crack::Dry).unwrap();
    assert_eq!(p.crack_depth, 0.0);
    // By hand. σ'v = 34, 52 and 72 kPa at 2, 3 and 5 m.
    let soil: Vec<[f64; 4]> = p
        .soil
        .segments()
        .iter()
        .map(|s| [s.top, s.bottom, s.at_top, s.at_bottom])
        .collect();
    for (row, expected) in soil.iter().zip([
        [0.0, 2.0, 0.0, 10_200.0],
        [2.0, 3.0, 9_000.0, 18_000.0],
        [3.0, 5.0, 18_000.0, 28_000.0],
    ]) {
        for (a, e) in row.iter().zip(expected) {
            close(*a, e, 1e-12);
        }
    }
    assert_eq!(soil.len(), 3);
    close(value(&p.surcharge, 1.0), 3_600.0, 1e-12);
    close(value(&p.surcharge, 4.0), 6_000.0, 1e-12);
    close(value(&p.water, 3.0), 0.0, 1e-12);
    close(value(&p.water, 5.0), 20e3, 1e-12);
    // Resultants: 10.2 + 13.5 + 46 kN/m, with each arm above 5 m by hand.
    let r = p.soil.resultant().unwrap();
    close(r.force, 69_700.0, 1e-12);
    let moment = 10_200.0 * (3.0 + 2.0 / 3.0)
        + 9_000.0 * 2.5
        + 4_500.0 * (2.0 + 1.0 / 3.0)
        + 36_000.0 * 1.0
        + 10_000.0 * 2.0 / 3.0;
    close(r.moment, moment, 1e-12);
    close(r.arm().unwrap(), moment / 69_700.0, 1e-12);
    // At any depth, against integration.
    for depth in [0.7, 2.0, 2.4, 3.6, 5.0] {
        for d in [&p.soil, &p.surcharge, &p.water] {
            let [f, m] = integrate(|z| value(d, z), depth, 200_000);
            let cut = d.above(depth).unwrap();
            close(cut.force, f, 2e-5);
            close(cut.moment, m, 2e-5);
        }
    }
}

#[test]
fn crack_dry_or_with_water() {
    // Ka = 1/3, c = 9 kPa: zero pressure at 2c/(γ√Ka) = √3 m without surcharge.
    let clay = Lateral::rankine_active(rad(30.0), 9e3).unwrap();
    let mut ground = Ground {
        layers: vec![layer(6.0, 18e3, 20e3, clay)],
        water: None,
        surcharge: 0.0,
    };
    let zc = math::sqrt(3.0);
    let dry = ground.pressure(Crack::Dry).unwrap();
    close(dry.crack_depth, zc, 1e-13);
    let r = dry.soil.resultant().unwrap();
    close(r.force, 6e3 * (6.0 - zc) * (6.0 - zc) / 2.0, 1e-12);
    close(r.arm().unwrap(), (6.0 - zc) / 3.0, 1e-12);
    assert_eq!(dry.water.resultant().unwrap(), Cut::ZERO);
    let wet = ground
        .pressure(Crack::Filled { unit_weight: 10e3 })
        .unwrap();
    assert_eq!(wet.soil, dry.soil);
    let w = wet.water.resultant().unwrap();
    close(w.force, 10e3 * 3.0 / 2.0, 1e-12);
    close(w.arm().unwrap(), 6.0 - zc * 2.0 / 3.0, 1e-12);

    // The surcharge closes part of the crack: 18·z + 9 = 18√3. Soil and surcharge add up to
    // the pressure with both.
    ground.surcharge = 9e3;
    let p = ground.pressure(Crack::Dry).unwrap();
    close(p.crack_depth, zc - 0.5, 1e-13);
    let total = p.soil.resultant().unwrap().force + p.surcharge.resultant().unwrap().force;
    let h = 6.0 - (zc - 0.5);
    close(total, 6e3 * h * h / 2.0, 1e-12);
    // Just enough surcharge and there is no crack.
    ground.surcharge = 18e3 * zc + 1.0;
    assert_eq!(ground.pressure(Crack::Dry).unwrap().crack_depth, 0.0);
    // A crack below the water table: groundwater when dry, water from the surface when filled.
    ground.surcharge = 0.0;
    ground.water = Some(Water {
        depth: 1.0,
        unit_weight: 10e3,
    });
    let zero = 1.0 + (18.0 * zc - 18.0) / 10.0;
    let dry = ground.pressure(Crack::Dry).unwrap();
    close(dry.crack_depth, zero, 1e-12);
    close(
        dry.water.resultant().unwrap().force,
        10e3 * 25.0 / 2.0,
        1e-12,
    );
    let wet = ground
        .pressure(Crack::Filled { unit_weight: 10e3 })
        .unwrap();
    let force = 10e3 * (zero * zero + 25.0 - (zero - 1.0) * (zero - 1.0)) / 2.0;
    close(wet.water.resultant().unwrap().force, force, 1e-12);
}

#[test]
fn crack_across_layers_and_zero_pressure_below() {
    let stiff = Lateral {
        cohesion: -20e3,
        ..Lateral::cohesionless(0.4)
    };
    let ground = Ground {
        layers: vec![layer(1.0, 18e3, 20e3, stiff), layer(4.0, 20e3, 21e3, stiff)],
        water: None,
        surcharge: 0.0,
    };
    // 0.4·(18 + 20·(z − 1)) = 20 → z = 2.6
    close(ground.pressure(Crack::Dry).unwrap().crack_depth, 2.6, 1e-12);
    // Under sand the same clay has zero pressure but no crack from the surface.
    let mut buried = ground.clone();
    buried.layers[0].lateral = Lateral::cohesionless(0.3);
    let p = buried
        .pressure(Crack::Filled { unit_weight: 10e3 })
        .unwrap();
    assert_eq!(p.crack_depth, 0.0);
    assert_eq!(p.water.resultant().unwrap(), Cut::ZERO);
    assert_eq!(value(&p.soil, 2.0), 0.0);
    close(value(&p.soil, 5.0), 0.4 * 98e3 - 20e3, 1e-12);
    // A layer that never pushes: cracked to its bottom.
    let mut whole = ground;
    whole.layers.truncate(1);
    assert_eq!(whole.pressure(Crack::Dry).unwrap().crack_depth, 1.0);
    assert_eq!(
        whole
            .pressure(Crack::Dry)
            .unwrap()
            .soil
            .resultant()
            .unwrap()
            .arm(),
        None
    );
}

#[test]
fn passive_cohesion_and_at_rest_layers() {
    let p = Lateral::rankine_passive(rad(30.0), 5e3).unwrap();
    close(p.coefficient, 3.0, 1e-14);
    close(p.cohesion, 10e3 * math::sqrt(3.0), 1e-14);
    assert_eq!(Lateral::at_rest(rad(30.0), 1.0).unwrap().cohesion, 0.0);
    fails(Lateral::rankine_active(0.5, -1.0), "ENG-E-0010", "cohesion");
    fails(
        Lateral::rankine_passive(0.5, -1.0),
        "ENG-E-0010",
        "cohesion",
    );
}

#[test]
fn ground_errors() {
    let good = Ground {
        layers: vec![layer(3.0, 18e3, 20e3, Lateral::cohesionless(0.3))],
        water: Some(Water {
            depth: 1.0,
            unit_weight: 10e3,
        }),
        surcharge: 0.0,
    };
    let check = |change: &dyn Fn(&mut Ground), code: &str, text: &str| {
        let mut g = good.clone();
        change(&mut g);
        fails(g.pressure(Crack::Dry), code, text);
    };
    check(&|g| g.layers.clear(), "ENG-E-0010", "one layer");
    check(&|g| g.layers[0].thickness = 0.0, "ENG-E-0010", "thickness");
    check(
        &|g| g.layers[0].unit_weight = -1.0,
        "ENG-E-0010",
        "unit weight",
    );
    check(
        &|g| g.layers[0].saturated_unit_weight = f64::NAN,
        "ENG-E-0008",
        "saturated",
    );
    check(
        &|g| g.layers[0].saturated_unit_weight = 9e3,
        "ENG-E-0010",
        "lighter than water",
    );
    check(
        &|g| g.layers[0].lateral.coefficient = -0.1,
        "ENG-E-0010",
        "coefficient",
    );
    check(
        &|g| g.layers[0].lateral.cohesion = f64::NAN,
        "ENG-E-0008",
        "cohesion",
    );
    check(&|g| g.surcharge = -1.0, "ENG-E-0010", "surcharge");
    check(
        &|g| {
            g.water = Some(Water {
                depth: -0.1,
                unit_weight: 10e3,
            })
        },
        "ENG-E-0010",
        "water table",
    );
    check(
        &|g| {
            g.water = Some(Water {
                depth: 0.1,
                unit_weight: 0.0,
            })
        },
        "ENG-E-0010",
        "water",
    );
    check(
        &|g| g.layers.push(layer(1e-20, 1.0, 2e4, g.layers[0].lateral)),
        "ENG-E-0010",
        "too thin",
    );
    fails(
        good.pressure(Crack::Filled { unit_weight: 0.0 }),
        "ENG-E-0010",
        "crack",
    );
    // The buoyant weight does not matter above the table.
    let mut light = good;
    light.layers[0].saturated_unit_weight = 9e3;
    light.water = Some(Water {
        depth: 3.0,
        unit_weight: 10e3,
    });
    assert!(light.pressure(Crack::Dry).is_ok());
}

#[test]
fn distributions_and_point_forces() {
    let s = |top, bottom| Segment {
        top,
        bottom,
        at_top: 1e3,
        at_bottom: 3e3,
    };
    // 1 to 2 m and 3 to 4 m, nothing between: 2 kN/m each, at 7/12 m below each top.
    let d = Distribution::new(vec![s(1.0, 2.0), s(3.0, 4.0)]).unwrap();
    assert_eq!(d.above(1.0).unwrap(), Cut::ZERO);
    close(d.above(3.0).unwrap().force, 2e3, 1e-14);
    let r = d.resultant().unwrap();
    close(
        r.moment,
        2e3 * (3.0 - 7.0 / 12.0) + 2e3 * (1.0 - 7.0 / 12.0),
        1e-13,
    );
    fails(d.above(4.001), "ENG-E-0010", "extend");
    fails(d.above(-0.1), "ENG-E-0010", "negative");
    fails(d.above(f64::NAN), "ENG-E-0008", "depth");
    fails(Distribution::new(vec![]), "ENG-E-0010", "one segment");
    fails(
        Distribution::new(vec![s(1.0, 2.0), s(1.9, 3.0)]),
        "ENG-E-0010",
        "overlaps",
    );
    fails(
        Distribution::new(vec![s(-0.1, 2.0)]),
        "ENG-E-0010",
        "surface",
    );
    fails(Distribution::linear(0.0, 1.0, 1.0), "ENG-E-0010", "bottom");
    fails(
        Distribution::linear(1.0, f64::NAN, 1.0),
        "ENG-E-0008",
        "pressure",
    );

    let p = PointForce {
        force: 7e3,
        depth: 2.0,
    };
    assert_eq!(p.above(1.999).unwrap(), Cut::ZERO);
    assert_eq!(
        p.above(2.0).unwrap(),
        Cut {
            force: 7e3,
            moment: 0.0
        }
    );
    assert_eq!(
        p.above(5.0).unwrap(),
        Cut {
            force: 7e3,
            moment: 21e3
        }
    );
    fails(
        PointForce {
            force: 1.0,
            depth: -1.0,
        }
        .above(1.0),
        "ENG-E-0010",
        "negative",
    );
    fails(
        PointForce {
            force: f64::NAN,
            depth: 1.0,
        }
        .above(1.0),
        "ENG-E-0008",
        "force",
    );
}

#[test]
fn line_and_strip_match_the_half_space() {
    let line = LineLoad {
        load: 30e3,
        distance: 1.7,
        wall_factor: 1.0,
    };
    let strip = StripLoad {
        pressure: 25e3,
        near: 0.6,
        far: 2.9,
        wall_factor: 1.0,
    };
    for depth in [0.05, 0.9, 4.0, 11.0] {
        // Flamant: radial stress 2P·cos θ/(πr), turned to the horizontal.
        let flamant = |p: f64, x: f64| {
            let theta = math::atan2(x, depth);
            let r = math::hypot(x, depth);
            2.0 * p * math::cos(theta) / (PI * r) * math::sin(theta) * math::sin(theta)
        };
        close(line.pressure_at(depth).unwrap(), flamant(30e3, 1.7), 1e-12);
        let n = 20_000;
        let dx = 2.3 / f64::from(n);
        let sum: f64 = (0..n)
            .map(|i| flamant(25e3 * dx, 0.6 + (f64::from(i) + 0.5) * dx))
            .sum();
        close(strip.pressure_at(depth).unwrap(), sum, 1e-6);
        let [f, m] = integrate(|z| line.pressure_at(z).unwrap(), depth, 20_000);
        let cut = line.above(depth).unwrap();
        close(cut.force, f, 1e-6);
        close(cut.moment, m, 1e-6);
        let [f, m] = integrate(|z| strip.pressure_at(z).unwrap(), depth, 20_000);
        let cut = strip.above(depth).unwrap();
        close(cut.force, f, 1e-6);
        close(cut.moment, m, 1e-6);
    }
    // The factor only scales.
    let rigid = LineLoad {
        wall_factor: 2.0,
        ..line
    };
    close(
        rigid.above(3.0).unwrap().force,
        2.0 * line.above(3.0).unwrap().force,
        1e-14,
    );
    // An endless strip from a rigid wall is a uniform load with K = 1.
    let wide = StripLoad {
        pressure: 25e3,
        near: 0.0,
        far: 1e7,
        wall_factor: 2.0,
    };
    close(wide.pressure_at(0.0).unwrap(), 25e3, 1e-12);
    close(wide.pressure_at(3.0).unwrap(), 25e3, 1e-5);
    assert_eq!(strip.pressure_at(0.0).unwrap(), 0.0);
    assert_eq!(strip.above(0.0).unwrap(), Cut::ZERO);
}

/// USACE EM 1110-2-2502 (1989), appendix M, example 10b, pages M-60 to M-62. The manual measures
/// α of `2q/π·(β − sin β·cos 2α)` to the middle of the strip (figure 3-27); the elastic solution
/// needs the bisector of β. Its table comes out with its α, and ours with the bisector.
#[test]
fn strip_example_of_em_1110_2_2502() {
    const FT: f64 = 0.3048;
    const KSF: f64 = 47_880.258_98;
    let strip = StripLoad {
        pressure: 0.5 * KSF,
        near: 2.0 * FT,
        far: 8.0 * FT,
        wall_factor: 2.0,
    };
    let table = [
        [1.25, 0.239],
        [2.5, 0.296],
        [5.0, 0.201],
        [7.5, 0.113],
        [10.0, 0.064],
        [12.5, 0.039],
        [15.0, 0.025],
        [17.5, 0.017],
        [20.0, 0.012],
        [22.5, 0.008],
        [25.0, 0.006],
    ];
    for [z, ksf] in table {
        let (a, b) = (math::atan(2.0 / z), math::atan(8.0 / z));
        let with = |alpha: f64| (b - a - math::sin(b - a) * math::cos(2.0 * alpha)) / PI;
        assert!((with(math::atan(5.0 / z)) - ksf).abs() < 0.0011, "{z} ft");
        let p = strip.pressure_at(z * FT).unwrap() / KSF;
        close(p, with((a + b) / 2.0), 1e-12);
    }
    // Straight lines between those points give the 2.06 k/ft at 18.92 ft of the manual. The
    // elastic force is 0.5·(2/π)·25·(atan 8/25 − atan 2/25) = 1.830 k/ft: its angle adds 12 %.
    let lines = Distribution::new(
        [[0.0, 0.0]]
            .iter()
            .chain(&table)
            .zip(&table)
            .map(|(a, b)| Segment {
                top: a[0],
                bottom: b[0],
                at_top: a[1],
                at_bottom: b[1],
            })
            .collect(),
    )
    .unwrap()
    .resultant()
    .unwrap();
    assert!((lines.force - 2.06).abs() < 0.005, "{}", lines.force);
    assert!((lines.arm().unwrap() - 18.92).abs() < 0.1, "{lines:?}");
    let cut = strip.above(25.0 * FT).unwrap();
    assert!(
        (cut.force / (KSF * FT) - 1.830).abs() < 0.001,
        "{}",
        cut.force / (KSF * FT)
    );
}

#[test]
fn surface_load_errors() {
    let line = LineLoad {
        load: 1.0,
        distance: 1.0,
        wall_factor: 1.0,
    };
    fails(
        LineLoad { load: -1.0, ..line }.above(1.0),
        "ENG-E-0010",
        "line load",
    );
    fails(
        LineLoad {
            distance: 0.0,
            ..line
        }
        .pressure_at(1.0),
        "ENG-E-0010",
        "distance",
    );
    fails(
        LineLoad {
            wall_factor: 0.0,
            ..line
        }
        .above(1.0),
        "ENG-E-0010",
        "wall factor",
    );
    fails(line.pressure_at(-1.0), "ENG-E-0010", "depth");
    fails(line.above(f64::NAN), "ENG-E-0008", "depth");
    let strip = StripLoad {
        pressure: 1.0,
        near: 1.0,
        far: 2.0,
        wall_factor: 1.0,
    };
    fails(
        StripLoad {
            pressure: -1.0,
            ..strip
        }
        .above(1.0),
        "ENG-E-0010",
        "strip",
    );
    fails(
        StripLoad {
            near: -1.0,
            ..strip
        }
        .above(1.0),
        "ENG-E-0010",
        "near edge",
    );
    fails(
        StripLoad { far: 1.0, ..strip }.above(1.0),
        "ENG-E-0010",
        "beyond",
    );
    fails(
        StripLoad {
            wall_factor: f64::NAN,
            ..strip
        }
        .pressure_at(1.0),
        "ENG-E-0008",
        "factor",
    );
    fails(strip.pressure_at(-1.0), "ENG-E-0010", "depth");
}
