//! Accidental torsion of a spectrum: the mass may not be where the model has it.
//!
//! The shear of each story along a direction, combined between modes, acts at a distance from
//! the centers of mass. What each floor adds to it gives a moment, a static load that turns
//! the building to either side, so its response adds to the combined one with the same sign as
//! each value. The greatest forces of the floors would add up to more than the base shear.
//! The modes stay those of the model. Derivation in `provenance/ENG-ANL-012.md`.

use super::residual::{self, Pattern};
use super::{invalid, SpectrumResults};
use crate::finite;
use crate::stories::Stories;
use engine_assembly::LinearSystem;
use engine_core::math;
use engine_core::{Dof, EResult, Real};
use engine_linalg::{LinAlgBackend, SymFactorization};
use engine_loads::seismic::{twist, TorsionAmplification};

/// Accidental torsion along one direction of a spectrum.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AccidentalTorsion {
    /// Distance from the center of mass to the force over the width of the floor across the
    /// direction, such as 0.05; zero asks for none. It acts on both sides.
    pub eccentricity: Real,
    /// Rule that increases it where the building already twists.
    pub amplification: Option<TorsionAmplification>,
}

/// Accidental torsion of a floor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FloorTorsion {
    /// What the floor adds to the greatest shear of the story above, along the direction, N.
    pub force: Real,
    /// Moment about Z with either sign, amplification included, N·m.
    pub torsion: Real,
    /// What multiplied the torsion.
    pub amplification: Real,
}

/// Moments of the floors of each direction, and the static response to them.
pub(super) struct Torsions {
    pub floors: Vec<Vec<FloorTorsion>>,
    pub patterns: Vec<Pattern>,
}

impl SpectrumResults {
    /// `torsions` has one entry per direction, or none. `modes` has the inertia force of each
    /// mode for a unit acceleration.
    pub(super) fn torsions<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        factor: &dyn SymFactorization,
        modes: &[Pattern],
        torsions: &[AccidentalTorsion],
        stories: &Stories,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Option<Torsions>> {
        if torsions.iter().all(|t| t.eccentricity == 0.0) {
            return Ok(None);
        }
        if torsions.len() != self.directions.len() {
            return Err(invalid("Declare one accidental torsion per direction."));
        }
        if stories.is_empty() || !stories.spatial() {
            return Err(invalid("The accidental torsion needs stories in D3."));
        }
        let map = system.dof_map();
        let mut floors = Vec::with_capacity(torsions.len());
        let mut forces = Vec::with_capacity(torsions.len());
        for (d, (torsion, result)) in torsions.iter().zip(&self.directions).enumerate() {
            check()?;
            finite(&[torsion.eccentricity])?;
            if !(0.0..=0.5).contains(&torsion.eccentricity) {
                return Err(invalid(
                    "The eccentricity is a share of the width of the floor, from 0 to 0.5.",
                ));
            }
            if let Some(rule) = torsion.amplification {
                rule.validate()?;
            }
            if torsion.eccentricity == 0.0 {
                floors.push(vec![]);
                forces.push(vec![0.0; map.len()]);
                continue;
            }
            let direction = result.unit_direction;
            if direction[2] != 0.0 {
                return Err(invalid(
                    "The accidental torsion needs horizontal directions.",
                ));
            }
            // Story shears of every unit pattern, combined as any other response.
            let all = modes.iter().chain(self.residuals.get(d));
            let parts = all
                .map(|p| stories.shears(map, &p.force, direction))
                .collect::<EResult<Vec<_>>>()?;
            let widths = stories.widths(map, direction)?;
            let masses = stories.masses(system, direction)?;
            let mut shears = Vec::with_capacity(widths.len());
            for story in 0..widths.len() {
                let (modes, residual) = parts.split_at(modes.len());
                let modes: Vec<_> = modes.iter().map(|p| p[story]).collect();
                let residual = residual.first().map_or(0.0, |p| p[story]);
                let row = self.sources[d].row(&modes, residual);
                shears.push(self.combiner.along(d, &row)?);
            }
            let steps = stories.steps(&shears).into_iter().zip(widths);
            let mut found: Vec<_> = steps
                .map(|(force, width)| FloorTorsion {
                    force,
                    torsion: force * torsion.eccentricity * width,
                    amplification: 1.0,
                })
                .collect();
            // Global forces of the floors: along the direction by their mass, or turning.
            let spread = |values: &[FloorTorsion], turning: bool| -> EResult<Vec<Real>> {
                let mut global = vec![0.0; map.len()];
                for (value, nodes) in values.iter().zip(&masses) {
                    let plan: Vec<_> = nodes.values().map(|(p, m)| ([p[0], p[1]], *m)).collect();
                    let total: Real = plan.iter().map(|(_, m)| m).sum();
                    let turns = twist(&plan, if turning { value.torsion } else { 0.0 });
                    for ((node, (_, mass)), turn) in nodes.iter().zip(turns) {
                        let along = if turning {
                            0.0
                        } else {
                            value.force * mass / total
                        };
                        for (dof, value) in [
                            (Dof::Ux, turn[0] + along * direction[0]),
                            (Dof::Uy, turn[1] + along * direction[1]),
                            (Dof::Rz, turn[5]),
                        ] {
                            if value != 0.0 {
                                global[map.global_index(*node, dof)?.0 as usize] += value;
                            }
                        }
                    }
                }
                finite(&global)?;
                Ok(global)
            };
            if let Some(rule) = torsion.amplification {
                let loads = vec![spread(&found, false)?, spread(&found, true)?];
                let solved = residual::solve(system, factor, loads, check)?;
                let solved = solved
                    .iter()
                    .map(|p| system.constraints().expand(&p.free))
                    .collect::<EResult<Vec<_>>>()?;
                for sign in [1.0, -1.0] {
                    let sum: Vec<_> = solved[0]
                        .iter()
                        .zip(&solved[1])
                        .map(|(force, turn)| force + sign * turn)
                        .collect();
                    let ratios = stories.twist_ratios(map, &sum, direction)?;
                    for (floor, ratio) in found.iter_mut().zip(ratios) {
                        floor.amplification = floor.amplification.max(rule.factor(ratio));
                    }
                }
                for floor in &mut found {
                    floor.torsion *= floor.amplification;
                }
            }
            forces.push(spread(&found, true)?);
            floors.push(found);
        }
        let patterns = residual::solve(system, factor, forces, check)?;
        Ok(Some(Torsions { floors, patterns }))
    }
}

impl Stories {
    /// Forces that move the part of a global `force` that acts on each floor sideways, by
    /// `eccentricity` times the width of the floor across the horizontal `direction`: moments
    /// about Z, positive when the force and the eccentricity are, shared by the masses as
    /// [`twist`] does.
    ///
    /// # Errors
    /// ENG-E-0010 without stories in D3, for a direction that is not horizontal, and for a node
    /// with mass above the lowest level that is in no story or in two.
    pub fn eccentric<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        force: &[Real],
        direction: [Real; 3],
        eccentricity: Real,
    ) -> EResult<Vec<Real>> {
        finite(&direction)?;
        finite(&[eccentricity])?;
        let norm = math::hypot(direction[0], direction[1]);
        if self.is_empty() || !self.spatial() || direction[2] != 0.0 || norm == 0.0 {
            return Err(invalid(
                "The eccentricity of a lateral pattern needs stories in D3 and a horizontal direction.",
            ));
        }
        let map = system.dof_map();
        let unit = direction.map(|d| d / norm);
        let floors = self.steps(&self.shears(map, force, unit)?);
        let widths = self.widths(map, unit)?;
        let mut global = vec![0.0; map.len()];
        for ((floor, width), nodes) in floors.iter().zip(widths).zip(self.masses(system, unit)?) {
            let plan: Vec<_> = nodes.values().map(|(p, m)| ([p[0], p[1]], *m)).collect();
            for (node, turn) in nodes.keys().zip(twist(&plan, floor * eccentricity * width)) {
                for (dof, value) in [(Dof::Ux, turn[0]), (Dof::Uy, turn[1]), (Dof::Rz, turn[5])] {
                    if value != 0.0 {
                        global[map.global_index(*node, dof)?.0 as usize] += value;
                    }
                }
            }
        }
        finite(&global)?;
        Ok(global)
    }
}
