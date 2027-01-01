//! Straps of `concrete_design`: the moment and shear of the beam with its two footings, by
//! equilibrium, and from there on as those of a member.
use super::*;
use crate::concrete_straps::Strap;
use crate::run::foundations::{Check, Site, State};
use engine_geo::footing::Strap as Beam;

/// Equal parts of the strap where it is compared, besides the places that can govern.
const PARTS: u32 = 16;
/// Places closer than this part of the strap are the same.
const SAME: f64 = 1e-9;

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
        let (site, place) = Site::of_strap(e, foundations, strap.beam(e)?, strap.halves()?)?;
        let run = Run { strap, site, place };
        let mut cases = Vec::new();
        for name in strap.cases() {
            cases.push(run.states(name, document)?);
        }
        let mut record = json!({"strap": strap.strap});
        if let Some(count) = strap.stations {
            let mut diagrams = Vec::with_capacity(cases.len());
            for case in cases.iter_mut().filter(|c| c.stands) {
                cancel.check()?;
                let diagram = run.diagram(case, count, document)?;
                case.stands = diagram.is_some();
                diagrams.extend(diagram);
            }
            record["force_diagrams"] = json!(diagrams);
        }
        if let Some(section) = &strap.section {
            record["section"] = json!(section);
            let asked = strap.asked(options.section(section)?);
            unchecked.extend(run.compare(options, &asked, &cases, &mut record, cancel)?);
        }
        let unstable = cases.iter().filter(|c| !c.stands);
        let unstable: Vec<_> = unstable.map(|c| c.from).collect();
        if !unstable.is_empty() {
            record["unstable"] = json!(unstable);
        }
        found.push(record);
    }
    Ok(found)
}

/// The states of a case or combination where something is largest.
struct Case<'a> {
    from: &'a String,
    states: Vec<State<'a>>,
    /// Whether the ground holds the footings in all of them.
    stands: bool,
}

struct Run<'e> {
    strap: &'e Strap,
    site: Site<'e>,
    /// Of this strap, among those of the site.
    place: usize,
}

/// A place of the diagram, and its side if the forces jump there.
#[derive(Clone, Copy)]
struct Cut {
    at: f64,
    beside: Option<&'static str>,
}

impl Cut {
    /// `[shear, moment]`.
    fn forces(&self, beam: &Beam) -> Result<[f64; 2], EngineError> {
        let found = beam.section(self.at)?;
        let side = match self.beside {
            Some("before") => found.before,
            _ => found.after,
        };
        Ok([side.shear, side.moment])
    }
}

impl<'e> Run<'e> {
    /// The strap in a state, or `None` if some footing of its group does not hold.
    fn beam<'s>(&self, state: &'s State<'_>) -> Option<&'s Beam> {
        state.straps.as_ref()?.straps().get(self.place)
    }

    fn states(&self, from: &'e String, document: &Value) -> Result<Case<'e>, Failure> {
        let name = std::slice::from_ref(from);
        let mut states = self.site.states(document, name, &[])?;
        // With one state there is nothing to search.
        if states.len() > 1 {
            if let Some(beam) = states.iter().find_map(|s| self.beam(s)) {
                let places = self.places(beam);
                let cuts = places.into_iter().map(|at| Cut { at, beside: None });
                let checks = self.checks(cuts);
                states.extend(self.site.states(document, name, &checks)?);
            }
        }
        let stands = states.iter().all(|s| s.straps.is_some());
        Ok(Case {
            from,
            states,
            stands,
        })
    }

    /// Shear and moment with either sign in each place.
    fn checks(&self, cuts: impl Iterator<Item = Cut>) -> Vec<Check<'_>> {
        let mut checks = Vec::new();
        for cut in cuts {
            for [v, m] in [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]] {
                checks.push(Check::new(true, move |state| {
                    let Some(beam) = self.beam(state) else {
                        return Ok(f64::INFINITY);
                    };
                    let [shear, moment] = cut.forces(beam)?;
                    Ok(v * shear + m * moment)
                }));
            }
        }
        checks
    }

    /// The faces of the columns, where the shear is compared, and the ends of the footings.
    fn marks(&self, beam: &Beam) -> Vec<f64> {
        let mut all = beam.clear().to_vec();
        let d = self.strap.shear_distance;
        for [from, to] in beam.columns() {
            all.extend([from - d, from, to, to + d]);
        }
        all
    }

    /// Positions outside the columns where the strap is compared.
    fn places(&self, beam: &Beam) -> Vec<f64> {
        let [start, end] = beam.ends();
        let mut all: Vec<f64> = (0..=PARTS)
            .map(|i| start + (end - start) * f64::from(i) / f64::from(PARTS))
            .collect();
        all.extend(self.marks(beam));
        let slack = SAME * (end - start);
        let columns = beam.columns();
        all.retain(|p| {
            let outside = |[from, to]: &[f64; 2]| *p <= from + slack || *p >= to - slack;
            start <= *p && *p <= end && columns.iter().all(outside)
        });
        all.sort_by(f64::total_cmp);
        all.dedup();
        all
    }

    /// Compares the section with all the cases and, if the strap asks for it, with each one.
    fn compare(
        &self,
        options: &Options,
        asked: &Asked<'_>,
        cases: &[Case<'_>],
        record: &mut Value,
        cancel: &CancelToken,
    ) -> Result<Option<Unchecked>, Failure> {
        let place = format!("strap {}", self.strap.strap);
        let holds = |c: &Case<'_>| c.stands && asked.strength.contains(c.from);
        if !asked.strength.is_empty() && !cases.iter().any(holds) {
            // Nothing says what bars it needs.
            if self.strap.results_by_case {
                let cases = cases.iter();
                record["cases"] = cases
                    .map(|c| json!({"from": c.from, "stable": c.stands}))
                    .collect();
            }
            return Ok(None);
        }
        let demands = |own: &Asked<'_>| -> Result<Demands<'_>, EngineError> {
            Ok(Demands {
                strength: self.forces(own.strength, cases)?,
                service: self.forces(own.service, cases)?,
            })
        };
        let all = demands(asked)?;
        let chosen = reinforce(options, asked, std::slice::from_ref(&all), cancel)?;
        compare(&place, record, asked, &chosen, &all)?;
        if self.strap.results_by_case {
            let mut found = Vec::with_capacity(cases.len());
            for case in cases {
                let only = std::slice::from_ref(case.from);
                let has = |names: &[String]| names.contains(case.from);
                let own = Asked {
                    strength: if has(asked.strength) { only } else { &[] },
                    service: if has(asked.service) { only } else { &[] },
                    ..*asked
                };
                let mut each = json!({"from": case.from, "stable": case.stands});
                compare(&place, &mut each, &own, &chosen, &demands(&own)?)?;
                // All the cases take the same bars, which the strap already says.
                if let Some(each) = each.as_object_mut() {
                    each.remove("chosen");
                }
                found.push(each);
            }
            record["cases"] = json!(found);
        }
        Ok(left_out(place, asked, record, &all))
    }

    /// Forces along the strap in those of some cases that hold.
    fn forces<'a>(
        &self,
        names: &[String],
        cases: &'a [Case<'_>],
    ) -> Result<Vec<Forces<'a>>, EngineError> {
        let mut found = Vec::new();
        for name in names {
            for case in cases.iter().filter(|c| c.stands && c.from == name) {
                for beam in case.states.iter().filter_map(|s| self.beam(s)) {
                    self.add(beam, case.from, &mut found)?;
                }
            }
        }
        Ok(found)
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
        let slack = SAME * (end - start);
        for at in places {
            // Nearer than that distance the struts go straight to the column.
            let near = |[from, to]: &[f64; 2]| {
                let gap = (from - at).max(at - to);
                gap < self.strap.shear_distance - slack
            };
            let compared = most.is_some_and(|p| p.at == at) || !beam.columns().iter().any(near);
            let section = beam.section(at)?;
            // Where another strap joins, outside the columns, both sides count.
            let sides = [Some(section.after), Some(section.before)];
            let sides = if section.before == section.after {
                &sides[..1]
            } else {
                &sides
            };
            for forces in sides.iter().flatten() {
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
                    infills: vec![],
                });
            }
        }
        Ok(())
    }

    /// Moment and shear of a case from end to end, or `None` if the ground does not hold it.
    fn diagram(
        &self,
        case: &Case<'_>,
        count: usize,
        document: &Value,
    ) -> Result<Option<Value>, Failure> {
        let mut beams = Vec::with_capacity(case.states.len());
        for state in &case.states {
            let Some(beam) = self.beam(state) else {
                return Ok(None);
            };
            beams.push(beam);
        }
        let Some(first) = beams.first().copied() else {
            return Ok(None);
        };
        let cuts = self.cuts(first, self.governing(&beams)?, count);
        // With a spectrum, each place has its own worst states.
        let more = if beams.len() > 1 {
            let name = std::slice::from_ref(case.from);
            let checks = self.checks(cuts.iter().copied());
            self.site.states(document, name, &checks)?
        } else {
            vec![]
        };
        for state in &more {
            let Some(beam) = self.beam(state) else {
                return Ok(None);
            };
            beams.push(beam);
        }
        let [start, end] = first.ends();
        let mut stations = Vec::with_capacity(cuts.len());
        for cut in &cuts {
            let mut ranges = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
            for beam in &beams {
                for (range, value) in ranges.iter_mut().zip(cut.forces(beam)?) {
                    *range = [range[0].min(value), range[1].max(value)];
                }
            }
            let [shear, moment] = ranges;
            let mut station = json!({"position": (cut.at - start) / (end - start), "at": cut.at,
                "moment": moment, "shear": shear});
            if let Some(side) = cut.beside {
                station["beside"] = json!(side);
            }
            stations.push(station);
        }
        Ok(Some(json!({"from": case.from, "stations": stations})))
    }

    /// Where the largest moments of each sign and the largest shear are, and with only one
    /// state, where the shear and the moment cross zero.
    fn governing(&self, beams: &[&Beam]) -> Result<Vec<f64>, EngineError> {
        let mut most: [Option<[f64; 2]>; 3] = [None; 3];
        for beam in beams {
            let bending = beam.bending()?;
            let peaks = [
                bending.bottom,
                bending.top,
                beam.shear(self.strap.shear_distance)?,
            ];
            for (most, peak) in most.iter_mut().zip(peaks) {
                if let Some(p) = peak {
                    if most.is_none_or(|[value, _]| p.value.abs() > value) {
                        *most = Some([p.value.abs(), p.at]);
                    }
                }
            }
        }
        let mut places: Vec<f64> = most.iter().flatten().map(|[_, at]| *at).collect();
        if let [beam] = beams {
            places.extend(beam.zeros()?);
        }
        Ok(places)
    }

    /// Places of a diagram, in order: `count` even ones, the marks, and `more`; where the forces
    /// jump, both sides.
    fn cuts(&self, beam: &Beam, more: Vec<f64>, count: usize) -> Vec<Cut> {
        let [start, end] = beam.ends();
        let slack = SAME * (end - start);
        let last = count.saturating_sub(1).max(1) as f64;
        let mut all = self.marks(beam);
        all.extend(more);
        all.extend((0..count).map(|n| start + (end - start) * (n as f64 / last)));
        let jumps = beam.jumps();
        let jumps_at = |p: f64| jumps.iter().any(|at| (p - at).abs() <= slack);
        all.retain(|p| start <= *p && *p <= end);
        all.extend(&jumps);
        all.sort_by(f64::total_cmp);
        all.dedup_by(|b, a| *b - *a <= slack);
        let sides = |at: f64| {
            let sides: &[_] = if jumps_at(at) {
                &[Some("before"), Some("after")]
            } else {
                &[None]
            };
            sides.iter().map(move |&beside| Cut { at, beside })
        };
        all.into_iter().flat_map(sides).collect()
    }
}
