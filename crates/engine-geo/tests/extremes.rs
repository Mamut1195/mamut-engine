//! Worst state of a box of forces that do not act together: the checks where the vertices of
//! the box are enough, by random boxes, and those where they are not, by closed forms derived
//! by hand in provenance/ENG-GEO-015.md.
use engine_core::math;
use engine_core::EngineError;
use engine_geo::bearing::{self, Case, Method, Meyerhof};
use engine_geo::footing::*;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs(),
        "{actual} vs {expected}"
    );
}

/// SplitMix64, uniform in [a, b).
struct Random(u64);

impl Random {
    fn between(&mut self, a: f64, b: f64) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        a + (b - a) * ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The part beyond 1/4 of the width of a footing of 1 m × 1 m, toward +x.
const ARM: f64 = 0.25;

/// Upward force and moment on that part.
fn beyond(plan: &Plan, load: Load) -> Option<CutLoad> {
    let line = Line {
        point: [0.5 - ARM, 0.0],
        direction: [0.0, -1.0],
    };
    match plan.contact(load).unwrap() {
        Contact::Pressed(p) => Some(plan.cut(p.plane, line).unwrap()),
        Contact::NoEquilibrium(_) => None,
    }
}

fn unit() -> Plan {
    Plan::rectangle(1.0, 1.0, [0.0, 0.0], 0.0).unwrap()
}

fn along_x(n: f64, my: f64) -> Load {
    Load {
        n,
        mx: 0.0,
        my,
        about: [0.0, 0.0],
    }
}

#[test]
fn vertices_are_enough_where_it_is_proven() {
    let mut random = Random(15);
    let (mut boxes, mut lifted) = (0, 0);
    while boxes < 400 {
        let (b, l) = (random.between(1.0, 4.0), random.between(1.0, 4.0));
        let node = [random.between(-0.2, 0.2) * b, random.between(-0.2, 0.2) * l];
        let thickness = random.between(0.0, 1.0);
        let weight = 15e3 * b * l;
        let plan = Plan::rectangle(b, l, [0.0, 0.0], 0.0).unwrap();
        // N, Mx, My, Hx, Hy of the column.
        let scale = [500e3, 100e3 * l, 100e3 * b, 80e3, 80e3];
        let mut ends = [[0.0; 5]; 2];
        for i in 0..5 {
            let middle = random.between(if i == 0 { 0.0 } else { -1.0 }, 1.0);
            let half = random.between(0.0, 0.8);
            ends[0][i] = (middle - half) * scale[i];
            ends[1][i] = (middle + half) * scale[i];
        }
        // All to make large: pressure, lifted part, overturning, sliding, uplift.
        let checks = |[n, mx, my, hx, hy]: [f64; 5]| -> Option<[f64; 5]> {
            let column = Load {
                n,
                mx: mx - thickness * hy,
                my: my + thickness * hx,
                about: node,
            };
            let whole = Load {
                n: n + weight,
                mx: column.mx - n * node[1],
                my: column.my + n * node[0],
                about: [0.0, 0.0],
            };
            let Contact::Pressed(p) = plan.contact(whole).unwrap() else {
                return None;
            };
            let apart = [
                along_x(weight, 0.0),
                Load {
                    mx: 0.0,
                    my: 0.0,
                    ..column
                },
                Load { n: 0.0, ..column },
            ];
            let edges = plan.overturning(&apart).unwrap();
            let slide = sliding(&SlidingInput {
                horizontal: [hx, hy],
                normal: whole.n,
                friction: Friction::Coefficient(0.45),
                adhesion: 0.0,
                adhesion_area: 0.0,
                passive: Some(7e3),
            })
            .unwrap();
            let uplift = plan
                .uplift(weight + n.max(0.0), 2e3, (-n).max(0.0))
                .unwrap();
            Some([
                p.max,
                -p.contact_fraction,
                edges
                    .iter()
                    .map(|e| e.overturning / e.resisting)
                    .fold(0.0, f64::max),
                slide.demand / slide.resistance,
                uplift.demand / uplift.resistance,
            ])
        };
        let mut worst = [f64::NEG_INFINITY; 5];
        let whole = (0..32).all(|v| {
            let vertex = std::array::from_fn(|i| ends[v >> i & 1][i]);
            checks(vertex).is_some_and(|c| {
                worst = std::array::from_fn(|i| worst[i].max(c[i]));
                true
            })
        });
        if !whole {
            continue;
        }
        boxes += 1;
        lifted += usize::from(worst[1] > -1.0);
        for _ in 0..40 {
            let inside = std::array::from_fn(|i| random.between(ends[0][i], ends[1][i]));
            let found = checks(inside).expect("equilibrium at the vertices is enough");
            for i in 0..5 {
                assert!(
                    found[i] <= worst[i] + 1e-9 * worst[i].abs(),
                    "check {i}: {} inside, {} at the vertices",
                    found[i],
                    worst[i]
                );
            }
        }
    }
    assert!(lifted > 100, "{lifted} boxes with part of the base lifted");
}

#[test]
fn largest_shear_is_between_the_vertices() {
    // With u the distance from the resultant to the pressed edge and a the arm, V = N·f(u),
    // f = 2a/(3u) − a²/(9u²), and N = M/(1/2 − u). dV/du = 0: 12u² − (6h + 3a)u + 2ah = 0,
    // with h = 1/2.
    let (h, plan) = (0.5, unit());
    let p = 6.0 * h + 3.0 * ARM;
    let u = (p - math::sqrt(p * p - 96.0 * ARM * h)) / 24.0;
    let f = 2.0 * ARM / (3.0 * u) - ARM * ARM / (9.0 * u * u);
    let peak = |m: f64| m * f / (h - u);
    let shear =
        |[n, my]: [f64; 2]| Ok(beyond(&plan, along_x(n, my)).map_or(f64::INFINITY, |c| c.force));
    let found = largest_in_box([222e3, 100e3], [400e3, 100e3], shear).unwrap();
    close(found.value, peak(100e3), 1e-6);
    close(found.at[0], 100e3 / (h - u), 2e-3);
    assert_eq!(found.at[1], 100e3);
    close(found.at_vertices, 222.222e3, 2e-3);
    assert!(found.value > 1.09 * found.at_vertices);
    // A wide range, with the peak in its first hundredth, and moments that tie at small N,
    // where the whole force is beyond the line.
    let found = largest_in_box([202e3, 95e3], [20e6, 100e3], |[n, my]| {
        // Less what the vertices with a large force give.
        shear([n, my]).map(|v| v - 0.25 * n)
    })
    .unwrap();
    let mut scan = f64::NEG_INFINITY;
    for i in 0..=20_000 {
        let n = 202e3 + 10.0 * f64::from(i);
        scan = scan.max(shear([n, 100e3]).unwrap() - 0.25 * n);
    }
    assert!(found.value >= scan - 1e-5 * scan, "{found:?} vs {scan}");
}

#[test]
fn smallest_upward_moment_is_between_the_vertices() {
    // M = N·g(u), g = a²/(3u) − a³/(27u²): 18u² − (9h + 3a)u + 2ah = 0, the larger root.
    let (h, plan) = (0.5, unit());
    let p = 9.0 * h + 3.0 * ARM;
    let u = (p + math::sqrt(p * p - 144.0 * ARM * h)) / 36.0;
    let least = 100e3 * (ARM * ARM / (3.0 * u) - math::powi(ARM, 3) / (27.0 * u * u)) / (h - u);
    let found = largest_in_box([230e3], [600e3], |[n]| {
        Ok(beyond(&plan, along_x(n, 100e3)).map_or(f64::INFINITY, |c| -c.moment))
    })
    .unwrap();
    close(found.value, -least, 1e-6);
    assert!(-found.at_vertices > 1.03 * least, "{found:?}");
}

#[test]
fn largest_upward_moment_about_one_axis_is_at_a_vertex() {
    let (mut random, plan) = (Random(7), unit());
    for _ in 0..300 {
        let n = random.between(100e3, 200e3);
        let min = [n, random.between(-0.49, 0.45) * n];
        let max = [
            n * random.between(1.0, 5.0),
            random.between(min[1], 0.49 * n),
        ];
        let found = largest_in_box(min, max, |[n, my]| {
            Ok(beyond(&plan, along_x(n, my)).map_or(f64::INFINITY, |c| c.moment))
        })
        .unwrap();
        assert!(found.value.is_finite());
        close(found.value, found.at_vertices, 1e-9);
    }
}

#[test]
fn sliding_with_adhesion_depends_on_where_the_node_is() {
    let plan = Plan::rectangle(2.0, 3.0, [0.0, 0.0], 0.0).unwrap();
    let (mu, adhesion) = (0.4, 70e3);
    let ratio = |n: f64, [mx, my]: [f64; 2], node: f64, [hx, hy]: [f64; 2]| {
        let load = Load {
            n,
            mx,
            my,
            about: [node, 0.0],
        };
        let Contact::Pressed(p) = plan.contact(load).unwrap() else {
            return f64::INFINITY;
        };
        let result = sliding(&SlidingInput {
            horizontal: [hx, hy],
            normal: n,
            friction: Friction::Coefficient(mu),
            adhesion,
            adhesion_area: p.contact_area,
            passive: None,
        })
        .unwrap();
        result.demand / result.resistance
    };
    // The node 0.8 m off the center and a moment M toward it. The resultant is M/N from the
    // node, so the contact is 3·3·(1 − 0.8 + M/N) m², and the resistance μN + c·9·(0.2 + M/N)
    // is least at N = √(9cM/μ).
    let m = 100e3;
    let n = math::sqrt(9.0 * adhesion * m / mu);
    let least = mu * n + adhesion * 9.0 * (0.2 + m / n);
    let found = largest_in_box([250e3], [700e3], |[n]| {
        Ok(ratio(n, [0.0, -m], 0.8, [50e3, 0.0]))
    })
    .unwrap();
    close(found.value, 50e3 / least, 1e-6);
    close(found.at[0], n, 5e-3);
    assert!(found.value > 1.05 * found.at_vertices);
    // The node over the center, with horizontal forces that also move the resultant.
    let mut random = Random(3);
    let mut lifted = 0;
    for _ in 0..100 {
        let n = random.between(100e3, 300e3);
        let scale = [0.35 * n, 0.25 * n, 0.12 * n, 0.12 * n];
        let ends: [[f64; 2]; 4] = scale.map(|s| {
            let (a, b) = (random.between(-s, s), random.between(-s, s));
            [a.min(b), a.max(b)]
        });
        let [mx, my, hx, hy] = ends;
        let found = largest_in_box(
            [n, mx[0], my[0], hx[0], hy[0]],
            [2.5 * n, mx[1], my[1], hx[1], hy[1]],
            |[n, mx, my, hx, hy]| {
                let moments = [mx - 0.6 * hy, my + 0.6 * hx];
                let found = ratio(n, moments, 0.0, [hx, hy]);
                let alone = math::hypot(hx, hy) / (mu * n + adhesion * 6.0);
                lifted += usize::from(found > 1.01 * alone);
                Ok(found)
            },
        )
        .unwrap();
        assert!(found.value.is_finite());
        close(found.value, found.at_vertices, 1e-12);
    }
    assert!(lifted > 1000);
}

#[test]
fn bearing_capacity_is_worst_between_the_vertices() {
    // Sand with little overburden: Meyerhof's weight term is zero once the load is inclined
    // more than φ, so the ratio peaks near N = H/tan φ.
    let (phi, h) = (20f64.to_radians(), 60e3);
    let ratio = |n: f64| {
        let case = Case {
            footing: bearing::Footing {
                width: 2.0,
                length: 2.0,
                full_width: 2.0,
                depth: 0.3,
                base_tilt: 0.0,
                ground_slope: 0.0,
            },
            soil: bearing::Soil {
                cohesion: 0.0,
                friction_angle: phi,
                unit_weight: 18e3,
                overburden: 4e3,
                base_adhesion: 0.0,
            },
            load: bearing::Load {
                vertical: n,
                along_width: h,
                along_length: 0.0,
            },
        };
        Ok(n / (4.0 * Meyerhof.capacity(&case)?.ultimate))
    };
    let found = largest_in_box([140e3], [400e3], |[n]| ratio(n)).unwrap();
    let mut scan: f64 = 0.0;
    for i in 0..=26_000 {
        scan = scan.max(ratio(140e3 + 10.0 * f64::from(i)).unwrap());
    }
    close(found.value, scan, 1e-6);
    close(found.at[0], h / math::tan(phi), 0.15);
    assert!(found.value > 1.03 * found.at_vertices, "{found:?}");
}

#[test]
fn climbs_to_a_peak_inside_five_ranges() {
    let peak = [3.0, -0.2, 0.9, 5.5, -7.3];
    let (min, max) = ([1.0, -1.0, 0.0, 5.0, -8.0], [6.0, 1.0, 1.0, 9.0, -7.0]);
    let search = || {
        largest_in_box(min, max, |x| {
            let d: [f64; 5] = std::array::from_fn(|i| (x[i] - peak[i]) / (max[i] - min[i]));
            // Oblique to the axes too.
            Ok(4.0 - d.iter().map(|v| v * v).sum::<f64>() - d[0] * d[1])
        })
        .unwrap()
    };
    let found = search();
    assert!(found.value <= 4.0 && found.value > 4.0 - 1e-5, "{found:?}");
    for i in 0..5 {
        assert!((found.at[i] - peak[i]).abs() < 3e-3 * (max[i] - min[i]));
    }
    assert!(
        found.at_vertices < 3.7 && found.evaluations < 800,
        "{found:?}"
    );
    assert_eq!(found, search());
}

#[test]
fn a_range_without_width_costs_nothing() {
    let found = largest_in_box([1.0, 2.0, 3.0], [1.0, 2.0, 3.0], |x| Ok(x.iter().sum())).unwrap();
    assert_eq!(found.evaluations, 1);
    assert_eq!((found.value, found.at_vertices), (6.0, 6.0));
    assert_eq!(found.at, [1.0, 2.0, 3.0]);
}

#[test]
fn a_state_that_fails_ends_the_search() {
    let mut calls = 0;
    let found = largest_in_box([0.0, 0.0], [1.0, 1.0], |[x, y]| {
        calls += 1;
        Ok(if x + y > 1.5 { f64::INFINITY } else { x })
    })
    .unwrap();
    assert_eq!(found.value, f64::INFINITY);
    assert_eq!(found.at, [1.0, 1.0]);
    assert_eq!((calls, found.evaluations), (4, 4));
    // One that fails only inside.
    let found = largest_in_box([0.0], [1.0], |[x]| {
        Ok(if (0.4..0.6).contains(&x) {
            f64::INFINITY
        } else {
            x
        })
    })
    .unwrap();
    assert_eq!((found.value, found.at_vertices), (f64::INFINITY, 1.0));
}

#[test]
fn rejects_what_it_cannot_search() {
    let code = |r: Result<Extreme<2>, EngineError>| r.unwrap_err().code;
    let sum = |[x, y]: [f64; 2]| Ok(x + y);
    for bad in [f64::NAN, f64::INFINITY] {
        assert_eq!(
            code(largest_in_box([0.0, bad], [1.0, 1.0], sum)),
            "ENG-E-0008"
        );
        assert_eq!(
            code(largest_in_box([0.0, 0.0], [1.0, bad], sum)),
            "ENG-E-0008"
        );
    }
    assert_eq!(
        code(largest_in_box([0.0, f64::MIN], [1.0, f64::MAX], sum)),
        "ENG-E-0008"
    );
    assert_eq!(
        code(largest_in_box([0.0, 1.0], [1.0, 0.9], sum)),
        "ENG-E-0010"
    );
    assert_eq!(
        code(largest_in_box([0.0, 0.0], [1.0, 1.0], |_| Ok(f64::NAN))),
        "ENG-E-0008"
    );
    let own = |_: [f64; 2]| Err(EngineError::new("ENG-E-0012", "mine"));
    assert_eq!(
        code(largest_in_box([0.0, 0.0], [1.0, 1.0], own)),
        "ENG-E-0012"
    );
}

/// Two columns 4 m apart on one footing: ten forces that do not act together.
#[test]
fn a_wide_box_is_exact_where_it_is_linear() {
    let plan = Plan::rectangle(6.0, 2.0, [3.0, 0.0], 0.0).unwrap();
    let mut random = Random(16);
    for _ in 0..50 {
        let (mut min, mut max) = (vec![], vec![]);
        for scale in [600e3, 20e3, 30e3, 900e3, 25e3, 35e3] {
            let middle = if scale > 1e5 { scale } else { 0.0 };
            let half = random.between(0.0, 0.1) * scale;
            min.push(middle - half);
            max.push(middle + half);
        }
        let shear = |f: &[f64]| {
            let column = |f: &[f64], x: f64| Column {
                load: Load {
                    n: f[0],
                    mx: f[1],
                    my: f[2],
                    about: [x, 0.0],
                },
                half: [0.2, 0.2],
            };
            let columns = [column(&f[..3], 1.0), column(&f[3..], 5.0)];
            let footing = Combined::new(&plan, &columns, 0.0)?.unwrap();
            Ok(footing.section(Side::B, 2.0)?.after.shear)
        };
        let mut most = f64::NEG_INFINITY;
        for vertex in 0..64 {
            let f: Vec<f64> = (0..6)
                .map(|i| if vertex >> i & 1 == 1 { max[i] } else { min[i] })
                .collect();
            most = most.max(shear(&f).unwrap());
        }
        for at_vertices in [true, false] {
            let (found, at) = largest_in_wide_box(&min, &max, at_vertices, &[], shear).unwrap();
            close(found, most, 1e-9);
            close(shear(&at).unwrap(), found, 1e-12);
        }
    }
}

#[test]
fn a_wide_box_is_searched_inside() {
    // The peak is inside both ranges, and the third variable has no width.
    let f = |x: &[f64]| Ok(3.0 - (x[0] - 0.3) * (x[0] - 0.3) - (x[1] - 7.1) * (x[1] - 7.1) + x[2]);
    let (most, at) =
        largest_in_wide_box(&[0.0, 5.0, 2.0], &[1.0, 9.0, 2.0], false, &[], f).unwrap();
    assert!((most - 5.0).abs() < 1e-4 && (at[1] - 7.1).abs() < 5e-3);
    assert_eq!(at[2], 2.0);
    // Two peaks: only the seed leads to the higher one, which is narrow.
    let two = |x: &[f64]| {
        let far = |at: f64, wide: f64| ((x[0] - at) / wide).abs();
        Ok((1.0 - far(0.0, 0.7)).max(2.0 - 2.0 * far(0.8, 0.05)))
    };
    let seed = [vec![0.79]];
    let (most, _) = largest_in_wide_box(&[0.0], &[1.0], false, &seed, two).unwrap();
    assert!(most > 1.95);
    let bad = largest_in_wide_box(&[0.0], &[1.0, 2.0], false, &[], |_| Ok(0.0)).unwrap_err();
    assert_eq!(bad.code, "ENG-E-0010");
    let bad = largest_in_wide_box(&[1.0], &[0.0], false, &[], |_| Ok(0.0)).unwrap_err();
    assert_eq!(bad.code, "ENG-E-0010");
}
