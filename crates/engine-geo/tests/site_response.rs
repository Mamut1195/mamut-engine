//! Site response against closed solutions of one layer, waves followed by hand in time, and
//! equilibrium.
use engine_core::math;
use engine_core::EResult;
use engine_geo::site_response::*;

const PI: f64 = std::f64::consts::PI;

fn close(value: f64, expected: f64, tolerance: f64) {
    assert!(
        (value - expected).abs() <= tolerance * expected.abs(),
        "{value} instead of {expected}"
    );
}

fn layer(thickness: f64, density: f64, velocity: f64, damping: f64) -> EResult<ColumnLayer> {
    Ok(ColumnLayer {
        thickness,
        density,
        velocity,
        curve: Curve::linear(damping)?,
    })
}

fn rock(density: f64, velocity: f64, damping: f64) -> Rock {
    Rock::Elastic {
        density,
        velocity,
        damping,
    }
}

/// Pulses without symmetry, with rest at the end.
fn record(points: usize, step: f64) -> Record {
    let value = |i: usize| {
        let t = i as f64 * step;
        let decay = math::exp(-1.5 * t);
        3.0 * t * decay * (math::sin(9.0 * t) + 0.6 * math::sin(31.0 * t + 1.0))
    };
    Record {
        acceleration: (0..points).map(value).collect(),
        step,
    }
}

fn largest(series: &[f64]) -> f64 {
    series.iter().fold(0.0, |a, b| a.max(b.abs()))
}

/// One layer: `1/cos kH` over a rigid base, and `1/(cos kH + i·α·sin kH)` over elastic rock with
/// the record in an outcrop, with complex `k` and `α`.
#[test]
fn one_layer_is_exact() -> EResult<()> {
    let (h, d) = (30.0, 0.08);
    let soil = layer(h, 1900.0, 240.0, d)?;
    // v* = v·√(G*/G) = v·(cos θ + i·sin θ), with G*/G = 1 − 2d² + 2id√(1 − d²) of size 1.
    let theta = 0.5 * math::atan2(2.0 * d * math::sqrt(1.0 - d * d), 1.0 - 2.0 * d * d);
    let alpha = 1900.0 * 240.0 / (2400.0 * 1100.0);
    let still = record(16, 0.01);
    let run = |rock, input| {
        Column {
            layers: vec![soil.clone()],
            rock,
        }
        .response(&still, input, &Iteration::default())
    };
    let rigid = run(Rock::Rigid, Input::Outcrop)?;
    let within = run(rock(2400.0, 1100.0, 0.0), Input::Within)?;
    let outcrop = run(rock(2400.0, 1100.0, 0.0), Input::Outcrop)?;
    for frequency in [0.3, 2.0, 5.7, 14.0, 60.0] {
        let k = 2.0 * PI * frequency * h / 240.0;
        let (a, b) = (k * math::cos(theta), -k * math::sin(theta)); // kH = a + ib
        let cosine = [math::cos(a) * math::cosh(b), -math::sin(a) * math::sinh(b)];
        let sine = [math::sin(a) * math::cosh(b), math::cos(a) * math::sinh(b)];
        close(
            rigid.amplification(frequency)?.0,
            1.0 / math::hypot(cosine[0], cosine[1]),
            1e-11,
        );
        close(
            within.amplification(frequency)?.0,
            rigid.amplification(frequency)?.0,
            1e-12,
        );
        // i·α*·sin, with α* = α·(cos θ + i·sin θ).
        let (ar, ai) = (alpha * math::cos(theta), alpha * math::sin(theta));
        let whole = [
            cosine[0] - (ar * sine[1] + ai * sine[0]),
            cosine[1] + ar * sine[0] - ai * sine[1],
        ];
        let (size, phase) = outcrop.amplification(frequency)?;
        close(size, 1.0 / math::hypot(whole[0], whole[1]), 1e-11);
        let turn = phase + math::atan2(whole[1], whole[0]);
        assert!(math::sin(turn).abs() < 1e-10 && math::cos(turn) > 0.0);
    }
    Ok(())
}

/// Without damping the wave goes up and down, and each time leaves part of it in the rock: the
/// surface is a sum of delayed records. The travel time is 12 steps, so the sum is exact.
#[test]
fn undamped_layer_follows_the_wave() -> EResult<()> {
    let step = 0.01;
    let alpha = 1800.0 * 150.0 / (2200.0 * 600.0);
    let column = Column {
        layers: vec![layer(18.0, 1800.0, 150.0, 0.0)?],
        rock: rock(2200.0, 600.0, 0.0),
    };
    let input = record(1500, step);
    let response = column.response(&input, Input::Outcrop, &Iteration::default())?;
    let surface = response.acceleration(0, Input::Within)?;
    assert_eq!(surface.len(), 1500);
    let bounce = -(1.0 - alpha) / (1.0 + alpha);
    let peak = largest(&surface);
    for (i, value) in surface.iter().enumerate() {
        let (mut sum, mut part) = (0.0, 2.0 / (1.0 + alpha));
        let mut late = 12;
        while late <= i {
            sum += part * input.acceleration[i - late];
            part *= bounce;
            late += 24;
        }
        assert!((value - sum).abs() < 1e-6 * peak, "{i}: {value} {sum}");
    }
    close(response.peak_acceleration(0)?, peak, 1e-12);
    // Outcropping rock is the record, and the rock under the soil is not.
    let top = response.acceleration(1, Input::Outcrop)?;
    let under = response.acceleration(1, Input::Within)?;
    for (a, b) in top.iter().zip(&input.acceleration) {
        assert!((a - b).abs() < 1e-12 * peak);
    }
    assert!((largest(&under) / largest(&top) - 1.0).abs() > 0.05);
    Ok(())
}

/// Several soils: dividing the layers changes nothing, the record within gives the same motion
/// as in the outcrop, and the stress is the inertia of the soil above.
#[test]
fn layers_are_consistent() -> EResult<()> {
    let soils = [
        (6.0, 1700.0, 140.0, 0.05),
        (9.0, 1850.0, 210.0, 0.03),
        (12.0, 2000.0, 330.0, 0.02),
    ];
    let column = |pieces: usize| -> EResult<Column> {
        let mut layers = Vec::new();
        for (h, density, velocity, damping) in soils {
            for _ in 0..pieces {
                layers.push(layer(h / pieces as f64, density, velocity, damping)?);
            }
        }
        Ok(Column {
            layers,
            rock: rock(2300.0, 900.0, 0.01),
        })
    };
    let input = record(1000, 0.01);
    let run =
        |pieces, input: &Record, kind| column(pieces)?.response(input, kind, &Iteration::default());
    let whole = run(1, &input, Input::Outcrop)?;
    let fine = run(45, &input, Input::Outcrop)?;
    let (a, b) = (
        whole.acceleration(0, Input::Within)?,
        fine.acceleration(0, Input::Within)?,
    );
    let peak = largest(&a);
    for (a, b) in a.iter().zip(&b) {
        assert!((a - b).abs() < 1e-9 * peak);
    }
    // The middle of the second soil is the middle of its 23rd piece. Above it, by parabolas of
    // the accelerations at the tops of the pieces.
    close(fine.layers[45 + 22].strain, whole.layers[1].strain, 1e-9);
    let mut tops = Vec::new();
    for i in 0..=68 {
        tops.push(fine.acceleration(i, Input::Within)?);
    }
    let mut stress = vec![0.0; 1000];
    for (i, stress) in stress.iter_mut().enumerate() {
        for j in 0..67 {
            let (h, density) = if j < 45 {
                (6.0 / 45.0, 1700.0)
            } else {
                (0.2, 1850.0)
            };
            *stress += density * h * (tops[j][i] + tops[j + 1][i]) / 2.0;
        }
        // Half of the piece in the middle.
        *stress += 1850.0 * 0.1 * (0.75 * tops[67][i] + 0.25 * tops[68][i]);
    }
    close(fine.layers[45 + 22].stress, largest(&stress), 1e-3);

    // The motion under the soil, as a record within, gives back the same surface.
    let mut under = whole.acceleration(3, Input::Within)?;
    under.resize(2000, 0.0);
    let again = run(
        1,
        &Record {
            acceleration: under,
            step: 0.01,
        },
        Input::Within,
    )?;
    let again = again.acceleration(0, Input::Within)?;
    for (a, b) in a.iter().zip(&again) {
        assert!((a - b).abs() < 1e-3 * peak, "{a} {b}");
    }
    Ok(())
}

fn sand() -> EResult<Curve> {
    let point = |strain, modulus, damping| CurvePoint {
        strain,
        modulus,
        damping,
    };
    Curve::new(vec![
        point(1e-6, 1.0, 0.01),
        point(1e-5, 0.97, 0.015),
        point(1e-4, 0.75, 0.05),
        point(1e-3, 0.28, 0.16),
        point(1e-2, 0.06, 0.26),
    ])
}

/// The modulus and damping are those of the curve at 0.65 of the strain, and running the linear
/// column that has them gives the same motion.
#[test]
fn equivalent_linear_closes() -> EResult<()> {
    let curve = sand()?;
    let layers: Vec<ColumnLayer> = [(3.0, 150.0), (4.0, 190.0), (8.0, 260.0)]
        .into_iter()
        .map(|(thickness, velocity)| ColumnLayer {
            thickness,
            density: 1850.0,
            velocity,
            curve: curve.clone(),
        })
        .collect();
    let column = Column {
        layers,
        rock: rock(2300.0, 800.0, 0.01),
    };
    let input = record(1000, 0.01);
    let iteration = Iteration {
        tolerance: 1e-6,
        ..Iteration::default()
    };
    let response = column.response(&input, Input::Outcrop, &iteration)?;
    assert!(response.iterations > 3);
    let mut linear = Vec::new();
    for (soil, state) in column.layers.iter().zip(&response.layers) {
        let (modulus, damping) = curve.at(0.65 * state.strain);
        let small = 1850.0 * soil.velocity * soil.velocity;
        close(state.modulus, modulus * small, 1e-5);
        close(state.damping, damping, 1e-5);
        assert!(modulus < 0.9, "{modulus}");
        linear.push(layer(
            soil.thickness,
            1850.0,
            math::sqrt(state.modulus / 1850.0),
            state.damping,
        )?);
    }
    let same = Column {
        layers: linear,
        ..column.clone()
    };
    let same = same.response(&input, Input::Outcrop, &Iteration::default())?;
    assert_eq!(same.iterations, 1);
    close(
        same.peak_acceleration(0)?,
        response.peak_acceleration(0)?,
        1e-9,
    );
    // A weak record leaves the soil as it was, and a strong one amplifies less.
    let scaled = |s: f64| Record {
        acceleration: input.acceleration.iter().map(|a| a * s).collect(),
        step: 0.01,
    };
    let weak = column.response(&scaled(1e-5), Input::Outcrop, &iteration)?;
    close(weak.layers[0].modulus, 1850.0 * 150.0 * 150.0, 1e-12);
    let ratio = |r: &Response, s: f64| r.peak_acceleration(0).map(|p| p / s);
    assert!(ratio(&weak, 1e-5)? > ratio(&response, 1.0)?);
    // The curve is straight in the logarithm and flat outside.
    close(curve.at(math::sqrt(1e-3 * 1e-4)).0, 0.515, 1e-12);
    assert_eq!((curve.at(0.0), curve.at(1.0)), ((1.0, 0.01), (0.06, 0.26)));
    Ok(())
}

#[test]
fn data_out_of_range() -> EResult<()> {
    assert!(Curve::linear(5.0).is_err());
    assert!(Curve::new(vec![]).is_err());
    let column = |velocity, damping| -> EResult<Column> {
        Ok(Column {
            layers: vec![layer(400.0, 1800.0, velocity, damping)?],
            rock: Rock::Rigid,
        })
    };
    let input = record(100, 0.001);
    let run = |c: &Column, r: &Record| c.response(r, Input::Within, &Iteration::default());
    assert!(run(&column(0.0, 0.05)?, &input).is_err());
    let short = Record {
        acceleration: vec![1.0],
        step: 0.01,
    };
    assert!(run(&column(100.0, 0.05)?, &short).is_err());
    let hole = Record {
        acceleration: vec![1.0, f64::NAN],
        step: 0.01,
    };
    let error = run(&column(100.0, 0.05)?, &hole).unwrap_err();
    assert!(format!("{error}").contains("ENG-E-0008"));
    // So much damping that e^{kH} overflows: the surface does not move, and nothing breaks.
    let dead = run(&column(20.0, 0.6)?, &input)?;
    assert!(dead.amplification(400.0)?.0 < 1e-300);
    assert!(dead.acceleration(2, Input::Within).is_err());
    let limit = Iteration {
        limit: 0,
        ..Iteration::default()
    };
    let none = column(100.0, 0.05)?.response(&input, Input::Within, &limit);
    assert!(none.is_err());
    Ok(())
}
