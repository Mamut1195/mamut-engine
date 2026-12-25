//! Strength of steel sections and members against closed forms, sums of fibers, and hand
//! calculations.
use engine_core::math;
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

fn plate() -> Profile {
    let strip = Plate {
        from: [-0.1, 0.0],
        to: [0.1, 0.0],
        thickness: 0.02,
    };
    Profile::plates(&[strip]).unwrap()
}

/// Rectangle: `m = 1 − n²` about one axis, and `m₁ + ¾m₂² = 1` about both while the neutral
/// axis cuts two opposite sides. Thin tube: `m = cos(πn/2)`.
#[test]
fn plastic_strength_in_closed_form() {
    let strip = PlasticSection::new(&plate(), FY).unwrap();
    let axial = 0.2 * 0.02 * FY;
    let moments = [0.2 * 0.02 * 0.02 / 4.0 * FY, 0.02 * 0.04 / 4.0 * FY];
    close(strip.axial_strength(), axial, 1e-12);
    for n in [-0.9, -0.3, 0.0, 0.5] {
        for (k, direction) in [[1.0, 0.0], [0.0, -1.0]].into_iter().enumerate() {
            let found = strip.moment_strength(n * axial, direction).unwrap();
            close(found.unwrap(), moments[k] * (1.0 - n * n), 1e-9);
            let demand = [
                n * axial,
                direction[0] * moments[0] * (1.0 - n * n),
                direction[1] * moments[1] * (1.0 - n * n),
            ];
            close(strip.load_factor(demand).unwrap(), 1.0, 1e-9);
        }
    }
    assert_eq!(
        strip.moment_strength(1.01 * axial, [1.0, 0.0]).unwrap(),
        None
    );
    let m = 0.5;
    let both = [0.0, m * moments[0], (1.0 - 0.75 * m * m) * moments[1]];
    close(strip.load_factor(both).unwrap(), 1.0, 1e-9);

    let tube = PlasticSection::new(&Profile::tube(0.2, 0.001).unwrap(), FY).unwrap();
    let bend = tube.moment_strength(0.0, [0.6, 0.8]).unwrap().unwrap();
    close(
        bend,
        (math::powi(0.2, 3) - math::powi(0.198, 3)) / 6.0 * FY,
        2e-3,
    );
    let n = 0.4;
    let found = tube.moment_strength(n * tube.axial_strength(), [0.6, 0.8]);
    close(
        found.unwrap().unwrap(),
        bend * math::cos(PI * n / 2.0),
        2e-3,
    );
}

/// Any neutral axis gives a point of the surface: the forces of thousands of fibers, some in
/// tension and the rest in compression, have a load factor of one.
#[test]
fn plastic_surface_against_fibers() {
    let (h, b, t) = (0.12, 0.08, 0.01);
    let angle = Profile::angle(h, b, t, 0.0).unwrap();
    let section = PlasticSection::new(&angle, FY).unwrap();
    let center = angle.properties().gross.centroid;
    let step = 2.5e-4;
    let mut fibers = Vec::new();
    for i in 0..480 {
        for j in 0..320 {
            let (y, z) = ((f64::from(i) + 0.5) * step, (f64::from(j) + 0.5) * step);
            if y < t || z < t {
                fibers.push([y - center[0], z - center[1]]);
            }
        }
    }
    for i in 0..24 {
        let turn = 0.13 + f64::from(i) * PI / 12.0;
        let slope = [math::cos(turn), math::sin(turn)];
        for offset in [-0.03, 0.0, 0.004, 0.025] {
            let mut force = [0.0; 3];
            for [y, z] in &fibers {
                let stress = FY * (offset + slope[0] * y + slope[1] * z).signum();
                for (sum, arm) in force.iter_mut().zip([1.0, *z, -y]) {
                    *sum += stress * arm * step * step;
                }
            }
            close(section.load_factor(force).unwrap(), 1.0, 3e-3);
            // The same with the axial force fixed.
            let moment = math::hypot(force[1], force[2]);
            let found = section.moment_strength(force[0], [force[1], force[2]]);
            let axis = section.moment_strength(0.0, [force[1], force[2]]);
            let error = found.unwrap().unwrap() - moment;
            assert!(error.abs() < 5e-3 * axis.unwrap().unwrap(), "{error}");
        }
    }
}

/// Shear takes the web of an I, `Z_w·√(1 − v²)`, and leaves the flanges.
#[test]
fn shear_and_torsion_take_part_of_the_yield_stress() {
    let shear_yield = FY / math::sqrt(3.0);
    let section = PlasticSection::new(&i_section(), FY).unwrap();
    let web = 0.385 * 0.009 * shear_yield;
    close(section.shear_strength([-1.0, 0.0]).unwrap(), web, 1e-9);
    let flanges = 2.0 * 0.2 * 0.015 * shear_yield;
    close(section.shear_strength([0.0, 1.0]).unwrap(), flanges, 1e-9);
    let (zf, zw) = (0.2 * 0.015 * 0.385, 0.009 * 0.37 * 0.37 / 4.0);
    let v = 0.8;
    let left = |v: f64| FY * (zf + zw * math::sqrt(1.0 - v * v));
    let shear = Shear {
        y: v * web,
        ..Shear::default()
    };
    let reduced = section.with_shear(shear).unwrap().unwrap();
    let found = reduced.moment_strength(0.0, [0.0, 1.0]).unwrap().unwrap();
    close(found, left(v), 1e-9);
    // Growing together, the same point is at one.
    let demand = [0.0, 0.0, left(v)];
    close(section.utilization(demand, shear).unwrap(), 1.0, 1e-8);
    let more = Shear {
        y: 1.01 * web,
        ..Shear::default()
    };
    assert!(section.with_shear(more).unwrap().is_none());
    close(section.utilization([0.0; 3], more).unwrap(), 1.01, 1e-8);
    // Torsion of an open profile: the sand heap of each plate.
    let heap = |b: f64, t: f64| t * t * (b / 2.0 - t / 6.0);
    let torsion = section.torsion_strength() / shear_yield;
    let apart = 2.0 * heap(0.2, 0.015) + heap(0.37, 0.009);
    close(torsion, apart, 3e-3);

    // A box carries a constant flow, and its thinnest wall decides.
    let walls = Profile::box_section(0.3, 0.2, 0.006, 0.012).unwrap();
    let closed = PlasticSection::new(&walls, FY).unwrap();
    let flow = 2.0 * 0.288 * 0.194 * 0.006 * shear_yield;
    close(closed.torsion_strength(), flow, 1e-9);
    // Shear and torsion add in one web and cancel in the other.
    let force = 0.5 * closed.shear_strength([1.0, 0.0]).unwrap();
    let both = |torsion: f64| Shear {
        y: force,
        torsion,
        ..Shear::default()
    };
    assert!(closed.with_shear(both(0.499 * flow)).unwrap().is_some());
    assert!(closed.with_shear(both(0.501 * flow)).unwrap().is_none());
    // Tube: 2/π of its area in shear.
    let ring = Profile::tube(0.2, 0.002).unwrap();
    let tube = PlasticSection::new(&ring, FY).unwrap();
    let share =
        tube.shear_strength([0.3, 0.7]).unwrap() / shear_yield / ring.properties().gross.area;
    close(share, 2.0 / PI, 5e-3);
    assert!(share < 2.0 / PI);
    // Nothing carries shear across a single plate.
    let across = Shear {
        z: 1.0,
        ..Shear::default()
    };
    let strip = PlasticSection::new(&plate(), FY).unwrap();
    assert!(strip.utilization([1.0, 0.0, 0.0], across).is_err());
}

/// Every demand has an answer, and it is on the surface.
#[test]
fn utilization_with_six_forces() {
    let channel = Flange {
        width: 0.09,
        thickness: 0.013,
    };
    let profiles = [
        i_section(),
        Profile::channel(0.2, channel, 0.0085, 0.0).unwrap(),
        Profile::angle(0.12, 0.08, 0.01, 0.0).unwrap(),
        Profile::box_section(0.3, 0.2, 0.006, 0.012).unwrap(),
    ];
    for profile in &profiles {
        let section = PlasticSection::new(profile, FY).unwrap();
        let axial = section.axial_strength();
        let my = section.moment_strength(0.0, [1.0, 0.0]).unwrap().unwrap();
        let mz = section.moment_strength(0.0, [0.0, 1.0]).unwrap().unwrap();
        let sideways = [[1.0, 0.0], [0.0, 1.0]].map(|d| section.shear_strength(d).unwrap());
        for i in 0..13 {
            let part = |k: i32| f64::from((i * k * 7 + 5 * k) % 13 - 6) / 6.0;
            let forces = [part(1) * axial, part(2) * my, part(3) * mz];
            let shear = Shear {
                y: 0.5 * part(4) * sideways[0],
                z: 0.5 * part(5) * sideways[1],
                torsion: 0.5 * part(6) * section.torsion_strength(),
            };
            let ratio = section.utilization(forces, shear).unwrap();
            let apart = 1.0 / section.load_factor(forces).unwrap();
            assert!(ratio >= apart * (1.0 - 1e-9));
            let scaled = Shear {
                y: shear.y / ratio,
                z: shear.z / ratio,
                torsion: shear.torsion / ratio,
            };
            // On the surface: inside it here, and not a little beyond.
            let left = section.with_shear(scaled).unwrap().unwrap();
            let factor = left.load_factor(forces).unwrap();
            assert!(factor * ratio >= 1.0 - 1e-6);
            let more = Shear {
                y: scaled.y * 1.0001,
                z: scaled.z * 1.0001,
                torsion: scaled.torsion * 1.0001,
            };
            let beyond = section.with_shear(more).unwrap();
            assert!(beyond.is_none_or(|s| s.load_factor(forces).unwrap() * ratio < 1.0001));
        }
    }
}

/// Two invented codes on the same column and beam. The first reduces the strength of the
/// member, with an exponential curve and lines; the second reduces the material, with the
/// curve of a bowed bar and a sum of powers.
#[test]
fn two_unlike_codes_fit() {
    let profile = i_section();
    let p = profile.properties();
    let lengths = Lengths {
        strong: 5.0,
        weak: 2.5,
        torsion: 2.5,
    };
    let buckling = column_buckling(STEEL, p, lengths).unwrap().critical;
    let yielding = p.gross.area * FY;
    let lateral = LateralBuckling::uniform(2.5, true)
        .critical_moment(STEEL, p)
        .unwrap();
    let plastic = p.plastic[0] * FY;

    let by_member = Safety {
        strength: 0.87,
        ..Safety::none()
    };
    let curve = Curve::Exponential {
        base: 0.7,
        limit: 1.4,
        elastic: 0.8,
    };
    let column = member_strength(yielding, buckling, &curve, by_member).unwrap();
    let square = yielding / buckling;
    close(
        column.strength,
        0.87 * math::powf(0.7, square) * yielding,
        1e-12,
    );
    let limits = Compactness {
        plastic: 8.0,
        elastic: 20.0,
        gradual: true,
    };
    // Outstand over thickness, 95.5/15; a section halfway between both limits; a slender one.
    let elastic = p.elastic[0][0] * FY;
    let outstand = profile.flats()[0].width() / 0.015;
    assert_eq!(
        limits.moment(outstand, plastic, elastic).unwrap(),
        Some(plastic)
    );
    let middle = limits.moment(14.0, plastic, elastic).unwrap().unwrap();
    close(middle, (plastic + elastic) / 2.0, 1e-12);
    assert_eq!(limits.moment(20.1, plastic, elastic).unwrap(), None);
    let beam = member_strength(plastic, lateral, &curve, by_member).unwrap();
    let lines = [
        Interaction {
            axial: [0.3, f64::INFINITY],
            coefficients: [1.0, 0.8, 0.8],
            exponents: [1.0; 3],
        },
        Interaction {
            axial: [0.0, 0.3],
            coefficients: [0.5, 1.0, 1.0],
            exponents: [1.0; 3],
        },
    ];
    let (axial, moment) = (0.4 * column.strength, 0.3 * beam.strength);
    let ratios = [axial / column.strength, moment / beam.strength, 0.1];
    close(interaction(ratios, &lines).unwrap(), 0.4 + 0.8 * 0.4, 1e-12);
    close(interaction([-0.2, 0.3, 0.1], &lines).unwrap(), 0.5, 1e-12);

    let by_material = Safety {
        yield_stress: 1.0 / 1.25,
        stiffness: 1.0 / 1.1,
        strength: 1.0,
    };
    let bowed = Curve::Perry {
        imperfection: 0.4,
        plateau: 0.15,
        weight: 1.0,
    };
    let column = member_strength(yielding, buckling, &bowed, by_material).unwrap();
    let slenderness = math::sqrt(square / 1.25 * 1.1);
    close(column.slenderness, slenderness, 1e-12);
    // The definition of the curve: the bowed bar yields at its worst fiber.
    let (x, bow) = (column.reduction, 0.4 * (slenderness - 0.15));
    let load = x * slenderness * slenderness;
    close(x + x * bow / (1.0 - load), 1.0, 1e-9);
    close(column.strength, x * yielding / 1.25, 1e-12);
    let powers = [Interaction {
        axial: [0.0, 1.0],
        coefficients: [1.0; 3],
        exponents: [2.0, 2.0, 1.0],
    }];
    close(interaction([0.5, -0.6, 0.2], &powers).unwrap(), 0.81, 1e-12);
    assert!(interaction([1.2, 0.0, 0.0], &powers).is_err());
}

#[test]
fn curves_and_their_limits() {
    let winter = Curve::Winter {
        first: 1.0,
        second: 0.22,
    };
    let start = 0.5 + math::sqrt(0.25 - 0.22);
    assert_eq!(winter.reduction(start - 1e-6).unwrap(), 1.0);
    assert!(winter.reduction(start + 1e-3).unwrap() < 1.0);
    close(winter.reduction(2.0).unwrap(), 0.445, 1e-12);
    // It never gives more to a wider wall, even when it does not reach one.
    let low = Curve::Winter {
        first: 0.8,
        second: 0.3,
    };
    let values: Vec<_> = (0..60)
        .map(|i| low.reduction(f64::from(i) / 20.0).unwrap())
        .collect();
    assert!(values.windows(2).all(|w| w[1] <= w[0] + 1e-15) && values[59] > 0.0);
    let points = Curve::Points(vec![(0.2, 1.0), (1.0, 0.6)]);
    close(points.reduction(0.6).unwrap(), 0.8, 1e-12);
    close(points.reduction(3.0).unwrap(), 0.6, 1e-12);
    let wrong = Curve::Points(vec![(1.0, 0.6), (0.2, 1.0)]);
    assert_eq!(wrong.reduction(0.5).unwrap_err().code, "ENG-E-0010");
    assert_eq!(winter.reduction(f64::NAN).unwrap_err().code, "ENG-E-0008");
    close(amplification(0.85, 2e5, 1e6).unwrap(), 0.85 / 0.8, 1e-12);
    assert_eq!(amplification(1.0, 1e6, 1e6).unwrap_err().code, "ENG-E-0007");
}

/// A box in uniform compression, by hand, and a channel in bending whose result holds itself:
/// with its own neutral axis, each wall loses what its own stress says.
#[test]
fn effective_sections() {
    let curve = Curve::Winter {
        first: 1.0,
        second: 0.2,
    };
    let width = EffectiveWidth {
        curve: &curve,
        outstand: &curve,
        near_share: 0.4,
    };
    let (h, b, web, flange) = (0.4, 0.3, 0.005, 0.006);
    let profile = Profile::box_section(h, b, web, flange).unwrap();
    let push = [-1.0, 0.0, 0.0];
    let found = effective_section(&profile, &profile.flats(), STEEL, FY, push, width).unwrap();
    let works = |clear: f64, t: f64| {
        let unit = PI * PI * STEEL.e / (12.0 * 0.91) * (t / clear) * (t / clear);
        let x = math::sqrt(FY / (4.0 * unit));
        (1.0 - 0.2 / x) / x * clear * t
    };
    let (clear_web, clear_flange) = (h - 2.0 * flange, b - 2.0 * web);
    let area = 2.0 * (works(clear_web, web) + works(clear_flange, flange)) + 4.0 * web * flange;
    close(found.properties.area, area, 1e-5);
    close(found.yield_factor, area * FY, 1e-5);
    assert_eq!(found.removed.len(), 4);

    let lips = [
        [0.02, 0.07],
        [0.0, 0.07],
        [0.0, 0.0],
        [0.25, 0.0],
        [0.25, 0.07],
        [0.23, 0.07],
    ];
    let channel = Profile::bent(&lips, 0.0015, 0.004, false).unwrap();
    // Top in compression.
    let bend = [0.0, 0.0, 1.0];
    let flats = channel.flats();
    let found = effective_section(&channel, &flats, STEEL, FY, bend, width).unwrap();
    let p = found.properties;
    let gross = channel.properties().gross;
    assert!(p.centroid[0] < gross.centroid[0] - 1e-3);
    assert!(p.area < gross.area && p.iz < gross.iz);
    // The web, with the stresses of the effective section.
    let det = p.iy * p.iz - p.iyz * p.iyz;
    let push = |[y, z]: [f64; 2]| {
        found.yield_factor * (p.iy * (y - p.centroid[0]) - p.iyz * (z - p.centroid[1])) / det
    };
    let web = flats[2];
    let (low, high) = (push(web.ends[0]), push(web.ends[1]));
    assert!(low < 0.0 && high > 0.0);
    let field = PlateField {
        width: web.width(),
        thickness: web.thickness,
        edges: [Edge::Simple; 2],
    };
    let stress = PlateStress {
        edges: [low, high],
        shear: 0.0,
    };
    let factor = field.buckling(STEEL, stress, None).unwrap().unwrap().factor;
    let x = 1.0 / math::sqrt(factor);
    let compressed = web.width() * high / (high - low);
    let works = (1.0 - 0.2 / x) / x * compressed;
    let lost = found
        .removed
        .iter()
        .find(|r| r.from[1].abs() < 1e-9 && r.to[1].abs() < 1e-9);
    let lost = lost.unwrap();
    close(lost.to[0], web.ends[1][0] - 0.4 * works, 1e-6);
    close(lost.to[0] - lost.from[0], compressed - works, 1e-5);
    // Bent the other way it is the same upside down; pulled, it loses nothing.
    let other = effective_section(&channel, &flats, STEEL, FY, [0.0, 0.0, -1.0], width).unwrap();
    close(other.yield_factor, found.yield_factor, 1e-6);
    let pulled = effective_section(&channel, &flats, STEEL, FY, [1.0, 0.0, 0.0], width).unwrap();
    assert!(pulled.removed.is_empty());
}
