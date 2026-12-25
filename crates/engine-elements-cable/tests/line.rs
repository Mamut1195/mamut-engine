//! Power lines against closed formulas, each other, and the published examples of USDA RUS
//! Bulletin 1724E-200 and of the Transmission Line Design Manual of the USBR.
use engine_core::math;
use engine_elements_cable::line::*;
use engine_linalg::ReferenceBackend;

const LB: f64 = 4.448_221_615_260_5;
const FT: f64 = 0.3048;
const PLF: f64 = LB / FT;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} vs {expected}, off by {:e}",
        (actual - expected).abs()
    );
}

/// 795 kcmil 26/7: weight and diameter of the bulletin; stiffness and expansion are typical.
fn drake() -> Conductor {
    Conductor {
        ea: 34.6e6,
        weight: 1.094 * PLF,
        diameter: 1.108 / 12.0 * FT,
        expansion: 18.9e-6,
    }
}

#[test]
fn loads_of_ice_and_wind() {
    // Bulletin 1724E-200, example 9-2: 1/2 in of ice makes 2.0930 lb/ft of 1.094, with ice of
    // 57 lb/ft³.
    let weather = Weather {
        ice_thickness: 0.5 / 12.0 * FT,
        ice_weight: 57.0 * LB / (FT * FT * FT),
        wind_pressure: 6.0 * LB / (FT * FT),
        ..Weather::default()
    };
    let [down, side] = drake().loads(&weather).unwrap();
    close(down / PLF, 2.0930, 1e-3);
    // By hand, 6 psf on 2.108 in.
    close(side / PLF, 6.0 * 2.108 / 12.0, 1e-12);
}

#[test]
fn published_ruling_span_sag_and_support_tension() {
    // Example 9-1.
    let spans = [925.0, 1380.0, 495.0, 1005.0].map(|l| l * FT);
    close(ruling_span(&spans).unwrap() / FT, 1094.0, 0.5);
    // Example 9-3: 9173 lb at midspan and 21.95 ft of sag make 9197 lb at the support. That sag
    // is not the one of 800 ft with 9173 lb, 9.5 ft, so what is checked is T = H + w S.
    let span = Span {
        length: 800.0 * FT,
        rise: 0.0,
    };
    let calm = Weather::default();
    let hung = span
        .string(drake(), &calm, 9173.0 * LB)
        .unwrap()
        .hang(&calm)
        .unwrap();
    close(
        hung.support_tensions[0],
        hung.tension + 1.094 * PLF * hung.sag,
        1.0,
    );
    // Example 9-2: the longest span held with 12 600 lb is 1.33 T/w = 8007 ft; more precisely
    // 1.3255 T/w = 7980 ft.
    let ice = Conductor {
        weight: 2.0930 * PLF,
        ea: 1e12,
        ..drake()
    };
    let held = |length: f64| {
        let span = Span {
            length: length * FT,
            rise: 0.0,
        };
        span.string_to_support_tension(ice, &calm, 12_600.0 * LB)
    };
    assert_eq!(held(8007.0).unwrap_err().code, "ENG-E-0010");
    let hung = held(7970.0).unwrap().hang(&calm).unwrap();
    close(hung.support_tensions[1] / LB, 12_600.0, 1e-3);
    // Section 9.11: there the sag is 0.337 of the span.
    close(hung.sag / (7970.0 * FT), 0.337, 0.02);
}

#[test]
fn support_tension_of_steep_spans() {
    let wind = Weather {
        wind_pressure: 700.0,
        temperature: -10.0,
        ..Weather::default()
    };
    for (length, rise) in [(300.0, 0.0), (300.0, 200.0), (150.0, -400.0)] {
        let span = Span { length, rise };
        let strung = span
            .string_to_support_tension(drake(), &wind, 40e3)
            .unwrap();
        let hung = strung.hang(&wind).unwrap();
        close(
            hung.support_tensions[0].max(hung.support_tensions[1]),
            40e3,
            1e-4,
        );
        assert!(hung.tension < 40e3);
        close(
            math::tan(hung.swing),
            700.0 * drake().diameter / drake().weight,
            1e-12,
        );
    }
}

/// The exact change of state keeps the unstressed length, checked here with the closed
/// catenary; with a small sag the cubic agrees.
#[test]
fn change_of_state_keeps_the_unstressed_length() {
    let conductor = drake();
    let strung_in = Weather {
        temperature: 15.0,
        ..Weather::default()
    };
    let states = [
        Weather {
            temperature: 75.0,
            ..strung_in
        },
        Weather {
            temperature: -20.0,
            ..strung_in
        },
        Weather {
            temperature: 75.0,
            permanent_strain: 4e-4,
            ..strung_in
        },
        Weather {
            temperature: -5.0,
            ice_thickness: 0.0127,
            ice_weight: 8950.0,
            wind_pressure: 190.0,
            ..strung_in
        },
    ];
    for length in [120.0, 300.0, 900.0] {
        let span = Span { length, rise: 0.0 };
        let strung = span.string(conductor, &strung_in, 25e3).unwrap();
        for weather in states {
            let hung = strung.hang(&weather).unwrap();
            let [down, side] = conductor.loads(&weather).unwrap();
            let load = math::hypot(down, side);
            // Level span: stretched arc (2H/w) sinh(wL/2H) with w per stretched length differs
            // only by the strain, so integrate the exact elastic form instead:
            // L = H L₀/EA + (2H/w) asinh(w L₀/2H), per unstressed length.
            let hot = strung.unstressed_length()
                * (1.0 + conductor.expansion * weather.temperature)
                * (1.0 + weather.permanent_strain);
            let w = load * strung.unstressed_length() / hot;
            let h = hung.tension;
            let reach = h * hot / conductor.ea + 2.0 * h / w * math::asinh(w * hot / (2.0 * h));
            close(reach, length, 1e-10 * length);
            let strain =
                conductor.expansion * (weather.temperature - 15.0) + weather.permanent_strain;
            let from = ParabolicState {
                load: conductor.weight,
                tension: 25e3,
            };
            let cubic = checked_cubic(from, load, strain, length, conductor.ea);
            close(cubic / h, 1.0, 0.012);
            close(
                parabolic_sag(load, length, h).unwrap() / hung.sag,
                1.0,
                0.01,
            );
        }
    }
    assert!(change_of_state(
        ParabolicState {
            load: 1.0,
            tension: 0.0
        },
        1.0,
        0.0,
        1.0,
        1.0
    )
    .is_err());
}

/// The cubic, with its own equation checked.
fn checked_cubic(from: ParabolicState, load: f64, strain: f64, length: f64, ea: f64) -> f64 {
    let h = change_of_state(from, load, strain, length, ea).unwrap();
    let slack = |w: f64, t: f64| w * w * length * length / (24.0 * t * t);
    let change = slack(load, h) - slack(from.load, from.tension);
    close(change - strain - (h - from.tension) / ea, 0.0, 1e-13);
    h
}

/// Bulletin 1724E-200, figure 7-6: 800 ft of wind span and 241.4 ft of weight span swing the
/// string of 135 lb to tan φ = 1.460/1.094 with 0.554 lb/ft of wind.
#[test]
fn published_swing_of_a_string() {
    // The table supposes that all the strings of the line swing alike; next to two dead ends the
    // conductor holds the clamp back, so the string is made very short.
    // Two spans of 800 ft whose middle tower is lower, so that it carries 241.37 ft of weight.
    let conductor = drake();
    let wind = Weather {
        wind_pressure: 6.0 * LB / (FT * FT),
        ..Weather::default()
    };
    let string = InsulatorString {
        length: 0.05,
        weight: 135.0 * LB,
        wind_area: 0.0,
    };
    let tension = 20e3;
    let mut drop = 5.0;
    // The weight span depends on the drop: secant on the vertical force.
    let solve = |drop: f64| {
        let clamps = vec![
            [0.0, 0.0, 0.0],
            [800.0 * FT, 0.0, -drop],
            [1600.0 * FT, 0.0, 0.0],
        ];
        let section = Section::string(conductor, &wind, tension, clamps, vec![string]).unwrap();
        let state = section
            .hang(&mut ReferenceBackend, &[Some(wind); 2])
            .unwrap();
        let force = state.strings[0].force_on_tower;
        (
            (-force[2] - 135.0 * LB) / (1.094 * PLF) / FT,
            state.strings[0],
        )
    };
    let (mut last, mut value) = (0.0, solve(0.0).0);
    for _ in 0..8 {
        let now = solve(drop).0;
        let next = drop - (now - 241.37) * (drop - last) / (now - value);
        (last, value, drop) = (drop, now, next);
        if (now - 241.37).abs() < 1e-6 {
            break;
        }
    }
    let (weight_span, string) = solve(last);
    close(weight_span, 241.37, 1e-4);
    close(math::tan(string.swing), 1.460 / 1.094, 0.01);
}

#[test]
fn sections_against_the_ruling_span() {
    let conductor = drake();
    let calm = Weather {
        temperature: 15.0,
        ..Weather::default()
    };
    let hot = Weather {
        temperature: 70.0,
        ..calm
    };
    let lengths = [300.0, 280.0, 330.0, 310.0];
    let mut clamps = vec![[0.0, 0.0, 0.0]];
    for l in lengths {
        let last = clamps[clamps.len() - 1];
        clamps.push([last[0] + l, 0.0, 0.0]);
    }
    let string = InsulatorString {
        length: 2.5,
        weight: 800.0,
        wind_area: 0.3,
    };
    let build =
        |string| Section::string(conductor, &calm, 25e3, clamps.clone(), vec![string; 3]).unwrap();
    // In the weather of stringing nothing moves.
    let state = build(string)
        .hang(&mut ReferenceBackend, &[Some(calm); 4])
        .unwrap();
    for (span, string) in state.spans.iter().zip(&state.strings) {
        close(span.unwrap().tension, 25e3, 1.0);
        close(string.swing, 0.0, 1e-5);
    }
    // Long strings equalize the tensions to that of the ruling span.
    let ruling = Span {
        length: ruling_span(&lengths).unwrap(),
        rise: 0.0,
    };
    let ruling = ruling
        .string(conductor, &calm, 25e3)
        .unwrap()
        .hang(&hot)
        .unwrap()
        .tension;
    let spread = |length: f64| {
        let section = build(InsulatorString { length, ..string });
        let state = section
            .hang(&mut ReferenceBackend, &[Some(hot); 4])
            .unwrap();
        let tensions = state.spans.iter().map(|s| s.unwrap().tension - ruling);
        tensions.fold(0.0, |m: f64, t| m.max(t.abs()))
    };
    let (short, long) = (spread(1.0), spread(60.0));
    assert!(long < 10.0 && short > 3.0 * long, "{short} {long}");
}

/// USBR, Transmission Line Design Manual, appendix A-1: broken conductor next to a string.
/// 4400 lb, 1.57 lb/ft, AE = 6 635 672 lb, strings of 12.58 ft and 265 lb. The equal spans of
/// its approximate method, of 970 ft, five of them left between the break and the dead end.
#[test]
fn published_broken_conductor() {
    let conductor = Conductor {
        ea: 6_635_672.0 * LB,
        weight: 1.57 * PLF,
        diameter: 0.03,
        expansion: 0.0,
    };
    let string = InsulatorString {
        length: 12.58 * FT,
        weight: 265.0 * LB,
        wind_area: 0.0,
    };
    let calm = Weather::default();
    let clamps = (0..7)
        .map(|i| [970.0 * FT * f64::from(i), 0.0, 0.0])
        .collect();
    let section = Section::string(conductor, &calm, 4400.0 * LB, clamps, vec![string; 5]).unwrap();
    let mut weather = [Some(calm); 6];
    weather[0] = None;
    let state = section.hang(&mut ReferenceBackend, &weather).unwrap();
    let tensions = state.spans[1..].iter().map(|s| s.unwrap().tension / LB);
    let moved = state
        .strings
        .iter()
        .map(|s| math::sin(s.swing) * 12.58 * 12.0);
    // Table E, exact method: horizontal tensions, lb, and displacements of the clamps, in. Its
    // spans go from 900 to 1040 ft and it does not raise the clamps, hence the tolerance.
    let table = [
        (2710.0, 145.8),
        (3620.0, 67.4),
        (3950.0, 32.8),
        (4120.0, 17.0),
        (4220.0, 7.5),
    ];
    for ((tension, moved), row) in tensions.zip(moved).zip(table) {
        close(tension / row.0, 1.0, 0.05);
        close(moved / row.1, 1.0, 0.12);
    }
    // By hand, next to the break: tan φ is the tension over half of the string and the weight of
    // the conductor up to its lowest point.
    let (span, string) = (state.spans[1].unwrap(), state.strings[0]);
    let down = 265.0 / 2.0 * LB + span.curve.end_tensions()[0][2].abs();
    close(math::tan(string.swing), span.tension / down, 1e-6);
    // Before the break nothing hung from the strings but their own weight and the conductor's.
    close(
        -state.strings[4].force_on_tower[2] / LB,
        265.0 + 1.57 * 970.0,
        15.0,
    );
}

/// A line that turns and climbs, with ice in one span and wind across each: every clamp in
/// equilibrium by hand, and each string along the force that it carries.
#[test]
fn clamps_of_an_uneven_section_are_in_equilibrium() {
    let conductor = drake();
    let clamps = vec![
        [0.0, 0.0, 20.0],
        [260.0, 30.0, 45.0],
        [540.0, 0.0, 30.0],
        [700.0, -60.0, 60.0],
    ];
    let string = InsulatorString {
        length: 2.0,
        weight: 900.0,
        wind_area: 0.4,
    };
    let calm = Weather {
        temperature: 10.0,
        ..Weather::default()
    };
    let windy = Weather {
        temperature: -5.0,
        wind_pressure: 350.0,
        ..calm
    };
    let icy = Weather {
        ice_thickness: 0.015,
        ice_weight: 8950.0,
        ..windy
    };
    let section = Section::string(conductor, &calm, 28e3, clamps.clone(), vec![string; 2]).unwrap();
    let state = section
        .hang(
            &mut ReferenceBackend,
            &[Some(windy), Some(icy), Some(windy)],
        )
        .unwrap();
    for (i, hung) in state.strings.iter().enumerate() {
        let before = state.spans[i].unwrap().curve.end_tensions()[1];
        let after = state.spans[i + 1].unwrap().curve.end_tensions()[0];
        // Half of the string, with the mean of the winds across both spans.
        let mut half = [0.0, 0.0, -450.0];
        for pair in [i, i + 1] {
            let [a, b] = [clamps[pair], clamps[pair + 1]];
            let (x, y) = (b[0] - a[0], b[1] - a[1]);
            let push = 350.0 * 0.4 / 4.0 / math::hypot(x, y);
            half[0] -= push * y;
            half[1] += push * x;
        }
        let on_clamp: [f64; 3] = std::array::from_fn(|k| after[k] - before[k] + half[k]);
        let hinge = clamps[i + 1];
        let along = [
            hung.clamp[0] - hinge[0],
            hung.clamp[1] - hinge[1],
            hung.clamp[2] - hinge[2] - 2.0,
        ];
        let size = math::sqrt(on_clamp.iter().map(|v| v * v).sum::<f64>());
        for k in 0..3 {
            close(hung.force_on_tower[k], on_clamp[k] + half[k], 1e-3);
            close(along[k] / 2.0, on_clamp[k] / size, 3e-5);
        }
        assert!(hung.swing > 0.1);
    }
}

#[test]
fn the_tightest_conductor_within_its_limits() {
    let conductor = drake();
    let at = |temperature| Weather {
        temperature,
        ..Weather::default()
    };
    let icy = Weather {
        ice_thickness: 0.012,
        ice_weight: 8950.0,
        wind_pressure: 400.0,
        ..at(-10.0)
    };
    let clamps = vec![[0.0, 0.0, 0.0], [350.0, 0.0, 40.0]];
    let limits = [
        (at(15.0), TensionLimit::Horizontal(28e3)),
        (icy, TensionLimit::Support(55e3)),
    ];
    let (section, tension, governs) =
        Section::string_to_limits(conductor, &at(15.0), &limits, clamps.clone(), vec![]).unwrap();
    let hang = |section: &Section, weather| {
        let state = section.hang(&mut ReferenceBackend, &[Some(weather)]);
        state.unwrap().spans[0].unwrap()
    };
    // One span: the limit that governs is reached, and the other is not passed.
    assert_eq!(governs, 1);
    let [low, high] = hang(&section, icy).support_tensions;
    close(low.max(high), 55e3, 1e-3);
    close(hang(&section, at(15.0)).tension, tension, 1e-3);
    assert!(tension < 28e3);
    let (_, tension, governs) =
        Section::string_to_limits(conductor, &at(15.0), &limits[..1], clamps, vec![]).unwrap();
    assert_eq!(governs, 0);
    close(tension, 28e3, 1e-3);
}
