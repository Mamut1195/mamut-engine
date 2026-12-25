//! Compares steel members with their forces, wherever these come from, and chooses the lightest
//! profile. `engine_design::steel` has the mechanics.
use super::*;
use crate::concrete_sections::within;
use crate::steel::{Asked, Library, Shape, Stretch};
use engine_design::member::Piece;
use engine_design::steel::{
    Bar, Check, Critical, Demand, Finding, SectionStrength, Strengths, WallState,
};
use std::collections::BTreeMap;
use std::rc::Rc;

/// Forces in one place of a member.
pub(super) struct Place {
    pub position: f64,
    /// Rows `[N, My, Mz]`.
    pub rows: Vec<[f64; 3]>,
    /// `[Vy, Vz, T]`.
    pub shear: [f64; 3],
}

/// Forces that load a member at once.
pub(super) struct Load<'a> {
    pub from: &'a str,
    /// Extreme of a spectrum.
    pub side: Option<&'static str>,
    pub places: Vec<Place>,
    /// Diagrams of My and Mz with the same pieces; `None` if the moments do not act at once.
    pub diagrams: Option<[Vec<Piece>; 2]>,
}

/// A member and all that loads it.
pub(super) struct Item<'a> {
    pub name: String,
    pub length: f64,
    pub loads: Vec<Load<'a>>,
}

/// Where a check of a member is worst.
struct Found {
    finding: Finding,
    load: usize,
    stretch: usize,
    /// Places of the stretch start here in those of the load.
    place: usize,
    strengths: Strengths,
}

/// A member with one profile.
struct Compared {
    checks: Vec<Found>,
    /// Strengths of each stretch, those of the load that bends it most if they depend on it.
    strengths: Vec<Strengths>,
    walls: [WallState; 2],
}

type Cached<'a> = BTreeMap<[String; 3], Result<Rc<SectionStrength<'a>>, EngineError>>;

/// Compares members, and keeps what profiles share between them.
pub(super) struct Comparer<'a> {
    library: &'a Library,
    sections: Cached<'a>,
    /// Why the heaviest profile without a strength has none.
    refused: Option<EngineError>,
}

/// Records of a group of members with one profile.
type Records = Vec<Value>;

impl<'a> Comparer<'a> {
    pub fn new(library: &'a Library) -> Self {
        Self {
            library,
            sections: BTreeMap::new(),
            refused: None,
        }
    }

    fn section(
        &mut self,
        asked: &Asked<'_>,
        shape: &'a Shape,
    ) -> Result<Rc<SectionStrength<'a>>, EngineError> {
        let library = self.library;
        let key = [&shape.id, asked.steel, asked.rules].map(str::to_owned);
        let build = || library.section(asked, shape).map(Rc::new);
        self.sections.entry(key).or_insert_with(build).clone()
    }

    /// One record per member, all with the lightest profile that resists in every one. If none
    /// does, they take the heaviest one, and the records say it.
    pub fn group(
        &mut self,
        asked: &Asked<'_>,
        items: &[Item<'_>],
        cancel: &CancelToken,
    ) -> Result<Records, Failure> {
        let library = self.library;
        let shapes = library.options(asked)?;
        let several = shapes.len() > 1;
        if several {
            for shape in &shapes {
                if let Some(all) = self.compare(asked, shape, items, true, cancel)? {
                    return describe(asked, shape, items, &all, Some(true));
                }
            }
        }
        for shape in shapes.iter().rev() {
            if let Some(all) = self.compare(asked, shape, items, false, cancel)? {
                return describe(asked, shape, items, &all, several.then_some(false));
            }
        }
        let error = self.refused.take();
        let error = error
            .unwrap_or_else(|| EngineError::new("ENG-E-0012", "A member has no profile to check."));
        Err(error.into())
    }

    /// Every member with a profile; `None` if it has no strength against some force. With
    /// `strict`, also as soon as something does not resist.
    fn compare(
        &mut self,
        asked: &Asked<'_>,
        shape: &'a Shape,
        items: &[Item<'_>],
        strict: bool,
        cancel: &CancelToken,
    ) -> Result<Option<Vec<Compared>>, Failure> {
        let bar = self.library.bar(asked, shape)?;
        let mut all = Vec::with_capacity(items.len());
        // Members of a group often have the same length.
        let mut known: Vec<(f64, Critical)> = Vec::new();
        for item in items {
            cancel.check()?;
            let place = within(format!("In {}, profile {}", item.name, shape.id));
            let found = self
                .section(asked, shape)
                .and_then(|section| member(&section, &bar, asked, item, strict, &mut known));
            match found {
                Ok(Some(found)) => all.push(found),
                Ok(None) => return Ok(None),
                // A slender wall that the rules do not cover: another profile can resist.
                Err(error) if error.code == "ENG-E-0007" => {
                    if !strict && self.refused.is_none() {
                        let error = EngineError::new("ENG-E-0010", error.message);
                        self.refused = Some(place(error));
                    }
                    return Ok(None);
                }
                Err(error) => return Err(place(error).into()),
            }
        }
        Ok(Some(all))
    }
}

/// One member against all its loads.
fn member(
    section: &SectionStrength<'_>,
    bar: &Bar<'_>,
    asked: &Asked<'_>,
    item: &Item<'_>,
    strict: bool,
    known: &mut Vec<(f64, Critical)>,
) -> Result<Option<Compared>, EngineError> {
    let stretches = asked.buckling.stretches(item.length)?;
    let supports = asked.buckling.supports(item.length)?;
    let net = asked
        .net_area_share
        .map(|share| share * bar.properties.gross.area);
    let mut strengths = Vec::with_capacity(stretches.len());
    for stretch in &stretches {
        let critical = match stretch.critical(bar)? {
            Some(critical) => critical,
            None => match known.iter().find(|(length, _)| *length == item.length) {
                Some((_, critical)) => *critical,
                None => {
                    let critical = Critical::compression(bar, item.length, &supports)?;
                    known.push((item.length, critical));
                    critical
                }
            },
        };
        strengths.push(section.strengths(critical, net)?);
    }
    let mut checks: Vec<Found> = Vec::new();
    for (l, load) in item.loads.iter().enumerate() {
        for (s, stretch) in stretches.iter().enumerate() {
            let mut own = strengths[s];
            if !supports.is_empty() {
                let critical = sideways(bar, asked, item, load, own.critical, &supports)
                    .map_err(within(load.from.into()))?;
                own = section.strengths(critical, net)?;
                if l == 0 {
                    strengths[s] = own;
                }
            }
            let (start, places) = inside(stretch, &load.places);
            if places.is_empty() {
                return Err(crate::steel::invalid(format!(
                    "{} has no place between x/L {} and {}.",
                    load.from, stretch.range[0], stretch.range[1]
                )));
            }
            let demands: Vec<_> = places
                .iter()
                .map(|place| Demand {
                    rows: &place.rows,
                    shear: place.shear,
                })
                .collect();
            let found = section
                .compare(&own, &demands, stretch.growth)
                .map_err(within(load.from.into()))?;
            for finding in found {
                if strict && finding.utilization > 1.0 {
                    return Ok(None);
                }
                let found = Found {
                    finding,
                    load: l,
                    stretch: s,
                    place: start,
                    strengths: own,
                };
                match checks.iter_mut().find(|c| c.finding.check == finding.check) {
                    Some(known) if known.finding.utilization >= finding.utilization => continue,
                    Some(known) => *known = found,
                    None => checks.push(found),
                }
                if finding.check == Check::StrongBending && !supports.is_empty() {
                    strengths[s] = own;
                }
            }
        }
    }
    checks.sort_by_key(|c| c.finding.check);
    let walls = section.states();
    Ok(Some(Compared {
        checks,
        strengths,
        walls,
    }))
}

/// Adds the moment that buckles a member with supports under one load.
fn sideways(
    bar: &Bar<'_>,
    asked: &Asked<'_>,
    item: &Item<'_>,
    load: &Load<'_>,
    critical: Critical,
    supports: &[engine_design::steel::Support],
) -> Result<Critical, EngineError> {
    let point = asked.buckling.load_point;
    let solve = |strong: &[Piece]| critical.with_moment(bar, item.length, supports, strong, point);
    if let Some([my, mz]) = &load.diagrams {
        let strong = |(y, z): (&Piece, &Piece)| {
            let value = |k: usize| bar.properties.turned_moments([y.values[k], z.values[k]])[0];
            Piece {
                values: [value(0), value(1), value(2)],
                ..*y
            }
        };
        let strong: Vec<_> = my.iter().zip(mz).map(strong).collect();
        return solve(&strong);
    }
    let bends = load.places.iter().flat_map(|p| &p.rows);
    let bends = bends.fold(0.0, |m: f64, row| {
        m.max(bar.properties.turned_moments([row[1], row[2]])[0].abs())
    });
    if bends == 0.0 {
        return Ok(critical);
    }
    // The extremes of a spectrum are no diagram: a uniform moment is on the safe side.
    let uniform = |value: f64| {
        solve(&[Piece {
            from: 0.0,
            to: item.length,
            values: [value; 3],
        }])
    };
    let mut both = uniform(1.0)?;
    both.moments[1] = uniform(-1.0)?.moments[1];
    Ok(both)
}

/// Places of a stretch, and how many go before them.
fn inside<'p>(stretch: &Stretch, places: &'p [Place]) -> (usize, &'p [Place]) {
    if places.len() == 1 {
        return (0, places); // It stands for the whole member.
    }
    let has = |p: &Place| stretch.has(p.position);
    let from = places.iter().position(has).unwrap_or(places.len());
    let to = places.iter().rposition(has).map_or(from, |i| i + 1);
    (from, &places[from..to])
}

fn describe(
    asked: &Asked<'_>,
    shape: &Shape,
    items: &[Item<'_>],
    all: &[Compared],
    enough: Option<bool>,
) -> Result<Records, Failure> {
    let mut records = Vec::with_capacity(items.len());
    for (item, compared) in items.iter().zip(all) {
        let stretches = asked.buckling.stretches(item.length)?;
        let mut record = json!({"profile": shape.id});
        if let Some(enough) = enough {
            record["enough"] = json!(enough);
        }
        let mut worst: Option<&Found> = None;
        for found in &compared.checks {
            if worst.is_none_or(|w| found.finding.utilization > w.finding.utilization) {
                worst = Some(found);
            }
        }
        if let Some(found) = worst {
            record["utilization"] = json!(found.finding.utilization);
            record["cause"] = json!(name(found.finding.check));
        }
        record["walls"] = json!(compared.walls.map(state));
        let checks = compared.checks.iter().map(|c| check(item, &stretches, c));
        record["checks"] = json!(checks.collect::<Vec<_>>());
        let spans = stretches.iter().zip(&compared.strengths).map(span);
        record["spans"] = json!(spans.collect::<Vec<_>>());
        records.push(record);
    }
    Ok(records)
}

fn name(check: Check) -> &'static str {
    match check {
        Check::Tension => "tension",
        Check::Compression => "compression",
        Check::StrongBending => "bending_strong",
        Check::WeakBending => "bending_weak",
        Check::ShearY => "shear_y",
        Check::ShearZ => "shear_z",
        Check::Torsion => "torsion",
        Check::Interaction => "interaction",
        Check::Section => "section",
    }
}

fn check(item: &Item<'_>, stretches: &[Stretch], found: &Found) -> Value {
    let (finding, load) = (&found.finding, &item.loads[found.load]);
    let place = &load.places[found.place + finding.at[0]];
    let mut record = json!({"check": name(finding.check), "utilization": finding.utilization,
        "from": load.from, "position": place.position});
    if stretches.len() > 1 {
        record["range"] = json!(stretches[found.stretch].range);
    }
    if let Some(side) = load.side {
        record["side"] = json!(side);
    }
    let [axial, my, mz] = place.rows.get(finding.at[1]).copied().unwrap_or_default();
    let [vy, vz, torsion] = place.shear;
    record["force"] = json!([axial, vy, vz, torsion, my, mz]);
    if let Some([demand, resisted]) = finding.force {
        record["demand"] = json!(demand);
        record["resisted"] = json!(resisted);
    }
    if let Some(ratios) = finding.ratios {
        record["ratios"] = json!(ratios);
    }
    let s = &found.strengths;
    let member = match finding.check {
        Check::Compression => s.compression,
        Check::StrongBending => {
            let side = usize::from(finding.force.is_some_and(|f| f[0] < 0.0));
            s.strong[side]
        }
        Check::ShearY => s.shear[0],
        Check::ShearZ => s.shear[1],
        _ => None,
    };
    if let Some(member) = member {
        record["slenderness"] = json!(member.slenderness);
        record["reduction"] = json!(member.reduction);
    }
    if finding.check == Check::Compression {
        record["mode"] = json!(MODES[s.mode]);
    }
    record
}

const MODES: [&str; 3] = ["strong", "weak", "twist"];

fn span((stretch, s): (&Stretch, &Strengths)) -> Value {
    let shear = [s.shear[0], s.shear[1]].map(|m| m.map(|m| m.strength));
    let mut record = json!({"range": stretch.range, "tension": s.tension, "shear": shear,
        "bending_strong": s.strong.map(|m| m.map(|m| m.strength)), "bending_weak": s.weak,
        "critical_forces": s.critical.axial, "critical_moments": s.critical.moments});
    if let Some(compression) = s.compression {
        record["compression"] = json!(compression.strength);
        record["mode"] = json!(MODES[s.mode]);
    }
    if let Some(torsion) = s.shear[2] {
        record["torsion"] = json!(torsion.strength);
    }
    record
}

/// Properties of the profiles, in the order given.
pub(super) fn profiles(library: &Library) -> Value {
    let one = |shape: &Shape| {
        let p = &shape.properties;
        let walls = shape.profile.flats();
        let walls: Vec<_> = walls.iter().map(|w| [w.width(), w.thickness]).collect();
        json!({"profile": shape.id, "area": p.gross.area, "centroid": p.gross.centroid,
            "iy": p.gross.iy, "iz": p.gross.iz, "iyz": p.gross.iyz,
            "principal": p.gross.principal, "angle": p.gross.angle,
            "shear_center": p.shear_center, "torsion": p.torsion, "warping": p.warping,
            "monosymmetry": p.monosymmetry, "elastic_moduli": p.elastic,
            "plastic_moduli": p.plastic, "walls": walls})
    };
    json!(library.profiles.iter().map(one).collect::<Vec<_>>())
}

fn state(state: WallState) -> &'static str {
    match state {
        WallState::Plastic => "plastic",
        WallState::Partial => "partial",
        WallState::Elastic => "elastic",
        WallState::Effective => "effective",
        WallState::Slender => "slender",
    }
}
