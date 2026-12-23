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

/// The stirrups give 0.4 MN per unit of cotangent, and the struts 2 MN times sine and cosine:
/// both agree where 1 + cot² is 5.
#[test]
fn strongest_strut_angle() {
    let web = Web {
        width: 0.4,
        lever_arm: 0.5,
        concrete: 0.0,
        struts: Struts {
            stress: 10e6,
            cot: 1.0,
        },
    };
    let cot = |web: Web, range| web.strongest(&STIRRUPS, range).unwrap().struts.cot;
    close(cot(web, [1.0, 2.5]), 2.0);
    close(cot(web, [0.5, 1.5]), 1.5);
    close(cot(web, [2.2, 2.5]), 2.2);
    close(cot(web, [0.5, 0.8]), 0.8);
    // No angle of a fine sweep resists more, also with concrete and with weak struts.
    for (concrete, stress) in [(0.0, 10e6), (120e3, 10e6), (120e3, 3e6)] {
        let web = Web {
            concrete,
            struts: Struts { stress, cot: 1.0 },
            ..web
        };
        let best = web.strongest(&STIRRUPS, [0.4, 2.5]).unwrap();
        let best = best.strength(&STIRRUPS).unwrap().total;
        for i in 0..=2100 {
            let cot = 0.4 + 0.001 * f64::from(i);
            let other = Web {
                struts: Struts { stress, cot },
                ..web
            };
            assert!(other.strength(&STIRRUPS).unwrap().total <= best * (1.0 + 1e-12));
        }
    }
    assert!(web.strongest(&STIRRUPS, [2.0, 1.0]).is_err());
}

fn side(width: f64, lever_arm: f64, concrete: f64, shear: f64) -> Side {
    Side {
        web: Web {
            width,
            lever_arm,
            concrete,
            struts: Struts {
                stress: 10e6,
                cot: 1.5,
            },
        },
        stirrups: STIRRUPS,
        shear,
    }
}

#[test]
fn shear_in_two_directions() {
    let tube = Tube::inside(&Shape::rectangle(0.4, 0.6).unwrap(), 0.1).unwrap();
    // One direction alone is the case of one web.
    let (y, z) = (side(0.4, 0.5, 60e3, 250e3), side(0.6, 0.3, 45e3, 0.0));
    let one = combined(&y.web, &STIRRUPS, 250e3, Some((&tube, 2e4))).unwrap();
    for sides in [[&y, &z], [&z, &y]] {
        let both = combined_both(sides, Some((&tube, 2e4)), 1.7).unwrap();
        close(both.stirrups, one.stirrups);
        close(both.struts, one.struts);
        close(both.longitudinal, one.longitudinal);
    }
    // Round section: with exponent 2, turning the shear changes nothing.
    let whole = combined(&side(0.4, 0.4, 60e3, 0.0).web, &STIRRUPS, 300e3, None).unwrap();
    for (cos, sin) in [(0.6, 0.8), (0.28, 0.96)] {
        let sides = [cos, sin].map(|part| side(0.4, 0.4, 60e3, 300e3 * part));
        let turned = combined_both([&sides[0], &sides[1]], None, 2.0).unwrap();
        close(turned.stirrups, whole.stirrups);
        close(turned.struts, whole.struts);
        close(turned.longitudinal, 1.5 * 240e3 * (cos + sin));
    }
    // Without concrete, exponent 1 adds the shares, and the stirrups of the short arm rule
    // in proportion to it.
    let (y, z) = (side(0.4, 0.5, 0.0, 200e3), side(0.6, 0.3, 0.0, 90e3));
    let added = combined_both([&y, &z], None, 1.0).unwrap();
    close(added.stirrups, 200e3 / 600e3 + 90e3 / 360e3);
    // The concrete is used once: each shear equals what it takes alone in that direction.
    let (y, z) = (side(0.4, 0.5, 60e3, 60e3), side(0.6, 0.3, 45e3, 45e3));
    let shared = combined_both([&y, &z], None, 1.0).unwrap();
    close(shared.stirrups, 30e3 / 600e3 + 22.5e3 / 360e3);
    assert!(combined_both([&y, &z], None, 0.9).is_err());
}
