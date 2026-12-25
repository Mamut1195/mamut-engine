//! Classical formulas of the parabola, for level spans with a small sag.
use crate::{finite, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Sag `w L²/(8 H)` of a level span, m: load in N/m, length in m, horizontal tension in N.
///
/// The catenary with that tension sags more, by about `4/3 (sag/L)²` of this value: 0.3 % when
/// the sag is 5 % of the span.
pub fn parabolic_sag(load: Real, length: Real, tension: Real) -> EResult<Real> {
    not_negative(load, "Load of the conductor (N/m)")?;
    positive(length, "Length of the span (m)")?;
    positive(tension, "Horizontal tension (N)")?;
    finite(load * length * length / (8.0 * tension), "Sag (m)")
}

/// Ruling span `√(Σ L³/Σ L)` of a section between dead ends, m.
///
/// The level span whose tension changes as that of the whole section, if the strings swing
/// freely and stay almost plumb, so that the tension is the same in all the spans. It fails with
/// very unequal spans, steep ones, short or tight strings, and different loads in each span:
/// [`Section`](super::Section) solves those.
pub fn ruling_span(lengths: &[Real]) -> EResult<Real> {
    if lengths.is_empty() {
        return Err(invalid("Ruling span: at least one span is needed."));
    }
    let (mut cubes, mut sum) = (0.0, 0.0);
    for &length in lengths {
        positive(length, "Length of a span (m)")?;
        cubes += length * length * length;
        sum += length;
    }
    finite(math::sqrt(cubes / sum), "Ruling span (m)")
}

/// State of a conductor on the parabola.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParabolicState {
    /// Resultant load, N/m.
    pub load: Real,
    /// Horizontal tension, N.
    pub tension: Real,
}

/// Horizontal tension, N, of a level span after a change of load and of free strain.
///
/// Solves the cubic `H² (H − A) = EA (w₂ L)²/24`, with
/// `A = H₁ − EA (w₁ L)²/(24 H₁²) − EA ε`, whose only positive root is the tension. `strain` is
/// `α ΔT` plus any permanent elongation; `load` is the new resultant, N/m; `length` is the span
/// or the ruling span, m.
///
/// The parabola serves while the sag is below about 5 % of the span, where it errs by less than
/// 1 %. [`Span`](super::Span) has no such limit.
pub fn change_of_state(
    from: ParabolicState,
    load: Real,
    strain: Real,
    length: Real,
    ea: Real,
) -> EResult<Real> {
    not_negative(from.load, "First load (N/m)")?;
    positive(from.tension, "First tension (N)")?;
    not_negative(load, "Second load (N/m)")?;
    finite(strain, "Free strain")?;
    positive(length, "Length of the span (m)")?;
    positive(ea, "Axial stiffness (N)")?;
    let slack = |load: Real, tension: Real| {
        let part = load * length / tension;
        ea * part * part / 24.0
    };
    let a = finite(
        from.tension - slack(from.load, from.tension) - ea * strain,
        "Tension of the change of state (N)",
    )?;
    let b = finite(ea * load * length * load * length / 24.0, "Change of state")?;
    if b == 0.0 {
        // Without load, a string: tight or without tension.
        return Ok(a.max(0.0));
    }
    // f(H) = H − A − b/H² grows and is concave, so Newton from its left never passes the root.
    // Both terms bound it: H > A, and H³ < b if A < 0.
    let mut h = if a > 0.0 {
        a.max(math::cbrt(b))
    } else {
        let folded = math::sqrt(b / (math::cbrt(b) - a));
        folded.min(math::cbrt(b))
    };
    for _ in 0..200 {
        let next = h - (h - a - b / (h * h)) / (1.0 + 2.0 * b / (h * h * h));
        let next = if next > 0.0 { next } else { h / 2.0 };
        let step = (next - h).abs();
        h = next;
        if step <= 4.0 * Real::EPSILON * h {
            break;
        }
    }
    finite(h, "Tension after the change of state (N)")
}
