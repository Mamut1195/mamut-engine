//! Straps of `concrete_design`: the moment and shear of the beam with its two footings, by
//! equilibrium, and from there on as those of a member.
use super::*;
use crate::concrete_straps::Strap;
use crate::run::foundations::{Check, Site, State};
use engine_geo::footing::Strap as Beam;

/// Equal parts of the strap where it is compared, besides the places that can govern.
const PARTS: u32 = 16;

/// One record per strap.
pub(super) fn execute(
    e: &input::Execution,
    options: &Options,
    cancel: &CancelToken,
    document: &Value,
    unchecked: &mut Vec<Unchecked>,
) -> Result<Vec<Value>, Failure> {
    let mut found = Vec::with_capacity(options.straps.len());
    let Some(foundations) = &e.foundations else {
        return Ok(found); // Validation asked for them.
    };
    for Object(strap) in &options.straps {
        cancel.check()?;
        let place = format!("strap {}", strap.strap);
        let [first, _] = foundations.pair(strap.beam(e)?)?;
        let run = Run {
            strap,
            site: Site::new(e, foundations, first)?,
            halves: strap.halves()?,
        };
        let asked = strap.asked(options.section(&strap.section)?);
        let mut unstable = Vec::new();
        let demands = Demands {
            strength: run.forces(&strap.strength, document, &mut unstable)?,
            service: run.forces(&strap.service, document, &mut unstable)?,
        };
        let chosen = reinforce(options, &asked, std::slice::from_ref(&demands), cancel)?;
        let mut record = json!({"strap": strap.strap, "section": strap.section});
        compare(&place, &mut record, &asked, &chosen, &demands)?;
        unchecked.extend(left_out(place, &asked, &record, &demands));
        if !unstable.is_empty() {
            record["unstable"] = json!(unstable);
        }
        found.push(record);
    }
    Ok(found)
}

struct Run<'e> {
    strap: &'e Strap,
    site: Site<'e>,
    halves: [[f64; 2]; 2],
}

impl Run<'_> {
    /// The strap in a state, or `None` if it does not hold.
    fn beam(&self, state: &State<'_>) -> Result<Option<Beam>, EngineError> {
        let Some(mut pair) = state.pair.clone() else {
            return Ok(None);
        };
        for (footing, half) in pair.iter_mut().zip(self.halves) {
            footing.column.half = half;
        }
        Ok(Beam::new(&pair)?.ok())
    }

    /// Forces along the strap in some cases; those that it does not hold go to `unstable`.
    fn forces<'a>(
        &self,
        names: &'a [String],
        document: &Value,
        unstable: &mut Vec<&'a str>,
    ) -> Result<Vec<Forces<'a>>, Failure> {
        let mut found = Vec::new();
        for name in names {
            let name = std::slice::from_ref(name);
            let mut states = self.site.states(document, name, &[])?;
            // With one state there is nothing to search.
            if states.len() > 1 {
                if let Some(beam) = self.first(&states)? {
                    let checks = self.checks(&beam);
                    states.extend(self.site.states(document, name, &checks)?);
                }
            }
            for state in &states {
                match self.beam(state)? {
                    Some(beam) => self.add(&beam, state.from, &mut found)?,
                    None if unstable.contains(&state.from) => {}
                    None => unstable.push(state.from),
                }
            }
        }
        Ok(found)
    }

    fn first(&self, states: &[State<'_>]) -> Result<Option<Beam>, EngineError> {
        for state in states {
            if let Some(beam) = self.beam(state)? {
                return Ok(Some(beam));
            }
        }
        Ok(None)
    }

    /// Shear and moment with either sign wherever the strap is compared.
    fn checks(&self, beam: &Beam) -> Vec<Check<'_>> {
        let mut checks = Vec::new();
        for at in self.places(beam) {
            for [v, m] in [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]] {
                checks.push(Check::new(true, move |state| {
                    let Some(beam) = self.beam(state)? else {
                        return Ok(f64::INFINITY);
                    };
                    let found = beam.section(at)?.after;
                    Ok(v * found.shear + m * found.moment)
                }));
            }
        }
        checks
    }

    /// Positions outside the columns: their faces, where the shear is compared, the ends of the
    /// footings, and some between them.
    fn places(&self, beam: &Beam) -> Vec<f64> {
        let [start, end] = beam.ends();
        let mut all: Vec<f64> = (0..=PARTS)
            .map(|i| start + (end - start) * f64::from(i) / f64::from(PARTS))
            .collect();
        all.extend(beam.clear());
        let columns = beam.columns();
        let d = self.strap.shear_distance;
        for [from, to] in columns {
            all.extend([from - d, from, to, to + d]);
        }
        let slack = 1e-9 * (end - start);
        all.retain(|p| {
            let outside = |[from, to]: &[f64; 2]| *p <= from + slack || *p >= to - slack;
            start <= *p && *p <= end && columns.iter().all(outside)
        });
        all.sort_by(f64::total_cmp);
        all.dedup();
        all
    }

    fn add<'a>(
        &self,
        beam: &Beam,
        from: &'a str,
        found: &mut Vec<Forces<'a>>,
    ) -> Result<(), EngineError> {
        let [start, end] = beam.ends();
        let bending = beam.bending()?;
        let most = beam.shear(self.strap.shear_distance)?;
        let peaks = [bending.bottom, bending.top, most];
        let mut places = self.places(beam);
        places.extend(peaks.into_iter().flatten().map(|p| p.at));
        places.sort_by(f64::total_cmp);
        places.dedup();
        let slack = 1e-9 * (end - start);
        for at in places {
            let forces = beam.section(at)?.after;
            // Nearer than that distance the struts go straight to the column.
            let near = |[from, to]: &[f64; 2]| {
                let gap = (from - at).max(at - to);
                gap < self.strap.shear_distance - slack
            };
            let compared = most.is_some_and(|p| p.at == at) || !beam.columns().iter().any(near);
            let shear = if compared { forces.shear } else { 0.0 };
            // The moment of a member about local y stretches the top when it is positive.
            found.push(Forces {
                from,
                side: None,
                position: (at - start) / (end - start),
                bending: vec![[0.0, -forces.moment, 0.0]],
                shear: [0.0, -shear],
                torsion: 0.0,
                largest: [0.0, shear.abs(), 0.0],
                tendons: vec![],
                beside: Default::default(),
            });
        }
        Ok(())
    }
}
