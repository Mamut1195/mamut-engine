//! Steel members with the rules of two invented codes that have little in common, against hand
//! calculations. No value is that of a real code.
use engine_core::math;
use engine_design::member::Piece;
use engine_design::steel::*;
use std::f64::consts::PI;

const FY: f64 = 355e6;
const STEEL: Elasticity = Elasticity {
    e: 210e9,
    g: 210e9 / 2.6,
};

fn close(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected} within {relative}"
    );
}

fn i_section() -> Profile {
    let f = Flange {
        width: 0.2,
        thickness: 0.015,
    };
    Profile::i_section(0.4, f, f, 0.009, 0.0).unwrap()
}

fn bar(profile: &Profile) -> Bar<'_> {
    Bar {
        profile,
        properties: *profile.properties(),
        shear_areas: None,
        wall_widths: &[],
        material: STEEL,
        yield_stress: FY,
        ultimate_stress: Some(500e6),
    }
}

fn limits() -> (CompressionLimits, BendingLimits) {
    let axial = CompressionLimits {
        internal: Some(1.4),
        outstand: Some(0.5),
        round: None,
    };
    let bending = BendingLimits {
        internal: vec![[-1.0, 3.5, 5.0], [1.0, 1.1, 1.4]],
        outstand: vec![[1.0, 0.35, 0.9]],
        round: None,
    };
    (axial, bending)
}

/// Reduces the strength of the member.
fn first() -> Rules {
    let curve = Curve::Exponential {
        base: 0.66,
        limit: 1.5,
        elastic: 0.88,
    };
    let safety = Safety {
        strength: 0.9,
        ..Safety::none()
    };
    let (axial, bending) = limits();
    Rules {
        tension: TensionRule {
            yielding: 0.9,
            rupture: 0.75,
        },
        compression: AxialRule {
            curves: [curve.clone(), curve.clone(), curve],
            safety,
            limits: axial,
        },
        bending: BendingRule {
            safety,
            limits: bending,
            gradual: true,
            elastic_share: 0.7,
            shape_factor: Some(1.6),
            lateral: Lateral::Line {
                plastic_length: 1.7,
                elastic_share: 0.7,
            },
        },
        shear: ShearRule {
            safety,
            curve: Curve::Points(vec![(0.0, 1.0)]),
        },
        effective: Some(EffectiveRule {
            internal: Curve::Winter {
                first: 1.3,
                second: 0.25,
            },
            outstand: Curve::Winter {
                first: 1.4,
                second: 0.3,
            },
            near_share: 0.5,
            at_buckling: true,
        }),
        interaction: vec![
            Interaction {
                axial: [0.2, f64::INFINITY],
                coefficients: [1.0, 0.9, 0.9],
                exponents: [1.0; 3],
            },
            Interaction {
                axial: [0.0, 0.2],
                coefficients: [0.5, 1.0, 1.0],
                exponents: [1.0; 3],
            },
        ],
        amplification: Some(1.0),
        section: None,
    }
}

/// Reduces the material.
fn second() -> Rules {
    let perry = |imperfection| Curve::Perry {
        imperfection,
        plateau: 0.2,
        weight: 1.0,
    };
    let safety = Safety {
        yield_stress: 1.0 / 1.1,
        ..Safety::none()
    };
    let mut rules = first();
    rules.compression.curves = [perry(0.2), perry(0.35), perry(0.5)];
    rules.compression.safety = safety;
    rules.bending = BendingRule {
        safety,
        gradual: false,
        elastic_share: 1.0,
        shape_factor: None,
        lateral: Lateral::Curve(perry(0.3)),
        ..rules.bending
    };
    rules.shear.safety = safety;
    rules.effective = rules.effective.map(|e| EffectiveRule {
        at_buckling: false,
        ..e
    });
    rules.interaction = vec![Interaction {
        axial: [0.0, f64::INFINITY],
        coefficients: [1.0; 3],
        exponents: [1.0; 3],
    }];
    rules.section = Some(1.0 / 1.1);
    rules
}

fn stretch(bar: &Bar<'_>, strong: f64, weak: f64, moment: f64) -> Critical {
    let lengths = Lengths {
        strong,
        weak,
        torsion: weak,
    };
    let factors = LateralFactors {
        moment,
        height: 0.0,
        monosymmetry: 1.0,
        load_height: 0.0,
    };
    Critical::of_lengths(bar, lengths, factors).unwrap()
}

/// Uniform moment that buckles a doubly symmetric I.
fn uniform(p: &Properties, length: f64) -> f64 {
    let sideways = PI * PI * STEEL.e * p.gross.iy / (length * length);
    let twist = STEEL.g * p.torsion + PI * PI * STEEL.e * p.warping / (length * length);
    math::sqrt(sideways * twist)
}

#[test]
fn two_codes_with_little_in_common() {
    let profile = i_section();
    let bar = bar(&profile);
    let p = &bar.properties;
    let (area, moment) = (p.gross.area, p.plastic[0] * FY);
    let critical = stretch(&bar, 6.0, 4.0, 1.2);
    let euler = |i: f64, l: f64| PI * PI * STEEL.e * i / (l * l);
    let forces = [-600e3, 0.0, 150e3];
    let place = Demand {
        rows: &[forces],
        shear: [0.0; 3],
    };

    let rules = first();
    let section = SectionStrength::new(bar, &rules).unwrap();
    assert_eq!(section.states(), [WallState::Plastic, WallState::Plastic]);
    let found = section.strengths(critical, Some(0.8 * area)).unwrap();
    close(found.tension, 0.75 * 500e6 * 0.8 * area, 1e-12);
    let weak = euler(p.gross.iy, 4.0);
    let square = area * FY / weak;
    let pressed = 0.9 * area * FY * math::powf(0.66, square);
    close(found.compression.unwrap().strength, pressed, 1e-9);
    assert_eq!(found.mode, 1);
    // The length where buckling starts to be elastic, by halving.
    let last = 0.7 * FY * p.elastic[0][0];
    let (mut a, mut b) = (1.0, 50.0);
    for _ in 0..80 {
        let middle = (a + b) / 2.0;
        if uniform(p, middle) > last {
            a = middle;
        } else {
            b = middle;
        }
    }
    let short = 1.7 * math::sqrt(p.gross.iy / area * STEEL.e / FY);
    assert!(short < 4.0 && 4.0 < a);
    let line = |c: f64, l: f64| c * (moment - (moment - last) * (l - short) / (a - short));
    // At 4 m the factor of the diagram takes it to the plastic moment, and a smaller one at 5 m does not.
    close(
        found.strong[0].unwrap().strength,
        0.9 * line(1.2, 4.0).min(moment),
        1e-6,
    );
    let slim = section
        .strengths(stretch(&bar, 6.0, 5.0, 1.05), None)
        .unwrap();
    assert!(5.0 < a && line(1.05, 5.0) < moment);
    close(
        slim.strong[1].unwrap().strength,
        0.9 * line(1.05, 5.0),
        1e-6,
    );
    let long = section
        .strengths(stretch(&bar, 6.0, 15.0, 1.2), None)
        .unwrap();
    close(
        long.strong[0].unwrap().strength,
        0.9 * 1.2 * uniform(p, 15.0),
        1e-6,
    );
    let worst = section.compare(&found, &[place], [0.85, 1.0]).unwrap();
    let joint = worst
        .iter()
        .find(|w| w.check == Check::Interaction)
        .unwrap();
    // 0.85/(1 − N/N_cr) stays below 1, so the moments of the ends rule.
    let ratio = 600e3 / pressed;
    let expected = ratio + 0.9 * 150e3 / found.strong[1].unwrap().strength;
    assert!(ratio > 0.2);
    close(joint.utilization, expected, 1e-9);

    let rules = second();
    let section = SectionStrength::new(bar, &rules).unwrap();
    let found = section.strengths(critical, None).unwrap();
    let perry = |alpha: f64, yielding: f64, critical: f64| {
        let x = math::sqrt(yielding / critical);
        let half = 0.5 * (1.0 + alpha * (x - 0.2) + x * x);
        yielding / (half + math::sqrt(half * half - x * x))
    };
    let pressed = perry(0.35, area * FY / 1.1, weak);
    close(found.compression.unwrap().strength, pressed, 1e-9);
    let bent = perry(0.3, moment / 1.1, 1.2 * uniform(p, 4.0));
    close(found.strong[0].unwrap().strength, bent, 1e-9);
    let worst = section.compare(&found, &[place], [1.0; 2]).unwrap();
    let joint = worst
        .iter()
        .find(|w| w.check == Check::Interaction)
        .unwrap();
    let growth = 1.0 / (1.0 - 600e3 / euler(p.gross.iz, 6.0));
    close(
        joint.utilization,
        600e3 / pressed + growth * 150e3 / bent,
        1e-9,
    );
}

/// The worst place on the plastic surface is that of trying all of them.
#[test]
fn no_worse_place_is_left_out() {
    let mut rules = second();
    // Walls that stay plastic, to use the surface everywhere.
    rules.bending.limits.internal = vec![[1.0, 90.0, 100.0]];
    rules.bending.limits.outstand = vec![[1.0, 90.0, 100.0]];
    let f = Flange {
        width: 0.09,
        thickness: 0.012,
    };
    for profile in [i_section(), Profile::channel(0.3, f, 0.008, 0.01).unwrap()] {
        let bar = bar(&profile);
        let section = SectionStrength::new(bar, &rules).unwrap();
        let strengths = section
            .strengths(stretch(&bar, 3.0, 3.0, 1.0), None)
            .unwrap();
        let wave = |i: usize, k: f64| math::sin(k * (i as f64 + 0.3));
        let rows: Vec<_> = (0..12)
            .map(|i| [[7e5 * wave(i, 1.7), 2e4 * wave(i, 2.9), 1.5e5 * wave(i, 0.7)]])
            .collect();
        let demands: Vec<_> = rows
            .iter()
            .enumerate()
            .map(|(i, rows)| Demand {
                rows,
                shear: [2e5 * wave(i, 1.1), 5e4 * wave(i, 2.3), 300.0 * wave(i, 3.1)],
            })
            .collect();
        let worst = section.compare(&strengths, &demands, [1.0; 2]).unwrap();
        let found = worst.iter().find(|w| w.check == Check::Section).unwrap();
        let surface = PlasticSection::new(&profile, FY / 1.1).unwrap();
        let mut most = 0.0_f64;
        for demand in &demands {
            let [y, z, torsion] = demand.shear;
            let shear = Shear { y, z, torsion };
            most = most.max(surface.utilization(demand.rows[0], shear).unwrap());
        }
        close(found.utilization, most, 1e-9);
    }
}

/// Real supports give the closed forms where these are exact, with twist or without it.
#[test]
fn real_supports_and_lengths_agree() {
    let f = Flange {
        width: 0.09,
        thickness: 0.012,
    };
    for profile in [i_section(), Profile::channel(0.3, f, 0.008, 0.01).unwrap()] {
        let bar = bar(&profile);
        let forks = [Support::fork(0.0), Support::fork(5.0)];
        let real = Critical::compression(&bar, 5.0, &forks).unwrap();
        let flat = [Piece {
            from: 0.0,
            to: 5.0,
            values: [-3e4; 3],
        }];
        let real = real.with_moment(&bar, 5.0, &forks, &flat, None).unwrap();
        let closed = stretch(&bar, 5.0, 5.0, 1.0);
        for k in 0..3 {
            close(real.axial[k].unwrap(), closed.axial[k].unwrap(), 2e-3);
        }
        close(real.moments[1].unwrap(), closed.moments[1].unwrap(), 2e-3);
    }
}

/// The largest forces of a stretch count together in one case, wherever they are; rows of a
/// spectrum in one place do not mix.
#[test]
fn a_stretch_joins_places_and_not_rows() {
    let profile = i_section();
    let bar = bar(&profile);
    let rules = second();
    let section = SectionStrength::new(bar, &rules).unwrap();
    let strengths = section
        .strengths(stretch(&bar, 4.0, 4.0, 1.0), None)
        .unwrap();
    let joint = |places: &[&[[f64; 3]]]| {
        let demands: Vec<_> = places
            .iter()
            .map(|rows| Demand {
                rows,
                shear: [0.0; 3],
            })
            .collect();
        let worst = section.compare(&strengths, &demands, [1.0; 2]).unwrap();
        worst
            .iter()
            .find(|w| w.check == Check::Interaction)
            .unwrap()
            .utilization
    };
    let (push, bend) = ([-8e5, 0.0, 0.0], [-2e5, 0.0, 1e5]);
    let together = joint(&[&[[-8e5, 0.0, 1e5]]]);
    close(joint(&[&[push], &[bend]]), together, 1e-12);
    let apart = joint(&[&[push]]).max(joint(&[&[bend]]));
    close(joint(&[&[push, bend]]), apart, 1e-12);
    assert!(apart < 0.95 * together);
}

/// The web of an I is on the neutral axis of the weak one: what rounding leaves there does not
/// press it, however slender it is.
#[test]
fn the_web_does_not_matter_about_the_weak_axis() {
    let rules = second();
    for (height, width, thickness, web) in [
        (0.4, 0.18, 0.0135, 0.0086),
        (0.3, 0.15, 0.0107, 0.0071),
        (0.6, 0.22, 0.019, 0.006),
        (0.45, 0.19, 0.0146, 0.0094),
        (0.7, 0.25, 0.02, 0.007),
    ] {
        for fillet in [0.0, 0.021] {
            let f = Flange { width, thickness };
            let profile = Profile::i_section(height, f, f, web, fillet).unwrap();
            let bar = bar(&profile);
            let section = SectionStrength::new(bar, &rules).unwrap();
            assert_eq!(section.states()[1], WallState::Plastic);
            let found = section.strengths(stretch(&bar, 4.0, 4.0, 1.0), None);
            for moment in found.unwrap().weak {
                close(moment.unwrap(), bar.properties.plastic[1] * FY / 1.1, 1e-9);
            }
        }
    }
}

/// Slender walls: at the yield stress or at that of the member, and without a rule for them.
#[test]
fn slender_walls() {
    let f = Flange {
        width: 0.3,
        thickness: 0.006,
    };
    let profile = Profile::i_section(0.5, f, f, 0.004, 0.0).unwrap();
    let bar = bar(&profile);
    let area = bar.properties.gross.area;
    let critical = stretch(&bar, 6.0, 3.0, 1.0);
    let effective = |rules: &Rules, stress: f64| {
        let rule = rules.effective.as_ref().unwrap();
        let width = EffectiveWidth {
            curve: &rule.internal,
            outstand: &rule.outstand,
            near_share: rule.near_share,
        };
        let push = [-1.0, 0.0, 0.0];
        let flats = profile.flats();
        let found = effective_section(&profile, &flats, STEEL, stress, push, width);
        found.unwrap().properties.area
    };
    let weak = critical.axial[1].unwrap();

    let mut rules = second();
    let curve = rules.compression.curves[1].clone();
    rules.compression.curves = [curve.clone(), curve.clone(), curve];
    let section = SectionStrength::new(bar, &rules).unwrap();
    assert_eq!(section.states()[0], WallState::Effective);
    let found = section
        .strengths(critical, None)
        .unwrap()
        .compression
        .unwrap();
    let works = effective(&rules, FY);
    assert!(works < 0.7 * area);
    close(found.slenderness, math::sqrt(works * FY / 1.1 / weak), 1e-9);

    let rules = first();
    let section = SectionStrength::new(bar, &rules).unwrap();
    let found = section
        .strengths(critical, None)
        .unwrap()
        .compression
        .unwrap();
    let share = math::powf(0.66, area * FY / weak);
    close(
        found.strength,
        0.9 * share * FY * effective(&rules, share * FY),
        1e-6,
    );

    let mut rules = first();
    rules.effective = None;
    let section = SectionStrength::new(bar, &rules).unwrap();
    let strengths = section.strengths(critical, None).unwrap();
    let demand = |force: f64| {
        let rows = [[force, 0.0, 0.0]];
        let place = Demand {
            rows: &rows,
            shear: [0.0; 3],
        };
        section.compare(&strengths, &[place], [1.0; 2])
    };
    assert!(demand(1e5).is_ok());
    assert_eq!(demand(-1e5).unwrap_err().code, "ENG-E-0007");
}
