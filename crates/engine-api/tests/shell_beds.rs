//! Slabs on elastic ground through `Structure`, against solutions by hand; the elements are
//! tested in `engine-elements-shell`. See `provenance/ENG-ELM-015.md`.
use engine_api::{CaseResults, ShellBed, Spectrum, SpectrumOptions, Structure};
use engine_core::math;
use engine_core::units::UnitSystem;
use engine_core::Dof;
use serde_json::json;
use std::f64::consts::PI;

const K: f64 = 3e7;
const SIDES: [f64; 2] = [6.0, 4.0];
const CELLS: [u32; 2] = [6, 4];

#[track_caller]
fn near(actual: f64, expected: f64, relative: f64) {
    let error = (actual - expected).abs();
    assert!(
        error <= relative * expected.abs(),
        "{actual} is not {expected}"
    );
}

fn at(i: u32, j: u32) -> u32 {
    1 + i + 10 * j
}

fn nodes() -> impl Iterator<Item = u32> {
    (0..=CELLS[1]).flat_map(|j| (0..=CELLS[0]).map(move |i| at(i, j)))
}

/// Slab of 6×4 m, 0.4 m thick, of quadrilaterals and pairs of triangles, with a pressure `q`
/// down and a gravity of 25 kN/m³ in the case `weight`. Some normals look down.
fn slab(modulus: f64, units: UnitSystem) -> (Structure, Vec<u32>) {
    let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
    let mut s = Structure::space().with_units(units);
    s.material("c", &[("E", modulus * kilo), ("G", modulus / 2.4 * kilo)]);
    for j in 0..=CELLS[1] {
        for i in 0..=CELLS[0] {
            let place = |k: u32, n: usize| SIDES[n] * f64::from(k) / f64::from(CELLS[n]);
            s.node(at(i, j), [place(i, 0), place(j, 1), 0.0]);
        }
    }
    let mut shells = Vec::new();
    for j in 0..CELLS[1] {
        for i in 0..CELLS[0] {
            let around = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            let [a, b, c, d] = around;
            let first = 100 * (j + 1) + 2 * i;
            if (i + j) % 3 == 0 {
                s.shell(first, [a, b, c], 0.4, "c", None);
                s.shell(first + 1, [a, c, d], 0.4, "c", None);
                shells.extend([first, first + 1]);
            } else {
                s.shell(first, around, 0.4, "c", None);
                shells.push(first);
            }
        }
    }
    for shell in &shells {
        s.surface_load("q", *shell, [0.0, 0.0, -20e3 * kilo]);
        s.surface_load("weight", *shell, [0.0, 0.0, -10e3 * kilo]);
    }
    s.allow_experimental();
    (s, shells)
}

#[test]
fn an_even_load_settles_evenly_and_friction_takes_the_rest() {
    for units in [UnitSystem::Si, UnitSystem::KilonewtonMeter] {
        let kilo = if units == UnitSystem::Si { 1.0 } else { 1e-3 };
        let (mut s, shells) = slab(3e10, units);
        s.shell_bed(
            "raft",
            &ShellBed {
                shells,
                modulus: K * kilo,
                friction: K / 5.0 * kilo,
                ..ShellBed::default()
            },
        );
        for node in nodes() {
            s.node_load("wind", node, [1e3 * kilo, 0.0, 0.0, 0.0, 0.0, 0.0]);
        }
        s.combination("U", &[("q", 1.5), ("wind", 2.0)]);
        let results = s.static_linear().unwrap();
        let case = results.case("q").unwrap();
        let ground = case.ground("raft").unwrap();
        assert_eq!(ground.pressures.len(), 35);
        for point in &ground.pressures {
            near(point.pressure, 20e3 * kilo, 1e-9);
            near(case.node(point.node).unwrap().uz(), -20e3 / K, 1e-9);
        }
        near(ground.force[2], 20e3 * 24.0 * kilo, 1e-9);
        // The wind slides the slab, and tilts it by the depth of its face.
        let wind = results.case("wind").unwrap().ground("raft").unwrap();
        near(wind.force[0], -35e3 * kilo, 1e-9);
        assert!(wind.force[2].abs() < 1e-6);
        assert!(wind.min.pressure < 0.0 && wind.max.pressure > 0.0);
        near(wind.max.pressure, -wind.min.pressure, 1e-2);
        let both = results.combination("U").unwrap().ground("raft").unwrap();
        for ((sum, a), b) in both
            .pressures
            .iter()
            .zip(&ground.pressures)
            .zip(&wind.pressures)
        {
            near(sum.pressure, 1.5 * a.pressure + 2.0 * b.pressure, 1e-9);
        }
        near(both.force[0], -70e3 * kilo, 1e-9);
    }
}

/// A load at the center of a slab that hardly bends: a stiffer one leaves more rounding than the
/// check of equilibrium accepts.
fn rigid(bed: ShellBed) -> CaseResults {
    let (mut s, shells) = slab(2e14, UnitSystem::Si);
    s.shell_bed("raft", &ShellBed { shells, ..bed });
    s.node_load("P", at(3, 2), [0.0, 0.0, -1e6, 0.0, 0.0, 0.0]);
    s.support(at(0, 0), &[Dof::Ux, Dof::Uy, Dof::Rz]);
    s.static_linear().unwrap().case("P").unwrap().clone()
}

#[test]
fn a_rigid_slab_shears_the_ground_around_it() {
    let shear = 2e7;
    let bed = |beyond| ShellBed {
        modulus: K,
        shear_stiffness: shear,
        beyond: Some(beyond),
        ..ShellBed::default()
    };
    // Outside, √(kG) along the border and 0.601987 G at each square corner.
    let own = K * 24.0;
    let around = math::sqrt(K * shear) * 20.0 + 4.0 * 0.601_987 * shear;
    for (beyond, stiffness) in [(false, own), (true, own + around)] {
        let case = rigid(bed(beyond));
        let settlement = 1e6 / stiffness;
        near(-case.node(at(3, 2)).unwrap().uz(), settlement, 1.5e-3);
        let ground = case.ground("raft").unwrap();
        near(ground.force[2], 1e6, 1e-6);
        near(ground.max.pressure, K * settlement, 1e-2);
        near(ground.min.pressure, K * settlement, 1e-2);
    }
}

#[test]
fn each_node_presses_with_its_modulus() {
    // The modulus doubles from one side to the other; the slab goes down and turns.
    let modulus = |i: u32| K * (1.0 + f64::from(i) / 6.0);
    let case = rigid(ShellBed {
        modulus: K,
        node_moduli: nodes().map(|n| (n, modulus((n - 1) % 10))).collect(),
        ..ShellBed::default()
    });
    // Σ of moments and forces of k(x)(a + b x), with k = K(1 + x/6), over 0..6 and 4 m.
    let integral = |n: i32| {
        let power = |m: i32| (0..m).fold(1.0, |p, _| 6.0 * p) / f64::from(m);
        4.0 * K * (power(n + 1) + power(n + 2) / 6.0)
    };
    let [k0, k1, k2] = [0, 1, 2].map(integral);
    let determinant = k0 * k2 - k1 * k1;
    let (a, b) = (
        1e6 * (k2 - 3.0 * k1) / determinant,
        1e6 * (3.0 * k0 - k1) / determinant,
    );
    for point in &case.ground("raft").unwrap().pressures {
        let i = (point.node - 1) % 10;
        near(point.pressure, modulus(i) * (a + b * f64::from(i)), 1e-2);
    }
}

#[test]
fn a_bouncing_slab_presses_with_its_spectral_acceleration() {
    let (mut s, shells) = slab(3e10, UnitSystem::Si);
    s.shell_bed(
        "raft",
        &ShellBed {
            shells,
            modulus: K,
            ..ShellBed::default()
        },
    );
    for node in nodes() {
        s.support(node, &[Dof::Ux, Dof::Uy, Dof::Rx, Dof::Ry, Dof::Rz]);
    }
    s.mass_from_case("weight", 1.0, 10.0);
    let omega = math::sqrt(K / 1000.0);
    let results = s.modal(1).unwrap();
    near(results.modes[0].period.unwrap(), 2.0 * PI / omega, 1e-9);
    let options = SpectrumOptions {
        modes: 1,
        spectra: vec![Spectrum {
            direction: [0.0, 0.0, 1.0],
            points: vec![(0.0, 3.0), (4.0, 3.0)],
            damping: 0.05,
            residual_acceleration: 0.0,
            minimum_base_shear: 0.0,
            eccentricity: 0.0,
            torsion_amplification: None,
        }],
        ..SpectrumOptions::default()
    };
    let results = s.response_spectrum(&options).unwrap();
    // p = k Sa/ω² = m Sa.
    let ground = results.envelopes[0].ground("raft").unwrap();
    near(ground.max.pressure, 1000.0 * 3.0, 1e-6);
    near(ground.force[2], 1000.0 * 3.0 * 24.0, 1e-6);
}

#[test]
fn the_ground_holds_a_strip_that_buckles() {
    // Strip of 10×1 m on hinges, without effect of Poisson: N = D a² + k/a², a = nπ/L.
    let (length, thickness, modulus) = (10.0, 0.2, 3e10);
    let (n, k) = (20, 4e6);
    let mut s = Structure::space();
    s.material("c", &[("E", modulus), ("G", modulus / 2.0)]);
    let mut shells = Vec::new();
    for i in 0..=n {
        for j in 0..2 {
            let node = at(i, 0) + 100 * j;
            let x = length * f64::from(i) / f64::from(n);
            s.node(node, [x, f64::from(j), 0.0]);
            let held = [Dof::Uy, Dof::Rx, Dof::Rz, Dof::Ux, Dof::Uz];
            // One end slides, and the middle ones move freely in the plane of bending.
            let count = if i == 0 { 5 } else { 3 };
            s.support(node, &held[..count]);
            if i == n {
                s.support(node, &[Dof::Uz]);
                s.node_load("N", node, [-0.5, 0.0, 0.0, 0.0, 0.0, 0.0]);
            }
        }
        if i < n {
            let id = 1000 + i;
            let around = [at(i, 0), at(i + 1, 0), at(i + 1, 0) + 100, at(i, 0) + 100];
            s.shell(id, around, thickness, "c", None);
            shells.push(id);
        }
    }
    s.shell_bed(
        "ground",
        &ShellBed {
            shells,
            modulus: k,
            ..ShellBed::default()
        },
    );
    s.allow_experimental();
    let d = modulus * thickness * thickness * thickness / 12.0;
    let shear = 5.0 / 6.0 * modulus / 2.0 * thickness;
    let waves = (1..8).map(|m| {
        let a = f64::from(m) * PI / length;
        d * a * a / (1.0 + d * a * a / shear) + k / (a * a)
    });
    let expected = waves.fold(f64::INFINITY, f64::min);
    let found = s.buckling(("N", 1.0), 1).unwrap();
    near(found.buckling_modes()[0].factor, expected, 1e-2);
}

#[test]
fn wrong_beds_say_what_is_wrong() {
    let run = |change: &dyn Fn(&mut ShellBed)| {
        let (mut s, shells) = slab(3e10, UnitSystem::Si);
        let mut bed = ShellBed {
            shells,
            modulus: K,
            friction: K,
            ..ShellBed::default()
        };
        change(&mut bed);
        s.shell_bed("raft", &bed);
        s
    };
    type Change<'a> = &'a dyn Fn(&mut ShellBed);
    let cases: [(Change<'_>, &str); 8] = [
        (&|b| b.shells.clear(), "list its `shells`"),
        (&|b| b.shells.push(999), "shell 999 is missing"),
        (&|b| b.shells.push(100), "shell 100 already rests"),
        (&|b| b.modulus = 0.0, "`modulus` must be positive"),
        (&|b| b.shear_stiffness = 1e7, "say in `beyond`"),
        (&|b| b.beyond = Some(true), "needs `shear_stiffness`"),
        (
            &|b| b.node_moduli = vec![(99, K)],
            "node 99 of `node_moduli`",
        ),
        (
            &|b| b.toward = Some([1.0, 0.0, 0.0]),
            "in the plane of shell",
        ),
    ];
    for (change, text) in cases {
        let document = run(change).document(json!({"method": "linearStatic"}));
        let found = engine_api::validate(&document.to_string()).unwrap();
        let found = format!("{found:?}");
        assert!(
            found.contains(text) && found.contains("raft"),
            "{text}: {found}"
        );
    }
    // Two zones that touch, both with ground beyond.
    let (mut s, shells) = slab(3e10, UnitSystem::Si);
    let (low, high): (Vec<u32>, _) = shells.into_iter().partition(|id| *id < 300);
    for (id, shells) in [("a", low), ("b", high)] {
        s.shell_bed(
            id,
            &ShellBed {
                shells,
                modulus: K,
                shear_stiffness: 1e7,
                beyond: Some(true),
                ..ShellBed::default()
            },
        );
    }
    let fault = format!("{:?}", s.static_linear().unwrap_err());
    assert!(fault.contains("join them"), "{fault}");
}
