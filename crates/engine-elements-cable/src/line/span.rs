//! One span between two points that do not move.
use super::{Conductor, Weather};
use crate::catenary::Catenary;
use crate::vector::norm;
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

/// Distances between the supports of a span.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    /// Horizontal, m.
    pub length: Real,
    /// Height of the second support over the first, m.
    pub rise: Real,
}

/// Conductor already strung in a span: its unstressed length no longer changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrungSpan {
    span: Span,
    conductor: Conductor,
    /// Without force, at temperature zero, and before any permanent elongation.
    unstressed_length: Real,
}

/// Conductor of a span in some weather. Axes: `x` along the span, `y` to its left, `z` up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HungSpan {
    /// Horizontal tension along the span, N, the same all along it.
    pub tension: Real,
    /// Greatest distance from the chord to the conductor along its load, m. With wind, in the
    /// plane in which the conductor swings.
    pub sag: Real,
    /// Tension at each support, N.
    pub support_tensions: [Real; 2],
    /// Angle from the vertical of the plane in which the conductor hangs, rad.
    pub swing: Real,
    /// The curve, for any point, slope, or length.
    pub curve: Catenary,
}

const ALONG: [Real; 3] = [1.0, 0.0, 0.0];
const LEFT: [Real; 3] = [0.0, 1.0, 0.0];

impl Span {
    fn chord(&self) -> EResult<[Real; 3]> {
        positive(self.length, "Horizontal length of the span (m)")?;
        finite(self.rise, "Rise of the span (m)")?;
        Ok([self.length, 0.0, self.rise])
    }

    /// Strings the conductor with a horizontal `tension` N in this weather.
    pub fn string(
        self,
        conductor: Conductor,
        weather: &Weather,
        tension: Real,
    ) -> EResult<StrungSpan> {
        let chord = self.chord()?;
        let unstressed_length = conductor.length_for(chord, weather, [ALONG, LEFT], tension)?;
        Ok(StrungSpan {
            span: self,
            conductor,
            unstressed_length,
        })
    }

    /// Strings the conductor so that the greatest of the tensions at its supports is `tension` N
    /// in this weather, with the least sag that does it.
    ///
    /// `ENG-E-0010` if the span is so long that the conductor cannot be held with that tension.
    pub fn string_to_support_tension(
        self,
        conductor: Conductor,
        weather: &Weather,
        tension: Real,
    ) -> EResult<StrungSpan> {
        positive(tension, "Tension at the support (N)")?;
        let greatest = |horizontal: Real| -> EResult<Real> {
            let hung = self.string(conductor, weather, horizontal)?.hang(weather)?;
            Ok(hung.support_tensions[0].max(hung.support_tensions[1]))
        };
        // The tension at the support is a convex function of the horizontal one, so Newton from
        // its right goes down to the greater root. Its slope never exceeds that of the chord.
        let steepest = norm(self.chord()?) / self.length;
        let (mut h, mut over) = (tension, greatest(tension)? - tension);
        let mut slope = steepest;
        for _ in 0..200 {
            h -= over / slope;
            if h <= 0.0 {
                break;
            }
            over = greatest(h)? - tension;
            if over <= 1e-10 * tension {
                return self.string(conductor, weather, h);
            }
            // The chord of a convex curve is steeper than its tangent, so this never passes the
            // root either.
            let small = 1e-6 * h;
            slope = (greatest(h + small)? - tension - over) / small;
            if slope <= 0.0 {
                break;
            }
        }
        Err(EngineError::new(
            "ENG-E-0010",
            "Span: the conductor weighs too much for that tension at its support; raise the \
             tension or shorten the span.",
        ))
    }
}

impl StrungSpan {
    /// Strung conductor of known length: without force, at temperature zero, and before any
    /// permanent elongation, m.
    pub fn from_length(span: Span, conductor: Conductor, unstressed_length: Real) -> EResult<Self> {
        span.chord()?;
        conductor.check()?;
        positive(unstressed_length, "Unstressed length of the conductor (m)")?;
        Ok(Self {
            span,
            conductor,
            unstressed_length,
        })
    }

    /// Length without force, at temperature zero, and before any permanent elongation, m.
    pub fn unstressed_length(&self) -> Real {
        self.unstressed_length
    }

    /// Change of state: the same conductor in another weather.
    pub fn hang(&self, weather: &Weather) -> EResult<HungSpan> {
        let cable = self
            .conductor
            .cable(self.unstressed_length, weather, LEFT)?;
        hung(cable.hang(self.span.chord()?)?, ALONG)
    }
}

/// Values of a curve whose span goes along the horizontal unit vector `along`.
pub(super) fn hung(curve: Catenary, along: [Real; 3]) -> EResult<HungSpan> {
    let load = curve.cable().load();
    let sag = curve
        .sag()
        .ok_or_else(|| invalid("Span: its two supports are on the same vertical."))?;
    let [start, end] = curve.end_tensions().map(norm);
    Ok(HungSpan {
        tension: crate::vector::dot(&curve.middle_tension(), &along),
        sag: sag.depth,
        support_tensions: [start, end],
        swing: math::atan2(math::hypot(load[0], load[1]), -load[2]),
        curve,
    })
}
