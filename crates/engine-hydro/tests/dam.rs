//! Sections of gravity dams.
use engine_core::math;
use engine_geo::footing::Friction;
use engine_hydro::dam::*;
use std::f64::consts::PI;

fn near(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance, "{a} against {b}");
}

fn of(actions: &[Action], cause: Cause) -> Action {
    *actions.iter().find(|a| a.cause == cause).unwrap()
}

fn crack_of(section: &Section, loading: &Loading) -> engine_core::EResult<Cracking> {
    section.crack(loading, &section.actions(loading)?, |_| 1.0)
}

fn open(cracking: Cracking) -> Crack {
    match cracking {
        Cracking::Open(crack) => crack,
        other => panic!("{other:?}"),
    }
}

const FULL: Uplift = Uplift {
    drain: None,
    crack: CrackWater::Full,
};

/// Dam with a corner in each face, a berm upstream and a gallery.
fn bent() -> Dam {
    Dam::new(
        vec![
            [-3.0, 0.0],
            [27.0, 0.0],
            [16.0, 14.0],
            [9.0, 30.0],
            [3.0, 30.0],
            [1.0, 11.0],
            [-1.0, 11.0],
        ],
        vec![vec![[4.0, 7.0], [6.0, 7.0], [6.0, 9.5], [4.0, 9.5]]],
        24.0,
    )
    .unwrap()
}

#[test]
fn triangle_by_hand() {
    let (b, h, concrete, water) = (24.0, 30.0, 24.0, 9.81);
    let dam = Dam::new(vec![[0.0, 0.0], [b, 0.0], [0.0, h]], vec![], concrete).unwrap();
    let loading = Loading {
        headwater: Some(h),
        ..Loading::new(water)
    };
    // Any level cut of the triangle is a smaller one.
    for y in [0.0, 12.0] {
        let section = dam.section(Cut::level(y)).unwrap();
        let (h, b) = (h - y, b * (h - y) / h);
        let actions = section.actions(&loading).unwrap();
        let total = combine(&actions, |_| 1.0).unwrap();
        let (normal, shear) = (concrete * b * h / 2.0, water * h * h / 2.0);
        let r = section.resultant(&total).unwrap();
        near(r.normal, normal, 1e-9);
        near(r.shear, shear, 1e-9);
        near(
            r.from_downstream.unwrap(),
            2.0 * b / 3.0 - shear * h / 3.0 / normal,
            1e-12,
        );
        let t = tipping(&actions, |_| 1.0).unwrap();
        near(t.resisting, normal * 2.0 * b / 3.0, 1e-8);
        near(t.overturning, shear * h / 3.0, 1e-8);
        let stresses = section.normal_stresses(&total).unwrap();
        let heel = concrete * h - water * h * h * h / (b * b);
        let toe = water * h * h * h / (b * b);
        near(stresses[0], heel, 1e-9);
        near(stresses[1], toe, 1e-9);
        let [up, down] = section.face_stresses(&loading, stresses, |_| 1.0).unwrap();
        near(up.shear, 0.0, 1e-9);
        near(up.parallel, water * h, 1e-9);
        let slope = b / h;
        near(down.shear, toe * slope, 1e-9);
        near(down.major, toe * (1.0 + slope * slope), 1e-9);
        near(down.minor, 0.0, 1e-9);
        // Cohesion only on the length that the caller counts, and the passive force apart.
        let s = section
            .sliding(&total, Friction::Coefficient(0.7), 50.0, b / 2.0, Some(8.0))
            .unwrap();
        near(s.demand, shear, 1e-9);
        near(s.resistance, 0.7 * normal + 25.0 * b + 8.0, 1e-9);
    }
}

#[test]
fn water_all_around_floats_the_dam() {
    // With the water level with the crest on both sides and all the uplift, what is above any cut
    // loses the weight of the water it moves, through the centroid of its outline.
    let dam = bent();
    let solid = |cut| {
        // The weight without the gallery, with the unit weight of the water.
        let outline = vec![
            [-3.0, 0.0],
            [27.0, 0.0],
            [16.0, 14.0],
            [9.0, 30.0],
            [3.0, 30.0],
            [1.0, 11.0],
            [-1.0, 11.0],
        ];
        let body = Dam::new(outline, vec![], 9.81).unwrap();
        let section = body.section(cut).unwrap();
        of(
            &section.actions(&Loading::new(9.81)).unwrap(),
            Cause::Weight,
        )
    };
    for (slope, y) in [
        (0.0, 0.0),
        (0.0, 11.0),
        (0.0, 20.0),
        (-0.1, 13.0),
        (0.15, 3.0),
    ] {
        let cut = Cut {
            point: [2.0, y],
            slope,
        };
        let section = dam.section(cut).unwrap();
        let loading = Loading {
            headwater: Some(30.0),
            tailwater: Some(30.0),
            uplift: Some(FULL),
            ..Loading::new(9.81)
        };
        let mut actions = section.actions(&loading).unwrap();
        actions.retain(|a| a.cause != Cause::Weight);
        let total = combine(&actions, |_| 1.0).unwrap();
        let moved = solid(cut);
        near(total.horizontal, 0.0, 1e-9);
        near(total.vertical, -moved.vertical, 1e-9);
        near(total.moment, -moved.restoring, 1e-7);
    }
}

#[test]
fn weight_with_a_gallery_silt_ice_and_inertia() {
    let dam = bent();
    let base = dam.section(Cut::level(0.0)).unwrap();
    // Trapezoids between the corners, from the right of each to the left, minus the gallery.
    let mut weight = [0.0; 3];
    let mut add = |low: [f64; 3], high: [f64; 3], sign: f64| {
        let steps = 2000;
        let dy = (high[0] - low[0]) / f64::from(steps);
        for i in 0..steps {
            let t = (f64::from(i) + 0.5) / f64::from(steps);
            let at = |k: usize| low[k] + t * (high[k] - low[k]);
            let w = sign * 24.0 * (at(2) - at(1)) * dy;
            weight[0] += w;
            weight[1] += w * (27.0 - (at(1) + at(2)) / 2.0);
            weight[2] += w * at(0);
        }
    };
    let right = 27.0 - 11.0 * 11.0 / 14.0;
    let bend = 1.0 + 2.0 * 3.0 / 19.0;
    add([0.0, -3.0, 27.0], [11.0, -1.0, right], 1.0);
    add([11.0, 1.0, right], [14.0, bend, 16.0], 1.0);
    add([14.0, bend, 16.0], [30.0, 3.0, 9.0], 1.0);
    add([7.0, 4.0, 6.0], [9.5, 4.0, 6.0], -1.0);
    let loading = Loading {
        headwater: Some(25.0),
        silt: Some(Silt {
            level: 11.0,
            horizontal: 4.0,
            vertical: 9.0,
        }),
        ice: Some(Ice {
            force: 150.0,
            level: 25.0,
        }),
        earthquake: Some(Earthquake {
            concrete: 0.2,
            reservoir: None,
        }),
        ..Loading::new(9.81)
    };
    let actions = base.actions(&loading).unwrap();
    let w = of(&actions, Cause::Weight);
    near(w.vertical, weight[0], 1e-6);
    near(w.restoring / weight[1], 1.0, 1e-6);
    let inertia = of(&actions, Cause::Inertia);
    near(inertia.horizontal, 0.2 * weight[0], 1e-6);
    near(inertia.overturning / (0.2 * weight[2]), 1.0, 1e-6);
    // Silt on the lower face, 2 m of run in 11 m of height: a triangle of pressure.
    let silt = of(&actions, Cause::Silt);
    near(silt.horizontal, 4.0 * 11.0 * 11.0 / 2.0, 1e-9);
    near(silt.overturning, 242.0 * 11.0 / 3.0, 1e-9);
    near(silt.vertical, 9.0 * 11.0 / 2.0 * 2.0, 1e-9);
    near(silt.restoring, 99.0 * (30.0 - 2.0 / 3.0), 1e-9);
    let ice = of(&actions, Cause::Ice);
    near(ice.overturning, 150.0 * 25.0, 1e-9);
    // Water: columns on the lower face, the berm and the upper face up to 25 m.
    let water = of(&actions, Cause::Headwater);
    let run = 2.0 * 14.0 / 19.0;
    near(water.horizontal, 9.81 * 25.0 * 25.0 / 2.0, 1e-9);
    near(
        water.vertical,
        9.81 * (19.5 * 2.0 + 14.0 * 2.0 + 7.0 * run),
        1e-9,
    );
    // Above the silt and the gallery, neither counts.
    let high = dam.section(Cut::level(20.0)).unwrap();
    near(
        of(&high.actions(&loading).unwrap(), Cause::Silt).horizontal,
        0.0,
        0.0,
    );
}

#[test]
fn stresses_at_the_faces_balance_what_pushes_on_them() {
    let dam = bent();
    let cut = Cut {
        point: [0.0, 4.0],
        slope: -0.12,
    };
    let section = dam.section(cut).unwrap();
    let loading = Loading {
        headwater: Some(28.0),
        tailwater: Some(8.0),
        silt: Some(Silt {
            level: 10.0,
            horizontal: 4.0,
            vertical: 9.0,
        }),
        uplift: Some(FULL),
        earthquake: Some(Earthquake {
            concrete: 0.1,
            reservoir: Some(ReservoirWave {
                coefficient: 0.1,
                bottom: 0.0,
                method: Hydrodynamic::WestergaardParabola,
            }),
        }),
        ..Loading::new(9.81)
    };
    for uplift in [0.0, 1.0] {
        let factor = |cause| match cause {
            Cause::Uplift => uplift,
            Cause::Headwater => 1.2,
            _ => 1.0,
        };
        let total = combine(&section.actions(&loading).unwrap(), factor).unwrap();
        let normal = section.normal_stresses(&total).unwrap();
        let found = section.face_stresses(&loading, normal, factor).unwrap();
        let depth = 28.0 - section.upstream[1];
        let added = 0.875 * 0.1 * 9.81 * math::sqrt(28.0 * depth);
        let pore = [depth, 8.0 - section.downstream[1]].map(|d| 9.81 * d * uplift);
        let silt = 10.0 - section.upstream[1];
        let pushes = [
            [
                1.2 * 9.81 * depth + added + 4.0 * silt - pore[0],
                1.2 * 9.81 * depth + added + 9.0 * silt - pore[0],
            ],
            [9.81 * (8.0 - section.downstream[1]) - pore[1]; 2],
        ];
        // Outward normals: the lower upstream face climbs 11 in 2, the downstream one 14 in −11.
        let faces = [[-11.0, 2.0], [14.0, 11.0]];
        let l = section.length();
        let t = [
            (section.downstream[0] - section.upstream[0]) / l,
            (section.downstream[1] - section.upstream[1]) / l,
        ];
        let n = [-t[1], t[0]];
        for i in 0..2 {
            let s = found[i];
            let size = math::hypot(faces[i][0], faces[i][1]);
            let m = faces[i].map(|v| v / size);
            let (mt, mn) = (m[0] * t[0] + m[1] * t[1], m[0] * n[0] + m[1] * n[1]);
            // Tensor in the axes of the section times the normal. On the face of the section that
            // looks down, a positive shear pulls upstream, so off the diagonal it is negative.
            let force = [
                s.parallel * mt - s.shear * mn,
                -s.shear * mt + s.normal * mn,
            ];
            for k in 0..2 {
                near(force[0] * t[k] + force[1] * n[k], pushes[i][k] * m[k], 1e-9);
            }
            near(s.major + s.minor, s.normal + s.parallel, 1e-9);
            near(
                s.major * s.minor,
                s.normal * s.parallel - s.shear * s.shear,
                1e-6,
            );
        }
    }
}

#[test]
fn crack_without_water_in_it() {
    // Triangle with the reservoir full: the heel closes when b²/h² = γw/γc.
    let limit = 30.0 * math::sqrt(9.81 / 24.0);
    let crack = |b: f64| {
        let dam = Dam::new(vec![[0.0, 0.0], [b, 0.0], [0.0, 30.0]], vec![], 24.0).unwrap();
        let loading = Loading {
            headwater: Some(30.0),
            ..Loading::new(9.81)
        };
        let base = dam.section(Cut::level(0.0)).unwrap();
        crack_of(&base, &loading).unwrap()
    };
    assert_eq!(crack(limit * 1.0001), Cracking::Closed);
    let small = open(crack(limit * 0.9999));
    assert!(small.length > 0.0 && small.length < 0.02);
    // The resultant touches the toe when 2b/3·N = V·h/3, at limit/√2.
    let b = 0.8 * limit;
    let c = open(crack(b));
    let n = 24.0 * b * 15.0;
    let from_toe = 2.0 * b / 3.0 - 9.81 * 4500.0 / n;
    near(c.compressed, 3.0 * from_toe, 1e-9);
    near(c.length + c.compressed, b, 1e-9);
    near(c.max_stress, 2.0 * n / c.compressed, 1e-9);
    assert!(matches!(crack(limit * 0.7072), Cracking::Open(_)));
    assert_eq!(crack(limit * 0.7070), Cracking::Through);
}

/// Force of a pressure given at points of the base, and its moment about the last one.
fn pressed(points: &[[f64; 2]]) -> [f64; 2] {
    let end = points[points.len() - 1][0];
    let mut sum = [0.0; 2];
    for p in points.windows(2) {
        let ([a, pa], [b, pb]) = (p[0], p[1]);
        let (l, low) = (b - a, end - b);
        sum[0] += (pa + pb) / 2.0 * l;
        sum[1] += pa * l / 2.0 * (low + 2.0 * l / 3.0) + pb * l / 2.0 * (low + l / 3.0);
    }
    sum
}

#[test]
fn water_in_a_crack_that_passes_the_drains() {
    // Drains at 1 m that take 60 % of the head above their outlet, at 4 m.
    let case = |crack, drain_x| Loading {
        headwater: Some(30.0),
        tailwater: Some(2.0),
        uplift: Some(Uplift {
            drain: Some(Drain {
                x: drain_x,
                outlet: 4.0,
                effectiveness: 0.6,
            }),
            crack,
        }),
        ..Loading::new(9.81)
    };
    let left = |head: f64| 4.0 + 0.4 * (head - 4.0);
    // Width of the base, and whether the crack passes the drains.
    for (kind, x, b, passes) in [
        (CrackWater::Unchanged, 1.0, 20.0, false),
        (CrackWater::FullToDrains, 1.0, 20.0, true),
        (CrackWater::Full, 1.0, 20.0, true),
        (CrackWater::Full, 12.0, 20.5, false),
    ] {
        let profile = vec![[0.0, 0.0], [b, 0.0], [4.0, 27.0], [4.0, 30.0], [0.0, 30.0]];
        let dam = Dam::new(profile, vec![], 24.0).unwrap();
        let base = dam.section(Cut::level(0.0)).unwrap();
        let at_drains = |tip: f64| left(2.0 + 28.0 * (b - x) / (b - tip));
        let loading = case(kind, x);
        let result = crack_of(&base, &loading).unwrap();
        let c = open(result);
        let heads = match kind {
            CrackWater::Unchanged => vec![[0.0, 30.0], [x, at_drains(0.0)], [b, 2.0]],
            CrackWater::FullToDrains => vec![
                [0.0, 30.0],
                [x, 30.0],
                [x, left(30.0)],
                [c.length, left(30.0)],
                [b, 2.0],
            ],
            CrackWater::Full if c.length > x => {
                vec![[0.0, 30.0], [c.length, 30.0], [b, 2.0]]
            }
            CrackWater::Full => vec![
                [0.0, 30.0],
                [c.length, 30.0],
                [x, at_drains(c.length)],
                [b, 2.0],
            ],
        };
        assert_eq!(c.length > x, passes);
        let water = pressed(
            &heads
                .iter()
                .map(|p| [p[0], 9.81 * p[1]])
                .collect::<Vec<_>>(),
        );
        let u = c.uplift.unwrap();
        near(u.vertical, -water[0], 1e-6);
        near(u.restoring, -water[1], 1e-5);
        // Weight, reservoir and tailwater by hand, and the triangle of stress on what is closed.
        let slope = (b - 4.0) / 27.0;
        let n = 24.0 * (4.0 * 30.0 + (b - 4.0) * 13.5) + 9.81 * 2.0 * slope - water[0];
        let m = 24.0 * (120.0 * (b - 2.0) + 9.0 * (b - 4.0) * (b - 4.0))
            + 9.81 * 2.0 * slope * (2.0 * slope / 3.0)
            - 9.81 * 4500.0
            + 9.81 * 8.0 / 6.0
            - water[1];
        near(c.total.vertical, n, 1e-6);
        near(c.total.moment, m, 1e-5);
        near(c.max_stress * c.compressed / 2.0, n, 1e-6);
        near(n * c.compressed / 3.0, m, 1e-5);
    }
}

#[test]
fn example_of_ferc_with_a_sloping_base() {
    // FERC, Engineering Guidelines, chapter 3, appendix C; kip and ft.
    let dam = Dam::new(
        vec![
            [100.0, 100.0],
            [180.0, 90.0],
            [110.0, 190.0],
            [110.0, 200.0],
            [100.0, 200.0],
        ],
        vec![],
        0.15,
    )
    .unwrap();
    let base = dam
        .section(Cut {
            point: [100.0, 100.0],
            slope: -0.125,
        })
        .unwrap();
    let loading = Loading {
        headwater: Some(200.0),
        tailwater: Some(100.0),
        uplift: Some(Uplift {
            drain: Some(Drain {
                x: 110.0,
                outlet: 110.0,
                effectiveness: 0.5,
            }),
            crack: CrackWater::Full,
        }),
        ..Loading::new(0.0624)
    };
    let actions = base.actions(&loading).unwrap();
    near(of(&actions, Cause::Weight).vertical, 630.0, 1e-9);
    near(of(&actions, Cause::Headwater).horizontal, 312.0, 1e-9);
    let tail = of(&actions, Cause::Tailwater);
    near(tail.horizontal, -3.12, 1e-9);
    near(tail.vertical, 2.18, 0.005);
    let uplift = of(&actions, Cause::Uplift);
    near(uplift.horizontal, 22.23, 0.01);
    near(uplift.vertical, -177.84, 0.01);
    let c = open(crack_of(&base, &loading).unwrap());
    near(c.length, 5.265, 0.01);
    near(c.uplift.unwrap().horizontal, 24.17, 0.02);
    near(c.uplift.unwrap().vertical, -193.33, 0.1);
    near(c.total.horizontal, 333.05, 0.02);
    near(c.total.vertical, 438.85, 0.1);
    let r = base.resultant(&c.total).unwrap();
    let x = 180.0 - r.from_downstream.unwrap() * 80.0 / base.length();
    near(x, 155.075, 0.02);
    let s = base
        .sliding(&c.total, Friction::Angle(PI / 4.0), 0.0, c.compressed, None)
        .unwrap();
    near(s.resistance / s.demand, 1.024, 0.001);
}

#[test]
fn example_of_the_corps_with_drains() {
    // USACE, report ADA374718; kip and ft.
    let dam = Dam::new(
        vec![[0.0, 0.0], [75.0, 0.0], [5.0, 100.0], [0.0, 100.0]],
        vec![],
        0.15,
    )
    .unwrap();
    let base = dam.section(Cut::level(0.0)).unwrap();
    let case = |headwater, effectiveness| Loading {
        headwater: Some(headwater),
        tailwater: Some(5.0),
        uplift: Some(Uplift {
            drain: Some(Drain {
                x: 10.0,
                outlet: 10.0,
                effectiveness,
            }),
            crack: CrackWater::Full,
        }),
        ..Loading::new(0.0625)
    };
    let loading = case(100.0, 0.25);
    let actions = base.actions(&loading).unwrap();
    near(of(&actions, Cause::Weight).vertical, 600.0, 1e-9);
    near(of(&actions, Cause::Uplift).vertical, -200.78, 0.01);
    let r = base
        .resultant(&combine(&actions, |_| 1.0).unwrap())
        .unwrap();
    near(37.5 - r.from_downstream.unwrap(), 13.42, 0.01);
    let c = open(crack_of(&base, &loading).unwrap());
    near(c.length, 8.23, 0.01);
    near(c.uplift.unwrap().vertical, -224.91, 0.03);
    near(c.total.vertical, 375.65, 0.03);
    // The crack starts with the reservoir at 98.97 ft, and without drains it reaches 30.735 ft.
    let at = |level| crack_of(&base, &case(level, 0.25)).unwrap();
    assert_eq!(at(98.96), Cracking::Closed);
    assert!(matches!(at(98.98), Cracking::Open(_)));
    let bare = open(crack_of(&base, &case(100.0, 0.0)).unwrap());
    near(bare.length, 30.735, 0.01);
}

#[test]
fn added_pressure_of_the_reservoir() {
    let c = |method: Hydrodynamic, s: f64| method.coefficient(40.0 * s, 40.0).unwrap();
    // USBR DSO-18-10: 100 ft of water, 0.66 s and 0.1 g give 3.25 psi at the bottom.
    let series = Hydrodynamic::Westergaard {
        period: 0.66,
        sound_speed: 4720.0,
    };
    let psi = series.coefficient(100.0, 100.0).unwrap() * 0.1 * 62.4 * 100.0 / 144.0;
    near(psi, 3.25, 0.01);
    // The series term by term, close to the period of the reservoir.
    let fast = Hydrodynamic::Westergaard {
        period: 0.12,
        sound_speed: 1440.0,
    };
    for s in [0.02, 0.4, 1.0] {
        let sum: f64 = (0..200_000)
            .map(|i| {
                let n = 2.0 * f64::from(i) + 1.0;
                let r = 4.0 * 40.0 / (1440.0 * 0.12 * n);
                math::sin(n * PI / 2.0 * s) / (n * n * math::sqrt(1.0 - r * r))
            })
            .sum();
        near(c(fast, s), 8.0 / (PI * PI) * sum, 1e-9);
    }
    // Slow motion: 8/π² times the sum of 1/n² with its signs, twice the constant of Catalan.
    let slow = Hydrodynamic::InclinedFace { angle: 0.0 };
    near(c(slow, 1.0), 8.0 / (PI * PI) * 0.915_965_594_177_219, 1e-9);
    near(c(Hydrodynamic::WestergaardParabola, 0.25), 0.4375, 1e-15);
    let zangar = Hydrodynamic::Zangar { peak: 0.735 };
    near(c(zangar, 1.0), 0.735, 1e-15);
    near(c(zangar, 0.2), 0.3675 * (0.36 + 0.6), 1e-12);
    // Finite elements written for this check, with 48 000 cells: at half the depth and the
    // bottom.
    for (degrees, middle, bottom) in [
        (15.0, 0.5219, 0.5950),
        (45.0, 0.3497, 0.3506),
        (60.0, 0.2510, 0.2380),
        (75.0, 0.1321, 0.1235),
    ] {
        let face = Hydrodynamic::InclinedFace {
            angle: degrees * PI / 180.0,
        };
        near(c(face, 0.5), middle, 3e-4);
        near(c(face, 1.0), bottom, 3e-4);
    }
    // Numerical integration with 30 digits, or more, of the same solution at its hard points.
    for (degrees, s, value) in [
        (75.0, 1e-6, 2.679_491_924_311_23e-7),
        (85.0, 0.97, 6.268_124_831_440_64e-2),
        (-20.0, 0.3, 0.575_134_425_030_742),
        (-85.0, 1e-6, 3.387_112_481_267_14e-3),
        (-85.0, 0.97, 11.537_151_006_776_9),
        (-85.0, 1.0, 11.880_052_575_859_8),
    ] {
        let face = Hydrodynamic::InclinedFace {
            angle: degrees * PI / 180.0,
        };
        near(face.coefficient(s, 1.0).unwrap() / value, 1.0, 1e-8);
    }
}

#[test]
fn force_of_the_added_pressure() {
    let dam = Dam::new(vec![[0.0, 0.0], [24.0, 0.0], [0.0, 30.0]], vec![], 24.0).unwrap();
    let base = dam.section(Cut::level(0.0)).unwrap();
    let force = |method| {
        let loading = Loading {
            headwater: Some(26.0),
            earthquake: Some(Earthquake {
                concrete: 0.0,
                reservoir: Some(ReservoirWave {
                    coefficient: 0.15,
                    bottom: 0.0,
                    method,
                }),
            }),
            ..Loading::new(9.81)
        };
        let a = of(&base.actions(&loading).unwrap(), Cause::Hydrodynamic);
        let scale = 0.15 * 9.81 * 26.0 * 26.0;
        [a.horizontal / scale, a.overturning / (scale * 26.0)]
    };
    let [f, m] = force(Hydrodynamic::WestergaardParabola);
    near(f, 0.875 * 2.0 / 3.0, 1e-12);
    near(m, 0.875 * 4.0 / 15.0, 1e-12);
    // Vertical face, slow motion: 14·ζ(3)/π³, and the moment.
    let [f, m] = force(Hydrodynamic::InclinedFace { angle: 0.0 });
    near(f, 14.0 * 1.202_056_903_159_594_3 / (PI * PI * PI), 1e-10);
    // ∫ sin(k·s)·(1 − s) ds from 0 to 1 is 1/k − sin(k)/k²; the first part adds up to the force.
    let rest: f64 = (0..4000)
        .map(|i| {
            let k = (f64::from(i) + 0.5) * PI;
            2.0 * math::sin(k) / (k * k * k * k)
        })
        .sum();
    near(m, f - rest, 1e-10);
}

#[test]
fn dam_data_that_do_not_serve() {
    let dam = bent();
    // Through the gallery, below the dam, above it, and a tooth met twice.
    for y in [8.0, -1.0, 30.0] {
        assert!(dam.section(Cut::level(y)).is_err());
    }
    let two = vec![[0.0, 0.0], [9.0, 0.0], [9.0, 5.0], [5.0, 1.0], [0.0, 5.0]];
    let two = Dam::new(two, vec![], 24.0).unwrap();
    assert!(two.section(Cut::level(3.0)).is_err());
    assert!(two.section(Cut::level(0.0)).is_ok());
    let profile = vec![[0.0, 0.0], [9.0, 0.0], [0.0, 9.0]];
    let out = vec![[8.0, 1.0], [9.0, 1.0], [8.0, 2.0]];
    assert!(Dam::new(profile.clone(), vec![out], 24.0).is_err());
    assert!(Dam::new(profile, vec![], 0.0).is_err());

    let base = dam.section(Cut::level(0.0)).unwrap();
    let full = Loading {
        headwater: Some(28.0),
        ..Loading::new(9.81)
    };
    let fails = |loading: Loading| base.actions(&loading).is_err();
    assert!(!fails(full));
    assert!(fails(Loading {
        headwater: Some(f64::NAN),
        ..full
    }));
    let ice = |level| Loading {
        ice: Some(Ice {
            force: 100.0,
            level,
        }),
        ..full
    };
    assert!(fails(ice(30.1)) && !fails(ice(30.0)));
    let drains = |x, effectiveness| Loading {
        uplift: Some(Uplift {
            drain: Some(Drain {
                x,
                outlet: 3.0,
                effectiveness,
            }),
            ..FULL
        }),
        ..full
    };
    assert!(!fails(drains(2.0, 1.0)));
    assert!(fails(drains(2.0, 1.01)) && fails(drains(-3.0, 0.5)));
    let shake = |method, headwater| Loading {
        headwater,
        earthquake: Some(Earthquake {
            concrete: 0.1,
            reservoir: Some(ReservoirWave {
                coefficient: 0.1,
                bottom: 0.0,
                method,
            }),
        }),
        ..full
    };
    // Period of the reservoir: 4·28/1400 = 0.08 s.
    let series = |period| Hydrodynamic::Westergaard {
        period,
        sound_speed: 1400.0,
    };
    assert!(fails(shake(series(0.0799), Some(28.0))));
    assert!(!fails(shake(series(0.0801), Some(28.0))));
    assert!(fails(shake(series(1.0), None)));
    let lean = |degrees: f64| Hydrodynamic::InclinedFace {
        angle: degrees * PI / 180.0,
    };
    assert!(fails(shake(lean(86.0), Some(28.0))) && !fails(shake(lean(-84.0), Some(28.0))));
}

/// The dam seen from the other side has its crack on the other face.
#[test]
fn crack_from_downstream() {
    let profile = [
        [0.0, 0.0],
        [20.0, 0.0],
        [4.0, 27.0],
        [4.0, 30.0],
        [0.0, 30.0],
    ];
    let turned = profile.iter().rev().map(|p| [20.0 - p[0], p[1]]);
    let profile = Dam::new(profile.to_vec(), vec![], 24.0).unwrap();
    let turned = Dam::new(turned.collect(), vec![], 24.0).unwrap();
    let cut = Cut::level(0.0);
    let (base, other) = (profile.section(cut).unwrap(), turned.section(cut).unwrap());
    for (crack, x) in [
        (CrackWater::Unchanged, 1.0),
        (CrackWater::FullToDrains, 1.0),
        (CrackWater::Full, 1.0),
        (CrackWater::Full, 12.0),
    ] {
        // Without tailwater the outlet of the drains is what holds them, on either side.
        let case = |headwater, tailwater, x| Loading {
            headwater,
            tailwater,
            uplift: Some(Uplift {
                drain: Some(Drain {
                    x,
                    outlet: 4.0,
                    effectiveness: 0.6,
                }),
                crack,
            }),
            ..Loading::new(9.81)
        };
        let a = open(crack_of(&base, &case(Some(30.0), None, x)).unwrap());
        let level = case(None, Some(30.0), 20.0 - x);
        // Drains do not work under the tailwater, so they go with it where it is the high side.
        let bare = |l: Loading| Loading {
            uplift: Some(Uplift { drain: None, crack }),
            ..l
        };
        let b = open(crack_of(&other, &level).unwrap());
        let c = open(crack_of(&base, &bare(case(Some(30.0), None, x))).unwrap());
        assert_eq!((a.face, b.face), (Face::Upstream, Face::Downstream));
        near(b.length, c.length, 1e-9);
        near(b.max_stress, c.max_stress, 1e-7);
        near(b.total.horizontal, -c.total.horizontal, 1e-7);
    }
    // An earthquake that pushes the empty dam upstream lifts its toe: by hand.
    let shake = Loading {
        earthquake: Some(Earthquake {
            concrete: -0.35,
            reservoir: None,
        }),
        ..Loading::new(9.81)
    };
    let c = open(crack_of(&base, &shake).unwrap());
    let (stem, wedge) = (120.0, 216.0);
    let area = stem + wedge;
    let x = (stem * 2.0 + wedge * (4.0 + 16.0 / 3.0)) / area;
    let y = (stem * 15.0 + wedge * 9.0) / area;
    near(c.compressed, 3.0 * (x - 0.35 * y), 1e-9);
    near(c.max_stress, 2.0 * 24.0 * area / c.compressed, 1e-7);
    assert_eq!(c.face, Face::Downstream);
}
