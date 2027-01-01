//! Models written with functions, against closed solutions.
use engine_api::{
    input_sha256, Dimension, Dof, Force, Spectrum, SpectrumOptions, Structure, UnitSystem,
};
use engine_core::math;
use serde_json::json;
use std::f64::consts::PI;

type Checked = Result<(), Box<dyn std::error::Error>>;

fn close(actual: Option<f64>, expected: f64, tolerance: f64) {
    let actual = actual.unwrap_or(f64::NAN);
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs(),
        "{actual} != {expected}"
    );
}

/// Every kind of input. `test_structure.py` builds the same one and expects the same hash.
fn building() -> Structure {
    let mut s = Structure::space();
    for (id, x, y, z) in [
        (1, 0.0, 0.0, 0.0),
        (2, 6.0, 0.0, 0.0),
        (3, 6.0, 5.0, 0.0),
        (4, 0.0, 5.0, 0.0),
        (5, 0.0, 0.0, 3.0),
        (6, 6.0, 0.0, 3.0),
        (7, 6.0, 5.0, 3.0),
        (8, 0.0, 5.0, 3.0),
        (9, 9.0, 0.0, 0.0),
    ] {
        s.node(id, [x, y, z]);
    }
    s.material("concrete", &[("E", 25e9), ("G", 10e9)]);
    s.section(
        "column",
        &[("A", 0.16), ("J", 3.6e-3), ("Iy", 2.1e-3), ("Iz", 2.2e-3)],
    );
    s.section("brace", &[("A", 2e-3)]);
    for i in 1..=4 {
        s.member(i, [i, i + 4], "column", "concrete");
    }
    s.member(5, [5, 6], "column", "concrete")
        .offsets([0.2, 0.0, 0.0], [-0.2, 0.0, 0.0])
        .release_j([false, true, true]);
    s.member(6, [8, 7], "column", "concrete")
        .orientation([0.0, 1.0, 1.0]);
    s.truss(7, [9, 6], "brace", "concrete");
    s.shell(8, [5, 6, 7, 8], 0.2, "concrete", Some([1.0, 0.0, 0.0]));
    s.spring(9, &[3], Dof::Rz, 1e6);
    s.fixed(1).fixed(2).pinned(4).pinned(9);
    s.support(3, &[Dof::Ux, Dof::Uy, Dof::Uz]);
    s.node_load("dead", 7, [0.0, 0.0, -5e4, 0.0, 1e3, 0.0]);
    s.uniform_load("dead", 5, [0.0, 0.0, -8e3]);
    s.surface_load("dead", 8, [0.0, 0.0, -4e3]);
    s.trapezoidal_load("live", 6, [0.25, 0.75], [0.0; 3], [0.0, 0.0, -6e3]);
    s.point_load("live", 5, 0.5, [0.0, 0.0, -2e4, 0.0, 3e3, 0.0]);
    s.temperature_load("live", 6, 1e-5, 20.0, [0.0, 15.0]);
    s.combination("U", &[("dead", 1.25), ("live", 1.5)]);
    s
}

#[test]
fn document_is_the_one_that_python_builds() -> Checked {
    let mut s = building();
    let results = s.static_linear()?;
    s.settlement(4, Dof::Rx, 1e-4);
    let document = s.document(json!({"method": "linearStatic"})).to_string();
    assert_eq!(
        input_sha256(&document)?,
        "663d7269253b113f4e33be6aefe04ad0a297612cff9af5fd8fe8411d3ad4d432"
    );
    let combined = results.combination("U").and_then(|c| c.node(7));
    let part = |case: &str| results.case(case).and_then(|c| c.node(7)).map(|n| n.uz());
    let sum = part("dead").zip(part("live"));
    close(
        combined.map(|n| n.uz()),
        sum.map_or(f64::NAN, |(d, l)| 1.25 * d + 1.5 * l),
        1e-9,
    );
    assert_eq!(results.case("dead").map(|c| c.shells.len()), Some(1));
    Ok(())
}

/// `building` written by hand in N and mm.
fn building_in_millimeters() -> Structure {
    let mut s = Structure::space().with_units(UnitSystem::NewtonMillimeter);
    for (id, x, y, z) in [
        (1, 0.0, 0.0, 0.0),
        (2, 6e3, 0.0, 0.0),
        (3, 6e3, 5e3, 0.0),
        (4, 0.0, 5e3, 0.0),
        (5, 0.0, 0.0, 3e3),
        (6, 6e3, 0.0, 3e3),
        (7, 6e3, 5e3, 3e3),
        (8, 0.0, 5e3, 3e3),
        (9, 9e3, 0.0, 0.0),
    ] {
        s.node(id, [x, y, z]);
    }
    s.material("concrete", &[("E", 25e3), ("G", 10e3)]);
    s.section(
        "column",
        &[("A", 160e3), ("J", 3.6e9), ("Iy", 2.1e9), ("Iz", 2.2e9)],
    );
    s.section("brace", &[("A", 2e3)]);
    for i in 1..=4 {
        s.member(i, [i, i + 4], "column", "concrete");
    }
    s.member(5, [5, 6], "column", "concrete")
        .offsets([200.0, 0.0, 0.0], [-200.0, 0.0, 0.0])
        .release_j([false, true, true]);
    s.member(6, [8, 7], "column", "concrete")
        .orientation([0.0, 1.0, 1.0]);
    s.truss(7, [9, 6], "brace", "concrete");
    s.shell(8, [5, 6, 7, 8], 200.0, "concrete", Some([1.0, 0.0, 0.0]));
    s.spring(9, &[3], Dof::Rz, 1e9);
    s.fixed(1).fixed(2).pinned(4).pinned(9);
    s.support(3, &[Dof::Ux, Dof::Uy, Dof::Uz]);
    s.node_load("dead", 7, [0.0, 0.0, -5e4, 0.0, 1e6, 0.0]);
    s.uniform_load("dead", 5, [0.0, 0.0, -8.0]);
    s.surface_load("dead", 8, [0.0, 0.0, -4e-3]);
    s.trapezoidal_load("live", 6, [0.25, 0.75], [0.0; 3], [0.0, 0.0, -6.0]);
    s.point_load("live", 5, 0.5, [0.0, 0.0, -2e4, 0.0, 3e6, 0.0]);
    s.temperature_load("live", 6, 1e-5, 20.0, [0.0, 0.015]);
    s.combination("U", &[("dead", 1.25), ("live", 1.5)]);
    s
}

/// Pinned frame of 6 × 3.5 m with 80 kN at a head: the diagonal that is compressed takes it all,
/// and the couple goes to the column that is pulled.
#[test]
fn two_halves_of_a_strut_in_other_units() -> Checked {
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    for (id, x, z) in [(1, 0.0, 0.0), (2, 6.0, 0.0), (3, 0.0, 3.5), (4, 6.0, 3.5)] {
        s.node(id, [x, 0.0, z]);
    }
    s.material("masonry", &[("E", 3e6), ("G", 1e6)]);
    s.section("bar", &[("A", 0.16)]);
    for (id, nodes) in (1..).zip([[1, 3], [2, 4], [3, 4], [1, 4], [2, 3]]) {
        s.truss(id, nodes, "bar", "masonry");
    }
    s.pinned(1).pinned(2);
    s.support(3, &[Dof::Uy]).support(4, &[Dof::Uy]);
    s.strut("bay", [4, 5]).allow_experimental();
    s.node_load("E", 3, [80.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let results = s.static_linear()?;
    let case = results.case("E").ok_or("E")?;
    assert_eq!((case.struts.len(), case.struts[0].member), (1, 5));
    close(
        Some(case.struts[0].force),
        80.0 * math::hypot(6.0, 3.5) / 6.0,
        1e-9,
    );
    let column = case.member(1).map(|m| m.stations[0].forces[0]);
    close(column, 80.0 * 3.5 / 6.0, 1e-9);
    Ok(())
}

fn proportional(actual: &[f64], expected: &[f64], factors: &[f64]) {
    assert_eq!(
        (actual.len(), expected.len()),
        (factors.len(), factors.len())
    );
    for ((actual, expected), factor) in actual.iter().zip(expected).zip(factors) {
        close(Some(*actual), expected * factor, 1e-12);
    }
}

#[test]
fn other_units_give_the_same_document_and_convert_the_results() -> Checked {
    let (s, reference) = (building_in_millimeters(), building());
    let analysis = json!({"method": "linearStatic"});
    assert_eq!(
        input_sha256(&s.document(analysis.clone()).to_string())?,
        input_sha256(&reference.document(analysis).to_string())?
    );
    let (results, si) = (s.static_linear()?, reference.static_linear()?);
    assert_eq!(results.units(), UnitSystem::NewtonMillimeter);
    assert_eq!(results.to_json(), si.to_json());
    let (case, si) = results
        .combination("U")
        .zip(si.combination("U"))
        .ok_or("U")?;
    let forces = [1.0, 1.0, 1.0, 1e3, 1e3, 1e3];
    for (a, b) in case.nodes.iter().zip(&si.nodes) {
        proportional(
            &a.displacements,
            &b.displacements,
            &[1e3, 1e3, 1e3, 1.0, 1.0, 1.0],
        );
        proportional(&a.reactions, &b.reactions, &forces);
    }
    for (id, factors) in [
        (5, [forces, forces].concat()),
        (7, vec![1.0; 6]),
        (9, vec![1e3]),
    ] {
        let (a, b) = case.member(id).zip(si.member(id)).ok_or("member")?;
        proportional(&a.end_forces, &b.end_forces, &factors);
    }
    let (a, b) = case.member(5).zip(si.member(5)).ok_or("member")?;
    for (a, b) in a.stations.iter().zip(&b.stations) {
        proportional(&a.forces, &b.forces, &forces);
    }
    for (force, factor) in [(Force::Vz, 1.0), (Force::My, 1e3)] {
        let (a, b) = a.range(force).zip(b.range(force)).ok_or("range")?;
        proportional(&[a.0, a.1], &[b.0, b.1], &[factor; 2]);
    }
    let (a, b) = case.shell(8).zip(si.shell(8)).ok_or("shell")?;
    for (a, b) in a.points.iter().zip(&b.points) {
        proportional(
            &a.resultants,
            &b.resultants,
            &[1e-3, 1e-3, 1e-3, 1.0, 1.0, 1.0, 1e-3, 1e-3],
        );
    }
    Ok(())
}

#[test]
fn dynamics_and_buckling_in_other_units() -> Checked {
    // Cantilever of 4 m, EI = 2000 kN·m², with 500 kg and 20 kg·m² at the tip.
    let column = |units: UnitSystem, meter: f64, newton: f64| {
        let kilogram = newton / meter; // 1 N = 1 kg·m/s²
        let mut s = Structure::plane().with_units(units);
        s.node(1, [0.0; 3]).node(2, [0.0, 4.0 * meter, 0.0]);
        s.material("m", &[("E", 2e10 * newton / (meter * meter))]);
        let square = meter * meter;
        s.section("s", &[("A", square), ("I", 1e-4 * square * square)]);
        s.member(1, [1, 2], "s", "m");
        s.fixed(1).allow_experimental();
        s.node_load("G", 2, [0.0, -1e3 * newton, 0.0, 0.0, 0.0, 0.0]);
        let mut by_case = s.clone();
        by_case.mass_from_case("G", 1.0, 9.81 * meter);
        let (mass, inertia) = (500.0 * kilogram, 20.0 * kilogram * square);
        s.mass(2, [mass, 0.0, 0.0, 0.0, 0.0, inertia]);
        (s, by_case, mass, inertia)
    };
    let spectrum = |meter: f64| SpectrumOptions {
        modes: 1,
        spectra: vec![Spectrum {
            direction: [1.0, 0.0, 0.0],
            points: vec![(0.0, 3.0 * meter), (10.0, 3.0 * meter)],
            damping: 0.05,
            residual_acceleration: 2.0 * meter,
            ..Spectrum::default()
        }],
        ..Default::default()
    };
    let (si, ..) = column(UnitSystem::Si, 1.0, 1.0);
    for (units, meter, newton) in [
        (UnitSystem::NewtonMillimeter, 1e3, 1.0),
        (UnitSystem::TonneForceMeter, 1.0, 1.0 / 9806.65),
        (UnitSystem::KipInch, 1.0 / 0.0254, 1.0 / 4448.2216152605),
    ] {
        let (s, by_case, mass, inertia) = column(units, meter, newton);
        for (mode, si) in s.modal(2)?.modes.iter().zip(&si.modal(2)?.modes) {
            let (tip, reference) = (&mode.shape[1], &si.shape[1]);
            close(mode.period, si.period.ok_or("period")?, 1e-9);
            let modal_mass = mass * tip.ux() * tip.ux() + inertia * tip.rz() * tip.rz();
            close(Some(modal_mass), 1.0, 1e-9);
            close(
                Some(tip.rz() / tip.ux() * meter),
                reference.rz() / reference.ux(),
                1e-9,
            );
            close(
                Some(mode.participation[0].effective_mass),
                si.participation[0].effective_mass * newton / meter,
                1e-9,
            );
        }
        let total = by_case.modal(1)?.modes[0].participation[0].effective_mass;
        close(Some(total), 1e3 / 9.81 * newton / meter, 1e-9);
        let (a, b) = (
            s.response_spectrum(&spectrum(meter))?,
            si.response_spectrum(&spectrum(1.0))?,
        );
        // What the mode leaves out moves with 2 m/s².
        let outside = mass - s.modal(1)?.modes[0].participation[0].effective_mass;
        let residuals = [&a, &b].map(|r| r.envelopes[0].residual.as_ref());
        let (x, y) = residuals[0].zip(residuals[1]).ok_or("residual")?;
        close(Some(x.base_shear), outside * 2.0 * meter, 1e-9);
        close(Some(x.nodes[1].ux()), y.nodes[1].ux() * meter, 1e-9);
        let (a, b) = a.envelopes.last().zip(b.envelopes.last()).ok_or("last")?;
        assert!(a.residual.is_none());
        close(Some(a.base_shear), b.base_shear * newton, 1e-9);
        close(Some(a.nodes[1].ux()), b.nodes[1].ux() * meter, 1e-9);
        close(Some(a.base_force[0]), b.base_force[0] * newton, 1e-9);
        let (a, b) = (&a.members[0], &b.members[0]);
        close(
            Some(a.end_forces[2]),
            b.end_forces[2] * newton * meter,
            1e-9,
        );
        let moment = |m: &engine_api::MemberResults| m.stations[0].concurrent.map(|c| c[2][2]);
        close(moment(a), moment(b).ok_or("moment")? * newton * meter, 1e-9);
        let (a, b) = (s.buckling(("G", 1.0), 1)?, si.buckling(("G", 1.0), 1)?);
        let (a, b) = (&a.buckling_modes()[0], &b.buckling_modes()[0]);
        close(Some(a.factor), b.factor, 1e-9);
        close(Some(a.shape[1].rz() * meter), b.shape[1].rz(), 1e-9);
    }
    Ok(())
}

#[test]
fn likely_unit_mistakes_warn_without_changing_the_results() -> Checked {
    let units = UnitSystem::Si;
    let (gpa, mm4) = (Dimension::STRESS, Dimension::INERTIA);
    for (modulus, inertia, density, expected) in [
        ("200 GPa", "8e7 mm4", 7850.0, vec![]),
        ("1 GPa", "8e7 mm4", 22_500.0, vec![]),
        ("200 MPa", "8e7 mm4", 0.0, vec!["SCALE", "LARGE"]),
        ("200 Pa", "8e7 mm4", 0.0, vec!["LARGE"]),
        ("200 GPa", "8000 m4", 78_500.0, vec!["SCALE", "SCALE"]),
    ] {
        let mut s = Structure::plane();
        s.node(1, [0.0; 3]).node(2, [4.0, 0.0, 0.0]).fixed(1);
        let (e, i) = (units.read(modulus, gpa)?, units.read(inertia, mm4)?);
        s.material("m", &[("E", e), ("rho", density)]);
        s.section("s", &[("A", 0.01), ("I", i)]);
        s.member(1, [1, 2], "s", "m");
        s.node_load("Q", 2, [0.0, -12e3, 0.0, 0.0, 0.0, 0.0]);
        let results = s.static_linear()?;
        let warnings: Vec<_> = results.warnings().collect();
        assert_eq!(warnings.len(), expected.len(), "{warnings:?}");
        for (warning, part) in warnings.iter().zip(expected) {
            assert!(warning.contains(part), "{warning}");
        }
        let tip = results.case("Q").and_then(|c| c.node(2)).map(|n| n.uy());
        close(tip, -12e3 * 64.0 / (3.0 * e * i), 1e-9);
    }
    Ok(())
}

#[test]
fn default_orientation_bends_about_the_strong_axis() -> Checked {
    let (e, iy, iz, l, p) = (200e9, 9e-5, 2e-5, 4.0, 1e4);
    for (end, force, axis) in [
        ([l, 0.0, 0.0], [0.0, 0.0, -p, 0.0, 0.0, 0.0], 2),
        ([0.0, 0.0, l], [-p, 0.0, 0.0, 0.0, 0.0, 0.0], 0),
    ] {
        let mut s = Structure::space();
        s.node(1, [0.0; 3]).node(2, end).fixed(1);
        s.material("steel", &[("E", e), ("G", 77e9)]);
        s.section("I", &[("A", 5e-3), ("J", 1e-7), ("Iy", iy), ("Iz", iz)]);
        s.member(1, [1, 2], "I", "steel");
        s.node_load("Q", 2, force);
        let results = s.static_linear()?;
        let case = results.case("Q").ok_or("Q")?;
        close(
            case.node(2).map(|n| n.displacements[axis]),
            -p * l * l * l / (3.0 * e * iy),
            1e-9,
        );
        let moment = case.member(1).and_then(|m| m.range(Force::My));
        close(moment.map(|(a, b)| a.abs().max(b.abs())), p * l, 1e-9);
    }
    Ok(())
}

#[test]
fn trusses_do_not_rotate_their_nodes() -> Checked {
    // Two bars at 45 degrees: each takes P / (2 sin 45), and the node sinks N L / (E A sin 45).
    let mut s = Structure::plane();
    s.node(1, [-3.0, 0.0, 0.0]).node(2, [3.0, 0.0, 0.0]);
    s.node(3, [0.0, -3.0, 0.0]).pinned(1).fixed(2);
    s.material("steel", &[("E", 200e9), ("G", 77e9)]);
    s.section("bar", &[("A", 1e-3)]);
    s.truss(1, [1, 3], "bar", "steel");
    s.truss(2, [2, 3], "bar", "steel");
    s.node_load("Q", 3, [0.0, -1e5, 0.0, 0.0, 0.0, 0.0]);
    let results = s.static_linear()?;
    let case = results.case("Q").ok_or("Q")?;
    let (sine, length) = (math::sqrt(0.5), 3.0 * math::sqrt(2.0));
    let axial = 1e5 / (2.0 * sine);
    close(
        case.node(3).map(|n| n.uy()),
        -axial * length / (200e6 * sine),
        1e-12,
    );
    close(
        case.member(2).and_then(|m| m.range(Force::N)).map(|r| r.0),
        axial,
        1e-12,
    );
    Ok(())
}

#[test]
fn dynamics_of_one_mass_on_two_bars() -> Checked {
    let (mass, stiffness, acceleration) = (5.0, 180.0, 3.0);
    let mut s = Structure::plane();
    s.node(1, [0.0; 3])
        .node(2, [2.0, 0.0, 0.0])
        .node(3, [0.0, 1.0, 0.0]);
    s.material("m", &[("E", 2.0 * stiffness)])
        .section("s", &[("A", 1.0)]);
    s.truss(1, [1, 2], "s", "m").truss(2, [1, 3], "s", "m");
    s.pinned(2).pinned(3);
    let spectra = SpectrumOptions {
        modes: 2,
        spectra: vec![Spectrum {
            direction: [1.0, 0.0, 0.0],
            points: vec![(0.0, acceleration), (10.0, acceleration)],
            damping: 0.05,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut by_case = s.clone();
    s.mass(1, [mass, mass, 0.0, 0.0, 0.0, 0.0]);
    by_case.node_load("weight", 1, [0.0, -mass * 9.81, 0.0, 0.0, 0.0, 0.0]);
    by_case.mass_from_case("weight", 1.0, 9.81);
    for s in [s, by_case] {
        let modes = s.modal(2)?.modes;
        close(
            modes[0].period,
            2.0 * PI * math::sqrt(mass / stiffness),
            1e-12,
        );
        close(Some(modes[0].participation[0].effective_mass), mass, 1e-12);
        let spectrum = s.response_spectrum(&spectra)?;
        let last = spectrum.envelopes.last().ok_or("envelope")?;
        close(
            Some(last.nodes[0].ux()),
            mass * acceleration / stiffness,
            1e-12,
        );
        close(Some(last.base_shear), mass * acceleration, 1e-12);
    }
    Ok(())
}

#[test]
fn second_order_of_a_column() -> Checked {
    // Cantilever of 8 parts: Pcr = pi^2 EI / (4 L^2); tip = H L^3/(3EI) * 3(tan a - a)/a^3.
    let (l, ei) = (4.0, 2e6);
    let critical = PI * PI * ei / (4.0 * l * l);
    let mut s = Structure::plane();
    s.material("m", &[("E", 2e10)])
        .section("s", &[("A", 1.0), ("I", 1e-4)]);
    for i in 0..=8 {
        s.node(i + 1, [0.0, l * f64::from(i) / 8.0, 0.0]);
        if i > 0 {
            s.member(i, [i, i + 1], "s", "m");
        }
    }
    s.fixed(1);
    s.node_load("G", 9, [0.0, -critical, 0.0, 0.0, 0.0, 0.0]);
    s.node_load("H", 9, [1e3, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let a = PI / 2.0 * math::sqrt(0.3);
    let tip = 1e3 * l * l * l / (3.0 * ei) * 3.0 * (math::tan(a) - a) / (a * a * a);
    let results = s.p_delta(("G", 0.3), ("H", 1.0))?;
    close(
        results
            .combination("pDelta")
            .and_then(|c| c.node(9))
            .map(|n| n.ux()),
        tip,
        1e-4,
    );
    let refused = s.buckling(("G", 1.0), 1).map(|_| ()).unwrap_err();
    assert!(refused.to_string().contains("allow_experimental"));
    let factors = s.allow_experimental().buckling(("G", 1.0), 1)?;
    close(
        factors.buckling_modes().first().map(|m| m.factor),
        1.0,
        1e-4,
    );
    Ok(())
}

#[test]
fn errors_keep_the_engine_code_and_entities() {
    let mut s = Structure::plane();
    s.node(1, [0.0; 3]).node(2, [1.0, 0.0, 0.0]);
    s.material("m", &[("E", 1.0)])
        .section("s", &[("A", 1.0), ("I", 1.0)]);
    s.member(1, [1, 2], "s", "m");
    s.node_load("Q", 2, [0.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
    let fault = s.static_linear().map(|_| ()).unwrap_err();
    assert_eq!(fault.diagnostics[0].code, "ENG-E-0006");
    assert!(!fault.diagnostics[0].entities.is_empty());
    s.fixed(1).fixed(7);
    let fault = s.static_linear().map(|_| ()).unwrap_err();
    assert_eq!(fault.diagnostics[0].code, "ENG-E-0003");
}
