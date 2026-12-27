//! Mechanics of a whole member: how much it deflects, and how much its slenderness adds.
//!
//! Both start from a diagram along the member, as a list of [`Piece`]. [`deflections`]
//! integrates curvatures. [`slender_moments`] is the equilibrium of a compressed member in
//! its bent shape. The stiffness, the initial bow, and what counts as acceptable change with
//! each code, so the caller gives them.
//!
//! ```
//! use engine_design::member::*;
//! // Cantilever of 2 m with constant curvature: κ L² / 2.
//! let pieces = [Piece { from: 0.0, to: 2.0, values: [0.01; 3] }];
//! let moved = deflections(&pieces, Reference::Start)?;
//! assert!((moved[1] - 0.02).abs() < 1e-15);
//! // Pinned column with equal moments at its ends.
//! let column = Slender { length: 4.0, stiffness: 2e7, compression: 1e6, bow: 0.0 };
//! let pieces = [Piece { from: 0.0, to: 4.0, values: [50e3; 3] }];
//! let added = slender_moments(&pieces, &column)?;
//! assert!(added[0].middle > 5e3);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};
use std::f64::consts::PI;

/// Part of a diagram along a member: a parabola through its ends and its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// Where it starts, m.
    pub from: Real,
    /// Where it ends, m.
    pub to: Real,
    /// Values at the start, in the middle, and at the end.
    pub values: [Real; 3],
}

impl Piece {
    /// Value at a share of its length, from 0 to 1.
    fn at(&self, s: Real) -> Real {
        let [a, middle, b] = self.values;
        a * (1.0 - s) * (1.0 - 2.0 * s) + 4.0 * middle * s * (1.0 - s) - b * s * (1.0 - 2.0 * s)
    }

    /// The same diagram in equal parts, to know its integrals at more places.
    pub fn split(&self, parts: usize) -> impl Iterator<Item = Self> + '_ {
        let place = move |i: usize| match i {
            0 => self.from,
            i if i == parts => self.to,
            i => self.from + (self.to - self.from) * i as Real / parts as Real,
        };
        (0..parts).map(move |i| Self {
            from: place(i),
            to: place(i + 1),
            values: [0.0, 0.5, 1.0].map(|s| self.at((i as Real + s) / parts as Real)),
        })
    }
}

/// Line from which deflections are measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reference {
    /// Straight line between both ends, for a beam between supports.
    Chord,
    /// Tangent at the start, for a cantilever fixed there.
    Start,
    /// Tangent at the end.
    End,
}

/// Compressed member with ends that do not move sideways.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slender {
    /// Length, m.
    pub length: Real,
    /// Bending stiffness, N·m²; divided by the square of an effective length factor, if the
    /// ends hold it more than the moments of the diagram say.
    pub stiffness: Real,
    /// Compression, N, positive. Zero or tension adds nothing.
    pub compression: Real,
    /// Largest initial bow, m, as half a sine.
    pub bow: Real,
}

/// Moment that slenderness adds in a piece, with the sign of the diagram, N·m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Added {
    /// In the middle of the piece.
    pub middle: Real,
    /// At its end.
    pub end: Real,
}

fn ordered(pieces: &[Piece]) -> EResult<()> {
    for piece in pieces {
        for value in piece.values {
            finite(value, "diagram value")?;
        }
        if finite(piece.to, "position (m)")? <= finite(piece.from, "position (m)")? {
            return Err(invalid("Each piece of a diagram needs some length."));
        }
    }
    if pieces.is_empty() || pieces.windows(2).any(|w| w[0].to != w[1].from) {
        return Err(invalid("The pieces of a diagram follow each other."));
    }
    Ok(())
}

/// Deflection where each piece starts and at the end of the last one, m, from curvatures in
/// 1/m: the second derivative of the deflection.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values that are not finite or pieces out of order.
pub fn deflections(pieces: &[Piece], reference: Reference) -> EResult<Vec<Real>> {
    ordered(pieces)?;
    let start = pieces[0].from;
    let (mut slope, mut moved) = (0.0, 0.0);
    let mut found = vec![0.0];
    for Piece { from, to, values } in pieces {
        let h = to - from;
        let [a, middle, b] = values;
        moved += h * slope + h * h * (a + 2.0 * middle) / 6.0;
        slope += h * (a + 4.0 * middle + b) / 6.0;
        found.push(moved);
    }
    let end = pieces[pieces.len() - 1].to;
    // Line to take away: its value at the start and its slope.
    let (value, tilt) = match reference {
        Reference::Start => (0.0, 0.0),
        Reference::Chord => (0.0, moved / (end - start)),
        Reference::End => (moved - slope * (end - start), slope),
    };
    let places = [start].into_iter().chain(pieces.iter().map(|p| p.to));
    for (moved, x) in found.iter_mut().zip(places) {
        *moved -= value + tilt * (x - start);
    }
    Ok(found)
}

impl Slender {
    /// Compression that buckles the member, N: `π² EI / L²`.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a length or a stiffness out of range.
    pub fn buckling_load(&self) -> EResult<Real> {
        positive(self.length, "length (m)")?;
        positive(self.stiffness, "bending stiffness (N·m²)")?;
        Ok(PI * PI * self.stiffness / (self.length * self.length))
    }

    /// Wave number of the bent shape, 1/m, and its load over that of buckling.
    fn wave(&self) -> EResult<(Real, Real)> {
        let buckling = self.buckling_load()?;
        let load = finite(self.compression, "compression (N)")?.max(0.0);
        if finite(self.bow, "initial bow (m)")? < 0.0 {
            return Err(invalid("The initial bow cannot be negative."));
        }
        if load >= buckling {
            return Err(EngineError::new(
                "ENG-E-0007",
                format!(
                    "The compression, {load:.4e} N, reaches the buckling load, {buckling:.4e} N."
                ),
            )
            .with("limit", "member_buckling")
            .with("compression", load)
            .with("buckling_load", buckling));
        }
        Ok((math::sqrt(load / self.stiffness), load / buckling))
    }

    /// Largest moment that the initial bow adds at a distance from the start, N·m.
    ///
    /// # Errors
    /// `ENG-E-0007` when the compression buckles the member, and `ENG-E-0008` or
    /// `ENG-E-0010` for values out of range.
    pub fn bow_moment(&self, at: Real) -> EResult<Real> {
        let (_, ratio) = self.wave()?;
        let shape = math::sin(PI * at / self.length).max(0.0);
        Ok(self.compression.max(0.0) * self.bow / (1.0 - ratio) * shape)
    }

    /// Largest moment that bending adds at a distance from the start, N·m, when the diagram
    /// is not known and only its `largest` moment is, as with the maxima of a spectrum. It is
    /// exact when that moment is constant, and more than enough otherwise.
    ///
    /// # Errors
    /// As [`Self::bow_moment`].
    pub fn most_added(&self, at: Real, largest: Real) -> EResult<Real> {
        let (wave, _) = self.wave()?;
        let half = self.length / 2.0;
        let grown = math::cos(wave * (half - at)) / math::cos(wave * half) - 1.0;
        Ok(finite(largest, "moment (N·m)")?.abs() * grown.max(0.0))
    }
}

/// Moments that a compressed member adds to those of a diagram when it bends, without the
/// part of the initial bow; see [`Slender::bow_moment`]. They are zero at both ends.
///
/// The pieces go from 0 to the length of the member. The sign follows that of the diagram.
///
/// # Errors
/// `ENG-E-0007` when the compression buckles the member, and `ENG-E-0008` or `ENG-E-0010`
/// for values out of range or a diagram of another length.
pub fn slender_moments(pieces: &[Piece], member: &Slender) -> EResult<Vec<Added>> {
    ordered(pieces)?;
    let (wave, _) = member.wave()?;
    let near = |a: Real, b: Real| (a - b).abs() <= 1e-9 * member.length;
    if !near(pieces[0].from, 0.0) || !near(pieces[pieces.len() - 1].to, member.length) {
        return Err(invalid(
            "The diagram has to go from one end of the member to the other.",
        ));
    }
    if wave == 0.0 {
        let nothing = Added {
            middle: 0.0,
            end: 0.0,
        };
        return Ok(vec![nothing; pieces.len()]);
    }
    // The added moment d obeys d'' + k² d = −k² m. First, the solution that starts flat.
    let (mut value, mut slope) = (0.0, 0.0);
    let mut found = Vec::with_capacity(pieces.len());
    for piece in pieces {
        let h = piece.to - piece.from;
        let halves = [0.0, 0.5].map(|start| {
            let step = h / 2.0;
            let (sin, cos) = (math::sin(wave * step), math::cos(wave * step));
            let mut next = [
                value * cos + slope * sin / wave,
                slope * cos - value * wave * sin,
            ];
            for (place, weight) in GAUSS {
                let push = -wave * piece.at(start + place / 2.0) * weight * step;
                let rest = wave * step * (1.0 - place);
                next[0] += push * math::sin(rest);
                next[1] += push * wave * math::cos(rest);
            }
            [value, slope] = next;
            value
        });
        found.push((halves, piece));
    }
    // Then the free one that brings the other end back to zero.
    let free = -value / math::sin(wave * member.length);
    let added = |value: Real, x: Real| value + free * math::sin(wave * x);
    Ok(found
        .into_iter()
        .map(|([middle, end], piece)| Added {
            middle: added(middle, (piece.from + piece.to) / 2.0),
            end: added(end, piece.to),
        })
        .collect())
}

/// Places from 0 to 1 and weights of the integral of a smooth function.
const GAUSS: [(Real, Real); 4] = [
    (0.069_431_844_202_973_71, 0.173_927_422_568_726_92),
    (0.330_009_478_207_571_9, 0.326_072_577_431_273_1),
    (0.669_990_521_792_428_1, 0.326_072_577_431_273_1),
    (0.930_568_155_797_026_3, 0.173_927_422_568_726_92),
];
