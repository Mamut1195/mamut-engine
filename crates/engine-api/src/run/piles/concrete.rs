//! Concrete of the groups of `piles`: their piles as members, the sections of the cap as those of
//! a wall, its perimeters, and its struts and ties.
use super::groups::State;
use super::{held, used};
use crate::concrete_sections::within;
use crate::input::Object;
use crate::piles::{Concrete, Group, Model, Options, StrutConcrete};
use crate::run::concrete_members::forces::Forces;
use crate::run::concrete_members::{compare, left_out, reinforce, Demands, Unchecked, Worst};
use crate::run::retaining_walls::concrete as walls;
use crate::run::Failure;
use crate::CancelToken;
use engine_core::{EResult, EngineError};
use engine_design::punching::Loads;
use engine_geo::pile::cap::{Cap, SectionCut, Struts};
use serde_json::{json, Value};

/// A group with the loads that its piles hold.
pub(super) struct Held<'a> {
    pub options: &'a Options,
    pub group: &'a Group,
    /// Of each pile.
    pub models: &'a [&'a Model<'a>],
    pub states: &'a [State<'a>],
    /// Loads of a spectrum, whose states are the ends of a box.
    pub spectra: &'a [&'a str],
    pub cancel: &'a CancelToken,
}

/// Record of what the group asks for, and what nothing resists.
pub(super) fn execute(
    held: &Held<'_>,
    asked: &Concrete,
    unchecked: &mut Vec<Unchecked>,
) -> Result<Value, Failure> {
    held.apart(asked)?;
    let mut record = json!({});
    let holds = |name: &String| held.states.iter().any(|s| s.load.id == *name);
    // Nothing says what bars it needs when the piles hold none of the loads.
    let stands = asked.strength.is_empty() || asked.strength.iter().any(holds);
    if !asked.piles.is_empty() && stands {
        record["piles"] = json!(held.piles(asked, unchecked)?);
    }
    if !asked.cuts.is_empty() || !asked.punching.is_empty() {
        let bare = held.group.bare_cap()?;
        let mut caps = Vec::with_capacity(held.states.len());
        for state in held.states {
            let piles: Vec<_> = state.found.piles.iter().map(|p| p.on_cap).collect();
            let cap = held.group.loaded_cap(&bare, state.load, &piles)?;
            caps.push((state.load.id.as_str(), cap));
        }
        if !asked.cuts.is_empty() && stands {
            record["cuts"] = json!(held.cuts(asked, &bare, &caps)?);
        }
        if !asked.punching.is_empty() {
            record["punching"] = json!(held.punching(asked, &bare, &caps)?);
        }
    }
    let trusses = held.trusses(asked)?;
    if let Some(Object(ties)) = &asked.ties {
        record["ties"] = json!(held.ties(&trusses, ties.resisted()));
        if let Some(anchored) = ties.anchored() {
            record["anchorages"] = json!(held.ties(&trusses, anchored));
        }
    }
    if let Some(Object(struts)) = &asked.struts {
        held.struts(struts, &trusses, &mut record)?;
    }
    let all = asked.strength.iter().chain(&asked.service);
    let mut unstable: Vec<&String> = Vec::new();
    for name in all {
        if !holds(name) && !unstable.contains(&name) {
            unstable.push(name);
        }
    }
    if !unstable.is_empty() {
        record["unstable"] = json!(unstable);
    }
    Ok(record)
}

impl Held<'_> {
    /// The extremes of a spectrum are enough for what is convex.
    fn apart(&self, asked: &Concrete) -> EResult<()> {
        let spectral = |names: &[String]| names.iter().any(|n| self.spectra.contains(&n.as_str()));
        if spectral(&asked.service) {
            return Err(EngineError::new(
                "ENG-E-0010",
                "`service` needs forces that act together, and those of a spectrum do not.",
            ));
        }
        if !spectral(&asked.strength) {
            return Ok(());
        }
        if asked
            .struts
            .as_ref()
            .is_some_and(|s| s.0.strut_stress.is_some())
        {
            return Err(EngineError::new(
                "ENG-E-0010",
                "`strut_stress` needs forces that act together, and those of a spectrum do not: the angle of the struts changes with them.",
            ));
        }
        let piles = asked.piles.iter().map(|p| &p.0.section);
        for id in piles.chain(asked.cuts.iter().map(|c| &c.0.section)) {
            if !self.options.design()?.section(id)?.is_convex() {
                return Err(EngineError::new(
                    "ENG-E-0010",
                    format!("the `factors` of section {id} change with the strain, and with them the extremes of a spectrum, which do not act together, may not be the worst. Give one factor."),
                ));
            }
        }
        Ok(())
    }

    fn piles(
        &self,
        asked: &Concrete,
        unchecked: &mut Vec<Unchecked>,
    ) -> Result<Vec<Value>, Failure> {
        let design = self.options.design()?;
        let mut found = Vec::new();
        for Object(own) in &asked.piles {
            let check = asked.asked(design.section(&own.section)?);
            let mut names = Vec::new();
            let mut all = Vec::new();
            for (i, Object(member)) in self.group.piles.iter().enumerate() {
                if self.group.heads[self.group.head(member)?].0.id != own.head {
                    continue;
                }
                self.cancel.check()?;
                names.push(&member.id);
                all.push(Demands {
                    strength: self.along(i, &asked.strength, asked.shear_tension)?,
                    service: self.along(i, &asked.service, false)?,
                });
            }
            let chosen = reinforce(design, &check, &all, self.cancel)?;
            for (name, demands) in names.into_iter().zip(&all) {
                self.cancel.check()?;
                let mut record = json!({"pile": name, "section": own.section});
                let place = format!("group {}, pile {name}", self.group.id);
                compare(&place, &mut record, &check, &chosen, demands)?;
                unchecked.extend(left_out(place, &check, &record, demands));
                found.push(record);
            }
        }
        Ok(found)
    }

    /// Forces of a pile along it, `[N, My, Mz]` with a tension positive, y along its plane 1 and z
    /// along plane 2. Only at its head when its stiffness came as numbers.
    ///
    /// The shaft takes the axial force little by little, so below the head it is between that of
    /// the head and none. The body of what the section resists is compared at both.
    fn along<'a>(
        &'a self,
        pile: usize,
        names: &[String],
        shear_tension: bool,
    ) -> EResult<Vec<Forces<'a>>> {
        let mut all = Vec::new();
        for state in self.states.iter().filter(|s| names.contains(&s.load.id)) {
            let from = state.load.id.as_str();
            let head = &state.found.piles[pile];
            let axial = 0.0 - head.axial;
            let at = |position: f64,
                      axials: &[f64],
                      [m1, m2]: [f64; 2],
                      shear: [f64; 2],
                      torsion: f64| {
                Forces {
                    from,
                    side: None,
                    position,
                    bending: axials.iter().map(|n| [*n, m2, 0.0 - m1]).collect(),
                    shear,
                    torsion,
                    largest: [shear[0].abs(), shear[1].abs(), torsion.abs()],
                    tendons: vec![],
                    beside: Default::default(),
                    infills: vec![],
                }
            };
            let planes = head.planes;
            let moment = planes.map(|p| p.moment);
            let shear = planes.map(|p| p.shear);
            all.push(at(0.0, &[axial], moment, shear, head.torsion));
            if shear_tension && self.spectra.contains(&from) {
                // The shear may be zero with the rest at its extremes.
                all.push(at(0.0, &[axial], moment, [0.0; 2], 0.0));
            }
            let Some([first, second]) = self.models[pile].bent(head)? else {
                continue;
            };
            let length = first.stations.last().map_or(1.0, |s| s.depth);
            for (a, b) in first.stations.iter().zip(&second.stations).skip(1) {
                let (moment, shear) = ([a.moment, b.moment], [a.shear, b.shear]);
                all.push(at(
                    a.depth / length,
                    &[axial, 0.0],
                    moment,
                    shear,
                    head.torsion,
                ));
            }
        }
        Ok(all)
    }

    fn cuts(
        &self,
        asked: &Concrete,
        bare: &Cap,
        caps: &[(&str, Cap)],
    ) -> Result<Vec<Value>, Failure> {
        let design = self.options.design()?;
        let mut found = Vec::with_capacity(asked.cuts.len());
        for Object(cut) in &asked.cuts {
            self.cancel.check()?;
            let place = within(format!("cut {}", cut.cut));
            let [face, away] = cut.sections(self.group, bare).map_err(&place)?;
            let forces = |at: &SectionCut, names: &[String]| {
                let caps = caps
                    .iter()
                    .filter(|(from, _)| names.iter().any(|n| n == from));
                let own = caps.map(|(from, cap)| {
                    let f = at.forces(cap)?;
                    Ok(walls::Cut {
                        from,
                        axial: f.axial / f.width,
                        moment: f.moment / f.width,
                        shear: f.shear / f.width,
                    })
                });
                own.collect::<EResult<Vec<_>>>()
            };
            let mut bending = forces(&face, &asked.strength)?;
            if asked.shear_tension {
                // In a spectrum the shear may be zero with the rest at its extremes.
                let spectra = asked
                    .strength
                    .iter()
                    .filter(|n| self.spectra.contains(&n.as_str()));
                let spectra: Vec<_> = spectra.cloned().collect();
                bending.extend(forces(&away, &spectra)?);
            }
            let demands = walls::gather(
                bending,
                forces(&away, &asked.strength)?,
                forces(&face, &asked.service)?,
                asked.shear_tension,
            );
            let compared = walls::Compared {
                name: &cut.cut,
                section: Some((design.section(&cut.section)?, design)),
                faces: ["bottom", "top"],
            };
            let mut record = json!({"cut": cut.cut});
            walls::compare(&mut record, compared, &demands, &place, self.cancel)?;
            found.push(record);
        }
        Ok(found)
    }

    fn punching(&self, asked: &Concrete, bare: &Cap, caps: &[(&str, Cap)]) -> EResult<Vec<Value>> {
        let mut found = Vec::new();
        for Object(around) in &asked.punching {
            for (checked, inside) in around.perimeters(self.group, bare)? {
                let mut worst = Worst::default();
                for (from, cap) in caps {
                    if !asked.strength.iter().any(|n| n == from) {
                        continue;
                    }
                    let left = inside.forces(cap)?;
                    let load = Loads {
                        shear: left.force[2],
                        moment_x: left.moment[0],
                        moment_y: left.moment[1],
                    };
                    let stresses =
                        checked
                            .perimeter
                            .stresses(load, checked.depth, checked.moment_shares)?;
                    for spot in [stresses.largest, stresses.least] {
                        let stress = spot.stress.abs();
                        worst.add(stress / checked.resisted, || {
                            json!({"distance": checked.distance,
                                "length": checked.perimeter.length(), "from": from,
                                "shear": load.shear, "moments": [load.moment_x, load.moment_y],
                                "stress": stress, "point": spot.point,
                                "resisted": checked.resisted,
                                "utilization": stress / checked.resisted})
                        });
                    }
                }
                if let Some((_, mut record)) = worst.0 {
                    for (key, id) in [("column", &around.column), ("pile", &around.pile)] {
                        if let Some(id) = id {
                            record[key] = json!(id);
                        }
                    }
                    found.push(record);
                }
            }
        }
        Ok(found)
    }

    /// The struts and ties of each load. One that they do not carry is in `struts_failures`.
    fn trusses(&self, asked: &Concrete) -> EResult<Vec<(&str, Struts)>> {
        let mut found = Vec::new();
        let Some(Object(struts)) = &self.group.struts else {
            return Ok(found);
        };
        for state in self.states {
            let from = &state.load.id;
            if !asked.strength.contains(from) {
                continue;
            }
            let reactions = state.found.piles.iter().map(|p| p.on_cap.force[2]);
            let reactions: Vec<f64> = reactions.collect();
            if let Ok(truss) = held(self.group.struts(struts, &reactions))? {
                found.push((from.as_str(), truss));
            }
        }
        Ok(found)
    }

    /// The largest force of each tie against what `resisted` says.
    fn ties(&self, trusses: &[(&str, Struts)], resisted: f64) -> Vec<Value> {
        let mut worst: Vec<Worst> = Vec::new();
        for (from, truss) in trusses {
            worst.resize_with(truss.ties.len(), Worst::default);
            for (worst, tie) in worst.iter_mut().zip(&truss.ties) {
                worst.add(tie.force, || {
                    let mut record = used(from, tie.force, resisted);
                    record["piles"] = json!(tie.piles.map(|i| &self.group.piles[i].0.id));
                    record
                });
            }
        }
        worst.into_iter().filter_map(|w| Some(w.0?.1)).collect()
    }

    /// Adds the stresses of the struts and nodes that have a strength.
    fn struts(
        &self,
        asked: &StrutConcrete,
        trusses: &[(&str, Struts)],
        record: &mut Value,
    ) -> EResult<()> {
        let (piles, column) = self.group.strut_shapes()?;
        let mut struts: Vec<Worst> = piles.iter().map(|_| Worst::default()).collect();
        let mut nodes: Vec<Worst> = (0..=piles.len()).map(|_| Worst::default()).collect();
        // Without a place for its resultant, a load has no stress to write.
        let compared = |from: &str, stress: f64, resisted: f64| {
            if stress.is_finite() {
                used(from, stress, resisted)
            } else {
                json!({"from": from, "resisted": resisted})
            }
        };
        for (from, truss) in trusses {
            let found = truss.stresses(&piles, column, asked.tie_height)?;
            let id = |i: usize| &self.group.piles[i].0.id;
            if let Some(resisted) = asked.strut_stress {
                for (i, ends) in found.struts.iter().enumerate() {
                    for (end, stress) in ["pile", "column"].into_iter().zip(ends) {
                        struts[i].add(*stress, || {
                            let mut record = compared(from, *stress, resisted);
                            record["pile"] = json!(id(i));
                            record["end"] = json!(end);
                            record
                        });
                    }
                }
            }
            if let Some(resisted) = asked.pile_stress {
                for (i, stress) in found.piles.iter().enumerate() {
                    nodes[i].add(*stress, || {
                        let mut record = compared(from, *stress, resisted);
                        record["pile"] = json!(id(i));
                        record
                    });
                }
            }
            if let Some(resisted) = asked.column_stress {
                nodes[piles.len()].add(found.column, || {
                    let mut record = compared(from, found.column, resisted);
                    record["column"] = json!(self.group.columns[0].0.id);
                    record
                });
            }
        }
        for (key, all) in [("struts", struts), ("nodes", nodes)] {
            let all: Vec<_> = all.into_iter().filter_map(|w| Some(w.0?.1)).collect();
            if !all.is_empty() {
                record[key] = json!(all);
            }
        }
        Ok(())
    }
}
