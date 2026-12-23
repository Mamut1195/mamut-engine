//! Struts and ties against equilibrium by hand; see `provenance/ENG-SEC-009.md`.
use engine_core::math;
use engine_design::struts::{strut_width, Truss, TrussBar, TrussStrength};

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
