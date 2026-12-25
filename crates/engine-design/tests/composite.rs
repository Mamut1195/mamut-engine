//! Sections of several materials: stages, tendons, profiles, and concrete cast later. The
//! expected values come from statics by hand, or from sums over small fibers written here.
//! See `provenance/ENG-SEC-012.md` and `provenance/ENG-SEC-014.md`.
use engine_core::math;
use engine_design::composite::*;
use engine_design::section::*;

#[track_caller]
fn near(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs().max(1e-12),
        "{actual} is not {expected}"
    );
}

/// Rectangle between two values of y and two of z.
fn block([y0, y1]: [f64; 2], [z0, z1]: [f64; 2]) -> Shape {
    Shape::polygon(vec![[y0, z0], [y1, z0], [y1, z1], [y0, z1]]).unwrap()
}

fn limits(crushing: f64, uniform: Option<f64>, steel: Option<f64>) -> StrainLimits {
    StrainLimits {
        crushing,
        uniform,
        steel,
    }
}

fn added(piece: usize) -> Added {
    Added {
        piece,
        stress: 0.0,
        pretensioned: false,
    }
}

fn aged(piece: usize, creep: f64, ageing: f64, shrinkage: f64) -> Interval {
    Interval {
        piece,
        creep,
        ageing,
        shrinkage,
        relaxation: 0.0,
    }
}

#[test]
fn a_beam_carries_the_wet_slab_alone_and_the_rest_with_it() {
    // Steel plate of 20 x 600 mm, z up from its middle, and a slab of 1.8 x 0.14 m on it.
    let (beam, slab) = (
        block([-0.01, 0.01], [-0.3, 0.3]),
        block([-0.9, 0.9], [0.3, 0.44]),
    );
    let (es, ec) = (210e9, 30e9);
    let pieces = vec![
        Piece::new(&beam, es).unwrap(),
        Piece::new(&slab, ec).unwrap(),
    ];
    let construction = Construction::new(pieces).unwrap();
    let (first, second) = (90e3, 210e3);
    let stages = [
        Stage {
            add: vec![added(0)],
            // Compression above: My = ∫σz dA is negative.
            force: [0.0, -first, 0.0],
            ..Stage::default()
        },
        Stage {
            add: vec![added(1)],
            force: [0.0, -second, 0.0],
            ..Stage::default()
        },
    ];
    let states = construction.run(&stages).unwrap();
    let (a, inertia) = (0.012, 0.02 * 0.216 / 12.0);
    let (b, own) = (0.252, 1.8 * 0.14 * 0.14 * 0.14 / 12.0);
    let n = es / ec;
    let axis = b / n * 0.37 / (a + b / n);
    let both = inertia + a * axis * axis + (own + b * (0.37 - axis) * (0.37 - axis)) / n;
    let bottom = first * 0.3 / inertia + second * (0.3 + axis) / both;
    let steel = states[1].pieces[0].unwrap();
    near(steel.stress[1], bottom, 1e-12);
    assert!(states[0].pieces[1].is_none());
    let top = -second * (0.44 - axis) / both / n;
    near(states[1].pieces[1].unwrap().stress[0], top, 1e-12);
    // The service state of the section, with what each part had, finds the same stresses.
    let slab_first = |force: [f64; 3]| {
        let [base, own] = [1, 0].map(|i| states[1].pieces[i].unwrap().elastic.unwrap());
        let initial = [0, 1, 2].map(|i| own[i] - base[i]);
        let bar = Bar {
            area: 1e-9,
            y: 0.1,
            z: 0.4,
        };
        let section = Section::new(slab.clone(), Concrete::linear(ec).unwrap())
            .with_profile(beam.clone(), &Steel::linear(es).unwrap(), initial)
            .unwrap()
            .with_bars(vec![bar], Steel::linear(es).unwrap())
            .unwrap();
        section.service_state(force).unwrap()
    };
    let state = slab_first([0.0, -first - second, 0.0]);
    near(state.profiles[0][1], bottom, 1e-7);
    near(state.concrete_stress[0], -top, 1e-7);
}

#[test]
fn concrete_that_creeps_and_shrinks_loads_its_steel() {
    // Bars at the center: only axial. Age-adjusted modulus by hand.
    let shape = Shape::rectangle(0.3, 0.5).unwrap();
    let bars = [-0.1, 0.1].map(|y| Bar {
        area: 9e-4,
        y,
        z: 0.0,
    });
    let steel = Piece::bars(&bars, 200e9).unwrap();
    let concrete = Piece::new(&shape, 32e9).unwrap().without(&steel);
    let construction = Construction::new(vec![concrete, steel]).unwrap();
    let (force, phi, chi, sh) = (-1.4e6, 2.1, 0.8, -4e-4);
    let states = construction
        .run(&[
            Stage {
                add: vec![added(0), added(1)],
                force: [force, 0.0, 0.0],
                ..Stage::default()
            },
            Stage {
                interval: vec![aged(0, phi, chi, sh)],
                ..Stage::default()
            },
        ])
        .unwrap();
    let (ac, a_s) = (0.15 - 18e-4, 18e-4);
    let first = force / (ac * 32e9 + a_s * 200e9);
    let late = 32e9 / (1.0 + chi * phi);
    let change = ac * late * (phi * first + sh) / (ac * late + a_s * 200e9);
    near(states[1].strains[0], first + change, 1e-12);
    let [c, s] = [0, 1].map(|i| states[1].pieces[i].unwrap().stress[0]);
    near(s, 200e9 * (first + change), 1e-12);
    near(c * ac + s * a_s, force, 1e-12);
}

#[test]
fn a_tendon_loses_stress_only_to_what_follows_it() {
    let shape = Shape::rectangle(0.4, 0.8).unwrap();
    let bar = [Bar {
        area: 1.2e-3,
        y: 0.0,
        z: -0.12,
    }];
    let run = |pretensioned: bool, bonded: bool| {
        let tendon = if bonded {
            Piece::bars(&bar, 195e9).unwrap()
        } else {
            Piece::unbonded(&bar).unwrap()
        };
        let concrete = Piece::new(&shape, 34e9).unwrap().without(&tendon);
        let construction = Construction::new(vec![concrete, tendon]).unwrap();
        let states = construction
            .run(&[
                Stage {
                    add: vec![
                        added(0),
                        Added {
                            piece: 1,
                            stress: 1.3e9,
                            pretensioned,
                        },
                    ],
                    ..Stage::default()
                },
                Stage {
                    interval: vec![Interval {
                        relaxation: 60e6,
                        ..aged(1, 0.0, 0.0, 0.0)
                    }],
                    force: [0.0, 50e3, 0.0],
                    ..Stage::default()
                },
            ])
            .unwrap();
        [0, 1].map(|i| states[i].pieces[1].unwrap().stress[0])
    };
    // Net section by hand: strain at the tendon for a unit force there, and for the moment.
    let (a, inertia) = (0.32 - 1.2e-3, 0.8 * 0.064 / 12.0);
    let c = -0.12 * -1.2e-3 / a;
    let net = inertia - 1.2e-3 * 0.12 * 0.12 - a * c * c;
    let arm = -0.12 - c;
    let flexible = (1.0 / a + arm * arm / net) / 34e9;
    let (ea, p) = (195e9 * 1.2e-3, 1.3e9 * 1.2e-3);
    let first = p / (1.0 + ea * flexible) / 1.2e-3;
    near(run(true, true)[0], first, 1e-12);
    near(run(false, true)[0], 1.3e9, 1e-15);
    // Then it relaxes and the moment, that stretches the side of +z, shortens it.
    let gained = 195e9 * (50e3 * arm / net / 34e9) / (1.0 + ea * flexible);
    let left = 60e6 / (1.0 + ea * flexible);
    near(run(false, true)[1], 1.3e9 - left + gained, 1e-12);
    near(run(false, false)[1], 1.3e9 - 60e6, 1e-15);
}

#[test]
fn mistakes_in_the_stages_are_told() {
    let shape = Shape::rectangle(0.4, 0.8).unwrap();
    let construction = Construction::new(vec![Piece::new(&shape, 34e9).unwrap()]).unwrap();
    let stage = |interval: Vec<Interval>, add: Vec<Added>| Stage {
        interval,
        add,
        force: [-1.0, 0.0, 0.0],
    };
    for (stages, text) in [
        (vec![stage(vec![], vec![])], "no bending stiffness"),
        (
            vec![stage(vec![aged(0, 1.0, 0.8, 0.0)], vec![added(0)])],
            "ages before it appears",
        ),
        (
            vec![stage(vec![], vec![added(0)]), stage(vec![], vec![added(0)])],
            "appears twice",
        ),
        (vec![stage(vec![], vec![added(1)])], "does not exist"),
    ] {
        let error = construction.run(&stages).unwrap_err();
        assert!(error.message.contains(text), "{}", error.message);
    }
}

/// T with bars, in one piece or with its flange as an addition, off center and lopsided.
fn tee(apart: bool) -> Section {
    let concrete = || Concrete::parabola(28e6, 0.002, 1.7).unwrap();
    let steel = Steel::elastic_plastic(200e9, 460e6).unwrap();
    let bars = vec![
        Bar {
            area: 8e-4,
            y: -0.3,
            z: -0.1,
        },
        Bar {
            area: 5e-4,
            y: -0.3,
            z: 0.08,
        },
        Bar {
            area: 3e-4,
            y: 0.24,
            z: 0.4,
        },
        Bar {
            area: 3e-4,
            y: 0.24,
            z: -0.2,
        },
    ];
    let web = block([-0.35, 0.2], [-0.15, 0.12]);
    let section = if apart {
        Section::new(web, concrete())
            .with_addition(block([0.2, 0.3], [-0.25, 0.5]), concrete(), [0.0; 3])
            .unwrap()
    } else {
        let outline = vec![
            [-0.35, -0.15],
            [0.2, -0.15],
            [0.2, -0.25],
            [0.3, -0.25],
            [0.3, 0.5],
            [0.2, 0.5],
            [0.2, 0.12],
            [-0.35, 0.12],
        ];
        Section::new(Shape::polygon(outline).unwrap(), concrete())
    };
    section.with_bars(bars, steel).unwrap()
}

#[test]
fn an_addition_without_strain_of_its_own_is_the_same_section() {
    let demands = [
        [-1.2e6, 90e3, 150e3],
        [-0.3e6, -70e3, -160e3],
        [-2.5e6, 20e3, -90e3],
        [0.2e6, 30e3, 60e3],
        [0.0, -50e3, 120e3],
    ];
    for steel in [None, Some(0.01)] {
        let at = |apart| {
            SectionStrength::new(tee(apart), limits(0.0035, None, steel), Reduction::none())
                .unwrap()
        };
        let (whole, parts) = (at(false), at(true));
        near(parts.pure_compression(), whole.pure_compression(), 1e-9);
        near(parts.pure_tension(), whole.pure_tension(), 1e-9);
        for demand in demands {
            let [a, b] = [&whole, &parts].map(|s| s.utilization(demand).unwrap());
            near(b, a, 1e-6);
        }
    }
    // Its cracked state too.
    for demand in demands {
        let [a, b] = [false, true].map(|apart| tee(apart).service_state(demand.map(|v| v / 3.0)));
        let (a, b) = (a.unwrap(), b.unwrap());
        for i in 0..3 {
            assert!((a.strains[i] - b.strains[i]).abs() < 1e-10);
        }
    }
}

#[test]
fn a_prestressed_beam_resists_what_strain_compatibility_gives() {
    // Rectangle of 0.35 x 0.75 m, compression at +z, tendon and bars below.
    let (b, h, d) = (0.35, 0.75, 0.65);
    let (ap, ep, fp) = (9e-4, 195e9, 1.6e9);
    let (a_s, es, fy) = (6e-4, 200e9, 500e6);
    let shape = block([-b / 2.0, b / 2.0], [-h / 2.0, h / 2.0]);
    let tendon = Steel::elastic_plastic(ep, fp).unwrap();
    for stress in [1.1e9, 0.3e9] {
        let initial = tendon.strain_at(stress).unwrap();
        let section = Section::new(shape.clone(), Concrete::block(30e6, 0.8).unwrap())
            .with_tendons(
                vec![Bar {
                    area: ap,
                    y: 0.0,
                    z: h / 2.0 - d,
                }],
                tendon.clone(),
                [initial, 0.0, 0.0],
            )
            .unwrap()
            .with_bars(
                vec![Bar {
                    area: a_s,
                    y: 0.0,
                    z: h / 2.0 - 0.7,
                }],
                Steel::elastic_plastic(es, fy).unwrap(),
            )
            .unwrap();
        let strength =
            SectionStrength::new(section, limits(0.0035, None, None), Reduction::none()).unwrap();
        let found = strength.moment_strength(0.0, [-1.0, 0.0]).unwrap().unwrap();
        // Depth of the neutral axis by bisection.
        let forces = |x: f64| {
            let at = |depth: f64| 0.0035 * (depth - x) / x;
            let tp = ap * (ep * (at(d) + initial)).min(fp);
            [30e6 * b * 0.8 * x, tp, a_s * (es * at(0.7)).min(fy)]
        };
        let (mut low, mut high) = (1e-3, h);
        for _ in 0..200 {
            let x = (low + high) / 2.0;
            let [c, tp, ts] = forces(x);
            if c > tp + ts {
                high = x;
            } else {
                low = x;
            }
        }
        let [_, tp, ts] = forces(low);
        let moment = tp * (d - 0.4 * low) + ts * (0.7 - 0.4 * low);
        near(-found.force[1], moment, 1e-5);
    }
    // Without bond the force is the one given.
    let section = Section::new(shape, Concrete::block(30e6, 0.8).unwrap())
        .with_unbonded(
            vec![Bar {
                area: ap,
                y: 0.0,
                z: h / 2.0 - d,
            }],
            1.2e9,
        )
        .unwrap();
    let strength =
        SectionStrength::new(section, limits(0.0035, None, None), Reduction::none()).unwrap();
    let found = strength.moment_strength(0.0, [-1.0, 0.0]).unwrap().unwrap();
    let depth = ap * 1.2e9 / (30e6 * b);
    near(-found.force[1], ap * 1.2e9 * (d - depth / 2.0), 1e-3);
}

#[test]
fn a_composite_beam_yields_as_by_hand_with_any_connection() {
    // Slab of 2 x 0.12 m on a beam of two unequal flanges and a web, compression at +y.
    let (f, fy) = (20e6, 355e6);
    let slab = block([0.0, 0.12], [-1.0, 1.0]);
    let beam = Shape::polygon(vec![
        [0.0, -0.07],
        [0.0, 0.07],
        [-0.01, 0.07],
        [-0.01, 0.004],
        [-0.386, 0.004],
        [-0.386, 0.1],
        [-0.4, 0.1],
        [-0.4, -0.1],
        [-0.386, -0.1],
        [-0.386, -0.004],
        [-0.01, -0.004],
        [-0.01, -0.07],
    ])
    .unwrap();
    let parts = [
        (0.14 * 0.01, -0.005),
        (0.008 * 0.376, -0.198),
        (0.2 * 0.014, -0.393),
    ];
    let area: f64 = parts.iter().map(|p| p.0).sum();
    let steel = area * fy;
    let first: f64 = parts.iter().map(|p| p.0 * p.1 * fy).sum();
    let strength = |connection: Option<f64>, toward: f64| {
        let mut section = Section::new(slab.clone(), Concrete::block(f, 1.0).unwrap())
            .with_profile(
                beam.clone(),
                &Steel::elastic_plastic(210e9, fy).unwrap(),
                [0.0; 3],
            )
            .unwrap();
        if let Some(force) = connection {
            section = section.with_connection(force).unwrap();
        }
        // Without limits that matter: the plastic moment.
        let strength =
            SectionStrength::new(section, limits(0.5, None, None), Reduction::none()).unwrap();
        strength
            .moment_strength(0.0, [0.0, toward])
            .unwrap()
            .unwrap()
            .force[2]
    };
    // Mz = −∫σy: with compression above it is positive.
    let depth = steel / (2.0 * f);
    assert!(depth < 0.12);
    let whole = steel * (0.12 - depth / 2.0) - first;
    near(strength(None, 1.0), whole, 2e-4);
    for share in [0.3, 0.6, 0.95] {
        // The slab takes the connection, and the beam finds its own neutral axis.
        let force = share * steel;
        let slab_part = force * (0.12 - force / (2.0 * f) / 2.0);
        let compressed = (steel - force) / 2.0 / fy;
        let turned = if compressed <= parts[0].0 {
            -compressed * compressed / 0.14 / 2.0
        } else {
            let web = compressed - parts[0].0;
            parts[0].0 * parts[0].1 - web * (0.01 + web / 0.008 / 2.0)
        };
        let moment = slab_part - (first - 2.0 * fy * turned);
        near(strength(Some(force), 1.0), moment, 3e-4);
    }
    // More than the beam resists changes nothing, and hogging leaves the beam alone.
    near(strength(Some(1.01 * steel), 1.0), whole, 2e-4);
    let half = area / 2.0 - parts[0].0;
    let axis = -0.01 - half / 0.008;
    let above = parts[0].0 * parts[0].1 - half * (0.01 + half / 0.008 / 2.0);
    let alone = fy * (2.0 * above - first / fy).abs();
    assert!(axis > -0.386);
    near(-strength(None, -1.0), alone, 2e-4);
}

/// Forces of a plane of strains summed over fibers.
fn fibers(
    strain: impl Fn(f64, f64) -> f64,
    parts: &[(&Shape, &dyn Fn(f64) -> f64)],
    reach: f64,
) -> [f64; 3] {
    // Fibers of 1 mm for a reach of 0.26 m: the straight edges of the parts fall between them.
    let n = 520;
    let side = 2.0 * reach / f64::from(n);
    let mut sum = [0.0; 3];
    for i in 0..n {
        for j in 0..n {
            let [y, z] = [i, j].map(|k| -reach + (f64::from(k) + 0.5) * side);
            // The first part that has the point: a profile goes before its concrete.
            if let Some((_, law)) = parts.iter().find(|(shape, _)| shape.contains([y, z])) {
                let force = law(strain(y, z)) * side * side;
                sum = [sum[0] + force, sum[1] + force * z, sum[2] - force * y];
            }
        }
    }
    sum
}

/// Regular polygon that stands for a circle.
fn round(radius: f64) -> Vec<[f64; 2]> {
    let at = |i: u32| std::f64::consts::TAU * (f64::from(i) + 0.3) / 40.0;
    (0..40)
        .map(|i| [radius * math::cos(at(i)), radius * math::sin(at(i))])
        .collect()
}

#[test]
fn composite_columns_match_fibers_under_biaxial_bending() {
    // Corners of each part: a plate inside a rectangle, off center, and a filled tube.
    let plate = vec![[-0.13, -0.07], [0.11, -0.07], [0.11, -0.05], [-0.13, -0.05]];
    let outline = vec![[-0.25, -0.2], [0.25, -0.2], [0.25, 0.2], [-0.25, 0.2]];
    let shape = |points: &Vec<[f64; 2]>| Shape::polygon(points.clone()).unwrap();
    let tube = shape(&round(0.21)).with_hole(round(0.2)).unwrap();
    let (fc, fy) = (30e6, 345e6);
    let concrete = move |e: f64| {
        let rest = 1.0 - (-e / 0.002).clamp(0.0, 1.0);
        -fc * (1.0 - rest * rest)
    };
    let steel = move |e: f64| (200e9 * e).clamp(-fy, fy);
    for (profile, reach, inner, inside) in [
        (shape(&plate), plate, outline, true),
        (tube, round(0.21), round(0.2), false),
    ] {
        let filled = shape(&inner);
        let section = Section::new(filled.clone(), Concrete::parabola(fc, 0.002, 2.0).unwrap())
            .with_profile(
                profile.clone(),
                &Steel::elastic_plastic(200e9, fy).unwrap(),
                [0.0; 3],
            )
            .unwrap();
        let limits = limits(0.0035, Some(0.002), None);
        let strength = SectionStrength::new(section, limits, Reduction::none()).unwrap();
        for demand in [
            [-2.0e6, 80e3, 190e3],
            [-0.4e6, -90e3, 100e3],
            [-6e6, 30e3, -40e3],
        ] {
            let found = strength.strength_along(demand).unwrap().unwrap();
            let (c, s) = (math::cos(found.angle), math::sin(found.angle));
            let along = |points: &[[f64; 2]]| -> Vec<f64> {
                points.iter().map(|[y, z]| y * c + z * s).collect()
            };
            let face = along(&inner).into_iter().fold(f64::NEG_INFINITY, f64::max);
            let far = along(&reach).into_iter().fold(f64::INFINITY, f64::min);
            let slope = (found.bar_strain - found.face_strain) / (face - far);
            let strain = |y: f64, z: f64| found.face_strain + slope * (face - y * c - z * s);
            let sum = fibers(strain, &[(&profile, &steel), (&filled, &concrete)], 0.26);
            let size = strength.pure_compression().abs();
            for (i, part) in [1.0, 0.2, 0.2].into_iter().enumerate() {
                let error = (sum[i] - found.force[i]).abs();
                assert!(error < 1e-3 * part * size, "{sum:?} {found:?}");
                near(found.force[i] / found.force[0], demand[i] / demand[0], 1e-9);
            }
        }
        let area = profile.properties().area;
        let taken = if inside { area } else { 0.0 };
        let rest = filled.properties().area - taken;
        near(strength.pure_compression(), -(rest * fc + area * fy), 1e-9);
        near(strength.pure_tension(), area * fy, 1e-9);
    }
}

#[test]
fn shapes_that_cross_and_wrong_parts_are_rejected() {
    let base = || {
        Section::new(
            Shape::rectangle(0.4, 0.5).unwrap(),
            Concrete::block(25e6, 0.8).unwrap(),
        )
    };
    let steel = Steel::elastic_plastic(200e9, 355e6).unwrap();
    let crossing = base().with_profile(block([0.2, 0.3], [-0.1, 0.1]), &steel, [0.0; 3]);
    assert!(crossing
        .unwrap_err()
        .message
        .contains("all inside or all outside"));
    let inside = base().with_addition(
        block([0.1, 0.2], [-0.1, 0.1]),
        Concrete::linear(3e10).unwrap(),
        [0.0; 3],
    );
    assert!(inside.is_err());
    let blocks = base()
        .with_addition(
            block([0.25, 0.35], [-0.1, 0.1]),
            Concrete::linear(3e10).unwrap(),
            [0.0; 3],
        )
        .unwrap()
        .with_bars(
            vec![Bar {
                area: 1e-3,
                y: -0.2,
                z: 0.0,
            }],
            steel.clone(),
        )
        .unwrap();
    let error = SectionStrength::new(blocks, limits(0.003, None, None), Reduction::none());
    assert!(error.unwrap_err().message.contains("a block depends"));
    assert!(steel.strain_at(400e6).is_err());
    let bar = base()
        .with_profile(block([-0.1, 0.1], [-0.1, 0.1]), &steel, [0.0; 3])
        .unwrap()
        .with_bars(
            vec![Bar {
                area: 1e-3,
                y: 0.0,
                z: 0.0,
            }],
            steel,
        );
    assert!(bar.is_err());
}
