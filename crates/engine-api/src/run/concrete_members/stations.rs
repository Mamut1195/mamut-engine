//! Every station of `concrete_design.members`, for the diagrams of strength along a member and
//! for where its bars can end.
//!
//! The worst place of a check says if a member resists. Here is what each place asks and what
//! it resists there, with the axial force of each case, so that nobody has to interpolate the
//! interaction curves. See `provenance/ENG-SEC-005.md`.
use super::cuts::{Cuts, Sections};
use super::*;
use crate::concrete_members::Stations;
use crate::concrete_sections::{Choice, Input};
use engine_core::math;
use engine_design::section::SectionStrength;

/// Smallest part of the area of a group that still counts as a bar.
const NONE: f64 = 1e-9;
/// Part of an area under which two of them are the same.
const SAME: f64 = 1e-6;
/// Most sections that the search of an area builds.
const MOST_STEPS: usize = 100;

pub(super) struct Along<'a> {
    pub options: &'a Options,
    pub asked: Asked<'a>,
    pub wanted: &'a Stations,
    pub sections: &'a Sections<'a>,
    pub cuts: &'a Cuts<'a>,
    pub chosen: &'a Chosen,
}

impl Along<'_> {
    /// A record per place, in the order of the cases and along the member.
    pub fn records(
        &self,
        part: &str,
        demands: &Demands<'_>,
        cancel: &CancelToken,
    ) -> Result<Vec<Value>, Failure> {
        let mut all = Vec::with_capacity(demands.strength.len());
        for f in &demands.strength {
            cancel.check()?;
            let at = blamed(part, &self.asked, f);
            all.push(self.record(f).map_err(at)?);
        }
        Ok(all)
    }

    fn record(&self, f: &Forces<'_>) -> Result<Value, EngineError> {
        let own = self.sections.at(self.cuts, f)?;
        let parts = own.as_deref().unwrap_or(&self.chosen.parts);
        let input = self.asked.section;
        let mut record = place(f);
        match f.beside {
            Beside::Before => record["beside"] = json!("before"),
            Beside::After => record["beside"] = json!("after"),
            Beside::Same => {}
        }
        if let Some(shear) = &parts.shear {
            let used = shear.usage(f.shear, f.torsion)?;
            let mut found = json!({"shear": f.shear, "torsion": f.torsion,
                "longitudinal": used.longitudinal,
                "resisted": [shear.strength(0)?, shear.strength(1)?]});
            if shear.has_webs() {
                found["stirrups"] = json!(used.stirrups);
                found["struts"] = json!(used.struts);
            }
            if let Some(share) = shear.plain_usage(f.shear, f.torsion) {
                found["plain"] = json!(share);
            }
            record["shear"] = found;
        }
        let Some(strength) = &parts.strength else {
            return Ok(record);
        };
        let mut rows = Vec::with_capacity(f.bending.len());
        for row in &f.bending {
            rows.push(pulled(&self.asked, parts, f, *row)?);
        }
        let (mut together, mut apart) = <(Worst, Worst)>::default();
        for force in &rows {
            let share = strength.utilization(*force)?;
            together.add(share, || json!({"utilization": share, "force": force}));
            let found = constant_axial(input, strength, *force)?;
            // Without strength to its axial force there is no share, and nothing is worse.
            let share = found["utilization"].as_f64().unwrap_or(f64::INFINITY);
            apart.add(share, || found);
        }
        if let Some((_, worst)) = together.0 {
            record["utilization"] = worst["utilization"].clone();
            record["force"] = worst["force"].clone();
        }
        apart.write(&mut record, "constant_axial");
        record["moments"] = json!(moments(strength, &rows)?);
        if self.wanted.bar_stress {
            record["bar_stress"] = self.stress(strength, &rows, f.tendons.len())?;
        }
        if self.wanted.required_steel {
            record["required_steel"] = json!(self.steel(f, &rows)?);
        }
        Ok(record)
    }

    /// Largest and least stress and strain of the bars under the forces, with the curves of
    /// strength; null when the section does not resist them.
    fn stress(
        &self,
        strength: &SectionStrength,
        rows: &[[f64; 3]],
        tendons: usize,
    ) -> Result<Value, EngineError> {
        let mut found = [[0.0_f64; 2]; 2];
        for force in rows {
            let state = match strength.section().service_state(*force) {
                Ok(state) => state,
                Err(error) if error.code == "ENG-E-0007" => return Ok(Value::Null),
                Err(error) => return Err(error),
            };
            // The tendons are the last bars.
            let own = state.bars.len() - tendons;
            for bar in &state.bars[..own] {
                for (range, value) in found.iter_mut().zip(bar) {
                    *range = [range[0].min(*value), range[1].max(*value)];
                }
            }
        }
        let [strain, stress] = found;
        Ok(json!({"strain": strain, "stress": stress}))
    }

    /// Least area of each group with which the section resists, the others as they are here.
    fn steel(&self, f: &Forces<'_>, rows: &[[f64; 3]]) -> Result<Vec<Value>, EngineError> {
        let input = self.asked.section;
        let shares = self.cuts.shares(input.groups(), f);
        let strands: Vec<_> = f.tendons.iter().map(|t| t.strand.clone()).collect();
        let mut choice = Choice {
            shares: shares.clone(),
            ..self.chosen.choice.clone()
        };
        let mut all = Vec::with_capacity(shares.len());
        for (group, &own) in shares.iter().enumerate() {
            let option = choice.bars.get(group).copied().unwrap_or(0);
            let whole = input.bar_area(group, option)?;
            // More than its use over 1, positive when the section resists less than it should.
            let mut lacks = |share: f64| {
                choice.shares[group] = share;
                let built = self.options.build_with(input, &choice, &strands)?;
                let strength = built.strength.as_ref();
                let strength = strength.ok_or_else(|| {
                    EngineError::new("ENG-E-0012", "A section lost its strength.")
                })?;
                let mut most = -1.0_f64;
                for force in rows {
                    let used = match strength.utilization(*force) {
                        Ok(used) => used,
                        Err(error) if error.code == "ENG-E-0007" => f64::MAX,
                        Err(error) => return Err(error),
                    };
                    most = most.max(used - 1.0);
                }
                Ok(most)
            };
            let largest = input.gross_area()? / whole;
            let share = least_share(own, largest, &mut lacks)?;
            choice.shares[group] = own;
            all.push(json!({"group": group, "area": share.map(|s| s * whole),
                "provided": own * whole}));
        }
        Ok(all)
    }
}

/// Least share of a group with which `lacks` is not positive, up to the largest one.
fn least_share(
    own: f64,
    largest: f64,
    lacks: &mut impl FnMut(f64) -> Result<f64, EngineError>,
) -> Result<Option<f64>, EngineError> {
    let mut low = (NONE, lacks(NONE)?);
    if low.1 <= 0.0 {
        return Ok(Some(0.0));
    }
    let mut share = if own > NONE { own } else { 1.0 };
    let mut high = loop {
        let left = lacks(share)?;
        if left <= 0.0 {
            break (share, left);
        }
        low = (share, left);
        if share >= largest {
            return Ok(None);
        }
        share = (2.0 * share).min(largest);
    };
    for step in 0..MOST_STEPS {
        if high.0 - low.0 <= SAME * high.0 {
            break;
        }
        // A straight line between both ends, and half the way in every third step.
        let line = (low.0 * -high.1 + high.0 * low.1) / (low.1 - high.1);
        let margin = 0.01 * (high.0 - low.0);
        let next = if step % 3 == 2 || !line.is_finite() {
            0.5 * (low.0 + high.0)
        } else {
            line.clamp(low.0 + margin, high.0 - margin)
        };
        let left = lacks(next)?;
        if left <= 0.0 {
            high = (next, left);
        } else {
            low = (next, left);
        }
    }
    Ok(Some(high.0))
}

/// Least moments that the section resists about y and about z, negative and positive, with the
/// axial force of any row; null when it does not resist one of them.
fn moments(
    strength: &SectionStrength,
    rows: &[[f64; 3]],
) -> Result<[[Option<f64>; 2]; 2], EngineError> {
    let mut least = [[Some(f64::INFINITY); 2]; 2];
    let mut known: Vec<f64> = Vec::new();
    for [axial, ..] in rows {
        if known.contains(axial) {
            continue;
        }
        known.push(*axial);
        for (axis, senses) in least.iter_mut().enumerate() {
            for (sense, least) in [-1.0, 1.0].into_iter().zip(senses) {
                let mut direction = [0.0; 2];
                direction[axis] = sense;
                let point = strength.moment_strength(*axial, direction)?;
                let moment = point.map(|p| p.force[axis + 1].abs());
                *least = least.zip(moment).map(|(a, b)| a.min(b));
            }
        }
    }
    Ok(least.map(|[negative, positive]| [negative.map(|m| -m), positive]))
}

/// Use of a section when its axial force stays and only the moment grows, and the moment that
/// it resists then. The use is null when the section does not resist the axial force.
pub(in crate::run) fn constant_axial(
    input: &Input,
    strength: &SectionStrength,
    [axial, my, mz]: [f64; 3],
) -> Result<Value, EngineError> {
    let moment = math::hypot(my, mz);
    if moment == 0.0 {
        let resists = strength.pure_compression() < axial && axial < strength.pure_tension();
        return Ok(json!({"utilization": resists.then_some(0.0)}));
    }
    let Some(found) = strength.moment_strength(axial, [my, mz])? else {
        return Ok(json!({"utilization": null}));
    };
    let resisted = math::hypot(found.force[1], found.force[2]);
    Ok(json!({"utilization": moment / resisted, "resisted": point(input, strength, &found)}))
}
