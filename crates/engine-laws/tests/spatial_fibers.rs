//! Division of areas into cells, and the spatial section against its exact integrals.
use engine_contracts::{conformance::check_section_law, SectionLaw, UniaxialLaw};
use engine_core::math;
use engine_laws::section::{polygon, ring, Cell, SpatialFiber, SpatialFiberSection};
use engine_laws::uniaxial::SteelBilinearKinematic;
use std::f64::consts::PI;
use std::sync::Arc;

fn sums(cells: &[Cell]) -> [f64; 5] {
    let mut out = [0.0; 5];
    for Cell {
        area,
        center: [y, z],
    } in cells
    {
        for (sum, value) in out.iter_mut().zip([1.0, *y, *z, y * y, z * z]) {
            *sum += area * value;
        }
    }
    out
}

#[test]
fn cells_keep_area_and_moments_of_concave_and_hollow_sections() {
    // A trapezoid with a notch, clockwise, and a triangular hole the other way round.
    let outline = [
        [0.0, 0.0],
        [0.1, 0.5],
        [0.3, 0.5],
        [0.35, 0.2],
        [0.4, 0.5],
        [0.6, 0.5],
        [0.8, 0.0],
    ];
    let hole = vec![[0.2, 0.05], [0.5, 0.05], [0.4, 0.15]];
    // By hand: the trapezoid (0.325), less the notch (0.1·0.3/2), less the hole (0.3·0.1/2).
    let area = (0.8 + 0.5) / 2.0 * 0.5 - 0.015 - 0.015;
    let whole = polygon(&outline, std::slice::from_ref(&hole), [1, 1]).unwrap();
    for counts in [[1, 1], [7, 5], [40, 30]] {
        let cells = polygon(&outline, std::slice::from_ref(&hole), counts).unwrap();
        let [a, y, z, ..] = sums(&cells);
        assert!((a - area).abs() < 1e-14, "{counts:?} {a}");
        assert!((y - whole[0].area * whole[0].center[0]).abs() < 1e-14);
        // z: trapezoid h²(a + 2b)/6, less both triangles by their centroids.
        let expected = 0.25 * (0.8 + 1.0) / 6.0 - 0.015 * 0.4 - 0.015 * (0.25 / 3.0);
        assert!((z - expected).abs() < 1e-14, "{counts:?} {z} {expected}");
        assert!(cells.iter().all(|c| c.area > 0.0));
    }
    let cells = ring([0.3, -0.2], [0.1, 0.25], 20, 64).unwrap();
    let [a, y, z, yy, zz] = sums(&cells);
    let area = PI * (0.0625 - 0.01);
    assert!((a / area - 1.0).abs() < 1e-14);
    assert!((y - 0.3 * area).abs() < 1e-14 && (z + 0.2 * area).abs() < 1e-14);
    let own = PI / 4.0 * (math::powi(0.25, 4) - math::powi(0.1, 4));
    assert!(((yy - 0.09 * area) / own - 1.0).abs() < 3e-3, "{yy}");
    assert!(((zz - 0.04 * area) / own - 1.0).abs() < 3e-3, "{zz}");
    for hole in [
        vec![[0.9, 0.1], [1.0, 0.1], [0.9, 0.2]],
        vec![[0.0, 0.3], [0.2, 0.3], [0.0, 0.5]],
    ] {
        assert!(polygon(&outline, &[hole], [9, 9]).is_err());
    }
}

#[test]
fn plastic_ring_and_its_derivatives() {
    // A thin tube yields along both axes at once: M = 4 fy r² t, along any direction.
    let (fy, inner, outer) = (300e6, 0.095, 0.1);
    let steel: Arc<dyn UniaxialLaw> =
        Arc::new(SteelBilinearKinematic::new(200e9, fy, 0.0).unwrap());
    let fibers = ring([0.0; 2], [inner, outer], 2, 360).unwrap();
    let fiber = |c: &Cell| SpatialFiber {
        area: c.area,
        y: c.center[0],
        z: c.center[1],
        law: 0,
    };
    let section =
        SpatialFiberSection::new(vec![steel], fibers.iter().map(fiber).collect(), 1e6).unwrap();
    let start = section.initial_state();
    let r = section.respond(&[0.0, 0.6, 0.8, 0.01], &start).unwrap();
    let plastic = 4.0 / 3.0 * fy * (math::powi(outer, 3) - math::powi(inner, 3));
    let [n, my, mz, t] = r.resultants[..] else {
        panic!()
    };
    assert!(n.abs() < 1e-3 * plastic, "{n}");
    assert!((my / (0.6 * plastic) - 1.0).abs() < 2e-3, "{my} {plastic}");
    assert!((mz / (0.8 * plastic) - 1.0).abs() < 2e-3, "{mz} {plastic}");
    assert_eq!(t, 1e4);
    let samples = [
        vec![0.001, 0.013, -0.031, 0.02],
        vec![-0.0004, -0.02, 0.011, -0.1],
    ];
    let issues = check_section_law(&section, &samples, 1e-8);
    assert!(
        issues.is_empty(),
        "{:?}",
        issues.iter().map(|i| &i.hint).collect::<Vec<_>>()
    );
}
