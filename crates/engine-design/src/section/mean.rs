//! Mean strains of a cracked zone: between those of a crack and those of whole concrete.
//!
//! Between two cracks the concrete still takes tension, so a member bends less than its
//! cracked sections. The mean is an interpolation of the two states, with shares from the
//! stress that cracks the section. Shrinkage is a free strain of the concrete that the bars
//! hold back, which bends a section with more steel on one side.
use super::joined::strain;
use super::parts::{Placed, Section};
use super::service::{solve, ServiceState};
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

    /// Share of the cracked state for the tension that the concrete would have without cracks.
    pub fn cracked(&self, tension: Real) -> Real {
        let ratio = self.tensile_strength / tension;
        if tension > self.tensile_strength {
            1.0 - self.persistence * ratio * ratio
        } else {
            0.0
        }
    }
}

impl Section {
    /// Mean strains under service forces `[axial, My, Mz]`.
    ///
    /// Build the section with [`super::Concrete::linear`], and with [`super::Steel::linear`] or a
    /// curve that yields. With a
    /// modulus of the concrete reduced by creep, the strains are those of a long load. The
    /// stress that cracks counts the forces but not the shrinkage.
    ///
    /// # Errors
    /// As [`Self::service_state`], and `ENG-E-0010` for values of `stiffening` out of range.
    pub fn mean_state(&self, force: [Real; 3], stiffening: &Stiffening) -> EResult<MeanState> {
        stiffening.check()?;
        let cracked = stiffening.cracked(self.whole_tension(force)?);
        self.mean_state_with(force, stiffening, cracked)
    }

    /// Largest tension of the concrete without cracks under some forces, Pa.
    ///
    /// # Errors
    /// As [`Self::mean_state`].
    pub fn whole_tension(&self, force: [Real; 3]) -> EResult<Real> {
        for value in force {
            finite(value, "force")?;
        }
        Ok(self.whole_state(force)?.1)
    }

    /// [`Self::mean_state`] with a `cracked` share that is already known: that of a larger
    /// load before, whose cracks stay.
    ///
    /// # Errors
    /// As [`Self::mean_state`], and `ENG-E-0010` for a share out of 0 to 1.
    pub fn mean_state_with(
        &self,
        force: [Real; 3],
        stiffening: &Stiffening,
        cracked: Real,
    ) -> EResult<MeanState> {
        stiffening.check()?;
        for value in force {
            finite(value, "force")?;
        }
        if !(0.0..=1.0).contains(&finite(cracked, "cracked share")?) {
            return Err(invalid("The cracked share goes from 0 to 1."));
        }
        // Strains are measured from the concrete that shrinks free, where the bars are already
        // shorter than the concrete by all of it.
        let shrunk;
        let section = if stiffening.shrinkage > 0.0 {
            shrunk = self.shrunk(stiffening.shrinkage);
            &shrunk
        } else {
            self
        };
        let (mut strains, _) = section.whole_state(force)?;
        if cracked > 0.0 {
            let state = section.service_state(force)?.strains;
            strains = [0, 1, 2].map(|i| strains[i] + cracked * (state[i] - strains[i]));
        }
        strains[0] -= stiffening.shrinkage;
        Ok(MeanState { strains, cracked })
    }

    /// The section with its steel compressed by a strain.
    fn shrunk(&self, strain: Real) -> Self {
        let mut own = self.clone();
        for placed in &mut own.bars {
            placed.initial -= strain;
        }
        for part in own.joined.iter_mut().filter(|part| part.steel) {
            part.initial[0] -= strain;
        }
        own
    }

    /// Part of the straight start of their curves that the bars use in a state, over one when
    /// some bar yields. Infinite with profiles, whose curves it does not follow.
    pub fn elastic_use(&self, state: &ServiceState) -> Real {
        if self.joined.iter().any(|part| part.steel) {
            return Real::INFINITY;
        }
        let bars = self.bars.iter().zip(&state.bars);
        let used = bars.filter(|(placed, _)| placed.fixed.is_none());
        used.fold(0.0, |most: Real, (placed, [strain, _])| {
            let limit = self.steels[placed.steel].straight();
            most.max((strain + placed.initial).abs() / limit)
        })
    }

    /// Strains of the section without cracks and the largest tension of its concrete, Pa.
    fn whole_state(&self, mut force: [Real; 3]) -> EResult<([Real; 3], Real)> {
        let mut curves = self.zones.iter().map(|(_, c)| c);
        if curves.any(|c| c.as_block().is_some())
            || self
                .joined
                .iter()
                .any(|part| part.curve().as_block().is_some())
        {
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
            let (bar, e) = (placed.bar, self.elastic(placed));
            let [a, y, z] = [bar.area, bar.y, bar.z];
            // What the bar pushes, and the concrete around it no longer, before any strain.
            let (concrete, cast) = self.around(placed);
            let own = placed.fixed.unwrap_or(e * placed.initial);
            let push = (own - concrete.tangent(0.0) * cast) * a;
            force = [force[0] - push, force[1] - push * z, force[2] + push * y];
            let e = e - concrete.tangent(0.0);
            add(e, [a, a * y, a * z, a * y * y, a * z * z, a * y * z]);
        }
        for part in &self.joined {
            let p = part.shape().properties();
            let ([y, z], a) = (p.centroid, p.area);
            let second = [p.iz + a * y * y, p.iy + a * z * z, p.iyz + a * y * z];
            let taken = part.within.map_or(0.0, modulus);
            let own = part.curve().tangent(0.0);
            add(
                own - taken,
                [a, a * y, a * z, second[0], second[1], second[2]],
            );
            let [e0, ky, kz] = part.initial;
            let push = [
                a * (e0 + ky * z - kz * y),
                e0 * a * z + ky * second[1] - kz * second[2],
                -e0 * a * y - ky * second[2] + kz * second[0],
            ];
            force = [0, 1, 2].map(|i| force[i] - own * push[i]);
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
        let later = self.joined.iter().filter(|part| !part.steel).map(|part| {
            let own = [0, 1, 2].map(|i| strains[i] + part.initial[i]);
            let most = part.shape().edges().map(|(p, _)| strain(own, p));
            part.curve().tangent(0.0) * most.fold(0.0, Real::max)
        });
        Ok((strains, later.fold(tension, Real::max)))
    }

    /// Modulus of a bar for a small strain of the section; none without bond.
    fn elastic(&self, placed: &Placed) -> Real {
        match placed.fixed {
            Some(_) => 0.0,
            None => self.steels[placed.steel].tangent(0.0),
        }
    }
}
