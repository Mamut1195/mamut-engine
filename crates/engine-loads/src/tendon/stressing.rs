//! Force along a tendon after jacking it, with friction and the slip of its anchorages.
use super::{finite, invalid, Chord};
use engine_core::math;
use engine_core::{EResult, Real};

/// Friction of a tendon against its duct, and its stiffness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Friction {
    /// Coefficient per angle turned, 1/rad.
    pub curvature: Real,
    /// Coefficient per length for the unintended deviations, 1/m. Where a source gives it as
    /// an angle per length, multiply that by `curvature`.
    pub wobble: Real,
    /// Modulus of the steel by its area, N.
    pub stiffness: Real,
}

/// End of a tendon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// Where its path starts.
    Start,
    /// Where it ends.
    Finish,
}

/// Pull from one end, and the slip when it is anchored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jacking {
    /// Which end.
    pub end: End,
    /// Force at the jack, N.
    pub force: Real,
    /// Length that the anchorage lets back, m.
    pub slip: Real,
}

/// Force along a tendon.
#[derive(Clone, Debug, PartialEq)]
pub struct Stressed {
    /// Force at both ends of each chord, N.
    pub forces: Vec<[Real; 2]>,
    /// Force at both ends of each chord before the last anchorages slipped, N.
    pub jacked: Vec<[Real; 2]>,
    /// Extension of the steel at the jacks before any slip, m: its elastic strain over the
    /// length. The structure adds its own shortening.
    pub elongation: Real,
}

fn strain_length(chords: &[Chord], forces: &[[Real; 2]], stiffness: Real) -> Real {
    let each = chords.iter().zip(forces);
    each.map(|(c, f)| (f[0] + f[1]) / 2.0 * c.length / stiffness)
        .sum()
}

/// Pulls a tendon by one end or by both, one after the other, as listed.
///
/// While the tendon moves toward an end, friction makes its force grow in that direction as
/// `exp(curvature·angle + wobble·length)`. The jack pulls it toward itself and the slip lets
/// it go the other way: each one changes only the part that has to move. The slip of an
/// anchorage is found from the strain that it takes away, and may reach the other end.
///
/// # Errors
/// ENG-E-0008 for nonfinite values; ENG-E-0010 without chords or jacking, for a negative
/// coefficient or slip, a force that is not positive, an end listed twice, or a slip that
/// leaves the tendon without force.
pub fn stress(chords: &[Chord], steel: &Friction, jacking: &[Jacking]) -> EResult<Stressed> {
    finite(&[steel.curvature, steel.wobble, steel.stiffness])?;
    if steel.curvature < 0.0 || steel.wobble < 0.0 || steel.stiffness <= 0.0 {
        return Err(invalid(
            "friction cannot be negative, and the stiffness must be positive.",
        ));
    }
    let Some(last) = chords.last() else {
        return Err(invalid("it has no chords."));
    };
    if jacking.is_empty()
        || jacking.len() > 2
        || (jacking.len() == 2 && jacking[0].end == jacking[1].end)
    {
        return Err(invalid("jack it once from one end, or once from each end."));
    }
    let exponent = |c: &Chord, i: usize| steel.curvature * c.turned[i] + steel.wobble * c.along[i];
    let total = exponent(last, 1);
    // Friction from the end of an action, always growing away from it.
    let from = |end: End| -> Vec<[Real; 2]> {
        chords
            .iter()
            .map(|c| {
                [0, 1].map(|i| match end {
                    End::Start => exponent(c, i),
                    End::Finish => total - exponent(c, i),
                })
            })
            .collect()
    };
    let mut forces: Vec<[Real; 2]> = vec![[0.0; 2]; chords.len()];
    let mut jacked = forces.clone();
    let mut elongation = 0.0;
    for action in jacking {
        finite(&[action.force, action.slip])?;
        if action.force <= 0.0 || action.slip < 0.0 {
            return Err(invalid(
                "the force of a jack must be positive, and its slip not negative.",
            ));
        }
        let away = from(action.end);
        let mut pulled: Vec<[Real; 2]> = forces.clone();
        for (f, a) in pulled.iter_mut().zip(&away) {
            *f = [0, 1].map(|i| f[i].max(action.force * math::exp(-a[i])));
        }
        elongation += strain_length(chords, &pulled, steel.stiffness)
            - strain_length(chords, &forces, steel.stiffness);
        jacked.clone_from(&pulled);
        forces = pulled;
        if action.slip > 0.0 {
            let before = strain_length(chords, &forces, steel.stiffness);
            let slipped = |least: Real| -> Vec<[Real; 2]> {
                let each = forces.iter().zip(&away);
                each.map(|(f, a)| [0, 1].map(|i| f[i].min(least * math::exp(a[i]))))
                    .collect()
            };
            let lost =
                |least: Real| before - strain_length(chords, &slipped(least), steel.stiffness);
            if lost(0.0) <= action.slip {
                return Err(invalid(format!(
                    "a slip of {} m leaves it without force: its whole strain is {} m.",
                    action.slip, before
                )));
            }
            // What is lost decreases as the force left at the anchorage grows.
            let (mut low, mut high) = (0.0, action.force);
            for _ in 0..200 {
                let middle = low + (high - low) / 2.0;
                if middle <= low || middle >= high {
                    break;
                }
                if lost(middle) > action.slip {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            forces = slipped(high);
        }
    }
    Ok(Stressed {
        forces,
        jacked,
        elongation,
    })
}
