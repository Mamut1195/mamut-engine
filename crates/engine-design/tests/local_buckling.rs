//! Local buckling of the steel walls of a composite section. The coefficients come from exact
//! solutions or from a contact problem solved apart, and the strengths from statics by hand or
//! sums over fibers written here. See `provenance/ENG-SEC-015.md`.
use engine_core::math;
use engine_design::section::*;
use engine_design::steel::{Curve, Edge, Elasticity, Plate, PlateField};

const E: f64 = 200e9;
const FY: f64 = 350e6;
const FC: f64 = 40e6;
const NU: f64 = 0.3;
const STEEL: Elasticity = Elasticity {
    e: E,
    g: E / (2.0 * (1.0 + NU)),
};

#[track_caller]
fn near(actual: f64, expected: f64, error: f64) {
    assert!(
        (actual - expected).abs() <= error,
        "{actual} is not {expected}"
    );
}

fn ready(walls: Vec<SlenderWall>) -> SlenderWalls {
    SlenderWalls::new(walls, NU).unwrap()
}

/// Illustrative curve: not that of any code.
fn winter() -> Curve {
    Curve::Winter {
        first: 1.0,
        second: 0.2,
    }
}

/// What it leaves, by its formula.
fn share(slenderness: f64) -> f64 {
    let full = (1.0 + math::sqrt(0.2)) / 2.0;
    if slenderness <= full {
        1.0
    } else {
        (1.0 - 0.2 / slenderness) / slenderness
    }
}

fn coefficient(edges: [Edge; 2], stress: [f64; 2], against: bool) -> f64 {
    let field = PlateField {
        width: 0.4,
        thickness: 0.005,
        edges,
    };
    let stress = stress.map(|s| s * 1e6);
    let found = if against {
        field.buckling_against(STEEL, stress)
    } else {
        let stress = engine_design::steel::PlateStress {
            edges: stress,
            shear: 0.0,
        };
        field.buckling(STEEL, stress, None)
    };
    found.unwrap().unwrap().coefficient
}

/// `π²E/(12(1 − ν²))·(t/b)²`.
fn unit(thickness: f64, width: f64) -> f64 {
    let pi = std::f64::consts::PI;
    pi * pi * E / (12.0 * (1.0 - NU * NU)) * (thickness / width) * (thickness / width)
}

#[test]
fn a_wall_against_concrete_buckles_later() {
    use Edge::{Clamped, Elastic, Free, Simple};
    // Between simple supports the shape across is a sine and the one along has two waves, one
    // three times the other: k = 10/3 + 2. The rest come from the whole contact problem in two
    // dimensions, solved apart with bicubic elements. None is passed.
    for (edges, stress, exact, most) in [
        ([Simple; 2], [1.0, 1.0], 16.0 / 3.0, 0.004),
        ([Simple; 2], [1.0, 0.5], 7.084, 0.007),
        ([Simple; 2], [1.0, 0.0], 10.3256, 0.016),
        ([Simple; 2], [1.0, -0.5], 17.116, 0.06),
        ([Simple; 2], [1.0, -1.0], 29.4755, 0.04),
        ([Clamped; 2], [1.0, 1.0], 9.9847, 0.002),
        ([Clamped; 2], [1.0, 0.5], 13.2525, 0.004),
        ([Clamped; 2], [1.0, 0.0], 19.2140, 0.013),
        ([Clamped; 2], [1.0, -1.0], 52.320, 0.05),
        ([Clamped, Simple], [1.0, 0.0], 16.0715, 0.001),
        ([Clamped, Simple], [1.0, -0.75], 39.414, 0.04),
        ([Simple, Clamped], [1.0, 0.0], 13.1130, 0.023),
        ([Clamped, Free], [1.0, 1.0], 1.7480, 0.001),
        ([Clamped, Free], [1.0, 0.0], 7.8263, 0.002),
        ([Free, Clamped], [1.0, 0.0], 2.1968, 0.007),
        ([Free, Clamped], [1.0, -1.0], 2.9040, 0.009),
    ] {
        let under = 1.0 - coefficient(edges, stress, true) / exact;
        assert!(
            under > -2e-4 && under < most,
            "{edges:?} {stress:?}: {under}"
        );
    }
    for stress in [[1.0, 1.0], [1.0, -0.4], [-2.0, 1.0]] {
        for edges in [[Simple; 2], [Clamped, Simple], [Free, Clamped]] {
            let [one, two] = [true, false].map(|a| coefficient(edges, stress, a));
            assert!(one > 1.05 * two, "{edges:?} {stress:?}");
            let turned = coefficient([edges[1], edges[0]], [stress[1], stress[0]], true);
            near(turned / one, 1.0, 1e-6);
        }
    }
    let between = |k| coefficient([Elastic(k), Simple], [1.0, 0.3], true);
    let clamped = coefficient([Clamped, Simple], [1.0, 0.3], true);
    near(
        between(0.0) / coefficient([Simple; 2], [1.0, 0.3], true),
        1.0,
        1e-9,
    );
    near(between(1e12) / clamped, 1.0, 1e-6);
    // A wall with a free edge and a hinge only turns, and concrete does not stop that.
    let turning = [true, false].map(|a| coefficient([Simple, Free], [1.0, 1.0], a));
    near(turning[0] / turning[1], 1.0, 0.0125);
}

/// Rectangle between two values of y and two of z.
fn block([y0, y1]: [f64; 2], [z0, z1]: [f64; 2]) -> Vec<[f64; 2]> {
    vec![[y0, z0], [y1, z0], [y1, z1], [y0, z1]]
}

fn flat(from: [f64; 2], to: [f64; 2], thickness: f64, edges: [Edge; 2]) -> SlenderWall {
    SlenderWall {
        form: WallForm::Flat {
            plate: Plate {
                from,
                to,
                thickness,
            },
            edges,
            near_share: 0.4,
        },
        against: true,
        curve: winter(),
    }
}

/// Filled tube with a core of `height` along y and `width` along z: thickness of the walls at
/// +y and −y, and of both others.
struct Tube {
    height: f64,
    width: f64,
    thickness: [f64; 3],
}

impl Tube {
    fn shape(&self) -> Shape {
        let (y, z) = (self.height / 2.0, self.width / 2.0);
        let [up, down, side] = self.thickness;
        Shape::polygon(block([-y - down, y + up], [-z - side, z + side]))
            .unwrap()
            .with_hole(block([-y, y], [-z, z]))
            .unwrap()
    }

    /// Up, down, right, and left, clear between the others.
    fn walls(&self) -> Vec<SlenderWall> {
        let (y, z) = (self.height / 2.0, self.width / 2.0);
        let [up, down, side] = self.thickness;
        let held = [Edge::Clamped; 2];
        let (high, low, out) = (y + up / 2.0, -y - down / 2.0, z + side / 2.0);
        vec![
            flat([high, -z], [high, z], up, held),
            flat([low, z], [low, -z], down, held),
            flat([-y, out], [y, out], side, held),
            flat([y, -out], [-y, -out], side, held),
        ]
    }

    fn section(&self, slender: bool) -> SectionStrength {
        let steel = Steel::elastic_plastic(E, FY).unwrap();
        let core = Shape::rectangle(self.width, self.height).unwrap();
        let mut section = Section::new(core, Concrete::parabola(FC, 0.002, 2.0).unwrap())
            .with_profile(self.shape(), &steel, [0.0; 3])
            .unwrap();
        if slender {
            section = section.with_slender_walls(&ready(self.walls())).unwrap();
        }
        SectionStrength::new(section, limits(), Reduction::none()).unwrap()
    }
}

fn limits() -> StrainLimits {
    StrainLimits {
        crushing: 0.0035,
        uniform: None,
        steel: None,
    }
}

#[test]
fn a_filled_tube_in_compression_by_hand_at_both_sides_of_the_limit() {
    let k = coefficient([Edge::Clamped; 2], [1.0, 1.0], true);
    // The first one is stocky, and the second one loses a different part of each wall.
    for (tube, slender) in [
        (
            Tube {
                height: 0.3,
                width: 0.2,
                thickness: [0.008, 0.007, 0.0095],
            },
            false,
        ),
        (
            Tube {
                height: 0.6,
                width: 0.45,
                thickness: [0.006, 0.0045, 0.005],
            },
            true,
        ),
    ] {
        let Tube {
            height,
            width,
            thickness: [up, down, side],
        } = tube;
        let widths = [(width, up), (width, down), (height, side)];
        let works = widths.map(|(b, t)| share(math::sqrt(FY / (k * unit(t, b)))));
        assert_eq!(works.iter().all(|s| *s < 0.95), slender, "{works:?}");
        assert_eq!(works.iter().all(|s| *s == 1.0), !slender, "{works:?}");
        let strength = tube.section(true);
        let last = strength.curve(0.0, 2).unwrap()[1];
        let whole = tube.section(false).curve(0.0, 2).unwrap()[1];
        let lost = [0, 1, 2].map(|i| (1.0 - works[i]) * widths[i].0 * widths[i].1 * FY);
        let steel = tube.shape().properties().area * FY;
        let axial = -(FC * height * width + steel - lost[0] - lost[1] - 2.0 * lost[2]);
        near(last.force[0] / axial, 1.0, 1e-12);
        // Mz = −∫yσ dA, and what is lost was pushing.
        let arms = [(height + up) / 2.0, -(height + down) / 2.0];
        let moment = whole.force[2] - lost[0] * arms[0] - lost[1] * arms[1];
        near(last.force[2], moment, 1e-9 * axial.abs());
        near(last.force[1], 0.0, 1e-9 * axial.abs());
        near(strength.pure_compression() / axial, 1.0, 1e-12);
        let found = strength.walls(&last);
        assert_eq!(found.len(), 4);
        for (check, i) in found.iter().zip([0, 1, 2, 2]) {
            near(check.share, works[i], 1e-9);
            near(check.stress, FY, 1e-3);
        }
        if !slender {
            let demand = [-0.4 * axial.abs(), 6e4, -9e4];
            let [a, b] = [&strength, &tube.section(false)].map(|s| s.utilization(demand).unwrap());
            assert_eq!(a, b);
        }
    }
}

/// Stress of the steel, tension positive.
fn stress(strain: f64) -> f64 {
    (E * strain).clamp(-FY, FY)
}

fn strain([e0, ky, kz]: [f64; 3], [y, z]: [f64; 2]) -> f64 {
    e0 + ky * z - kz * y
}

/// Forces of a flat plate between two shares of its length, by fibers.
fn plate(plate: &Plate, [a, b]: [f64; 2], plane: [f64; 3]) -> [f64; 3] {
    let d = [0, 1].map(|i| plate.to[i] - plate.from[i]);
    let length = math::hypot(d[0], d[1]);
    let normal = [-d[1] / length, d[0] / length];
    let (n, m) = (4000, 8);
    let mut sum = [0.0; 3];
    for i in 0..n {
        let s = a + (b - a) * (f64::from(i) + 0.5) / f64::from(n);
        for j in 0..m {
            let out = plate.thickness * ((f64::from(j) + 0.5) / f64::from(m) - 0.5);
            let p = [0, 1].map(|i| plate.from[i] + s * d[i] + out * normal[i]);
            let area = length * (b - a) / f64::from(n) * plate.thickness / f64::from(m);
            let force = stress(strain(plane, p)) * area;
            sum = [sum[0] + force, sum[1] + force * p[1], sum[2] - force * p[0]];
        }
    }
    sum
}

/// What each wall loses in a plane of strains, with the coefficient of its own stresses, and
/// the least share.
fn lost(walls: &[SlenderWall], plane: [f64; 3]) -> ([f64; 3], f64) {
    let (mut sum, mut least) = ([0.0; 3], 1.0_f64);
    for wall in walls {
        let WallForm::Flat {
            plate: p,
            edges,
            near_share,
        } = wall.form
        else {
            unreachable!()
        };
        let ends = [p.from, p.to].map(|p| -strain(plane, p));
        let pushed = ends.map(|e| -stress(-e));
        let most = pushed[0].max(pushed[1]);
        // With almost all of it in tension its coefficient is over 800, and it all works.
        if most <= 0.1 * pushed[0].abs().max(pushed[1].abs()) {
            continue;
        }
        let length = math::hypot(p.to[0] - p.from[0], p.to[1] - p.from[1]);
        let k = coefficient(edges, pushed.map(|s| s / most), wall.against);
        let works = share(math::sqrt(most / (k * unit(p.thickness, length))));
        least = least.min(works);
        // From the most compressed end.
        let turned = ends[1] > ends[0];
        let [near, far] = if turned { [ends[1], ends[0]] } else { ends };
        let zone = if far < 0.0 { near / (near - far) } else { 1.0 };
        let same = (pushed[0].min(pushed[1]) / most).max(0.0);
        let first = if edges[usize::from(!turned)] == Edge::Free {
            1.0
        } else if edges[usize::from(turned)] == Edge::Free {
            0.0
        } else {
            0.5 + (near_share - 0.5) * (1.0 - same)
        };
        let gap = [first * works * zone, zone - (1.0 - first) * works * zone];
        let gap = if turned {
            [1.0 - gap[1], 1.0 - gap[0]]
        } else {
            gap
        };
        let own = plate(&p, gap, plane);
        sum = [0, 1, 2].map(|i| sum[i] + own[i]);
    }
    (sum, least)
}

#[test]
fn a_slender_tube_bent_about_any_axis_matches_fibers() {
    let tube = Tube {
        height: 0.6,
        width: 0.45,
        thickness: [0.006, 0.0045, 0.005],
    };
    let (strength, whole) = (tube.section(true), tube.section(false));
    let scale = strength.pure_compression().abs();
    for demand in [
        [-6e6, 5e5, 9e5],
        [-9e6, -4e5, 3e5],
        [-2e6, 3e5, -8e5],
        [0.0, -6e5, -5e5],
        [-4e6, 0.0, 7e5],
        [-4e6, 0.0, -7e5],
        [1e6, 4e5, 0.0],
    ] {
        let point = strength.strength_along(demand).unwrap().unwrap();
        let (less, least) = lost(&tube.walls(), point.strains);
        assert!(least < 0.9, "{demand:?}");
        // The section without buckling in the same strains, less what is lost.
        let turned = whole.curve(point.angle, 20_001).unwrap();
        let same = turned
            .windows(2)
            .find(|w| {
                (w[0].bar_strain - point.bar_strain) * (w[1].bar_strain - point.bar_strain) <= 0.0
            })
            .unwrap();
        let along =
            (point.bar_strain - same[0].bar_strain) / (same[1].bar_strain - same[0].bar_strain);
        for (i, less) in less.iter().enumerate() {
            let before = same[0].force[i] + along * (same[1].force[i] - same[0].force[i]);
            near(point.force[i] / scale, (before - less) / scale, 2e-4);
        }
        let found = strength.walls(&point);
        let governs = found.iter().map(|w| w.share).fold(1.0, f64::min);
        near(governs, least, 2e-4);
    }
    // The same about an axis of symmetry, with the compression on either side.
    for axial in [-1e6, -5e6] {
        let [a, b] = [1.0, -1.0].map(|s| {
            let p = strength.moment_strength(axial, [s, 0.0]).unwrap();
            p.unwrap().force
        });
        near(a[1] / b[1], -1.0, 1e-9);
        assert!(
            a[1] < 0.99
                * whole
                    .moment_strength(axial, [1.0, 0.0])
                    .unwrap()
                    .unwrap()
                    .force[1]
        );
    }
}

#[test]
fn a_composite_beam_loses_its_slender_flange_and_web_with_partial_connection() {
    // Slab of 1.6 x 0.12 m above unequal flanges; y up from the bottom of the slab.
    let slab = Shape::polygon(block([0.0, 0.12], [-0.8, 0.8])).unwrap();
    let (top, web, bottom) = ([0.3, 0.009], [0.6, 0.006], [0.26, 0.016]);
    let (y1, y2) = (-top[1], -top[1] - web[0]);
    let beam = Shape::polygon(vec![
        [0.0, -top[0] / 2.0],
        [0.0, top[0] / 2.0],
        [y1, top[0] / 2.0],
        [y1, web[1] / 2.0],
        [y2, web[1] / 2.0],
        [y2, bottom[0] / 2.0],
        [y2 - bottom[1], bottom[0] / 2.0],
        [y2 - bottom[1], -bottom[0] / 2.0],
        [y2, -bottom[0] / 2.0],
        [y2, -web[1] / 2.0],
        [y1, -web[1] / 2.0],
        [y1, -top[0] / 2.0],
    ])
    .unwrap();
    let outstand = |y: f64, side: f64, [b, t]: [f64; 2], against| SlenderWall {
        against,
        ..flat(
            [y, side * web[1] / 2.0],
            [y, side * b / 2.0],
            t,
            [Edge::Simple, Edge::Free],
        )
    };
    let walls = vec![
        outstand(y1 / 2.0, 1.0, top, true),
        outstand(y1 / 2.0, -1.0, top, true),
        SlenderWall {
            against: false,
            ..flat([y1, 0.0], [y2, 0.0], web[1], [Edge::Simple; 2])
        },
        outstand(y2 - bottom[1] / 2.0, 1.0, bottom, false),
        outstand(y2 - bottom[1] / 2.0, -1.0, bottom, false),
    ];
    let plates = [
        ([y1 / 2.0, -0.15], [y1 / 2.0, 0.15], top[1]),
        ([y1, 0.0], [y2, 0.0], web[1]),
        ([y2 - 0.008, -0.13], [y2 - 0.008, 0.13], bottom[1]),
    ]
    .map(|(from, to, thickness)| Plate {
        from,
        to,
        thickness,
    });
    let steel = |own: [f64; 3]| {
        let (less, _) = lost(&walls, own);
        let parts = plates.iter().map(|p| plate(p, [0.0, 1.0], own));
        parts.fold(less.map(|v| -v), |s, p| [0, 1, 2].map(|i| s[i] + p[i]))
    };
    let squash = beam.properties().area * FY;
    // The flange under the slab, nothing with the neutral axis in it, and the web.
    for (connection, sign, slender) in [
        (0.35 * squash, 1.0, Some(0)),
        (0.7 * squash, 1.0, None),
        (0.7 * squash, -1.0, Some(2)),
    ] {
        let section = Section::new(slab.clone(), Concrete::parabola(30e6, 0.002, 2.0).unwrap())
            .with_profile(
                beam.clone(),
                &Steel::elastic_plastic(E, FY).unwrap(),
                [0.0; 3],
            )
            .unwrap()
            .with_connection(connection)
            .unwrap()
            .with_slender_walls(&ready(walls.clone()))
            .unwrap();
        let strength = SectionStrength::new(section, limits(), Reduction::none()).unwrap();
        // Mz = −∫yσ dA is positive with the slab compressed.
        let point = strength.strength_along([0.0, 0.0, sign]).unwrap().unwrap();
        let own = point.strains;
        // Slip that leaves in the profile what the slab gives back, by bisection.
        let axial = if sign > 0.0 { connection } else { 0.0 };
        let (mut low, mut high) = (-0.05, 0.05);
        for _ in 0..50 {
            let middle = (low + high) / 2.0;
            if steel([own[0] + middle, own[1], own[2]])[0] < axial {
                low = middle;
            } else {
                high = middle;
            }
        }
        let mut expected = steel([own[0] + low, own[1], own[2]])[2];
        if sign > 0.0 {
            // Compression of the slab: depth of the neutral axis, by fibers.
            let n = 200_000;
            for i in 0..n {
                let y = 0.12 * (f64::from(i) + 0.5) / f64::from(n);
                let e = -strain(own, [y, 0.0]);
                let left = (1.0 - e / 0.002).clamp(0.0, 1.0);
                expected += y * 30e6 * (1.0 - left * left) * 1.6 * 0.12 / f64::from(n);
            }
        }
        near(point.force[2] / expected, 1.0, 3e-4);
        let checks = strength.walls(&point);
        let governs = checks.iter().min_by(|a, b| a.share.total_cmp(&b.share));
        let governs = governs.unwrap();
        let wall = governs.place[1];
        assert_eq!(
            (governs.share < 0.95).then_some(wall),
            slender,
            "{checks:?}"
        );
    }
}

#[test]
fn a_round_tube_by_hand() {
    let (radius, thickness) = (0.5, 0.004);
    let outer = Shape::circle(2.0 * radius + thickness).unwrap();
    let core = Shape::circle(2.0 * radius - thickness).unwrap();
    let step = std::f64::consts::PI / 32.0;
    // The polygon of 64 sides of the same area, as the core.
    let inner = (radius - thickness / 2.0) * math::sqrt(step / math::sin(step));
    let hole = (0..64).map(|i| {
        let angle = (f64::from(i) + 0.5) * step;
        [inner * math::cos(angle), inner * math::sin(angle)]
    });
    let tube = outer.with_hole(hole.collect()).unwrap();
    let area = tube.properties().area;
    let classic = E * thickness / radius / math::sqrt(3.0 * (1.0 - NU * NU));
    for against in [true, false] {
        let wall = SlenderWall {
            form: WallForm::Round {
                center: [0.0; 2],
                radius,
                thickness,
            },
            against,
            curve: Curve::Points(vec![(0.2, 1.0), (0.8, 0.4)]),
        };
        let section = Section::new(core.clone(), Concrete::parabola(FC, 0.002, 2.0).unwrap())
            .with_profile(
                tube.clone(),
                &Steel::elastic_plastic(E, FY).unwrap(),
                [0.0; 3],
            )
            .unwrap()
            .with_slender_walls(&ready(vec![wall]))
            .unwrap();
        let strength = SectionStrength::new(section, limits(), Reduction::none()).unwrap();
        // Waves a and 3a against the concrete: 10/3 √(Dc), and 2 √(Dc) without it.
        let critical = if against {
            5.0 / 3.0 * classic
        } else {
            classic
        };
        let works = 1.0 - (math::sqrt(FY / critical) - 0.2);
        let axial = -(FC * core.properties().area + works * FY * area);
        near(strength.pure_compression() / axial, 1.0, 1e-9);
        // In tension nothing buckles.
        near(strength.pure_tension() / (FY * area), 1.0, 1e-9);
        assert!(strength
            .walls(&strength.curve(0.3, 2).unwrap()[0])
            .is_empty());
    }
}

#[test]
fn service_counts_the_walls_whole_and_says_which_would_buckle() {
    let tube = Tube {
        height: 0.6,
        width: 0.45,
        thickness: [0.006, 0.0045, 0.005],
    };
    let core = Shape::rectangle(tube.width, tube.height).unwrap();
    let plain = Section::new(core, Concrete::linear(32e9).unwrap())
        .with_profile(tube.shape(), &Steel::linear(E).unwrap(), [0.0; 3])
        .unwrap();
    let section = plain
        .clone()
        .with_slender_walls(&ready(tube.walls()))
        .unwrap();
    let force = [-6e6, 1e5, 4e5];
    let (state, whole) = (
        section.service_state(force).unwrap(),
        plain.service_state(force).unwrap(),
    );
    assert_eq!(state.strains, whole.strains);
    assert!(whole.walls.is_empty());
    for (check, wall) in state.walls.iter().zip(tube.walls()) {
        let WallForm::Flat { plate, edges, .. } = wall.form else {
            unreachable!()
        };
        let ends = [plate.from, plate.to].map(|p| -E * strain(state.strains, p));
        let most = ends[0].max(ends[1]);
        near(check.stress / most, 1.0, 1e-9);
        let k = coefficient(edges, ends.map(|e| e / most), true);
        near(check.coefficient / k, 1.0, 1e-3);
        let length = math::hypot(plate.to[0] - plate.from[0], plate.to[1] - plate.from[1]);
        near(
            check.critical / (k * unit(plate.thickness, length)),
            1.0,
            1e-3,
        );
    }
}

#[test]
fn walls_that_are_not_of_the_profile_are_rejected() {
    let tube = Tube {
        height: 0.6,
        width: 0.45,
        thickness: [0.006, 0.0045, 0.005],
    };
    let core = Shape::rectangle(tube.width, tube.height).unwrap();
    let plain = Section::new(core, Concrete::linear(32e9).unwrap());
    let walls = tube.walls();
    assert!(plain
        .clone()
        .with_slender_walls(&ready(walls.clone()))
        .is_err());
    let section = plain
        .with_profile(tube.shape(), &Steel::linear(E).unwrap(), [0.0; 3])
        .unwrap();
    let held = [Edge::Clamped; 2];
    // Beyond the clear part, and thicker.
    for wall in [
        flat([0.303, -0.3], [0.303, 0.3], 0.006, held),
        flat([0.303, -0.2], [0.303, 0.2], 0.008, held),
    ] {
        let walls = ready(vec![wall]);
        assert!(section.clone().with_slender_walls(&walls).is_err());
    }
    assert!(section.with_slender_walls(&ready(walls.clone())).is_ok());
    for edges in [[Edge::Free; 2], [Edge::Elastic(1e5), Edge::Clamped]] {
        let wall = flat([0.303, -0.2], [0.303, 0.2], 0.006, edges);
        assert!(SlenderWalls::new(vec![wall], NU).is_err());
    }
    assert!(SlenderWalls::new(walls, 0.6).is_err());
}
