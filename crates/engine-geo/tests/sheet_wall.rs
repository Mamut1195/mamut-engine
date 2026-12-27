//! Embedded walls against published examples, closed solutions and independent calculations.
use engine_core::math;
use engine_core::EResult;
use engine_geo::earth_pressure::{Distribution, Lateral, Segment};
use engine_geo::sheet_wall::*;

fn close(value: f64, expected: f64, tolerance: f64) {
    assert!(
        (value - expected).abs() <= tolerance * expected.abs(),
        "{value} instead of {expected}"
    );
}

fn layer(thickness: f64, weight: f64, active: f64, passive: f64) -> WallLayer {
    WallLayer {
        thickness,
        unit_weight: weight,
        saturated_unit_weight: weight + 2e3,
        active: Lateral::cohesionless(active),
        passive: Lateral::cohesionless(passive),
        drainage: Drainage::Drained,
    }
}

fn segment(top: f64, bottom: f64, at_top: f64, at_bottom: f64) -> Segment {
    Segment {
        top,
        bottom,
        at_top,
        at_bottom,
    }
}

/// Caltrans, Trenching and Shoring Manual, example 7-1A: soldier piles every 8 ft, in ft and
/// kip. The forces are per pile, so the widths go into the coefficients: 8 ft above the
/// excavation, and 2 ft, with an arching factor of 2.8, under it.
#[test]
fn published_cantilever() -> EResult<()> {
    let layers = [
        layer(15.0, 0.125, 0.271 * 8.0, 0.0),
        layer(20.0, 0.125, 0.271 * 2.0, 3.69 * 2.8 * 2.0),
    ];
    let mut conditions = Conditions::dry(15.0);
    conditions.extra = Some(Distribution::linear(15.0, 0.072 * 8.0, 0.072 * 8.0)?);
    let wall = cantilever(&layers, &conditions)?;
    close(wall.toe, 15.0 + 13.526, 2e-4);
    let turn = wall.pressure.segments().last().unwrap();
    close(turn.top, wall.toe - 3.351, 2e-4);
    close(turn.at_bottom, 72.766, 1e-3);
    let largest = wall.largest_moment()?;
    close(largest.moment, 379.90, 1e-3);
    close(largest.depth, 21.0, 1e-3);
    let toe = wall.section(wall.toe)?;
    assert!(toe.shear.abs() < 1e-9 && toe.moment.abs() < 1e-9, "{toe:?}");
    Ok(())
}

/// The same manual, example 8-1: an anchor 10 ft deep in a cut of 25 ft, with a trapezoid of
/// apparent pressure above the bottom and Rankine under it. In ft and lb. The manual prints an
/// anchor force of 14387, but its shear forces above and below the anchor, 6228 and 8026, add
/// 14254, which is also the balance of its own pressures.
#[test]
fn published_free_earth() -> EResult<()> {
    let layers = [
        layer(25.0, 115.0, 0.0, 0.0),
        layer(20.0, 115.0, 1.0 / 3.0, 4.7),
    ];
    let mut conditions = Conditions::dry(25.0);
    let top = 20.0 / 3.0;
    conditions.extra = Some(Distribution::new(vec![
        segment(0.0, top, 0.0, 934.4),
        segment(top, 15.0, 934.4, 934.4),
        segment(15.0, 25.0, 934.4, 0.0),
    ])?);
    let wall = free_earth(&layers, &conditions, 10.0)?;
    close(wall.toe, 25.0 + 4.89, 5e-4);
    close(wall.support.unwrap().force, 14254.0, 1e-3);
    let largest = wall.largest_moment()?;
    close(largest.moment, 22494.0, 1e-3);
    assert_eq!(largest.depth, 10.0);
    let shear = wall.largest_shear()?;
    close(shear.shear.abs(), 8026.0, 2e-3);
    Ok(())
}

/// Dry sand, H = 5 m: `Ka·(H + d)³ = Kp·d³` for Blum, the moments about the support for the free
/// toe, and the elastic line, summed here, for the fixed one.
#[test]
fn dry_sand_by_hand() -> EResult<()> {
    let (h, ka, kp, weight) = (5.0, 0.30, 4.1, 18e3);
    let layers = [layer(30.0, weight, ka, kp)];
    let conditions = Conditions::dry(h);
    let blum = cantilever_blum(&layers, &conditions)?;
    close(blum.toe, h + h / (math::cbrt(kp / ka) - 1.0), 1e-10);
    let d = blum.toe - h;
    let force = weight / 2.0 * (kp * d * d - ka * blum.toe * blum.toe);
    close(blum.toe_force, force, 1e-9);
    // The complete balance needs more depth, less than a fifth more.
    let whole = cantilever(&layers, &conditions)?.toe - h;
    assert!(whole > d && whole < 1.2 * d, "{whole} {d}");

    let support = 1.25;
    let free = free_earth(&layers, &conditions, support)?;
    let (t, d) = (free.toe, free.toe - h);
    let push = ka * t * t * (2.0 * t / 3.0 - support);
    close(push, kp * d * d * (h + 2.0 * d / 3.0 - support), 1e-9);
    let force = weight / 2.0 * (ka * t * t - kp * d * d);
    close(free.support.unwrap().force, force, 1e-9);

    let fixed = fixed_earth(&layers, &conditions, support)?;
    assert!(fixed.toe > free.toe && fixed.toe_force > 0.0);
    let held = fixed.support.unwrap().force;
    assert!(held < force);
    let moment = |z: f64| {
        let d = (z - h).max(0.0);
        weight / 6.0 * (ka * z * z * z - kp * d * d * d) - held * (z - support).max(0.0)
    };
    assert!(moment(fixed.toe).abs() < 1e-3);
    let steps = 200_000;
    let (mut sum, mut size) = (0.0, 0.0);
    for i in 0..steps {
        let t = (f64::from(i) + 0.5) / f64::from(steps);
        let arm = t * (fixed.toe - support);
        let part = moment(support + arm) * arm;
        sum += part;
        size += part.abs();
    }
    assert!(sum.abs() < 1e-8 * size, "{sum} {size}");
    Ok(())
}

/// Clay with φ = 0 in total stresses under sand with water: moments by hand about the anchor.
#[test]
fn clay_under_sand_with_water() -> EResult<()> {
    let strength = 60e3;
    let clay = WallLayer {
        active: Lateral::rankine_active(0.0, strength)?,
        passive: Lateral::rankine_passive(0.0, strength)?,
        drainage: Drainage::Undrained,
        ..layer(20.0, 17e3, 0.0, 0.0)
    };
    let layers = [layer(6.0, 18e3, 0.3, 4.0), clay];
    let mut conditions = Conditions::dry(6.0);
    conditions.surcharge = 10e3;
    conditions.water_behind = Some(2.0);
    conditions.water_front = Some(5.0);
    conditions.water_unit_weight = 10e3;
    let wall = free_earth(&layers, &conditions, 1.0)?;
    // Sand: effective stress 10 kPa, 46 at the water, 86 at the clay. Water 40 kPa behind and 10
    // in front. Clay: total stress 126 kPa behind and 10 in front, net 126 − 10 − 4·60 = −124.
    let trapezoid = |top: f64, h: f64, a: f64, b: f64| {
        let force = (a + b) / 2.0 * h;
        (force, h * h * (a + 2.0 * b) / 6.0 + force * (top - 1.0))
    };
    let parts = [
        trapezoid(0.0, 2.0, 3.0, 13.8),
        trapezoid(2.0, 4.0, 13.8, 25.8),
        trapezoid(2.0, 4.0, 0.0, 40.0),
        trapezoid(5.0, 1.0, 0.0, -10.0),
    ];
    let force: f64 = parts.iter().map(|p| p.0).sum();
    let moment: f64 = parts.iter().map(|p| p.1).sum();
    // 124·d·(5 + d/2) = moment
    let d = -5.0 + math::sqrt(25.0 + 2.0 * moment / 124.0);
    close(wall.toe, 6.0 + d, 1e-9);
    close(wall.support.unwrap().force, 1e3 * (force - 124.0 * d), 1e-9);
    // Clay that cannot hold: 4·su under the stress at the bottom.
    let weak = WallLayer {
        active: Lateral::rankine_active(0.0, 25e3)?,
        passive: Lateral::rankine_passive(0.0, 25e3)?,
        ..clay
    };
    assert!(free_earth(&[layers[0], weak], &conditions, 1.0).is_err());
    Ok(())
}

/// Water around the toe: the same pressure on both sides there, between the still ones; and the
/// bottom that boils is an error.
#[test]
fn water_around_the_toe() -> EResult<()> {
    let layers = [layer(30.0, 18e3, 0.3, 4.0)]; // 20 kN/m³ saturated
    let mut conditions = Conditions::dry(5.0);
    conditions.water_behind = Some(1.0);
    conditions.water_front = Some(5.0);
    conditions.water_unit_weight = 10e3;
    let still = free_earth(&layers, &conditions, 1.0)?;
    conditions.seepage = true;
    let flow = free_earth(&layers, &conditions, 1.0)?;
    // By hand, with d under the excavation: head 4 m over a path of 4 + 2d.
    let d = flow.toe - 5.0;
    let i = 4.0 / (4.0 + 2.0 * d);
    let (down, up) = (10e3 * (1.0 - i), 10e3 * (1.0 + i));
    close(down * (4.0 + d), up * d, 1e-12);
    let vertical = 18e3 + (20e3 - down) * (4.0 + d);
    let net = 0.3 * vertical - 4.0 * (20e3 - up) * d;
    let last = flow.pressure.segments().last().unwrap();
    close(last.at_bottom, net, 1e-9);
    assert!(flow.toe != still.toe);
    // Light soil: with 11 kN/m³ and this head it boils to 18 m of depth and beyond.
    let light = WallLayer {
        unit_weight: 11e3,
        saturated_unit_weight: 11e3,
        ..layers[0]
    };
    let light = [WallLayer {
        thickness: 20.0,
        ..light
    }];
    let error = free_earth(&light, &conditions, 1.0).unwrap_err();
    assert!(error.message.contains("lifts"), "{error}");
    Ok(())
}

fn staged() -> (StagedWall, [Stage; 3]) {
    let soil = |thickness, weight, [ka, ca]: [f64; 2], [kp, cp]: [f64; 2]| WallLayer {
        active: Lateral {
            cohesion: ca,
            ..Lateral::cohesionless(ka)
        },
        passive: Lateral {
            cohesion: cp,
            ..Lateral::cohesionless(kp)
        },
        ..layer(thickness, weight, 0.0, 0.0)
    };
    let wall = StagedWall {
        layers: vec![
            SpringLayer {
                soil: soil(4.0, 18e3, [0.33, 0.0], [3.5, 0.0]),
                at_rest: 0.5,
                subgrade: 1.5e7,
            },
            SpringLayer {
                soil: soil(9.0, 19e3, [0.27, -4e3], [5.0, 18e3]),
                at_rest: 0.45,
                subgrade: 4e7,
            },
        ],
        length: 11.0,
        stiffness: 5e7,
        initial_water: Some(2.0),
        mesh: 0.25,
    };
    let support = |depth, stiffness, preload, strength| Support {
        depth,
        stiffness,
        preload,
        strength,
    };
    let stage = |excavation, place| Stage {
        conditions: Conditions {
            surcharge: 10e3,
            water_behind: Some(2.0),
            water_front: Some(excavation),
            water_unit_weight: 10e3,
            ..Conditions::dry(excavation)
        },
        place,
        remove: vec![],
    };
    let stages = [
        stage(2.5, vec![support(1.5, 3e7, 20e3, f64::INFINITY)]),
        stage(6.0, vec![support(4.5, 5e7, 0.0, 60e3)]),
        stage(7.0, vec![]),
    ];
    (wall, stages)
}

/// Two soils, still water, a preloaded strut, one that yields and three excavations, against
/// finite differences with springs at the nodes, written apart with its own pressures. Their
/// values are those of 220 and 440 pieces taken to the limit; the error of both is the last digit.
#[test]
fn staged_wall_against_finite_differences() -> EResult<()> {
    let (wall, stages) = staged();
    let results = wall.run(&stages)?;
    // Deflection of the top and at 6 m, and force of the first strut.
    let expected = [
        [7.079e-3, 2.831e-4, 20e3],
        [2.449e-3, 1.4242e-2, 125.39e3],
        [-2.616e-3, 3.3517e-2, 155.67e3],
    ];
    for (result, [top, middle, strut]) in results.iter().zip(expected) {
        let at_6 = result.wall.iter().find(|p| p.depth == 6.0).unwrap();
        close(result.wall[0].deflection, top, 2e-3);
        close(at_6.deflection, middle, 2e-3);
        close(result.supports[0], strut, 2e-3);
        // The forces close at the toe.
        let toe = result.wall.last().unwrap();
        assert!(toe.shear.abs() < 1e-3 && toe.moment.abs() < 1e-2, "{toe:?}");
    }
    let last = &results[2];
    assert_eq!(last.supports[1], 60e3); // it yields
    let at_6 = last.wall.iter().find(|p| p.depth == 6.0).unwrap();
    close(at_6.moment, -206.46e3, 1e-3);

    // The same stage again changes nothing, and without the first strut the wall falls or moves.
    let mut more = stages.to_vec();
    more.push(more[2].clone());
    let again = wall.run(&more)?;
    close(again[3].supports[0], last.supports[0], 1e-9);
    close(again[3].wall[0].deflection, last.wall[0].deflection, 1e-9);
    more[3].conditions.excavation = 2.5;
    more[3].conditions.water_front = Some(2.5);
    more[3].remove = vec![0];
    let filled = wall.run(&more)?;
    assert_eq!(filled[3].supports[0], 0.0);
    // Filling again does not bring the wall back: the ground yielded.
    let first = &results[0].wall;
    assert!(filled[3].wall[0].deflection > 2.0 * first[0].deflection);
    more.push(Stage {
        remove: vec![0],
        ..more[2].clone()
    });
    assert!(wall.run(&more).is_err()); // it was already removed
    Ok(())
}

/// With a support at the top, the wall on springs falls at the depth of the free earth support.
#[test]
fn springs_fall_at_the_limit() -> EResult<()> {
    let soil = layer(30.0, 18e3, 0.3, 4.1);
    let limit = free_earth(&[soil], &Conditions::dry(6.0), 0.0)?;
    let run = |length: f64| {
        let wall = StagedWall {
            layers: vec![SpringLayer {
                soil,
                at_rest: 0.5,
                subgrade: 5e7,
            }],
            length,
            stiffness: 1e8,
            initial_water: None,
            mesh: 0.25,
        };
        let stage = |excavation, place| Stage {
            conditions: Conditions::dry(excavation),
            place,
            remove: vec![],
        };
        let strut = Support {
            depth: 0.0,
            stiffness: 1e9,
            preload: 0.0,
            strength: f64::INFINITY,
        };
        wall.run(&[stage(0.0, vec![strut]), stage(6.0, vec![])])
    };
    let held = run(limit.toe * 1.003)?;
    assert!(held[1].passive_used > 0.98, "{}", held[1].passive_used);
    close(held[1].supports[0], limit.support.unwrap().force, 0.01);
    let moment = limit.largest_moment()?.moment;
    let least = held[1].wall.iter().map(|p| p.moment);
    close(least.fold(0.0, f64::min), moment, 0.01);
    let error = run(limit.toe * 0.997).unwrap_err();
    assert!(error.message.starts_with("Stage 2"), "{error}");
    Ok(())
}

#[test]
fn bottom_of_the_excavation() -> EResult<()> {
    // Caltrans, example 10-2, in ft and lb: 39.9 kip/ft over 25.95.
    let clay = ClayBottom {
        excavation: 30.0,
        width: 15.0,
        unit_weight: 120.0,
        surcharge: 300.0,
        strength: 500.0,
    };
    let heave = |firm| clay.terzaghi(500.0, firm, 7.6);
    close(heave(None)?.unwrap(), 39_900.0 / 25_950.0, 1e-12);
    assert_eq!(heave(Some(10.5))?, heave(None)?);
    close(heave(Some(5.0))?.unwrap(), 19_000.0 / 4_500.0, 1e-12);
    assert_eq!(heave(Some(3.0))?, None); // the sides hold it
                                         // Its chart gives 7.6 for this excavation.
    let factor = skempton(30.0, 15.0, 45.0)?;
    close(factor, 7.6, 0.02);
    close(clay.bjerrum_eide(factor)?, factor * 500.0 / 3900.0, 1e-12);

    // Head under the prism: h/π·Re asin(1 + i·x/D), averaged over x from 0 to D/2.
    let piping = Piping {
        head: 5.0,
        embedment: 4.0,
        saturated_unit_weight: 20e3,
        water_unit_weight: 10e3,
    };
    let steps = 100_000;
    let mean = (0..steps).map(|i| {
        let t = (f64::from(i) + 0.5) / f64::from(steps);
        let x = 0.5 * t * t;
        let sine = (math::sqrt(4.0 + x * x) - x) / 2.0;
        math::asin(sine) / std::f64::consts::PI * 2.0 * t / f64::from(steps)
    });
    close(
        piping.prism_factor()?,
        4.0 / (5.0 * mean.sum::<f64>()),
        1e-9,
    );
    close(
        piping.exit_factor()?,
        4.0 * std::f64::consts::PI / 5.0,
        1e-12,
    );

    // The end of the free length is on the plane that rises from the foot at 45° + φ/2.
    let (tilt, phi) = (0.35, 0.6);
    let length = free_length(2.0, 9.0, tilt, phi)?;
    let (x, z) = (length * math::cos(tilt), 2.0 + length * math::sin(tilt));
    let plane = std::f64::consts::FRAC_PI_4 + phi / 2.0;
    close((9.0 - z) / x, math::tan(plane), 1e-12);
    assert!(free_length(2.0, 9.0, 20.0, phi).is_err());
    Ok(())
}

/// Clay whose strength is `su` at the top of the layer and grows `gradient` per metre.
fn clay(thickness: f64, su: f64, gradient: f64) -> EResult<WallLayer> {
    Ok(WallLayer {
        thickness,
        unit_weight: 17e3,
        saturated_unit_weight: 18e3,
        active: Lateral::rankine_active(0.0, su)?.with_gradient(-2.0 * gradient),
        passive: Lateral::rankine_passive(0.0, su)?.with_gradient(2.0 * gradient),
        drainage: Drainage::Undrained,
    })
}

/// Two clays, one that gains strength with the depth and one that loses it, cut by the water and
/// by the bottom of the excavation, against the sum of 400,000 strips.
#[test]
fn strength_that_changes_with_the_depth() -> EResult<()> {
    let layers = [clay(5.0, 14e3, 1.5e3)?, clay(25.0, 45e3, -0.6e3)?];
    let mut conditions = Conditions::dry(6.0);
    conditions.surcharge = 8e3;
    conditions.water_behind = Some(2.0);
    conditions.water_front = Some(6.0);
    let support = 1.5;
    let wall = free_earth(&layers, &conditions, support)?;
    let strength = |z: f64| {
        if z < 5.0 {
            14e3 + 1.5e3 * z
        } else {
            45e3 - 0.6e3 * (z - 5.0)
        }
    };
    let net = |z: f64| {
        let vertical = 17e3 * z.min(2.0) + 18e3 * (z - 2.0).max(0.0);
        let behind = (vertical + 8e3 - 2.0 * strength(z)).max(0.0);
        let front = if z > 6.0 {
            18e3 * (z - 6.0) + 2.0 * strength(z)
        } else {
            0.0
        };
        behind - front
    };
    let n = 400_000;
    let h = wall.toe / f64::from(n);
    let (mut force, mut moment, mut size) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let z = (f64::from(i) + 0.5) * h;
        force += net(z) * h;
        moment += net(z) * h * (z - support);
        size += (net(z) * h * (z - support)).abs();
    }
    assert!(moment.abs() < 1e-5 * size, "{moment} of {size}");
    close(wall.support.unwrap().force, force, 1e-4);
    Ok(())
}

/// With a strength that grows faster than half the weight, the pressure starts positive under the
/// surcharge and ends at zero.
#[test]
fn a_strength_that_outgrows_the_weight() -> EResult<()> {
    // p = 30 + 17·z − 2·(5 + 11·z) = 20 − 5·z kPa, zero at 4 m.
    let layers = [clay(12.0, 5e3, 11e3)?];
    let mut conditions = Conditions::dry(5.0);
    conditions.surcharge = 30e3;
    let wall = free_earth(&layers, &conditions, 0.5)?;
    let first = wall.pressure.segments()[0];
    close(first.bottom, 4.0, 1e-12);
    close(first.at_top, 20e3, 1e-12);
    let next = wall.pressure.segments()[1];
    assert!(next.at_top.abs() < 1e-9 && next.at_bottom.abs() < 1e-9);
    Ok(())
}

/// By stages, against the same clay in 200 layers, each with its mean strength.
#[test]
fn stages_in_a_clay_whose_strength_grows() -> EResult<()> {
    let spring = |soil| SpringLayer {
        soil,
        at_rest: 0.8,
        subgrade: 1e7,
    };
    let (parts, depth) = (200, 14.0);
    let h = depth / f64::from(parts);
    let mut thin = Vec::new();
    for i in 0..parts {
        let middle = (f64::from(i) + 0.5) * h;
        thin.push(spring(clay(h, 12e3 + 3e3 * middle, 0.0)?));
    }
    let wall = |layers| StagedWall {
        layers,
        length: 13.0,
        stiffness: 4e7,
        initial_water: None,
        mesh: 0.1,
    };
    let dig = |excavation, place| Stage {
        conditions: Conditions::dry(excavation),
        place,
        remove: vec![],
    };
    let strut = Support {
        depth: 1.0,
        stiffness: 3e7,
        preload: 2e4,
        strength: f64::INFINITY,
    };
    let stages = [dig(2.0, vec![strut]), dig(5.5, vec![])];
    let whole = wall(vec![spring(clay(depth, 12e3, 3e3)?)]).run(&stages)?;
    let layered = wall(thin).run(&stages)?;
    let most = |r: &StageResult| r.wall.iter().fold(0.0, |m: f64, p| m.max(p.moment.abs()));
    for (a, b) in whole.iter().zip(&layered) {
        close(most(a), most(b), 1e-3);
        close(a.passive_used, b.passive_used, 1e-3);
    }
    close(whole[1].supports[0], layered[1].supports[0], 1e-3);
    // With the strength of the top everywhere it does not hold.
    assert!(wall(vec![spring(clay(depth, 12e3, 0.0)?)])
        .run(&stages)
        .is_err());
    Ok(())
}
