//! Nonlinear equilibrium `r(u, λ) = 0` of any elastic structure.
//!
//! A [`Problem`] gives the residual, its derivatives, and nothing else, so this module does not
//! know cables. Three ways to move, each a function:
//!
//! | Function | Holds in each step | Passes |
//! | --- | --- | --- |
//! | [`follow_loads`] | the load factor | nothing: past a limit it falls to another stable state |
//! | [`follow_displacement`] | one displacement | load limits, not snap-back |
//! | [`follow_arc`] | the arc length (Keller, with the plane normal to the path) | both |
//!
//! Along an arc, a change in the number of negative eigenvalues of the tangent marks a
//! [`Critical`] point: a limit, where the load turns, or a bifurcation, where another path
//! crosses. It is located and its mode given, from which [`Start::Along`] takes the other path.
//!
//! # Corrections
//! Under load control, complete corrections are tried first. If the tangent stops being positive
//! definite or they do not converge, it starts again descending the potential energy: a multiple
//! of the identity makes the tangent positive definite, and each correction is stretched or cut
//! until the unbalanced forces hardly work on it. From time to time the complete corrections are
//! tried again from there. So it also starts from shapes without
//! stiffness, such as a flat net, and passes a limit. Convergence is quadratic at the end.
//! The other two controls use the exact tangent, since their states may be unstable.
//!
//! # Limits
//! Static and elastic: past a limit, load control says where the structure may rest, not how it
//! moves, and it does not warn that it has jumped; [`passes_critical`] tells it afterwards, and
//! [`follow_arc`] gives the limits. Two eigenvalues that cross zero in opposite senses within one
//! step are not noticed.
mod correct;
mod critical;
mod passed;
mod path;

pub use critical::{Critical, CriticalKind};
pub use passed::passes_critical;
pub use path::{
    follow_arc, follow_displacement, follow_loads, ArcLength, DisplacementTargets, Path, Start,
};

use crate::{invalid, positive};
use engine_core::{EResult, Real};
use engine_linalg::SymMatrix;

/// Structure whose equilibrium is sought.
pub trait Problem {
    /// Number of unknown displacements.
    fn order(&self) -> usize;
    /// Evaluates at the total displacements and the load factor.
    fn evaluate(&self, displacements: &[Real], load_factor: Real) -> EResult<Evaluation>;
}

/// Values of a [`Problem`] at a state.
#[derive(Clone, Debug)]
pub struct Evaluation {
    /// External less internal forces.
    pub residual: Vec<Real>,
    /// Derivative of the internal less the external forces with respect to the displacements.
    pub tangent: SymMatrix,
    /// Derivative of the residual with respect to the load factor.
    pub load: Vec<Real>,
    /// Size of the forces at play, against which the residual is small.
    pub scale: Real,
}

/// When an iteration ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Newton {
    /// Greatest residual over [`Evaluation::scale`].
    pub tolerance: Real,
    /// Corrections of one step before it is made smaller.
    pub max_iterations: u32,
}

impl Default for Newton {
    fn default() -> Self {
        Self {
            tolerance: 1e-10,
            max_iterations: 50,
        }
    }
}

impl Newton {
    fn check(&self) -> EResult<()> {
        positive(self.tolerance, "Tolerance of the residual")?;
        if self.max_iterations == 0 {
            return Err(invalid("Newton: at least one iteration is needed."));
        }
        Ok(())
    }
}

/// State in equilibrium.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    /// Factor of the variable loads.
    pub load_factor: Real,
    /// Total displacements, in the order of the problem.
    pub displacements: Vec<Real>,
    /// Residual over its scale before each correction, and the last one.
    pub residuals: Vec<Real>,
    /// Negative eigenvalues of the tangent. The state is stable under constant loads if there
    /// are none, and [`Self::zero`] is none too.
    pub negative: usize,
    /// Eigenvalues that are zero to rounding, as those of a slack bar.
    pub zero: usize,
}
