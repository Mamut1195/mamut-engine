//! Compares the masonry of a structure with the forces of the finished analysis.
//!
//! In its plane, every station is a section with the axial force, moment, and shear that act
//! there. Out of it, the strip between floors takes the resultants of both ends and the pressure
//! that balances them. With a spectrum, each axial force comes with its own moments and with the
//! largest shear of both extremes; the two ends of a wall can then have any pair of states.
use super::concrete_members::forces::{forces, pair_extremes, Bar, Forces};
use super::concrete_members::{walls::cuts, Worst};
use super::masonry::{infill, share, write_share};
use super::*;
use crate::input::Object;
use crate::masonry::Sections;
use crate::masonry_design::{Local, Options, OutOfPlane, Source, Strut, Wall};
use engine_design::masonry::demand::{Check, SectionForces};

/// Rounding of the forces out of the plane, over the largest one of the wall.
const ROUNDING: f64 = 1e-6;

/// Adds `masonry_design` to a document with the results.
pub(super) fn execute(
    e: &input::Execution,
    options: &Options,
    cancel: &CancelToken,
    document: &mut Value,
) -> Result<(), Failure> {
    let sections = options.masonry.sections()?;
    let mut walls = Vec::with_capacity(options.walls.len());
    for Object(wall) in &options.walls {
        cancel.check()?;
        let place = || format!("masonry_design: wall {}", wall.id);
        for part in parts(e, wall, document)? {
            let compared = part.compare(wall, options, &sections, cancel);
            let mut record = compared.map_err(|error| place_failure(error, &place()))?;
            record["wall"] = json!(wall.id);
            if let Some(story) = &part.story {
                record["story"] = json!(story);
            }
            walls.push(record);
        }
    }
    let mut struts = Vec::new();
    for Object(strut) in &options.struts {
        cancel.check()?;
        let found = diagonals(e, strut, options, document);
        let place = format!("masonry_design: infill {}", strut.infill);
        struts.extend(found.map_err(|error| place_failure(error, &place))?);
    }
    let mut found = json!({});
    for (key, records) in [("walls", walls), ("struts", struts)] {
        if !records.is_empty() {
            found[key] = json!(records);
        }
    }
    document["masonry_design"] = found;
    Ok(())
}

fn place_failure(mut failure: Failure, place: &str) -> Failure {
    for diagnostic in &mut failure.1 {
        diagnostic.cause = format!("{place}: {}", diagnostic.cause);
    }
    failure
}

/// Stretch of a wall between two floors.
struct Part<'a> {
    story: Option<String>,
    length: f64,
    /// In the order of the cases, and of the extremes of each spectrum.
    states: Vec<Forces<'a>>,
}

fn parts<'a>(
    e: &input::Execution,
    wall: &'a Wall,
    document: &Value,
) -> Result<Vec<Part<'a>>, Failure> {
    let bar = |bar: Bar<'_>, length: f64| -> Result<Vec<Part<'a>>, Failure> {
        let mut states = Vec::new();
        for name in &wall.strength {
            let found = forces(document, name, bar)?;
            if found.is_empty() {
                let message = format!("masonry_design: {name} has no forces of {bar}.");
                return Err(EngineError::new("ENG-E-0010", message).into());
            }
            states.extend(found);
        }
        Ok(vec![Part {
            story: None,
            length,
            states,
        }])
    };
    match wall.source(e)? {
        Source::Member(id, index) => {
            let [a, b] = crate::concrete_line::ends(e, index)?;
            let length = crate::concrete_line::unit([0, 1, 2].map(|k| b[k] - a[k])).1;
            bar(Bar::Member(id, index), length)
        }
        Source::Strip(id) => {
            let own = e.strips.iter().find(|s| s.id == id);
            bar(Bar::Strip(id), own.map_or(0.0, |s| s.axis().1))
        }
        Source::Group(group) => {
            let mut found = Vec::new();
            for panel in group.placed(e)? {
                let mut states = Vec::new();
                for name in &wall.strength {
                    let mut own = cuts(&group, &panel, name, document)?;
                    pair_extremes(&mut own);
                    states.extend(own);
                }
                found.push(Part {
                    story: Some(panel.story),
                    length: panel.height,
                    states,
                });
            }
            Ok(found)
        }
    }
}

fn check_name(check: Check) -> &'static str {
    match check {
        Check::Axial => "axial",
        Check::Sliding => "sliding",
        Check::Diagonal => "diagonal",
        Check::ToeCrushing => "toe_crushing",
        Check::Rocking => "rocking",
        Check::Flexure => "flexure",
    }
}

fn place(f: &Forces<'_>) -> Value {
    let mut place = json!({"from": f.from, "position": f.position});
    if let Some(side) = f.side {
        place["side"] = json!(side);
    }
    place
}

/// Moment in the plane, and out of it, in a row `[N, My, Mz]`.
fn moments(local: Local, row: [f64; 3]) -> [f64; 2] {
    match local {
        Local::Y => [row[2], row[1]],
        Local::Z => [row[1], row[2]],
    }
}

impl Part<'_> {
    fn compare(
        &self,
        wall: &Wall,
        options: &Options,
        sections: &Sections,
        cancel: &CancelToken,
    ) -> Result<Value, Failure> {
        let local = wall.in_plane.unwrap_or(Local::Y);
        let height = wall.height(self.length);
        let (section, masonry, factors) =
            options
                .masonry
                .section_of(&wall.masonry, wall.length, wall.thickness, height)?;
        let added = wall.reinforcement.as_ref();
        let added = added
            .map(|Object(given)| given.along(sections, wall.length))
            .transpose()?;
        // The worst of each check, in their order.
        let mut worst: BTreeMap<Check, Worst> = BTreeMap::new();
        let mut governing = Worst::default();
        let mut across = [0.0_f64; 3];
        let mut largest = [0.0_f64; 2];
        for f in &self.states {
            cancel.check()?;
            let (shear, other) = match local {
                Local::Y => (f.largest[0], f.largest[1]),
                Local::Z => (f.largest[1], f.largest[0]),
            };
            for &row in &f.bending {
                let [moment, out] = moments(local, row);
                let forces = SectionForces {
                    compression: wall.tie - row[0],
                    shear,
                    moment,
                };
                for own in section.compare(&forces, &masonry, factors, added.as_ref())? {
                    let used = share(own.demand, own.strength);
                    let record = || {
                        let mut record = place(f);
                        record["check"] = json!(check_name(own.check));
                        record["demand"] = json!(own.demand);
                        record["strength"] = json!(own.strength);
                        record["compression"] = json!(forces.compression);
                        record["shear"] = json!(shear);
                        record["moment"] = json!(moment);
                        write_share(&mut record, used);
                        record
                    };
                    worst.entry(own.check).or_default().add(used, record);
                    governing.add(used, record);
                }
                largest[0] = largest[0].max(row[0].abs()).max(shear);
                largest[1] = largest[1].max(moment.abs());
                across[0] = across[0].max(out.abs());
            }
            across[1] = across[1].max(other);
            across[2] = across[2].max(f.largest[2]);
        }
        let checks: Vec<_> = worst
            .into_values()
            .filter_map(|w| w.0)
            .map(|w| w.1)
            .collect();
        let mut record = json!({"checks": checks});
        governing.write(&mut record, "governing");
        if let Some(Object(asked)) = &wall.out_of_plane {
            let found = self.bend(wall, asked, local, height, options, cancel)?;
            found.write(&mut record, "out_of_plane");
            across[0] = 0.0;
        }
        // What nothing here compares, unless it is rounding.
        let real = [
            ROUNDING * largest[0] * wall.length + ROUNDING * largest[1],
            ROUNDING * largest[0],
            ROUNDING * largest[0] * wall.length + ROUNDING * largest[1],
        ];
        if across.iter().zip(real).any(|(v, least)| *v > least) {
            record["left_out"] =
                json!({"moment": across[0], "shear": across[1], "torsion": across[2]});
        }
        Ok(record)
    }

    /// The strip between floors under each state of its two ends.
    fn bend(
        &self,
        wall: &Wall,
        asked: &OutOfPlane,
        local: Local,
        height: f64,
        options: &Options,
        cancel: &CancelToken,
    ) -> Result<Worst, Failure> {
        let (modulus, crushing) = options.masonry.strip_of(&wall.masonry)?;
        let mut worst = Worst::default();
        let mut rest = &self.states[..];
        while let Some(first) = rest.first() {
            // The states of one case go together, first those of one extreme and then the other.
            let count = rest.iter().take_while(|f| f.from == first.from).count();
            let (own, next) = rest.split_at(count);
            rest = next;
            let sides = own.chunk_by(|a, b| a.side == b.side);
            let ends: Vec<_> = sides
                .filter_map(|side| Some([side.first()?, side.last()?]))
                .collect();
            // Moment out of the plane, and its slope along the wall.
            let slope = |f: &Forces<'_>| match local {
                Local::Y => f.shear[1],
                Local::Z => -f.shear[0],
            };
            let rows = |end: usize| {
                let rows = ends.iter().flat_map(move |side| {
                    side[end]
                        .bending
                        .iter()
                        .map(move |row| (side[end].side, *row))
                });
                rows.collect::<Vec<_>>()
            };
            let mut pressures = Vec::new();
            for low in &ends {
                for high in &ends {
                    // From M″ = −p over the length of the wall.
                    let p = -(slope(high[1]) - slope(low[0])) / height / wall.length;
                    if !pressures.contains(&p) {
                        pressures.push(p);
                    }
                }
            }
            for (_, low) in rows(0) {
                cancel.check()?;
                for (side, high) in rows(1) {
                    let compression = -(low[0] + high[0]) / 2.0 / wall.length;
                    let m = [low, high].map(|row| moments(local, row)[1] / wall.length);
                    for &pressure in &pressures {
                        let strip = Lean {
                            height,
                            thickness: wall.thickness,
                            modulus,
                            crushing: asked.factor * crushing,
                        };
                        let (used, mut record) = strip.solve(compression, m, pressure)?;
                        worst.add(used, || {
                            record["from"] = json!(first.from);
                            if let Some(side) = side {
                                record["side"] = json!(side);
                            }
                            record
                        });
                    }
                }
            }
        }
        Ok(worst)
    }
}

/// Strip of wall per unit length.
struct Lean {
    height: f64,
    thickness: f64,
    modulus: f64,
    crushing: f64,
}

impl Lean {
    /// Stress over strength, infinite without equilibrium, and its record.
    fn solve(
        &self,
        compression: f64,
        moments: [f64; 2],
        pressure: f64,
    ) -> Result<(f64, Value), EngineError> {
        use engine_design::masonry::slender::Strip;
        let mut record = json!({"compression": compression, "moments": moments,
            "pressure": pressure});
        let loaded = moments.iter().any(|m| *m != 0.0) || pressure != 0.0;
        if compression <= 0.0 {
            let used = if loaded || compression < 0.0 {
                f64::INFINITY
            } else {
                0.0
            };
            write_share(&mut record, used);
            return Ok((used, record));
        }
        let eccentricities = moments.map(|m| m / compression);
        record["eccentricities"] = json!(eccentricities);
        // The strip itself rejects a resultant that is out of the wall.
        if eccentricities
            .iter()
            .any(|e| e.abs() >= 0.499 * self.thickness)
        {
            return Ok((f64::INFINITY, record));
        }
        let strip = Strip {
            height: self.height,
            thickness: self.thickness,
            modulus: self.modulus,
            eccentricities,
        };
        let Some(state) = strip.state(compression, pressure)? else {
            return Ok((f64::INFINITY, record));
        };
        record["state"] = json!({"eccentricity": state.eccentricity, "at": state.at,
            "stress": state.stress});
        let used = state.stress / self.crushing;
        write_share(&mut record, used);
        Ok((used, record))
    }
}

/// One record per member of an infill.
fn diagonals(
    e: &input::Execution,
    strut: &Strut,
    options: &Options,
    document: &Value,
) -> Result<Vec<Value>, Failure> {
    let own = options.masonry.infill(&strut.infill)?;
    let solved = infill(own, &options.masonry)?;
    let strength = solved["strength"].as_f64().unwrap_or(0.0);
    let stiffness = own.axial(&options.masonry)?;
    let mut found = Vec::with_capacity(strut.members.len());
    for &id in &strut.members {
        let position = e.model.members.iter().position(|m| m.id.0 == id);
        let index = position
            .ok_or_else(|| EngineError::new("ENG-E-0003", format!("member {id} is missing.")))?;
        let mut record = json!({"infill": strut.infill, "member": id,
            "width": solved["width"], "mode": solved["mode"], "strength": strength});
        let member = &e.model.members[index];
        let section = e.model.sections.iter().find(|s| s.id == member.section);
        let law = e.model.laws.iter().find(|l| l.name == member.law);
        let area = section.and_then(|s| s.properties.iter().find(|p| p.name == "A"));
        let young = law.and_then(|l| l.parameters.iter().find(|p| p.name == "E"));
        if let (Some(area), Some(young)) = (area, young) {
            record["stiffness_share"] = json!(area.value * young.value / stiffness);
        }
        let mut worst = Worst::default();
        let mut tension = 0.0_f64;
        for name in &strut.strength {
            let states = forces(document, name, Bar::Member(id, index))
                .map_err(|f| place_failure(f, &format!("member {id}")))?;
            for f in &states {
                for [n, ..] in &f.bending {
                    tension = tension.max(*n);
                    let used = share(-n, strength);
                    worst.add(used, || {
                        let mut record = json!({"from": f.from, "force": (-n).max(0.0)});
                        if let Some(side) = f.side {
                            record["side"] = json!(side);
                        }
                        write_share(&mut record, used);
                        record
                    });
                }
            }
        }
        worst.write(&mut record, "worst");
        if tension > 0.0 {
            record["tension"] = json!(tension);
        }
        found.push(record);
    }
    Ok(found)
}
