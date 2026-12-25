//! Rigid and flexible slabs on continuous ground, and the ground of two parameters.
use engine_core::math;
use engine_core::EResult;
use engine_geo::raft::{Contact, Coupled, Raft, SlabResponse};
use engine_geo::settlement::{
    rigid_disc, Compressibility, Elastic, Footing, Ground, Preconsolidation, SoilLayer,
};
use engine_geo::vlasov;
use engine_geo::{Layer, Parameter, Provenance, StratifiedProfile};
use std::f64::consts::PI;

const SOIL: Elastic = Elastic {
    modulus: 30e6,
    poisson: 0.3,
};

fn profile() -> StratifiedProfile {
    let measured = |v| Some(Parameter::new(v, Provenance::Measured));
    let layer = Layer::new(20000.0, measured(18.0), measured(20.0));
    StratifiedProfile::new(vec![layer], measured(20000.0), measured(9.81)).unwrap()
}
/// So thick that its rigid base does not matter.
fn half_space(profile: &StratifiedProfile) -> Ground<'_> {
    let layer = SoilLayer {
        thickness: 19000.0,
        elastic: SOIL,
        compressibility: None,
    };
    Ground::new(vec![layer], profile, 0.0).unwrap()
}
/// `n`×`m` cells around the origin.
fn grid([a, b]: [f64; 2], [n, m]: [usize; 2]) -> Vec<Footing> {
    let (width_x, width_y) = (a / n as f64, b / m as f64);
    let cell = |c: usize| Footing {
        x: ((c % n) as f64 + 0.5) * width_x - a / 2.0,
        y: ((c / n) as f64 + 0.5) * width_y - b / 2.0,
        width_x,
        width_y,
        pressure: 0.0,
    };
    (0..n * m).map(cell).collect()
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
/// Position of a cell as the factors of a rigid motion: down, and the two slopes.
fn row(c: &Footing) -> [f64; 3] {
    [1.0, c.x, c.y]
}

/// Rigid slab with a force `P` and the moments `P·x`, `P·y`, on reference springs of
/// modulus `k`.
fn rigid(
    ground: &Ground,
    cells: &[Footing],
    load: [f64; 3],
    k: f64,
    contact: Contact,
) -> EResult<Coupled> {
    let mut a = [[0.0; 3]; 3];
    for (c, r) in cells.iter().map(|c| (c, row(c))) {
        for (i, line) in a.iter_mut().enumerate() {
            for (sum, v) in line.iter_mut().zip(r) {
                *sum += k * c.area() * r[i] * v;
            }
        }
    }
    let cofactor = |i: usize, j: usize| {
        let at = |p: usize, q: usize| a[(i + p) % 3][(j + q) % 3];
        at(1, 1) * at(2, 2) - at(1, 2) * at(2, 1)
    };
    let determinant: f64 = (0..3).map(|j| a[0][j] * cofactor(0, j)).sum();
    let motion = |b: [f64; 3]| -> [f64; 3] {
        std::array::from_fn(|i| dot([0, 1, 2].map(|j| cofactor(j, i)), b) / determinant)
    };
    let loaded = motion(load);
    let settlements: Vec<f64> = cells.iter().map(|c| dot(loaded, row(c))).collect();
    let flexibility = |forces: &[f64]| {
        let mut load = [0.0; 3];
        for (c, f) in cells.iter().zip(forces) {
            for (sum, v) in load.iter_mut().zip(row(c)) {
                *sum += f * v;
            }
        }
        let motion = motion(load);
        Ok(cells.iter().map(|c| dot(motion, row(c))).collect())
    };
    let slab = SlabResponse {
        moduli: &vec![k; cells.len()],
        settlements: &settlements,
        flexibility: &flexibility,
    };
    Raft::new(ground, cells)?.couple(&slab, contact)
}
/// Resultant force and moments of the ground.
fn resultant(cells: &[Footing], r: &Coupled) -> [f64; 3] {
    let mut sum = [0.0; 3];
    for (c, p) in cells.iter().zip(&r.pressures) {
        for (sum, v) in sum.iter_mut().zip(row(c)) {
            *sum += p * c.area() * v;
        }
    }
    sum
}

#[test]
fn a_rigid_disc_settles_and_presses_as_boussinesq_says() {
    let profile = profile();
    let ground = half_space(&profile);
    let errors = [6, 12].map(|n| {
        // Squares whose center is inside a circle of 1 m, and the disc of the same area.
        let mut cells = grid([2.0, 2.0], [n, n]);
        cells.retain(|c| math::hypot(c.x, c.y) < 1.0);
        let area: f64 = cells.iter().map(Footing::area).sum();
        let radius = math::sqrt(area / PI);
        let r = rigid(&ground, &cells, [1e5, 0.0, 0.0], 1e7, Contact::NoTension).unwrap();
        assert!((resultant(&cells, &r)[0] / 1e5 - 1.0).abs() < 1e-12);
        let mut worst = 0.0;
        // p = P/(2πa²)/√(1 − r²/a²): half of the mean at the center.
        for (c, p) in cells.iter().zip(&r.pressures) {
            let part = math::hypot(c.x, c.y) / radius;
            if part < 0.6 {
                let exact = 1e5 / (2.0 * area) / math::sqrt(1.0 - part * part);
                worst = f64::max(worst, (p / exact - 1.0).abs());
            }
        }
        let e = r.settlements[0] / rigid_disc(1e5, radius, SOIL).unwrap() - 1.0;
        assert!(worst < if n == 6 { 0.08 } else { 0.04 }, "{n} {worst}");
        e
    });
    assert!(
        errors[0] < 0.03 && errors[1] < 0.6 * errors[0],
        "{errors:?}"
    );
}

#[test]
fn the_reference_springs_do_not_matter_and_narrow_cells_at_the_sides_help() {
    let profile = profile();
    let ground = half_space(&profile);
    let factor = |cells: &[Footing], k: f64| {
        let r = rigid(&ground, cells, [1e5, 0.0, 0.0], k, Contact::Bonded).unwrap();
        r.settlements[0] * SOIL.modulus * 2.0 / (1e5 * 0.91)
    };
    let even = grid([2.0, 2.0], [8, 8]);
    let (soft, hard) = (factor(&even, 1e6), factor(&even, 1e9));
    assert!((soft / hard - 1.0).abs() < 1e-8, "{soft} {hard}");
    // Each half of the even cells is an upper bound that falls as 1/n, so two of them give the
    // limit; the graded cells must be nearer.
    let coarse = factor(&grid([2.0, 2.0], [4, 4]), 1e7);
    let limit = 2.0 * soft - coarse;
    let line: Vec<f64> = (0..=8).map(|i| -math::cos(PI * i as f64 / 8.0)).collect();
    let side = |i: usize| ((line[i] + line[i + 1]) / 2.0, line[i + 1] - line[i]);
    let cell = |c: usize| {
        let ((x, width_x), (y, width_y)) = (side(c % 8), side(c / 8));
        Footing {
            x,
            y,
            width_x,
            width_y,
            pressure: 0.0,
        }
    };
    let graded = factor(&(0..64).map(cell).collect::<Vec<_>>(), 1e7);
    assert!(
        (graded - limit).abs() < 0.6 * (soft - limit),
        "{graded} {soft} {limit}"
    );
}

#[test]
fn a_slab_lifts_where_the_ground_would_pull() {
    let profile = profile();
    let ground = half_space(&profile);
    let cells = grid([3.0, 2.0], [9, 6]);
    // Outside the core, and off both axes.
    let load = [1e5, 0.9e5, 0.2e5];
    let bonded = rigid(&ground, &cells, load, 1e7, Contact::Bonded).unwrap();
    assert!(bonded.pressures.iter().any(|p| *p < 0.0));
    let r = rigid(&ground, &cells, load, 1e7, Contact::NoTension).unwrap();
    let lifted = r.pressures.iter().filter(|p| **p == 0.0).count();
    assert!(lifted > 9 && lifted < 40, "{lifted}");
    for (found, load) in resultant(&cells, &r).iter().zip(load) {
        assert!((found - load).abs() < 1e-9 * 1e5);
    }
    // The slab is a plane, presses only where both settle the same, and is never below the
    // ground.
    let plane = |i: usize| r.settlements[i];
    for (i, c) in cells.iter().enumerate() {
        let (column, line) = (i % 9, i / 9);
        let expected =
            plane(0) + column as f64 * (plane(1) - plane(0)) + line as f64 * (plane(9) - plane(0));
        assert!((plane(i) - expected).abs() < 1e-9 * plane(8).abs());
        let gap = r.ground[i] - r.settlements[i];
        if r.pressures[i] == 0.0 {
            assert!(gap > 0.0 && r.moduli[i] == 0.0);
        } else {
            assert!(r.pressures[i] > 0.0 && gap.abs() < 1e-15);
            assert!((r.moduli[i] * r.settlements[i] / r.pressures[i] - 1.0).abs() < 1e-12);
        }
        // The correction turns the springs into the ground.
        let force = 1e7 * c.area() * r.settlements[i] - r.corrections[i];
        assert!((force - r.pressures[i] * c.area()).abs() < 1e-6);
    }
    // Outside the base nothing holds it.
    let out = rigid(&ground, &cells, [1e5, 1.6e5, 0.0], 1e7, Contact::NoTension).unwrap_err();
    assert!(["ENG-E-0006", "ENG-E-0007"].contains(&out.code), "{out:?}");
}

#[test]
fn ground_that_consolidates_is_followed_to_its_own_settlements() {
    let profile = profile();
    let clay = |thickness| SoilLayer {
        thickness,
        elastic: Elastic {
            modulus: 20e6,
            poisson: 0.35,
        },
        compressibility: Some(Compressibility::Indices {
            compression: 0.25,
            recompression: 0.04,
            void_ratio: 0.8,
            preconsolidation: Preconsolidation::Ratio(1.3),
        }),
    };
    let ground = Ground::new(vec![clay(3.0), clay(5.0)], &profile, 1.5).unwrap();
    let cells = grid([5.0, 4.0], [5, 4]);
    let load = |p: f64| [p, 0.3 * p, -0.2 * p];
    let r = rigid(&ground, &cells, load(1.5e6), 1e7, Contact::NoTension).unwrap();
    assert!(r.iterations > 1 && r.iterations < 12);
    // Checked with the public settlements: the mean of four Gauss points of each cell.
    let loaded: Vec<Footing> = cells
        .iter()
        .zip(&r.pressures)
        .map(|(c, p)| Footing { pressure: *p, ..*c })
        .collect();
    let away = 0.5 / math::sqrt(3.0);
    for (c, w) in cells.iter().zip(&r.settlements) {
        let at = |x: f64, y: f64| {
            let (x, y) = (c.x + x * away * c.width_x, c.y + y * away * c.width_y);
            ground.settlement_at(&loaded, x, y).unwrap().total
        };
        let mean = (at(-1.0, -1.0) + at(1.0, -1.0) + at(1.0, 1.0) + at(-1.0, 1.0)) / 4.0;
        assert!((mean / w - 1.0).abs() < 1e-8, "{mean} {w}");
    }
    // Zones: the outer cells and the inner ones; the outer modulus is greater.
    let zones: Vec<usize> = (0..20)
        .map(|i| usize::from((1..4).contains(&(i % 5)) && (1..3).contains(&(i / 5))))
        .collect();
    let zone = r.zone_moduli(&cells, &zones).unwrap();
    assert!(zone[0] > 1.2 * zone[1], "{zone:?}");
    let force: f64 = (0..20)
        .map(|i| zone[zones[i]] * r.settlements[i] * cells[i].area())
        .sum();
    assert!((force / 1.5e6 - 1.0).abs() < 1e-9);
}

#[test]
fn bad_data_of_a_raft_is_rejected() {
    let profile = profile();
    let ground = half_space(&profile);
    let cells = grid([2.0, 1.0], [2, 1]);
    let one = |forces: &[f64]| Ok(forces.iter().map(|f| 1e-7 * f).collect());
    let run = |moduli: &[f64], settlements: &[f64], cells: &[Footing]| {
        let slab = SlabResponse {
            moduli,
            settlements,
            flexibility: &one,
        };
        Raft::new(&ground, cells)?.couple(&slab, Contact::Bonded)
    };
    assert!(run(&[1e7; 2], &[0.01; 2], &cells).is_ok());
    for (moduli, settlements, cells, code) in [
        (&[1e7][..], &[0.01; 2][..], &cells[..], "ENG-E-0010"),
        (&[1e7, 0.0], &[0.01; 2], &cells, "ENG-E-0010"),
        (&[1e7; 2], &[0.01, f64::NAN], &cells, "ENG-E-0008"),
        (&[], &[], &[], "ENG-E-0010"),
    ] {
        assert_eq!(run(moduli, settlements, cells).unwrap_err().code, code);
    }
    let short = |forces: &[f64]| Ok(forces[1..].to_vec());
    let slab = SlabResponse {
        moduli: &[1e7; 2],
        settlements: &[0.01; 2],
        flexibility: &short,
    };
    let raft = Raft::new(&ground, &cells).unwrap();
    let error = raft.couple(&slab, Contact::Bonded).unwrap_err();
    assert_eq!(error.code, "ENG-E-0010");
    let r = run(&[1e7; 2], &[0.01; 2], &cells).unwrap();
    assert_eq!(r.zone_moduli(&cells, &[0]).unwrap_err().code, "ENG-E-0010");
    assert_eq!(
        r.zone_moduli(&cells, &[0, 7]).unwrap_err().code,
        "ENG-E-0010"
    );
}

#[test]
fn the_two_parameters_are_the_integrals_of_the_profile() {
    let layer = vlasov::Layer {
        thickness: 6.0,
        soil: SOIL,
    };
    let [confined, shear] = [30e6 * 0.7 / (1.3 * 0.4), 30e6 / 2.6];
    for decay in [0.0, 0.0299, 0.0301, 1.5, 6.0, 40.0] {
        let found = layer.parameters(decay).unwrap();
        // Simpson over the depth.
        let n = 4000;
        let mut sum = [0.0; 2];
        for i in 0..=n {
            let x = 1.0 - i as f64 / n as f64;
            let (value, slope) = if decay == 0.0 {
                (x, 1.0)
            } else {
                let s = math::sinh(decay);
                (math::sinh(decay * x) / s, decay * math::cosh(decay * x) / s)
            };
            let weight = if i == 0 || i == n {
                1.0
            } else {
                [2.0, 4.0][i % 2]
            } / (3 * n) as f64;
            sum[0] += weight * slope * slope;
            sum[1] += weight * value * value;
        }
        let k = found.modulus / (confined / 6.0 * sum[0]);
        let g = found.shear / (shear * 6.0 * sum[1]);
        assert!(
            (k - 1.0).abs() < 1e-7 && (g - 1.0).abs() < 1e-7,
            "{decay} {k} {g}"
        );
    }
    // A decay so large that sinh overflows: the ground of a half space.
    let deep = layer.parameters(2000.0).unwrap();
    assert!((deep.modulus / (confined * 2000.0 / 12.0) - 1.0).abs() < 1e-12);
    // The decay makes k ∫w² + G ∫|∇w|² least.
    let ratio = 0.7;
    let best = layer.decay(ratio).unwrap();
    let energy = |decay| {
        let p = layer.parameters(decay).unwrap();
        p.modulus + p.shear * ratio
    };
    assert!(energy(best) < energy(best * 1.01) && energy(best) < energy(best * 0.99));
    let clay = vlasov::Layer {
        soil: Elastic {
            poisson: 0.5,
            ..SOIL
        },
        ..layer
    };
    assert_eq!(clay.parameters(1.0).unwrap_err().code, "ENG-E-0010");
    assert_eq!(layer.parameters(-1.0).unwrap_err().code, "ENG-E-0010");
    assert_eq!(layer.decay(f64::NAN).unwrap_err().code, "ENG-E-0008");
}
