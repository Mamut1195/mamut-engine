//! Limits of plates: prying, yield lines, block shear, bearing, and Whitmore.
use engine_connections::bearing::*;
use engine_connections::block_shear::*;
use engine_connections::tee::*;
use engine_connections::whitmore::whitmore;
use engine_connections::yield_line::*;
use engine_connections::{Bolt, Plate, Point};
use engine_core::math;
use engine_core::Real;
use std::f64::consts::PI;

fn close(a: Real, b: Real, tolerance: Real) {
    assert!((a - b).abs() <= tolerance, "{a} is not {b} ± {tolerance}");
}

#[test]
fn prying_of_the_aisc_hanger_and_its_three_mechanisms() {
    // AISC Design Examples (13th ed.), II.D-1, in kips and inches: 20 kips per bolt need
    // 0.521 in with b' = 1.42, a' = 1.94, 4 in per bolt, δ = 0.797, and φFu = 0.9 × 65.
    let m = plastic_moment(0.521, 0.9 * 65.0).unwrap() * 4.0;
    let tee = Tee {
        arm: 1.42,
        overhang: 1.94,
        stem: m,
        bolt_line: 0.797 * m,
        bolt: 29.8,
    };
    let found = tee.strength().unwrap();
    close(found.total, 20.0, 0.1);
    assert_eq!(found.failure, Failure::Flange);
    // The plastic limit is a small linear program: search it on a grid of prying forces.
    for (scale, failure) in [
        (0.5, Failure::Flange),
        (1.6, Failure::FlangeAndBolt),
        (4.0, Failure::Bolt),
    ] {
        let tee = Tee {
            stem: m * scale,
            bolt_line: 0.797 * m * scale,
            ..tee
        };
        let strength = tee.strength().unwrap();
        assert_eq!(strength.failure, failure);
        let best = (0..=100_000)
            .map(|i| i as Real * 3e-4)
            .fold(0.0, |best: Real, q| {
                let fits = q * 1.94 <= tee.bolt_line;
                let load = ((tee.stem + q * 1.94) / 1.42).min(tee.bolt - q);
                if fits {
                    best.max(load)
                } else {
                    best
                }
            });
        close(strength.total, best, 1e-3);
        let state = tee.at(strength.total).unwrap();
        assert!(state.bolt <= tee.bolt + 1e-9 && state.stem <= tee.stem + 1e-9);
        assert!(state.bolt_line <= tee.bolt_line + 1e-9);
        close(state.stem + state.bolt_line, strength.total * tee.arm, 1e-9);
        assert!(tee.at(strength.total * 1.001).is_err());
    }
}

#[test]
fn elastic_prying_by_virtual_work_and_its_rigid_limit() {
    let tee = ElasticTee {
        arm: 0.05,
        overhang: 0.04,
        bending: 6e3,
        bolt: 4e8,
    };
    let load = 80e3;
    let (state, opening) = tee.at(load).unwrap();
    assert!(state.prying > 0.0);
    // Integral of a unit moment diagram: a unit load at the stem, and a unit force at the edge.
    let steps = 20_000;
    let (mut lifted, mut edge) = (0.0, 0.0);
    let long = 0.09;
    for i in 0..steps {
        let x = (i as Real + 0.5) * long / steps as Real;
        let moment = if x < 0.05 {
            state.stem - load * x
        } else {
            -state.prying * (long - x)
        };
        let dx = long / steps as Real;
        lifted += moment * (0.05 - x).max(0.0) * dx / 6e3;
        edge += moment * (if x < 0.05 { 0.04 } else { long - x }) * dx / 6e3;
    }
    close(opening, state.bolt / 4e8 + lifted, 1e-10);
    // The edge stays: stretch of the bolt less the rotations between bolt and edge.
    close(state.bolt / 4e8 - edge, 0.0, 1e-10);
    close(tee.stiffness().unwrap(), load / opening, 1.0);
    // Two sides of the limit at which prying disappears: k n m² = 2 EI.
    let limit = 4e8 * 0.04 * 0.05 * 0.05 / 2.0;
    for (bending, pries) in [(limit * 0.99, true), (limit * 1.01, false), (1e12, false)] {
        let (state, _) = ElasticTee { bending, ..tee }.at(load).unwrap();
        assert_eq!(state.prying > 0.0, pries);
    }
    let rigid = ElasticTee {
        bending: 1e15,
        ..tee
    };
    close(rigid.stiffness().unwrap() / 4e8, 1.0, 1e-9);
}

#[test]
fn tube_face_matches_cidect() {
    // Design Guide 3, table A1 and equations 5.1 and 5.4, over fy t²: force, moment along the
    // chord, and moment across it. Plastic moment is fy t²/4.
    for (beta, eta) in [(0.3, 0.4), (0.5, 0.5), (0.2, 0.05), (0.7, 1.0), (0.4, 1.6)] {
        let face = TubeFace {
            width: 0.2,
            patch: [0.2 * beta, 0.2 * eta],
            offset: 0.0,
        };
        let root = math::sqrt(1.0 - beta);
        let force = 2.0 * eta / (1.0 - beta) + 4.0 / root;
        close(face.force().unwrap().work / 4.0, force, 1e-9);
        let along = 0.2 * eta * (0.5 / eta + 2.0 / root + eta / (1.0 - beta));
        let across = eta * (1.0 + beta) / (2.0 * (1.0 - beta))
            + math::sqrt(2.0 * beta * (1.0 + beta) / (1.0 - beta));
        let found = [
            face.moment_along().unwrap().work / 4.0,
            face.moment_across().unwrap().work / 4.0,
        ];
        // More folds find weaker mechanisms for long rectangles, never stronger ones.
        for (found, wanted) in found.iter().zip([along, 0.2 * across]) {
            assert!(*found <= wanted * (1.0 + 1e-9) && *found > 0.92 * wanted);
        }
        if eta <= 0.5 {
            close(found[0], along, 1e-9);
        }
    }
    // Plate along the tube: 2η + 4. Nearer to a wall, the face is stronger.
    let plate = TubeFace {
        width: 0.2,
        patch: [0.0, 0.1],
        offset: 0.0,
    };
    close(plate.force().unwrap().work / 4.0, 5.0, 1e-9);
    assert!(plate.moment_across().is_err());
    let aside = TubeFace {
        offset: 0.05,
        ..plate
    };
    assert!(aside.force().unwrap().work > 20.0);
    assert!(TubeFace {
        offset: 0.1,
        ..plate
    }
    .force()
    .is_err());
}

#[test]
fn end_plate_matches_the_published_parameters() {
    let inch = 0.0254;
    let (bp, g, pfi, s) = (9.0, 5.75, 2.0, 0.5 * math::sqrt(9.0 * 5.75));
    let plate = EndPlate {
        width: bp * inch,
        gage: g * inch,
        flange: [22.9 * inch, 23.67 * inch],
        outer: Some(26.5 * inch),
        rib: None,
        inner: vec![20.9 * inch],
    };
    // Four bolts, extended, without stiffeners: Mpl = Fy t² Y, so the work is 4 Y.
    let (h1, h2, pfo) = (26.5, 20.9, 2.83);
    let y = bp / 2.0 * (h2 * (1.0 / pfi + 1.0 / s) + h1 / pfo - 0.5) + 2.0 / g * h2 * (pfi + s);
    let found = plate.moment().unwrap();
    close(found.work / 4.0 / inch, y, 1e-6);
    // The mechanism is half of the plate and can be checked on its own.
    close(2.0 * found.mechanism.work().unwrap(), found.work, 1e-12);
    // Four bolts, flush.
    let flush = EndPlate {
        outer: None,
        inner: vec![20.9 * inch, 17.9 * inch],
        ..plate.clone()
    };
    let (h1, h2, pb) = (20.9, 17.9, 3.0);
    let y = bp / 2.0 * (h1 / pfi + h2 / s)
        + 2.0 / g * (h1 * (pfi + 0.75 * pb) + h2 * (s + 0.25 * pb))
        + g / 2.0;
    close(flush.moment().unwrap().work / 4.0 / inch, y, 1e-6);
    // A row far from the flange yields as if the flange were at the distance s.
    let far = |row: Real| {
        let one = EndPlate {
            outer: None,
            inner: vec![row * inch],
            ..plate.clone()
        };
        one.moment().unwrap().work / 4.0 / inch
    };
    let y = |h: Real| bp * h / s + 4.0 / g * h * s;
    close(far(15.0), y(15.0), 1e-6);
    let wrong = EndPlate {
        inner: vec![17.9 * inch, 20.9 * inch],
        ..plate
    };
    assert!(wrong.moment().is_err());
}

#[test]
fn bolt_near_an_edge_and_mechanisms_by_hand() {
    // Work of the pattern written out: hinges at the line, from it to the edge, at the bolt.
    let by_hand = |c: Real, d: Real, m: Real, e: Real| {
        let x = m + e;
        let slope_line = [1.0 / m, 0.0];
        // Plane through (m, 0, 1), (0, c, 0), and (x, d, 0).
        let k = 1.0 / (m * (c - d) - x * c);
        let side = [k * (c - d), k * x];
        let front = [0.0, -1.0 / d];
        let hinge = |a: [Real; 2], b: [Real; 2], v: [Real; 2]| {
            ((a[0] - b[0]) * v[1] - (a[1] - b[1]) * v[0]).abs()
        };
        hinge(slope_line, [0.0; 2], [0.0, 2.0 * c])
            + 2.0 * hinge(slope_line, side, [m, -c])
            + 2.0 * hinge(side, [0.0; 2], [x, d - c])
            + 2.0 * hinge(side, front, [e, d])
            + hinge(front, [0.0, 1.0 / d], [e, 0.0])
    };
    for edge in [0.02, 0.05, 0.12] {
        let bolt = HeldBolt {
            arm: 0.04,
            edge,
            backed: true,
        };
        let mut least = Real::INFINITY;
        for i in 1..400 {
            for j in 1..400 {
                least = least.min(by_hand(i as Real * 5e-4, j as Real * 1e-3, 0.04, edge));
            }
        }
        let work = bolt.straight().unwrap().work;
        assert!(work <= least && work > least * (1.0 - 1e-4));
        // Without a support behind, the edge can go farther and the plate is weaker.
        let free = HeldBolt {
            backed: false,
            ..bolt
        };
        assert!(free.straight().unwrap().work < work);
    }
    close(HeldBolt::fan(), 4.0 * PI, 1e-15);
    // A fan built from many triangles tends to it from above.
    let count = 200;
    let mut fan = Mechanism {
        nodes: vec![Node {
            at: [0.0, 0.0],
            lift: 1.0,
        }],
        pieces: Vec::new(),
        fixed: Vec::new(),
    };
    for i in 0..count {
        let angle = 2.0 * PI * i as Real / count as Real;
        fan.nodes.push(Node {
            at: [0.3 * math::cos(angle), 0.3 * math::sin(angle)],
            lift: 0.0,
        });
        let next = (i + 1) % count + 1;
        fan.pieces.push(vec![0, i + 1, next]);
        fan.fixed.push([i + 1, next]);
    }
    let work = fan.work().unwrap();
    assert!(work > 4.0 * PI && work < 4.0 * PI * 1.0002);
    // A piece that does not stay flat, and a corner that hides a hinge.
    let node = |x: Real, y: Real, lift: Real| Node { at: [x, y], lift };
    let bent = Mechanism {
        nodes: vec![
            node(0.0, 0.0, 0.0),
            node(1.0, 0.0, 0.0),
            node(1.0, 1.0, 1.0),
            node(0.0, 1.0, 0.0),
        ],
        pieces: vec![vec![0, 1, 2, 3]],
        fixed: vec![],
    };
    assert!(bent.work().is_err());
    let hidden = Mechanism {
        nodes: vec![
            node(0.0, 0.0, 0.0),
            node(2.0, 0.0, 0.0),
            node(1.0, 1.0, 1.0),
            node(1.0, 0.0, 0.0),
            node(1.0, -1.0, 0.0),
            node(2.0, -1.0, 0.0),
        ],
        pieces: vec![vec![0, 1, 2], vec![3, 1, 5, 4]],
        fixed: vec![],
    };
    assert!(hidden.work().is_err());
}

fn bolts(points: &[Point], diameter: Real, hole: Real) -> Vec<Bolt> {
    let bolt = |at: &Point| Bolt {
        at: *at,
        diameter,
        hole,
    };
    points.iter().map(bolt).collect()
}

#[test]
fn block_shear_of_the_aisc_flange_plate() {
    // Design Examples 15.1, II.B-1, in kips and inches: 3/4 × 7 in plate, two lines of four
    // bolts 4 in apart, 3 in along, 1.5 in to the edges, 1 in holes with their allowance.
    let plate = Plate::new(
        vec![[0.0, -3.5], [15.0, -3.5], [15.0, 3.5], [0.0, 3.5]],
        0.75,
    );
    let plate = plate.unwrap();
    let places: Vec<Point> = (0..4)
        .flat_map(|i| [-2.0, 2.0].map(|y| [13.5 - 3.0 * i as Real, y]))
        .collect();
    let bolts = bolts(&places, 0.875, 1.0);
    let stress = TearStress {
        tension: 0.75 * 58.0,
        shear_net: 0.75 * 0.6 * 58.0,
        shear_gross: 0.75 * 0.6 * 36.0,
    };
    let tear =
        |attached: &[usize]| block_shear(&plate, &bolts, [2.0, 0.0], stress, attached).unwrap();
    // Case 1: both outer blocks. 320 kips.
    let outer = tear(&[1]);
    close(outer.strength, 320.0, 0.5);
    assert_eq!(outer.torn, [0, 2]);
    // Case 3: one shear plane, with an area of 7.88 in².
    let one = tear(&[0]);
    close(one.shear_gross, 7.88, 0.006);
    assert_eq!(one.torn, [1, 2]);
    // Nothing held: the net section of 3.75 in².
    let net = tear(&[]);
    close(net.tension_area, 3.75, 1e-12);
    close(net.strength, 0.75 * 58.0 * 3.75, 1e-9);
    // With weak shear the bolts tear out line by line.
    let weak = TearStress {
        shear_net: 1.0,
        shear_gross: 1.0,
        ..stress
    };
    let lines = block_shear(&plate, &bolts, [1.0, 0.0], weak, &[]).unwrap();
    assert!(lines.torn.is_empty());
    close(lines.strength, 4.0 * 0.75 * 7.0, 1e-9);
    assert!(block_shear(&plate, &bolts, [1.0, 0.0], weak, &[3]).is_err());
}

#[test]
fn block_shear_is_the_least_of_all_the_cuts_whatever_the_axes() {
    // Three uneven lines in a plate turned 0.4 rad; every set of torn gaps by hand.
    let (s, c) = math::sin_cos(0.4);
    let turn = |[x, y]: Point| [x * c - y * s, x * s + y * c];
    let corners = [[0.0, -0.06], [0.3, -0.06], [0.3, 0.17], [0.0, 0.17]];
    let plate = Plate::new(corners.map(turn).to_vec(), 0.01).unwrap();
    let places = [
        [0.26, 0.0],
        [0.2, 0.0],
        [0.255, 0.05],
        [0.17, 0.12],
        [0.23, 0.12],
    ];
    let bolts = bolts(&places.map(turn), 0.02, 0.022);
    let hole = 0.022;
    let cochrane = |g: Real, s: Real| g + s * s / (4.0 * g) - hole;
    let gaps = [
        0.06 - hole / 2.0,
        cochrane(0.05, 0.055).min(math::hypot(0.05, 0.055) - hole),
        cochrane(0.07, 0.085).min(math::hypot(0.07, 0.085) - hole),
        0.05 - hole / 2.0,
    ];
    let lines = [(0.1, 1.5), (0.045, 0.5), (0.13, 1.5)];
    for (tension, shear_net, shear_gross) in [
        (400e6, 240e6, 150e6),
        (300e6, 100e6, 200e6),
        (900e6, 200e6, 160e6),
    ] {
        let mut least = Real::INFINITY;
        for set in 0..16 {
            let torn = |g: usize| set >> g & 1 == 1;
            let pull: Real = (0..4).filter(|g| torn(*g)).map(|g| gaps[g]).sum();
            let (mut gross, mut net) = (0.0, 0.0);
            for (i, (length, holes)) in lines.iter().enumerate() {
                let planes = 2 - torn(i) as usize - torn(i + 1) as usize;
                gross += planes as Real * length;
                net += planes as Real * (length - holes * hole);
            }
            let shear = (shear_gross * gross).min(shear_net * net);
            least = least.min(0.01 * (tension * pull + shear));
        }
        let stress = TearStress {
            tension,
            shear_net,
            shear_gross,
        };
        let found = block_shear(&plate, &bolts, turn([1.0, 0.0]), stress, &[]).unwrap();
        close(found.strength, least, 1e-6 * least);
    }
}

#[test]
fn bearing_follows_the_force_of_each_bolt() {
    let plate = Plate::new(vec![[0.0, 0.0], [0.2, 0.0], [0.2, 0.1], [0.0, 0.1]], 0.01).unwrap();
    let bolts = bolts(&[[0.16, 0.05], [0.09, 0.05], [0.04, 0.068]], 0.02, 0.022);
    let clear = |i: usize, to: Point| clear_distance(&plate, &bolts, i, to).unwrap();
    close(clear(0, [1.0, 0.0]), 0.04 - 0.011, 1e-12);
    close(clear(1, [3.0, 0.0]), 0.07 - 0.022, 1e-12);
    // At 45° the nearest side of the strip reaches the top edge first.
    let slanted = 0.05 * math::sqrt(2.0) - 0.011 - 0.011;
    close(clear(1, [-1.0, 1.0]), slanted, 1e-12);
    // A hole 18 mm aside is in front of the strip only in part.
    let partly = 0.05 - math::sqrt(0.011 * 0.011 - 0.007 * 0.007) - 0.011;
    close(clear(2, [1.0, 0.0]), partly, 1e-12);
    let stress = BearingStress {
        crushing: 900e6,
        tearing: 450e6,
    };
    let forces = [[50e3, 0.0], [0.0, 0.0], [0.0, 30e3]];
    let found = bearing(&plate, &bolts, &forces, stress).unwrap();
    close(found[0].unwrap().strength(), 450e6 * 0.029 * 0.01, 1e-6);
    assert!(found[1].is_none());
    close(found[2].unwrap().clear, 0.032 - 0.011, 1e-12);
    close(found[2].unwrap().crushing, 180e3, 1e-6);
    assert!(bearing(&plate, &bolts, &forces[..2], stress).is_err());
}

#[test]
fn whitmore_width_of_the_aisc_gusset_and_its_edges() {
    // Design Examples 15.1, II.C-3: 5.5 in gage and 12 in of bolts at 30° give 19.4 in.
    let plate = Plate::rectangle([60.0, 40.0], 0.375).unwrap();
    let points: Vec<Point> = (0..5)
        .flat_map(|i| [-2.75, 2.75].map(|y| [-10.0 + 3.0 * i as Real, y]))
        .collect();
    let found = whitmore(&plate, &points, [1.0, 0.0], PI / 6.0).unwrap();
    close(found.width, 19.4, 0.05);
    close(found.ends[0][0], 2.0, 1e-12);
    // Near an edge the section loses what falls outside, on that side only.
    let high: Vec<Point> = points.iter().map(|p| [p[0], p[1] + 15.0]).collect();
    let cut = whitmore(&plate, &high, [1.0, 0.0], PI / 6.0).unwrap();
    close(cut.spread, found.width, 1e-12);
    close(cut.width, found.width / 2.0 + 5.0, 1e-12);
    // The other way, the first row is the last one.
    let back = whitmore(&plate, &points, [-1.0, 0.0], PI / 6.0).unwrap();
    close(back.ends[0][0], -10.0, 1e-12);
    assert!(whitmore(&plate, &points, [1.0, 0.0], PI / 2.0).is_err());
}

/// Yield line parameters of the design guides 4 and 39 of the AISC for four bolts with a stiffener,
/// and for eight. The engine looks for the least pattern, so it cannot pass any of theirs. Near the
/// free edge it is lower by exactly one of their terms, `b h / (4 de)`: a hinge along the outermost
/// bolts, that the least pattern does not need because the strip up to the edge stays flat.
#[test]
fn a_ribbed_end_plate_is_not_above_the_published_patterns() {
    // Table 5-11 of the second one, for the edge nearer than s and farther than it.
    let near = |b: Real, g: Real, [pfo, pfi, de]: [Real; 3], [h1, h2]: [Real; 2]| {
        let s = 0.5 * math::sqrt(b * g);
        b / 2.0 * (h1 * (1.0 / pfo + 0.5 / de) + h2 * (1.0 / pfi + 1.0 / s))
            + 2.0 / g * (h1 * (pfo + de) + h2 * (pfi + s))
    };
    let far = |b: Real, g: Real, [pfo, pfi]: [Real; 2], [h1, h2]: [Real; 2]| {
        let s = 0.5 * math::sqrt(b * g);
        b / 2.0 * (h1 * (1.0 / pfo + 1.0 / s) + h2 * (1.0 / pfi + 1.0 / s))
            + 2.0 / g * (h1 * (pfo + s) + h2 * (pfi + s))
    };
    let plate = |b: Real, g: Real, [pfo, pfi, de]: [Real; 3], [h1, h2]: [Real; 2]| {
        let plate = EndPlate {
            width: b,
            gage: g,
            flange: [h2 + pfi, h1 - pfo],
            outer: Some(h1),
            rib: Some(Rib {
                end: h1 + de,
                beyond: vec![],
            }),
            inner: vec![h2],
        };
        let found = plate.moment().unwrap();
        close(2.0 * found.mechanism.work().unwrap(), found.work, 1e-9);
        found.work / 4.0
    };
    // Example 5.3-2 of the second one: 233 in.
    let (sizes, rows) = ([2.75, 2.0, 1.75], [26.5, 20.9]);
    let published = near(9.0, 5.75, sizes, rows);
    close(published, 233.0, 0.5);
    let found = plate(9.0, 5.75, sizes, rows);
    close(
        found,
        published - 9.0 * 26.5 / (4.0 * 1.75),
        1e-3 * published,
    );
    // Far from the edge it is the same pattern as beside a web.
    let (sizes, rows) = ([2.5, 1.75, 30.0], [26.3, 21.9]);
    let published = far(8.0, 3.0, [2.449, 1.75], rows);
    let found = plate(8.0, 3.0, sizes, rows);
    close(found, published, 2e-3 * published);
    let bare = EndPlate {
        width: 9.0,
        gage: 5.75,
        flange: [22.9, 23.75],
        outer: Some(26.5),
        rib: None,
        inner: vec![20.9],
    };
    let mut last = bare.moment().unwrap().work / 4.0;
    // The rib helps, and more plate above the bolts too, until the edge no longer matters.
    for de in [0.75, 1.75, 3.0, 5.0, 8.0, 12.0, 20.0] {
        let own = plate(9.0, 5.75, [2.75, 2.0, de], [26.5, 20.9]);
        assert!(own >= last * (1.0 - 1e-6), "{own} {last}");
        last = own;
    }

    // Eight bolts, example 6.3-3 of the second one, equation 6-10.
    let (b, g, pfo, pfi, pb, de): (Real, Real, Real, Real, Real, Real) =
        (12.0, 6.0, 2.0, 2.0, 3.75, 1.75);
    let h = [41.2, 37.45, 32.5, 28.75];
    let s = 0.5 * math::sqrt(b * g);
    let published = b / 2.0 * (0.5 * h[0] / de + h[1] / pfo + h[2] / pfi + h[3] / s)
        + 2.0 / g
            * (h[0] * (de + 0.75 * pb)
                + h[1] * (pfo + 0.25 * pb)
                + h[2] * (pfi + 0.75 * pb)
                + h[3] * (s + 0.25 * pb))
        + g;
    let eight = EndPlate {
        width: b,
        gage: g,
        flange: [h[2] + pfi, h[1] - pfo],
        outer: Some(h[1]),
        rib: Some(Rib {
            end: h[0] + de,
            beyond: vec![h[0]],
        }),
        inner: vec![h[2], h[3]],
    };
    let found = eight.moment().unwrap().work / 4.0;
    close(found, published - b * h[0] / (4.0 * de), 1e-3 * published);

    for (outer, beyond, end) in [
        (None, vec![], 30.0),
        (Some(26.5), vec![26.0], 30.0),
        (Some(26.5), vec![], 26.0),
    ] {
        let wrong = EndPlate {
            outer,
            rib: Some(Rib { end, beyond }),
            ..bare.clone()
        };
        assert_eq!(wrong.check().unwrap_err().code, "ENG-E-0010");
    }
}

/// The moment with an axial force is that of both forces of the flanges, and it stops where the
/// compression does.
#[test]
fn an_axial_force_moves_the_moment_to_the_pressed_flange() {
    let (depth, top) = (0.5, 0.56);
    for (moment, axial) in [
        (200e3, 90e3),
        (200e3, -300e3),
        (30e3, -100e3),
        (90e3, 200e3),
    ] {
        // Forces of both flanges, tension positive.
        let pull = axial / 2.0 + moment / depth;
        let found = moment_with_axial(moment, axial, depth / 2.0, top).unwrap();
        close(found, pull.max(0.0) * depth, 1e-6);
    }
    let both = moment_with_axial(10e3, 200e3, 0.25, top).unwrap_err();
    assert!(both.message.contains("both flanges"), "{}", both.message);
    // The other flange is the pulled one.
    assert_eq!(moment_with_axial(-100e3, 90e3, 0.25, top).unwrap(), 0.0);
    assert!(moment_with_axial(1.0, 1.0, 0.6, top).is_err());
}
