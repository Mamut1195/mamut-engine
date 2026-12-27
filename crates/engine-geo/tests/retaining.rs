//! Cantilever retaining wall: a complete example of the USACE, hand cases, numeric integration
//! and equilibrium.
use engine_core::math;
use engine_geo::earth_pressure::*;
use engine_geo::footing::{sliding, Contact, Friction, SlidingInput};
use engine_geo::retaining::*;

const FT: f64 = 0.3048;
const LB: f64 = 4.448_221_615;
/// lb/ft in N/m, lb·ft/ft in N·m/m, lb/ft² in Pa, and lb/ft³ in N/m³.
const PLF: f64 = LB / FT;
const PSF: f64 = LB / FT / FT;
const PCF: f64 = PSF / FT;

fn rad(degrees: f64) -> f64 {
    degrees * std::f64::consts::PI / 180.0
}

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1.0),
        "{actual} vs {expected}"
    );
}

fn fails<T: std::fmt::Debug>(result: engine_core::EResult<T>, code: &str, text: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.code, code);
    assert!(error.message.contains(text), "{}", error.message);
}

fn base(actions: &[BaseAction], action: Action) -> BaseAction {
    *actions.iter().find(|a| a.action == action).unwrap()
}

/// Appendix A of the USACE report on seismic analysis of cantilever retaining walls (ADA408335):
/// 20 ft wall, φ' mobilized 25°, 125 pcf, concrete of 150 pcf. The report rounds Ka to 0.41 and
/// the centroid of the concrete to 5.2 ft.
#[test]
fn complete_example_of_the_usace() {
    // tan φ'mob = tan 35°/1.5, which the report rounds to 25°.
    let mobilized = math::atan(math::tan(rad(35.0)) / 1.5);
    close(mobilized, rad(25.0), 1e-3);
    let ground = Ground {
        layers: vec![Layer {
            thickness: 20.0 * FT,
            unit_weight: 125.0 * PCF,
            saturated_unit_weight: 135.0 * PCF,
            lateral: Lateral::rankine_active(rad(25.0), 0.0).unwrap(),
        }],
        water: None,
        surcharge: 0.0,
    };
    let soil = ground.pressure(Crack::Dry).unwrap().soil;
    let push = [Push {
        cause: Cause::Earth,
        thrust: &soil,
        inclination: 0.0,
    }];
    let wall = Wall {
        toe: 3.0 * FT,
        heel: 8.0 * FT,
        base_thickness: 2.0 * FT,
        stem: Stem {
            height: 18.0 * FT,
            top: 1.5 * FT,
            front_batter: 0.5 * FT,
            back_batter: 0.0,
        },
        key: None,
        unit_weight: 150.0 * PCF,
        courses: vec![],
        counterforts: None,
    };
    let loading = Loading {
        fill: Fill {
            ground: &ground,
            height: 18.0 * FT,
            slope: 0.0,
        },
        cover: None,
        plane: &push,
        stem: &push,
        uplift: None,
        inertia: 0.0,
        ties: &[],
        top: None,
    };
    let near = |actual: f64, expected: f64, tolerance: f64| {
        assert!(
            (actual / expected - 1.0).abs() < tolerance,
            "{actual} vs {expected}"
        );
    };
    close(wall.width(), 13.0 * FT, 1e-12);
    close(wall.plane_height(&loading.fill).unwrap(), 20.0 * FT, 1e-12);

    // Page A3 to A8: weights, thrust and moments about the toe.
    let actions = wall.base_actions(&loading).unwrap();
    assert_eq!(actions.len(), 3);
    let concrete = base(&actions, Action::Concrete);
    near(concrete.vertical / PLF, 8_625.0, 1e-9);
    near(concrete.restoring / LB, 44_812.5, 1e-9);
    let fill = base(&actions, Action::HeelSoil);
    near(fill.vertical / PLF, 18_000.0, 1e-9);
    near(fill.restoring / LB, 162_000.0, 1e-9);
    let earth = base(&actions, Action::Push(Cause::Earth));
    near(earth.horizontal / PLF, 10_137.5, 1.5e-3);
    near(earth.overturning / LB, 67_583.0, 1.5e-3);
    assert_eq!(earth.vertical, 0.0);

    // A9 and A10: resultant at 5.23 ft, 3249 and 848 psf, safety against sliding 1.84.
    let total = combine(&actions, |_| 1.0).unwrap();
    near(total.load.n / PLF, 26_625.0, 1e-9);
    let plan = wall.plan().unwrap();
    let Contact::Pressed(pressure) = plan.contact(total.load).unwrap() else {
        panic!("no equilibrium")
    };
    near(pressure.resultant[0] / FT, 5.23, 1e-3);
    assert_eq!(pressure.contact_fraction, 1.0);
    near(pressure.at([0.0, 0.0]) / PSF, 3_249.0, 2e-3);
    near(pressure.at([wall.width(), 0.0]) / PSF, 848.0, 8e-3);
    let slip = sliding(&SlidingInput {
        horizontal: [total.horizontal, 0.0],
        normal: total.load.n,
        friction: Friction::Angle(rad(35.0)),
        adhesion: 0.0,
        adhesion_area: 0.0,
        passive: None,
    })
    .unwrap();
    near(slip.friction / PLF, 18_643.0, 1e-4);
    near(slip.resistance / slip.demand, 1.84, 2e-3);

    // A13: shear at the foot, with Ka = 0.41 in the report and 0.4059 here. The report takes an
    // arm of 4.667 ft for a triangle 18 ft high, which has 6 ft; its moment is not comparable.
    let foot = wall.stem_actions(&loading, 18.0 * FT).unwrap();
    assert_eq!(foot[1].action, Action::Push(Cause::Earth));
    let ratio = 0.41 / ground.layers[0].lateral.coefficient;
    near(foot[1].shear * ratio / PLF, 8_302.5, 1e-9);
    near(foot[1].moment, foot[1].shear * 6.0 * FT, 1e-12);
    // A14: 6871 lb at 16.4 ft.
    let up = wall.stem_actions(&loading, 16.4 * FT).unwrap();
    near(up[1].shear * ratio / PLF, 6_871.0, 5e-3);

    // A15: heel, 18 000 + 2400 lb down and 12 694 lb up; 38 694 lb·ft that stretch the top.
    let heel = wall.slab_actions(&loading, Slab::Heel, 0.0).unwrap();
    near(heel[0].load.force / PLF, -2_400.0, 1e-9);
    near(heel[1].load.force / PLF, -18_000.0, 1e-9);
    let up = wall.slab_contact(pressure.plane, Slab::Heel, 0.0).unwrap();
    near(up.force / PLF, 12_694.0, 4e-3);
    let moment = up.moment + heel.iter().map(|a| a.load.moment).sum::<f64>();
    near(-moment / LB, 38_694.0, 6e-3);
    // A16: toe 19.5 in from the face, 4293 lb up and 413 lb down.
    let d = 19.5 / 12.0 * FT;
    let toe = wall.slab_actions(&loading, Slab::Toe, d).unwrap();
    near(toe[0].load.force / PLF, -413.0, 2e-3);
    let up = wall.slab_contact(pressure.plane, Slab::Toe, d).unwrap();
    near(up.force / PLF, 4_293.0, 2e-3);
}

/// Example 10-3 of FHWA NHI-06-089, pages 10-52 to 10-56: fill at 10°, φ = 30°, 115 pcf. It
/// rounds Ka to 0.35 and the height of the virtual plane to 21.8 ft.
#[test]
fn sloping_example_of_the_fhwa() {
    let slope = rad(10.0);
    let backfill = Backfill {
        friction_angle: rad(30.0),
        wall_friction: slope,
        batter: 0.0,
        slope,
    };
    let k = coulomb_active(&backfill).unwrap();
    assert!((k - 0.35).abs() < 0.0005, "{k}");
    // Example 10-1 of the same manual, without wall friction.
    let smooth = Backfill {
        wall_friction: 0.0,
        ..backfill
    };
    assert!((coulomb_active(&smooth).unwrap() - 0.374).abs() < 0.0005);

    let ground = Ground {
        layers: vec![Layer {
            thickness: 22.0 * FT,
            unit_weight: 115.0 * PCF,
            saturated_unit_weight: 125.0 * PCF,
            lateral: Lateral::cohesionless(k),
        }],
        water: None,
        surcharge: 0.0,
    };
    let soil = ground.pressure(Crack::Dry).unwrap().soil;
    let push = [Push {
        cause: Cause::Earth,
        thrust: &soil,
        inclination: slope,
    }];
    let wall = Wall {
        toe: 2.3 * FT,
        heel: 8.5 * FT,
        base_thickness: 2.3 * FT,
        stem: Stem {
            height: 18.0 * FT,
            top: 1.6 * FT,
            front_batter: 0.7 * FT,
            back_batter: 0.0,
        },
        key: None,
        unit_weight: 150.0 * PCF,
        courses: vec![],
        counterforts: None,
    };
    let loading = Loading {
        fill: Fill {
            ground: &ground,
            height: 18.0 * FT,
            slope,
        },
        cover: None,
        plane: &push,
        stem: &push,
        uplift: None,
        inertia: 0.0,
        ties: &[],
        top: None,
    };
    let near = |actual: f64, expected: f64, tolerance: f64| {
        assert!(
            (actual / expected - 1.0).abs() < tolerance,
            "{actual} vs {expected}"
        );
    };
    near(wall.plane_height(&loading.fill).unwrap() / FT, 21.8, 1e-4);
    let actions = wall.base_actions(&loading).unwrap();
    let concrete = base(&actions, Action::Concrete);
    near(concrete.vertical / PLF, 4_320.0 + 945.0 + 4_519.5, 1e-9);
    near(concrete.restoring / LB, 16_416.0 + 2_617.7 + 29_602.7, 1e-4);
    let fill = base(&actions, Action::HeelSoil);
    near(fill.vertical / PLF, 17_595.0 + 733.1, 1e-4);
    near(fill.restoring / LB, 155_715.8 + 7_528.9, 1e-4);
    let earth = base(&actions, Action::Push(Cause::Earth));
    near(earth.horizontal / PLF, 9_418.9, 2e-3);
    near(earth.vertical / PLF, 1_660.8, 2e-3);
    near(earth.overturning / LB, 9_418.9 * 7.27, 2e-3);
    let total = combine(&actions, |_| 1.0).unwrap();
    near(total.load.n / PLF, 29_773.4, 1e-3);
    let Contact::Pressed(pressure) = wall.plan().unwrap().contact(total.load).unwrap() else {
        panic!("no equilibrium")
    };
    near(pressure.resultant[0] / FT, 5.55, 2e-3);
    near(pressure.max / PSF, 3_318.1, 3e-3);
    // Sliding with δb = 28.5°: 1.72.
    let slip = total.load.n * math::tan(rad(28.5)) / total.horizontal;
    near(slip, 1.72, 3e-3);
}

/// Wall with everything: both batters, key, sloping layered fill with water, surcharge, cover,
/// uplift, inclined pushes and an earthquake.
struct Case {
    wall: Wall,
    ground: Ground,
    at_stem: Ground,
    slope: f64,
}

const FILL: f64 = 3.6;

/// Dry soil in front of the wall, down to 0.8 m.
fn cover(unit_weight: f64) -> Ground {
    Ground {
        layers: vec![Layer {
            thickness: 0.8,
            unit_weight,
            saturated_unit_weight: 20e3,
            lateral: Lateral::cohesionless(0.0),
        }],
        water: None,
        surcharge: 0.0,
    }
}

impl Case {
    fn new() -> Self {
        let slope = rad(11.0);
        let layer = |thickness, unit_weight, saturated_unit_weight| Layer {
            thickness,
            unit_weight,
            saturated_unit_weight,
            lateral: Lateral::cohesionless(rankine_active(rad(31.0), slope).unwrap()),
        };
        let wall = Wall {
            toe: 0.9,
            heel: 2.1,
            base_thickness: 0.55,
            stem: Stem {
                height: 4.0,
                top: 0.3,
                front_batter: 0.12,
                back_batter: 0.2,
            },
            key: Some(Key {
                from_toe: 1.3,
                width: 0.4,
                depth: 0.7,
            }),
            unit_weight: 24.5e3,
            courses: vec![],
            counterforts: None,
        };
        let ground = Ground {
            layers: vec![layer(1.4, 17e3, 19e3), layer(9.0, 18.5e3, 20.5e3)],
            water: Some(Water {
                depth: 2.7,
                unit_weight: 9.81e3,
            }),
            surcharge: 7e3,
        };
        // The surface at the stem is lower than at the virtual plane, and so is the water depth.
        let run = 2.1 + 0.2 * (FILL / 4.0);
        let mut at_stem = ground.clone();
        at_stem.water = Some(Water {
            depth: 2.7 - run * math::tan(slope),
            unit_weight: 9.81e3,
        });
        Self {
            wall,
            ground,
            at_stem,
            slope,
        }
    }
}

fn pushes<'a>(p: &'a GroundPressure, seismic: &'a PointForce, slope: f64) -> [Push<'a>; 4] {
    [
        Push {
            cause: Cause::Earth,
            thrust: &p.soil,
            inclination: slope,
        },
        Push {
            cause: Cause::Surcharge,
            thrust: &p.surcharge,
            inclination: slope,
        },
        Push {
            cause: Cause::Water,
            thrust: &p.water,
            inclination: 0.0,
        },
        Push {
            cause: Cause::Seismic,
            thrust: seismic,
            inclination: slope,
        },
    ]
}

impl Case {
    fn with<T>(&self, test: impl FnOnce(&Wall, &Loading) -> T) -> T {
        let (plane, stem) = (
            self.ground.pressure(Crack::Dry).unwrap(),
            self.at_stem.pressure(Crack::Dry).unwrap(),
        );
        let (shake, shake_stem) = (
            PointForce {
                force: 21e3,
                depth: 1.9,
            },
            PointForce {
                force: 15e3,
                depth: 1.5,
            },
        );
        let plane = pushes(&plane, &shake, self.slope);
        let stem = pushes(&stem, &shake_stem, self.slope);
        let loading = Loading {
            fill: Fill {
                ground: &self.ground,
                height: FILL,
                slope: self.slope,
            },
            cover: Some(Cover {
                ground: &cover(17.5e3),
                height: 0.8,
            }),
            plane: &plane,
            stem: &stem,
            uplift: Some([4e3, 11e3]),
            inertia: 0.12,
            ties: &[],
            top: None,
        };
        test(&self.wall, &loading)
    }
}

/// `∫` over `[a, b]` by the midpoint rule of a function that returns `N` values.
fn integrate<const N: usize>(a: f64, b: f64, n: u32, f: impl Fn(f64) -> [f64; N]) -> [f64; N] {
    let h = (b - a) / f64::from(n);
    let mut sum = [0.0; N];
    for i in 0..n {
        for (s, v) in sum.iter_mut().zip(f(a + (f64::from(i) + 0.5) * h)) {
            *s += v * h;
        }
    }
    sum
}

#[test]
fn weights_match_columns_of_soil() {
    let case = Case::new();
    case.with(|wall, loading| {
        let (b, back, t) = (wall.width(), wall.width() - 2.1, 0.55);
        let tan = math::tan(case.slope);
        let edge = back - 0.2 * FILL / 4.0;
        let surface = |x: f64| t + FILL + (x - edge) * tan;
        close(wall.plane_height(&loading.fill).unwrap(), surface(b), 1e-14);
        let table = surface(b) - 2.7;
        // Weight of a column and its first moment in height.
        let column = |x: f64| {
            let foot = if x < back {
                t + (back - x) / 0.2 * 4.0
            } else {
                t
            };
            integrate(foot, surface(x), 1500, |y| {
                let deep = surface(x) - y > 1.4;
                let w = match (deep, y < table) {
                    (false, false) => 17e3,
                    (false, true) => 19e3,
                    (true, false) => 18.5e3,
                    (true, true) => 20.5e3,
                };
                [w, w * y]
            })
        };
        let whole = integrate(edge, b, 1500, |x| {
            let [w, y] = column(x);
            [w, w * x, y]
        });
        let actions = wall.base_actions(loading).unwrap();
        let soil = base(&actions, Action::HeelSoil);
        close(soil.vertical, whole[0], 3e-4);
        close(soil.restoring, whole[1], 3e-4);
        let shaken = base(&actions, Action::SoilInertia);
        close(shaken.horizontal, 0.12 * whole[0], 3e-4);
        close(shaken.overturning, 0.12 * whole[2], 3e-4);
        // Part of the heel beyond a section, 0.6 m from the face.
        let section = back + 0.6;
        let part = integrate(section, b, 1500, |x| {
            let [w, _] = column(x);
            [w, w * (x - section)]
        });
        let slab = wall.slab_actions(loading, Slab::Heel, 0.6).unwrap();
        assert_eq!(slab[1].action, Action::HeelSoil);
        close(slab[1].load.force, -part[0], 3e-4);
        close(slab[1].load.moment, -part[1], 3e-4);
        // Surcharge, by hand: on the fill, and on the slab.
        let q = base(&actions, Action::SurchargeWeight);
        close(q.vertical, 7e3 * (b - edge), 1e-12);
        close(q.restoring, 7e3 * (b * b - edge * edge) / 2.0, 1e-12);
        assert_eq!(slab[2].action, Action::SurchargeWeight);
        close(slab[2].load.moment, -7e3 * 1.5 * 1.5 / 2.0, 1e-12);
    });
}

#[test]
fn concrete_cover_uplift_and_pushes_by_hand() {
    let case = Case::new();
    case.with(|wall, loading| {
        let actions = wall.base_actions(loading).unwrap();
        let order: Vec<Action> = actions.iter().map(|a| a.action).collect();
        let push = Action::Push;
        assert_eq!(
            order,
            [
                Action::Concrete,
                Action::HeelSoil,
                Action::ToeSoil,
                Action::SurchargeWeight,
                Action::Uplift,
                push(Cause::Earth),
                push(Cause::Surcharge),
                push(Cause::Water),
                push(Cause::Seismic),
                Action::ConcreteInertia,
                Action::SoilInertia,
            ]
        );
        // Base 3.62 × 0.55, stem as a rectangle and two triangles, key 0.4 × 0.7.
        let parts = [
            (3.62 * 0.55, 1.81, 0.275),
            (0.3 * 4.0, 0.9 + 0.12 + 0.15, 2.55),
            (0.12 * 2.0, 0.9 + 0.08, 0.55 + 4.0 / 3.0),
            (0.2 * 2.0, 1.32 + 0.2 / 3.0, 0.55 + 4.0 / 3.0),
            (0.28, 1.5, -0.35),
        ];
        let sum = |f: &dyn Fn(&(f64, f64, f64)) -> f64| 24.5e3 * parts.iter().map(f).sum::<f64>();
        let concrete = base(&actions, Action::Concrete);
        close(concrete.vertical, sum(&|p| p.0), 1e-12);
        close(concrete.restoring, sum(&|p| p.0 * p.1), 1e-12);
        let shaken = base(&actions, Action::ConcreteInertia);
        close(shaken.horizontal, 0.12 * sum(&|p| p.0), 1e-12);
        close(shaken.overturning, 0.12 * sum(&|p| p.0 * p.2), 1e-12);
        // Cover: 0.9 × 0.8 and the triangle on the front batter, 0.024 wide.
        let toe = base(&actions, Action::ToeSoil);
        let (r, w) = (0.72, 0.024 * 0.4);
        close(toe.vertical, 17.5e3 * (r + w), 1e-12);
        close(toe.restoring, 17.5e3 * (r * 0.45 + w * 0.908), 1e-12);
        // Uplift: 4 to 11 kPa over 3.62 m.
        let uplift = base(&actions, Action::Uplift);
        close(uplift.vertical, -7.5e3 * 3.62, 1e-12);
        close(
            uplift.restoring,
            -(4e3 / 2.0 + 7e3 / 3.0) * 3.62 * 3.62,
            1e-12,
        );
        // Seismic increment, 1.9 m below the surface at the virtual plane, at 11°.
        let shake = base(&actions, push(Cause::Seismic));
        let (sin, cos) = math::sin_cos(rad(11.0));
        let height = wall.plane_height(&loading.fill).unwrap();
        close(shake.horizontal, 21e3 * cos, 1e-12);
        close(shake.overturning, 21e3 * cos * (height - 1.9), 1e-12);
        close(shake.vertical, 21e3 * sin, 1e-12);
        close(shake.restoring, 21e3 * sin * 3.62, 1e-12);

        // Slabs. The key, from x = 1.3 to 1.7, is under the heel from the face, at 1.52.
        let toe = wall.slab_actions(loading, Slab::Toe, 0.0).unwrap();
        let names: Vec<Action> = toe.iter().map(|a| a.action).collect();
        assert_eq!(names, [Action::Concrete, Action::ToeSoil, Action::Uplift]);
        close(toe[0].load.moment, -24.5e3 * 0.55 * 0.405, 1e-12);
        close(toe[1].load.moment, -17.5e3 * 0.8 * 0.405, 1e-12);
        let end = 4e3 + 7e3 * 0.9 / 3.62;
        close(toe[2].load.force, (4e3 + end) / 2.0 * 0.9, 1e-12);
        close(toe[2].load.moment, (4e3 / 3.0 + end / 6.0) * 0.81, 1e-12);
        let heel = wall.slab_actions(loading, Slab::Heel, 0.0).unwrap();
        assert_eq!(heel.len(), 8);
        let expected = 24.5e3 * (0.55 * 2.1 * 1.05 + 0.7 * 0.18 * 0.09);
        close(heel[0].load.moment, -expected, 1e-12);
        let start = 4e3 + 7e3 * 1.52 / 3.62;
        close(
            heel[3].load.moment,
            (start / 6.0 + 11e3 / 3.0) * 2.1 * 2.1,
            1e-12,
        );
        close(heel[7].load.force, -21e3 * sin, 1e-12);
        close(heel[7].load.moment, -21e3 * sin * 2.1, 1e-12);
        // At the tips nothing is left but what acts there.
        let tip = wall.slab_actions(loading, Slab::Heel, 2.1).unwrap();
        close(tip[0].load.force, 0.0, 1e-9);
        assert!(wall.slab_actions(loading, Slab::Toe, 0.9).is_ok());
    });
}

#[test]
fn a_key_under_the_heel_loads_it() {
    let mut case = Case::new();
    case.wall.key = Some(Key {
        from_toe: 3.0,
        width: 0.62,
        depth: 0.5,
    });
    case.with(|wall, loading| {
        let heel = wall.slab_actions(loading, Slab::Heel, 0.0).unwrap();
        let expected = 24.5e3 * (0.55 * 2.1 * 1.05 + 0.31 * (3.31 - 1.52));
        close(heel[0].load.moment, -expected, 1e-12);
    });
}

#[test]
fn stem_forces_match_integration() {
    let case = Case::new();
    case.with(|wall, loading| {
        let shaken = [Action::Push(Cause::Seismic), Action::ConcreteInertia];
        let pressure = case.at_stem.pressure(Crack::Dry).unwrap();
        for depth in [0.2, 0.9, 2.3, 4.0] {
            let height = 4.0 - depth;
            let back = |h: f64| 1.52 - 0.2 * h / 4.0;
            let front = |h: f64| 0.9 + 0.12 * h / 4.0;
            let middle = (back(height) + front(height)) / 2.0;
            let actions = wall.stem_actions(loading, depth).unwrap();
            assert_eq!(actions.len(), 6);
            // Concrete: slices, each about the middle of the section.
            let [w, m, up] = integrate(height, 4.0, 2000, |h| {
                let w = 24.5e3 * (back(h) - front(h));
                [
                    w,
                    w * (middle - (back(h) + front(h)) / 2.0),
                    w * (h - height),
                ]
            });
            close(actions[0].axial, w, 1e-7);
            close(actions[0].moment, m, 1e-6);
            assert_eq!(actions[5].action, shaken[1]);
            close(actions[5].shear, 0.12 * w, 1e-7);
            close(actions[5].moment, 0.12 * up, 1e-6);
            // Soil at 11°, slice by slice on the inclined back face.
            let (sin, cos) = math::sin_cos(case.slope);
            let value = |z: f64| {
                pressure
                    .soil
                    .segments()
                    .iter()
                    .find(|s| z >= s.top && z < s.bottom)
                    .map_or(0.0, |s| {
                        s.at_top + (s.at_bottom - s.at_top) * (z - s.top) / (s.bottom - s.top)
                    })
            };
            let [f, m] = integrate(height, 4.0, 200_000, |h| {
                let p = if h < FILL { value(FILL - h) } else { 0.0 };
                [p, p * (cos * (h - height) - sin * (back(h) - middle))]
            });
            close(actions[1].shear, f * cos, 1e-4);
            close(actions[1].axial, f * sin, 1e-4);
            close(actions[1].moment, m, 1e-4);
            // The seismic force at 1.5 m below the fill, 1.9 m below the top.
            assert_eq!(actions[4].action, shaken[0]);
            let there = if depth > 1.9 { 15e3 } else { 0.0 };
            close(actions[4].shear, there * cos, 1e-12);
        }
        // A force at the surface of the fill, 0.4 m below the top, acts from there down only.
        let surface = PointForce {
            force: 5e3,
            depth: 0.0,
        };
        let push = [Push {
            cause: Cause::Seismic,
            thrust: &surface,
            inclination: 0.0,
        }];
        let l = Loading {
            stem: &push,
            ..*loading
        };
        assert_eq!(wall.stem_actions(&l, 0.39).unwrap()[1].shear, 0.0);
        assert_eq!(wall.stem_actions(&l, 0.41).unwrap()[1].shear, 5e3);
        let top = wall.stem_actions(loading, 0.0).unwrap();
        assert!(top.iter().all(|a| a.shear == 0.0 && a.axial.abs() < 1e-9));
    });
}

/// Level fill and a vertical back face: the soil over the heel is in horizontal equilibrium, so
/// the stem, the toe, the heel and the block where they meet must balance with factors, partial
/// contact and all.
#[test]
fn the_wall_is_in_equilibrium() {
    let mut case = Case::new();
    case.slope = 0.0;
    case.wall.stem.back_batter = 0.0;
    case.ground.water = Some(Water {
        depth: 2.7,
        unit_weight: 9.81e3,
    });
    let pressure = case.ground.pressure(Crack::Dry).unwrap();
    let push = [
        Push {
            cause: Cause::Earth,
            thrust: &pressure.soil,
            inclination: 0.0,
        },
        Push {
            cause: Cause::Surcharge,
            thrust: &pressure.surcharge,
            inclination: 0.0,
        },
        Push {
            cause: Cause::Water,
            thrust: &pressure.water,
            inclination: 0.0,
        },
    ];
    let wall = &case.wall;
    let factor = |a: Action| match a {
        Action::Push(Cause::Earth) => 3.0,
        Action::Push(Cause::Surcharge) => 1.75,
        Action::ToeSoil | Action::SurchargeWeight => 0.0,
        Action::HeelSoil => 1.1,
        Action::Concrete => 0.9,
        _ => 1.0,
    };
    let loading = Loading {
        fill: Fill {
            ground: &case.ground,
            height: FILL,
            slope: 0.0,
        },
        cover: Some(Cover {
            ground: &cover(17.5e3),
            height: 0.8,
        }),
        plane: &push,
        stem: &push,
        uplift: Some([4e3, 11e3]),
        inertia: 0.0,
        ties: &[],
        top: None,
    };
    let actions = wall.base_actions(&loading).unwrap();
    let total = combine(&actions, factor).unwrap();
    let plan = wall.plan().unwrap();
    let Contact::Pressed(contact) = plan.contact(total.load).unwrap() else {
        panic!("no equilibrium")
    };
    assert!(
        contact.contact_fraction < 0.95,
        "{}",
        contact.contact_fraction
    );

    // Whole wall: the contact pressure, integrated here, balances the factored actions.
    let b = wall.width();
    let [n, m] = integrate(0.0, b, 200_000, |x| {
        let q = contact.at([x, 0.0]);
        [q, q * x]
    });
    close(n, total.load.n, 1e-6);
    close(m, total.load.my, 1e-6);

    // Parts: up forces and moments about the tip of the toe at the underside.
    let (toe, back) = (0.9, 0.9 + 0.12 + 0.3);
    let slab = |slab: Slab| {
        let mut sum = wall.slab_contact(contact.plane, slab, 0.0).unwrap();
        for a in wall.slab_actions(&loading, slab, 0.0).unwrap() {
            sum.force += factor(a.action) * a.load.force;
            sum.moment += factor(a.action) * a.load.moment;
        }
        sum
    };
    let (front, rear) = (slab(Slab::Toe), slab(Slab::Heel));
    let (mut axial, mut shear, mut bending) = (0.0, 0.0, 0.0);
    for a in wall.stem_actions(&loading, 4.0).unwrap() {
        axial += factor(a.action) * a.axial;
        shear += factor(a.action) * a.shear;
        bending += factor(a.action) * a.moment;
    }
    // Block between the faces: contact and uplift below, its weight and that of the key.
    let [up, turn] = integrate(toe, back, 200_000, |x| {
        let q = contact.at([x, 0.0]) + 4e3 + 7e3 * x / b;
        [q, q * x]
    });
    // The key goes from 1.3 to 1.7 m, across the back face at 1.32.
    let (block, tail) = (0.9 * 24.5e3 * 0.42 * 0.55, 0.9 * 24.5e3 * 0.02 * 0.7);
    close(
        front.force + rear.force + up - block - tail - axial,
        0.0,
        0.2,
    );
    // Horizontal pressure on the end of the base: whole push less that on the stem.
    let whole: f64 = actions
        .iter()
        .map(|a| factor(a.action) * a.overturning)
        .sum();
    let above = bending + shear * 0.55;
    let on_end = whole - {
        let mut m = 0.0;
        for (p, a) in push.iter().zip(&actions[5..]) {
            let cut = p.thrust.above(FILL).unwrap();
            m += factor(a.action) * (cut.moment + cut.force * 0.55);
        }
        m
    };
    let middle = (toe + back) / 2.0;
    let sum = (front.force * toe - front.moment) + (rear.force * back + rear.moment) + turn
        - block * middle
        - tail * 1.31
        - axial * middle
        + above
        + on_end;
    close(sum, 0.0, 0.5);
}

#[test]
fn factors_and_loads_for_the_footing() {
    let a = BaseAction {
        action: Action::Push(Cause::Earth),
        vertical: 10.0,
        restoring: 30.0,
        horizontal: 40.0,
        overturning: 50.0,
    };
    let total = combine(
        &[
            a,
            BaseAction {
                action: Action::Concrete,
                ..a
            },
        ],
        |x| {
            if x == Action::Concrete {
                2.0
            } else {
                1.5
            }
        },
    )
    .unwrap();
    assert_eq!(
        (total.load.n, total.load.my, total.horizontal),
        (35.0, -70.0, 140.0)
    );
    fails(combine(&[a], |_| f64::NAN), "ENG-E-0008", "factor");
    // About the toe, plan.overturning sees the same two sides.
    let case = Case::new();
    case.with(|wall, loading| {
        let actions = wall.base_actions(loading).unwrap();
        let loads: Vec<_> = actions
            .iter()
            .flat_map(|a| [a.vertical_load(), a.horizontal_load()])
            .collect();
        let edges = wall.plan().unwrap().overturning(&loads).unwrap();
        let toe = edges
            .iter()
            .find(|e| e.from[0] == 0.0 && e.to[0] == 0.0)
            .unwrap();
        let uplift = -base(&actions, Action::Uplift).restoring;
        let tipping = uplift + actions.iter().map(|a| a.overturning).sum::<f64>();
        close(toe.overturning, tipping, 1e-12);
        let holding = uplift + actions.iter().map(|a| a.restoring).sum::<f64>();
        close(toe.resisting, holding, 1e-12);
    });
}

#[test]
fn errors() {
    let good = Case::new();
    let geometry = |change: &dyn Fn(&mut Wall), code: &str, text: &str| {
        let mut wall = good.wall.clone();
        change(&mut wall);
        fails(wall.plan(), code, text);
    };
    geometry(&|w| w.toe = -0.1, "ENG-E-0010", "toe");
    geometry(&|w| w.heel = f64::NAN, "ENG-E-0008", "heel");
    geometry(&|w| w.base_thickness = -0.1, "ENG-E-0010", "base");
    geometry(&|w| w.stem.height = 0.0, "ENG-E-0010", "height");
    geometry(&|w| w.stem.top = 0.0, "ENG-E-0010", "top");
    geometry(&|w| w.stem.front_batter = -0.1, "ENG-E-0010", "front");
    geometry(&|w| w.stem.back_batter = -0.1, "ENG-E-0010", "back");
    geometry(&|w| w.unit_weight = 0.0, "ENG-E-0010", "concrete");
    geometry(
        &|w| w.key.as_mut().unwrap().width = 0.0,
        "ENG-E-0010",
        "width of the key",
    );
    geometry(
        &|w| w.key.as_mut().unwrap().depth = 0.0,
        "ENG-E-0010",
        "depth of the key",
    );
    geometry(
        &|w| w.key.as_mut().unwrap().from_toe = 3.23,
        "ENG-E-0010",
        "beyond the heel",
    );
    let mut edge = good.wall.clone();
    edge.key.as_mut().unwrap().from_toe = 3.22;
    assert!(edge.plan().is_ok());

    good.with(|wall, loading| {
        let bad = |change: &dyn Fn(&mut Loading), code: &str, text: &str| {
            let mut l = *loading;
            change(&mut l);
            fails(wall.base_actions(&l), code, text);
        };
        bad(
            &|l| l.fill.height = 4.001,
            "ENG-E-0010",
            "fill must not be higher",
        );
        bad(&|l| l.fill.height = -1.0, "ENG-E-0010", "negative");
        bad(&|l| l.fill.slope = -0.1, "ENG-E-0010", "slope");
        bad(&|l| l.fill.slope = 1.6, "ENG-E-0010", "radians");
        for (unit_weight, height, text) in [
            (17e3, 4.1, "above the toe must not be higher"),
            (17e3, 0.9, "above the toe is 0.9 m high; extend"),
            (0.0, 0.8, "unit weight of a layer"),
        ] {
            let ground = &cover(unit_weight);
            let cover = Some(Cover { ground, height });
            let loading = Loading { cover, ..*loading };
            fails(wall.base_actions(&loading), "ENG-E-0010", text);
        }
        bad(
            &|l| l.uplift = Some([-1.0, 0.0]),
            "ENG-E-0010",
            "under the toe",
        );
        bad(
            &|l| l.uplift = Some([0.0, f64::NAN]),
            "ENG-E-0008",
            "under the heel",
        );
        bad(&|l| l.inertia = -0.1, "ENG-E-0010", "inertia");
        let mut steep = [loading.plane[0]];
        steep[0].inclination = 1.6;
        fails(
            wall.base_actions(&Loading {
                plane: &steep,
                ..*loading
            }),
            "ENG-E-0010",
            "inclination",
        );
        fails(
            wall.stem_actions(
                &Loading {
                    stem: &steep,
                    ..*loading
                },
                1.0,
            ),
            "ENG-E-0010",
            "inclination",
        );
        // A pressure that ends above the underside of the base, and layers above the base.
        let short = Distribution::linear(4.5, 0.0, 1e3).unwrap();
        let push = [Push {
            cause: Cause::Earth,
            thrust: &short,
            inclination: 0.0,
        }];
        fails(
            wall.base_actions(&Loading {
                plane: &push,
                ..*loading
            }),
            "ENG-E-0010",
            "extend",
        );
        let mut shallow = loading.fill.ground.clone();
        shallow.layers[1].thickness = 2.6;
        let fill = Fill {
            ground: &shallow,
            ..loading.fill
        };
        fails(
            wall.base_actions(&Loading { fill, ..*loading }),
            "ENG-E-0010",
            "extend",
        );
        fails(
            wall.stem_actions(loading, 4.001),
            "ENG-E-0010",
            "foot of the stem",
        );
        fails(wall.stem_actions(loading, -0.1), "ENG-E-0010", "negative");
        fails(
            wall.slab_actions(loading, Slab::Toe, 0.901),
            "ENG-E-0010",
            "beyond the tip",
        );
        fails(
            wall.slab_actions(loading, Slab::Heel, -0.1),
            "ENG-E-0010",
            "negative",
        );
    });
}

/// Two layers over the toe with the water in the second one, each a rectangle and the triangle
/// that the front batter leaves.
#[test]
fn soil_and_water_above_the_toe() {
    let case = Case::new();
    let mut front = cover(16e3);
    front.layers[0].thickness = 0.3;
    front.layers.push(Layer {
        thickness: 2.0,
        unit_weight: 18e3,
        saturated_unit_weight: 21e3,
        lateral: Lateral::cohesionless(0.0),
    });
    front.water = Some(Water {
        depth: 0.5,
        unit_weight: 9.81e3,
    });
    case.with(|wall, loading| {
        let loading = Loading {
            cover: Some(Cover {
                ground: &front,
                height: 0.8,
            }),
            ..*loading
        };
        let actions = wall.base_actions(&loading).unwrap();
        let toe = base(&actions, Action::ToeSoil);
        // The front face is at 0.9 + 0.03·h.
        let [w, m] = integrate(0.0, 0.8, 40_000, |h| {
            let unit = match h {
                _ if h > 0.5 => 16e3,
                _ if h > 0.3 => 18e3,
                _ => 21e3,
            };
            let x = 0.9 + 0.03 * h;
            [unit * x, unit * x * x / 2.0]
        });
        close(toe.vertical, w, 1e-4);
        close(toe.restoring, m, 1e-4);
    });
}

/// Passive pressure 5 + 60·z kPa: on the base, on the key and below a section of the key.
#[test]
fn passive_on_the_base_and_on_the_key() {
    let thrust = Distribution::linear(3.0, 5e3, 185e3).unwrap();
    let key = Key {
        from_toe: 1.0,
        width: 0.4,
        depth: 0.6,
    };
    let passive = |ignored| Passive {
        thrust: &thrust,
        depth: 1.2,
        ignored,
    };
    let by_hand = |from: f64, to: f64, about: f64| {
        integrate(from, to, 20_000, |z| {
            let p = 5e3 + 60e3 * z;
            [p, p * (z - about)]
        })
    };
    close(
        passive(0.0).on_base().unwrap(),
        by_hand(0.0, 1.2, 0.0)[0],
        1e-8,
    );
    close(
        passive(0.5).on_base().unwrap(),
        by_hand(0.5, 1.2, 0.0)[0],
        1e-8,
    );
    for (ignored, from_root) in [(0.0, 0.0), (0.5, 0.25), (1.4, 0.0), (1.4, 0.3)] {
        let root: f64 = 1.2 + from_root;
        let [f, m] = by_hand(root.max(ignored), 1.8, root);
        let found = passive(ignored).on_key(&key, from_root).unwrap();
        close(found.force, f, 1e-8);
        close(found.moment, m, 1e-8);
    }
    let none = passive(2.0).on_key(&key, 0.0).unwrap();
    assert_eq!((none.force, none.moment), (0.0, 0.0));
    fails(
        passive(0.0).on_key(&key, 0.7),
        "ENG-E-0010",
        "below the bottom",
    );
    fails(passive(-1.0).on_base(), "ENG-E-0010", "does not count");
}

/// The force on a key turns the slab that has it: down in the toe and up in the heel.
#[test]
fn a_key_turns_its_slab() {
    let mut case = Case::new();
    let key = |from_toe| {
        Some(Key {
            from_toe,
            width: 0.4,
            depth: 0.5,
        })
    };
    // The faces of the stem are at 0.9 and 1.52.
    for (from_toe, toe, heel) in [(0.2, -7.0, 0.0), (1.0, 0.0, 0.0), (2.0, 0.0, 7.0)] {
        case.wall.key = key(from_toe);
        let at = |slab, d| case.wall.slab_key_moment(slab, d, 7.0).unwrap();
        assert_eq!((at(Slab::Toe, 0.0), at(Slab::Heel, 0.0)), (toe, heel));
        assert_eq!(at(Slab::Heel, 1.5), 0.0);
    }
}

#[test]
fn a_line_with_its_resultant() {
    for (arm, top, bottom) in [(1.0, 0.0, 20e3), (1.5, 10e3, 10e3), (1.8, 16e3, 4e3)] {
        let line = Distribution::with_resultant(3.0, 30e3, arm).unwrap();
        close(line.segments()[0].at_top, top, 1e-12);
        close(line.segments()[0].at_bottom, bottom, 1e-12);
        let whole = line.resultant().unwrap();
        close(whole.force, 30e3, 1e-12);
        close(whole.arm().unwrap(), arm, 1e-12);
    }
    let high = Distribution::with_resultant(3.0, 30e3, 2.1);
    fails(high, "ENG-E-0010", "two thirds");
}

/// Wall of three courses with soil and surcharge on its steps, a load on its top and a tie, by
/// hand; per metre, in kN.
#[test]
fn courses_with_their_steps_a_load_and_a_tie() {
    let course = |height, width, setback, unit_weight| Course {
        height,
        width,
        setback,
        unit_weight,
    };
    let ground = Ground {
        layers: vec![Layer {
            thickness: 4.0,
            unit_weight: 18.0,
            saturated_unit_weight: 20.0,
            lateral: Lateral::cohesionless(0.3),
        }],
        water: None,
        surcharge: 10.0,
    };
    let soil = ground.pressure(Crack::Dry).unwrap().soil;
    let push = [Push {
        cause: Cause::Earth,
        thrust: &soil,
        inclination: 0.0,
    }];
    let ties = [Tie {
        height: 2.5,
        inclination: rad(30.0),
        force: 40.0,
    }];
    let wall = Wall {
        toe: 0.3,
        heel: 0.2,
        base_thickness: 1.0,
        stem: Stem {
            height: 3.0,
            top: 1.0,
            front_batter: 0.0,
            back_batter: 0.0,
        },
        key: None,
        unit_weight: 17.0,
        courses: vec![
            course(1.0, 2.0, 0.0, 17.0),
            course(1.0, 1.5, 0.1, 17.0),
            course(1.0, 1.0, 0.2, 16.0),
        ],
        counterforts: None,
    };
    let loading = Loading {
        fill: Fill {
            ground: &ground,
            height: 3.0,
            slope: 0.0,
        },
        cover: None,
        plane: &push,
        stem: &push,
        uplift: None,
        inertia: 0.1,
        ties: &ties,
        top: Some(TopLoad {
            force: 25.0,
            eccentricity: 0.2,
        }),
    };
    let actions = wall.base_actions(&loading).unwrap();
    // Backs at 2.3, 1.9 and 1.6 m, and the plane at 2.5 m.
    let concrete = base(&actions, Action::Concrete);
    close(concrete.vertical, 17.0 * (2.5 + 2.0 + 1.5) + 16.0, 1e-12);
    let moment = 42.5 * 1.25 + 34.0 * 1.3 + 25.5 * 1.15 + 16.0 * 1.1;
    close(concrete.restoring, moment, 1e-12);
    let fill = base(&actions, Action::HeelSoil);
    let steps = [[0.2, 3.0, 2.4], [0.4, 2.0, 2.1], [0.3, 1.0, 1.75]];
    let weight = steps.iter().map(|s| 18.0 * s[0] * s[1]).sum();
    close(fill.vertical, weight, 1e-12);
    let moment = steps.iter().map(|s| 18.0 * s[0] * s[1] * s[2]).sum();
    close(fill.restoring, moment, 1e-12);
    close(base(&actions, Action::SurchargeWeight).vertical, 9.0, 1e-12);
    let top = base(&actions, Action::TopLoad);
    close(top.restoring, 25.0 * (1.1 - 0.2), 1e-12);
    let tie = base(&actions, Action::Tie);
    let along = 40.0 * math::cos(rad(30.0));
    close(tie.vertical, 20.0, 1e-12);
    close(tie.restoring, 20.0 * 0.6, 1e-12);
    close(tie.horizontal, -along, 1e-12);
    close(tie.overturning, -along * 3.5, 1e-12);

    // Joint at the foot of the second course: 1.5 m thick, its middle at 1.15 m.
    let cut = wall.stem_actions(&loading, 2.0).unwrap();
    let find = |action| cut.iter().find(|a| a.action == action).unwrap();
    close(find(Action::Concrete).axial, 41.5, 1e-12);
    close(find(Action::Concrete).moment, 16.0 * 0.05, 1e-12);
    close(find(Action::HeelSoil).axial, 18.0 * 0.3, 1e-12);
    close(find(Action::HeelSoil).moment, -18.0 * 0.3 * 0.6, 1e-12);
    close(find(Action::SurchargeWeight).axial, 3.0, 1e-12);
    close(find(Action::SoilInertia).moment, 0.1 * 5.4 * 1.5, 1e-12);
    let earth = find(Action::Push(Cause::Earth)).moment;
    close(earth, 0.3 * 18.0 * 8.0 / 6.0, 1e-12);
    close(find(Action::TopLoad).moment, 25.0 * 0.25, 1e-12);
    close(find(Action::Tie).moment, 20.0 * 0.55 - along * 1.5, 1e-12);
    close(find(Action::Tie).shear, -along, 1e-12);
    let over = wall.stem_actions(&loading, 0.4).unwrap();
    assert!(over.iter().all(|a| a.action != Action::Tie));

    let mut other = wall.clone();
    other.courses[2].setback = 0.6;
    fails(other.plan(), "ENG-E-0010", "lie whole");
    other = wall.clone();
    other.stem.height = 3.1;
    fails(other.plan(), "ENG-E-0010", "their height");
}

/// Counterforts of 0.4 m each 4 m on a straight wall: they weigh 25 and take soil of 18 kN/m³.
#[test]
fn counterforts_take_the_place_of_soil() {
    let ground = Ground {
        layers: vec![Layer {
            thickness: 8.0,
            unit_weight: 18.0,
            saturated_unit_weight: 20.0,
            lateral: Lateral::cohesionless(0.3),
        }],
        water: None,
        surcharge: 0.0,
    };
    let mut wall = Wall {
        toe: 1.0,
        heel: 3.0,
        base_thickness: 0.5,
        stem: Stem {
            height: 6.0,
            top: 0.3,
            front_batter: 0.0,
            back_batter: 0.0,
        },
        key: None,
        unit_weight: 25.0,
        courses: vec![],
        counterforts: None,
    };
    let loading = Loading {
        fill: Fill {
            ground: &ground,
            height: 6.0,
            slope: 0.0,
        },
        cover: None,
        plane: &[],
        stem: &[],
        uplift: None,
        inertia: 0.0,
        ties: &[],
        top: None,
    };
    let before = wall.base_actions(&loading).unwrap();
    wall.counterforts = Some(Counterforts {
        spacing: 4.0,
        thickness: 0.4,
        length: 3.0,
        top: 0.0,
    });
    let after = wall.base_actions(&loading).unwrap();
    for (action, weight) in [(Action::Concrete, 25.0), (Action::HeelSoil, -18.0)] {
        let (a, b) = (base(&after, action), base(&before, action));
        close(a.vertical - b.vertical, 0.1 * 9.0 * weight, 1e-12);
        close(a.restoring - b.restoring, 0.1 * 9.0 * weight * 2.3, 1e-12);
    }
    close(wall.counterfort_depth(2.0), 0.3 + 2.0, 1e-12);
}

/// A panel far taller than wide is a strip held at both ends, and one far wider than tall a
/// cantilever. Between them, against finite elements of Kirchhoff written apart, whose mesh of
/// 160 × 160 is within 0.3 % of that of 80 × 80.
#[test]
fn panels_between_counterforts() {
    let even = |q: f64| {
        move |d: f64| {
            Ok(Cut {
                force: q * d,
                moment: q * d * d / 2.0,
            })
        }
    };
    let panel = |width, height, poisson| panel::Panel {
        width,
        height,
        poisson,
    };
    let m = panel(2.0, 16.0, 0.0).moments(even(1e3)).unwrap();
    close(m.counterfort.moment, -1e3 * 4.0 / 12.0, 1e-2);
    close(m.middle.moment, 1e3 * 4.0 / 24.0, 1e-2);
    let wide = panel(40.0, 3.0, 0.2);
    close(wide.moments(even(1e3)).unwrap().foot.moment, -4.5e3, 3e-3);
    let edge = wide.moments(|d| {
        Ok(Cut {
            force: 1e3,
            moment: 1e3 * d,
        })
    });
    close(edge.unwrap().foot.moment, -3e3, 1e-2);

    let growing = |d: f64| {
        Ok(Cut {
            force: 1e3 * d * d / 2.0,
            moment: 1e3 * d * d * d / 6.0,
        })
    };
    let table = [
        (4.0, 3.0, [-1.0700, 0.4760, -1.4019, 0.3854]),
        (2.0, 4.0, [-0.7972, 0.3783, -0.7316, 0.2066]),
        (4.0, 1.5, [-0.2997, 0.0907, -0.3896, 0.0436]),
    ];
    for (width, height, expected) in table {
        let m = panel(width, height, 0.2).moments(growing).unwrap();
        let found = [m.counterfort, m.middle, m.foot, m.height];
        for (found, expected) in found.iter().zip(expected) {
            close(found.moment, 1e3 * expected, 1e-2);
        }
    }
    fails(
        panel(3.0, 3.0, 0.5).moments(even(1e3)),
        "ENG-E-0010",
        "Poisson",
    );
}
