//! Forces in a pile cap: statics by hand, both sides of a section, and the nodes of the struts.
use engine_core::math;
use engine_geo::pile::cap::*;
use engine_geo::pile::group::Load;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1.0),
        "{actual} vs {expected}"
    );
}

fn up(center: Point, force: f64, shape: Shape, level: f64) -> Patch {
    let load = Load {
        force: [0.0, 0.0, force],
        moment: [0.0; 3],
    };
    Patch {
        center,
        level,
        shape,
        load,
    }
}

const SQUARE: Shape = Shape::Rectangle {
    size: [0.4, 0.4],
    angle: 0.0,
};

/// Cap of 3.0 × 2.0 m on four piles at (±1, ±0.6), 0.8 m thick, with an uneven column load.
fn cap(weight: f64, pile: Shape) -> Cap {
    let reactions = [
        ([1.0, 0.6], 700e3),
        ([-1.0, 0.6], 500e3),
        ([-1.0, -0.6], 350e3),
        ([1.0, -0.6], 550e3),
    ];
    let mut patches: Vec<Patch> = reactions.map(|(at, r)| up(at, r, pile, 0.0)).to_vec();
    let vertical = 2100e3 - weight * 6.0;
    // Moments that balance the piles: Σ R·y and −Σ R·x, with the opposite sign on the column.
    patches.push(Patch {
        load: Load {
            force: [0.0, 0.0, -vertical],
            moment: [-0.6 * 300e3, 400e3, 0.0],
        },
        ..up([0.0, 0.0], 0.0, SQUARE, 0.8)
    });
    let outline = vec![[1.5, 1.0], [-1.5, 1.0], [-1.5, -1.0], [1.5, -1.0]];
    Cap::new(outline, weight, patches).unwrap()
}

#[test]
fn sections_by_hand_and_from_both_sides() {
    let round = Shape::Circle { diameter: 0.3 };
    let cap = cap(25e3, round);
    let rest = cap.out_of_balance([0.3, -0.2, 0.1]).unwrap();
    assert!(
        rest.force
            .iter()
            .chain(&rest.moment)
            .all(|v| v.abs() < 1e-6),
        "{rest:?}"
    );
    // Face of the column toward +x: two piles at 0.8 m and the weight of 1.3 × 2 m.
    let face = cap.section([0.2, 0.0], [2.0, 0.0], 0.4).unwrap();
    close(face.shear, 1250e3 - 25e3 * 2.6, 1e-12);
    close(face.moment, 1250e3 * 0.8 - 25e3 * 2.6 * 0.65, 1e-9);
    close(face.width, 2.0, 1e-14);
    // From the other side the shear changes its sign and the moment stays.
    let back = cap.section([0.2, 0.0], [-1.0, 0.0], 0.4).unwrap();
    close(back.shear, -face.shear, 1e-9);
    close(back.moment, face.moment, 1e-9);
    // Oblique section through everything, from both sides.
    let one = cap.section([0.1, 0.1], [0.6, -0.8], 0.4).unwrap();
    let other = cap.section([0.1, 0.1], [-0.6, 0.8], 0.4).unwrap();
    close(one.shear, -other.shear, 1e-9);
    close(one.moment, other.moment, 1e-9);
    // Half of a pile beyond the section, and the segment of a circle at a quarter of its height.
    let half = cap.section([1.0, 0.0], [1.0, 0.0], 0.4).unwrap();
    close(half.shear, 625e3 - 25e3, 1e-9);
    let quarter = cap.section([1.075, 0.0], [1.0, 0.0], 0.4).unwrap();
    let pi = std::f64::consts::PI;
    let segment = 1.0 / 3.0 - math::sqrt(3.0) / (4.0 * pi);
    close(quarter.shear + 25e3 * 2.0 * 0.425, 1250e3 * segment, 1e-4);
    assert!(cap.section([1.6, 0.0], [1.0, 0.0], 0.4).is_err());
}

#[test]
fn horizontal_forces_bend_by_their_level() {
    // One pile that pushes outward at the bottom with a moment, held by the column.
    let mut pile = up([1.0, 0.0], 100e3, SQUARE, 0.0);
    pile.load.force[0] = 30e3;
    pile.load.moment[1] = -12e3;
    let mut column = up([0.0, 0.0], -100e3, SQUARE, 0.8);
    column.load.force[0] = -30e3;
    // Σ about the column at its top: x·Fz and −(−0.8)·Fx turn about −y and −y.
    column.load.moment[1] = 100e3 + 30e3 * 0.8 + 12e3;
    let outline = vec![[-0.5, -0.5], [1.5, -0.5], [1.5, 0.5], [-0.5, 0.5]];
    let cap = Cap::new(outline, 0.0, vec![pile, column]).unwrap();
    let rest = cap.out_of_balance([0.0; 3]).unwrap();
    assert!(
        rest.force
            .iter()
            .chain(&rest.moment)
            .all(|v| v.abs() < 1e-6),
        "{rest:?}"
    );
    let found = cap.section([0.5, 0.0], [1.0, 0.0], 0.4).unwrap();
    // The pull under the middle stretches the bottom, as the lift of the pile and its moment do.
    close(found.moment, 100e3 * 0.5 + 30e3 * 0.4 + 12e3, 1e-12);
    close(found.axial, 30e3, 1e-12);
}

#[test]
fn punching_around_the_column_and_a_pile() {
    let cap = cap(25e3, SQUARE);
    // Around the column, 0.35 m out with rounded corners, no pile is inside.
    let perimeter = SQUARE.outline([0.0, 0.0], 0.35, true).unwrap();
    let pi = std::f64::consts::PI;
    let area = 0.16 + 4.0 * 0.4 * 0.35 + pi * 0.35 * 0.35;
    let found = cap.inside(perimeter, [0.0, 0.0, 0.8]).unwrap();
    close(found.force[2], -(2100e3 - 150e3) - 25e3 * area, 1e-4);
    close(found.moment[0], -180e3, 1e-9);
    close(found.moment[1], 400e3, 1e-9);
    // Square corners 0.6 m out: a quarter by a half of the pile at 1.0 ± 0.2, 0.6 ± 0.2.
    let wide = SQUARE.outline([0.0, 0.0], 0.7, false).unwrap();
    let found = cap.inside(wide, [0.0, 0.0, 0.8]).unwrap();
    close(
        found.force[2],
        -1950e3 - 25e3 * 1.8 * 1.8 + 2100e3 * 0.25,
        1e-12,
    );
    // The most loaded pile near its corner: the perimeter goes past the edges.
    let corner = SQUARE.outline([1.0, 0.6], 0.35, false).unwrap();
    let found = cap.inside(corner, [1.0, 0.6, 0.0]).unwrap();
    close(found.force[2], 700e3 - 25e3 * 1.05 * 0.95, 1e-12);
}

/// Every node of the truss in equilibrium: the lower ones with their reaction, and the upper ones
/// with the load of the column and the struts between them.
fn check(piles: &[(Point, f64)], height: f64, spread: f64, found: &Struts) {
    let mut pull = vec![[0.0; 2]; piles.len()];
    for tie in &found.ties {
        assert!(tie.force >= 0.0);
        let [i, j] = tie.piles;
        let (a, b) = (piles[i].0, piles[j].0);
        let length = math::hypot(b[0] - a[0], b[1] - a[1]);
        for k in 0..2 {
            let part = tie.force * (b[k] - a[k]) / length;
            pull[i][k] += part;
            pull[j][k] -= part;
        }
    }
    let total: f64 = piles.iter().map(|p| p.1).sum();
    for ((&(at, reaction), strut), pull) in piles.iter().zip(&found.struts).zip(&pull) {
        close(strut.force * math::sin(strut.angle), reaction, 1e-12);
        let flat = strut.force * math::cos(strut.angle);
        let out = [at[0] - strut.top[0], at[1] - strut.top[1]];
        let length = math::hypot(out[0], out[1]);
        for k in 0..2 {
            let push = if length == 0.0 {
                0.0
            } else {
                flat * out[k] / length
            };
            assert!((push + pull[k]).abs() < 1e-9 * total, "{push} {}", pull[k]);
            close(
                strut.top[k],
                found.center[k] + spread * (at[k] - found.center[k]),
                1e-14,
            );
        }
        close(math::tan(strut.angle) * length, height, 1e-12);
    }
}

#[test]
fn struts_of_two_three_and_four_piles() {
    // Two piles, the classic T = N·(2l − a)/(8d) with l between piles and a the column, whose
    // struts start at a quarter of it.
    let two = [([-0.75, 0.0], 500e3), ([0.75, 0.0], 500e3)];
    let (column, height) = (0.4, 0.7);
    let found = struts(&two, height, 0.25 * column / 0.75, Ties::Sides).unwrap();
    close(
        found.ties[0].force,
        1000e3 * (2.0 * 1.5 - column) / (8.0 * height),
        1e-12,
    );
    check(&two, height, 0.25 * column / 0.75, &found);
    // Three equal piles at the corners of a triangle of side l: T = N·l/(9d).
    let l = 1.6;
    let h = l * math::sqrt(3.0) / 2.0;
    let three = [[0.0, 0.0], [l, 0.0], [0.5 * l, h]].map(|at| (at, 300e3));
    let found = struts(&three, 0.8, 0.0, Ties::Sides).unwrap();
    for tie in &found.ties {
        close(tie.force, 900e3 * l / (9.0 * 0.8), 1e-12);
    }
    check(&three, 0.8, 0.0, &found);
    // Four equal piles: ties of N·l/(8d) along the sides, and nothing in the diagonals.
    let four = [[0.8, 0.8], [-0.8, 0.8], [-0.8, -0.8], [0.8, -0.8]].map(|at| (at, 250e3));
    let found = struts(&four, 0.8, 0.0, Ties::Sides).unwrap();
    for tie in &found.ties {
        let diagonal = (tie.piles[0] + tie.piles[1]) % 2 == 0;
        close(
            tie.force,
            if diagonal {
                0.0
            } else {
                1000e3 * 1.6 / (8.0 * 0.8)
            },
            1e-12,
        );
    }
    check(&four, 0.8, 0.0, &found);

    // Uneven reactions and places, with both choices of ties.
    let uneven = [
        ([1.0, 0.7], 700e3),
        ([-0.9, 0.6], 420e3),
        ([-1.1, -0.8], 0.0),
        ([0.8, -0.5], 390e3),
    ];
    for ties in [Ties::Sides, Ties::AllPairs] {
        check(
            &uneven,
            0.75,
            0.15,
            &struts(&uneven, 0.75, 0.15, ties).unwrap(),
        );
        check(
            &uneven[..3],
            0.75,
            0.15,
            &struts(&uneven[..3], 0.75, 0.15, ties).unwrap(),
        );
    }
    let mixed = [uneven[0], uneven[2], uneven[1], uneven[3]].map(|(at, r)| (at, r + 80e3));
    let found = struts(&mixed, 0.75, 0.0, Ties::Sides).unwrap();
    check(&mixed, 0.75, 0.0, &found);
    assert_eq!(found.ties.iter().filter(|tie| tie.force == 0.0).count(), 1);

    let code = |piles: &[(Point, f64)], ties| struts(piles, 0.7, 0.0, ties).unwrap_err().code;
    assert_eq!(
        code(&[two[0], ([0.75, 0.0], -1.0)], Ties::Sides),
        "ENG-E-0010"
    );
    assert_eq!(code(&two[..1], Ties::Sides), "ENG-E-0010");
    let inner = [three[0], three[1], three[2], ([0.8, 0.4], 1e5)];
    assert_eq!(code(&inner, Ties::Sides), "ENG-E-0010");
    assert!(struts(&inner, 0.7, 0.0, Ties::AllPairs).is_ok());
}

/// Two piles with unequal reactions: the resultant moves the seat of the column.
#[test]
fn stresses_of_the_struts_and_nodes_by_hand() {
    let piles = [([1.0, 0.0], 600e3), ([-1.0, 0.0], 200e3)];
    let truss = struts(&piles, 0.8, 0.0, Ties::Sides).unwrap();
    let round = Shape::Circle { diameter: 0.4 };
    let turned = Shape::Rectangle {
        size: [0.3, 0.5],
        angle: 0.5 * std::f64::consts::PI,
    };
    let column = Shape::Rectangle {
        size: [1.2, 0.4],
        angle: 0.0,
    };
    let shapes = [([1.0, 0.0], round), ([-1.0, 0.0], turned)];
    let found = truss.stresses(&shapes, ([0.0, 0.0], column), 0.15).unwrap();
    // 800 kN at x = 0.5, on 1.2 − 2·0.5 by 0.4 m.
    let seat = 0.2 * 0.4;
    close(found.column, 800e3 / seat, 1e-12);
    let area = std::f64::consts::PI * 0.04;
    close(found.piles[0], 600e3 / area, 1e-12);
    close(found.piles[1], 200e3 / 0.15, 1e-12);
    // The second pile shows its side of 0.3 m to the strut.
    for (i, (out, reaction, area, width)) in [(0.5, 600e3, area, 0.4), (1.5, 200e3, 0.15, 0.3)]
        .into_iter()
        .enumerate()
    {
        let long = math::hypot(out, 0.8);
        let (sin, cos) = (0.8 / long, out / long);
        let force = reaction / sin;
        close(
            found.struts[i][0],
            force / (area * sin + width * 0.15 * cos),
            1e-12,
        );
        close(found.struts[i][1], 800e3 / (seat * sin * sin), 1e-12);
    }
    // A round column: the part symmetric about the resultant, by strips.
    let found = truss
        .stresses(&shapes, ([0.3, 0.1], Shape::Circle { diameter: 0.9 }), 0.0)
        .unwrap();
    let away = math::hypot(0.2, 0.1);
    let steps = 200_000;
    let mut lens = 0.0;
    for i in 0..steps {
        let x = away + (0.45 - away) * (f64::from(i) + 0.5) / f64::from(steps);
        lens += 4.0 * math::sqrt(0.45 * 0.45 - x * x) * (0.45 - away) / f64::from(steps);
    }
    close(found.column, 800e3 / lens, 1e-6);
    // Out of it nothing holds the resultant.
    let found = truss
        .stresses(&shapes, ([0.0, 0.0], Shape::Circle { diameter: 0.9 }), 0.0)
        .unwrap();
    assert!(found.column.is_infinite() && found.struts[1][1].is_infinite());
    assert!(truss
        .stresses(&shapes[..1], ([0.0; 2], column), 0.0)
        .is_err());
    assert!(truss.stresses(&shapes, ([0.0; 2], column), -0.1).is_err());
}
