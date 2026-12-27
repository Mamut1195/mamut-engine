//! Stiffness and damping of the ground under a rigid footing that shakes at a frequency.
//!
//! Expressions of Pais and Kausel (1988), as NIST GCR 12-917-21 prints them in Tables 2-3a and
//! 2-3b. With `a0 = ω·B/Vs`, `B` half of the short side and `Vs = √(G/ρ)`, each static stiffness
//! falls to `α(a0)·K`, and the waves that leave take a part `β` of critical damping. The damping of
//! the ground itself, by hysteresis, adds to `β`.
//!
//! The ground is a half space of one material. Over a stiff layer at a small depth, waves slower
//! than the period of the ground over it do not leave, and this damping is not there.
use super::{finite, invalid, positive, Base, Stiffness};
use engine_core::math;
use engine_core::{EResult, Real};

/// Part of critical damping of each motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Damping {
    /// Along `x`.
    pub x: Real,
    /// Along `y`.
    pub y: Real,
    /// Vertical.
    pub z: Real,
    /// About the `x` axis.
    pub rotation_x: Real,
    /// About the `y` axis.
    pub rotation_y: Real,
    /// About the vertical.
    pub rotation_z: Real,
}

/// Ground under a footing that shakes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dynamic {
    /// `a0 = ω·B/Vs`.
    pub reduced_frequency: Real,
    /// `α·K`.
    pub stiffness: Stiffness,
    /// By the waves that leave. The dashpot of a motion is `2·k·β/ω`, with its `stiffness` as `k`.
    pub radiation: Damping,
}

impl Base {
    /// Stiffness and radiation damping at an angular frequency, rad/s. `density` is that of the
    /// ground, kg/m³. Below the surface the sides must be in contact with it, as for
    /// [`Self::stiffness`], and give much of the damping.
    ///
    /// # Errors
    /// Those of [`Self::stiffness`], and `ENG-E-0010` for a density or frequency that is not
    /// positive.
    pub fn dynamic(&self, density: Real, frequency: Real) -> EResult<Dynamic> {
        let k = self.stiffness()?;
        positive(density, "density of the ground (kg/m³)")?;
        positive(frequency, "angular frequency (rad/s)")?;
        let half = 0.5 * self.width_x.min(self.width_y);
        let r = 0.5 * self.width_x.max(self.width_y) / half;
        let d = self.depth / half;
        let a = frequency * half * math::sqrt(density / self.shear_modulus);
        if finite(a, "reduced frequency")? > 1e3 {
            return Err(invalid(format!(
                "reduced frequency ω·B/Vs = {a} is out of range; check the units of the density, the modulus and the frequency."
            )));
        }
        let a2 = a * a;
        let more = r - 1.0;
        let falls = |part: Real, at: Real| 1.0 - part * a2 / (at + a2);
        let cube = r * r * r;
        let vertical = falls(0.4 + 0.2 / r, 10.0 / (1.0 + 3.0 * more));
        let torsion = falls(0.33 - 0.03 * math::sqrt(more), 0.8 / (1.0 + 0.33 * more));
        let about_short = falls(0.55, 0.6 + 1.4 / cube);
        let about_long = falls(0.55 + 0.01 * math::sqrt(more), 2.4 - 0.4 / cube);

        // Velocity of the waves of compression over that of shear, at most 2.5.
        let psi = if self.poisson < 0.5 {
            math::sqrt(2.0 * (1.0 - self.poisson) / (1.0 - 2.0 * self.poisson)).min(2.5)
        } else {
            2.5
        };
        let force = self.shear_modulus * half;
        let moment = force * half * half;
        let long_x = self.width_x >= self.width_y;
        let pair = |x: Real, y: Real| if long_x { (x, y) } else { (y, x) };
        let (k_long, k_short) = pair(k.x, k.y);
        let (k_about_long, k_about_short) = pair(k.rotation_x, k.rotation_y);
        // Dashpot of a motion over what makes its stiffness 1, times a0/(2α).
        let ratio = |dashpot: Real, unit: Real, k: Real, alpha: Real| {
            dashpot * unit / k * a / (2.0 * alpha)
        };
        let builds = |at: Real| a2 / (at + a2);
        let deep = d * d * d;
        let turn = 4.0 / 3.0;
        let (dash_long, dash_short) = if d > 0.0 {
            let at = 1.8 / (1.0 + 1.75 * more);
            (
                turn * (d + deep + psi * r * deep + 3.0 * d * r + psi * r) * builds(at)
                    + turn * (psi * r + 1.0) * deep,
                turn * (cube * d + psi * deep * r + deep + 3.0 * d * r * r + psi * cube)
                    * builds(at)
                    + turn * (r + psi) * deep,
            )
        } else {
            (
                turn * psi * r * builds(2.2 - 0.4 / cube),
                turn * psi * cube * builds(1.8 / (1.0 + 1.75 * more)),
            )
        };
        let dash_torsion = turn
            * (3.0 * r * d + psi * cube * d + 3.0 * r * r * d + psi * d + cube + r)
            * builds(1.4 / (1.0 + 3.0 * math::powf(more, 0.7)));
        let (x, y) = pair(
            ratio(4.0 * (r + d * (psi + r)), force, k_long, 1.0),
            ratio(4.0 * (r + d * (1.0 + psi * r)), force, k_short, 1.0),
        );
        let (rotation_x, rotation_y) = pair(
            ratio(dash_long, moment, k_about_long, about_long),
            ratio(dash_short, moment, k_about_short, about_short),
        );
        let (alpha_x, alpha_y) = pair(about_long, about_short);
        Ok(Dynamic {
            reduced_frequency: a,
            stiffness: Stiffness {
                z: vertical * k.z,
                rotation_x: alpha_x * k.rotation_x,
                rotation_y: alpha_y * k.rotation_y,
                rotation_z: torsion * k.rotation_z,
                ..k
            },
            radiation: Damping {
                x,
                y,
                z: ratio(4.0 * (psi * r + d * (1.0 + r)), force, k.z, vertical),
                rotation_x,
                rotation_y,
                rotation_z: ratio(dash_torsion, moment, k.rotation_z, torsion),
            },
        })
    }
}
