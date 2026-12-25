//! Gauss points of the reference cells. Coordinates and weights in the natural system.
use engine_core::math;
use engine_core::Real;

/// Natural coordinates and weight.
pub(crate) type Sample = ([Real; 3], Real);

/// Gauss–Legendre abscissas and weights on `[-1, 1]`, exact to degree `2n − 1`.
pub(crate) fn line(n: usize) -> Vec<(Real, Real)> {
    match n {
        2 => {
            let a = 1.0 / math::sqrt(3.0);
            vec![(-a, 1.0), (a, 1.0)]
        }
        3 => {
            let a = math::sqrt(0.6);
            vec![(-a, 5.0 / 9.0), (0.0, 8.0 / 9.0), (a, 5.0 / 9.0)]
        }
        _ => {
            let r = 2.0 / 7.0 * math::sqrt(1.2);
            let (a, b) = (math::sqrt(3.0 / 7.0 - r), math::sqrt(3.0 / 7.0 + r));
            let s = math::sqrt(30.0) / 36.0;
            vec![(-b, 0.5 - s), (-a, 0.5 + s), (a, 0.5 + s), (b, 0.5 - s)]
        }
    }
}

/// `n × n` points of the square `[-1, 1]²`.
pub(crate) fn square(n: usize) -> Vec<Sample> {
    let l = line(n);
    l.iter()
        .flat_map(|&(y, wy)| l.iter().map(move |&(x, wx)| ([x, y, 0.0], wx * wy)))
        .collect()
}

/// Three interior points of the unit triangle, exact to degree 2.
pub(crate) fn triangle() -> Vec<Sample> {
    let (a, b, w) = (1.0 / 6.0, 2.0 / 3.0, 1.0 / 6.0);
    vec![([a, a, 0.0], w), ([b, a, 0.0], w), ([a, b, 0.0], w)]
}

/// Unit triangle as a collapsed square, exact to degree 6.
pub(crate) fn triangle_fine() -> Vec<Sample> {
    let l = line(4);
    l.iter()
        .flat_map(|&(p, wp)| {
            l.iter().map(move |&(q, wq)| {
                let (u, v) = (0.5 * (1.0 + p), 0.5 * (1.0 + q));
                ([u * (1.0 - v), v, 0.0], 0.25 * wp * wq * (1.0 - v))
            })
        })
        .collect()
}

/// `n × n × n` points of the cube `[-1, 1]³`.
pub(crate) fn cube(n: usize) -> Vec<Sample> {
    let l = line(n);
    l.iter()
        .flat_map(|&(z, wz)| {
            square(n)
                .into_iter()
                .map(move |([x, y, _], w)| ([x, y, z], w * wz))
        })
        .collect()
}

/// Four interior points of the unit tetrahedron, exact to degree 2.
pub(crate) fn tetrahedron() -> Vec<Sample> {
    let root = math::sqrt(5.0);
    let (a, b) = ((5.0 - root) / 20.0, (5.0 + 3.0 * root) / 20.0);
    [[a, a, a], [b, a, a], [a, b, a], [a, a, b]]
        .map(|x| (x, 1.0 / 24.0))
        .to_vec()
}

/// Unit tetrahedron as triangles that shrink towards the top, exact to degree 5.
pub(crate) fn tetrahedron_fine() -> Vec<Sample> {
    line(4)
        .into_iter()
        .flat_map(|(s, w)| {
            let z = 0.5 * (1.0 + s);
            let left = 1.0 - z;
            triangle_fine()
                .into_iter()
                .map(move |([x, y, _], v)| ([x * left, y * left, z], v * 0.5 * w * left * left))
        })
        .collect()
}
