//! Anchors in concrete against published examples and counts by hand; see
//! `provenance/ENG-ANC-001.md`, which says where each number comes from.
use engine_connections::anchorage::lug::{Lug, LugStrength};
use engine_connections::anchorage::steel::{Rod, RodBending};
use engine_connections::anchorage::transfer::{Friction, Transfer};
use engine_connections::anchorage::{
    worst, Anchorage, Blowout, Bond, Breakout, Check, Concrete, EdgeBreakout, EdgeLaw, Interaction,
    Limit, Pryout, Pullout, Rows,
};
use engine_connections::contact::{Anchor, Bearing, Contact};
use engine_connections::{Action, Plate, Point};
use engine_core::math;

const INCH: f64 = 0.0254;
const POUND: f64 = 4.448_221_615_260_5;
const PSI: f64 = POUND / (INCH * INCH);

/// Coefficient of a law in pounds, inches, and psi, with the square root of the strength.
fn law(coefficient: f64, length_exponent: f64) -> f64 {
    coefficient * POUND / math::sqrt(PSI) / math::powf(INCH, length_exponent)
}

/// Rectangle by its sides left, right, bottom, and top, in inches from the origin.
fn block(sides: [f64; 4], thickness: f64, strength: f64) -> Concrete {
    let [l, r, b, t] = sides.map(|v| v * INCH);
    Concrete {
        block: Plate::new(vec![[-l, -b], [r, -b], [r, t], [-l, t]], thickness * INCH).unwrap(),
        strength: strength * PSI,
        strength_exponent: 0.5,
    }
}

fn breakout(coefficient: f64, exponent: f64, factor: f64) -> Breakout {
    Breakout {
        coefficient: law(coefficient, exponent),
        depth_exponent: exponent,
        spread: 1.5,
        edge_factor: 0.7,
        cracking_factor: 1.0,
        factor,
        splitting_distance: None,
        narrow: false,
    }
}

fn edge(length: f64, diameter: f64, factor: f64) -> EdgeBreakout {
    let one = |coefficient, length_exponent: f64, diameter_exponent: f64| EdgeLaw {
        coefficient: law(coefficient, 1.5 + length_exponent + diameter_exponent),
        distance_exponent: 1.5,
        length_exponent,
        diameter_exponent,
    };
    EdgeBreakout {
        // 7 (l/d)^0.2 √d and 9.
        laws: vec![one(7.0, 0.2, 0.3), one(9.0, 0.0, 0.0)],
        length: Some(length * INCH),
        diameter: Some(diameter * INCH),
        spread: 1.5,
        edge_factor: 0.7,
        thickness_exponent: 0.5,
        parallel_factor: 2.0,
        cracking_factor: 1.0,
        factor,
        narrow: false,
    }
}

fn inches(points: &[Point]) -> Vec<Point> {
    points.iter().map(|p| p.map(|v| v * INCH)).collect()
}

fn of(checks: &[Check], limit: Limit) -> &Check {
    checks.iter().find(|c| c.limit == limit).unwrap()
}

/// Checks of one side of the concrete, from the nearest row.
fn at_side(checks: &[Check], side: usize) -> Vec<Check> {
    let own = checks.iter().filter(|c| c.index == Some(side));
    own.cloned().collect()
}

#[track_caller]
fn near(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected}"
    );
}

#[test]
fn published_cones_and_heads() {
    // Example 1: 4.5 in from an edge.
    let mut one = Anchorage::new(block([99.0, 4.5, 99.0, 99.0], 40.0, 4000.0), 8.0 * INCH);
    one.breakout = Some(breakout(24.0, 1.5, 0.7));
    one.pullout = Some(Pullout::Bearing {
        area: 0.911_33 * INCH * INCH,
        coefficient: 8.0,
        factor: 0.7,
    });
    let checks = one.checks(&[[0.0; 2]], &[1.0], &[[0.0; 2]]).unwrap();
    let cone = of(&checks, Limit::BreakoutTension);
    near(cone.body.unwrap().area, 396.0 * INCH * INCH, 1e-12);
    near(cone.body.unwrap().edge_factor, 0.8125, 1e-12);
    near(cone.strength, 13_430.0 * POUND, 1e-4);
    near(of(&checks, Limit::Pullout).strength, 20_415.0 * POUND, 1e-3);

    // Example 2: four anchors with 6 and 3 kip in each row, 6 in from an edge.
    let mut four = Anchorage::new(block([99.0, 10.0, 99.0, 99.0], 40.0, 4000.0), 9.0 * INCH);
    four.breakout = Some(breakout(24.0, 1.5, 0.7));
    let at = inches(&[[-4.0, -4.0], [4.0, -4.0], [-4.0, 4.0], [4.0, 4.0]]);
    let pulls = [9e3, 3e3, 9e3, 3e3].map(|v| v * POUND);
    let checks = four.checks(&at, &pulls, &[[0.0; 2]; 4]).unwrap();
    let body = checks[0].body.unwrap();
    near(body.area, 962.5 * INCH * INCH, 1e-12);
    near(body.eccentricity[0], 2.0 * INCH, 1e-12);
    near(body.eccentricity_factor, 1.0 / (1.0 + 4.0 / 27.0), 1e-12);
    near(checks[0].demand, 24e3 * POUND, 1e-12);
    near(checks[0].strength, 27_491.0 * POUND, 1e-3);

    // Example 3: a deep anchor with the power 5/3, and the side in front of it.
    let blowout = |head: f64| Blowout {
        bearing_area: head * INCH * INCH,
        coefficient: law(160.0, 2.0),
        distance_exponent: 1.0,
        area_exponent: 0.5,
        spread: 3.0,
        edge_factor: 0.25,
        clipped: false,
        cracking_factor: 1.0,
        factor: 0.7,
        depth_ratio: Some(2.5),
    };
    let mut deep = Anchorage::new(block([99.0, 5.0, 99.0, 99.0], 60.0, 5000.0), 20.0 * INCH);
    deep.breakout = Some(breakout(16.0, 5.0 / 3.0, 0.7));
    deep.blowout = Some(blowout(2.237));
    let checks = deep.checks(&[[0.0; 2]], &[1.0], &[[0.0; 2]]).unwrap();
    near(checks[0].strength, 51_058.0 * POUND, 1e-4);
    let side = of(&checks, Limit::SideBlowout);
    near(side.strength, 59_224.0 * POUND, 1e-3);
    assert_eq!(side.index, Some(1));

    // Example 3A: two of them, 6 in apart along the side.
    let mut pair = Anchorage::new(block([99.0, 4.0, 99.0, 99.0], 60.0, 4000.0), 14.0 * INCH);
    pair.blowout = Some(blowout(0.911));
    let at = inches(&[[0.0, -3.0], [0.0, 3.0]]);
    let checks = pair.checks(&at, &[1.0, 1.0], &[[0.0; 2]; 2]).unwrap();
    near(checks[0].strength, 33_812.0 * POUND, 1e-3);
    // At a corner, one anchor has (1 + c2/c1)/4 of its strength.
    pair.concrete = block([99.0, 4.0, 99.0, 6.0], 60.0, 4000.0);
    let checks = pair.checks(&[[0.0; 2]], &[1.0], &[[0.0; 2]]).unwrap();
    let corner = checks.iter().find(|c| c.index == Some(1)).unwrap();
    near(corner.body.unwrap().edge_factor, (1.0 + 1.5) / 4.0, 1e-12);
    // It is not deep enough for the side at 6 in.
    assert!(checks.iter().all(|c| c.index == Some(1)));

    // Example 8: bond far from edges.
    let mut glued = Anchorage::new(block([99.0; 4], 60.0, 4000.0), 6.0 * INCH);
    glued.bond = Some(Bond {
        stress: 1631.0 * PSI,
        diameter: 0.625 * INCH,
        distance: 9.39 * INCH,
        edge_factor: 0.7,
        factor: 0.65,
        splitting_distance: None,
    });
    let checks = glued.checks(&[[0.0; 2]], &[1.0], &[[0.0; 2]]).unwrap();
    near(checks[0].strength, 12_490.0 * POUND, 1e-3);
}

#[test]
fn published_edges_in_shear() {
    // Example 5: two anchors toward an edge at 5 in, 4 in from a corner, in a 6 in slab.
    let mut pair = Anchorage::new(block([99.0, 5.0, 99.0, 7.0], 6.0, 4000.0), 4.0 * INCH);
    pair.edge = Some((edge(4.0, 0.75, 0.7), Rows::Each));
    pair.breakout = Some(breakout(24.0, 1.5, 0.6));
    pair.pryout = Some(Pryout {
        coefficient: 2.0,
        factor: 0.7,
    });
    let at = inches(&[[0.0, -3.0], [0.0, 3.0]]);
    let checks = pair.checks(&at, &[0.0; 2], &[[1e3, 0.0]; 2]).unwrap();
    let front = &at_side(&checks, 1)[0];
    let body = front.body.unwrap();
    near(body.area, 105.0 * INCH * INCH, 1e-12);
    near(body.thickness_factor, 1.118, 1e-3);
    near(front.strength, 3764.0 * POUND, 1e-3);
    near(front.demand, 2e3, 1e-12);
    assert_eq!(front.anchors.len(), 2);
    // The corner side feels it along the edge: the nearest row with half of its shear, and the
    // next one with half of all of it.
    let demands: Vec<f64> = at_side(&checks, 2).iter().map(|c| c.demand).collect();
    assert_eq!(demands, [500.0, 1000.0]);
    // Pryout takes the cone without its own factor of 0.6.
    near(of(&checks, Limit::Pryout).strength, 18_700.0 * POUND, 1e-3);
    // Along the edge, half of the force counts; the corner side at the top takes it whole.
    let turned = pair.checks(&at, &[0.0; 2], &[[0.0, 1e3]; 2]).unwrap();
    near(at_side(&turned, 1)[0].demand, 1e3, 1e-12);
    near(at_side(&turned, 2)[0].demand, 1e3, 1e-12);
    near(at_side(&turned, 2)[1].demand, 2e3, 1e-12);

    // Example 5A: one anchor behind the other, at 5 and 11 in.
    let mut line = Anchorage::new(block([99.0, 5.0, 99.0, 99.0], 24.0, 4000.0), 8.0 * INCH);
    line.edge = Some((edge(6.0, 0.75, 0.7), Rows::Each));
    let at = inches(&[[0.0, 0.0], [-6.0, 0.0]]);
    let checks = line.checks(&at, &[0.0; 2], &[[500.0, 0.0]; 2]).unwrap();
    let checks = at_side(&checks, 1);
    near(checks[0].strength, 4455.0 * POUND, 1e-3);
    near(checks[0].demand, 500.0, 1e-12);
    near(checks[1].strength, 14_536.0 * POUND, 1e-3);
    near(checks[1].demand, 1000.0, 1e-12);
    // Or everything on the front one.
    line.edge = Some((edge(6.0, 0.75, 0.7), Rows::Nearest));
    let checks = line.checks(&at, &[0.0; 2], &[[500.0, 0.0]; 2]).unwrap();
    let checks = at_side(&checks, 1);
    assert_eq!(checks.len(), 1);
    near(checks[0].demand, 1000.0, 1e-12);
    // Away from the edge nothing pushes it.
    let checks = line.checks(&at, &[0.0; 2], &[[-500.0, 0.0]; 2]).unwrap();
    assert!(checks.iter().all(|c| c.index != Some(1)));
}

#[test]
fn published_lugs() {
    // AISC Design Guide 1, example 4.7-5: 8 in wide, 2 in in the concrete, wall of 30 in.
    let lug = Lug {
        at: [0.0; 2],
        direction: [2.0, 0.0],
        width: 8.0 * INCH,
        thickness: INCH,
        top: 2.0 * INCH,
        depth: 4.0 * INCH,
        bearing_depth: None,
        share: 1.0,
    };
    let concrete = block([15.0, 15.0, 99.0, 99.0], 60.0, 4000.0);
    let mut front = edge(1.0, 1.0, 0.65);
    front.laws.remove(0);
    let strength = LugStrength {
        bearing: Some(0.65 * 1.7 * 4000.0 * PSI),
        normal: Some(0.9 * 50e3 * PSI),
        shear: None,
        exponent: 1.0,
    };
    let kip = 1e3 * POUND;
    let load = [25.0 * kip, 0.0];
    let checks = lug.checks(0, load, &strength, Some((&front, &concrete)));
    let checks = checks.unwrap();
    near(
        of(&checks, Limit::LugBearing).strength,
        0.65 * 109.0 * kip,
        3e-3,
    );
    near(
        of(&checks, Limit::LugBending).demand,
        75.0 * kip * INCH,
        1e-12,
    );
    let torn = &checks.iter().filter(|c| c.limit == Limit::LugBreakout);
    let torn = torn.clone().find(|c| c.index == Some(1)).unwrap();
    // (8 + 3 × 14.5)(2 + 1.5 × 14.5) − 16
    near(torn.body.unwrap().area, 1207.125 * INCH * INCH, 1e-12);
    near(torn.strength, 26.1 * kip, 3e-3);
    // Example 13 of the course: 100 kip on a lug of 10 × 3 in under 1.5 in of grout.
    let lug = Lug {
        width: 10.0 * INCH,
        thickness: 2.0 * INCH,
        top: 1.5 * INCH,
        depth: 4.5 * INCH,
        ..lug
    };
    let checks = lug.checks(0, [100.0 * kip, 0.0], &strength, None).unwrap();
    near(checks[0].strength, 132.6 * kip, 1e-12);
    near(checks[1].demand, 300.0 * kip * INCH, 1e-12);
    // The effective depth moves the resultant up.
    let lug = Lug {
        bearing_depth: Some(2.0 * INCH),
        ..lug
    };
    near(lug.arm(), 2.5 * INCH, 1e-12);
}

/// Area of the union of squares inside an L-shaped block, counted on a fine grid.
#[test]
fn areas_of_any_shape_match_a_count_of_cells() {
    let outline = [
        [-0.5, -0.4],
        [0.7, -0.4],
        [0.7, 0.1],
        [0.25, 0.3],
        [0.2, 0.55],
        [-0.5, 0.5],
    ];
    let inside = |x: f64, y: f64| {
        let mut odd = false;
        for i in 0..6 {
            let ([ax, ay], [bx, by]) = (outline[i], outline[(i + 1) % 6]);
            odd ^= (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax);
        }
        odd
    };
    let concrete = Concrete {
        block: Plate::new(outline.to_vec(), 0.6).unwrap(),
        strength: 25e6,
        strength_exponent: 0.5,
    };
    let mut anchors = Anchorage::new(concrete, 0.16);
    anchors.breakout = Some(breakout(24.0, 1.5, 1.0));
    let at = [
        [-0.31, 0.23],
        [0.05, 0.31],
        [0.11, -0.12],
        [-0.1, -0.2],
        [0.55, -0.3],
    ];
    let half = 0.24;
    let pulls = [1.0, 2.0, 3.0, 4.0, 5.0];
    let checks = anchors.checks(&at, &pulls, &[[0.0; 2]; 5]).unwrap();
    assert_eq!(checks.len(), 1, "each square touches the next one");
    let cells = 3000;
    let mut count = 0usize;
    for i in 0..cells {
        for j in 0..cells {
            let x = -0.6 + 1.4 * (i as f64 + 0.5) / cells as f64;
            let y = -0.6 + 1.4 * (j as f64 + 0.5) / cells as f64;
            let covered = at
                .iter()
                .any(|p| (p[0] - x).abs() < half && (p[1] - y).abs() < half);
            count += usize::from(covered && inside(x, y));
        }
    }
    let area = count as f64 * (1.4 / cells as f64) * (1.4 / cells as f64);
    near(checks[0].body.unwrap().area, area, 3e-4);
    // Nearest edge of all: the first anchor, 0.19 m from the left side.
    let factor = checks[0].body.unwrap().edge_factor;
    let slanted = {
        // From [0.05, 0.31] to the side between [0.25, 0.3] and [0.2, 0.55].
        let (dx, dy): (f64, f64) = (-0.05, 0.25);
        ((0.05 - 0.25) * dy - (0.31 - 0.3) * dx).abs() / math::hypot(dx, dy)
    };
    let bottom: f64 = 0.4 - 0.3;
    near(factor, 0.7 + 0.3 * bottom.min(slanted) / half, 1e-12);
    // Apart, each one works alone.
    let checks = anchors.checks(&[at[0], at[4]], &[1.0, 5.0], &[[0.0; 2]; 2]);
    assert_eq!(checks.unwrap().len(), 2);
}

#[test]
fn narrow_members_and_chamfers() {
    // Pedestal of 0.4 × 1 m, anchors at 0.1 m of three edges and 0.6 m deep.
    let concrete = |outline: Vec<Point>, thickness| Concrete {
        block: Plate::new(outline, thickness).unwrap(),
        strength: 25e6,
        strength_exponent: 0.5,
    };
    let pedestal = concrete(
        vec![[-0.2, -0.1], [0.2, -0.1], [0.2, 5.0], [-0.2, 5.0]],
        1.0,
    );
    let at = [[-0.1, 0.0], [0.1, 0.0]];
    let mut own = Anchorage::new(pedestal, 0.6);
    let cone = Breakout {
        narrow: true,
        ..breakout(24.0, 1.5, 1.0)
    };
    own.breakout = Some(cone);
    let checks = own.checks(&at, &[1.0; 2], &[[0.0; 2]; 2]).unwrap();
    // Edges at 0.1 give 0.1/1.5, and the gap of 0.2 the same.
    near(checks[0].body.unwrap().reach, 0.1 / 1.5, 1e-12);
    near(checks[0].body.unwrap().area, 0.4 * 0.2, 1e-12);
    own.breakout = Some(breakout(24.0, 1.5, 1.0));
    let full = own.checks(&at, &[1.0; 2], &[[0.0; 2]; 2]).unwrap();
    near(full[0].body.unwrap().area, 0.4 * (0.1 + 0.9), 1e-12);
    // With one side open, the full depth would promise more; with four edges, less.
    assert!(full[0].strength > checks[0].strength);
    let closed = vec![[-0.2, -0.1], [0.2, -0.1], [0.2, 0.1], [-0.2, 0.1]];
    own.concrete.block = Plate::new(closed, 1.0).unwrap();
    let full = own.checks(&at, &[1.0; 2], &[[0.0; 2]; 2]).unwrap();
    own.breakout = Some(cone);
    let checks = own.checks(&at, &[1.0; 2], &[[0.0; 2]; 2]).unwrap();
    assert!(full[0].strength < checks[0].strength);

    // A thin and narrow slab in shear: the distance falls to max(c2/1.5, h/1.5).
    let slab = concrete(
        vec![[-3.0, -0.12], [0.3, -0.12], [0.3, 0.2], [-3.0, 0.2]],
        0.15,
    );
    let mut thin = Anchorage::new(slab, 0.1);
    let law = EdgeBreakout {
        narrow: true,
        ..edge(4.0, 0.75, 1.0)
    };
    thin.edge = Some((law, Rows::Nearest));
    let checks = thin.checks(&[[0.0; 2]], &[0.0], &[[10.0, 0.0]]).unwrap();
    let body = at_side(&checks, 1)[0].body.unwrap();
    near(body.reach, 0.2 / 1.5, 1e-12);
    near(body.area, 0.32 * 0.15, 1e-12);
    near(body.edge_factor, 0.7 + 0.3 * 0.12 / 0.2, 1e-12);

    // A small chamfer does not cut the body to its own length: 45° toward it, the body goes on
    // to both sides of it.
    let (c, d) = (0.03, 0.3);
    let chamfer = concrete(
        vec![[-2.0, -2.0], [d, -2.0], [d, d - c], [d - c, d], [-2.0, d]],
        2.0,
    );
    let mut own = Anchorage::new(chamfer, 0.1);
    own.edge = Some((edge(4.0, 0.75, 1.0), Rows::Each));
    let checks = own.checks(&[[0.0; 2]], &[0.0], &[[10.0, 10.0]]).unwrap();
    let front = checks.iter().find(|c| c.index == Some(2)).unwrap();
    let distance = (2.0 * d - c) / math::sqrt(2.0);
    let body = front.body.unwrap();
    near(body.reach, distance, 1e-12);
    // The rays at a slope of 1.5 leave by the sides x = d and y = d.
    let ray = [1.0 + 1.5, 1.0 - 1.5];
    let out = d / ray[0];
    let along = out * (ray[0] - ray[1]) / math::sqrt(2.0);
    let most = 1.5 * distance;
    near(body.area, 2.0 * along.min(most) * most, 1e-9);
}

#[test]
fn eccentric_shear_and_separate_groups() {
    // Three anchors along an edge at 0.2 m; the last one 1 m away, out of the reach of 0.6 m.
    let concrete = Concrete {
        block: Plate::new(
            vec![[-3.0, -3.0], [0.2, -3.0], [0.2, 3.0], [-3.0, 3.0]],
            1.0,
        )
        .unwrap(),
        strength: 25e6,
        strength_exponent: 0.5,
    };
    let mut own = Anchorage::new(concrete, 0.2);
    own.edge = Some((edge(4.0, 0.75, 1.0), Rows::Each));
    let at = [[0.0, 0.0], [0.0, 0.3], [0.0, 1.3]];
    let shears = [[10.0, 0.0], [30.0, 8.0], [-5.0, 0.0]];
    let checks = own.checks(&at, &[0.0; 3], &shears).unwrap();
    let front: Vec<_> = checks.iter().filter(|c| c.index == Some(1)).collect();
    assert_eq!(front.len(), 1, "the last anchor pulls away from the edge");
    let second = math::hypot(30.0, 4.0);
    near(front[0].demand, 10.0 + second, 1e-12);
    let offset = 0.3 * second / (10.0 + second) - 0.15;
    let body = front[0].body.unwrap();
    near(body.eccentricity[0], offset, 1e-12);
    near(body.eccentricity_factor, 1.0 / (1.0 + offset / 0.3), 1e-12);
    near(body.area, 0.9 * 0.3, 1e-12);
    // Clipped at a corner and by the surface, the side of a head loses area and factor.
    own.concrete.block = Plate::new(
        vec![[-3.0, -3.0], [0.1, -3.0], [0.1, 0.08], [-3.0, 0.08]],
        0.5,
    )
    .unwrap();
    own.edge = None;
    own.depth = 0.35;
    own.blowout = Some(Blowout {
        bearing_area: 1e-3,
        coefficient: 8.7e3,
        distance_exponent: 1.0,
        area_exponent: 0.5,
        spread: 2.0,
        edge_factor: 0.7,
        clipped: true,
        cracking_factor: 1.0,
        factor: 1.0,
        depth_ratio: None,
    });
    let checks = own.checks(&[[0.0; 2]], &[1.0], &[[0.0; 2]]).unwrap();
    let body = checks.iter().find(|c| c.index == Some(1)).unwrap().body;
    let body = body.unwrap();
    near(body.area, (0.2 + 0.08) * (0.2 + 0.15), 1e-12);
    near(body.edge_factor, 0.7 + 0.3 * 0.08 / 0.2, 1e-12);
    near(body.single, 8.7e3 * 5e3 * 0.1 * math::sqrt(1e-3), 1e-12);
}

#[test]
fn rods_bend_and_limits_interact() {
    // Design Guide 1, example 4.7-6: 38 kip over four rods and 0.594 in with both ends held.
    let kip = 1e3 * POUND;
    let rod = Rod {
        tension: 40.0 * kip,
        shear: 20.0 * kip,
        exponent: 2.0,
        bending: Some(RodBending {
            arm: 2.0 * 0.594 * INCH,
            restraint: 2.0,
            moment: 10.0 * kip * INCH,
        }),
    };
    let checks = rod.checks(3, 8.0 * kip, 9.5 * kip).unwrap();
    near(
        of(&checks, Limit::AnchorBending).demand,
        5.64 * kip * INCH,
        1e-3,
    );
    let along = 8.0 / 40.0 + 9.5 * 0.594 / 10.0;
    let used = math::hypot(along, 9.5 / 20.0);
    near(
        of(&checks, Limit::AnchorCombined).utilization(),
        used,
        1e-12,
    );

    let rule = Interaction {
        exponent: 1.0,
        limit: 1.2,
        ignored: 0.2,
    };
    assert!(rule.of(0.9, 0.2).unwrap().is_none());
    near(
        rule.of(0.7, 0.5).unwrap().unwrap().utilization(),
        1.0,
        1e-12,
    );
    let rule = Interaction {
        exponent: 5.0 / 3.0,
        limit: 1.0,
        ignored: 0.0,
    };
    let sum = math::powf(0.6, 5.0 / 3.0) + math::powf(0.5, 5.0 / 3.0);
    near(
        rule.of(0.6, 0.5).unwrap().unwrap().utilization(),
        math::powf(sum, 0.6),
        1e-12,
    );
}

#[test]
fn shear_goes_to_friction_lug_and_anchors_in_equilibrium() {
    let plate = Plate::rectangle([0.5, 0.4], 0.03).unwrap();
    let at = [[-0.2, -0.15], [0.2, -0.15], [-0.2, 0.15], [0.2, 0.15]];
    let anchors = at.map(|at| Anchor {
        at,
        stiffness: 2e8,
        limit: None,
    });
    let bearing = Bearing {
        modulus: 5e10,
        limit: None,
    };
    let contact = Contact::new(&plate, bearing, anchors.to_vec()).unwrap();
    let lug = Lug {
        at: [0.02, 0.01],
        direction: [1.0, 0.0],
        width: 0.2,
        thickness: 0.03,
        top: 0.025,
        depth: 0.125,
        bearing_depth: None,
        share: 0.7,
    };
    let transfer = Transfer {
        friction: Some(Friction {
            coefficient: 0.4,
            stress: None,
        }),
        lugs: vec![lug],
        anchors: vec![Some(1.0), None, Some(3.0), Some(1.0)],
    };
    let action = Action {
        force: [80e3, -30e3, -100e3],
        moment: [5e3, 25e3, 4e3],
        at: [0.03, -0.02],
    };
    let found = transfer.solve(&contact, &action).unwrap();
    assert!(!found.unbalanced);
    // Friction follows the compression with the couple of the lug.
    near(found.friction, 0.4 * found.state.compression, 1e-9);
    let shear = math::hypot(80e3, 30e3);
    let friction = [80e3, -30e3].map(|f| f * found.friction / shear);
    near(found.lugs[0][0], 0.7 * (80e3 - friction[0]), 1e-9);
    assert_eq!(found.lugs[0][1], 0.0);
    // Forces and moments of everything under the plate, about the origin.
    let mut sum = Action {
        force: [friction[0], friction[1], 0.0],
        moment: [0.0; 3],
        at: action.at,
    }
    .plus(&Action::in_plane(found.lugs[0], lug.at));
    for (p, v) in at.iter().zip(&found.anchors) {
        sum = sum.plus(&Action::in_plane(*v, *p));
    }
    for (a, b) in sum.force.iter().zip([80e3, -30e3, 0.0]) {
        assert!((a - b).abs() < 1e-6 * shear);
    }
    assert!((sum.moment[2] - 4e3).abs() < 1e-3);
    assert_eq!(found.anchors[1], [0.0; 2]);
    // Out of the plane: compression, tensions, and the push on the lug at its depth.
    let pulls: f64 = found.state.anchors.iter().sum();
    near(found.state.compression - pulls, 100e3, 1e-9);
    let own = action.about([0.0; 2]).moment[1];
    let push = found.state.compression * found.state.compression_at.unwrap()[0];
    let hold: f64 = at
        .iter()
        .zip(&found.state.anchors)
        .map(|(p, t)| p[0] * t)
        .sum();
    near(push - hold, own + found.lugs[0][0] * 0.075, 1e-9);

    // The lug alone leaves the shear along its face to nobody.
    let alone = Transfer {
        friction: None,
        lugs: vec![Lug { share: 1.0, ..lug }],
        anchors: vec![None; 4],
    };
    assert!(alone.solve(&contact, &action).unwrap().unbalanced);
    let along = Action {
        force: [80e3, 0.0, -100e3],
        moment: [0.0; 3],
        at: lug.at,
    };
    assert!(!alone.solve(&contact, &along).unwrap().unbalanced);
    let twice = Transfer {
        lugs: vec![lug, lug],
        ..alone
    };
    assert!(twice.check().is_err(), "1.4 of the shear");
}

#[test]
fn worst_keeps_one_of_each_and_bad_data_say_what_to_change() {
    let concrete = block([10.0; 4], 12.0, 4000.0);
    let mut own = Anchorage::new(concrete, 8.0 * INCH);
    own.pullout = Some(Pullout::Force(100.0));
    let at = inches(&[[-5.0, 0.0], [5.0, 0.0]]);
    let checks = own.checks(&at, &[50.0, 70.0], &[[0.0; 2]; 2]).unwrap();
    let one = worst(checks);
    assert_eq!((one.len(), one[0].index), (1, Some(1)));
    let out = own.checks(&[[1.0, 0.0]], &[1.0], &[[0.0; 2]]);
    assert!(out.unwrap_err().message.contains("outside the concrete"));
    own.pryout = Some(Pryout {
        coefficient: 2.0,
        factor: 1.0,
    });
    assert!(own.check(&at).unwrap_err().message.contains("breakout"));
    own.depth = 1.0;
    assert!(own.check(&at).unwrap_err().message.contains("deeper"));
}

/// Bars of a published example, STATIX for EN 1992-4: 60 kN of tension against 61.15 kN, and 30 kN of
/// shear against 98.35 kN. Then the force of a tie below the shear, and bars that anchors share.
#[test]
fn bars_take_the_place_of_the_cone_and_of_the_edge() {
    use engine_connections::anchorage::{
        Anchorage, Breakout, Concrete, EdgeBreakout, EdgeLaw, Limit, Reinforcement, Rows,
        ShearBars, TensionBars,
    };
    use engine_connections::Plate;
    let block = Plate::rectangle([1.0, 1.0], 0.8).unwrap();
    let concrete = Concrete {
        block,
        strength: 30e6,
        strength_exponent: 0.5,
    };
    let breakout = Breakout {
        coefficient: 316.0,
        depth_exponent: 1.5,
        spread: 1.5,
        edge_factor: 0.7,
        cracking_factor: 1.0,
        factor: 0.7,
        splitting_distance: None,
        narrow: false,
    };
    let edge = EdgeBreakout {
        laws: vec![EdgeLaw {
            coefficient: 300.0,
            distance_exponent: 1.5,
            length_exponent: 0.0,
            diameter_exponent: 0.0,
        }],
        length: None,
        diameter: None,
        spread: 1.5,
        edge_factor: 0.7,
        thickness_exponent: 0.5,
        parallel_factor: 2.0,
        cracking_factor: 1.0,
        factor: 0.7,
        narrow: false,
    };
    let toward = ShearBars {
        direction: [2.0, 0.0],
        strength: 98.35e3,
        count: None,
        offset: 0.0,
        arm: None,
    };
    let bare = Anchorage {
        breakout: Some(breakout),
        edge: Some((edge, Rows::Each)),
        ..Anchorage::new(concrete, 0.2)
    };
    let with = |tension, shear| Anchorage {
        reinforcement: Some(Reinforcement { tension, shear }),
        ..bare.clone()
    };
    let own = with(Some(TensionBars::Own(61.15e3)), vec![toward]);
    let found = own.checks(&[[0.35, 0.0]], &[60e3], &[[30e3, 0.0]]).unwrap();
    let limits: Vec<_> = found.iter().map(|c| c.limit).collect();
    // Neither the cone nor the edge is left.
    assert_eq!(
        limits,
        [Limit::ReinforcementTension, Limit::ReinforcementShear]
    );
    assert!((found[0].utilization() - 0.98).abs() < 0.005);
    assert!((found[1].utilization() - 0.31).abs() < 0.006);

    // Half the lever arm below: 1.5 times the shear, and four bars share that of two anchors.
    let low = ShearBars {
        count: Some(4),
        offset: 0.1,
        arm: Some(0.2),
        ..toward
    };
    let bars = TensionBars::Shared {
        at: vec![[-0.1, 0.0], [0.1, 0.0], [0.25, 0.0]],
        reach: 0.151,
        strength: 50e3,
    };
    let shared = with(Some(bars), vec![low]);
    let (at, shears) = ([[0.0, 0.0], [0.2, 0.0]], [[20e3, 8e3], [30e3, 0.0]]);
    let reinforcement = shared.reinforcement.as_ref().unwrap();
    let taken = reinforcement.take(&at, &[40e3, 60e3], &shears).unwrap();
    // 40/2 to the first two; 60/2 to the last two.
    for (found, own) in taken.bars.iter().zip([20e3, 50e3, 30e3]) {
        assert!((found - own).abs() < 1e-6, "{found}");
    }
    // 100 kN at 0.105 m, against 100 kN at 0.12 m.
    assert!((taken.offset - 0.015).abs() < 1e-12);
    assert!((taken.shear[0] - 1.5 * 50e3 / 4.0).abs() < 1e-6);
    assert_eq!(taken.left, [[0.0, 8e3], [0.0, 0.0]]);
    // The edge has what the bars leave, and nothing more.
    let edges = |anchorage: &Anchorage, shears: &[[f64; 2]]| {
        let mut found = anchorage.checks(&at, &[0.0; 2], shears).unwrap();
        found.retain(|c| c.limit == Limit::BreakoutShear);
        found
    };
    let rest = edges(&shared, &shears);
    assert!(!rest.is_empty());
    assert_eq!(rest, edges(&bare, &[[0.0, 8e3], [0.0, 0.0]]));

    let fails = |anchorage: Anchorage, says: &str| {
        let error = anchorage.check(&at).unwrap_err();
        assert!(error.message.contains(says), "{}", error.message);
    };
    let turned = ShearBars {
        direction: [1.0, 1.0],
        ..toward
    };
    fails(with(None, vec![toward, turned]), "square or opposite");
    fails(with(None, vec![ShearBars { arm: None, ..low }]), "the arm");
    let far = TensionBars::Shared {
        at: vec![[0.0, 0.0]],
        reach: 0.1,
        strength: 1.0,
    };
    fails(with(Some(far), vec![]), "Anchor 1 has no bar");
}
