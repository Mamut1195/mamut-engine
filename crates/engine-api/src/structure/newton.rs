//! `nonlinearStatic` of a [`Structure`].
use super::{si, Structure};
use crate::{AnalysisFault, Dimension, Results};
use serde_json::json;

impl Structure {
    /// One case with what is not linear: springs with laws, fiber members, and ground that does
    /// not pull ([`ShellBed::compression_only`]). Needs [`Self::allow_experimental`].
    ///
    /// The loads that act together go in `case`, since these results cannot be added. `factors`
    /// multiplies them, step by step; `[1.0]` puts them at once, which is enough for ground. The
    /// results are those of the last step. No unbalanced force or moment is left above 1e-9
    /// times `force`, a force of the order of the loads.
    ///
    /// [`ShellBed::compression_only`]: crate::ShellBed::compression_only
    pub fn static_nonlinear(
        &self,
        case: &str,
        factors: &[f64],
        force: f64,
    ) -> Result<Results, AnalysisFault> {
        self.newton(case, factors, force, false)
    }

    /// [`Self::static_nonlinear`] with P-Delta in members and shells, as
    /// [`PushoverOptions::second_order`]. The load that the structure does not hold gives an
    /// error.
    ///
    /// [`PushoverOptions::second_order`]: crate::PushoverOptions::second_order
    pub fn static_second_order(
        &self,
        case: &str,
        factors: &[f64],
        force: f64,
    ) -> Result<Results, AnalysisFault> {
        self.newton(case, factors, force, true)
    }

    fn newton(
        &self,
        case: &str,
        factors: &[f64],
        force: f64,
        second_order: bool,
    ) -> Result<Results, AnalysisFault> {
        let [force] = si(self.units, [force], Dimension::FORCE);
        let mut options = json!({"case": case, "load_factors": factors, "tolerance": 1e-9,
            "max_iterations": 50, "force_scale": force});
        if second_order {
            options["second_order"] = json!(true);
        }
        self.run(json!({"method": "nonlinearStatic", "options": options}))
    }
}
