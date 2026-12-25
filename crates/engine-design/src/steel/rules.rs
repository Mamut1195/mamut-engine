//! What a code adds to the mechanics of a steel member, as data.
//!
//! A code fills one [`Rules`]. Every factor is written: none has a value of its own.
//!
//! Limits of walls are for a slenderness without units: width over thickness times
//! `√(f_y/E)`, and diameter over thickness times `f_y/E` in a round tube.
use super::strength::{Curve, Interaction, Safety};
use super::Flat;
use crate::{finite, invalid, positive};
use engine_core::{EResult, Real};

/// Curves, limits, and factors for the checks of a member.
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    /// Axial force in tension.
    pub tension: TensionRule,
    /// Axial force in compression.
    pub compression: AxialRule,
    /// Moment about both axes.
    pub bending: BendingRule,
    /// Shear along y and z, and uniform torsion.
    pub shear: ShearRule,
    /// Walls that buckle before they yield. Without it, a section that has them has no strength.
    pub effective: Option<EffectiveRule>,
    /// Conditions on the ratios of axial force and both moments to the strengths of the member.
    pub interaction: Vec<Interaction>,
    /// Factor of the elastic critical forces in the growth of the moments of a compressed
    /// member; `None` when the analysis already has it.
    pub amplification: Option<Real>,
    /// Factor of the yield stress in the check of each section under its own six forces; `None`
    /// leaves that check out.
    pub section: Option<Real>,
}

/// Factors of the strength in tension.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TensionRule {
    /// Of the yield stress on the whole area.
    pub yielding: Real,
    /// Of the ultimate stress on the net area.
    pub rupture: Real,
}

/// Strength in compression.
#[derive(Clone, Debug, PartialEq)]
pub struct AxialRule {
    /// For buckling about the strong axis, about the weak one, and with twist.
    pub curves: [Curve; 3],
    /// Factors.
    pub safety: Safety,
    /// Slenderness of the walls up to which the whole area works.
    pub limits: CompressionLimits,
}

/// Limits of the walls in uniform compression.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompressionLimits {
    /// Wall held at both ends.
    pub internal: Option<Real>,
    /// Wall held at one end.
    pub outstand: Option<Real>,
    /// Round tube.
    pub round: Option<Real>,
}

/// Strength in bending.
#[derive(Clone, Debug, PartialEq)]
pub struct BendingRule {
    /// Factors.
    pub safety: Safety,
    /// Limits of the walls.
    pub limits: BendingLimits,
    /// Whether the moment falls in a line between both limits of a wall. Otherwise it falls at
    /// once.
    pub gradual: bool,
    /// Share of the yield moment that is left at the elastic limit of a wall.
    pub elastic_share: Real,
    /// Largest plastic moment over the yield moment.
    pub shape_factor: Option<Real>,
    /// Lateral-torsional buckling, for bending about the strong axis.
    pub lateral: Lateral,
}

/// Limits of the walls in bending.
#[derive(Clone, Debug, PartialEq)]
pub struct BendingLimits {
    /// Wall held at both ends: rows `[ratio, plastic, elastic]`, in increasing order of the
    /// stress of its less compressed end over that of the other, −1 in a web in pure bending
    /// and 1 in uniform compression. Straight lines join them, constant outside.
    pub internal: Vec<[Real; 3]>,
    /// Wall held at one end, as `internal`.
    pub outstand: Vec<[Real; 3]>,
    /// Round tube: `[plastic, elastic]`.
    pub round: Option<[Real; 2]>,
}

/// How lateral-torsional buckling lowers the moment.
#[derive(Clone, Debug, PartialEq)]
pub enum Lateral {
    /// A curve of the slenderness `√(moment of the section/critical moment)`.
    Curve(Curve),
    /// A line in the length between lateral supports, from the plastic moment to a share of the
    /// yield one, and from there the critical moment. The factor of the diagram multiplies it
    /// all, up to the moment of the section.
    Line {
        /// Length up to which the plastic moment is reached, over `r√(E/f_y)`, with r the radius
        /// of gyration about the weak axis.
        plastic_length: Real,
        /// Share of the yield moment up to which buckling is elastic.
        elastic_share: Real,
    },
}

/// Strength in shear and torsion.
#[derive(Clone, Debug, PartialEq)]
pub struct ShearRule {
    /// Factors.
    pub safety: Safety,
    /// Buckling of the walls in shear.
    pub curve: Curve,
}

/// Effective width of slender walls.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectiveRule {
    /// Curve of a wall held at both ends.
    pub internal: Curve,
    /// Curve of a wall held at one end.
    pub outstand: Curve,
    /// Share that stays next to the most compressed end; see [`super::EffectiveWidth`].
    pub near_share: Real,
    /// In compression, whether the walls take the stress at which the member buckles.
    /// Otherwise they take the yield stress, and the effective area lowers the slenderness.
    pub at_buckling: bool,
}

impl Rules {
    /// Checks everything that does not depend on a profile.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` with the value that is out of range.
    pub fn check(&self) -> EResult<()> {
        positive(self.tension.yielding, "tension factor for yielding")?;
        positive(self.tension.rupture, "tension factor for rupture")?;
        let ordered = |rows: &[[Real; 3]], name: &str| -> EResult<()> {
            for row in rows {
                finite(row[0], name)?;
                limits(row[1], row[2], name)?;
            }
            if rows.windows(2).all(|w| w[0][0] < w[1][0]) {
                Ok(())
            } else {
                Err(invalid(format!(
                    "The stress ratios of the {name} have to increase."
                )))
            }
        };
        let bending = &self.bending;
        ordered(&bending.limits.internal, "bending limits of internal walls")?;
        ordered(&bending.limits.outstand, "bending limits of outstand walls")?;
        if let Some([plastic, elastic]) = bending.limits.round {
            limits(plastic, elastic, "bending limits of round tubes")?;
        }
        let axial = self.compression.limits;
        for limit in [axial.internal, axial.outstand, axial.round] {
            positive(limit.unwrap_or(1.0), "compression limit of a wall")?;
        }
        share(bending.elastic_share, "elastic share of the walls")?;
        if positive(bending.shape_factor.unwrap_or(1.0), "shape factor")? < 1.0 {
            return Err(invalid("The largest shape factor is at least 1."));
        }
        if let Lateral::Line {
            plastic_length,
            elastic_share,
        } = bending.lateral
        {
            positive(plastic_length, "plastic length")?;
            share(elastic_share, "elastic share of the lateral buckling")?;
        }
        let mut curves: Vec<_> = self.compression.curves.iter().collect();
        curves.push(&self.shear.curve);
        if let Lateral::Curve(curve) = &bending.lateral {
            curves.push(curve);
        }
        if let Some(rule) = &self.effective {
            curves.extend([&rule.internal, &rule.outstand]);
            if !(0.0..=1.0).contains(&rule.near_share) {
                return Err(invalid("near_share goes from 0 to 1."));
            }
        }
        for curve in curves {
            curve.reduction(1.0)?;
        }
        for safety in [self.compression.safety, bending.safety, self.shear.safety] {
            safety.checked()?;
        }
        if self.interaction.is_empty() {
            return Err(invalid(
                "The rules need at least one interaction condition.",
            ));
        }
        for condition in &self.interaction {
            let values = condition.coefficients.iter().chain(&condition.exponents);
            if values
                .chain(&condition.axial)
                .any(|v| v.is_nan() || *v < 0.0)
            {
                return Err(invalid(
                    "The values of an interaction condition cannot be negative.",
                ));
            }
        }
        positive(self.amplification.unwrap_or(1.0), "amplification factor")?;
        positive(self.section.unwrap_or(1.0), "section factor")?;
        Ok(())
    }
}

fn limits(plastic: Real, elastic: Real, name: &str) -> EResult<()> {
    if positive(plastic, name)? < positive(elastic, name)? {
        Ok(())
    } else {
        Err(invalid(format!(
            "The {name}: the plastic one has to be below the elastic one."
        )))
    }
}

fn share(value: Real, name: &str) -> EResult<()> {
    if positive(value, name)? <= 1.0 {
        Ok(())
    } else {
        Err(invalid(format!("The {name} is at most 1.")))
    }
}

fn absent(kind: &str) -> engine_core::EngineError {
    invalid(format!(
        "The rules have no limit for {kind}, and the profile has them."
    ))
}

impl CompressionLimits {
    /// Limit of a flat wall, or of a round tube without it.
    pub(super) fn of(&self, flat: Option<&Flat>) -> EResult<Real> {
        match flat {
            None => self.round.ok_or_else(|| absent("round tubes")),
            Some(flat) if flat.held == [true; 2] => {
                self.internal.ok_or_else(|| absent("internal walls"))
            }
            Some(_) => self.outstand.ok_or_else(|| absent("outstand walls")),
        }
    }
}

impl BendingLimits {
    /// `[plastic, elastic]` of a flat wall with a ratio of stresses, or of a round tube.
    pub(super) fn of(&self, flat: Option<&Flat>, ratio: Real) -> EResult<[Real; 2]> {
        let (rows, kind) = match flat {
            None => return self.round.ok_or_else(|| absent("round tubes")),
            Some(flat) if flat.held == [true; 2] => (&self.internal, "internal walls"),
            Some(_) => (&self.outstand, "outstand walls"),
        };
        let last = rows.last().ok_or_else(|| absent(kind))?;
        Ok(match rows.iter().position(|row| row[0] >= ratio) {
            None => [last[1], last[2]],
            Some(0) => [rows[0][1], rows[0][2]],
            Some(i) => {
                let (a, b) = (rows[i - 1], rows[i]);
                let t = (ratio - a[0]) / (b[0] - a[0]);
                [1, 2].map(|k| a[k] + t * (b[k] - a[k]))
            }
        })
    }
}
