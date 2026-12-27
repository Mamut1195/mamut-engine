//! SOURCE: own derivation, provenance/ENG-ELM-018.md. No published values or oracles.
//!
//! Walls and slabs of cracked concrete against limit equilibrium, an integration of their
//! section written here, and fiber members.
use engine_api::{
    CrackedConcrete, Dof, FiberArea, PushoverOptions, ReinforcedSection, Results, ShellBars,
    SpatialFiberBar, Structure, UnitSystem,
};
use engine_core::math;
use std::f64::consts::FRAC_PI_2;

type Checked = Result<(), Box<dyn std::error::Error>>;

/// kN and m.
const FC: f64 = 30e3;
const FY: f64 = 420e3;
const THICKNESS: f64 = 0.2;

fn concrete(ft: f64) -> CrackedConcrete {
    CrackedConcrete {
        fc: FC,
        ec0: 0.002,
        fcu: 0.2 * FC,
        ecu: 0.01,
        ft,
        fracture_energy: 0.15,
        density: 0.0,
    }
}

fn bars(area: f64, z: f64, angle: f64) -> ShellBars {
    ShellBars {
        material: "steel".into(),
        area,
        z,
        angle,
    }
}

fn structure(section: &ReinforcedSection, hardening: f64) -> Structure {
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.steel("steel", &[("E", 200e6), ("fy", FY), ("b", hardening)]);
    s.reinforced_section("wall", section);
    s.allow_experimental();
    s
}

fn push(
    s: &Structure,
    control: (u32, Dof),
    target: f64,
    gravity: &[&str],
) -> Result<Results, Box<dyn std::error::Error>> {
    Ok(s.pushover(&PushoverOptions {
        gravity: gravity.iter().map(|g| (g.to_string(), 1.0)).collect(),
        lateral: "H".into(),
        eccentricity: 0.0,
        control: control.into(),
        targets: vec![target],
        step: target.abs() / 40.0,
        second_order: false,
        states: vec![],
        performance: None,
    })?)
}

#[test]
fn panel_in_shear_resists_what_its_bars_do_in_each_sense() -> Checked {
    // With both layers yielding, equilibrium across the cracks gives t = fy √(ax ay).
    let section = ReinforcedSection {
        thickness: THICKNESS,
        strips: 1,
        concrete: concrete(2e3),
        crushing_length: None,
        bars: vec![bars(1.2e-3, 0.0, 0.0), bars(5e-4, 0.0, FRAC_PI_2)],
    };
    let side = 0.5;
    for sense in [1.0, -1.0] {
        let mut s = structure(&section, 1e-3);
        let corners = [[0.0, 0.0], [side, 0.0], [side, side], [0.0, side]];
        for (i, [x, z]) in (1..).zip(corners) {
            s.node(i, [x, 0.0, z]);
        }
        s.section_shell(1, [1, 2, 3, 4], "wall", Some([1.0, 0.0, 0.0]));
        s.support(1, &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Rz]);
        s.support(2, &[Dof::Uy, Dof::Uz, Dof::Rx, Dof::Rz]);
        s.support(3, &[Dof::Uy, Dof::Rx, Dof::Rz]);
        s.support(4, &[Dof::Uy, Dof::Rx, Dof::Rz]);
        // Uniform shear on the four sides, 1 kN/m.
        for (node, x, z) in [
            (1, -1.0, -1.0),
            (2, -1.0, 1.0),
            (3, 1.0, 1.0),
            (4, 1.0, -1.0),
        ] {
            let half = sense * side / 2.0;
            s.node_load("H", node, [x * half, 0.0, z * half, 0.0, 0.0, 0.0]);
        }
        let found = push(&s, (3, Dof::Ux), 0.012 * side * sense, &[])?;
        let curve = found.pushover().ok_or("curve")?;
        assert_eq!(curve.stopped, None);
        let limit = FY * math::sqrt(1.2e-3 * 5e-4);
        let last = curve.steps.last().ok_or("last")?.load_factor;
        // The steel hardens 0.5 % at a strain of 0.01.
        assert!((last / limit - 1.0).abs() < 0.01, "{last} {limit}");
        let end = found.case("final").ok_or("final")?;
        let shell = &end.shells[0];
        let shear = shell.points[0].resultants[2];
        assert!((shear.abs() / last.abs() - 1.0).abs() < 1e-6, "{shear}");
        assert!(shell.points[0].resultants[0].abs() < 1e-3 * limit);
        for bars in &shell.strains[1..] {
            assert!(bars.min > FY / 200e6, "{bars:?}");
        }
        assert!(shell.strains[0].min < -1e-4);
    }
    Ok(())
}

/// Moment and curvature by fine strips of the same curves, without tension in the concrete:
/// bars at −0.07 and 0.07 m, and no axial force.
fn moment(curvature: f64, areas: [f64; 2]) -> f64 {
    let concrete = |strain: f64| {
        let x = -strain / 0.002;
        if strain >= 0.0 {
            0.0
        } else if x <= 1.0 {
            -FC * x * (2.0 - x)
        } else {
            -FC + 0.8 * FC * (x - 1.0) / 4.0
        }
    };
    let section = |middle: f64| {
        let (mut force, mut moment) = (0.0, 0.0);
        let count = 4000;
        for i in 0..count {
            let z = THICKNESS * ((f64::from(i) + 0.5) / f64::from(count) - 0.5);
            let stress = concrete(middle + curvature * z);
            force += stress * THICKNESS / f64::from(count);
            moment += stress * z * THICKNESS / f64::from(count);
        }
        for (z, area) in [(-0.07, areas[0]), (0.07, areas[1])] {
            let stress = (200e6 * (middle + curvature * z)).clamp(-FY, FY);
            force += area * stress;
            moment += area * stress * z;
        }
        (force, moment)
    };
    let (mut low, mut high) = (-0.02, 0.02);
    for _ in 0..60 {
        let middle = 0.5 * (low + high);
        if section(middle).0 > 0.0 {
            high = middle;
        } else {
            low = middle;
        }
    }
    section(low).1
}

#[test]
fn strip_of_slab_follows_the_moment_and_curvature_of_its_section() -> Checked {
    let areas = [4e-4, 9e-4];
    let section = ReinforcedSection {
        thickness: THICKNESS,
        strips: 40,
        concrete: concrete(0.0),
        crushing_length: Some(0.5),
        bars: vec![bars(areas[0], -0.07, 0.0), bars(areas[1], 0.07, 0.0)],
    };
    // One element of 1 × 0.25 m, held at one end and turned at the other: pure bending.
    let (length, width) = (1.0, 0.25);
    for sense in [1.0, -1.0] {
        let mut s = structure(&section, 0.0);
        for (i, [x, y]) in (1..).zip([[0.0, 0.0], [length, 0.0], [length, width], [0.0, width]]) {
            s.node(i, [x, y, 0.0]);
        }
        s.section_shell(1, [1, 2, 3, 4], "wall", Some([1.0, 0.0, 0.0]));
        s.fixed(1);
        s.support(4, &[Dof::Ux, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz]);
        for node in [2, 3] {
            s.support(node, &[Dof::Rx, Dof::Rz]);
            s.node_load("H", node, [0.0, 0.0, 0.0, 0.0, 0.5 * width * sense, 0.0]);
        }
        let found = push(&s, (2, Dof::Ry), 0.05 * sense, &[])?;
        let curve = found.pushover().ok_or("curve")?;
        assert_eq!(curve.stopped, None);
        for point in curve.steps.iter().skip(1).step_by(6) {
            let curvature = point.displacement / length;
            let exact = moment(curvature, areas);
            let own = point.load_factor * sense;
            assert!(
                (own / exact - 1.0).abs() < 5e-3,
                "{curvature}: {own} {exact}"
            );
        }
    }
    Ok(())
}

#[test]
fn slender_wall_resists_as_a_fiber_member_in_each_sense() -> Checked {
    // 1.5 m × 6 m, with more steel in one edge, and 900 kN of axial force.
    let (length, height, axial) = (1.5, 6.0, 900.0);
    let (rows, columns) = (12_u32, 3_u32);
    let layer = |area| ReinforcedSection {
        thickness: THICKNESS,
        strips: 1,
        concrete: concrete(0.0),
        crushing_length: Some(0.75),
        bars: vec![bars(1e-3, 0.0, 0.0), bars(area, 0.0, FRAC_PI_2)],
    };
    let areas = [3e-3, 8e-4, 1.5e-3];
    let mut wall = structure(&layer(areas[0]), 1e-3);
    wall.reinforced_section("middle", &layer(areas[1]));
    wall.reinforced_section("edge", &layer(areas[2]));
    let id = |i: u32, j: u32| 1 + i + j * (columns + 1);
    for j in 0..=rows {
        for i in 0..=columns {
            let x = length * f64::from(i) / f64::from(columns);
            wall.node(id(i, j), [x, 0.0, height * f64::from(j) / f64::from(rows)]);
            if j == 0 {
                wall.fixed(id(i, j));
            } else {
                wall.support(id(i, j), &[Dof::Uy, Dof::Rx, Dof::Rz]);
                if i < columns {
                    let nodes = [id(i, j - 1), id(i + 1, j - 1), id(i + 1, j), id(i, j)];
                    let section = ["wall", "middle", "edge"][(3 * i / columns) as usize];
                    let x = Some([1.0, 0.0, 0.0]);
                    wall.section_shell(i + j * columns, nodes, section, x);
                }
            }
        }
    }
    let share: Vec<f64> = (0..=columns)
        .map(|i| if i == 0 || i == columns { 0.5 } else { 1.0 } / f64::from(columns))
        .collect();
    let mut bar = structure(&layer(1e-3), 1e-3);
    bar.concrete(
        "c",
        &[("fc", FC), ("ec0", 0.002), ("fcu", 0.2 * FC), ("ecu", 0.01)],
    );
    let half = [length / 2.0, THICKNESS / 2.0];
    let concrete = FiberArea::Rectangle {
        material: "c".into(),
        y: [-half[0], half[0]],
        z: [-half[1], half[1]],
        strips: [60, 1],
    };
    let mut steel = vec![];
    for (i, area) in areas.into_iter().enumerate() {
        for k in 0..10 {
            let y = -half[0] + length / 3.0 * (i as f64 + (f64::from(k) + 0.5) / 10.0);
            let area = area * length / 30.0;
            // A little apart from the axis, so the bar has stiffness out of the plane.
            for z in [-0.05, 0.05] {
                steel.push(SpatialFiberBar {
                    material: "steel".into(),
                    area: area / 2.0,
                    at: [y, z],
                });
            }
        }
    }
    bar.spatial_fiber_section("s", &[concrete], &steel, 1e5, Some(0.75));
    bar.node(1, [0.0; 3]).fixed(1);
    bar.node(2, [0.0, 0.0, height]);
    bar.support(2, &[Dof::Uy, Dof::Rx]);
    // Local y along X, as the rows of the wall.
    let member = bar.fiber_member(1, [1, 2], "s");
    member.orientation([0.0, 1.0, 0.0]);
    bar.node_load("P", 2, [0.0, 0.0, -axial, 0.0, 0.0, 0.0]);
    bar.node_load("H", 2, [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    for (i, share) in (0..).zip(share) {
        wall.node_load("P", id(i, rows), [0.0, 0.0, -axial * share, 0.0, 0.0, 0.0]);
        wall.node_load("H", id(i, rows), [share, 0.0, 0.0, 0.0, 0.0, 0.0]);
    }
    let mut peaks = vec![];
    for sense in [1.0, -1.0] {
        let target = 0.06 * sense;
        let [a, b] = [(&wall, id(1, rows)), (&bar, 2)].map(|(s, node)| {
            let found = push(s, (node, Dof::Ux), target, &["P"])?;
            let curve = found.pushover().ok_or("curve")?;
            let forces = curve.steps.iter().map(|p| p.lateral_force.abs());
            Ok::<_, Box<dyn std::error::Error>>((forces.fold(0.0, f64::max), curve.stopped.clone()))
        });
        let ((a, stopped), (b, other)) = (a?, b?);
        assert_eq!((stopped, other), (None, None));
        assert!((a / b - 1.0).abs() < 0.06, "{a} {b}");
        peaks.push(b);
    }
    assert!((peaks[0] / peaks[1] - 1.0).abs() > 0.1, "{peaks:?}");
    Ok(())
}

#[test]
fn a_wall_that_cracks_reaches_its_target_with_any_step() -> Checked {
    // Its cracks open one row after another, without equilibrium between them, and close
    // when it goes back.
    let section = ReinforcedSection {
        thickness: THICKNESS,
        strips: 1,
        concrete: concrete(1.5e3),
        crushing_length: Some(1.0),
        bars: vec![bars(8e-4, 0.0, 0.0), bars(2.4e-3, 0.0, FRAC_PI_2)],
    };
    let (rows, columns) = (6_u32, 3_u32);
    let mut s = structure(&section, 0.01);
    let id = |i: u32, j: u32| 1 + i + j * (columns + 1);
    for j in 0..=rows {
        for i in 0..=columns {
            s.node(id(i, j), [f64::from(i), 0.0, f64::from(j)]);
            if j == 0 {
                s.fixed(id(i, j));
                continue;
            }
            s.support(id(i, j), &[Dof::Uy, Dof::Rx, Dof::Rz]);
            if i < columns {
                let nodes = [id(i, j - 1), id(i + 1, j - 1), id(i + 1, j), id(i, j)];
                s.section_shell(i + j * columns, nodes, "wall", Some([1.0, 0.0, 0.0]));
            }
        }
    }
    for i in 0..=columns {
        let share = if i == 0 || i == columns { 0.5 } else { 1.0 } / f64::from(columns);
        s.node_load("P", id(i, rows), [0.0, 0.0, -1500.0 * share, 0.0, 0.0, 0.0]);
        s.node_load("H", id(i, rows), [share, 0.0, 0.0, 0.0, 0.0, 0.0]);
    }
    // While a row opens several patterns of cracks balance the same displacement, up to 4 %
    // apart. The one found does not depend on the step.
    let mut opening = vec![];
    let mut ends = vec![];
    for (step, targets) in [
        (4e-4, vec![0.0064]),
        (2e-4, vec![0.0064]),
        (1e-3, vec![0.012, -0.012]),
        (3e-4, vec![0.012, -0.012]),
    ] {
        let single = targets.len() == 1;
        let found = s.pushover(&PushoverOptions {
            gravity: vec![("P".into(), 1.0)],
            lateral: "H".into(),
            eccentricity: 0.0,
            control: (id(1, rows), Dof::Ux).into(),
            targets,
            step,
            second_order: false,
            states: vec![],
            performance: None,
        })?;
        let curve = found.pushover().ok_or("curve")?;
        assert_eq!(curve.stopped, None);
        let force = |at: f64| {
            let near = curve
                .steps
                .iter()
                .find(|p| (p.displacement - at).abs() < 1e-9);
            near.map(|p| p.lateral_force).ok_or("point")
        };
        if single {
            opening.push(force(0.0064)?);
            continue;
        }
        // The structure is symmetric, but its damage is not.
        ends.push([force(0.012)?, force(-0.012)?]);
    }
    assert!((opening[0] / opening[1] - 1.0).abs() < 1e-3, "{opening:?}");
    let [[a, b], [c, d]] = [ends[0], ends[1]];
    assert!(
        (a / c - 1.0).abs() < 0.01 && (b / d - 1.0).abs() < 0.01,
        "{ends:?}"
    );
    assert!(a > 400.0 && b < -400.0, "{ends:?}");
    Ok(())
}
