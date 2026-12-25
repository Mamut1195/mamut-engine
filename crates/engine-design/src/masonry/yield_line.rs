//! Uniform pressure that a rectangular panel resists out of its plane, held on one to four
//! sides, by yield lines.
//!
//! The panel breaks into pieces that turn about the sides that hold them. For each shape of
//! the lines, the work of the pressure equals that of the moments along them, and the method
//! takes the shape that needs least pressure. All the usual patterns come from the same
//! rule: the deflection at a point is the least that the held sides allow there.
//!
//! Use it for panels that keep their moment while they turn: with bars, or held by the weight
//! above. Plain masonry loses the strength of its bond when it cracks, so there the method
//! is unsafe unless the moments are those left after cracking, or the code calibrated it.
//! The result is an upper bound: a panel only resting on its sides, free to lift at the
//! corners, breaks there with somewhat less.
//!
//! ```
//! use engine_design::masonry::yield_line::*;
//! // Square panel resting on four sides, the same strength in both directions: 24 m / L².
//! let panel = Panel {
//!     length: 3.0, height: 3.0, horizontal: 2e3, vertical: 2e3,
//!     sides: Sides { left: Some(0.0), right: Some(0.0), bottom: Some(0.0), top: Some(0.0) },
//! };
//! assert!((panel.strength()?.pressure - 24.0 * 2e3 / 9.0).abs() < 1e-3);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use super::magnitude;
use crate::{invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Sides that hold the panel. Each held side has the moment that it resists itself per unit
/// length, N·m/m, zero when the panel only rests on it; `None` is a free side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sides {
    /// Vertical side at the start of the length.
    pub left: Option<Real>,
    /// Vertical side at its end.
    pub right: Option<Real>,
    /// Lower side.
    pub bottom: Option<Real>,
    /// Upper side.
    pub top: Option<Real>,
}

/// Rectangular panel without openings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    /// Horizontal length, m.
    pub length: Real,
    /// Height, m.
    pub height: Real,
    /// Moment inside the panel that resists horizontal spanning, with vertical cracks, N·m/m.
    pub horizontal: Real,
    /// Moment that resists vertical spanning, with horizontal cracks, N·m/m.
    pub vertical: Real,
    /// Its sides.
    pub sides: Sides,
}

/// Side of a panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Vertical side at the start of the length.
    Left,
    /// Vertical side at its end.
    Right,
    /// Lower side.
    Bottom,
    /// Upper side.
    Top,
}

/// Piece of the broken panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// Side about which it turns.
    pub side: Side,
    /// Its corners from the lower left corner of the panel, m. The lines are its sides.
    pub corners: Vec<[Real; 2]>,
    /// Turn when the largest deflection is 1 m, rad.
    pub turn: Real,
}

/// Panel at its strength.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelStrength {
    /// Uniform pressure, Pa.
    pub pressure: Real,
    /// Pieces between the lines.
    pub pieces: Vec<Piece>,
}

/// Held side: how far a point is from it, `c₀ + c₁ x + c₂ y`; the moments at it and inside;
/// and the depth of the panel behind it.
struct Hinge {
    side: Side,
    distance: [Real; 3],
    own: Real,
    inside: Real,
    depth: Real,
}

impl Hinge {
    fn far(&self, [x, y]: [Real; 2]) -> Real {
        self.distance[0] + self.distance[1] * x + self.distance[2] * y
    }
}

impl Panel {
    /// Least pressure that turns the panel into a mechanism.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, or a panel with no side held or
    /// no strength.
    pub fn strength(&self) -> EResult<PanelStrength> {
        let hinges = self.hinges()?;
        // Logarithms of the turns; one of them only sets the scale.
        let mut at = vec![0.0; hinges.len()];
        let free = hinges.len() - 1;
        let mut best = self.pressure(&hinges, &at);
        const GRID: [Real; 7] = [-4.0, -2.0, -1.0, 0.0, 1.0, 2.0, 4.0];
        for index in 0..GRID.len().pow(free as u32) {
            let mut left = index;
            let mut trial = vec![0.0; hinges.len()];
            for value in trial.iter_mut().skip(1) {
                *value = GRID[left % GRID.len()];
                left /= GRID.len();
            }
            let pressure = self.pressure(&hinges, &trial);
            if pressure < best {
                (best, at) = (pressure, trial);
            }
        }
        // Moves along every combination of axes, longer after a success and shorter after none.
        let ways: Vec<Vec<Real>> = (0..3usize.pow(free as u32))
            .map(|code| {
                let mut left = code;
                let mut way = vec![0.0; hinges.len()];
                for value in way.iter_mut().skip(1) {
                    *value = (left % 3) as Real - 1.0;
                    left /= 3;
                }
                way
            })
            .collect();
        let mut step = 1.0;
        while step > 1e-9 {
            let mut better = false;
            for way in &ways {
                let trial: Vec<Real> = at
                    .iter()
                    .zip(way)
                    .map(|(a, w)| (a + step * w).clamp(-25.0, 25.0))
                    .collect();
                let pressure = self.pressure(&hinges, &trial);
                if pressure < best * (1.0 - 1e-15) {
                    (best, at, better) = (pressure, trial, true);
                }
            }
            step *= if better { 1.5 } else { 0.5 };
        }
        let turns = self.turns(&hinges, &at);
        let mut pieces = Vec::with_capacity(hinges.len());
        let mut most: Real = 0.0;
        for (i, hinge) in hinges.iter().enumerate() {
            let corners = self.piece(&hinges, &turns, i);
            for corner in &corners {
                most = most.max(turns[i] * hinge.far(*corner));
            }
            pieces.push(Piece {
                side: hinge.side,
                corners,
                turn: turns[i],
            });
        }
        for piece in &mut pieces {
            piece.turn /= most;
        }
        Ok(PanelStrength {
            pressure: best,
            pieces,
        })
    }

    fn hinges(&self) -> EResult<Vec<Hinge>> {
        let (length, height) = (
            positive(self.length, "panel length (m)")?,
            positive(self.height, "panel height (m)")?,
        );
        magnitude(self.horizontal, "horizontal moment (N·m/m)")?;
        magnitude(self.vertical, "vertical moment (N·m/m)")?;
        let sides = [
            (Side::Left, self.sides.left, [0.0, 1.0, 0.0]),
            (Side::Right, self.sides.right, [length, -1.0, 0.0]),
            (Side::Bottom, self.sides.bottom, [0.0, 0.0, 1.0]),
            (Side::Top, self.sides.top, [height, 0.0, -1.0]),
        ];
        let mut hinges = Vec::with_capacity(4);
        for (side, held, distance) in sides {
            if let Some(own) = held {
                let upright = matches!(side, Side::Left | Side::Right);
                hinges.push(Hinge {
                    side,
                    distance,
                    own: magnitude(own, "moment at a side (N·m/m)")?,
                    inside: if upright {
                        self.horizontal
                    } else {
                        self.vertical
                    },
                    depth: if upright { length } else { height },
                });
            }
        }
        if hinges.is_empty() {
            return Err(invalid("A panel needs at least one side that holds it."));
        }
        // Some opposite side must be held for the inside to work.
        let strong = hinges.iter().any(|h| h.own > 0.0)
            || (hinges.len() > 1 && hinges.iter().any(|h| h.inside > 0.0));
        if !strong {
            return Err(invalid(
                "The panel has no strength: give it moments inside or at its sides.",
            ));
        }
        Ok(hinges)
    }

    fn turns(&self, hinges: &[Hinge], logarithms: &[Real]) -> Vec<Real> {
        let turn = |(hinge, log): (&Hinge, &Real)| math::exp(*log) / hinge.depth;
        hinges.iter().zip(logarithms).map(turn).collect()
    }

    /// Points where hinge `i` allows less deflection than the others.
    fn piece(&self, hinges: &[Hinge], turns: &[Real], i: usize) -> Vec<[Real; 2]> {
        let (l, h) = (self.length, self.height);
        let mut points = vec![[0.0, 0.0], [l, 0.0], [l, h], [0.0, h]];
        for (j, other) in hinges.iter().enumerate() {
            if j == i {
                continue;
            }
            let spare = |p: [Real; 2]| turns[j] * other.far(p) - turns[i] * hinges[i].far(p);
            let mut kept = Vec::with_capacity(points.len() + 1);
            for (k, &a) in points.iter().enumerate() {
                let b = points[(k + 1) % points.len()];
                let (from, to) = (spare(a), spare(b));
                if from >= 0.0 {
                    kept.push(a);
                }
                if (from > 0.0 && to < 0.0) || (from < 0.0 && to > 0.0) {
                    let share = from / (from - to);
                    // Exact on the side of the panel that the edge follows.
                    kept.push([0, 1].map(|c| {
                        if a[c] == b[c] {
                            a[c]
                        } else {
                            a[c] + share * (b[c] - a[c])
                        }
                    }));
                }
            }
            points = kept;
        }
        points
    }

    /// Pressure for which the work outside equals that of the lines.
    fn pressure(&self, hinges: &[Hinge], logarithms: &[Real]) -> Real {
        let turns = self.turns(hinges, logarithms);
        let (mut inside, mut outside) = (0.0, 0.0);
        for (i, hinge) in hinges.iter().enumerate() {
            let points = self.piece(hinges, &turns, i);
            let (whole, across) = match hinge.side {
                Side::Left | Side::Right => (self.height, 1),
                Side::Bottom | Side::Top => (self.length, 0),
            };
            // Part of the free side in front that this piece reaches: no line there.
            let mut open = 0.0;
            for (k, a) in points.iter().enumerate() {
                let b = points[(k + 1) % points.len()];
                if hinge.far(*a) == hinge.depth && hinge.far(b) == hinge.depth {
                    open += (b[across] - a[across]).abs();
                }
            }
            inside += turns[i] * (hinge.own * whole + hinge.inside * (whole - open));
            // Integral of the deflection over a fan of triangles.
            for k in 2..points.len() {
                let (a, b, c) = (points[0], points[k - 1], points[k]);
                let double = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
                let sum = hinge.far(a) + hinge.far(b) + hinge.far(c);
                outside += turns[i] * double.abs() * sum / 6.0;
            }
        }
        inside / outside
    }
}
