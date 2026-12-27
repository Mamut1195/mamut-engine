//! Balanced state against forces worked by hand and against the section with that steel.
//! See `provenance/ENG-SEC-016.md`.
use engine_core::EResult;
use engine_design::section::*;
use std::f64::consts::{FRAC_PI_2, PI};

const LIMITS: StrainLimits = StrainLimits {
    crushing: 0.0035,
    uniform: None,
    steel: None,
};

fn close(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected} within {relative}"
    );
}

fn steel() -> Steel {
    Steel::elastic_plastic(200e9, 435e6).unwrap()
}

fn strength(section: Section) -> SectionStrength {
    SectionStrength::new(section, LIMITS, Reduction::none()).unwrap()
}

/// `0.85 β₁ f/fy · εc/(εc + εy)`, the ratio of a rectangle with one layer in tension. The area
/// of its bars and the reduction of the strength do not change it.
#[test]
fn one_layer_has_the_ratio_of_the_formula() -> EResult<()> {
    let (b, h, d) = (0.3, 0.6, 0.54);
    let (stress, share, fy, crushing) = (0.85 * 28e6, 0.85, 420e6, 0.003);
    let expected = stress * share / fy * crushing / (crushing + fy / 200e9);
    for area in [4e-4, 9e-3] {
        let y = h / 2.0 - d;
        let bars = [-0.1, 0.1].map(|z| Bar { area, y, z }).to_vec();
        let section = Section::new(Shape::rectangle(b, h)?, Concrete::block(stress, share)?)
            .with_bars(bars, Steel::elastic_plastic(200e9, fy)?)?;
        let limits = StrainLimits { crushing, ..LIMITS };
        let reduction = Reduction {
            factors: vec![(0.002, 0.65), (0.005, 0.9)],
            compression_cap: 0.8,
        };
        let found = SectionStrength::new(section, limits, reduction)?.balanced(0.0, 0.0, None)?;
        close(found.neutral_axis, d * 0.003 / (0.003 + 0.0021), 1e-12);
        close(found.point.bar_strain, 0.0021, 1e-12);
        let steel = found.steel.unwrap();
        close(steel.depth, d, 1e-12);
        close(steel.effective_area, b * d, 1e-12);
        close(steel.ratio(), 2.0 * area / (b * d), 1e-12);
        close(steel.balanced_ratio().unwrap(), expected, 1e-10);
        close(steel.concrete_ratio(), expected, 1e-10);
    }
    Ok(())
}

/// Two layers in tension, one in compression, and an axial force, with a parabola and a constant
/// stress, whose mean over the neutral axis is `1 - 2/(3·3.5)`.
#[test]
fn layers_and_axial_force_by_hand() -> EResult<()> {
    let (b, h, f) = (0.4, 0.6, 20e6);
    let (top, middle, far) = (0.05, 0.48, 0.55);
    let row = |depth: f64, area: f64| Bar {
        area,
        y: h / 2.0 - depth,
        z: 0.0,
    };
    let bars = vec![row(top, 8e-4), row(middle, 5e-4), row(far, 15e-4)];
    let section = Section::new(Shape::rectangle(b, h)?, Concrete::parabola(f, 0.002, 2.0)?)
        .with_bars(bars, steel())?;
    let section = strength(section);
    let slope = (0.0035 + 435e6 / 200e9) / far;
    let axis = 0.0035 / slope;
    let concrete = b * axis * f * (1.0 - 2.0 / 10.5);
    let stress = |depth: f64| 200e9 * (depth - axis) * slope;
    // The bars in compression yield, and take the place of concrete at its full stress.
    assert!(stress(top) < -435e6 && stress(middle) < 435e6);
    let pressed = 8e-4 * (435e6 - f);
    let pulled = 5e-4 * stress(middle) + 15e-4 * 435e6;
    for axial in [0.0, -300e3, 200e3] {
        let found = section.balanced(0.0, axial, None)?;
        close(found.neutral_axis, axis, 1e-12);
        close(found.point.force[0], pulled - pressed - concrete, 1e-6);
        let steel = found.steel.unwrap();
        let depth = (5e-4 * middle + 15e-4 * far) / 20e-4;
        close(steel.area, 20e-4, 1e-12);
        close(steel.depth, depth, 1e-12);
        close(steel.effective_area, b * depth, 1e-12);
        let times = (concrete + pressed + axial) / pulled;
        close(steel.balanced_area.unwrap(), 20e-4 * times, 1e-6);
        close(steel.concrete_area, 20e-4 * concrete / pulled, 1e-6);
    }
    let crushed = section.balanced(0.0, -3e6, None)?.steel.unwrap();
    assert_eq!(crushed.balanced_area, None);
    // A larger yield strain that the caller gives, as with a proof stress.
    let given = section.balanced(0.0, 0.0, Some(0.004))?;
    close(given.neutral_axis, far * 0.0035 / 0.0075, 1e-12);
    Ok(())
}

/// With `balanced_area` in the same places, the section takes that axial force in that state:
/// circle, L with the bending askew, holes, tendons, and a curve of points.
#[test]
fn the_balanced_area_balances() -> EResult<()> {
    let corners = [
        [0.0, 0.0],
        [0.7, 0.0],
        [0.7, 0.25],
        [0.3, 0.25],
        [0.3, 0.8],
        [0.0, 0.8],
    ];
    let hole = vec![[0.08, 0.08], [0.2, 0.08], [0.2, 0.16], [0.08, 0.16]];
    let l_bars = [
        [0.05, 0.05],
        [0.65, 0.05],
        [0.65, 0.2],
        [0.25, 0.4],
        [0.05, 0.75],
        [0.25, 0.75],
    ];
    let l_bars = l_bars.map(|[y, z]| Bar { area: 6e-4, y, z }).to_vec();
    let curve = [(0.0007, 21e6), (0.002, 30e6), (0.0035, 27e6)];
    let hard = Steel::points(&[(0.0022, 440e6), (0.05, 520e6)])?;
    let sections = [
        (
            Shape::circle(0.6)?,
            Bar::circle(0.24, 10, 4e-4)?,
            steel(),
            None,
        ),
        (
            Shape::polygon(corners.to_vec())?.with_hole(hole)?,
            l_bars.clone(),
            hard.clone(),
            None,
        ),
        (
            Shape::polygon(corners.to_vec())?,
            l_bars,
            hard,
            Some(0.0012),
        ),
    ];
    for (shape, bars, steel, strained) in sections {
        let build = |bars: Vec<Bar>| {
            let section = Section::new(shape.clone(), Concrete::points(&curve)?);
            Ok::<_, engine_core::EngineError>(strength(match strained {
                Some(strain) => section.with_tendons(bars, steel.clone(), [strain, 0.0, 0.0])?,
                None => section.with_bars(bars, steel.clone())?,
            }))
        };
        for (angle, axial) in [
            (0.0, 0.0),
            (0.7, -250e3),
            (FRAC_PI_2, 90e3),
            (-2.6, -400e3),
            (PI, 0.0),
        ] {
            let found = build(bars.clone())?.balanced(angle, axial, None)?;
            let steel = found.steel.unwrap();
            let times = steel.balanced_area.unwrap() / steel.area;
            let (sin, cos) = (engine_core::math::sin(angle), engine_core::math::cos(angle));
            let depth = |b: &Bar| -(b.y * cos + b.z * sin);
            let far = bars.iter().map(depth).fold(f64::MIN, f64::max);
            // Those within the neutral axis stay as they are.
            let per = 0.0035 / found.neutral_axis;
            let strain = |b: &Bar| found.point.bar_strain - (far - depth(b)) * per;
            let scaled = bars.iter().map(|b| Bar {
                area: if strain(b) > 1e-9 {
                    b.area * times
                } else {
                    b.area
                },
                ..*b
            });
            let state = build(scaled.collect())?.balanced(angle, axial, None)?;
            close(state.neutral_axis, found.neutral_axis, 1e-12);
            let error = state.point.force[0] - axial;
            assert!(error.abs() < 1.0, "{angle} {axial}: {error}");
        }
    }
    Ok(())
}

#[test]
fn no_balanced_state_says_why() -> EResult<()> {
    let concrete = || Concrete::parabola(20e6, 0.002, 2.0);
    let bars = || {
        vec![Bar {
            area: 1e-3,
            y: -0.2,
            z: 0.0,
        }]
    };
    let plain = || {
        Ok::<_, engine_core::EngineError>(Section::new(Shape::rectangle(0.3, 0.5)?, concrete()?))
    };
    let fails = |found: EResult<Balanced>, words: &str| {
        let error = found.unwrap_err();
        assert!(error.message.contains(words), "{}", error.message);
    };
    let tight = |section| {
        let steel = Some(0.002);
        SectionStrength::new(section, StrainLimits { steel, ..LIMITS }, Reduction::none())
    };
    let section = plain()?.with_bars(bars(), steel())?;
    fails(
        tight(section.clone())?.balanced(0.0, 0.0, None),
        "breaks before",
    );
    fails(
        strength(section.clone()).balanced(0.0, 0.0, Some(-1.0)),
        "yield strain",
    );
    let passed = plain()?.with_tendons(bars(), steel(), [0.003, 0.0, 0.0])?;
    fails(strength(passed).balanced(0.0, 0.0, None), "already passed");
    // A profile has no bars that can be fewer, but it has the state.
    let profile = plain()?.with_profile(Shape::rectangle(0.1, 0.3)?, &steel(), [0.0; 3])?;
    let found = strength(profile).balanced(0.0, 0.0, None)?;
    assert_eq!(found.steel, None);
    close(found.neutral_axis, 0.4 * 0.0035 / (0.0035 + 0.002175), 1e-9);
    Ok(())
}
