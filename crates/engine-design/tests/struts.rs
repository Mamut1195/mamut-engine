//! Struts and ties against equilibrium by hand; see `provenance/ENG-SEC-009.md`.
use engine_core::math;
use engine_design::struts::{
    strut_width, Concrete, Grid, Part, Truss, TrussBar, TrussStrength, Zone,
};

const PINNED: [bool; 2] = [true, true];

fn close(actual: f64, expected: f64) {
    let error = (actual - expected).abs();
    assert!(error <= 1e-9 * expected.abs(), "{actual} != {expected}");
}

/// Wall of 4 by 3 m with both diagonals. `chord` joins the top corners.
fn wall(chord: f64, scale: f64) -> Truss {
    let bars = vec![
        TrussBar::tie([0, 2], 48.0 * scale),
        TrussBar::strut([1, 3], 1000.0 * scale),
        TrussBar::strut([2, 3], chord * scale),
        TrussBar::strut([1, 2], 100.0 * scale),
        TrussBar::tie([3, 0], 50.0 * scale),
    ];
    let nodes = vec![[0.0, 0.0], [4.0, 0.0], [0.0, 3.0], [4.0, 3.0]];
    Truss::new(nodes, bars, vec![(0, PINNED), (1, PINNED)]).unwrap()
}

fn resisted(truss: &Truss, fixed: &[(usize, [f64; 2])], load: [f64; 2]) -> TrussStrength {
    truss.strength(fixed, &[(2, load)]).unwrap().unwrap()
}

#[test]
fn two_paths_add_what_each_one_resists() {
    // The edge tie limits the strut to 48 / 0.6 = 80 and the other diagonal gives its 50.
    let strength = resisted(&wall(1000.0, 1.0), &[], [2.0, 0.0]);
    close(strength.factor, 0.8 * 130.0 / 2.0);
    for (force, expected) in strength
        .forces
        .iter()
        .zip([48.0, -30.0, -40.0, -80.0, 50.0])
    {
        close(*force, expected);
    }
    close(strength.reactions[0][0] + strength.reactions[1][0], -104.0);
    // Moment about the first corner.
    close(4.0 * strength.reactions[1][1], 3.0 * 104.0);
    // The chord only lets 24 / 0.8 = 30 reach the second diagonal.
    close(
        resisted(&wall(24.0, 1.0), &[], [2.0, 0.0]).factor,
        0.8 * 110.0 / 2.0,
    );
}

#[test]
fn units_and_a_bar_of_huge_strength_do_not_change_the_result() {
    for scale in [1e-6, 1e9] {
        let strength = resisted(&wall(1000.0, scale), &[], [2.0, 0.0]);
        close(strength.factor, 52.0 * scale);
    }
    close(resisted(&wall(1e15, 1.0), &[], [2.0, 0.0]).factor, 52.0);
}

#[test]
fn fixed_loads_count_once_and_can_exceed_the_truss() {
    // Gravity of 6 relieves the tie: the strut reaches (48 + 6) / 0.6 = 90.
    let gravity = [(2, [0.0, -6.0])];
    let strength = resisted(&wall(1000.0, 1.0), &gravity, [2.0, 0.0]);
    close(strength.factor, 0.8 * 140.0 / 2.0);
    let uplift = |force| wall(1000.0, 1.0).strength(&[(2, [0.0, force])], &[(2, [1.0, 0.0])]);
    assert!(uplift(48.1).unwrap().is_none());
    // With the tie used up, only the second diagonal is left.
    close(uplift(48.0).unwrap().unwrap().factor, 40.0);
}

#[test]
fn a_load_that_no_strut_balances_has_no_strength() {
    // Towards the other side, the strut would pull and the ties push.
    let strength = resisted(&wall(1000.0, 1.0), &[], [-1.0, 0.0]);
    assert!(strength.factor.abs() < 1e-9);
    // A load on a support says nothing about the truss.
    assert!(wall(1.0, 1.0).strength(&[], &[(0, [1.0, 0.0])]).is_err());
}

#[test]
fn diagonal_bars_carry_the_shear_of_a_coupling_beam() {
    // The right end moves up without turning: V = 2 T sin(α), whatever the span.
    let both = |nodes, strength| TrussBar {
        nodes,
        compression: strength,
        tension: strength,
    };
    let nodes = vec![[0.0, 0.0], [0.0, 0.6], [1.5, 0.0], [1.5, 0.6]];
    let truss = Truss::new(
        nodes,
        vec![
            both([0, 3], 700.0),
            both([1, 2], 700.0),
            both([2, 3], 5000.0),
        ],
        vec![
            (0, PINNED),
            (1, PINNED),
            (2, [true, false]),
            (3, [true, false]),
        ],
    )
    .unwrap();
    let strength = truss.strength(&[], &[(3, [0.0, -1.0])]).unwrap().unwrap();
    close(strength.factor, 2.0 * 700.0 * 0.6 / math::hypot(1.5, 0.6));
}

/// Fan of struts from a loaded corner to every foot, each foot held by its own vertical bar at
/// the top. The largest load is a sum that needs no optimization.
#[test]
fn many_panels_add_up() {
    let (panels, height) = (12, 2.0);
    let mut nodes = vec![];
    let mut supports = vec![];
    for i in 0..=panels {
        nodes.push([f64::from(i), 0.0]);
        nodes.push([f64::from(i), height]);
        supports.push((2 * i as usize, PINNED));
    }
    let mut bars = vec![];
    let mut expected = 0.0;
    for i in 0..panels as usize {
        // Chord, web tie, and strut of the panel; the tie or the strut governs in turns.
        let tie = 40.0 + 7.0 * ((i * 5) % 11) as f64;
        let strut = 60.0 + 9.0 * ((i * 7) % 13) as f64;
        bars.push(TrussBar::strut([2 * i + 1, 2 * i + 3], 1e5));
        bars.push(TrussBar::tie([2 * i, 2 * i + 1], tie));
        bars.push(TrussBar::strut([2 * i + 1, 2 * i + 2], strut));
        let length = math::hypot(1.0, height);
        expected += strut.min(tie * length / height) / length;
    }
    let truss = Truss::new(nodes, bars, supports).unwrap();
    let strength = truss.strength(&[], &[(1, [1.0, 0.0])]).unwrap().unwrap();
    close(strength.factor, expected);
}

#[test]
fn width_of_a_strut_at_a_node_and_wrong_trusses() {
    // Projection of both faces across a strut with slope 3:4.
    close(
        strut_width(0.4, 0.2, math::atan2(3.0, 4.0)).unwrap(),
        0.4 * 0.6 + 0.2 * 0.8,
    );
    assert!(strut_width(0.4, 0.2, 2.0).is_err());
    let nodes = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 0.0]];
    let build = |bar| Truss::new(nodes.clone(), vec![bar], vec![]).is_err();
    assert!(build(TrussBar::tie([0, 3], 1.0)));
    assert!(build(TrussBar::tie([0, 2], 1.0)));
    assert!(build(TrussBar::tie([0, 1], 0.0)));
    assert!(build(TrussBar::strut([0, 1], -1.0)));
    assert!(!build(TrussBar::strut([0, 1], 1.0)));
}

/// Irregular trusses with many more bars than needed. Splitting each bar in two changes the
/// path to the solution, not the solution.
#[test]
fn irregular_trusses_do_not_depend_on_how_their_bars_are_listed() {
    let mut state: u64 = 7;
    let mut random = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 40) as f64 / (1u64 << 24) as f64
    };
    for case in 0..12 {
        let (columns, rows) = (5, 4);
        let place = |i: usize| ((i % columns) as f64, (i / columns) as f64 * 0.8);
        let nodes: Vec<[f64; 2]> = (0..columns * rows)
            .map(|i| [place(i).0 + 0.3 * random(), place(i).1 + 0.3 * random()])
            .collect();
        let (mut whole, mut halves) = (vec![], vec![]);
        for a in 0..nodes.len() {
            for b in a + 1..nodes.len() {
                let length = math::hypot(nodes[a][0] - nodes[b][0], nodes[a][1] - nodes[b][1]);
                if length < 1.7 {
                    let bar = TrussBar {
                        nodes: [a, b],
                        compression: 1e3 * (0.1 + random()),
                        tension: if random() < 0.5 { 0.0 } else { 1e3 * random() },
                    };
                    whole.push(bar);
                    for part in [0.3, 0.7] {
                        halves.push(TrussBar {
                            nodes: [b, a],
                            compression: part * bar.compression,
                            tension: part * bar.tension,
                        });
                    }
                }
            }
        }
        halves.reverse();
        let load = [(15, [1.0, 0.0]), (19, [0.0, -2.0])];
        let gravity = [(17, [0.0, -50.0])];
        let supports = vec![(0, PINNED), (2, [false, true]), (4, PINNED)];
        let factor = |bars| {
            let truss = Truss::new(nodes.clone(), bars, supports.clone()).unwrap();
            let strength = truss.strength(&gravity, &load);
            strength
                .unwrap_or_else(|e| panic!("case {case}: {e:?}"))
                .unwrap()
                .factor
        };
        let factors = [factor(whole), factor(halves)];
        assert!(
            (factors[0] - factors[1]).abs() < 1e-8 * factors[0].max(1.0),
            "{case}: {factors:?}"
        );
    }
}

/// Part of 4 m by 0.2 m held at x = 0, with nodes of 0.4 m.
fn concrete(count: usize, node_stress: f64) -> Concrete {
    let zone = Zone {
        size: [0.4, 0.4],
        stress: node_stress,
    };
    Concrete {
        thickness: 0.2,
        strut_stress: 10e6,
        faces: [-2.0, 2.0],
        zones: vec![zone; count],
    }
}

const FEET: [[f64; 2]; 4] = [[0.0, -1.8], [0.0, 1.8], [3.0, -1.8], [3.0, 1.8]];

/// The strut goes 3 m along x and 3.6 m along y.
#[test]
fn the_size_of_struts_and_nodes_limits_the_load() {
    let points = FEET[..3].to_vec();
    let shear = |node_stress, size: [f64; 2]| {
        let mut concrete = concrete(3, node_stress);
        concrete.zones[2].size = size;
        let bars = vec![
            TrussBar::strut([1, 2], concrete.strut(&points, [1, 2]).unwrap()),
            TrussBar::tie([0, 2], 1e9),
        ];
        let truss = Truss::new(points.clone(), bars, vec![(0, PINNED), (1, PINNED)]).unwrap();
        resisted(&truss.within(&concrete).unwrap(), &[], [0.0, 1.0]).factor
    };
    // Strut: 2 MN/m by its width, and the shear is its part along y.
    let squared = 3.0 * 3.0 + 3.6 * 3.6;
    close(
        shear(50e6, [0.4, 0.4]),
        2e6 * 0.4 * (3.0 + 3.6) * 3.6 / squared,
    );
    // The upper node is the narrow one, and its sides are not alike.
    close(
        shear(50e6, [0.2, 0.3]),
        2e6 * (3.0 * 0.3 + 3.6 * 0.2) * 3.6 / squared,
    );
    // Face along x of the node, on which all the shear pushes.
    close(shear(8e6, [0.4, 0.4]), 8e6 * 0.2 * 0.4);
    // With a narrow bearing, the force along x governs: 3 / 3.6 of the shear.
    close(shear(8e6, [0.4, 0.3]), 8e6 * 0.2 * 0.3 * 1.2);
}

/// Bars that push on the same face of a node add up.
#[test]
fn bars_share_the_face_of_a_node() {
    let concrete = concrete(4, 8e6);
    let strut = |nodes| TrussBar::strut(nodes, concrete.strut(&FEET, nodes).unwrap());
    let bars = vec![strut([1, 2]), strut([1, 3]), TrussBar::tie([0, 2], 1e9)];
    // The free corner needs something along y.
    let supports = vec![(0, PINNED), (1, PINNED), (3, [false, true])];
    let truss = Truss::new(FEET.to_vec(), bars, supports).unwrap();
    let truss = truss.within(&concrete).unwrap();
    // The chord brings 1 for each 1 of shear, and the strut 3 / 3.6.
    let load = [(2, [0.0, 1.0]), (3, [-1.0, 0.0])];
    let strength = truss.strength(&[], &load).unwrap().unwrap();
    close(strength.factor, 8e6 * 0.2 * 0.4 / (1.0 + 3.0 / 3.6));
    close(strength.faces[1], 1.0);
    // Along y, where all the shear pushes.
    close(strength.faces[2], strength.factor / (8e6 * 0.2 * 0.4));
}

/// Two struts that cross use the same concrete.
#[test]
fn crossed_struts_share_their_concrete() {
    let concrete = concrete(4, 1e9);
    let diagonal = concrete.strut(&FEET, [0, 3]).unwrap();
    let bars = vec![
        TrussBar::strut([0, 3], diagonal),
        TrussBar::strut([1, 2], diagonal / 2.0),
        TrussBar::tie([2, 3], 1e9),
    ];
    let truss = Truss::new(FEET.to_vec(), bars, vec![(0, PINNED), (1, PINNED)]).unwrap();
    let load = [(2, [-1.0, 0.0]), (3, [-1.0, 0.0])];
    let factor = |truss: &Truss| truss.strength(&[], &load).unwrap().unwrap().factor;
    let slope = 3.0 / math::hypot(3.0, 3.6);
    // Alone, the weaker one governs. Together, C / D + C / (D / 2) = 1.
    close(factor(&truss), diagonal / 2.0 * slope);
    close(
        factor(&truss.within(&concrete).unwrap()),
        diagonal / 3.0 * slope,
    );
}

#[test]
fn nodes_that_do_not_fit_are_rejected() {
    let bars = || vec![TrussBar::tie([0, 2], 1.0)];
    let within = |points: Vec<[f64; 2]>, concrete: &Concrete| {
        let count = points.len();
        let truss = Truss::new(points, bars(), vec![]).unwrap();
        let fault = truss.within(concrete).map(|_| count).unwrap_err();
        fault.message
    };
    let mut points = FEET.to_vec();
    points[3][1] = 1.81;
    assert!(within(points.clone(), &concrete(4, 1e6)).contains("does not fit"));
    points[3] = [2.7, -1.5];
    assert!(within(points.clone(), &concrete(4, 1e6)).contains("overlap"));
    assert!(within(points, &concrete(3, 1e6)).contains("one zone"));
}

#[test]
fn a_grid_draws_a_wall() {
    let grid = |faces, planes: Vec<f64>, columns| Grid {
        planes,
        faces,
        node: [0.4, 0.4],
        columns,
    };
    // 3.6 m by 3 m is near 45° with one bay, and 7.6 m by 3 m with three.
    let layout = grid([-2.0, 2.0], vec![3.0], None).layout().unwrap();
    assert_eq!(layout.nodes, FEET);
    let names: Vec<_> = layout.bars.iter().map(|b| (b.name(), b.nodes)).collect();
    let expected = [
        ("edge0.1", [0, 2]),
        ("edge1.1", [1, 3]),
        ("floor0.1", [2, 3]),
        ("rising0.1", [0, 3]),
        ("falling0.1", [1, 2]),
    ];
    assert_eq!(names, expected.map(|(n, nodes)| (n.to_owned(), nodes)));
    let wide = grid([0.0, 8.0], vec![3.0, 5.0], None).layout().unwrap();
    assert_eq!((wide.columns, wide.nodes.len()), (4, 12));
    assert_eq!(wide.node_name(6), "node2.1");
    let webs = wide.bars.iter().filter(|b| b.part == Part::Web).count();
    assert_eq!(webs, 4);
    for (faces, planes, columns) in [
        ([0.0, 0.7], vec![3.0], None),
        ([0.0, 4.0], vec![], None),
        ([0.0, 4.0], vec![3.0, 3.0], None),
        ([0.0, 4.0], vec![3.0], Some(1)),
        ([0.0, 4.0], vec![3.0], Some(usize::MAX)),
    ] {
        assert!(grid(faces, planes, columns).layout().is_err());
    }
}
