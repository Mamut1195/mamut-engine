//! Slabs that come off ground with one modulus, in `nonlinearStatic`, against statics by hand.
//! The element is tested in `engine-elements-shell`. See `provenance/ENG-ELM-015.md`.
use engine_api::{CaseResults, Dof, Results, ShellBed, Strip, Structure, UnitSystem};

const SIDES: [f64; 2] = [6.0, 4.0];
const CELLS: [u32; 2] = [7, 4];
const MODULUS: f64 = 2e7;

#[track_caller]
fn near(actual: f64, expected: f64, error: f64) {
    assert!(
        (actual - expected).abs() <= error,
        "{actual} is not {expected}"
    );
}

fn at(i: u32, j: u32) -> u32 {
    1 + i + 10 * j
}

/// Slab with one shell of each three cut in triangles, on ground that only pushes if `loose`.
fn slab(modulus: f64, loose: bool, units: UnitSystem) -> Structure {
    let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
    let mut s = Structure::space().with_units(units);
    s.material("c", &[("E", modulus * kilo), ("G", modulus / 2.4 * kilo)]);
    for j in 0..=CELLS[1] {
        for i in 0..=CELLS[0] {
            let x = SIDES[0] * f64::from(i) / f64::from(CELLS[0]);
            let y = SIDES[1] * f64::from(j) / f64::from(CELLS[1]);
            s.node(at(i, j), [x, y, 0.0]);
        }
    }
    let mut shells = vec![];
    for j in 0..CELLS[1] {
        for i in 0..CELLS[0] {
            let [a, b, c, d] = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            let id = 1000 + 2 * (i + CELLS[0] * j);
            shells.push(id);
            if (i + j) % 3 == 0 {
                shells.push(id + 1);
                s.shell(id, [a, b, c], 0.5, "c", None);
                s.shell(id + 1, [a, c, d], 0.5, "c", None);
            } else {
                s.shell(id, [a, b, c, d], 0.5, "c", None);
            }
        }
    }
    s.shell_bed(
        "bed",
        &ShellBed {
            shells,
            modulus: MODULUS * kilo,
            compression_only: loose,
            ..Default::default()
        },
    );
    s.support(at(0, 0), &[Dof::Ux, Dof::Uy]);
    s.support(at(CELLS[0], 0), &[Dof::Uy]);
    s.allow_experimental();
    s
}

/// Whether the slab has this shell of the first row.
fn has(shell: u32) -> bool {
    let i = (shell - 1000) / 2;
    shell % 2 == 0 || i % 3 == 0
}

/// A force down at the middle of the slab, and the moment that takes it `away` along x.
fn load(s: &mut Structure, case: &str, force: f64, away: f64) {
    let share = [0, CELLS[0]].map(|i| at(i, CELLS[1] / 2));
    for node in share {
        let moment = force * away / 2.0;
        s.node_load(case, node, [0.0, 0.0, -force / 2.0, 0.0, moment, 0.0]);
    }
}

fn only(results: &Results) -> &CaseResults {
    results.case("P").unwrap()
}

#[test]
fn a_rigid_slab_presses_the_triangle_of_statics() {
    // Off the core, at L/6, the pressure is a triangle under the load: 3 (L/2 − e) long.
    for (away, units, kilo) in [
        (1.6, UnitSystem::Si, 1.0),
        (2.3, UnitSystem::KilonewtonMeter, 1e-3),
    ] {
        let mut s = slab(2e14, true, units);
        load(&mut s, "P", 1.2e6 * kilo, away);
        let results = s.static_nonlinear("P", &[1.0], 1e6 * kilo).unwrap();
        assert_eq!(results.warnings().count(), 0);
        let ground = only(&results).ground("bed").unwrap();
        let length = 3.0 * (3.0 - away);
        let most = 2.0 * 1.2e6 / (length * SIDES[1]);
        near(ground.contact.unwrap(), length / SIDES[0], 1e-4);
        near(ground.max.pressure / kilo, most, 1e-4 * most);
        assert_eq!(ground.min.pressure, 0.0);
        near(ground.force[2] / kilo, 1.2e6, 1e-2);
        for point in &ground.pressures {
            let x = SIDES[0] * f64::from((point.node - 1) % 10) / f64::from(CELLS[0]);
            let exact = most * (1.0 - (SIDES[0] - x) / length).max(0.0);
            near(point.pressure / kilo, exact, 1e-4 * most);
        }
    }
}

#[test]
fn a_slab_that_stays_down_is_the_linear_one() {
    let [linear, loose] = [false, true].map(|loose| {
        let mut s = slab(3e10, loose, UnitSystem::Si);
        for i in 0..CELLS[0] * CELLS[1] {
            s.surface_load("P", 1000 + 2 * i, [0.0, 0.0, -5e4]);
        }
        load(&mut s, "P", 6e5, 0.3);
        // The forces of the slab across it count what the ground does under each shell.
        let half = Strip {
            shells: (1000..1000 + 2 * CELLS[0]).filter(|id| has(*id)).collect(),
            from: [0.0, 0.5, 0.0],
            to: [SIDES[0], 0.5, 0.0],
            ..Default::default()
        };
        s.strip("side", &half);
        s
    });
    let linear = linear.static_linear().unwrap();
    // Two steps, and the second one starts from the first.
    let loose = loose.static_nonlinear("P", &[0.5, 1.0], 1e6).unwrap();
    let [a, b] = [&linear, &loose].map(only);
    let [ground, bonded] = [b, a].map(|case| case.ground("bed").unwrap());
    assert_eq!((ground.contact, bonded.contact), (Some(1.0), None));
    for (a, b) in ground.pressures.iter().zip(&bonded.pressures) {
        assert_eq!(a.node, b.node);
        near(a.pressure, b.pressure, 1e-3);
    }
    near(ground.force[2], bonded.force[2], 1e-3);
    let [cuts, others] = [a, b].map(|case| &case.strip("side").unwrap().stations);
    assert_eq!(cuts.len(), others.len());
    for (a, b) in cuts.iter().zip(others) {
        for (a, b) in a.forces.iter().zip(b.forces) {
            near(*a, b, 1e-2);
        }
    }
    for (a, b) in a.shells.iter().zip(&b.shells) {
        assert_eq!((a.id, a.points.len()), (b.id, b.points.len()));
        for (a, b) in a.points.iter().zip(&b.points) {
            for (a, b) in a.resultants.iter().zip(b.resultants) {
                near(*a, b, 1e-2);
            }
        }
    }
}

#[test]
fn what_loose_ground_cannot_do_says_why() {
    let says = |fault: engine_api::AnalysisFault, parts: &[&str]| {
        let fault = fault.to_string();
        for part in parts {
            assert!(fault.contains(part), "{part}: {fault}");
        }
    };
    let mut s = slab(3e10, true, UnitSystem::Si);
    load(&mut s, "P", 1e6, 0.0);
    let parts = ["ENG-E-0013", "bed", "nonlinearStatic", "raft"];
    says(s.static_linear().unwrap_err(), &parts);
    let mut alone = Structure::space();
    alone.material("c", &[("E", 3e10), ("G", 1.25e10)]);
    let corners = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    for (id, [x, y]) in (1..).zip(corners) {
        alone.node(id, [x, y, 0.0]);
    }
    alone.shell(9, [1, 2, 3, 4], 0.3, "c", None);
    alone.shell_bed(
        "shear",
        &ShellBed {
            shells: vec![9],
            modulus: 1e7,
            shear_stiffness: 1e6,
            beyond: Some(false),
            compression_only: true,
            ..Default::default()
        },
    );
    alone.node_load("P", 1, [0.0, 0.0, -1e3, 0.0, 0.0, 0.0]);
    alone.allow_experimental();
    let parts = ["ENG-E-0010", "shear", "compression_only", "raft"];
    says(
        alone.static_nonlinear("P", &[1.0], 1e6).unwrap_err(),
        &parts,
    );
    // The load leaves the base, and nothing holds it.
    let mut away = slab(3e10, true, UnitSystem::Si);
    load(&mut away, "P", 1e6, 3.5);
    let fault = away.static_nonlinear("P", &[1.0], 1e6).unwrap_err();
    assert!(!fault.diagnostics.is_empty());
}
