//! Patch test, rigid motions, equilibrium, and rejections of the shell.
use engine_contracts::{Element, ElementCtx, ElementParams, MassKind, MemberLoad, SurfaceElement};
use engine_core::Dim;
use engine_elements_shell::Shell;

const E: f64 = 1e6;
const NU: f64 = 0.25;
const T: f64 = 0.01;
const WARPED: [[f64; 3]; 4] = [
    [0.0, 0.0, 0.1],
    [2.1, 0.2, -0.1],
    [1.8, 1.6, 0.12],
    [-0.2, 1.3, -0.08],
];

fn shell(axis: Option<[f64; 3]>) -> Shell {
    Shell::new(E, NU, T, 2400.0, axis).unwrap()
}
fn with<R>(coords: &[[f64; 3]], f: impl FnOnce(&ElementCtx<'_>) -> R) -> R {
    let params = ElementParams::default();
    f(&ElementCtx {
        dim: Dim::D3,
        coords,
        params: &params,
    })
}
fn largest(values: &[f64]) -> f64 {
    values.iter().fold(0.0, |m, v| m.max(v.abs()))
}
fn force(s: &Shell, coords: &[[f64; 3]], u: &[f64]) -> Vec<f64> {
    with(coords, |c| s.respond(c, u, &[]).unwrap().internal_force)
}

#[test]
fn a_distorted_patch_reproduces_constant_strain_and_curvature_in_any_plane() {
    let nodes = [
        [0.0, 0.0],
        [0.24, 0.0],
        [0.24, 0.12],
        [0.0, 0.12],
        [0.04, 0.02],
        [0.18, 0.03],
        [0.16, 0.08],
        [0.08, 0.08],
    ];
    let elements = [
        [0, 1, 5, 4],
        [1, 2, 6, 5],
        [2, 3, 7, 6],
        [3, 0, 4, 7],
        [4, 5, 6, 7],
    ];
    // Orthonormal axes of an oblique plane, x = (2,1,2)/3 and y = (1,2,-2)/3.
    let (x, y) = ([2.0, 1.0, 2.0], [1.0, 2.0, -2.0]);
    let z = [-2.0, 2.0, 1.0];
    let turn = |v: [f64; 3]| -> [f64; 3] {
        std::array::from_fn(|i| (v[0] * x[i] + v[1] * y[i] + v[2] * z[i]) / 3.0)
    };
    let coords = nodes.map(|[a, b]| turn([a, b, 0.0]));
    let s = shell(Some(turn([1.0, 0.0, 0.0])));
    let a = 1e-3;
    let plane = E * T / (1.0 - NU * NU);
    let shear = E * T / (2.0 * (1.0 + NU));
    let bending = T * T / 12.0;
    // Strains (a, 2a, 3a) and curvatures from w = a(x²+xy+2y²)/2 with θx = w,y, θy = −w,x.
    let cases = [
        (
            [
                a * plane * (1.0 + 2.0 * NU),
                a * plane * (2.0 + NU),
                3.0 * a * shear,
                0.0,
                0.0,
                0.0,
            ],
            false,
        ),
        (
            [
                0.0,
                0.0,
                0.0,
                -a * plane * bending * (1.0 + 2.0 * NU),
                -a * plane * bending * (2.0 + NU),
                -a * shear * bending,
            ],
            true,
        ),
    ];
    for (expected, bends) in cases {
        let u: Vec<f64> = nodes
            .iter()
            .flat_map(|&[p, q]| {
                let (move_, spin) = if bends {
                    (
                        [0.0, 0.0, a * (p * p + p * q + 2.0 * q * q) / 2.0],
                        [a * (p / 2.0 + 2.0 * q), -a * (p + q / 2.0), 0.0],
                    )
                } else {
                    // u = ax + ay, v = 2ax + 2ay: rotation (2a − a)/2.
                    ([a * (p + q), 2.0 * a * (p + q), 0.0], [0.0, 0.0, a / 2.0])
                };
                [turn(move_), turn(spin)].concat()
            })
            .collect();
        let mut residual = vec![0.0; 48];
        let mut scale: f64 = 0.0;
        for element in elements {
            let local: Vec<f64> = element
                .iter()
                .flat_map(|&n: &usize| u[6 * n..6 * n + 6].to_vec())
                .collect();
            let c = element.map(|n| coords[n]);
            let f = force(&s, &c, &local);
            scale = scale.max(largest(&f));
            for (i, n) in element.into_iter().enumerate() {
                for k in 0..6 {
                    residual[6 * n + k] += f[6 * i + k];
                }
            }
            let points = with(&c, |c| s.recover_surface(c, &local).unwrap());
            assert_eq!(points.len(), 5);
            for point in points {
                for (value, expected) in point.resultants.iter().zip(expected) {
                    assert!(
                        (value - expected).abs() < 1e-9 * largest(&cases[bends as usize].0),
                        "{value} != {expected}"
                    );
                }
                assert!(largest(&point.resultants[6..]) < 1e-9 * scale / 0.04);
            }
        }
        // The four interior nodes are free: no force is left on them.
        assert!(largest(&residual[24..]) < 1e-10 * scale, "{residual:?}");
    }
}

#[test]
fn geometric_stiffness_is_the_work_of_the_membrane_forces_on_the_gradients() {
    // A trapezoid of area 1.5·1 in the oblique plane of the patch test.
    let turn = |v: [f64; 3]| -> [f64; 3] {
        let axes = [[2.0, 1.0, 2.0], [1.0, 2.0, -2.0], [-2.0, 2.0, 1.0]];
        std::array::from_fn(|i| (0..3).map(|k| v[k] * axes[k][i]).sum::<f64>() / 3.0)
    };
    let nodes = [[0.0, 0.0], [2.0, 0.0], [1.5, 1.0], [0.5, 1.0]];
    let area = 1.5;
    let coords = nodes.map(|[x, y]| turn([x, y, 0.0]));
    let s = shell(Some(turn([1.0, 0.0, 0.0])));
    // Linear displacement: row c is the gradient of the component c, plus a translation.
    let linear = |g: [[f64; 2]; 3]| -> Vec<f64> {
        let spin = [g[2][1], -g[2][0], (g[1][0] - g[0][1]) / 2.0];
        nodes
            .iter()
            .flat_map(|[x, y]| {
                let u = g.map(|row| 0.7 + row[0] * x + row[1] * y);
                [turn(u), turn(spin)].concat()
            })
            .collect()
    };
    let (ex, ey, shear) = (-3e-3, 1e-3, 2e-3);
    let reference = linear([[ex, shear], [0.0, ey], [0.0, 0.0]]);
    let plane = E * T / (1.0 - NU * NU);
    let nx = plane * (ex + NU * ey);
    let ny = plane * (ey + NU * ex);
    let nxy = E * T / (2.0 * (1.0 + NU)) * shear;
    let kg = with(&coords, |c| s.geometric_stiffness(c, &reference, &[]))
        .unwrap()
        .unwrap();
    for gradient in [
        [[0.0, 0.0], [0.0, 0.0], [1.0, 2.0]],
        [[0.0, 3.0], [-3.0, 0.0], [0.0, 0.0]],
        [[1.0, -2.0], [0.5, 4.0], [0.3, -1.0]],
    ] {
        let u = linear(gradient);
        let work: f64 = kg
            .values()
            .chunks_exact(24)
            .zip(&u)
            .map(|(row, v)| v * row.iter().zip(&u).map(|(k, u)| k * u).sum::<f64>())
            .sum();
        let expected: f64 = gradient
            .iter()
            .map(|[a, b]| area * (nx * a * a + 2.0 * nxy * a * b + ny * b * b))
            .sum();
        assert!(
            (work - expected).abs() < 1e-10 * expected.abs(),
            "{work} != {expected}"
        );
    }
}

#[test]
fn a_warped_shell_has_six_rigid_motions_and_only_those() {
    let s = shell(None);
    let k = with(&WARPED, |c| s.respond(c, &[0.0; 24], &[]).unwrap().tangent);
    let row = |i: usize| &k.values()[24 * i..24 * i + 24];
    let scale = largest(k.values());
    for axis in 0..6 {
        let u: Vec<f64> = WARPED
            .iter()
            .flat_map(|p| {
                let mut v = [0.0; 6];
                v[axis] = 1.0;
                if axis >= 3 {
                    let (j, k) = ((axis + 1) % 3, (axis + 2) % 3);
                    // θ×p of a unit rotation about `axis`.
                    v[j] = -p[k];
                    v[k] = p[j];
                    if axis == 3 {
                        (v[0], v[1], v[2]) = (0.0, -p[2], p[1]);
                    } else if axis == 4 {
                        (v[0], v[1], v[2]) = (p[2], 0.0, -p[0]);
                    } else {
                        (v[0], v[1], v[2]) = (-p[1], p[0], 0.0);
                    }
                }
                v
            })
            .collect();
        assert!(largest(&force(&s, &WARPED, &u)) < 1e-12 * scale);
    }
    // Rank by symmetric elimination with diagonal pivoting: 24 − 6.
    let mut a: Vec<Vec<f64>> = (0..24).map(|i| row(i).to_vec()).collect();
    let mut left: Vec<usize> = (0..24).collect();
    let mut rank = 0;
    while let Some(&p) = left.iter().max_by(|&&i, &&j| a[i][i].total_cmp(&a[j][j])) {
        if a[p][p] < 1e-11 * scale {
            break;
        }
        rank += 1;
        left.retain(|&i| i != p);
        for &i in &left {
            let factor = a[i][p] / a[p][p];
            for &j in &left {
                a[i][j] -= factor * a[p][j];
            }
        }
    }
    assert_eq!(rank, 18);
    for i in 0..24 {
        for j in 0..24 {
            assert_eq!(k.get(i, j), k.get(j, i));
        }
    }
}

#[test]
fn surface_load_and_mass_keep_their_resultants() {
    // Flat trapezoid of area 3 in the plane x = 1.
    let coords = [
        [1.0, 0.0, 0.0],
        [1.0, 2.0, 0.0],
        [1.0, 1.5, 2.0],
        [1.0, 0.5, 2.0],
    ];
    let s = shell(None);
    let load = MemberLoad::Surface {
        force_per_area: [5.0, -7.0, 11.0],
    };
    let f = with(&coords, |c| s.load_vector(c, &load).unwrap());
    for (axis, p) in [5.0, -7.0, 11.0].into_iter().enumerate() {
        let sum: f64 = (0..4).map(|i| f[6 * i + axis]).sum();
        assert!((sum - 3.0 * p).abs() < 1e-12);
    }
    // Centroid of the trapezoid: z = h(a+2b)/(3(a+b)) with a = 2, b = 1.
    let moment: f64 = (0..4).map(|i| coords[i][2] * f[6 * i]).sum();
    assert!((moment - 15.0 * 8.0 / 9.0).abs() < 1e-12);
    for kind in [MassKind::Lumped, MassKind::Consistent] {
        let m = with(&coords, |c| s.mass(c, kind).unwrap().unwrap());
        for axis in 0..3 {
            let sum: f64 = (0..4)
                .flat_map(|i| (0..4).map(move |j| (i, j)))
                .map(|(i, j)| m.get(6 * i + axis, 6 * j + axis).unwrap())
                .sum();
            assert!((sum - 2400.0 * T * 3.0).abs() < 1e-10, "{kind:?} {sum}");
        }
    }
}

#[test]
fn bad_shapes_axes_and_properties_are_rejected() {
    let code = |coords: &[[f64; 3]], s: Shell| {
        with(coords, |c| s.respond(c, &[0.0; 24], &[]).unwrap_err().code)
    };
    let [a, b, c, d] = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
    ];
    // Crossed order, a reentrant corner, a collapsed side, and three nodes.
    assert_eq!(code(&[a, c, b, d], shell(None)), "ENG-E-0005");
    assert_eq!(code(&[a, b, [0.2, 0.2, 0.0], d], shell(None)), "ENG-E-0010");
    assert_eq!(code(&[a, b, b, d], shell(None)), "ENG-E-0010");
    assert_eq!(code(&[a, b, c], shell(None)), "ENG-E-0010");
    assert_eq!(
        code(&[a, b, c, d], shell(Some([0.0, 0.0, 1.0]))),
        "ENG-E-0010"
    );
    for (e, nu, t, rho) in [
        (0.0, 0.2, 0.1, 0.0),
        (1.0, 0.5, 0.1, 0.0),
        (1.0, 0.2, 0.0, 0.0),
        (1.0, 0.2, 0.1, -1.0),
    ] {
        assert_eq!(
            Shell::new(e, nu, t, rho, None).unwrap_err().code,
            "ENG-E-0010"
        );
    }
}

#[test]
fn pressure_keeps_its_force_and_center_where_the_surface_cuts_the_shell() {
    // Vertical rectangle, trapezoid, and a turned square: 2D shape in (y, z) at x = 1.
    let shapes: [([[f64; 2]; 4], f64); 3] = [
        ([[0.0, 0.0], [2.0, 0.0], [2.0, 3.0], [0.0, 3.0]], 1e-13),
        ([[0.0, 0.0], [3.0, 0.0], [2.0, 2.0], [1.0, 2.0]], 1e-3),
        ([[0.0, -1.5], [1.5, 0.0], [0.0, 1.5], [-1.5, 0.0]], 1e-13),
    ];
    let (at_level, gradient) = (700.0, 9000.0);
    for (shape, tolerance) in shapes {
        for turn in 0..4 {
            let coords: [[f64; 3]; 4] = std::array::from_fn(|i| {
                let [y, z] = shape[(i + turn) % 4];
                [1.0, y, z]
            });
            for level in [-2.0, 0.3, 1.0, 1.9, 5.0] {
                // Horizontal strips, by hand, of the part below the level.
                let (mut force, mut height, steps) = (0.0, 0.0, 20_000);
                let [low, high] = [
                    shape.iter().map(|p| p[1]).fold(f64::MAX, f64::min),
                    shape
                        .iter()
                        .map(|p| p[1])
                        .fold(f64::MIN, f64::max)
                        .min(level),
                ];
                let step = (high - low).max(0.0) / f64::from(steps);
                for k in 0..if step > 0.0 { steps } else { 0 } {
                    let z = low + step * (f64::from(k) + 0.5);
                    let cuts: Vec<f64> = (0..4)
                        .filter_map(|i| {
                            let ([a, b], [c, d]) = (shape[i], shape[(i + 1) % 4]);
                            ((b < z) != (d < z)).then(|| a + (c - a) * (z - b) / (d - b))
                        })
                        .collect();
                    let width = (cuts[0] - cuts[1]).abs();
                    let p = (at_level + gradient * (level - z)) * width * step;
                    force += p;
                    height += p * z;
                }
                let load = MemberLoad::Pressure {
                    level,
                    at_level,
                    gradient,
                };
                let f = with(&coords, |c| shell(None).load_vector(c, &load).unwrap());
                let sum: f64 = (0..4).map(|i| f[6 * i]).sum();
                let moment: f64 = (0..4).map(|i| coords[i][2] * f[6 * i]).sum();
                // Local z is +x. The strips have their own error.
                let near = |a: f64, b: f64| (a - b).abs() <= (tolerance + 1e-6) * force.max(1e-9);
                assert!(
                    near(sum, force) && near(moment, height),
                    "{level}: {sum} {force}, {moment} {height}"
                );
                assert!((0..4).all(|i| f[6 * i + 1] == 0.0 && f[6 * i + 2] == 0.0));
            }
        }
    }
    let load = MemberLoad::Pressure {
        level: 1.0,
        at_level: 2.0,
        gradient: 3.0,
    };
    assert_eq!(
        load.scaled(-2.0).unwrap(),
        MemberLoad::Pressure {
            level: 1.0,
            at_level: -4.0,
            gradient: -6.0
        }
    );
}
