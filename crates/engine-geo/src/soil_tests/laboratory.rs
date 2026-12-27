//! Lines fitted to laboratory tests by least squares.
use super::{finite, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Straight line `y = intercept + slope·x`.
struct Line {
    intercept: Real,
    slope: Real,
    /// Coefficient of determination; 1 when all the points are on the line.
    fit: Real,
}

/// Least squares in `y`; through the origin if `origin`. The points have two different `x`.
fn fit(points: &[[Real; 2]], origin: bool) -> Option<Line> {
    let count = points.len() as Real;
    let mean = |k: usize| points.iter().map(|p| p[k]).sum::<Real>() / count;
    let [x0, y0] = if origin { [0.0; 2] } else { [mean(0), mean(1)] };
    let (mut xx, mut xy) = (0.0, 0.0);
    for [x, y] in points {
        xx += (x - x0) * (x - x0);
        xy += (x - x0) * (y - y0);
    }
    if xx <= 0.0 {
        return None;
    }
    let slope = xy / xx;
    let intercept = y0 - slope * x0;
    // Always about the mean, so that a line through the origin can be compared with the free one.
    let middle = mean(1);
    let (mut left, mut all) = (0.0, 0.0);
    for [x, y] in points {
        let miss = y - intercept - slope * x;
        left += miss * miss;
        all += (y - middle) * (y - middle);
    }
    Some(Line {
        intercept,
        slope,
        fit: if all > 0.0 { 1.0 - left / all } else { 1.0 },
    })
}

/// Readings of an oedometer, each `[effective stress (Pa), void ratio]` at the end of its step.
///
/// The caller says which readings are on each line: that judgement is not made here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oedometer<'a> {
    /// On the first, flat branch or on a reload.
    pub recompression: &'a [[Real; 2]],
    /// On the virgin branch.
    pub compression: &'a [[Real; 2]],
    /// While unloading; empty if there was none.
    pub swelling: &'a [[Real; 2]],
}

/// Slope of a branch against the decimal logarithm of the stress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Branch {
    /// Fall of the void ratio per tenfold stress.
    pub index: Real,
    /// Coefficient of determination of its line.
    pub fit: Real,
}

/// What an oedometer gives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Compressibility {
    /// Virgin branch, `Cc`.
    pub compression: Branch,
    /// Flat branch, `Cr`.
    pub recompression: Branch,
    /// Unloading, `Cs`.
    pub swelling: Option<Branch>,
    /// Stress where the lines of both branches meet, Pa. A disturbed sample gives it too low.
    pub preconsolidation: Real,
}

impl Oedometer<'_> {
    /// Fits both branches and finds where they meet.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for a branch without two
    /// different stresses or that does not fall, or a virgin branch not steeper than the flat one.
    pub fn solve(&self) -> EResult<Compressibility> {
        let branch = |points: &[[Real; 2]], name: &str| -> EResult<Line> {
            let mut rows = Vec::with_capacity(points.len());
            for [stress, void_ratio] in points {
                positive(*stress, "stress of the oedometer (Pa)")?;
                positive(*void_ratio, "void ratio of the oedometer")?;
                rows.push([math::log10(*stress), *void_ratio]);
            }
            let line = fit(&rows, false).ok_or_else(|| {
                invalid(format!(
                    "the {name} branch needs readings at two different stresses or more."
                ))
            })?;
            if line.slope >= 0.0 {
                return Err(invalid(format!(
                    "the void ratio does not fall with the stress in the {name} branch; check which readings are in it."
                )));
            }
            Ok(line)
        };
        let flat = branch(self.recompression, "recompression")?;
        let virgin = branch(self.compression, "compression")?;
        let swelling = match self.swelling {
            [] => None,
            points => Some(branch(points, "swelling")?),
        };
        if virgin.slope >= flat.slope {
            return Err(invalid(
                "the compression branch is not steeper than the recompression one, so there is no preconsolidation; check which readings are in each.",
            ));
        }
        let meet = (virgin.intercept - flat.intercept) / (flat.slope - virgin.slope);
        let give = |line: &Line| Branch {
            index: -line.slope,
            fit: line.fit,
        };
        Ok(Compressibility {
            compression: give(&virgin),
            recompression: give(&flat),
            swelling: swelling.as_ref().map(give),
            preconsolidation: finite(math::powf(10.0, meet), "preconsolidation stress")?,
        })
    }
}

/// Strength of Mohr and Coulomb fitted to several specimens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strength {
    /// Cohesion, Pa.
    pub cohesion: Real,
    /// Friction angle, rad.
    pub friction_angle: Real,
    /// Coefficient of determination of the line.
    pub fit: Real,
}

fn checked(line: Option<Line>) -> EResult<Line> {
    let line = line.ok_or_else(|| {
        invalid("the strength needs specimens at two different normal stresses or more; through the origin, one with some stress.")
    })?;
    if line.slope < 0.0 {
        return Err(invalid(
            "the strength falls with the normal stress; check the readings.",
        ));
    }
    if line.intercept < 0.0 {
        return Err(invalid(
            "the line gives a negative cohesion; ask for one through the origin, without cohesion.",
        ));
    }
    Ok(line)
}

/// Direct shear: line of the shear strength against the normal stress, `[σ, τ]`, Pa.
///
/// With `cohesionless` the line goes through the origin. Total or effective stresses give the
/// strength in the same ones.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for negative ones, too few
/// specimens, or a line with a negative slope or cohesion.
pub fn direct_shear(specimens: &[[Real; 2]], cohesionless: bool) -> EResult<Strength> {
    for [normal, shear] in specimens {
        not_negative(*normal, "normal stress (Pa)")?;
        not_negative(*shear, "shear strength (Pa)")?;
    }
    let line = checked(fit(specimens, cohesionless))?;
    Ok(Strength {
        cohesion: line.intercept,
        friction_angle: math::atan(line.slope),
        fit: line.fit,
    })
}

/// Triaxial: line of `(σ1 − σ3)/2` against `(σ1 + σ3)/2`, from `[σ3, σ1]` at failure, Pa.
///
/// Its slope is `sen φ` and its intercept `c·cos φ`. The rest is as in [`direct_shear`].
///
/// # Errors
/// As [`direct_shear`], and `ENG-E-0010` for a major stress under the minor one.
pub fn triaxial(specimens: &[[Real; 2]], cohesionless: bool) -> EResult<Strength> {
    let mut points = Vec::with_capacity(specimens.len());
    for [minor, major] in specimens {
        not_negative(*minor, "minor stress (Pa)")?;
        if finite(*major, "major stress (Pa)")? < *minor {
            return Err(invalid(
                "the major stress is under the minor one; give the total axial stress, not the deviator.",
            ));
        }
        points.push([(major + minor) / 2.0, (major - minor) / 2.0]);
    }
    let line = checked(fit(&points, cohesionless))?;
    if line.slope >= 1.0 {
        return Err(invalid(
            "no friction angle gives this slope; check the stresses.",
        ));
    }
    let friction_angle = math::asin(line.slope);
    Ok(Strength {
        cohesion: line.intercept / math::cos(friction_angle),
        friction_angle,
        fit: line.fit,
    })
}
