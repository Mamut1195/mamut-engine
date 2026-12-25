//! A stretch of a steel member against the forces of its places.
use super::design::{SectionStrength, Strengths};
use super::plastic::Shear;
use super::strength::{amplification, interaction};
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

/// Shear below this part of the strength along the other axis is what rounding leaves.
const ROUNDING: Real = 1e-6;

/// Forces that act together in one place.
#[derive(Clone, Copy, Debug)]
pub struct Demand<'a> {
    /// Rows `[N, My, Mz]`, tension positive. Those of a spectrum are several.
    pub rows: &'a [[Real; 3]],
    /// `[Vy, Vz, T]` that can act with any of them.
    pub shear: [Real; 3],
}

/// What a member is compared with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Check {
    /// Tension alone.
    Tension,
    /// Compression alone.
    Compression,
    /// Moment about the strong axis alone.
    StrongBending,
    /// Moment about the weak axis alone.
    WeakBending,
    /// Shear along y.
    ShearY,
    /// Shear along z.
    ShearZ,
    /// Uniform torsion.
    Torsion,
    /// Axial force and moments of the stretch, by the conditions of the rules.
    Interaction,
    /// The six forces of one place on its section.
    Section,
}

/// Where a check is worst.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finding {
    /// What is compared.
    pub check: Check,
    /// Demand over strength: up to 1 it resists.
    pub utilization: Real,
    /// Place and row in the demands.
    pub at: [usize; 2],
    /// Force or moment and its strength, for a check of one force.
    pub force: Option<[Real; 2]>,
    /// Ratios of axial force and moments about the strong and the weak axis that the
    /// interaction takes, the moments with their growth.
    pub ratios: Option<[Real; 3]>,
}

fn slender(what: &str) -> EngineError {
    EngineError::new(
        "ENG-E-0007",
        format!("A wall of the profile is slender in {what} and the rules have no effective_width: give it, or another profile."),
    )
}

impl SectionStrength<'_> {
    /// Compares a stretch with the forces of all its places in one case, and returns each check
    /// where it is worst.
    ///
    /// The interaction takes the largest ratios of the stretch, as the buckling of a member
    /// depends on all of it: each row adds to its own what the largest of its place lacks to be
    /// the largest of the stretch. `growth` are the factors that turn the diagrams about the
    /// strong and the weak axis into uniform ones; 1 is on the safe side.
    ///
    /// # Errors
    /// `ENG-E-0007` when a wall is slender and the rules do not cover it, `ENG-E-0010` when no
    /// wall carries a shear, and those of the interaction.
    pub fn compare(
        &self,
        strengths: &Strengths,
        demands: &[Demand<'_>],
        growth: [Real; 2],
    ) -> EResult<Vec<Finding>> {
        self.compare_beyond(strengths, demands, growth, None)
    }

    /// As [`Self::compare`], when another case already has a [`Check::Section`] of `known`: the
    /// one of this case is left out if it cannot be larger, which saves most of the work.
    ///
    /// # Errors
    /// Those of [`Self::compare`].
    pub fn compare_beyond(
        &self,
        strengths: &Strengths,
        demands: &[Demand<'_>],
        growth: [Real; 2],
        known: Option<Real>,
    ) -> EResult<Vec<Finding>> {
        let mut worst: Vec<Finding> = Vec::new();
        let mut ratios = Vec::with_capacity(demands.len());
        for (i, demand) in demands.iter().enumerate() {
            let mut rows = Vec::with_capacity(demand.rows.len());
            for (j, row) in demand.rows.iter().enumerate() {
                rows.push(self.alone(strengths, *row, [i, j], &mut worst)?);
            }
            ratios.push(rows);
            self.across(demand.shear, [i, 0], &mut worst)?;
        }
        self.join(strengths, &ratios, growth, &mut worst)?;
        self.sections(strengths, demands, &ratios, known, &mut worst)?;
        worst.sort_by_key(|f| f.check);
        Ok(worst)
    }

    /// Ratios `[compression, tension, strong, weak]` of one row, and its checks of one force.
    fn alone(
        &self,
        strengths: &Strengths,
        [axial, my, mz]: [Real; 3],
        at: [usize; 2],
        worst: &mut Vec<Finding>,
    ) -> EResult<[Real; 4]> {
        let [strong, weak] = self.bar.properties.turned_moments([my, mz]);
        let mut found = [0.0; 4];
        let side = |v: Real| usize::from(v < 0.0);
        let mut add = |k: usize, check, force: Real, most: Option<Real>, what: &str| {
            finite(force, "force")?;
            if force == 0.0 {
                return Ok(());
            }
            let most = most.ok_or_else(|| slender(what))?;
            found[k] = force.abs() / most;
            keep(worst, Finding::of(check, at, force, most));
            Ok::<_, EngineError>(())
        };
        if axial < 0.0 {
            let most = strengths.compression.map(|s| s.strength);
            add(0, Check::Compression, axial, most, "compression")?;
        } else {
            add(1, Check::Tension, axial, Some(strengths.tension), "")?;
        }
        // A moment that rounding leaves needs no strength.
        let small = |moment: Real, axis: usize| {
            let p = &self.bar.properties;
            moment.abs() <= 1e-12 * self.bar.yield_stress * p.elastic[axis][0]
        };
        if !small(strong, 0) {
            let most = strengths.strong[side(strong)].map(|s| s.strength);
            add(
                2,
                Check::StrongBending,
                strong,
                most,
                "bending about the strong axis",
            )?;
        }
        if !small(weak, 1) {
            let most = strengths.weak[side(weak)];
            add(
                3,
                Check::WeakBending,
                weak,
                most,
                "bending about the weak axis",
            )?;
        }
        Ok(found)
    }

    /// Checks of the shears and the torsion.
    fn across(&self, shear: [Real; 3], at: [usize; 2], worst: &mut Vec<Finding>) -> EResult<()> {
        let largest = self.shear[..2].iter().flatten();
        let largest = largest.fold(0.0, |m: Real, s| m.max(s.strength));
        let checks = [Check::ShearY, Check::ShearZ, Check::Torsion];
        for (k, (force, check)) in shear.into_iter().zip(checks).enumerate() {
            finite(force, "shear or torsion")?;
            match self.shear[k] {
                _ if force == 0.0 => {}
                Some(most) => keep(worst, Finding::of(check, at, force, most.strength)),
                None if force.abs() <= ROUNDING * largest => {}
                None => {
                    let axis = ["y", "z"][k];
                    return Err(invalid(format!(
                        "No wall of the profile carries the shear along {axis}, {force:.4e} N."
                    )));
                }
            }
        }
        Ok(())
    }

    /// The conditions of the rules on the largest ratios of the stretch.
    fn join(
        &self,
        strengths: &Strengths,
        ratios: &[Vec<[Real; 4]>],
        growth: [Real; 2],
        worst: &mut Vec<Finding>,
    ) -> EResult<()> {
        let most = |rows: &[[Real; 4]]| {
            let zero = [0.0; 4];
            rows.iter()
                .fold(zero, |m, r| [0, 1, 2, 3].map(|k| r[k].max(m[k])))
        };
        let places: Vec<_> = ratios.iter().map(|rows| most(rows)).collect();
        let all = most(&places);
        let moved = self.pressed.map_or([0.0; 2], |(_, moved)| moved);
        let compression = strengths.compression.map_or(0.0, |s| s.strength);
        // Places of one case that join in the same sum are told by their own forces.
        let rows = |(i, rows): (usize, &'_ Vec<[Real; 4]>)| {
            let rows = rows.iter().enumerate();
            rows.map(move |(j, row)| (row.iter().sum::<Real>(), [i, j]))
                .collect::<Vec<_>>()
        };
        let mut order: Vec<_> = ratios.iter().enumerate().flat_map(rows).collect();
        order.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, [i, j]) in order {
            let row = &ratios[i][j];
            let own = [0, 1, 2, 3].map(|k| row[k] + all[k] - places[i][k]);
            let mut moments = [own[2], own[3]];
            let mut take = |ratios: [Real; 3]| -> EResult<()> {
                let sum = interaction(ratios, &self.rules.interaction)?;
                keep(
                    worst,
                    Finding {
                        check: Check::Interaction,
                        utilization: sum,
                        at: [i, j],
                        force: None,
                        ratios: Some(ratios),
                    },
                );
                Ok(())
            };
            if row[1] > 0.0 || own[0] == 0.0 {
                take([row[1], moments[0], moments[1]])?;
            }
            if own[0] == 0.0 {
                continue;
            }
            let force = own[0] * compression;
            // The effective centroid leaves the axial force with an arm.
            let least = [
                strengths.strong.map(|s| s.map(|s| s.strength)),
                strengths.weak,
            ];
            for (k, sides) in least.into_iter().enumerate() {
                if moved[k].abs() * self.bar.properties.gross.area > 0.0 {
                    let most = sides.into_iter().flatten().fold(Real::INFINITY, Real::min);
                    moments[k] += force * moved[k].abs() / most;
                }
            }
            let mut buckled = None;
            if let Some(factor) = self.rules.amplification {
                for k in 0..2 {
                    positive(growth[k], "factor of an equivalent moment")?;
                    let Some(critical) = strengths.critical.axial[k] else {
                        continue;
                    };
                    let critical = factor * critical;
                    if force >= critical {
                        buckled = Some(force / critical);
                    } else {
                        moments[k] *= amplification(growth[k], force, critical)?.max(1.0);
                    }
                }
            }
            let ratios = [own[0], moments[0], moments[1]];
            match buckled {
                // Past the elastic buckling load the moments grow without limit.
                Some(ratio) => keep(
                    worst,
                    Finding {
                        check: Check::Interaction,
                        utilization: ratio.max(own[0]) + moments[0] + moments[1],
                        at: [i, j],
                        force: None,
                        ratios: Some(ratios),
                    },
                ),
                None => take(ratios)?,
            }
        }
        Ok(())
    }

    /// The six forces of each place on its section: on the plastic surface if its walls let it,
    /// and otherwise the sum of the ratios to the strengths without buckling of the member.
    fn sections(
        &self,
        strengths: &Strengths,
        demands: &[Demand<'_>],
        ratios: &[Vec<[Real; 4]>],
        known: Option<Real>,
        worst: &mut Vec<Finding>,
    ) -> EResult<()> {
        let Some(factor) = self.rules.section else {
            return Ok(());
        };
        let p = &self.bar.properties;
        // Upper bounds first: the surface is only solved where it can be the worst.
        let mut bounds = Vec::new();
        let mut best: Option<Finding> = None;
        for (i, demand) in demands.iter().enumerate() {
            for (j, row) in demand.rows.iter().enumerate() {
                let [strong, weak] = p.turned_moments([row[1], row[2]]);
                let [vy, vz, torsion] = demand.shear;
                let surface = self.surface.as_ref();
                match surface.filter(|s| s.pressed || ratios[i][j][0] <= ROUNDING) {
                    Some(surface) => {
                        let forces = [row[0], strong, weak, vy, vz, torsion];
                        let sum: Real = forces
                            .iter()
                            .zip(&surface.alone)
                            .filter(|(force, _)| **force != 0.0)
                            .map(|(force, most)| force.abs() / most)
                            .sum();
                        bounds.push((sum, [i, j]));
                    }
                    None => {
                        let sum = self.elastic_sum(strengths, *row, demand.shear) / factor;
                        if best.is_none_or(|b| sum > b.utilization) {
                            best = Some(Finding::sum(sum, [i, j]));
                        }
                    }
                }
            }
        }
        bounds.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (bound, [i, j]) in bounds {
            // The shear fields of the bound come from a repetition that stops a little early.
            let most = [known, best.map(|b| b.utilization)];
            if most.iter().flatten().any(|most| bound * 1.02 <= *most) {
                break;
            }
            let Some(surface) = &self.surface else { break };
            let [y, z, torsion] = demands[i].shear;
            let shear = |k: usize, v: Real| {
                // Rounding along an axis without walls is not a shear.
                if v.abs() <= ROUNDING * surface.alone[3].max(surface.alone[4])
                    && self.shear[k].is_none()
                {
                    0.0
                } else {
                    v
                }
            };
            let shear = Shear {
                y: shear(0, y),
                z: shear(1, z),
                torsion,
            };
            let sum = surface.section.utilization(demands[i].rows[j], shear)?;
            if best.is_none_or(|b| sum > b.utilization) {
                best = Some(Finding::sum(sum, [i, j]));
            }
        }
        if let Some(best) = best {
            keep(worst, best);
        }
        Ok(())
    }

    /// Sum of the ratios to the nominal strengths of the section, with that of the shears apart
    /// as in von Mises: on the safe side of any section.
    fn elastic_sum(&self, strengths: &Strengths, row: [Real; 3], shear: [Real; 3]) -> Real {
        let p = &self.bar.properties;
        let push = (-row[0]).max(0.0);
        let (area, moved) = match self.pressed {
            Some(pressed) if push > 0.0 => pressed,
            _ => (p.gross.area, [0.0; 2]),
        };
        let mut sum = row[0].abs() / (area * self.bar.yield_stress);
        let turned = p.turned_moments([row[1], row[2]]);
        for (axis, moment) in turned.into_iter().enumerate() {
            let [a, b] = self.base[axis].map(|side| side.0);
            let moment = moment.abs() + push * moved[axis].abs();
            // Without a strength the check of the moment alone already failed.
            if a.min(b) > 0.0 {
                sum += moment / a.min(b);
            }
        }
        let across = shear.iter().zip(&strengths.shear);
        let across = across.filter_map(|(v, s)| s.map(|s| v.abs() / s.strength));
        math::hypot(sum, across.sum())
    }
}

impl Finding {
    fn of(check: Check, at: [usize; 2], force: Real, most: Real) -> Self {
        Self {
            check,
            utilization: force.abs() / most,
            at,
            force: Some([force, most]),
            ratios: None,
        }
    }

    fn sum(utilization: Real, at: [usize; 2]) -> Self {
        Self {
            check: Check::Section,
            utilization,
            at,
            force: None,
            ratios: None,
        }
    }
}

/// Keeps the largest of each check, and the first one if another only passes it by rounding.
fn keep(worst: &mut Vec<Finding>, found: Finding) {
    match worst.iter_mut().find(|w| w.check == found.check) {
        Some(known) if found.utilization <= known.utilization * (1.0 + 1e-12) => {}
        Some(known) => *known = found,
        None => worst.push(found),
    }
}
