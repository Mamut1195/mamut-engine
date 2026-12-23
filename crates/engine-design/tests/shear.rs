//! Shear and torsion against equilibrium worked by hand.
use engine_design::section::Shape;
use engine_design::shear::*;

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-9 * expected.abs(),
        "{actual} is not {expected}"
    );
}

const STIRRUPS: Stirrups = Stirrups {
    area: 200e-6,
    legs: 4,
    spacing: 0.1,
    strength: 400e6,
};

/// Struts at cot 2, sine times cosine 2/5: a crack over a lever arm of 0.5 m is 1 m long, and
/// ten stirrups cross it.
#[test]
fn shear_truss() {
    let struts = Struts {
        stress: 10e6,
        cot: 2.0,
    };
    let web = Web {
        width: 0.25,
        lever_arm: 0.5,
        concrete: 50e3,
        struts,
    };
    let strength = web.strength(&STIRRUPS).unwrap();
    close(strength.steel, 10.0 * 200e-6 * 400e6);
    close(strength.crushing, 10e6 * 0.25 * 0.5 * 0.4);
    // The struts crush before the stirrups yield.
    close(strength.total, 500e3);
    let needed = web.required_stirrups(450e3, 400e6).unwrap().unwrap();
    close(needed, 400e3 / (0.5 * 2.0 * 400e6));
    let spaced = Stirrups {
        area: needed * 0.1,
        ..STIRRUPS
    };
    close(web.strength(&spaced).unwrap().total, 450e3);
    assert!(web.required_stirrups(501e3, 400e6).unwrap().is_none());
    assert_eq!(web.required_stirrups(40e3, 400e6).unwrap(), Some(0.0));
    assert!(web.required_stirrups(-1.0, 400e6).is_err());
}

#[test]
fn torsion_tube() {
    let struts = Struts {
        stress: 10e6,
        cot: 2.0,
    };
    let tube = Tube::inside(&Shape::rectangle(0.4, 0.6).unwrap(), 0.1).unwrap();
    close(tube.area, 0.3 * 0.5);
    close(tube.perimeter, 1.6);
    let strength = tube.strength(struts, &STIRRUPS, 1.2e-3, 500e6).unwrap();
    // One leg of 50 mm² every 0.1 m.
    close(strength.stirrups, 2.0 * 0.15 * 50e-6 * 400e6 / 0.1 * 2.0);
    close(
        strength.longitudinal,
        2.0 * 0.15 * 1.2e-3 * 500e6 / (1.6 * 2.0),
    );
    close(strength.crushing, 2.0 * 0.15 * 0.1 * 10e6 * 0.4);
    close(strength.total, strength.longitudinal);
    close(tube.cracking(2e6).unwrap(), 2.0 * 0.15 * 0.1 * 2e6);
    // L: the line 0.05 m inside, corner by corner.
    let corners = vec![
        [0.0, 0.0],
        [0.8, 0.0],
        [0.8, 0.3],
        [0.3, 0.3],
        [0.3, 0.9],
        [0.0, 0.9],
    ];
    let tube = Tube::inside(&Shape::polygon(corners.clone()).unwrap(), 0.1).unwrap();
    close(tube.area, 0.7 * 0.2 + 0.2 * 0.6);
    close(tube.perimeter, 2.0 * (0.7 + 0.8));
    // Two walls do not fit in 0.3 m.
    assert!(Tube::inside(&Shape::polygon(corners).unwrap(), 0.16).is_err());
}

/// Each force alone gives its own ratio, and the leg shares both.
#[test]
fn shear_and_torsion_together() {
    let struts = Struts {
        stress: 10e6,
        cot: 1.5,
    };
    let web = Web {
        width: 0.4,
        lever_arm: 0.5,
        concrete: 0.0,
        struts,
    };
    let tube = Tube::inside(&Shape::rectangle(0.4, 0.6).unwrap(), 0.1).unwrap();
    let shear = web.strength(&STIRRUPS).unwrap();
    let torsion = tube.strength(struts, &STIRRUPS, 1.0, 1e9).unwrap();
    let (v, t) = (2e5, 3e4);
    let both = combined(&web, &STIRRUPS, v, Some((&tube, t))).unwrap();
    close(both.stirrups, v / shear.steel + t / torsion.stirrups);
    close(both.struts, v / shear.crushing + t / torsion.crushing);
    close(both.longitudinal, 1.5 * (v + t * 1.6 / 0.3));
    let alone = combined(&web, &STIRRUPS, v, None).unwrap();
    close(alone.stirrups, v / shear.steel);
    close(alone.struts, v / shear.crushing);
    close(alone.longitudinal, 1.5 * v);
}
