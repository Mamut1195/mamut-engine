//! Mean strains of a cracked zone: between those of a crack and those of whole concrete.
//!
//! Between two cracks the concrete still takes tension, so a member bends less than its
//! cracked sections. The mean is an interpolation of the two states, with shares from the
//! stress that cracks the section. Shrinkage is a free strain of the concrete that the bars
//! hold back, which bends a section with more steel on one side.
use super::parts::Section;
use super::service::solve;
use crate::{finite, invalid, positive};
use engine_core::{EResult, EngineError, Real};

/// How the concrete between cracks and its shrinkage change the strains.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stiffening {
    /// Tension that cracks the concrete, Pa.
    pub tensile_strength: Real,
    /// Share of the help between cracks that stays, 0 to 1; long or repeated loads lower it.
    pub persistence: Real,
    /// Strain that the concrete would shorten without bars, positive.
    pub shrinkage: Real,
}

/// Mean strains of a section and how cracked it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeanState {
    /// Strain at the origin, κy, and κz, 1/m: `ε = ε0 + κy z − κz y`.
    pub strains: [Real; 3],
    /// Share of the cracked state, from 0, without cracks, to 1.
    pub cracked: Real,
}

impl Stiffening {
    /// Checks that the values are in range.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` when they are not.
    pub fn check(&self) -> EResult<()> {
        positive(self.tensile_strength, "tensile strength (Pa)")?;
        if !(0.0..=1.0).contains(&finite(self.persistence, "persistence")?) {
            return Err(invalid("The persistence goes from 0 to 1."));
        }
        if finite(self.shrinkage, "shrinkage strain")? < 0.0 {
            return Err(invalid("The shrinkage strain cannot be negative."));
        }
        Ok(())
    }
}

impl Section {
    /// Mean strains under service forces `[axial, My, Mz]`.
    ///
    /// Build the section with [`super::Concrete::linear`] and [`super::Steel::linear`]. With a
    /// modulus of the concrete reduced by creep, the strains are those of a long load. The
    /// stress that cracks counts the forces but not the shrinkage.
    ///
    /// # Errors
    /// As [`Self::service_state`], and `ENG-E-0010` for values of `stiffening` out of range.
    pub fn mean_state(&self, force: [Real; 3], stiffening: &Stiffening) -> EResult<MeanState> {
        stiffening.check()?;
        for value in force {
            finite(value, "force")?;
        }
        // Concrete that shrinks and bars that do not are like whole concrete with bars that
        // push: strains measured from the free concrete, less the shrinkage at the end.
        let mut total = force;
        for placed in &self.bars {
            let bar = placed.bar;
            let push = self.steels[placed.steel].tangent(0.0) * bar.area * stiffening.shrinkage;
            total[0] += push;
            total[1] += push * bar.z;
            total[2] -= push * bar.y;
        }
        let (whole, _) = self.whole_state(total)?;
        let (_, tension) = self.whole_state(force)?;
        let ratio = stiffening.tensile_strength / tension;
        let cracked = if tension > stiffening.tensile_strength {
            1.0 - stiffening.persistence * ratio * ratio
        } else {
            0.0
        };
        let mut strains = whole;
        if cracked > 0.0 {
            let state = self.service_state(total)?.strains;
            strains = [0, 1, 2].map(|i| whole[i] + cracked * (state[i] - whole[i]));
        }
        strains[0] -= stiffening.shrinkage;
        Ok(MeanState { strains, cracked })
    }

    /// Strains of the section without cracks and the largest tension of its concrete, Pa.
    fn whole_state(&self, force: [Real; 3]) -> EResult<([Real; 3], Real)> {
        if self.zones.iter().any(|(_, c)| c.as_block().is_some()) {
            return Err(invalid(
                "A stress block only gives strength: a service state needs a curve.",
            ));
        }
        let modulus = |zone: usize| self.zones[zone].1.tangent(0.0);
        let mut k = [[0.0; 3]; 3];
        // Adds a part from its area, first moments of y and z, and second moments.
        let mut add = |e: Real, [a, y, z, yy, zz, yz]: [Real; 6]| {
            let part = [[a, z, -y], [z, zz, -yz], [-y, -yz, yy]];
            for i in 0..3 {
                for j in 0..3 {
                    k[i][j] += e * part[i][j];
                }
            }
        };
        for (i, (shape, _)) in self.zones.iter().enumerate() {
            let p = shape.properties();
            let ([y, z], a) = (p.centroid, p.area);
            // A region takes the place of the concrete of the outline.
            let e = modulus(i) - if i > 0 { modulus(0) } else { 0.0 };
            let second = [p.iz + a * y * y, p.iy + a * z * z, p.iyz + a * y * z];
            add(e, [a, a * y, a * z, second[0], second[1], second[2]]);
        }
        for placed in &self.bars {
            let (bar, e) = (placed.bar, self.steels[placed.steel].tangent(0.0));
            let ([a, y, z], e) = ([bar.area, bar.y, bar.z], e - modulus(placed.zone));
            add(e, [a, a * y, a * z, a * y * y, a * z * z, a * y * z]);
        }
        let p = self.shape().properties();
        let size = engine_core::math::sqrt((p.iy + p.iz) / p.area);
        let strains = solve(k, force, size).ok_or_else(|| {
            EngineError::new("ENG-E-0007", "The section without cracks has no stiffness.")
        })?;
        let stress = |[y, z]: [Real; 2], zone: usize| {
            modulus(zone) * (strains[0] + strains[1] * z - strains[2] * y)
        };
        let tension = if self.zones.len() == 1 {
            let corners = self.shape().edges().map(|(p, _)| stress(p, 0));
            corners.fold(0.0, Real::max)
        } else {
            let corners = self.corners(size).into_iter().map(|(p, i)| stress(p, i));
            corners.fold(0.0, Real::max)
        };
        Ok((strains, tension))
    }
}
