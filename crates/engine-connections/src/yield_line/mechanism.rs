//! Work of any mechanism of flat pieces.
use crate::model::Point;
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};
use std::collections::BTreeMap;

/// Corner of a piece, with its movement out of the plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    /// Position, m.
    pub at: Point,
    /// Movement, m, or m per unit of the movement that the load follows.
    pub lift: Real,
}

/// Flat pieces that share sides; every shared side is a hinge.
#[derive(Clone, Debug, PartialEq)]
pub struct Mechanism {
    /// Corners.
    pub nodes: Vec<Node>,
    /// Corners of each piece, in order around it.
    pub pieces: Vec<Vec<usize>>,
    /// Sides fixed to something that does not turn, as pairs of corners. Any other side with
    /// only one piece is free.
    pub fixed: Vec<[usize; 2]>,
}

impl Mechanism {
    /// Work of the hinges per unit of plastic moment, the same in every direction.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for corners that do not exist,
    /// pieces without area or that are not flat, a side of more than two pieces, a fixed side
    /// that is not on the border, or a corner in the middle of the side of another piece.
    pub fn work(&self) -> EResult<Real> {
        for node in &self.nodes {
            finite(node.at[0], "corner x (m)")?;
            finite(node.at[1], "corner y (m)")?;
            finite(node.lift, "movement of a corner")?;
        }
        let mut sides: BTreeMap<[usize; 2], Vec<Point>> = BTreeMap::new();
        for (index, piece) in self.pieces.iter().enumerate() {
            let slope = self.slope(index, piece)?;
            for (i, a) in piece.iter().enumerate() {
                let b = piece[(i + 1) % piece.len()];
                sides.entry(ordered(*a, b)).or_default().push(slope);
            }
        }
        for [a, b] in &self.fixed {
            match sides.get_mut(&ordered(*a, *b)) {
                Some(slopes) if slopes.len() == 1 => slopes.push([0.0, 0.0]),
                _ => {
                    return Err(invalid(format!(
                        "Fixed side {a}–{b} must be the side of one piece."
                    )))
                }
            }
        }
        let mut work = 0.0;
        for ([a, b], slopes) in &sides {
            let (p, q) = (self.nodes[*a].at, self.nodes[*b].at);
            match slopes.as_slice() {
                [one, two] => {
                    let jump = [one[0] - two[0], one[1] - two[1]];
                    work += (jump[0] * (q[1] - p[1]) - jump[1] * (q[0] - p[0])).abs();
                }
                [_] => self.check_free(*a, *b)?,
                _ => {
                    return Err(invalid(format!(
                        "Side {a}–{b} belongs to more than two pieces."
                    )))
                }
            }
        }
        Ok(work)
    }

    /// Slope of a flat piece.
    fn slope(&self, index: usize, piece: &[usize]) -> EResult<Point> {
        if piece.len() < 3 || piece.iter().any(|i| *i >= self.nodes.len()) {
            return Err(invalid(format!(
                "Piece {index} needs at least three corners, and all must exist."
            )));
        }
        let first = self.nodes[piece[0]];
        let from = |i: usize| {
            let node = self.nodes[i];
            [
                node.at[0] - first.at[0],
                node.at[1] - first.at[1],
                node.lift - first.lift,
            ]
        };
        let twice = |a: [Real; 3], b: [Real; 3]| a[0] * b[1] - a[1] * b[0];
        let widest = piece[1..].windows(2).map(|w| (from(w[0]), from(w[1])));
        let widest = widest.max_by(|a, b| twice(a.0, a.1).abs().total_cmp(&twice(b.0, b.1).abs()));
        let (a, b) = widest.unwrap_or_default();
        let area = twice(a, b);
        let reach = piece.iter().fold(0.0, |m: Real, i| {
            let [x, y, _] = from(*i);
            m.max(math::hypot(x, y))
        });
        if area.abs() <= 1e-14 * reach * reach || reach == 0.0 {
            return Err(invalid(format!("Piece {index} has no area.")));
        }
        let slope = [
            (a[2] * b[1] - b[2] * a[1]) / area,
            (a[0] * b[2] - b[0] * a[2]) / area,
        ];
        let lifts = piece.iter().map(|i| self.nodes[*i].lift.abs());
        let most = lifts.fold(0.0, Real::max);
        let bent = piece.iter().any(|i| {
            let [x, y, w] = from(*i);
            (slope[0] * x + slope[1] * y - w).abs() > 1e-9 * most
        });
        if bent {
            return Err(invalid(format!(
                "The corners of piece {index} do not stay in a plane; divide it."
            )));
        }
        Ok(slope)
    }

    /// A free side cannot hide a hinge with a piece that has a corner in its middle.
    fn check_free(&self, a: usize, b: usize) -> EResult<()> {
        let (p, q) = (self.nodes[a].at, self.nodes[b].at);
        let [dx, dy] = [q[0] - p[0], q[1] - p[1]];
        let square = dx * dx + dy * dy;
        let used = self.pieces.iter().flatten();
        for i in used.filter(|i| **i != a && **i != b) {
            let [x, y] = [0, 1].map(|k| self.nodes[*i].at[k] - p[k]);
            let along = (x * dx + y * dy) / square;
            let off = (x * dy - y * dx).abs() / square;
            if off < 1e-9 && along > 1e-9 && along < 1.0 - 1e-9 {
                return Err(invalid(format!(
                    "Corner {i} is in the middle of side {a}–{b}; add it to that piece."
                )));
            }
        }
        Ok(())
    }
}

fn ordered(a: usize, b: usize) -> [usize; 2] {
    [a.min(b), a.max(b)]
}
