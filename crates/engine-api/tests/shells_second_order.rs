//! SOURCE: own derivation, provenance/ENG-ELM-018.md. No published values or oracles.
//!
//! Walls and slabs whose membrane forces act on the deformed shape, against the exact
//! beam-column, equilibrium in the deformed shape, and the same building with bars.
use engine_api::{
    CrackedConcrete, DirectIntegration, Dof, NonlinearHistory, PushoverOptions, ReinforcedSection,
    ShellBars, Structure, TimeForce, TimeHistoryOptions, UnitSystem,
};
use engine_core::math;
use std::f64::consts::{FRAC_PI_2, PI};

type Checked = Result<(), Box<dyn std::error::Error>>;

/// kN and m. Without lateral strain, so that the held base does not stiffen the wall.
const E: f64 = 30e6;
const HEIGHT: f64 = 12.0;
const THICKNESS: f64 = 0.3;
/// On the top of [`wall`], t.
const MASS: f64 = 50.0;
const X: Option<[f64; 3]> = Some([1.0, 0.0, 0.0]);

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Quads,
    Triangles,
    /// Concrete that cracks, with more bars on one face and on one edge.
    Reinforced,
}

struct Wall {
    s: Structure,
    base: [u32; 3],
    /// Middle of the top.
    top: u32,
}

/// Cantilever 1 m wide in XZ, two shells wide, that moves in its plane or out of it. Case `P`
/// is its weight on the top, `H` a unit force along the motion, and `PH` the first with
/// `lateral` times the second.
fn wall(kind: Kind, rows: u32, in_plane: bool, weight: f64, lateral: f64) -> Wall {
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.material("c", &[("E", E), ("G", E / 2.0)]);
    s.steel("steel", &[("E", 200e6), ("fy", 500e3), ("b", 0.01)]);
    for (id, area) in [("left", 1.5e-3), ("right", 1e-3)] {
        let bars = |area, z, angle| ShellBars {
            material: "steel".into(),
            area,
            z,
            angle,
        };
        let section = ReinforcedSection {
            thickness: THICKNESS,
            strips: 2,
            concrete: CrackedConcrete {
                fc: 30e3,
                ec0: 0.002,
                fcu: 6e3,
                ecu: 0.01,
                ft: 2e3,
                fracture_energy: 0.15,
                density: 0.0,
            },
            crushing_length: Some(0.5),
            bars: vec![
                bars(area, -0.1, FRAC_PI_2),
                bars(area / 1.5, 0.1, FRAC_PI_2),
                bars(5e-4, 0.0, 0.0),
            ],
        };
        s.reinforced_section(id, &section);
    }
    s.allow_experimental();
    let id = |i: u32, j: u32| 1 + i + 3 * j;
    for j in 0..=rows {
        for i in 0..3 {
            let at = f64::from(i) / 2.0 - 0.5;
            s.node(id(i, j), [at, 0.0, HEIGHT * f64::from(j) / f64::from(rows)]);
            if j == 0 {
                s.fixed(id(i, j));
            } else if in_plane {
                s.support(id(i, j), &[Dof::Uy, Dof::Rx, Dof::Rz]);
            }
        }
    }
    for j in 1..=rows {
        for i in 0..2 {
            let [a, b, c, d] = [id(i, j - 1), id(i + 1, j - 1), id(i + 1, j), id(i, j)];
            let first = 4 * j + 2 * i;
            match kind {
                Kind::Quads => {
                    s.shell(first, [a, b, c, d], THICKNESS, "c", X);
                }
                Kind::Triangles => {
                    s.shell(first, [a, b, c], THICKNESS, "c", X);
                    s.shell(first + 1, [a, c, d], THICKNESS, "c", X);
                }
                Kind::Reinforced => {
                    let section = ["left", "right"][i as usize];
                    s.section_shell(first, [a, b, c, d], section, X);
                }
            }
        }
    }
    for (i, share) in (0..).zip([0.25, 0.5, 0.25]) {
        let side = if in_plane { [share, 0.0] } else { [0.0, share] };
        let load = |push: f64, down: f64| {
            let [x, y] = side.map(|v| v * push);
            [x, y, -weight * share * down, 0.0, 0.0, 0.0]
        };
        let node = id(i, rows);
        s.node_load("P", node, load(0.0, 1.0));
        s.node_load("H", node, load(1.0, 0.0));
        s.node_load("PH", node, load(lateral, 1.0));
        s.mass(node, [share * MASS, share * MASS, 0.0, 0.0, 0.0, 0.0]);
    }
    Wall {
        s,
        base: [0, 1, 2].map(|i| id(i, 0)),
        top: id(1, rows),
    }
}

/// `EI y'' = (1 − P/GA) M`, with M in the deformed shape: the load that it does not hold, and
/// its lateral stiffness under one that it does.
fn beam_column(in_plane: bool) -> (f64, impl Fn(f64) -> f64) {
    let [width, depth] = if in_plane {
        [THICKNESS, 1.0]
    } else {
        [1.0, THICKNESS]
    };
    let bending = E * width * depth * depth * depth / 12.0;
    let shear = 5.0 / 6.0 * E / 2.0 * THICKNESS;
    let euler = PI * PI * bending / (4.0 * HEIGHT * HEIGHT);
    let stiffness = move |p: f64| {
        let less = 1.0 - p / shear;
        let k = math::sqrt(p / (bending * less));
        let moment = math::tan(k * HEIGHT) / (k * less);
        p / (moment - HEIGHT)
    };
    (euler / (1.0 + euler / shear), stiffness)
}

#[test]
fn a_wall_bends_as_the_exact_beam_column_up_to_its_critical_load() -> Checked {
    for in_plane in [true, false] {
        let (critical, stiffness) = beam_column(in_plane);
        let free = stiffness(1e-6 * critical);
        for kind in [Kind::Quads, Kind::Triangles] {
            for part in [0.5, 0.95] {
                let weight = part * critical;
                let push = 1e-6 * critical;
                let mut sway = 0.0;
                for sense in [1.0, -1.0] {
                    let w = wall(kind, 24, in_plane, weight, sense * push);
                    let found = w.s.static_second_order("PH", &[1.0], weight)?;
                    let case = found.case("PH").ok_or("case")?;
                    let at = case.node(w.top).ok_or("top")?.displacements;
                    // The diagonals of the triangles also move it with the weight alone.
                    sway += sense * at[usize::from(!in_plane)] / 2.0;
                }
                let error = (push / sway - stiffness(weight)) / free;
                assert!(error.abs() < 4e-3, "{in_plane} {part}: {error}");
            }
        }
    }
    Ok(())
}

/// Every point of the curve, also past the greatest force: the moment at the base is that of the
/// lateral force and that of the weight on the sway.
#[test]
fn a_cracked_wall_balances_its_weight_on_the_deformed_shape() -> Checked {
    let weight = 600.0;
    for (in_plane, target) in [(true, 0.05), (false, 0.1)] {
        let mut greatest = vec![];
        for sense in [1.0, -1.0] {
            let w = wall(Kind::Reinforced, 8, in_plane, weight, 0.0);
            let mut peaks = vec![];
            for second_order in [false, true] {
                let control = if in_plane { Dof::Ux } else { Dof::Uy };
                let found = w.s.pushover(&PushoverOptions {
                    gravity: vec![("P".into(), 1.0)],
                    lateral: "H".into(),
                    eccentricity: 0.0,
                    control: (w.top, control).into(),
                    targets: vec![sense * target],
                    step: target / 10.0,
                    second_order,
                    states: vec![sense * target / 4.0],
                    performance: None,
                })?;
                let curve = found.pushover().ok_or("curve")?;
                assert_eq!(curve.stopped, None);
                let forces = curve.steps.iter().map(|p| p.load_factor.abs());
                peaks.push(forces.fold(0.0, f64::max));
                for name in ["state1", "final"] {
                    let case = found.case(name).ok_or("case")?;
                    let axis = usize::from(!in_plane);
                    let (mut moment, mut shear) = (0.0, 0.0);
                    for (node, x) in w.base.into_iter().zip([-0.5, 0.0, 0.5]) {
                        let r = case.node(node).ok_or("base")?.reactions;
                        shear -= r[axis];
                        moment += if in_plane { x * r[2] - r[4] } else { r[3] };
                    }
                    let sway = case.node(w.top).ok_or("top")?.displacements[axis];
                    let own = if second_order { weight * sway } else { 0.0 };
                    let expected = shear * HEIGHT + own;
                    let error = moment / expected - 1.0;
                    assert!(error.abs() < 1e-3, "{name}: {moment} {expected}");
                }
            }
            assert!(peaks[1] < 0.95 * peaks[0], "{peaks:?}");
            greatest.push(peaks[1]);
        }
        // The bars are not the same on both sides.
        assert!(
            (greatest[0] / greatest[1] - 1.0).abs() > 1e-3,
            "{greatest:?}"
        );
    }
    Ok(())
}

/// Displacements `[ux, uy, rz]` of each floor.
type Floors = Vec<[f64; 3]>;

/// Three floors on three walls and a column, without symmetry, pushed along X and Y at once.
/// Each wall is of shells or a bar of the same section.
fn building(
    shells: bool,
    second_order: bool,
    sense: f64,
) -> Result<Floors, Box<dyn std::error::Error>> {
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.material("c", &[("E", E), ("G", E / 2.0)])
        .allow_experimental();
    let square = 0.4_f64;
    let inertia = square * square * square * square / 12.0;
    let own = |a, y, z, j| [("A", a), ("Iy", y), ("Iz", z), ("J", j)];
    s.section(
        "column",
        &own(square * square, inertia, inertia, 1.7 * inertia),
    );
    // Center, whether it goes along X, and thickness.
    let walls = [
        ([0.5, 0.0], true, 0.3),
        ([0.5, 6.0], true, 0.2),
        ([5.0, 2.5], false, 0.3),
    ];
    let (floors, parts) = (3, 4);
    let master = |floor: u32| 1000 + floor;
    for floor in 0..=floors {
        s.node(master(floor), [2.0, 3.0, 4.0 * f64::from(floor)]);
        if floor > 0 {
            s.member(floor, [master(floor - 1), master(floor)], "column", "c");
            let load = [40.0 * sense, 25.0 * sense, 0.0, 0.0, 0.0, 30.0 * sense];
            s.node_load("H", master(floor), load);
            s.node_load("all", master(floor), load);
            s.node_load("all", master(floor), [0.0, 0.0, -1500.0, 0.0, 0.0, 0.0]);
        }
    }
    s.fixed(master(0));
    let mut slaves: Vec<Vec<u32>> = vec![vec![]; 4];
    for (w, ([x, y], along, t)) in (0..).zip(walls) {
        let name = format!("wall{w}");
        s.section(&name, &own(t, t * t * t / 12.0, t / 12.0, t * t * t / 3.0));
        let (rows, across): (u32, u32) = if shells {
            (floors * parts, 3)
        } else {
            (floors, 1)
        };
        let id = |i: u32, j: u32| 100 * (w + 1) + i + 3 * j;
        for j in 0..=rows {
            for i in 0..across {
                let off = if shells {
                    f64::from(i) / 2.0 - 0.5
                } else {
                    0.0
                };
                let at = if along { [x + off, y] } else { [x, y + off] };
                let node = id(i, j);
                s.node(node, [at[0], at[1], 12.0 * f64::from(j) / f64::from(rows)]);
                if j == 0 {
                    s.fixed(node);
                    continue;
                }
                if j % (rows / floors) == 0 {
                    slaves[(j / (rows / floors)) as usize].push(node);
                    let share = if shells {
                        [0.25, 0.5, 0.25][i as usize]
                    } else {
                        1.0
                    };
                    s.node_load("all", node, [0.0, 0.0, -500.0 * share, 0.0, 0.0, 0.0]);
                }
                if !shells {
                    let axis = if along {
                        [0.0, 1.0, 0.0]
                    } else {
                        [1.0, 0.0, 0.0]
                    };
                    let member = s.member(10 * (w + 1) + j, [id(0, j - 1), node], &name, "c");
                    member.orientation(axis);
                } else if i > 0 {
                    let nodes = [id(i - 1, j - 1), id(i, j - 1), node, id(i - 1, j)];
                    s.shell(5000 + node, nodes, t, "c", None);
                }
            }
        }
    }
    for floor in 1..=floors {
        s.diaphragm(master(floor), &slaves[floor as usize]);
    }
    let found = if second_order {
        s.static_second_order("all", &[1.0], 1e4)?
    } else {
        s.static_linear()?
    };
    let case = found
        .case(if second_order { "all" } else { "H" })
        .ok_or("case")?;
    let floors = (1..=floors).map(|f| {
        let d = case.node(master(f)).ok_or("master")?.displacements;
        Ok([d[0], d[1], d[5]])
    });
    floors.collect()
}

#[test]
fn a_building_sways_the_same_with_walls_of_shells_or_of_bars() -> Checked {
    let mut seen = vec![];
    for sense in [1.0, -1.0] {
        let [first, bars] = [false, true].map(|second| building(false, second, sense));
        let [other, shells] = [false, true].map(|second| building(true, second, sense));
        let (first, bars, other, shells) = (first?, bars?, other?, shells?);
        for floor in 0..3 {
            for i in 0..3 {
                let grown = bars[floor][i] / first[floor][i];
                assert!(grown > 1.2, "{grown}");
                // The bars have no shear deformation.
                let error = shells[floor][i] / bars[floor][i] - 1.0;
                assert!(error.abs() < 0.06, "{floor} {i}: {error}");
                let error = shells[floor][i] / other[floor][i] / grown - 1.0;
                assert!(error.abs() < 0.01, "{floor} {i}: {error}, {grown}");
            }
        }
        seen.push(shells[2][0]);
    }
    assert!(seen[0] > 0.0 && seen[1] < 0.0, "{seen:?}");
    Ok(())
}

/// A mass on a wall without mass, under a force that comes at once: `u (1 − cos ωt)`, with the
/// stiffness that the weight leaves. The cracked one has no such solution, but its energy
/// balances.
#[test]
fn the_weight_slows_a_wall_and_the_energy_balances() -> Checked {
    for sense in [1.0, -1.0] {
        for (kind, push, rows) in [(Kind::Quads, 1.0, 12), (Kind::Reinforced, 1.5, 6)] {
            let weight = 0.5 * beam_column(false).0;
            let weight = if kind == Kind::Quads { weight } else { 600.0 };
            let w = wall(kind, rows, false, weight, sense * push);
            let still = w.s.static_second_order("PH", &[1.0], weight)?;
            let still = still.case("PH").and_then(|c| c.node(w.top)).ok_or("top")?;
            let still = still.displacements[1];
            let rate = math::sqrt(sense * push / still / MASS);
            let step = 2.0 * PI / rate / 200.0;
            let found = w.s.time_history(&TimeHistoryOptions {
                time_step: step,
                steps: 150,
                forces: vec![TimeForce {
                    case: "H".into(),
                    points: vec![[0.0, 1.0], [1e3, 1.0]],
                    factor: sense * push,
                    delay: 0.0,
                }],
                direct: Some(DirectIntegration::default()),
                nonlinear: Some(NonlinearHistory {
                    second_order: true,
                    ..NonlinearHistory::default()
                }),
                static_loads: vec![("P".into(), 1.0)],
                nodes: vec![w.top],
                ..TimeHistoryOptions::default()
            })?;
            let history = found.time_history().ok_or("history")?;
            assert_eq!(history.stopped, None);
            let given = history.energy.iter().fold(0.0_f64, |m, e| m.max(e[3]));
            for (i, energy) in history.energy.iter().enumerate() {
                let left = energy[..3].iter().sum::<f64>() - energy[3];
                assert!(left.abs() < 1e-5 * given, "{i}: {left} {given}");
                if kind == Kind::Quads {
                    let exact = still * (1.0 - math::cos(rate * step * i as f64));
                    let own = history.nodes[0].displacements[i][1];
                    assert!(
                        (own - exact).abs() < 3e-3 * still.abs(),
                        "{i}: {own} {exact}"
                    );
                }
            }
        }
    }
    Ok(())
}

/// Square slab on its four sides, under a pressure like its first shape: a compression `N`
/// along X grows its deflection by `1/(1 − N/Nc)`, `Nc = 4π²D/a²`, and a tension reduces it.
#[test]
fn a_slab_sags_more_when_it_is_compressed_and_less_when_it_is_pulled() -> Checked {
    let (side, count, t) = (6.0, 16_u32, 0.1);
    let step = side / f64::from(count);
    let rigidity = E * t * t * t / 12.0 / (1.0 - 0.04);
    let critical = 4.0 * PI * PI * rigidity / (side * side);
    let id = |i: u32, j: u32| 1 + i + j * (count + 1);
    let middle = id(count / 2, count / 2);
    for triangles in [false, true] {
        let sag = |axial: f64| -> Result<f64, Box<dyn std::error::Error>> {
            let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
            s.material("c", &[("E", E), ("G", E / 2.4)])
                .allow_experimental();
            for j in 0..=count {
                for i in 0..=count {
                    let node = id(i, j);
                    s.node(node, [step * f64::from(i), step * f64::from(j), 0.0]);
                    let [x, y] = [i, j].map(|k| k == 0 || k == count);
                    if x || y {
                        s.support(node, &[Dof::Uz]);
                    }
                    if x {
                        let share = if y { 0.5 } else { 1.0 } * step;
                        let push = if i == 0 { axial } else { -axial } * share;
                        s.node_load("all", node, [push, 0.0, 0.0, 0.0, 0.0, 0.0]);
                    }
                    let shape = [i, j].map(|k| math::sin(PI * f64::from(k) / f64::from(count)));
                    let down = -1e-3 * shape[0] * shape[1] * step * step;
                    s.node_load("all", node, [0.0, 0.0, down, 0.0, 0.0, 0.0]);
                    if i > 0 && j > 0 {
                        let [a, b, c] = [id(i - 1, j - 1), id(i, j - 1), id(i - 1, j)];
                        if triangles {
                            s.shell(2 * node, [a, b, node], t, "c", None);
                            s.shell(2 * node + 1, [a, node, c], t, "c", None);
                        } else {
                            s.shell(2 * node, [a, b, node, c], t, "c", None);
                        }
                    }
                }
            }
            s.support(id(0, 0), &[Dof::Ux, Dof::Uy]);
            s.support(id(0, count), &[Dof::Ux]);
            let found = s.static_second_order("all", &[1.0], critical)?;
            let node = found
                .case("all")
                .and_then(|c| c.node(middle))
                .ok_or("node")?;
            Ok(node.displacements[2])
        };
        let free = sag(0.0)?;
        for part in [0.7, -0.7] {
            // The load that the slab needs to sag as much, over the one without `N`.
            let left = free / sag(part * critical)?;
            assert!(
                (left - (1.0 - part)).abs() < 0.025,
                "{triangles} {part}: {left}"
            );
        }
    }
    Ok(())
}
