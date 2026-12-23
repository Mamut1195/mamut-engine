//! Section strength against published values, closed forms, and an independent sum.
use engine_core::math;
use engine_design::section::*;

fn close(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected} within {relative}"
    );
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
    let column = SectionStrength::new(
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
        SectionStrength::new(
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
    SectionStrength::new(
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
            &mut section.bars().iter().map(|b| [b.y, b.z]),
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
        for bar in section.bars() {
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
    let section = SectionStrength::new(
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
        SectionStrength::new(shape(), bars(), concrete, steel, CRUSHING, reduction).unwrap()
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
        SectionStrength::new(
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
