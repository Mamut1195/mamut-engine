//! Stone columns against the charts of Priebe and a federal example; rigid inclusions against the
//! exact solution of the linear cell and the balance of a rigid one.
use engine_geo::improvement::columns::{basic, bulging, Clay, Columns, Layer};
use engine_geo::improvement::inclusions::{
    Cell, Ground, Installation, Layer as Soil, Platform, Top,
};
use std::f64::consts::PI;

fn close(found: f64, expected: f64, tolerance: f64) {
    assert!(
        (found - expected).abs() <= tolerance * expected.abs(),
        "{found} != {expected}"
    );
}

/// Priebe (1995), page 36, layer 5 read on his charts: `A/Ac` = 4.53, 40°, `Dc/Ds` = 100, 61.3 kPa
/// of ground over its middle and 130 kPa of load give `n0` 2.35, `n1` 2.30 and `fd` 1.38.
#[test]
fn stone_columns_as_the_charts() {
    let columns = Columns {
        area_ratio: 1.0 / 4.53,
        friction_angle: 40f64.to_radians(),
        modulus: 100e6,
        unit_weight: 10e3,
        load: 130e3,
    };
    let layer = Layer {
        thickness: 12.26,
        modulus: 1e6,
        poisson: 1.0 / 3.0,
        unit_weight: 10e3,
        friction_angle: 0.0,
        cohesion: 20e3,
    };
    let found = columns.improve(&[layer]).unwrap()[0];
    close(found.basic, 2.35, 0.01);
    close(found.compressible, 2.30, 0.01);
    close(found.depth_factor, 1.38, 0.01);
    close(found.factor, found.depth_factor * found.compressible, 1e-14);
    close(found.untreated, 130e3 * 12.26 / 1e6, 1e-14);
    close(found.settlement, found.untreated / found.factor, 1e-14);
    // m' = 1 − 1/n1, and the rest of the load goes with the soil.
    close(found.cohesion, 20e3 / found.compressible, 1e-14);

    // As much stone as ground: it cannot beat both shortening together.
    let dense = Columns {
        area_ratio: 0.8,
        modulus: 5e6,
        ..columns
    };
    let found = dense.improve(&[layer]).unwrap()[0];
    close(found.factor, 1.0 + 0.8 * 4.0, 1e-12);
    // The area at which n0 is the ratio of moduli: n1 of a whole replacement is that ratio.
    let active = (1.0 - engine_core::math::sin(columns.friction_angle))
        / (1.0 + engine_core::math::sin(columns.friction_angle));
    let whole = Columns {
        area_ratio: 1.0 - 1e-12,
        ..columns
    };
    close(
        whole.improve(&[layer]).unwrap()[0].compressible,
        100.0,
        1e-9,
    );
    assert!(basic(0.5, active, 1.0 / 3.0) > 5.0);
}

/// FHWA/RD-83/027, appendix C, example 1: columns of 3.5 ft at 7 ft in triangles, 42°, in a clay
/// of 0.45 ksf with one of 0.2 ksf 20 ft down. 9.07 ksf on the column and 161 kips on the cell.
#[test]
fn bulging_as_the_federal_example() {
    let (ft, ksf) = (0.3048, 47_880.26);
    let columns = Columns {
        area_ratio: 0.227,
        friction_angle: 42f64.to_radians(),
        modulus: 1e8,
        unit_weight: 0.0,
        load: 1.0,
    };
    let clay = |top: f64, bottom: f64, strength: f64| Clay {
        depths: [top * ft, bottom * ft],
        strength: strength * ksf,
    };
    let soils = [
        clay(0.0, 20.0, 0.45),
        clay(20.0, 28.0, 0.2),
        clay(28.0, 40.0, 0.45),
    ];
    let found = bulging(&columns, 3.5 * ft, 22.0, 3.0, &soils).unwrap();
    assert_eq!(found.layer, 1);
    close(found.column / ksf, 9.07, 2e-3);
    close(found.soil / ksf, 2.25, 1e-12);
    close(found.load / ksf * 42.4, 161.0, 2e-3);
    // Without the soft clay, near the surface: 9.9 ksf.
    let found = bulging(&columns, 3.5 * ft, 22.0, 3.0, &soils[..1]).unwrap();
    close(found.column / ksf, 9.9, 1e-12);
}

fn cell(top: Top) -> Cell {
    Cell {
        area: 4.0,
        diameter: 0.4,
        length: 8.0,
        modulus: 1e10,
        toe: 1e9,
        installation: Installation::Bored,
        platform: Platform {
            thickness: 0.5,
            modulus: 60e6,
            pressuremeter_modulus: 2e5,
            unit_weight: 0.0,
            friction_angle: 38f64.to_radians(),
        },
        layers: vec![
            Soil {
                thickness: 3.0,
                modulus: 4e6,
                pressuremeter_modulus: 3e6,
                shaft: 1e9,
                ground: Ground::Fine,
            },
            Soil {
                thickness: 5.0,
                modulus: 6e6,
                pressuremeter_modulus: 5e6,
                shaft: 1e9,
                ground: Ground::Coarse,
            },
        ],
        load: 50e3,
        top,
        spacing: 0.02,
    }
}

/// Far from its limits the cell is linear, and a matrix exponential gives it exactly.
#[test]
fn a_linear_cell() {
    for (top, settlement, head, soil, stress) in [
        (
            Top::Slab,
            0.015285143015206082,
            0.0090512300669266,
            0.015057158143781812,
            758050.8439475945,
        ),
        (
            Top::Fill,
            0.019909524373848943,
            0.008985421700973422,
            0.01983366533214264,
            103476.58756278809,
        ),
    ] {
        let mut cell = cell(top);
        cell.spacing = 0.005;
        let found = cell.solve().unwrap();
        close(found.settlement, settlement, 1e-5);
        close(found.head, head, 1e-5);
        close(found.soil, soil, 1e-5);
        close(found.head_stress, stress, 1e-5);
        assert!(found.stations.windows(2).all(|s| s[0].depth < s[1].depth));
        close(found.stations[0].depth, -0.5, 1e-12);
        close(found.stations.last().unwrap().depth + 1.0, 9.0, 1e-9);
    }
}

/// A rigid inclusion whose friction and toe are at their limits: they hold its head and the soil
/// that hangs from it, `Q + P·qs·zn = P·qs·(L − zn) + toe`, and the soil takes the rest.
#[test]
fn a_rigid_inclusion_at_its_limits() {
    let mut cell = cell(Top::Slab);
    cell.modulus = 1e13;
    cell.toe = 800e3;
    cell.spacing = 0.01;
    cell.platform.pressuremeter_modulus = 20e6;
    cell.platform.unit_weight = 20e3;
    cell.layers = vec![Soil {
        thickness: 10.0,
        modulus: 2e6,
        pressuremeter_modulus: 1e12,
        shaft: 10e3,
        ground: Ground::Fine,
    }];
    let found = cell.solve().unwrap();
    let (head, side) = (PI * 0.04, PI * 0.4 * 10e3);
    let toe = 800e3 * head;
    let on_head = found.head_stress * head;
    let neutral = (side * 8.0 + toe - on_head) / (2.0 * side);
    // Between two stations.
    assert!((found.neutral_plane.unwrap() - neutral).abs() < cell.spacing);
    close(found.largest_force, on_head + side * neutral, 1e-3);
    close(found.resistance, found.largest_force, 1e-3);
    close(found.toe_stress, 800e3, 1e-9);
    // 60 kPa on the heads: the soil between takes what the inclusion leaves, at every depth.
    let around = 4.0 - head;
    let on_soil = 240e3 - on_head;
    let area = |z: f64| on_soil * z - side * z * z / 2.0;
    let at_neutral = on_soil - side * neutral;
    let rest = 8.0 - neutral;
    let shortening =
        (area(neutral) + at_neutral * rest + side * rest * rest / 2.0) / (around * 2e6);
    close(found.soil, shortening + 60e3 * 2.0 / 2e6, 2e-3);
    assert!(found.settlement < 0.8 * found.untreated);
    // ASIRI, table 5.III: Nq of 48.9 for 38°.
    let ratio = head / 4.0;
    close(found.head_limit, 48.9 / (ratio * 47.9 + 1.0) * 60e3, 1e-3);
}

#[test]
fn what_cannot_be() {
    let mut short = cell(Top::Slab);
    short.length = 9.0;
    let mut wide = cell(Top::Slab);
    wide.area = 0.1;
    let mut weak = cell(Top::Fill);
    weak.toe = 1.0;
    // Too thin to take the load over the inclusion to the soil.
    weak.platform.thickness = 0.05;
    for layer in &mut weak.layers {
        layer.shaft = 1e-3;
    }
    for bad in [short, wide, weak] {
        assert_eq!(bad.solve().unwrap_err().code, "ENG-E-0010");
    }
    let columns = Columns {
        area_ratio: 0.2,
        friction_angle: 0.7,
        modulus: 1e6,
        unit_weight: 0.0,
        load: 1e5,
    };
    let stiff = Layer {
        thickness: 1.0,
        modulus: 2e6,
        poisson: 0.3,
        unit_weight: 0.0,
        friction_angle: 0.0,
        cohesion: 0.0,
    };
    assert_eq!(columns.improve(&[stiff]).unwrap_err().code, "ENG-E-0010");
}
