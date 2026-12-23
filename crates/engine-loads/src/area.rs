//! Share of an area load that each edge of a flat panel carries.
//!
//! One way, each strip along the span is a simple beam between the two edges that it
//! meets, so half of its load goes to each one. This keeps the force and the moment of the
//! load on any convex panel. Two ways, each point of a rectangle loads its nearest edge,
//! which gives triangles on the short edges and trapezoids on the long ones; by symmetry
//! it keeps them as well. In another shape it would not, so it is rejected.
//! Derivation in `provenance/ENG-LOAD-005.md`.
//!
//! ```
//! use engine_loads::area::shares;
//! let floor = [[0.0, 0.0, 3.0], [6.0, 0.0, 3.0], [6.0, 4.0, 3.0], [0.0, 4.0, 3.0]];
//! // Spanning along Y, the edges along X carry two meters of floor each.
//! let found = shares(&floor, Some([0.0, 1.0, 0.0]))?;
//! assert_eq!(found.len(), 2);
//! assert_eq!((found[0].edge, found[0].range, found[0].width), (0, [0.0, 6.0], [2.0, 2.0]));
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::{error, finite};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

/// Points closer than this are the same, and a panel may be out of its plane by as much, m.
pub const TOLERANCE: Real = 1e-3;

/// Load on a part of an edge: a width of panel, to multiply by the force per area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Share {
    /// Edge from this corner to the next one.
    pub edge: usize,
    /// Start and end from the first corner of the edge, m.
    pub range: [Real; 2],
    /// Width at both, m; linear between them.
    pub width: [Real; 2],
}

fn invalid(message: &str) -> EngineError {
    error("ENG-E-0010", message)
}
fn sub(a: [Real; 3], b: [Real; 3]) -> [Real; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: [Real; 3], b: [Real; 3]) -> Real {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [Real; 3], b: [Real; 3]) -> [Real; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: [Real; 3]) -> Real {
    math::hypot(math::hypot(a[0], a[1]), a[2])
}

/// Loads on the edges of the convex panel with these corners, in order around it.
///
/// `span` is the global direction that the panel spans; none is two ways. The result is
/// ordered by edge and then by position. ENG-E-0008 for nonfinite input; ENG-E-0010 for a
/// panel that is not flat, convex, or in order, for a span across its plane, and for two
/// ways on a panel that is not a rectangle.
pub fn shares(corners: &[[Real; 3]], span: Option<[Real; 3]>) -> EResult<Vec<Share>> {
    finite(corners.as_flattened())?;
    if corners.len() < 3 {
        return Err(invalid("Area load: a panel has three corners or more."));
    }
    let count = corners.len();
    let next = |i: usize| (i + 1) % count;
    let edges: Vec<_> = (0..count)
        .map(|i| sub(corners[next(i)], corners[i]))
        .collect();
    let lengths: Vec<_> = edges.iter().map(|e| norm(*e)).collect();
    if lengths.iter().any(|l| *l <= TOLERANCE) {
        return Err(invalid(
            "Area load: two corners in a row are the same point.",
        ));
    }
    let mut normal = [0.0; 3];
    for i in 1..count - 1 {
        let part = cross(sub(corners[i], corners[0]), sub(corners[i + 1], corners[0]));
        normal = std::array::from_fn(|axis| normal[axis] + part[axis]);
    }
    let size = norm(normal);
    let longest = lengths.iter().copied().fold(0.0, Real::max);
    if size <= TOLERANCE * longest {
        return Err(invalid("Area load: the corners enclose no area."));
    }
    let normal = normal.map(|v| v / size);
    if corners
        .iter()
        .any(|c| dot(sub(*c, corners[0]), normal).abs() > TOLERANCE)
    {
        return Err(invalid("Area load: the panel is not flat."));
    }
    // Every corner on the inner side of every edge.
    for (i, (edge, length)) in edges.iter().zip(&lengths).enumerate() {
        let inward = cross(normal, *edge).map(|v| v / length);
        if corners
            .iter()
            .any(|c| dot(sub(*c, corners[i]), inward) < -TOLERANCE)
        {
            return Err(invalid(
                "Area load: list the corners of a convex panel in order around it.",
            ));
        }
    }
    let Some(span) = span else {
        return two_ways(&edges, &lengths);
    };
    finite(&span)?;
    let out = dot(span, normal);
    let along: [Real; 3] = std::array::from_fn(|i| span[i] - out * normal[i]);
    let length = norm(along);
    if length <= 1e-6 * norm(span) || length == 0.0 {
        return Err(invalid("Area load: the span is normal to the panel."));
    }
    let along = along.map(|v| v / length);
    let across = cross(normal, along);
    // Coordinates along the span and across it.
    let points: Vec<_> = corners
        .iter()
        .map(|c| {
            let c = sub(*c, corners[0]);
            [dot(c, along), dot(c, across)]
        })
        .collect();
    let mut cuts: Vec<_> = points.iter().map(|p| p[1]).collect();
    cuts.sort_by(Real::total_cmp);
    cuts.dedup_by(|b, a| *b - *a <= 1e-9 * longest);
    // Position along the span of an edge, extended, at a cut.
    let at = |edge: usize, t: Real| {
        let ([a, b], [c, d]) = (points[edge], points[next(edge)]);
        a + (c - a) * (t - b) / (d - b)
    };
    let mut found = Vec::new();
    for cut in cuts.windows(2) {
        let middle = (cut[0] + cut[1]) / 2.0;
        let crosses = |up: bool| {
            (0..count).find(|&i| {
                let [from, to] = if up { [i, next(i)] } else { [next(i), i] };
                points[from][1] < middle && points[to][1] > middle
            })
        };
        // A convex panel crosses each strip once on the way up and once on the way down.
        let (Some(up), Some(down)) = (crosses(true), crosses(false)) else {
            return Err(invalid("Area load: the panel is too narrow."));
        };
        let chord = [cut[0], cut[1]].map(|t| (at(up, t) - at(down, t)).abs());
        for edge in [up, down] {
            let (start, end) = (points[edge][1], points[next(edge)][1]);
            let place = |t: Real| {
                let x = ((t - start) / (end - start)).clamp(0.0, 1.0);
                x * lengths[edge]
            };
            let slope = (end - start).abs() / lengths[edge];
            let mut range = [place(cut[0]), place(cut[1])];
            let mut width = chord.map(|c| c / 2.0 * slope);
            if range[0] > range[1] {
                range.swap(0, 1);
                width.swap(0, 1);
            }
            found.push(Share { edge, range, width });
        }
    }
    sorted(found)
}

fn sorted(mut found: Vec<Share>) -> EResult<Vec<Share>> {
    found.sort_by(|a, b| {
        (a.edge, a.range[0])
            .partial_cmp(&(b.edge, b.range[0]))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for share in &found {
        finite(&share.range)?;
        finite(&share.width)?;
    }
    Ok(found)
}

fn two_ways(edges: &[[Real; 3]], lengths: &[Real]) -> EResult<Vec<Share>> {
    // Out of square by at most the tolerance at the far end of each edge.
    let square = edges.len() == 4
        && (0..4).all(|i| {
            let (j, length) = ((i + 1) % 4, lengths[i].min(lengths[(i + 1) % 4]));
            dot(edges[i], edges[j]).abs() / lengths[i] / lengths[j] * length <= TOLERANCE
        });
    if !square {
        return Err(invalid(
            "Area load: two ways needs a rectangle; give the span of this panel.",
        ));
    }
    let depth = lengths[0].min(lengths[1]) / 2.0;
    let mut found = Vec::new();
    for (edge, &length) in lengths.iter().enumerate() {
        let depth = depth.min(length / 2.0);
        found.push(Share {
            edge,
            range: [0.0, depth],
            width: [0.0, depth],
        });
        if length - 2.0 * depth > 1e-9 * length {
            found.push(Share {
                edge,
                range: [depth, length - depth],
                width: [depth, depth],
            });
        }
        found.push(Share {
            edge,
            range: [length - depth, length],
            width: [depth, 0.0],
        });
    }
    sorted(found)
}
