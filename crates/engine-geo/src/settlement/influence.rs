//! Stress and displacement of many footings at many points, without repeating work.
//!
//! A footing acts on a point through the sides of its rectangle measured from the point, and
//! through the depth. On a regular grid many pairs share those sides, so each different
//! rectangle is worked out once per depth. Its four corners are shared as well: the kernels
//! are odd in each side and symmetric between them, so only the sizes of the sides count.
//!
//! Everything here is equal, bit for bit, to [`Footing::stress_at`] and
//! [`Footing::displacement_at`]: equal means the same bits in the sides, never nearly the same,
//! and the additions keep their order.
use super::load::{displacement_side, stress_kernel, stress_side, Displacement, Footing};
use engine_core::Real;

/// The different values among `keys`, in order, and which of them each key is.
fn numbered<K: Ord + Copy>(keys: impl Iterator<Item = K>) -> (Vec<K>, Vec<u32>) {
    let mut sorted: Vec<(K, u32)> = keys.zip(0..).collect();
    sorted.sort_unstable();
    let mut different = Vec::new();
    let mut numbers = vec![0; sorted.len()];
    for (key, place) in sorted {
        if different.last() != Some(&key) {
            different.push(key);
        }
        numbers[place as usize] = (different.len() - 1) as u32;
    }
    (different, numbers)
}

/// Whether the footings lie on lines along both axes, with at least two on each line on
/// average, so that far apart pairs repeat work.
pub(super) fn aligned(footings: &[Footing]) -> bool {
    let lines = |line: fn(&Footing) -> [Real; 2]| {
        let (different, _) = numbered(footings.iter().map(|f| line(f).map(Real::to_bits)));
        different.len()
    };
    let most = lines(|f| [f.x, f.width_x]).max(lines(|f| [f.y, f.width_y]));
    2 * most <= footings.len()
}

/// Corners of a rectangle and the sign of each one in the sum.
struct Rectangle {
    corners: [u32; 4],
    signs: [Real; 4],
}

/// Which rectangle each footing is as seen from each point.
pub(super) struct Influence {
    points: usize,
    /// Rectangle of each pair: all the points of the first footing, then of the second...
    pairs: Vec<u32>,
    rectangles: Vec<Rectangle>,
    /// The two sides of each corner, the lower number first.
    corners: Vec<(u32, u32)>,
    /// Sizes of the sides, m.
    sides: Vec<Real>,
}

impl Influence {
    pub(super) fn new(footings: &[Footing], points: &[[Real; 2]]) -> Self {
        let seen = footings.iter().flat_map(|footing| {
            points
                .iter()
                .map(|&[x, y]| footing.sides_from(x, y).map(Real::to_bits))
        });
        let (seen, pairs) = numbered(seen);
        let sizes = seen.iter().flatten();
        let (sides, places) = numbered(sizes.map(|&bits| Real::from_bits(bits).abs().to_bits()));
        let corners = places.chunks_exact(4).flat_map(|side| {
            [(1, 3), (0, 3), (1, 2), (0, 2)].map(|(i, j)| {
                let (i, j) = (side[i], side[j]);
                (i.min(j), i.max(j))
            })
        });
        let (corners, places) = numbered(corners);
        let rectangles = seen
            .iter()
            .zip(places.chunks_exact(4))
            .map(|(bits, corners)| {
                let [x1, x2, y1, y2] = bits.map(|bits| Real::from_bits(bits).signum());
                Rectangle {
                    corners: [corners[0], corners[1], corners[2], corners[3]],
                    signs: [x2 * y2, -x1 * y2, -x2 * y1, x1 * y1],
                }
            })
            .collect();
        Self {
            points: points.len(),
            pairs,
            rectangles,
            corners,
            sides: sides.into_iter().map(Real::from_bits).collect(),
        }
    }

    pub(super) fn points(&self) -> usize {
        self.points
    }

    /// `kernel` at every corner, from its two sides and what `side` gives for each of them.
    fn at_corners<T>(
        &self,
        side: impl Fn(Real) -> Real,
        kernel: impl Fn(Real, Real, Real, Real) -> T,
    ) -> Vec<T> {
        let parts: Vec<Real> = self.sides.iter().map(|&a| side(a)).collect();
        self.corners
            .iter()
            .map(|&(i, j)| {
                let (i, j) = (i as usize, j as usize);
                kernel(self.sides[i], self.sides[j], parts[i], parts[j])
            })
            .collect()
    }

    /// Signed sum over the corners of every rectangle.
    fn at_rectangles<T: Copy>(&self, corners: &[T], value: impl Fn(T) -> Real) -> Vec<Real> {
        self.rectangles
            .iter()
            .map(|rectangle| {
                let [a, b, c, d] = rectangle
                    .corners
                    .map(|corner| value(corners[corner as usize]));
                let [sa, sb, sc, sd] = rectangle.signs;
                sa * a + sb * b + sc * c + sd * d
            })
            .collect()
    }

    /// Stress increase of each rectangle at depth `z` over its pressure.
    pub(super) fn stress(&self, z: Real) -> Vec<Real> {
        let corners = self.at_corners(
            |a| stress_side(a, z),
            |x, y, side_x, side_y| stress_kernel(x, y, z, side_x, side_y),
        );
        self.at_rectangles(&corners, |value| value)
    }

    /// Displacement of each corner at depth `z`, for [`Self::displacement`].
    pub(super) fn displaced_corners(&self, z: Real) -> Vec<Displacement> {
        self.at_corners(
            |a| displacement_side(a, z),
            |x, y, side_x, side_y| Displacement::kernel(x, y, z, side_x, side_y),
        )
    }

    /// Displacement of each rectangle over [`Footing::displacement_scale`].
    pub(super) fn displacement(&self, corners: &[Displacement], poisson: Real) -> Vec<Real> {
        self.at_rectangles(corners, |corner| corner.with(poisson))
    }

    /// Rectangle of every point, footing by footing.
    pub(super) fn by_footing(&self) -> impl Iterator<Item = &[u32]> {
        self.pairs.chunks_exact(self.points)
    }

    /// Sum over the footings, in their order, of `term(footing, rectangle)` at each point.
    pub(super) fn sum(&self, term: impl Fn(usize, usize) -> Real) -> Vec<Real> {
        let mut totals = vec![0.0; self.points];
        for (footing, rectangles) in self.by_footing().enumerate() {
            for (total, &rectangle) in totals.iter_mut().zip(rectangles) {
                *total += term(footing, rectangle as usize);
            }
        }
        totals
    }
}
