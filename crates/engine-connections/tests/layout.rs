//! Distances of layouts by hand, and against a search among all the pairs; see
//! `provenance/ENG-CNX-005.md`.
use engine_connections::layout::{
    edge_distance, row_gaps, spacing, weld_edge_distance, weld_length, weld_spacing,
};
use engine_core::math;

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} is not {b}");
}

#[test]
fn bolts_of_uneven_rows() {
    // Two rows, the second one without its middle bolt, and one alone.
    let bolts = [
        [0.0, 0.0],
        [0.07, 0.0],
        [0.15, 0.0],
        [0.15, 0.1],
        [0.0, 0.1],
        [0.04, 0.16],
    ];
    let least = spacing(&bolts).unwrap().unwrap();
    close(least.value, 0.07);
    assert_eq!(least.between, [0, 1]);
    let [least, most] = row_gaps(&bolts, 0.0).unwrap().unwrap();
    close(least.value, 0.07);
    close(most.value, 0.15);
    assert_eq!(most.between, [3, 4]);
    // The columns are the rows at a right angle.
    let [least, most] = row_gaps(&bolts, std::f64::consts::FRAC_PI_2)
        .unwrap()
        .unwrap();
    close(least.value, 0.1);
    close(most.value, 0.1);
    assert!(row_gaps(&bolts, 0.3).unwrap().is_none());
    assert!(spacing(&bolts[..1]).unwrap().is_none());

    // The same ones turned.
    let turned = bolts.map(|[x, y]| {
        let (s, c) = math::sin_cos(0.4);
        [x * c - y * s + 3.0, x * s + y * c - 2.0]
    });
    let [least, most] = row_gaps(&turned, 0.4).unwrap().unwrap();
    close(least.value, 0.07);
    close(most.value, 0.15);
}

#[test]
fn the_nearest_pair_is_that_of_every_pair() {
    let mut seed = 7u64;
    let mut next = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for _ in 0..50 {
        let bolts: Vec<[f64; 2]> = (0..40).map(|_| [next(), next()]).collect();
        let mut least = f64::INFINITY;
        for (i, a) in bolts.iter().enumerate() {
            for b in &bolts[i + 1..] {
                least = least.min(math::hypot(a[0] - b[0], a[1] - b[1]));
            }
        }
        let found = spacing(&bolts).unwrap().unwrap();
        close(found.value, least);
        let [a, b] = found.between.map(|i| bolts[i]);
        close(math::hypot(a[0] - b[0], a[1] - b[1]), least);
    }
}

#[test]
fn edges_and_welds() {
    let bolts = [[0.0, 0.0], [0.07, 0.0]];
    // Slanted edge from (0.1, −0.03) to (0.14, 0): its direction is (0.8, 0.6).
    let (distance, bolt) = edge_distance(&bolts, [[0.1, -0.03], [0.14, 0.0]])
        .unwrap()
        .unwrap();
    // The foot of (0.07, 0) is before the first end: 0.03·√2.
    close(distance, 0.03 * math::sqrt(2.0));
    assert_eq!(bolt, 1);
    let (distance, _) = edge_distance(&bolts, [[-1.0, -0.04], [1.0, -0.04]])
        .unwrap()
        .unwrap();
    close(distance, 0.04);

    let corner = vec![[0.0, 0.0], [0.2, 0.0], [0.2, 0.1]];
    let line = vec![[0.0, 0.06], [0.15, 0.06]];
    close(weld_length(&corner), 0.3);
    let welds = [corner, line];
    let least = weld_spacing(&welds).unwrap().unwrap();
    close(least.value, 0.05);
    assert_eq!(least.between, [0, 1]);
    let across = vec![[0.1, -0.1], [0.1, 0.1]];
    close(
        weld_spacing(&[welds[0].clone(), across])
            .unwrap()
            .unwrap()
            .value,
        0.0,
    );
    let (distance, weld) = weld_edge_distance(&welds, [[0.0, 0.08], [0.1, 0.08]])
        .unwrap()
        .unwrap();
    close(distance, 0.02);
    assert_eq!(weld, 1);
    assert!(weld_spacing(&welds[..1]).unwrap().is_none());
    assert_eq!(spacing(&[[f64::NAN, 0.0]]).unwrap_err().code, "ENG-E-0008");
    assert_eq!(
        spacing(&vec![[0.0, 0.0]; 5001]).unwrap_err().code,
        "ENG-E-0010"
    );
}
