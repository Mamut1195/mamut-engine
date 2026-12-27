//! Layers of reinforced soil: the examples of the FHWA, and a search of the wedge.
use engine_core::math;
use engine_geo::retaining::reinforced::*;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs(),
        "{actual} is not {expected}"
    );
}

fn rad(degrees: f64) -> f64 {
    degrees.to_radians()
}

fn mass(stretch: Stretch, slope: f64) -> Mass {
    Mass {
        height: 8.0,
        slope,
        unit_weight: 20e3,
        friction_angle: rad(34.0),
        stretch,
    }
}

/// The plane of an extensible reinforcement is that of the heaviest wedge, with its force
/// parallel to the surface, found by trying them.
#[test]
fn the_plane_is_that_of_the_heaviest_wedge() {
    for degrees in [0.0, 12.0, 25.0] {
        let beta = rad(degrees);
        let own = mass(Stretch::Extensible, beta);
        let thrust = |theta: f64| {
            let run = 1.0 / math::tan(theta);
            let weight = 20e3 * 32.0 * run / (1.0 - math::tan(beta) * run);
            weight * math::sin(theta - rad(34.0)) / math::cos(theta - rad(34.0) - beta)
        };
        let angles = (1..90_000).map(|i| rad(f64::from(i) / 1000.0));
        let best = angles
            .filter(|a| *a > beta + 0.01)
            .max_by(|a, b| thrust(*a).total_cmp(&thrust(*b)))
            .unwrap();
        close(own.active(0.0), 8.0 / math::tan(best), 1e-4);
        let run = 1.0 / math::tan(best);
        let area = 32.0 * run / (1.0 - math::tan(beta) * run);
        close(own.active_weight().unwrap(), 20e3 * area, 1e-4);
    }
}

/// The line of steel under a slope of 1:2, and its area by adding strips.
#[test]
fn the_line_of_steel_under_a_slope() {
    let own = mass(Stretch::Inextensible, math::atan(0.5));
    let whole = 8.0 / 0.85;
    close(own.active(0.0), 0.3 * whole, 1e-12);
    close(own.active(8.0 - whole / 4.0), 0.15 * whole, 1e-12);
    let strips = 200_000;
    let step = 0.3 * whole / f64::from(strips);
    let area: f64 = (0..strips)
        .map(|i| (f64::from(i) + 0.5) * step)
        .map(|x| (8.0 + x / 2.0 - x / (0.3 * whole) * whole / 2.0) * step)
        .sum();
    close(own.active_weight().unwrap(), 20e3 * area, 1e-9);
    let layer = own.layers(&[[1.0, 6.0], [2.5, 6.0], [7.0, 6.0]]).unwrap()[1];
    close(layer.spacing, 3.0, 1e-12);
    let embedded = 6.0 - 0.3 * whole;
    close(layer.embedded, embedded, 1e-12);
    close(layer.pulling, 20e3 * (2.5 + 1.4), 1e-12);
    let middle = 0.3 * whole + embedded / 2.0;
    close(layer.holding, 20e3 * (2.5 + middle / 2.0), 1e-12);
    assert!(own.layers(&[[2.0, 6.0], [1.0, 6.0]]).is_err());
}

/// Bars mats of example E4 of FHWA NHI-10-025, in feet and kips: at 9.37 ft, σH = 1.02 ksf and
/// 12.75 k for a panel 5 ft wide and 2.5 ft high. The factor of the weight is 1.35.
#[test]
fn bar_mats_of_the_fhwa() {
    let ratio = Profile {
        top: 2.5,
        below: 1.2,
        depth: 20.0,
    };
    let own = Mass {
        height: 26.0, // Any: it does not enter here.
        slope: 0.0,
        unit_weight: 0.125,
        friction_angle: rad(34.0),
        stretch: Stretch::Inextensible,
    };
    let found = own
        .layers(&[[6.87, 18.0], [9.37, 18.0], [11.87, 18.0]])
        .unwrap()[1];
    let k = ratio.at(9.37) * own.coefficient();
    let stress = k * 1.35 * (found.pulling + 0.25);
    close(stress, 1.02, 7e-3);
    close(stress * found.spacing * 5.0, 12.75, 7e-3);
    close(ratio.at(30.0) * own.coefficient(), 0.340, 3e-3);
}

/// The thrust tilts the mass, by hand.
#[test]
fn the_coherent_mass_tilts() {
    let force = 130e3 * 5.0;
    let found = tilted(130e3, 5.0, 200e3).unwrap();
    close(found, force / (5.0 - 400e3 / force), 1e-12);
    assert!(tilted(130e3, 5.0, 2e6).is_err());
}
