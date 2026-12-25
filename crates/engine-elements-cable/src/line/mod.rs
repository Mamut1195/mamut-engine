//! Mechanics of the conductors of power lines.
//!
//! A conductor keeps its unstressed length; its tension follows from it in any weather. That is
//! the change of state, solved here with the exact cable ([`Span`]) and, as the classical cubic,
//! with the parabola ([`change_of_state`]). [`Section`] solves several spans between dead ends
//! with suspension strings that swing, without supposing that the tension is the same in all.
//!
//! Loads, drag, and limits of tension come from the caller, already with any factor. Creep or
//! the difference between initial and final modulus enter as a permanent elongation. The
//! conductor is one elastic material: a core and strands that stop working at high temperature
//! are not separated.
mod conductor;
mod parabola;
mod section;
mod span;

pub use conductor::{Conductor, Weather};
pub use parabola::{change_of_state, parabolic_sag, ruling_span, ParabolicState};
pub use section::{InsulatorString, Section, SectionState, StringState, TensionLimit};
pub use span::{HungSpan, Span, StrungSpan};
