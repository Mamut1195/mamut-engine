//! Mohr–Coulomb and Drucker–Prager: the return at a point, and collapse loads.
mod common;
use common::*;
use engine_core::math;
use engine_elements_solid::*;
use std::sync::Arc;

const DEGREE: f64 = PI / 180.0;

fn strength(cohesion: f64, friction: f64, dilatancy: f64) -> Strength {
    Strength {
        cohesion,
        friction: friction * DEGREE,
        dilatancy: dilatancy * DEGREE,
    }
}
fn respond(law: &dyn SolidLaw, strain: &Voigt, history: &[f64]) -> (LawResponse, Vec<f64>) {
    let mut trial = vec![0.0; law.state_len()];
    let r = law.respond(strain, history, &mut trial).unwrap();
    (r, trial)
}
/// Strains without symmetry, spread over every part of the surface.
fn strains() -> Vec<Voigt> {
    let mut seed = 7u64;
    let mut next = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    };
    (0..600)
        .map(|i| {
            // Squeezed, near zero, stretched, and with one axis much longer than the others.
            let shift = [
                [-2e-3; 3],
                [-5e-4; 3],
                [2e-3; 3],
                [2e-3, 2e-3, -6e-3],
                [-4e-3, 5e-3, -4e-3],
            ][i % 5];
            std::array::from_fn(|c| 3e-3 * next() + if c < 3 { shift[c] } else { 0.0 })
        })
        .collect()
}
/// Principal stresses, largest first, from the invariants: independent of the library.
fn principal(s: &Voigt) -> [f64; 3] {
    let mean = (s[0] + s[1] + s[2]) / 3.0;
    let d = [s[0] - mean, s[1] - mean, s[2] - mean];
    let j2 =
        0.5 * (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) + s[3] * s[3] + s[4] * s[4] + s[5] * s[5];
    let j3 = d[0] * (d[1] * d[2] - s[4] * s[4]) - s[3] * (s[3] * d[2] - s[4] * s[5])
        + s[5] * (s[3] * s[4] - d[1] * s[5]);
    let r = math::sqrt(j2 / 3.0);
    if r == 0.0 {
        return [mean; 3];
    }
    let angle = math::acos((j3 / (2.0 * r * r * r)).clamp(-1.0, 1.0)) / 3.0;
    [0.0, -2.0 * PI / 3.0, 2.0 * PI / 3.0].map(|a| mean + 2.0 * r * math::cos(angle + a))
}

fn laws() -> Vec<(Arc<dyn SolidLaw>, &'static str)> {
    let mc = |c, p, d| -> Arc<dyn SolidLaw> {
        Arc::new(MohrCoulomb::new(50e6, 0.3, strength(c, p, d)).unwrap())
    };
    let dp = |c: Cone| -> Arc<dyn SolidLaw> { Arc::new(DruckerPrager::new(50e6, 0.3, c).unwrap()) };
    vec![
        (mc(20e3, 30.0, 30.0), "associated"),
        (mc(20e3, 35.0, 5.0), "dilatant"),
        (mc(20e3, 25.0, 0.0), "no dilatancy"),
        (mc(40e3, 0.0, 0.0), "Tresca"),
        (
            dp(Cone::compression(&strength(20e3, 30.0, 30.0)).unwrap()),
            "cone",
        ),
        (
            dp(Cone::extension(&strength(20e3, 30.0, 10.0)).unwrap()),
            "inner cone",
        ),
        (
            dp(Cone::plane_strain(&strength(40e3, 0.0, 0.0)).unwrap()),
            "von Mises",
        ),
    ]
}

#[test]
fn every_return_lands_on_the_surface_and_its_tangent_is_the_derivative() {
    for (law, name) in laws() {
        let start = law.initial_state();
        let (mut plastic, mut nonsymmetric) = (0, 0.0f64);
        for strain in strains() {
            // From a history that is not virgin.
            let first = strain.map(|e| -0.4 * e);
            let (_, history) = respond(law.as_ref(), &first, &start);
            let (r, trial) = respond(law.as_ref(), &strain, &history);
            plastic += i32::from(trial[6] > history[6]);
            // Repeating the strain on the accepted history gives the same stress.
            let (again, _) = respond(law.as_ref(), &strain, &trial);
            let size = 50e6 * 1e-2;
            for (a, b) in r.stress.iter().zip(again.stress) {
                assert!((a - b).abs() < 1e-12 * size, "{name}");
            }
            for j in 0..6 {
                let h = 1e-9;
                let side = |sign: f64| {
                    let mut e = strain;
                    e[j] += sign * h;
                    respond(law.as_ref(), &e, &history).0.stress
                };
                let (up, down) = (side(1.0), side(-1.0));
                for i in 0..6 {
                    let slope = (up[i] - down[i]) / (2.0 * h);
                    assert!(
                        (slope - r.tangent[i][j]).abs() < 2e-4 * 50e6,
                        "{name} {strain:?} {i}{j} {slope} {}",
                        r.tangent[i][j]
                    );
                    nonsymmetric = nonsymmetric.max((r.tangent[i][j] - r.tangent[j][i]).abs());
                }
            }
        }
        assert!(plastic > 300, "{name} {plastic}");
        let associated = ["associated", "Tresca", "cone", "von Mises"].contains(&name);
        assert_eq!(nonsymmetric < 1.0, associated, "{name} {nonsymmetric}");
    }
}

#[test]
fn mohr_coulomb_stays_in_its_pyramid_and_flows_along_its_potential() {
    for (c, phi, psi) in [(20e3, 30.0, 30.0), (20e3, 35.0, 5.0), (40e3, 0.0, 0.0)] {
        let law = MohrCoulomb::new(50e6, 0.3, strength(c, phi, psi)).unwrap();
        let (sin, cos) = math::sin_cos(phi * DEGREE);
        let swell = math::sin(psi * DEGREE);
        let mut kinds = [0; 4];
        for strain in strains() {
            let (r, history) = respond(&law, &strain, &[0.0; 7]);
            let [a, b, d] = principal(&r.stress);
            let f = (1.0 + sin) * a - (1.0 - sin) * d - 2.0 * c * cos;
            let tolerance = 1e-5 * (c + a.abs());
            assert!(f < tolerance, "{f}");
            if history[6] == 0.0 {
                continue;
            }
            assert!(f > -tolerance, "{f}");
            let apex = phi > 0.0 && a - d < 1e-3 * c;
            let kind = match (apex, a - b < 1e-3 * c, b - d < 1e-3 * c) {
                (true, ..) => 3,
                (_, true, _) => 1,
                (_, _, true) => 2,
                _ => 0,
            };
            kinds[kind] += 1;
            // Volume gained per shear: on faces and edges sin ψ, whatever the mix of faces.
            let p = &history[..6];
            let volume = p[0] + p[1] + p[2];
            let mut tensor = [p[0], p[1], p[2], p[3] / 2.0, p[4] / 2.0, p[5] / 2.0];
            if kind < 3 {
                let e = principal(&tensor);
                let stretched: f64 = e.iter().map(|v| v.max(0.0)).sum();
                let squeezed: f64 = e.iter().map(|v| (-v).max(0.0)).sum();
                assert!(
                    (volume - swell * (stretched + squeezed)).abs() < 1e-9,
                    "{kind}"
                );
            }
            // The plastic work is positive.
            tensor[3..].iter_mut().for_each(|v| *v *= 2.0);
            let work: f64 = tensor.iter().zip(r.stress).map(|(e, s)| e * s).sum();
            assert!(work > 0.0);
        }
        assert!(kinds[..3].iter().all(|&k| k > 10), "{kinds:?}");
        assert_eq!(kinds[3] > 10, phi > 0.0, "{kinds:?}");
    }
}

#[test]
fn an_associated_return_is_the_closest_point_of_the_surface() {
    // Checked against a direct search over the plane of principal stresses, in energy norm.
    let law = MohrCoulomb::new(1.0, 0.25, strength(0.01, 30.0, 30.0)).unwrap();
    let k = (1.0 + 0.5) / (1.0 - 0.5);
    let limit = 2.0 * 0.01 * math::cos(30.0 * DEGREE) / 0.5;
    for strain in [
        [0.03, 0.01, -0.05, 0.0, 0.0, 0.0],
        [0.02, 0.019, -0.06, 0.0, 0.0, 0.0],
        [0.05, -0.03, -0.031, 0.0, 0.0, 0.0],
        [0.03, 0.02, 0.01, 0.0, 0.0, 0.0],
    ] {
        let (r, _) = respond(&law, &strain, &[0.0; 7]);
        let elastic = Elastic::isotropic(1.0, 0.25).unwrap();
        let trial = respond(&elastic, &strain, &[]).0.stress;
        let distance = |s: [f64; 3]| {
            let d = [trial[0] - s[0], trial[1] - s[1], trial[2] - s[2]];
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
                - 0.5 * (d[0] * d[1] + d[1] * d[2] + d[2] * d[0])
        };
        // Face: σ3 = k σ1 − limit with σ1 ≥ σ2 ≥ σ3, refined around the best.
        let apex = limit / (k - 1.0);
        let (mut a, mut t, mut width) = (0.0, 0.5, 0.2);
        for _ in 0..60 {
            let mut best = (f64::INFINITY, a, t);
            for i in -10..=10 {
                for j in -10..=10 {
                    let x = (a + width * i as f64 / 10.0).min(apex);
                    let y = (t + width * 5.0 * j as f64 / 10.0).clamp(0.0, 1.0);
                    let low = k * x - limit;
                    let value = distance([x, low + y * (x - low), low]);
                    if value < best.0 {
                        best = (value, x, y);
                    }
                }
            }
            (a, t) = (best.1, best.2);
            width *= 0.7;
        }
        let low = k * a - limit;
        for (found, s) in r.stress.iter().zip([a, low + t * (a - low), low]) {
            assert!(
                (found - s).abs() < 1e-7,
                "{strain:?} {:?} {a} {t} {low}",
                r.stress
            );
        }
    }
}

#[test]
fn plastic_elements_answer_with_a_consistent_tangent() {
    let crooked = [[1.0, 0.0], [2.2, 0.1], [2.0, 1.1], [0.9, 0.8]];
    let mc = MohrCoulomb::new(50e6, 0.3, strength(20e3, 30.0, 10.0)).unwrap();
    let soil = SolidMaterial::new(Arc::new(mc), 0.0, 0.0).unwrap();
    let mut seed = 0.37;
    for cell in [Cell::Quad4, Cell::Quad8, Cell::Quad8Reduced, Cell::Tri6] {
        for domain in [
            Domain::PlaneStress { thickness: 0.7 },
            Domain::PlaneStrain { thickness: 1.0 },
            Domain::Axisymmetric,
        ] {
            let (nodes, cells) = grid(cell, [1, 1], |a, b| {
                let w = [(1.0 - a) * (1.0 - b), a * (1.0 - b), a * b, (1.0 - a) * b];
                std::array::from_fn(|k| (0..4).map(|i| w[i] * crooked[i][k]).sum())
            });
            let coords: Vec<_> = cells[0].nodes.iter().map(|&n| nodes[n]).collect();
            let element = SolidElement::new(cell, domain, &coords, &soil).unwrap();
            let u: Vec<f64> = (0..element.n_dofs())
                .map(|_| {
                    seed = (seed * 97.3 + 0.11) % 1.0;
                    4e-3 * (seed - 0.6)
                })
                .collect();
            let start = element.initial_state();
            let half: Vec<f64> = u.iter().map(|v| 0.5 * v).collect();
            let history = element
                .respond(&half, &start, &Fields::default())
                .unwrap()
                .trial_state;
            let force = |u: &[f64]| element.respond(u, &history, &Fields::default()).unwrap();
            let r = force(&u);
            assert!(r.points.iter().any(|p| p.plastic_strain > 0.0));
            if matches!(domain, Domain::PlaneStress { .. }) {
                assert!(r
                    .points
                    .iter()
                    .all(|p| p.stress[2] == 0.0 && p.strain[2] != 0.0));
            }
            let n = element.n_dofs();
            let size = r
                .tangent
                .values()
                .iter()
                .fold(0.0, |m: f64, k| m.max(k.abs()));
            for j in 0..n {
                let h = 1e-9;
                let side = |sign: f64| {
                    let mut v = u.clone();
                    v[j] += sign * h;
                    force(&v).internal_force
                };
                let (up, down) = (side(1.0), side(-1.0));
                for i in 0..n {
                    let slope = (up[i] - down[i]) / (2.0 * h);
                    let k = r.tangent.values()[i * n + j];
                    assert!(
                        (slope - k).abs() < 1e-5 * size,
                        "{cell:?} {domain:?} {slope} {k}"
                    );
                }
            }
        }
    }
}

/// Bearing capacity of a rough strip footing on weightless ground, divided by the cohesion.
fn footing(cell: Cell, m: usize, strength: Strength, settlement: f64) -> f64 {
    let (width, depth) = (6.0, 3.0);
    let ground = mesh(
        Domain::PlaneStrain { thickness: 1.0 },
        grid(cell, [6 * m, 4 * m], |a, b| {
            // A third of the elements under half the footing, 1 m wide.
            let t = 1.5 * a - 0.5;
            let x = if t <= 0.0 {
                3.0 * a
            } else {
                1.0 + (width - 1.0) * (0.45 * t + 0.55 * t * t)
            };
            let t = 1.0 - b;
            [x, depth * (1.0 - 0.6 * t - 0.4 * t * t)]
        }),
    );
    let mut supports = Vec::new();
    let mut under = Vec::new();
    for (n, x) in ground.nodes().iter().enumerate() {
        let loaded = near(x[1], depth) && x[0] < 1.0 + 1e-9;
        if loaded {
            supports.push(hold(n, 1, -settlement));
            under.push(n);
        } else if x[1] == 0.0 {
            supports.push(hold(n, 1, 0.0));
        }
        if loaded || x[1] == 0.0 || x[0] == 0.0 || near(x[0], width) {
            supports.push(hold(n, 0, 0.0));
        }
    }
    let law = MohrCoulomb::new(1e3, 0.3, strength).unwrap();
    let soil = SolidMaterial::new(Arc::new(law), 0.0, 0.0).unwrap();
    let problem = SolidProblem::new(ground, &[soil], &supports).unwrap();
    let settings = NewtonSettings {
        steps: 3,
        ..Default::default()
    };
    let done = problem
        .advance(&problem.initial_state(), &SolidLoads::default(), &settings)
        .unwrap();
    assert!(done.is_complete(), "{}", done.reached);
    let load: f64 = under
        .iter()
        .map(|&n| -done.state.reactions[2 * n + 1])
        .sum();
    load / strength.cohesion
}

#[test]
fn footings_collapse_at_the_exact_load() {
    // Prandtl: 2 + π. With friction, Reissner: (Nq − 1) / tan φ. The corner of the footing
    // makes the error proportional to the size of the elements: two meshes give the limit.
    let nq = math::exp(PI * math::tan(20.0 * DEGREE)) * math::powi(math::tan(55.0 * DEGREE), 2);
    let reissner = (nq - 1.0) / math::tan(20.0 * DEGREE);
    for (cell, soil, exact, settlement) in [
        (Cell::Quad4, strength(1.0, 0.0, 0.0), 2.0 + PI, 0.03),
        (Cell::Quad8Reduced, strength(1.0, 0.0, 0.0), 2.0 + PI, 0.03),
        (Cell::Quad4, strength(1.0, 20.0, 20.0), reissner, 0.15),
    ] {
        let coarse = footing(cell, 1, soil, settlement);
        let fine = footing(cell, 2, soil, settlement);
        assert!(coarse > fine && fine > exact, "{cell:?} {coarse} {fine}");
        let limit = 2.0 * fine - coarse;
        assert!((limit / exact - 1.0).abs() < 0.03, "{cell:?} {limit}");
    }
}

/// Slope 2:1, 10 m high, on a firm base: example 1 of Griffiths and Lane (1999).
fn slope(cell: Cell, n: [usize; 2], dilatancy: f64) -> SolidProblem {
    let body = mesh(
        Domain::PlaneStrain { thickness: 1.0 },
        // It ends a centimeter above the toe, where the slope would leave no element.
        grid(cell, n, |a, b| [(32.0 - 19.98 * b) * a, 9.99 * b]),
    );
    let mut supports = Vec::new();
    for (n, x) in body.nodes().iter().enumerate() {
        if x[1] == 0.0 {
            supports.push(hold(n, 1, 0.0));
        }
        if x[1] == 0.0 || x[0] == 0.0 {
            supports.push(hold(n, 0, 0.0));
        }
    }
    let law = MohrCoulomb::new(1e8, 0.3, strength(10e3, 20.0, dilatancy)).unwrap();
    let soil = SolidMaterial::new(Arc::new(law), 2000.0, 0.0).unwrap();
    SolidProblem::new(body, &[soil], &supports).unwrap()
}

#[test]
fn strength_reduction_finds_the_factor_of_a_slope() {
    // Bishop and Morgenstern give 1.380; Griffiths and Lane, 1.4 with finite elements.
    let weight = SolidLoads {
        acceleration: [0.0, -10.0, 0.0],
        ..Default::default()
    };
    let settings = ReductionSettings {
        first: 1.2,
        precision: 0.02,
        ..Default::default()
    };
    let factor = |dilatancy: f64| {
        let problem = slope(Cell::Quad4, [8, 5], dilatancy);
        let found = problem.strength_reduction(&weight, &settings).unwrap();
        assert!(found.collapse.unwrap() - found.factor <= 0.02 * found.factor);
        found.factor
    };
    let associated = factor(20.0);
    // So coarse a mesh is 5 % too strong; the factor falls as it is refined.
    assert!((1.38..1.46).contains(&associated), "{associated}");
    // Without dilatancy it is lower: Davis takes cos φ / F at most from the strength.
    let without = factor(0.0);
    assert!(
        without < associated && without > 0.95 * associated,
        "{without}"
    );
}

#[test]
fn impossible_strengths_and_searches_are_refused() {
    let mc = |s: Strength| MohrCoulomb::new(1e7, 0.3, s).map(|_| ());
    let code = |r: engine_core::EResult<()>| r.unwrap_err().code;
    assert_eq!(code(mc(strength(1e3, 20.0, 25.0))), "ENG-E-0010");
    assert_eq!(code(mc(strength(0.0, 0.0, 0.0))), "ENG-E-0010");
    assert_eq!(code(mc(strength(-1.0, 20.0, 0.0))), "ENG-E-0010");
    // 20 radians, taken for degrees.
    assert_eq!(code(mc(strength(1e3, 20.0 / DEGREE, 0.0))), "ENG-E-0010");
    assert_eq!(code(mc(strength(f64::NAN, 20.0, 0.0))), "ENG-E-0008");
    let steep = Cone {
        friction: 0.1,
        dilatancy: 0.2,
        cohesion: 1e3,
    };
    assert!(DruckerPrager::new(1e7, 0.3, steep).is_err());

    let problem = slope(Cell::Quad4, [4, 3], 0.0);
    let search = |weight: f64, first: f64| {
        let loads = SolidLoads {
            acceleration: [0.0, weight, 0.0],
            ..Default::default()
        };
        let settings = ReductionSettings {
            first,
            range: [0.9, 1.0],
            ..Default::default()
        };
        problem.strength_reduction(&loads, &settings)
    };
    assert_eq!(search(-10.0, 2.0).unwrap_err().code, "ENG-E-0010");
    // Without cohesion to speak of, a slope of 1:2 only stands up to tan 20° / 0.5 = 0.73.
    assert_eq!(search(-1000.0, 1.0).unwrap_err().code, "ENG-E-0010");
    // It holds up to the end of the range: no collapse found.
    let light = search(-1.0, 1.0).unwrap();
    assert_eq!((light.factor, light.collapse), (1.0, None));
    let rigid = SolidProblem::new(
        problem.mesh().clone(),
        &[elastic(1e8, 0.3)],
        &[hold(0, 0, 0.0), hold(0, 1, 0.0), hold(1, 1, 0.0)],
    )
    .unwrap();
    assert!(rigid
        .strength_reduction(&SolidLoads::default(), &ReductionSettings::default())
        .is_err());
}
