//! Bars of slabs against the normal moment in every direction; see `provenance/ENG-SEC-010.md`.
use engine_core::math;
use engine_design::slab::{FaceMoments, Mesh, Moments};

const PI: f64 = std::f64::consts::PI;

#[track_caller]
fn close(actual: f64, expected: f64) {
    let error = (actual - expected).abs();
    assert!(
        error <= 1e-9 * expected.abs().max(1.0),
        "{actual} is not {expected}"
    );
}

fn moments(x: f64, y: f64, xy: f64) -> Moments {
    Moments { x, y, xy }
}

/// Moment of the slab and of the bars across the direction at `angle`.
fn normal(m: Moments, bars: [f64; 2], angles: [f64; 2], angle: f64) -> [f64; 2] {
    let (s, c) = math::sin_cos(angle);
    let given = [0, 1].map(|i| {
        let along = math::cos(angles[i] - angle);
        bars[i] * along * along
    });
    [
        m.x * c * c + m.y * s * s + 2.0 * m.xy * s * c,
        given[0] + given[1],
    ]
}

/// Least margin of the bars over all the directions.
fn margin(m: Moments, bars: [f64; 2], angles: [f64; 2]) -> f64 {
    let step = |i: u32| {
        let [asked, given] = normal(m, bars, angles, PI * f64::from(i) / 720.0);
        given - asked
    };
    (0..720).map(step).fold(f64::INFINITY, f64::min)
}

#[test]
fn torsion_adds_to_both_directions() {
    let needed = |x, y, xy| Mesh::ORTHOGONAL.required(moments(x, y, xy)).unwrap();
    let both = needed(10.0, 5.0, -3.0);
    assert_eq!((both.positive, both.negative), ([13.0, 8.0], [0.0, 0.0]));
    // Torsion alone needs all the bars.
    let twist = needed(0.0, 0.0, 4.0);
    assert_eq!((twist.positive, twist.negative), ([4.0; 2], [4.0; 2]));
    // A moment of the other sign helps the torsion.
    let mixed = needed(10.0, -8.0, 3.0);
    assert_eq!(
        (mixed.positive, mixed.negative),
        ([11.125, 0.0], [0.0, 8.9])
    );
}

/// The bars cover every direction, and no pair with less sum does.
#[test]
fn bars_at_any_angle_take_the_least_steel() {
    for angles in [[0.0, PI / 2.0], [0.3, 1.4], [0.0, PI / 3.0], [-0.5, 2.0]] {
        let mesh = Mesh::new(angles).unwrap();
        for (x, y, xy) in [
            (10.0, 5.0, 3.0),
            (10.0, -8.0, 3.0),
            (-6.0, 7.0, -5.0),
            (2.0, 9.0, 0.0),
        ] {
            let m = moments(x, y, xy);
            let needed = mesh.required(m).unwrap();
            let other = moments(-x, -y, -xy);
            for (m, bars) in [(m, needed.positive), (other, needed.negative)] {
                let sum = bars[0] + bars[1];
                assert!(margin(m, bars, angles) > -1e-9, "{angles:?} {m:?} {bars:?}");
                for i in 0..=100 {
                    let first = 0.998 * sum * f64::from(i) / 100.0;
                    let fewer = [first, 0.998 * sum - first];
                    assert!(
                        sum == 0.0 || margin(m, fewer, angles) < 0.0,
                        "{fewer:?} is enough"
                    );
                }
            }
            // What it asks for resists exactly.
            let share = mesh.utilization(m, needed).unwrap();
            close(share.unwrap(), 1.0);
        }
    }
}

#[test]
fn some_bars_resist_up_to_the_first_direction_that_yields() {
    let face = |positive| FaceMoments {
        positive,
        negative: [1e3; 2],
    };
    let angles = [0.2, 1.5];
    let mesh = Mesh::new(angles).unwrap();
    let m = moments(10.0, 4.0, -6.0);
    let share = mesh.utilization(m, face([20.0, 9.0])).unwrap().unwrap();
    let scaled = |by: f64| moments(m.x * by, m.y * by, m.xy * by);
    assert!(margin(scaled(0.9999 / share), [20.0, 9.0], angles) > 0.0);
    assert!(margin(scaled(1.001 / share), [20.0, 9.0], angles) < 0.0);
    // Without torsion, the worst direction.
    let usage = |m, bars| Mesh::ORTHOGONAL.utilization(m, bars).unwrap();
    close(
        usage(moments(10.0, 4.0, 0.0), face([20.0, 5.0])).unwrap(),
        0.8,
    );
}

#[test]
fn a_face_without_bars_only_resists_what_does_not_stretch_it() {
    let usage = |x, y, xy, positive, negative| {
        let bars = FaceMoments { positive, negative };
        Mesh::ORTHOGONAL
            .utilization(moments(x, y, xy), bars)
            .unwrap()
    };
    let none = [0.0; 2];
    assert_eq!(usage(10.0, 5.0, 3.0, [26.0, 16.0], none), Some(0.5));
    assert_eq!(usage(0.0, 0.0, 0.0, none, none), Some(0.0));
    assert_eq!(usage(10.0, 5.0, 8.0, [50.0, 50.0], none), None);
    // One direction alone: 10 + 3²/8 over 22.25.
    assert_eq!(usage(10.0, -8.0, 3.0, [22.25, 0.0], [0.0, 89.0]), Some(0.5));
    assert_eq!(usage(10.0, 0.0, 3.0, [50.0, 0.0], [50.0; 2]), None);
}

#[test]
fn wrong_values_are_rejected() {
    assert!(Mesh::new([0.1, 0.1 + PI]).is_err());
    assert!(Mesh::new([0.0, f64::NAN]).is_err());
    let one = moments(1.0, 1.0, 0.0);
    assert!(Mesh::ORTHOGONAL
        .required(moments(f64::NAN, 0.0, 0.0))
        .is_err());
    let bars = FaceMoments {
        positive: [-1.0, 1.0],
        negative: [0.0; 2],
    };
    assert!(Mesh::ORTHOGONAL.utilization(one, bars).is_err());
}
