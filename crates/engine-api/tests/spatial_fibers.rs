//! SOURCE: own derivation, provenance/ENG-ELM-016.md. No published values or oracles.
use engine_api::{
    Dimension, Dof, FiberArea, FiberBar, FiberPatch, PushoverOptions, Results, SpatialFiberBar,
    Structure, UnitSystem,
};
use engine_core::math;
use engine_design::section::{
    Bar, Concrete, Reduction, Section, SectionStrength, Shape, Steel, StrainLimits,
};
use engine_laws::section::{polygon, SpatialFiber, SpatialFiberSection};
use engine_laws::uniaxial::{ParabolicConcrete, ParabolicConcreteParams, SteelBilinearKinematic};
use std::sync::Arc;

type Checked = Result<(), Box<dyn std::error::Error>>;

const HEIGHT: f64 = 3.0;

#[test]
fn concrete_l_section_gives_the_exact_forces_of_its_strains() -> Checked {
    let outline = vec![
        [0.0, 0.0],
        [0.7, 0.0],
        [0.7, 0.2],
        [0.25, 0.2],
        [0.25, 0.5],
        [0.0, 0.5],
    ];
    let bars = [
        [0.05, 0.05],
        [0.65, 0.05],
        [0.65, 0.15],
        [0.05, 0.45],
        [0.2, 0.45],
    ];
    let (fc, fy, area) = (25e6, 420e6, 5e-4);
    let steel = Steel::elastic_plastic(200e9, fy)?;
    let reinforcement = bars.map(|[y, z]| Bar { area, y, z }).to_vec();
    let section = Section::new(
        Shape::polygon(outline.clone())?,
        Concrete::parabola(fc, 0.002, 2.0)?,
    )
    .with_bars(reinforcement, steel)?;
    let limits = StrainLimits {
        crushing: 0.002,
        uniform: None,
        steel: None,
    };
    let exact = SectionStrength::new(section, limits, Reduction::none())?;

    let laws: Vec<Arc<dyn engine_contracts::UniaxialLaw>> = vec![
        Arc::new(ParabolicConcrete::new(ParabolicConcreteParams {
            fc,
            ec0: 0.002,
            fcu: 0.2 * fc,
            ecu: 0.006,
        })?),
        Arc::new(SteelBilinearKinematic::new(200e9, fy, 0.0)?),
    ];
    let cells = polygon(&outline, &[], [140, 100])?;
    let fiber = |area, [y, z]: [f64; 2], law| SpatialFiber { area, y, z, law };
    let mut fibers: Vec<_> = cells.iter().map(|c| fiber(c.area, c.center, 0)).collect();
    fibers.extend(bars.map(|at| fiber(area, at, 1)));
    let section = SpatialFiberSection::new(laws, fibers, 1.0)?;
    for angle in [0.7, 2.4, -1.9] {
        let point = exact.strength_toward(-4e5, angle)?.ok_or("no strength")?;
        let (sin, cos) = (math::sin(angle), math::cos(angle));
        let along = |p: &[f64; 2]| cos * p[0] + sin * p[1];
        let face = outline.iter().map(along).fold(f64::NEG_INFINITY, f64::max);
        let far = bars.iter().map(along).fold(f64::INFINITY, f64::min);
        let slope = (point.face_strain - point.bar_strain) / (face - far);
        let strains = [point.face_strain - slope * face, slope * sin, -slope * cos];
        let start = engine_contracts::SectionLaw::initial_state(&section);
        let mut trial = start.clone();
        let (found, _) = section.bend(strains, &start, &mut trial)?;
        // The exact section takes away the concrete behind each bar; here it stays.
        let mut expected = point.force;
        for [y, z] in bars {
            let ratio = (strains[0] + strains[1] * z - strains[2] * y).min(0.0) / -0.002;
            let extra = -fc * ratio * (2.0 - ratio) * area;
            for (sum, arm) in expected.iter_mut().zip([1.0, z, -y]) {
                *sum += extra * arm;
            }
        }
        for (value, expected) in found.iter().zip(expected) {
            assert!(
                (value - expected).abs() < 1e3,
                "{angle} {found:?} {expected:?}"
            );
        }
    }
    Ok(())
}

fn push(
    s: &Structure,
    control: (u32, Dof),
    targets: &[f64],
    step: f64,
) -> Result<Results, Box<dyn std::error::Error>> {
    Ok(s.pushover(&PushoverOptions {
        gravity: vec![("P".into(), 1.0)],
        lateral: "H".into(),
        eccentricity: 0.0,
        control: control.into(),
        targets: targets.to_vec(),
        step,
        second_order: true,
        states: vec![],
        performance: None,
    })?)
}

#[test]
fn round_column_balances_the_overturning_along_any_direction() -> Checked {
    // Fully plastic, the middle of the circle, up to ±c, takes the axial force:
    // N = 2 fy [c √(R² − c²) + R² asin(c/R)] and M = 4/3 fy (R² − c²)^(3/2).
    let (radius, fy, sway) = (0.1, 250e6, 0.2);
    let c = 0.05 * radius;
    let half = math::sqrt(radius * radius - c * c);
    let angle = math::atan2(c, half);
    let axial = 2.0 * fy * (c * half + radius * radius * angle);
    let plastic = 4.0 / 3.0 * fy * half * half * half;
    let direction = [0.6, -0.8];
    let units = UnitSystem::KilonewtonMeter;
    let [force, moment] = [Dimension::FORCE, Dimension::MOMENT].map(|d| units.unit(d));
    let mut s = Structure::space().with_units(units);
    s.steel("m", &[("E", 200e6), ("fy", fy / 1e3), ("b", 0.0)]);
    let circle = FiberArea::Circle {
        material: "m".into(),
        center: [0.0; 2],
        radius,
        inner_radius: 0.0,
        rings: 12,
        sectors: 48,
    };
    s.spatial_fiber_section("s", &[circle], &[], 1e4, None);
    s.node(0, [0.0; 3]).fixed(0);
    s.node(1, [0.0, 0.0, HEIGHT]);
    s.fiber_member(1, [0, 1], "s");
    s.node_load("P", 1, [0.0, 0.0, -force.from_si(axial), 0.0, 0.0, 0.0]);
    s.node_load("H", 1, [direction[0], direction[1], 0.0, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    let results = push(&s, (1, Dof::Uy), &[-0.8 * sway], 0.01)?;
    let last = results.case("final").ok_or("final")?;
    let base = last.node(0).ok_or("base")?;
    let top = last.node(1).ok_or("top")?.displacements;
    assert!((top[0] / (0.6 * sway) - 1.0).abs() < 0.02, "{top:?}");
    let shear = math::hypot(base.reactions[0], base.reactions[1]);
    let expected = (plastic - axial * sway) / HEIGHT;
    let error = force.to_si(shear) / expected - 1.0;
    assert!(error.abs() < 0.02, "{error}");
    let section = &last.member(1).ok_or("member")?.sections[0];
    let about = [section.moment_y.ok_or("moment")?, section.moment];
    let total = moment.to_si(math::hypot(about[0], about[1]));
    assert!((total / plastic - 1.0).abs() < 0.01, "{total} {plastic}");
    let axis = section.axial_force * 1e3 / -axial;
    assert!((axis - 1.0).abs() < 1e-3, "{axis}");
    Ok(())
}

fn materials(s: &mut Structure) {
    s.concrete(
        "c",
        &[("fc", 28e6), ("ec0", 0.002), ("fcu", 5.6e6), ("ecu", 0.008)],
    );
    s.steel("a", &[("E", 200e9), ("fy", 420e6), ("b", 0.01)]);
}

/// Column of 0.4 × 0.3 m, with more steel on one face, in `parts` members.
fn column(space: bool, parts: u32, push: [f64; 2]) -> Structure {
    let mut s = if space {
        Structure::space()
    } else {
        Structure::plane()
    };
    materials(&mut s);
    if space {
        let area = FiberArea::Rectangle {
            material: "c".into(),
            y: [-0.2, 0.2],
            z: [-0.15, 0.15],
            strips: [20, 12],
        };
        let bar = |y, z, area| SpatialFiberBar {
            material: "a".into(),
            area,
            at: [y, z],
        };
        let bars = [
            bar(-0.15, -0.1, 4e-4),
            bar(-0.15, 0.1, 4e-4),
            bar(0.15, -0.1, 8e-4),
            bar(0.15, 0.1, 8e-4),
        ];
        s.spatial_fiber_section("s", &[area], &bars, 1e7, Some(0.4));
    } else {
        let patch = FiberPatch {
            material: "c".into(),
            y: [-0.2, 0.2],
            z: [-0.15, 0.15],
            strips: 20,
        };
        let bar = |y, area| FiberBar {
            material: "a".into(),
            area,
            y,
        };
        s.fiber_section(
            "s",
            &[patch],
            &[bar(-0.15, 8e-4), bar(0.15, 16e-4)],
            Some(0.4),
        );
    }
    let at = |z: f64| if space { [0.0, 0.0, z] } else { [0.0, z, 0.0] };
    s.node(0, at(0.0)).fixed(0);
    for i in 1..=parts {
        s.node(i, at(HEIGHT * f64::from(i) / f64::from(parts)));
        let member = s.fiber_member(i, [i - 1, i], "s");
        if space {
            // Local x is up, and local y is −X, as in the plane.
            member.orientation([0.0, -1.0, 0.0]);
        }
    }
    let mut load = [0.0; 6];
    load[if space { 2 } else { 1 }] = -6e5;
    s.node_load("P", parts, load);
    s.node_load("H", parts, [push[0], push[1], 0.0, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    s
}

fn forces(results: &Results) -> Vec<f64> {
    let steps = results.pushover().map(|p| p.steps.as_slice());
    steps
        .unwrap_or_default()
        .iter()
        .map(|s| s.lateral_force)
        .collect()
}

#[test]
fn column_in_space_repeats_the_cycle_of_the_plane() -> Checked {
    let targets = [0.05, -0.04, 0.02];
    let plane = push(&column(false, 1, [1e3, 0.0]), (1, Dof::Ux), &targets, 0.005)?;
    let space = push(&column(true, 1, [1e3, 0.0]), (1, Dof::Ux), &targets, 0.005)?;
    let (plane, space) = (forces(&plane), forces(&space));
    assert_eq!(plane.len(), space.len());
    let most = plane.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    let sides = [f64::min, f64::max].map(|f| plane.iter().copied().fold(0.0, f));
    assert!((sides[0] + sides[1]).abs() > 0.1 * most, "{sides:?}");
    for (a, b) in plane.iter().zip(&space) {
        assert!((a - b).abs() < 1e-5 * most, "{a} {b}");
    }
    Ok(())
}

#[test]
fn softening_along_both_axes_does_not_depend_on_the_mesh() -> Checked {
    // Past the peak, up to a drift of 3 %, along a direction that is not an axis.
    let run = |parts| {
        push(
            &column(true, parts, [600.0, 800.0]),
            (parts, Dof::Uy),
            &[0.072],
            0.004,
        )
    };
    let (one, four) = (forces(&run(1)?), forces(&run(4)?));
    let most = one.iter().fold(0.0_f64, |m, v| m.max(*v));
    let last = *one.last().ok_or("curve")?;
    assert!(last < 0.9 * most, "{last} {most}");
    assert_eq!(one.len(), four.len());
    for (a, b) in one.iter().zip(&four) {
        assert!((a - b).abs() < 0.02 * most, "{one:?} {four:?}");
    }
    Ok(())
}
