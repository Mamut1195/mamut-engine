//! Section strength against published values, closed forms, and an independent sum.
use engine_core::math;
use engine_design::section::*;

fn close(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected} within {relative}"
    );
}

fn join(
    shape: Shape,
    bars: Vec<Bar>,
    concrete: Concrete,
    steel: Steel,
    limits: StrainLimits,
    reduction: Reduction,
) -> engine_core::EResult<SectionStrength> {
    let section = Section::new(shape, concrete).with_bars(bars, steel)?;
    SectionStrength::new(section, limits, reduction)
}

const CRUSHING: StrainLimits = StrainLimits {
    crushing: 0.003,
    uniform: None,
    steel: None,
};

/// MIT 1.054, spring 2004, design example 3: 26 in square column with 12 bars.
///
/// The example takes the yield strain as 0.002 with 60 ksi and the modulus as 29000 ksi, and
/// puts the concrete taken by the bars at the middle of the block; hence the tolerances.
#[test]
fn published_square_column() {
    let (inch, psi, kip) = (0.0254, 6894.757293168, 4448.2216152605);
    let side = 26.0 * inch;
    let column = join(
        Shape::rectangle(side, side).unwrap(),
        Bar::rectangle(side, side, 2.705 * inch, 4, 4, 1.56 * inch * inch).unwrap(),
        Concrete::block(0.85 * 4000.0 * psi, 0.85).unwrap(),
        Steel::elastic_plastic(29e6 * psi, 60e3 * psi).unwrap(),
        CRUSHING,
        Reduction::none(),
    )
    .unwrap();
    close(column.pure_compression(), -3357.6 * kip, 2e-4);
    let moment = |axial: f64, direction| {
        let point = column.moment_strength(axial * kip, direction).unwrap();
        let point = point.unwrap();
        let depth = 0.003 / (0.003 + point.bar_strain);
        let moment = math::hypot(point.force[1], point.force[2]) / (kip * inch);
        (moment, depth)
    };
    let (balanced, depth) = moment(-1056.5, [0.0, 1.0]);
    close(balanced, 15355.9, 8e-3);
    close(depth * 23.295, 13.98, 8e-3);
    let (bending, depth) = moment(0.0, [1.0, 0.0]);
    close(bending, 11470.6, 1e-3);
    close(depth * 23.295, 5.975, 1e-3);
    // Neutral axis at 45° and 12 in from the corner, with 140.4 kip of tension. The example
    // gives 11074 with the triangle of concrete, 337.8 kip, at a third of its 10.2 in from
    // the corner; its centroid is at two thirds, which takes 337.8 × 3.4 away.
    let (corner, depth) = moment(140.4, [1.0, 1.0]);
    close(corner, 11074.0 - 337.8 * 3.4, 2e-3);
    close(depth * 32.943, 12.0, 1e-3);
}

/// Parabola and constant stress on a rectangle: resultant and lever arm in closed form.
#[test]
fn parabola_on_a_rectangle() {
    let (b, h, fc, ec, ecu) = (0.3, 0.7, 20e6, 0.002, 0.0035);
    let (area, y) = (3e-3, -0.28);
    let section = |exponent| {
        join(
            Shape::rectangle(b, h).unwrap(),
            vec![Bar { area, y, z: 0.0 }],
            Concrete::parabola(fc, ec, exponent).unwrap(),
            Steel::elastic_plastic(200e9, 400e6).unwrap(),
            StrainLimits {
                crushing: ecu,
                uniform: Some(ec),
                steel: Some(0.01),
            },
            Reduction::none(),
        )
        .unwrap()
    };
    for exponent in [2.0, 1.4] {
        // Mean stress over the axis depth, and its first moment about the neutral axis.
        let r = ec / ecu;
        let n = exponent;
        let mean = 1.0 - r / (n + 1.0);
        let first = 0.5 - r * r / ((n + 1.0) * (n + 2.0));
        let arm = 1.0 - first / mean;
        // The bar takes no place of the concrete: it is in tension.
        let depth = area * 400e6 / (b * fc * mean);
        let expected = area * 400e6 * (h / 2.0 - y - arm * depth);
        let bending = section(exponent)
            .moment_strength(0.0, [0.0, 1.0])
            .unwrap()
            .unwrap();
        // The bar yields and its limit does not govern.
        assert!(bending.bar_strain > 0.002 && bending.bar_strain < 0.01);
        close(bending.force[2], expected, 1e-9);
    }
}

/// L with a hole, eleven degrees off the axes: no symmetry left to hide an error.
fn irregular(turn: f64, concrete: Concrete, limits: StrainLimits) -> SectionStrength {
    let (c, s) = (math::cos(turn), math::sin(turn));
    let rotate = |p: [f64; 2]| [p[0] * c - p[1] * s, p[0] * s + p[1] * c];
    let outline = [
        [-0.35, -0.2],
        [0.45, -0.2],
        [0.45, 0.1],
        [0.0, 0.1],
        [0.0, 0.6],
        [-0.35, 0.6],
    ];
    let hole = [[-0.25, 0.2], [-0.1, 0.2], [-0.1, 0.45], [-0.25, 0.45]];
    let bars = [
        ([-0.3, -0.15], 5e-4),
        ([0.4, -0.15], 8e-4),
        ([0.4, 0.05], 3e-4),
        ([-0.05, 0.55], 6e-4),
        ([-0.3, 0.55], 4e-4),
        ([-0.3, 0.15], 2e-4),
    ];
    join(
        Shape::polygon(outline.map(rotate).to_vec())
            .unwrap()
            .with_hole(hole.map(rotate).to_vec())
            .unwrap(),
        bars.iter()
            .map(|(p, area)| {
                let [y, z] = rotate(*p);
                Bar { area: *area, y, z }
            })
            .collect(),
        concrete,
        Steel::points(&[(0.002, 400e6), (0.05, 500e6)]).unwrap(),
        limits,
        Reduction::none(),
    )
    .unwrap()
}

const DEMANDS: [[f64; 3]; 8] = [
    [-2e6, 1e5, 3e5],
    [-2e6, -4e5, 1e5],
    [-4e6, 2e4, -1e4],
    [0.0, 1e5, -2e5],
    [5e5, -5e4, -5e4],
    [-3e6, 0.0, 0.0],
    [7e5, 0.0, 0.0],
    [-1e4, 2e5, 2e5],
];

/// The strain plane of each answer, summed over small squares, gives the forces reported.
#[test]
fn strains_reproduce_the_forces() {
    let limits = StrainLimits {
        crushing: 0.0035,
        uniform: Some(0.002),
        steel: Some(0.01),
    };
    let section = irregular(0.0, Concrete::parabola(20e6, 0.002, 2.0).unwrap(), limits);
    let step = 0.0025;
    for demand in DEMANDS {
        let point = section.strength_along(demand).unwrap().unwrap();
        let (c, s) = (math::cos(point.angle), math::sin(point.angle));
        let reach =
            |points: &mut dyn Iterator<Item = [f64; 2]>, start: f64, f: fn(f64, f64) -> f64| {
                points.fold(start, |m, p| f(m, p[0] * c + p[1] * s))
            };
        let corners = [
            [-0.35, -0.2],
            [0.45, -0.2],
            [0.45, 0.1],
            [0.0, 0.6],
            [-0.35, 0.6],
        ];
        let face = reach(&mut corners.into_iter(), f64::MIN, f64::max);
        let far = reach(
            &mut section.section().bars().map(|b| [b.y, b.z]),
            f64::MAX,
            f64::min,
        );
        let slope = (point.bar_strain - point.face_strain) / (face - far);
        let strain = |y: f64, z: f64| point.face_strain + slope * (face - y * c - z * s);
        let concrete = |e: f64| {
            let x = (-e / 0.002).clamp(0.0, 1.0);
            -20e6 * x * (2.0 - x)
        };
        let steel = |e: f64| {
            let size = e.abs();
            let stress = if size < 0.002 {
                size * 200e9
            } else {
                400e6 + (size - 0.002) * 100e6 / 0.048
            };
            stress * e.signum()
        };
        let mut sum = [0.0; 3];
        let mut add = |force: f64, y: f64, z: f64| {
            sum[0] += force;
            sum[1] += force * z;
            sum[2] -= force * y;
        };
        for i in 0..320 {
            for j in 0..320 {
                let (y, z) = (
                    -0.35 + (i as f64 + 0.5) * step,
                    -0.2 + (j as f64 + 0.5) * step,
                );
                let solid = (z < 0.1 || y < 0.0) && !(y > -0.25 && y < -0.1 && z > 0.2 && z < 0.45);
                if solid {
                    add(concrete(strain(y, z)) * step * step, y, z);
                }
            }
        }
        for bar in section.section().bars() {
            let e = strain(bar.y, bar.z);
            add((steel(e) - concrete(e)) * bar.area, bar.y, bar.z);
        }
        for (i, scale) in [5e6, 1e6, 1e6].into_iter().enumerate() {
            assert!(
                (sum[i] - point.force[i]).abs() < 1e-4 * scale,
                "{demand:?}: {sum:?} {point:?}"
            );
        }
        // One of the three limits is reached and none is passed.
        assert!(point.face_strain > -0.0035 - 1e-12 && point.bar_strain < 0.01 + 1e-12);
    }
}

/// Turning the section and the demand together changes nothing.
#[test]
fn strength_does_not_depend_on_the_axes() {
    let kinds = [
        Concrete::parabola(20e6, 0.002, 2.0).unwrap(),
        Concrete::parabola(30e6, 0.0022, 1.6).unwrap(),
        Concrete::block(22e6, 0.8).unwrap(),
        Concrete::points(&[(0.001, 15e6), (0.002, 20e6), (0.0035, 14e6)]).unwrap(),
    ];
    for (i, concrete) in kinds.into_iter().enumerate() {
        let limits = StrainLimits {
            crushing: 0.0035,
            uniform: (i % 2 == 0).then_some(0.002),
            steel: (i < 2).then_some(0.01),
        };
        let straight = irregular(0.0, concrete.clone(), limits);
        for turn in [0.19, 1.3, 2.9, 4.4] {
            let turned = irregular(turn, concrete.clone(), limits);
            let (c, s) = (math::cos(turn), math::sin(turn));
            for [n, my, mz] in DEMANDS {
                // (My, Mz) turns like (y, z).
                let same = [n, my * c - mz * s, my * s + mz * c];
                let expected = straight.utilization([n, my, mz]).unwrap();
                close(turned.utilization(same).unwrap(), expected, 1e-9);
            }
        }
    }
}

/// Fixed axial force and proportional growth are two paths to the same surface.
#[test]
fn both_paths_meet() {
    let section = irregular(0.0, Concrete::block(22e6, 0.8).unwrap(), CRUSHING);
    for demand in DEMANDS {
        let point = section.strength_along(demand).unwrap().unwrap();
        let [n, my, mz] = point.force;
        close(section.utilization(point.force).unwrap(), 1.0, 1e-12);
        if my != 0.0 || mz != 0.0 {
            let same = section.moment_strength(n, [my, mz]).unwrap().unwrap();
            close(
                math::hypot(same.force[1], same.force[2]),
                math::hypot(my, mz),
                1e-8,
            );
        }
    }
    assert!(section.moment_strength(-1e9, [0.0, 1.0]).unwrap().is_none());
    assert_eq!(section.utilization([0.0; 3]).unwrap(), 0.0);
}

/// A slender L close to pure compression: turning the neutral axis, the line of the demand
/// meets the surface in two branches, and jumping between them is not an answer.
#[test]
fn branches_of_a_slender_angle() {
    let (h, b, t) = (1.2, 0.6, 0.15);
    let corners = vec![[0.0, 0.0], [h, 0.0], [h, t], [t, t], [t, b], [0.0, b]];
    let shape = Shape::polygon(corners).unwrap();
    let c = shape.properties().centroid;
    let bars = [
        [0.05, 0.05],
        [0.6, 0.05],
        [1.15, 0.05],
        [1.15, 0.1],
        [0.1, 0.1],
        [0.1, 0.55],
        [0.05, 0.55],
        [0.05, 0.3],
    ];
    let bars = bars.map(|[y, z]| Bar {
        area: 2e-4,
        y: y - c[0],
        z: z - c[1],
    });
    let section = join(
        shape.centered(),
        bars.to_vec(),
        Concrete::parabola(20e6, 0.002, 2.0).unwrap(),
        Steel::elastic_plastic(200e9, 420e6).unwrap(),
        StrainLimits {
            crushing: 0.0035,
            uniform: Some(0.002),
            steel: Some(0.01),
        },
        Reduction::none(),
    )
    .unwrap();
    for share in [0.6, 0.7, 0.8, 0.9] {
        for i in 0..36 {
            let angle = i as f64 * 0.1745329;
            let direction = [math::cos(angle), math::sin(angle)];
            let axial = share * section.pure_compression();
            if let Some(point) = section.moment_strength(axial, direction).unwrap() {
                close(section.utilization(point.force).unwrap(), 1.0, 1e-9);
            }
        }
    }
}

/// Two invented codes: one reduces the section and the other each material.
#[test]
fn two_ways_to_reduce() {
    let shape = || Shape::rectangle(0.4, 0.5).unwrap();
    let bars = || Bar::rectangle(0.4, 0.5, 0.05, 2, 3, 6e-4).unwrap();
    let steel = |factor: f64| Steel::elastic_plastic(200e9, 400e6 * factor).unwrap();
    let build = |concrete, steel, reduction| {
        join(shape(), bars(), concrete, steel, CRUSHING, reduction).unwrap()
    };
    let block = |factor: f64| Concrete::block(25e6 * factor, 0.8).unwrap();
    let plain = build(block(1.0), steel(1.0), Reduction::none());
    let reduction = Reduction {
        factors: vec![(0.002, 0.6), (0.006, 0.95)],
        compression_cap: 0.75,
    };
    let section = build(block(1.0), steel(1.0), reduction);
    let area = 6.0 * 6e-4;
    let squash = 25e6 * (0.4 * 0.5 - area) + 400e6 * area;
    close(plain.pure_compression(), -squash, 1e-12);
    close(section.pure_compression(), -0.75 * 0.6 * squash, 1e-12);
    close(section.pure_tension(), 0.95 * 400e6 * area, 1e-12);
    // The cap governs small eccentricities, and the factor follows the strain in the rest.
    let near = [-1e6, 0.0, 1e3];
    let capped = section.strength_along(near).unwrap().unwrap();
    assert!(capped.capped);
    close(capped.force[0], -0.75 * 0.6 * squash, 1e-12);
    for (demand, factor) in [([-1e6, 0.0, 2e5], None), ([0.0, 0.0, 1e5], Some(0.95))] {
        let (a, b) = (
            plain.strength_along(demand).unwrap().unwrap(),
            section.strength_along(demand).unwrap().unwrap(),
        );
        close(b.force[2], a.force[2] * b.factor, 1e-12);
        let expected = 0.6 + 0.35 * ((a.bar_strain - 0.002) / 0.004).clamp(0.0, 1.0);
        close(b.factor, factor.unwrap_or(expected), 1e-12);
    }
    let materials = build(block(1.0 / 1.4), steel(1.0 / 1.15), Reduction::none());
    let expected = 25e6 / 1.4 * (0.2 - area) + 400e6 / 1.15 * area;
    close(materials.pure_compression(), -expected, 1e-12);
}

#[test]
fn gross_properties() {
    // T: 0.6 × 0.1 flange on a 0.2 × 0.4 web, away from the origin.
    let tee = vec![
        [3.0, 7.2],
        [3.4, 7.2],
        [3.4, 7.0],
        [3.5, 7.0],
        [3.5, 7.6],
        [3.4, 7.6],
        [3.4, 7.4],
        [3.0, 7.4],
    ];
    let p = Shape::polygon(tee.clone()).unwrap().properties();
    close(p.area, 0.14, 1e-12);
    let y = (0.08 * 3.2 + 0.06 * 3.45) / 0.14;
    close(p.centroid[0], y, 1e-12);
    close(p.centroid[1], 7.3, 1e-12);
    let iz = 0.2 * 0.064 / 12.0
        + 0.08 * (y - 3.2) * (y - 3.2)
        + 0.6 * 0.001 / 12.0
        + 0.06 * (3.45 - y) * (3.45 - y);
    close(p.iz, iz, 1e-10);
    close(p.iy, 0.4 * 0.008 / 12.0 + 0.1 * 0.216 / 12.0, 1e-10);
    let centered = Shape::polygon(tee).unwrap().centered().properties();
    assert!(centered.centroid.iter().all(|v| v.abs() < 1e-14));
    // A rectangle turned 30° keeps its principal moments and gives the angle back.
    let (c, s) = (math::cos(0.5235987755982988), 0.5);
    let corners = [[-0.3, -0.1], [0.3, -0.1], [0.3, 0.1], [-0.3, 0.1]];
    let turned = corners.map(|[y, z]| [y * c - z * s, y * s + z * c]);
    let p = Shape::polygon(turned.to_vec()).unwrap().properties();
    close(p.principal[0], 0.2 * 0.216 / 12.0, 1e-12);
    close(p.principal[1], 0.6 * 0.008 / 12.0, 1e-12);
    close(p.angle, 0.5235987755982988, 1e-12);
    let circle = Shape::circle(0.8).unwrap().properties();
    let pi = std::f64::consts::PI;
    close(circle.area, pi * 0.16, 1e-12);
    close(circle.iy, pi * 0.0256 / 4.0, 1e-5);
}

#[test]
fn rejects_what_it_cannot_represent() {
    let crossed = vec![[0.0, 0.0], [1.0, 1.0], [1.0, 0.0], [0.0, 1.0]];
    assert!(Shape::polygon(crossed).is_err());
    let square = Shape::rectangle(1.0, 1.0).unwrap();
    let outside = vec![[0.4, 0.4], [0.6, 0.4], [0.6, 0.6]];
    assert!(square.clone().with_hole(outside).is_err());
    assert!(Concrete::points(&[(0.002, 20e6), (0.001, 10e6)]).is_err());
    let build = |bars, limits| {
        join(
            square.clone(),
            bars,
            Concrete::block(20e6, 0.8).unwrap(),
            Steel::elastic_plastic(200e9, 400e6).unwrap(),
            limits,
            Reduction::none(),
        )
    };
    let bar = |y| {
        vec![Bar {
            area: 1e-3,
            y,
            z: 0.0,
        }]
    };
    assert!(build(bar(0.6), CRUSHING).is_err());
    assert!(build(vec![], CRUSHING).is_err());
    let uniform = StrainLimits {
        uniform: Some(0.004),
        ..CRUSHING
    };
    assert!(build(bar(0.4), uniform).is_err());
    assert!(build(bar(0.4), CRUSHING).is_ok());
}

/// Core of better concrete and two steels: uniform compression and tension by hand, and a
/// region of the same concrete changes nothing.
#[test]
fn several_materials() {
    let cover = Concrete::parabola(20e6, 0.002, 2.0).unwrap();
    let core = Concrete::parabola(30e6, 0.0025, 2.0).unwrap();
    let hole = vec![[-0.05, -0.05], [0.05, -0.05], [0.05, 0.05], [-0.05, 0.05]];
    let outline = Shape::rectangle(0.4, 0.6)
        .unwrap()
        .with_hole(hole.clone())
        .unwrap();
    let inner = Shape::rectangle(0.3, 0.5).unwrap();
    let ring = inner.clone().with_hole(hole).unwrap();
    let corner = Bar {
        area: 5e-4,
        y: 0.26,
        z: 0.16,
    };
    let middle = Bar {
        area: 3e-4,
        y: -0.2,
        z: 0.1,
    };
    let steel = |fy| Steel::elastic_plastic(200e9, fy).unwrap();
    let limits = StrainLimits {
        crushing: 0.0035,
        uniform: Some(0.003),
        steel: None,
    };
    let plain = Section::new(outline.clone(), cover.clone());
    let build = |section: Section| {
        let section = section
            .with_bars(vec![corner], steel(400e6))
            .unwrap()
            .with_bars(vec![middle], steel(550e6))
            .unwrap();
        SectionStrength::new(section, limits, Reduction::none()).unwrap()
    };
    let two = build(
        plain
            .clone()
            .with_region(ring.clone(), core.clone())
            .unwrap(),
    );
    // Areas: 0.24 − 0.01 in all, 0.15 − 0.01 in the core.
    let expected = 20e6 * (0.09 - 5e-4) + 30e6 * (0.14 - 3e-4) + 400e6 * 5e-4 + 550e6 * 3e-4;
    close(two.pure_compression(), -expected, 1e-12);
    close(two.pure_tension(), 400e6 * 5e-4 + 550e6 * 3e-4, 1e-12);
    let same = build(
        plain
            .clone()
            .with_region(ring.clone(), cover.clone())
            .unwrap(),
    );
    let alone = build(plain.clone());
    for demand in DEMANDS {
        let expected = alone.utilization(demand).unwrap();
        close(same.utilization(demand).unwrap(), expected, 1e-10);
        // Better concrete in the core never takes strength away.
        assert!(two.utilization(demand).unwrap() <= expected * (1.0 + 1e-9));
    }
    // A region over the hole, out of the outline, or over another is an error.
    assert!(plain.clone().with_region(inner, core.clone()).is_err());
    let wide = Shape::rectangle(0.5, 0.2).unwrap();
    assert!(plain.clone().with_region(wide, core.clone()).is_err());
    let twice = plain.with_region(ring.clone(), core.clone()).unwrap();
    assert!(twice.with_region(ring, core).is_err());
}

/// Bars that the edge of the stress block crosses: both paths give the same strength.
#[test]
fn the_block_crosses_bars_gradually() {
    let section = join(
        Shape::rectangle(0.4, 0.6).unwrap(),
        Bar::rectangle(0.4, 0.6, 0.06, 3, 5, 1e-3).unwrap(),
        Concrete::block(30e6, 0.8).unwrap(),
        Steel::elastic_plastic(200e9, 420e6).unwrap(),
        CRUSHING,
        Reduction::none(),
    )
    .unwrap();
    for i in 1..200 {
        let axial = section.pure_compression() * i as f64 / 200.0;
        for direction in [[0.0, 1.0], [1.0, 1.7]] {
            let point = section.moment_strength(axial, direction).unwrap().unwrap();
            close(section.utilization(point.force).unwrap(), 1.0, 1e-9);
        }
    }
}

/// Cracked rectangle in elastic bending: textbook depth of the neutral axis.
#[test]
fn elastic_cracked_beam() {
    let (b, h, d, area) = (0.3, 0.6, 0.54, 1.5e-3);
    let (ec, es, moment) = (25e9, 200e9, 120e3);
    let bar = Bar {
        area,
        y: h / 2.0 - d,
        z: 0.0,
    };
    let beam = Section::new(
        Shape::rectangle(b, h).unwrap(),
        Concrete::linear(ec).unwrap(),
    )
    .with_bars(vec![bar], Steel::linear(es).unwrap())
    .unwrap();
    let state = beam.service_state([0.0, 0.0, moment]).unwrap();
    let ratio = es / ec * area / (b * d);
    let depth = d * (math::sqrt(ratio * ratio + 2.0 * ratio) - ratio);
    let stress = moment / (area * (d - depth / 3.0));
    close(state.bars[0][1], stress, 1e-9);
    close(
        state.concrete_stress[0],
        2.0 * area * stress / (b * depth),
        1e-9,
    );
    let inertia = b * depth * depth * depth / 3.0 + es / ec * area * (d - depth) * (d - depth);
    close(
        state.stiffness([0.0, 0.0, moment]).unwrap(),
        ec * inertia,
        1e-9,
    );
    let far = stress / es * (h - depth) / (d - depth);
    let cracks = state.crack_width(0.2, 1e-4).unwrap();
    close(cracks.bar, 0.2 * (stress / es - 1e-4), 1e-9);
    close(cracks.face, 0.2 * (far - 1e-4), 1e-9);
    // Four times more than any strain could balance once the bar yields.
    let yielding = Section::new(
        Shape::rectangle(b, h).unwrap(),
        Concrete::linear(ec).unwrap(),
    )
    .with_bars(vec![bar], Steel::elastic_plastic(es, 420e6).unwrap())
    .unwrap();
    assert!(yielding.service_state([0.0, 0.0, 4.0 * moment]).is_err());
    let block = Section::new(
        Shape::rectangle(b, h).unwrap(),
        Concrete::block(1e7, 0.8).unwrap(),
    )
    .with_bars(vec![bar], Steel::linear(es).unwrap())
    .unwrap();
    assert!(block.service_state([0.0, 0.0, moment]).is_err());
}

/// A mesh in a strip much wider than deep, pulled from beyond its face: the other face is
/// compressed, and the strip curves a lot although its strains are small.
#[test]
fn a_thin_strip_with_one_mesh_is_pulled_out_of_its_middle() {
    let (width, h, area, z) = (1.0, 0.05, 1.9e-4, 0.002);
    let (ec, es, pull, off) = (25e9, 200e9, 120e3, -0.036);
    let mesh = [-0.25, 0.25].map(|y| Bar {
        area: area / 2.0,
        y,
        z,
    });
    let strip = Section::new(
        Shape::rectangle(h, width).unwrap(),
        Concrete::linear(ec).unwrap(),
    )
    .with_bars(mesh.to_vec(), Steel::linear(es).unwrap())
    .unwrap();
    let state = strip.service_state([pull, pull * off, 0.0]).unwrap();
    let (steel, concrete) = (state.bars[0][1], state.concrete_stress[0]);
    let far = h / 2.0 - z;
    let depth = far / (1.0 + steel / es * ec / concrete);
    let push = 0.5 * concrete * depth * width;
    close(steel * area - push, pull, 1e-9);
    close(push * (far - depth / 3.0), pull * (z - off), 1e-9);
}

/// The state recovers the forces in a section without symmetry, by the same small squares.
#[test]
fn service_state_of_an_irregular_section() {
    let outline = vec![
        [-0.3, -0.2],
        [0.4, -0.2],
        [0.4, 0.1],
        [0.0, 0.1],
        [0.0, 0.5],
        [-0.3, 0.5],
    ];
    let cap = vec![[0.3, -0.2], [0.4, -0.2], [0.4, 0.1], [0.3, 0.1]];
    let bars = [
        [-0.25, -0.15, 5e-4],
        [0.35, 0.05, 8e-4],
        [-0.05, 0.45, 6e-4],
        [-0.25, 0.45, 4e-4],
    ];
    let section = Section::new(
        Shape::polygon(outline).unwrap(),
        Concrete::linear(25e9).unwrap(),
    )
    .with_region(
        Shape::polygon(cap).unwrap(),
        Concrete::parabola(40e6, 0.002, 2.0).unwrap(),
    )
    .unwrap()
    .with_bars(
        bars.map(|[y, z, area]| Bar { area, y, z }).to_vec(),
        Steel::linear(200e9).unwrap(),
    )
    .unwrap();
    let step = 0.0025;
    for force in [
        [-8e5, 6e4, 9e4],
        [-3e5, -4e4, 5e4],
        [2e5, 3e4, -6e4],
        [0.0, -2e4, 1e5],
    ] {
        let state = section.service_state(force).unwrap();
        let [e0, ky, kz] = state.strains;
        let mut sum = [0.0; 3];
        let mut largest = [0.0_f64; 2];
        let mut add = |f: f64, y: f64, z: f64| {
            sum[0] += f;
            sum[1] += f * z;
            sum[2] -= f * y;
        };
        let concrete = |y: f64, z: f64| {
            let e = (-(e0 + ky * z - kz * y)).max(0.0);
            let x = (e / 0.002).min(1.0);
            if y > 0.3 {
                40e6 * x * (2.0 - x)
            } else {
                25e9 * e
            }
        };
        for i in 0..280 {
            for j in 0..280 {
                let (y, z) = (
                    -0.3 + (i as f64 + 0.5) * step,
                    -0.2 + (j as f64 + 0.5) * step,
                );
                if z < 0.1 || y < 0.0 {
                    let stress = concrete(y, z);
                    largest[usize::from(y > 0.3)] = largest[usize::from(y > 0.3)].max(stress);
                    add(-stress * step * step, y, z);
                }
            }
        }
        for ([y, z, area], [strain, stress]) in bars.into_iter().zip(&state.bars) {
            assert!((strain - (e0 + ky * z - kz * y)).abs() < 1e-12);
            add((stress + concrete(y, z)) * area, y, z);
        }
        for i in 0..3 {
            assert!((sum[i] - force[i]).abs() < 60.0, "{force:?} {sum:?}");
        }
        for (reported, seen) in state.concrete_stress.iter().zip(largest) {
            assert!(
                (reported - seen).abs() < 0.03 * reported.max(1e5),
                "{state:?} {largest:?}"
            );
        }
    }
}

const BOND: Bond = Bond {
    depth: 0.12,
    cover_factor: 2.0,
    bond_factor: 0.25,
    tensile_strength: 2.5e6,
    modular_ratio: 8.0,
    mean_tension: 0.5,
    least_strain: 0.0,
};

fn cracked(shape: Shape, bars: Vec<Bar>) -> Section {
    Section::new(shape, Concrete::linear(25e9).unwrap())
        .with_bars(bars, Steel::linear(200e9).unwrap())
        .unwrap()
}

/// Strip of 0.12 m of a beam, by hand, and a crack that opens when the concrete between two
/// of them reaches its strength.
#[test]
fn crack_spacing_from_bond() {
    let bar = |area, y, z| Bar { area, y, z };
    // Bars of 24 and 16 mm: the equal diameter is Σφ² / Σφ.
    let area = |d: f64| std::f64::consts::PI * d * d / 4.0;
    let bars = vec![
        bar(area(0.024), -0.25, -0.1),
        bar(area(0.024), -0.25, 0.1),
        bar(area(0.016), -0.24, 0.0),
        bar(area(0.016), 0.25, 0.0),
    ];
    let section = cracked(Shape::rectangle(0.3, 0.6).unwrap(), bars);
    // Compression at +y.
    let force = [0.0, 0.0, 150e3];
    let state = section.service_state(force).unwrap();
    assert!(state.strains[2] > 0.0 && state.far_strain > 0.0);
    let found = section.cracks(&state, &BOND).unwrap().unwrap();
    let steel = 2.0 * area(0.024) + area(0.016);
    let diameter = (2.0 * 0.024 * 0.024 + 0.016 * 0.016) / 0.064;
    let near = |a: f64, b: f64| assert!((a - b).abs() <= 1e-9 * b.abs(), "{a} is not {b}");
    near(found.ratio, steel / (0.3 * 0.12));
    near(found.diameter, diameter);
    // The middle bar is 0.06 m from the face, less its radius.
    near(found.cover, 0.06 - 0.008);
    near(found.spacing, 2.0 * 0.052 + 0.25 * diameter / found.ratio);
    // Force of the strip at its strength, half of it on average.
    let mean = 0.5 * 2.5e6 * (0.3 * 0.12 + 8.0 * steel) / (steel * 200e9);
    near(found.stiffening, mean);
    let strain = state.bars.iter().fold(0.0, |m: f64, b| m.max(b[0]));
    near(found.width.bar, found.spacing * (strain - mean));
    // Low loads leave a share of the strain.
    let light = section.service_state([0.0, 0.0, 15e3]).unwrap();
    let bond = Bond {
        least_strain: 0.6,
        ..BOND
    };
    let found = section.cracks(&light, &bond).unwrap().unwrap();
    near(found.width.bar, found.spacing * 0.06 * strain);
    // No tension, no cracks; a strip that ends before the bars is an error.
    let pressed = section.service_state([-2e6, 0.0, 0.0]).unwrap();
    assert!(section.cracks(&pressed, &BOND).unwrap().is_none());
    let thin = Bond {
        depth: 0.04,
        ..BOND
    };
    assert!(section.cracks(&state, &thin).is_err());
}

/// The strip follows the direction of the moment, leaves out holes, and is the whole section
/// without bending.
#[test]
fn crack_strip_of_other_shapes() {
    let near = |a: f64, b: f64| assert!((a - b).abs() <= 1e-9 * b.abs(), "{a} is not {b}");
    // U open toward +z: the strip at +z crosses its two arms.
    let corners = vec![
        [-0.3, -0.2],
        [0.3, -0.2],
        [0.3, 0.2],
        [0.2, 0.2],
        [0.2, -0.1],
        [-0.2, -0.1],
        [-0.2, 0.2],
        [-0.3, 0.2],
    ];
    let bars = [[-0.25, 0.15], [0.25, 0.15], [-0.25, -0.15], [0.25, -0.15]];
    let bars: Vec<_> = bars.map(|[y, z]| Bar { area: 4e-4, y, z }).into();
    let section = cracked(Shape::polygon(corners).unwrap(), bars.clone());
    let state = section.service_state([0.0, 60e3, 0.0]).unwrap();
    let found = section.cracks(&state, &BOND).unwrap().unwrap();
    near(found.ratio, 8e-4 / (2.0 * 0.1 * 0.12));
    // Box stretched along its axis: all its concrete and all its bars.
    let hole = vec![[-0.2, -0.1], [0.2, -0.1], [0.2, 0.1], [-0.2, 0.1]];
    let box_shape = Shape::rectangle(0.4, 0.6).unwrap().with_hole(hole).unwrap();
    let section = cracked(box_shape, bars);
    let mut state = section.service_state([400e3, 0.0, 0.0]).unwrap();
    // Without the curvature that rounding leaves.
    (state.strains[1], state.strains[2]) = (0.0, 0.0);
    let found = section.cracks(&state, &BOND).unwrap().unwrap();
    near(found.ratio, 1.6e-3 / (0.24 - 0.08));
}

const PLAIN: Unconfined = Unconfined {
    strength: 30e6,
    peak_strain: 0.002,
    modulus: 27e9,
};

/// Example and equation 29 of Mander, Priestley, and Park (1988).
#[test]
fn confined_strength_of_the_authors() {
    let ratio = |a: f64, b: f64| PLAIN.confined_strength([a * 1e6, b * 1e6]).unwrap() / 30e6;
    close(ratio(2.7, 5.1), 1.65, 3e-3);
    close(ratio(5.1, 2.7), ratio(2.7, 5.1), 1e-12);
    for l in [0.0, 0.02, 0.1, 0.2, 0.3] {
        let formula = -1.254 + 2.254 * math::sqrt(1.0 + 7.94 * l) - 2.0 * l;
        close(ratio(30.0 * l, 30.0 * l), formula, 1e-4);
    }
    // Pressure in one direction only helps less than its half in both.
    assert!(ratio(0.0, 6.0) > 1.0 && ratio(0.0, 6.0) < ratio(3.0, 3.0));
    assert!(PLAIN.confined_strength([0.0, 9.1e6]).is_err());
}

#[test]
fn hoops_press_on_the_core_by_equilibrium() {
    let hoops = |core| Hoops {
        core,
        spacing: 0.1,
        clear_spacing: 0.09,
        strength: 420e6,
        longitudinal: 3e-3,
    };
    let circle = |spiral| {
        hoops(Core::Circle {
            diameter: 0.4,
            area: 79e-6,
            spiral,
        })
    };
    let core = 1.0 - 3e-3 / (std::f64::consts::PI * 0.04);
    let full = 2.0 * 79e-6 * 420e6 / (0.4 * 0.1);
    let arch = 1.0 - 0.09 / 0.8;
    close(
        circle(true).pressures().unwrap()[0],
        full * arch / core,
        1e-12,
    );
    close(
        circle(false).pressures().unwrap()[1],
        full * arch * arch / core,
        1e-12,
    );
    // 0.5 along y by 0.3 along z, with two legs along y and three along z.
    let found = hoops(Core::Rectangle {
        sides: [0.5, 0.3],
        areas: [158e-6, 237e-6],
        gaps: vec![0.2, 0.2, 0.2, 0.2, 0.25, 0.25],
    });
    let [y, z] = found.pressures().unwrap();
    let share =
        (1.0 - (4.0 * 0.04 + 2.0 * 0.0625) / 6.0 / 0.15) * (1.0 - 0.09 / 1.0) * (1.0 - 0.09 / 0.6)
            / (1.0 - 0.02);
    close(y, share * 158e-6 * 420e6 / (0.1 * 0.3), 1e-12);
    close(z, share * 237e-6 * 420e6 / (0.1 * 0.5), 1e-12);
}

/// Pure compression of a column reads the curve of the core and of the cover.
#[test]
fn a_confined_core_and_its_cover() {
    let pressures = [2.7e6, 5.1e6];
    let strength = PLAIN.confined_strength(pressures).unwrap();
    let peak = 0.002 * (1.0 + 5.0 * (strength / 30e6 - 1.0));
    let column = |strain: f64| {
        let section = Section::new(
            Shape::rectangle(0.4, 0.4).unwrap(),
            PLAIN.cover(0.005).unwrap(),
        )
        .with_region(
            Shape::rectangle(0.3, 0.3).unwrap(),
            PLAIN.confined(pressures, 0.03).unwrap(),
        )
        .unwrap()
        .with_bars(
            Bar::rectangle(0.4, 0.4, 0.07, 2, 2, 1e-9).unwrap(),
            Steel::elastic_plastic(200e9, 420e6).unwrap(),
        )
        .unwrap();
        let limits = StrainLimits {
            crushing: strain,
            uniform: None,
            steel: None,
        };
        let strength = SectionStrength::new(section, limits, Reduction::none()).unwrap();
        -strength.pure_compression()
    };
    // The cover is gone at the peak of the core, and carries all it can at 0.002.
    close(column(peak), 0.09 * strength, 1e-5);
    let r = 27e9 / (27e9 - strength / peak);
    let x = 0.002 / peak;
    let core = strength * x * r / (r - 1.0 + math::powf(x, r));
    close(column(0.002), 0.09 * core + 0.07 * 30e6, 1e-3);
    assert!(PLAIN.confined(pressures, peak * 0.9).is_err());
}

/// Rectangle with bars on one face, by hand with its transformed section.
#[test]
fn mean_state_between_whole_and_cracked() {
    let (b, h, area, y, n) = (0.3, 0.6, 1.5e-3, -0.24, 8.0);
    let e = 25e9;
    let section = Section::new(
        Shape::rectangle(b, h).unwrap(),
        Concrete::linear(e).unwrap(),
    )
    .with_bars(vec![Bar { area, y, z: 0.0 }], Steel::linear(n * e).unwrap())
    .unwrap();
    let stiffening = |persistence, shrinkage| Stiffening {
        tensile_strength: 2.5e6,
        persistence,
        shrinkage,
    };
    let whole = b * h + (n - 1.0) * area;
    let axis = (n - 1.0) * area * y / whole;
    let inertia =
        b * h * h * h / 12.0 + b * h * axis * axis + (n - 1.0) * area * (y - axis) * (y - axis);
    let small = section
        .mean_state([0.0, 0.0, 30e3], &stiffening(1.0, 0.0))
        .unwrap();
    assert_eq!(small.cracked, 0.0);
    close(small.strains[2], 30e3 / (e * inertia), 1e-8);
    // Shrinkage alone: the bar pushes, about the transformed axis.
    let dry = section
        .mean_state([0.0; 3], &stiffening(1.0, 4e-4))
        .unwrap();
    let push = n * e * area * 4e-4;
    close(dry.strains[2], push * (axis - y) / (e * inertia), 1e-8);
    // A larger moment cracks: the share comes from the stress of the lower face.
    let moment = 150e3;
    let force = [0.0, 0.0, moment];
    let cracks = moment * (h / 2.0 + axis) / inertia;
    let share = 1.0 - 0.5 * math::powi(2.5e6 / cracks, 2);
    let mean = section.mean_state(force, &stiffening(0.5, 0.0)).unwrap();
    close(mean.cracked, share, 1e-8);
    let cracked = section.service_state(force).unwrap().strains[2];
    let expected = moment / (e * inertia) * (1.0 - share) + cracked * share;
    close(mean.strains[2], expected, 1e-8);
    // Fully cracked with shrinkage, by strips: the concrete feels the strain it is denied.
    let state = section.mean_state(force, &stiffening(0.0, 4e-4)).unwrap();
    assert_eq!(state.cracked, 1.0);
    let strain = |y: f64| state.strains[0] - state.strains[2] * y;
    let steel = n * e * area * strain(y);
    let (mut axial, mut bending) = (steel, -steel * y);
    let strips = 200_000;
    for i in 0..strips {
        let y = h * ((i as f64 + 0.5) / f64::from(strips) - 0.5);
        let part = (e * (strain(y) + 4e-4)).min(0.0) * b * h / f64::from(strips);
        axial += part;
        bending -= part * y;
    }
    assert!(axial.abs() < 1.0, "{axial}");
    close(bending, moment, 1e-6);
}

/// T-shaped wall: a flange of 2 by 0.3 m on the −y side and a stem of 0.3 m up to y = 3.
fn flanged() -> Section {
    let (a, b) = (1.0, 0.15);
    let outline = vec![
        [0.0, -a],
        [0.3, -a],
        [0.3, -b],
        [3.0, -b],
        [3.0, b],
        [0.3, b],
        [0.3, a],
        [0.0, a],
    ];
    let bars = [
        ([0.15, -0.8], 1e-3),
        ([0.15, 0.8], 1e-3),
        ([2.9, 0.0], 3e-3),
    ];
    let bars = bars.map(|([y, z], area)| Bar { area, y, z });
    Section::new(
        Shape::polygon(outline).unwrap(),
        Concrete::block(25e6, 0.8).unwrap(),
    )
    .with_bars(bars.to_vec(), Steel::elastic_plastic(200e9, 400e6).unwrap())
    .unwrap()
}

/// The stem needs far more depth than the flange for the same axial force.
#[test]
fn compression_depth_of_a_flanged_wall_by_hand() {
    let wall = SectionStrength::new(flanged(), CRUSHING, Reduction::none()).unwrap();
    let axial = -3e6;
    // Stem in compression: its bar is inside the block and yields, and those of the flange
    // yield in tension. 25e6·(0.3·0.8 c − 3e-3) + 3e-3·400e6 − 2e-3·400e6 = 3e6.
    let stem = wall.strength_toward(axial, 0.0).unwrap().unwrap();
    let depth = (3e6 + 0.8e6 - 1.2e6 + 25e6 * 3e-3) / (25e6 * 0.3 * 0.8);
    close(wall.compression_depth(&stem), depth, 1e-10);
    let block = 25e6 * 0.3 * 0.8 * depth;
    let moment = block * (3.0 - 0.4 * depth) + (1.2e6 - 25e6 * 3e-3) * 2.9 - 0.8e6 * 0.15;
    close(stem.force[2], moment, 1e-10);
    // Flange in compression: block 2 m wide, with elastic bars at 0.15 m and tension in the stem.
    let flange = wall
        .strength_toward(axial, std::f64::consts::PI)
        .unwrap()
        .unwrap();
    let c = wall.compression_depth(&flange);
    let stress = (200e9 * 0.003 * (0.15 - c) / c).clamp(-400e6, 400e6);
    let block = if 0.8 * c > 0.15 { 25e6 } else { 0.0 };
    close(
        -25e6 * 2.0 * 0.8 * c + 2e-3 * (stress + block) + 1.2e6,
        axial,
        1e-9,
    );
    assert!(c < 0.2 && depth > 0.4);
    close(wall.height(0.0), 3.0, 1e-14);
    close(wall.height(std::f64::consts::FRAC_PI_2), 2.0, 1e-14);
    assert!(wall.strength_toward(-1e9, 0.0).unwrap().is_none());
}

/// Gross stresses against the forces that a known plane of stresses gives.
#[test]
fn elastic_stresses_of_an_asymmetric_outline() {
    let shape = Shape::polygon(vec![
        [0.0, 0.0],
        [4.0, 0.0],
        [4.0, 0.3],
        [0.3, 0.3],
        [0.3, 2.0],
        [0.0, 2.0],
    ])
    .unwrap();
    // σ = a + b y + c z over two rectangles, summed exactly.
    let [a, b, c] = [-2e6, 0.4e6, -0.7e6];
    let mut force = [0.0; 3];
    for [y0, y1, z0, z1] in [[0.0, 4.0, 0.0, 0.3], [0.0, 0.3, 0.3, 2.0]] {
        let area: f64 = (y1 - y0) * (z1 - z0);
        let (y, z) = ((y0 + y1) / 2.0, (z0 + z1) / 2.0);
        let (yy, zz) = (
            y * y + (y1 - y0) * (y1 - y0) / 12.0,
            z * z + (z1 - z0) * (z1 - z0) / 12.0,
        );
        force[0] += area * (a + b * y + c * z);
        force[1] += area * (a * z + b * y * z + c * zz);
        force[2] -= area * (a * y + b * yy + c * y * z);
    }
    let [least, most] = shape.elastic_stresses(force);
    close(least, a + 2.0 * c, 1e-10);
    close(most, a + 4.0 * b, 1e-10);
}
