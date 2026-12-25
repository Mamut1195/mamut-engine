//! Path of a tendon as pieces of parabola and straight lines, cut into chords.
use super::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};

/// How a piece goes from the end of the one before to its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Straight.
    Line,
    /// Parabola through an offset at half its length.
    Parabola {
        /// `[y, z]` there, m.
        middle: [Real; 2],
    },
    /// Two parabolas without slope at both ends that join smoothly, such as from the low
    /// point of a span to the high one over a support.
    Smooth {
        /// Where they join, over the length of the piece, from 0 to 1. With 0 or 1 it is one
        /// parabola with slope at the start or at the end.
        joint: Real,
    },
}

/// Part of a path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// Distance along the axis where it ends, m.
    pub to: Real,
    /// Offset `[y, z]` from the axis at its end, m.
    pub offset: [Real; 2],
    /// Shape until there.
    pub shape: Shape,
}

/// Path of a tendon along a straight axis, from the distance 0.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    /// Offset `[y, z]` from the axis where it starts, m.
    pub start: [Real; 2],
    /// One after another.
    pub pieces: Vec<Piece>,
}

/// Straight part between two points of the path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chord {
    /// `[x, y, z]` of both ends, m: distance along the axis and offsets.
    pub ends: [[Real; 3]; 2],
    /// Its length, m.
    pub length: Real,
    /// Angle that the tendon turns until each end from the start of the path, rad.
    pub turned: [Real; 2],
    /// Distance along the tendon to each end, m.
    pub along: [Real; 2],
}

impl Piece {
    /// Offset and slope at a share of the piece that starts at `from`.
    fn at(&self, from: [Real; 2], length: Real, share: Real) -> [[Real; 2]; 2] {
        let one = |i: usize| -> [Real; 2] {
            let (a, b) = (from[i], self.offset[i]);
            let [value, rate] = match self.shape {
                Shape::Line => [a + (b - a) * share, b - a],
                Shape::Parabola { middle } => {
                    let sag = middle[i] - (a + b) / 2.0;
                    [
                        a + (b - a) * share + 4.0 * sag * share * (1.0 - share),
                        b - a + 4.0 * sag * (1.0 - 2.0 * share),
                    ]
                }
                Shape::Smooth { joint } => {
                    let left = 1.0 - share;
                    let [grown, rate] = if share < joint || joint == 1.0 {
                        [share * share / joint, 2.0 * share / joint]
                    } else {
                        [
                            1.0 - left * left / (1.0 - joint),
                            2.0 * left / (1.0 - joint),
                        ]
                    };
                    [a + (b - a) * grown, (b - a) * rate]
                }
            };
            [value, rate / length]
        };
        let [y, z] = [one(0), one(1)];
        [[y[0], z[0]], [y[1], z[1]]]
    }
}

/// Angle between the tangents with these slopes `[y', z']`.
fn angle(a: [Real; 2], b: [Real; 2]) -> Real {
    let (u, v) = ([1.0, a[0], a[1]], [1.0, b[0], b[1]]);
    let cross = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let dot = u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    math::atan2(norm(cross), dot)
}

pub(super) fn norm(v: [Real; 3]) -> Real {
    math::hypot(math::hypot(v[0], v[1]), v[2])
}

impl Path {
    /// Length of the axis that it covers, m.
    pub fn length(&self) -> Real {
        self.pieces.last().map_or(0.0, |p| p.to)
    }

    /// Cuts each piece into `parts` chords, and also at the distances of `cuts` that are
    /// inside. A kink between pieces counts as an angle at the start of the next chord.
    ///
    /// # Errors
    /// ENG-E-0008 for nonfinite values; ENG-E-0010 without pieces, or with distances that do
    /// not increase, a joint out of `[0, 1]`, or no parts.
    pub fn chords(&self, parts: usize, cuts: &[Real]) -> EResult<Vec<Chord>> {
        finite(&self.start)?;
        finite(cuts)?;
        if self.pieces.is_empty() || parts == 0 {
            return Err(invalid("a path needs at least one piece and one part."));
        }
        let near = 1e-9 * self.length();
        let mut chords: Vec<Chord> = Vec::new();
        let (mut from, mut offset) = (0.0, self.start);
        let (mut turned, mut along) = (0.0, 0.0);
        let mut slope: Option<[Real; 2]> = None;
        for piece in &self.pieces {
            finite(&[piece.to, piece.offset[0], piece.offset[1]])?;
            match piece.shape {
                Shape::Line => {}
                Shape::Parabola { middle } => finite(&middle)?,
                Shape::Smooth { joint } => {
                    if !(0.0..=1.0).contains(&joint) {
                        return Err(invalid("joint goes from 0 to 1."));
                    }
                }
            }
            let length = piece.to - from;
            if length <= near {
                return Err(invalid(
                    "the distances where its pieces end must increase from 0.",
                ));
            }
            let mut places: Vec<_> = (1..=parts)
                .map(|i| i as Real / parts as Real)
                .chain(cuts.iter().map(|c| (c - from) / length))
                .filter(|s| *s * length > near && (1.0 - s) * length > near)
                .collect();
            places.push(1.0);
            places.sort_by(Real::total_cmp);
            places.dedup_by(|a, b| (*a - *b) * length <= near);
            let [mut before, start] = piece.at(offset, length, 0.0);
            let mut here = start;
            if let Some(slope) = slope {
                turned += angle(slope, start);
            }
            let mut x = from;
            for share in places {
                let [next, there] = piece.at(offset, length, share);
                let to = if share == 1.0 {
                    piece.to
                } else {
                    from + share * length
                };
                let ends = [[x, before[0], before[1]], [to, next[0], next[1]]];
                let size = norm([0, 1, 2].map(|i| ends[1][i] - ends[0][i]));
                let turn = angle(here, there);
                chords.push(Chord {
                    ends,
                    length: size,
                    turned: [turned, turned + turn],
                    along: [along, along + size],
                });
                turned += turn;
                along += size;
                (x, before, here) = (to, next, there);
            }
            slope = Some(here);
            (from, offset) = (piece.to, piece.offset);
        }
        Ok(chords)
    }
}
