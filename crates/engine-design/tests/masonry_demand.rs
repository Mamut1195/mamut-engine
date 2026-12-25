//! Sections of masonry under the forces of an analysis, against equilibrium by hand.
use engine_design::masonry::demand::{Check, Section, SectionForces};
use engine_design::masonry::pier::{Axial, Ends, Joint, Masonry, Mode, Pier, Strengthening};

const MASONRY: Masonry = Masonry {
    joint: Joint {
        cohesion: 0.2e6,
        friction: 0.5,
        limit: None,
    },
    tension: 0.15e6,
    shape_factor: 1.3,
    crushing: 3e6,
};
const SECTION: Section = Section {
    length: 1.6,
    thickness: 0.25,
};
const FACTORS: [f64; 4] = [0.6, 0.7, 0.8, 0.9];

fn strength(forces: [f64; 3], check: Check) -> Option<f64> {
    let [compression, shear, moment] = forces;
    let forces = SectionForces {
        compression,
        shear,
        moment,
    };
    let found = SECTION.compare(&forces, &MASONRY, FACTORS, None).unwrap();
    found.iter().find(|c| c.check == check).map(|c| c.strength)
}

fn near(a: Option<f64>, b: f64) {
    let a = a.unwrap();
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{a} is not {b}");
}

/// Blocks and triangles of stress in equilibrium with the forces.
#[test]
fn each_mode_is_the_equilibrium_of_its_section() {
    let (l, t, n) = (1.6, 0.25, 150e3);
    for sign in [1.0, -1.0] {
        let forces = [n, sign * 40e3, -sign * 56e3];
        near(strength(forces, Check::Rocking), 0.9 * n * l / 2.0);
        let block = n / (3e6 * t);
        near(
            strength(forces, Check::ToeCrushing),
            0.8 * n * (l - block) / 2.0,
        );
        near(strength(forces, Check::Axial), 0.8 * 3e6 * l * t);
    }
    // Inside the middle third even at that strength: the whole length slides.
    near(
        strength([n, 40e3, 10e3], Check::Sliding),
        0.6 * (0.2e6 * l * t + 0.5 * n),
    );
    // Outside: V = c t 3 (L/2 − V a/N) + μ N, with a = M/V.
    let a = 1.4;
    let v = strength([n, 40e3, 40e3 * a], Check::Sliding).unwrap() / 0.6;
    let compressed = 3.0 * (l / 2.0 - v * a / n);
    near(Some(v), 0.2e6 * t * compressed + 0.5 * n);
    assert!(compressed < l);
}

/// The same least shear as the pier with that shear span.
#[test]
fn a_cantilever_agrees_with_its_pier() {
    let (n, v, height) = (90e3, 21e3, 2.8);
    let pier = Pier {
        length: 1.6,
        thickness: 0.25,
        height,
        ends: Ends::Span(height),
    };
    let axial = Axial {
        top: n,
        weight: 0.0,
    };
    let whole = pier.strengths(&axial, &MASONRY, FACTORS, None).unwrap();
    let of = |mode: Mode| whole.modes.iter().find(|m| m.0 == mode).unwrap().1;
    for (check, mode, arm) in [
        (Check::Sliding, Mode::Sliding, 1.0),
        (Check::Diagonal, Mode::Diagonal, 1.0),
        (Check::ToeCrushing, Mode::ToeCrushing, height),
        (Check::Rocking, Mode::Rocking, height),
    ] {
        near(strength([n, v, v * height], check), of(mode) * arm);
    }
}

#[test]
fn tension_and_no_shear() {
    // Nothing resists a tension but the cohesion of what is not cracked, which is none.
    let pulled = [-20e3, 5e3, 1e3];
    near(strength(pulled, Check::Axial), 0.0);
    near(strength(pulled, Check::Rocking), 0.0);
    near(strength(pulled, Check::Sliding), 0.0);
    // A moment alone is compared, and a shear alone too.
    assert!(strength([50e3, 0.0, 9e3], Check::Sliding).is_none());
    near(strength([50e3, 0.0, 9e3], Check::Rocking), 0.9 * 50e3 * 0.8);
    near(
        strength([50e3, 9e3, 0.0], Check::Sliding),
        0.6 * (0.2e6 * 0.4 + 25e3),
    );
    let ties = Strengthening {
        section: None,
        ties: 0.0,
        horizontal: 0.0,
        dowels: 12e3,
        limit: None,
    };
    let forces = SectionForces {
        compression: -20e3,
        shear: 5e3,
        moment: 1e3,
    };
    let found = SECTION
        .compare(&forces, &MASONRY, FACTORS, Some(&ties))
        .unwrap();
    let sliding = found.iter().find(|c| c.check == Check::Sliding).unwrap();
    near(Some(sliding.strength), 0.6 * 12e3);
}
