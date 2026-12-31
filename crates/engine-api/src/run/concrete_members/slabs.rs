//! Slabs of `concrete_design`: what the bars of each face need at every point of their shells,
//! and what two sections resist.
//!
//! [`points`] reads the forces, or shares them over a column, and [`front`] keeps those that
//! can govern. [`punching`] takes the shear around each column.
mod beams;
mod deflections;
mod front;
mod points;
pub(in crate::run) mod punching;

use self::front::{Front, Pair};
use self::points::{visit, Point, Sample};
use super::forces::{number, results};
use super::*;
use crate::concrete_sections::{Choice, Input};
use crate::concrete_slabs::{Panel, Slab, Spot};
use engine_core::math;
pub(super) use engine_design::slab::strip_utilization;
use engine_design::slab::{Demand, StripStrength};

pub(super) const FACES: [&str; 2] = ["bottom", "top"];
pub(super) const DIRECTIONS: [&str; 2] = ["along", "across"];

/// Largest value and its point.
type Most<'a> = Option<(f64, Point<'a>)>;
/// By direction of the bars and face.
type Fronts<'a> = [[Front<'a>; 2]; 2];

fn take<'a>(most: &mut Most<'a>, value: f64, point: Point<'a>) {
    if value > most.map_or(0.0, |(v, _)| v) {
        *most = Some((value, point));
    }
}

/// One record per slab. `members` has the sections of each check of `members` and the options
/// that they took.
pub(super) fn execute(
    (e, options): (&input::Execution, &Options),
    members: (&[Built], &[Choice]),
    cancel: &CancelToken,
    document: &Value,
    watched: Vec<Value>,
    unchecked: &mut Vec<Unchecked>,
) -> Result<Vec<Value>, Failure> {
    let mut watched = watched.into_iter();
    let mut found = Vec::with_capacity(options.slabs.len());
    let mut taken = Vec::with_capacity(options.slabs.len());
    for Object(slab) in &options.slabs {
        let spots = slab.spots(e)?;
        let mut run = Run {
            e,
            slab,
            spots: &spots,
            document,
            cancel,
            webs: None,
        };
        let compared = run.compare(options, unchecked);
        let (mut record, choices) = compared.map_err(|f| f.with("slab_id", &json!(slab.id)))?;
        if slab.columns.iter().any(|c| c.0.punching.is_some()) {
            record["punching"] = json!(punching::execute(e, slab, document, &mut watched)?);
        }
        found.push(record);
        taken.push(choices);
    }
    // They need the bars that every slab took.
    for (Object(slab), record) in options.slabs.iter().zip(&mut found) {
        if let Some(Object(asked)) = &slab.deflections {
            let deflected =
                deflections::execute(e, (slab, asked), options, (&taken, members), cancel);
            let deflected = deflected.map_err(|f| f.with("slab_id", &json!(slab.id)))?;
            record["deflections"] = json!(deflected);
        }
    }
    Ok(found)
}

/// Sections of a slab along and across, with the bars that they took. Empty without `sections`.
type Taken<'a> = Vec<(&'a Input, Choice)>;

/// How the bars of both directions share the torsion at a point.
#[derive(Clone, Copy, PartialEq)]
enum Sharing {
    /// With the least steel; no face counts on less than zero.
    Least,
    /// Each direction takes all of it. Bars of one face alone, pulled at mid depth, resist
    /// this way with the moment that stretches them.
    Apart,
}

/// Values that rounding leaves, for moments and for tensions, per unit width.
#[derive(Clone, Copy)]
struct Least {
    moment: f64,
    tension: f64,
}

impl Least {
    fn clean(self, mut demand: Demand) -> Demand {
        for tension in &mut demand.tension {
            if *tension <= self.tension {
                *tension = 0.0;
            }
        }
        demand
    }
}

/// What the sections of both directions resist, per unit width.
struct Resisted {
    strips: [StripStrength; 2],
    /// To shear, if both sections have it.
    shear: Option<[f64; 2]>,
}

/// Which results load the slab.
#[derive(Clone, Copy)]
enum Load {
    Strength,
    Service,
}

struct Run<'a, 'd> {
    e: &'a input::Execution,
    slab: &'a Slab,
    spots: &'a [Spot<'a>],
    document: &'d Value,
    cancel: &'d CancelToken,
    /// Sections with the stirrups whose struts pull the bars in [`Load::Strength`].
    webs: Option<[Built; 2]>,
}

impl<'a> Run<'a, '_> {
    fn compare<'o>(
        &mut self,
        options: &'o Options,
        unchecked: &mut Vec<Unchecked>,
    ) -> Result<(Value, Taken<'o>), Failure> {
        let slab = self.slab;
        let mut least = self.least(Load::Strength)?;
        let mut pulled: Most<'_> = None;
        let mut sheared: [Most<'_>; 2] = [None; 2];
        self.visit(Load::Strength, |s| {
            for tension in least.clean(s.demand).tension {
                take(&mut pulled, tension, s.point);
            }
            for (most, force) in sheared.iter_mut().zip(self.sheared(&s)) {
                take(most, force, s.point);
            }
            Ok(())
        })?;
        let sections = slab.sections(options)?;
        let shear = sheared.map(|most| most.map_or(0.0, |(v, _)| v));
        // Without a strength, the largest one.
        let governs = usize::from(shear[1] > shear[0]);
        let unresisted = sheared[governs].map(|(force, point)| {
            let mut place = point.record();
            place["force"] = json!(force);
            if self.is_ribbed() {
                place["direction"] = json!(DIRECTIONS[governs]);
            }
            (force, place)
        });
        if let (Some(sections), true) = (&sections, slab.shear_tension) {
            let first = self.stirrups(options, sections[0], shear[0])?;
            let second = self.stirrups(options, sections[1], shear[1])?;
            self.webs = Some([first, second]);
            least = self.least(Load::Strength)?;
        }
        let mut fronts = self.fronts(Load::Strength, least, Sharing::Least)?;
        let service_least = self.least(Load::Service)?;
        let in_service = self.fronts(Load::Service, service_least, Sharing::Least)?;
        let mut record = json!({"slab": slab.id});
        if let Some((force, point)) = pulled {
            record["tension"] = point.record();
            record["tension"]["force"] = json!(force);
        }
        let Some(sections) = sections else {
            record["required"] = json!(required(&fronts, None));
            if let Some((_, place)) = unresisted {
                record["shear"] = place;
            }
            return Ok((record, Vec::new()));
        };
        // With the area of their bars, or infinity if they are not enough.
        let take = |fronts: &Fronts<'_>| -> Result<(Vec<Chosen>, f64), Failure> {
            let mut taken = Vec::with_capacity(2);
            let mut steel = 0.0;
            for (i, section) in sections.iter().enumerate() {
                let chosen = self.choose(options, section, &fronts[i], &in_service[i], shear[i])?;
                if !bends(&chosen.parts, &fronts[i])? {
                    steel = f64::INFINITY;
                }
                steel += chosen
                    .record
                    .as_ref()
                    .map_or(0.0, |r| number(&r["bar_area"]));
                taken.push(chosen);
            }
            Ok((taken, steel))
        };
        let (mut taken, steel) = take(&fronts)?;
        if fronts.iter().any(stretched) {
            let apart = self.fronts(Load::Strength, least, Sharing::Apart)?;
            let (other, less) = take(&apart)?;
            if less < steel {
                (fronts, taken) = (apart, other);
            }
        }
        let mut parts = Vec::with_capacity(2);
        let mut choices = Vec::with_capacity(2);
        let mut strips = Vec::with_capacity(2);
        for (i, (section, chosen)) in sections.into_iter().zip(taken).enumerate() {
            let strip = strip(&chosen.parts, stretched(&fronts[i]))?;
            for (face, resisted) in strip.at(0.0).unwrap_or([0.0; 2]).iter().enumerate() {
                if *resisted == 0.0 && fronts[i][face].pairs().iter().any(|p| p.moment > 0.0) {
                    let text = format!(
                        "slab {}: section {} resists nothing with its {} face stretched.",
                        slab.id, section.id, FACES[face]
                    );
                    return Err(EngineError::new("ENG-E-0010", text).into());
                }
            }
            if let Some(options) = &chosen.record {
                record["chosen"][DIRECTIONS[i]] = options.clone();
            }
            strips.push(strip);
            choices.push((section, chosen.choice));
            parts.push((section, chosen.parts));
        }
        let (Ok(strips), [(first, one), (second, other)]) =
            (<[StripStrength; 2]>::try_from(strips), parts.as_slice())
        else {
            return Err(EngineError::new("ENG-E-0012", "A slab needs two sections.").into());
        };
        let web = [shear_strength(one)?, shear_strength(other)?];
        let resisted = Resisted {
            strips,
            shear: web[0].zip(web[1]).map(|(a, b)| [a, b]),
        };
        record["required"] = json!(required(&fronts, Some(&resisted.strips)));
        self.strength(&mut record, &resisted, least)?;
        if let (Some((force, place)), None) = (unresisted, resisted.shear) {
            record["shear"] = place;
            unchecked.push(Unchecked {
                place: format!("slab {}, sections {} and {}", slab.id, first.id, second.id),
                size: force,
                forces: format!("V {force:.4e} N/m"),
            });
        }
        let services = [(*first, one), (*second, other)];
        service(&mut record, &services, &in_service)?;
        Ok((record, choices))
    }

    fn visit(
        &self,
        load: Load,
        mut each: impl FnMut(Sample<'a>) -> Result<(), EngineError>,
    ) -> Result<(), Failure> {
        let (names, webs) = match load {
            Load::Strength => (&self.slab.strength, self.webs.as_ref()),
            Load::Service => (&self.slab.service, None),
        };
        visit(
            self.e,
            self.slab,
            self.spots,
            names,
            self.document,
            self.cancel,
            |mut s| {
                if let Some(webs) = webs {
                    let added = self.shear_tension(webs, self.sheared(&s), s.shear)?;
                    s.demand.tension = [0, 1].map(|i| s.demand.tension[i] + added[i]);
                }
                each(s)
            },
        )
    }

    fn is_ribbed(&self) -> bool {
        self.spots
            .first()
            .is_some_and(|spot| spot.panel().is_ribbed())
    }

    /// Shear that the section of each direction has to resist at a point: ribs take their own,
    /// and a solid slab the whole one, in its direction.
    fn sheared(&self, s: &Sample<'_>) -> [f64; 2] {
        if s.panel.is_ribbed() {
            s.shear
        } else {
            [math::hypot(s.shear[0], s.shear[1]); 2]
        }
    }

    /// Tension per width that the struts of shear give to the bars of each direction. The
    /// truss follows the `whole` shear of [`Self::sheared`], whose direction shares its
    /// tension.
    fn shear_tension(
        &self,
        webs: &[Built; 2],
        whole: [f64; 2],
        shear: [f64; 2],
    ) -> Result<[f64; 2], EngineError> {
        let mut tension = [0.0; 2];
        let shears = whole.into_iter().zip(shear);
        for ((tension, parts), (whole, own)) in tension.iter_mut().zip(webs).zip(shears) {
            if whole > 0.0 {
                let pull = pull(parts, whole)?;
                // Bars that are not normal to each other have no such share: each takes all.
                let share = if self.slab.is_skew() {
                    1.0
                } else {
                    own / whole
                };
                *tension = pull * share;
            }
        }
        Ok(tension)
    }

    /// A section with the stirrups that the largest shear needs, which do not depend on its
    /// bars.
    fn stirrups(&self, options: &Options, section: &Input, shear: f64) -> Result<Built, Failure> {
        let resists = |parts: &Built| resists_shear(parts, shear);
        Ok(choose(options, section, self.cancel, resists, |_| Ok(true))?.parts)
    }

    /// Rounding of the forces beside the largest ones.
    fn least(&self, load: Load) -> Result<Least, Failure> {
        let (mut moment, mut tension) = (0.0_f64, 0.0_f64);
        self.visit(load, |s| {
            let m = s.demand.moments;
            moment = [m.x, m.y, m.xy].iter().fold(moment, |a, v| a.max(v.abs()));
            tension = s.demand.tension.iter().fold(tension, |a, v| a.max(*v));
            Ok(())
        })?;
        let thickness = self.spots.iter().map(|spot| spot.panel().thickness);
        let thickness = thickness.fold(f64::INFINITY, f64::min);
        Ok(Least {
            moment: ROUNDING * moment.max(tension * thickness),
            tension: ROUNDING * tension.max(moment / thickness),
        })
    }

    /// The pairs that can govern each face of the bars in each direction.
    fn fronts(&self, load: Load, least: Least, sharing: Sharing) -> Result<Fronts<'a>, Failure> {
        let mut fronts = Fronts::default();
        self.visit(load, |s| {
            let demand = least.clean(s.demand);
            let needs = needs(&s, &demand, sharing)?;
            for i in directions(s.only) {
                for (face, row) in needs.iter().enumerate() {
                    let tension = demand.tension[i];
                    let moment = if row[i].abs() > least.moment {
                        row[i]
                    } else {
                        0.0
                    };
                    if moment > 0.0 || tension > 0.0 {
                        fronts[i][face].add(Pair {
                            tension,
                            moment,
                            point: s.point,
                        });
                    }
                }
            }
            Ok(())
        })?;
        Ok(fronts)
    }

    /// The least bars that resist every pair, with the stirrups for the largest shear, which
    /// is enough for its parts in both directions.
    fn choose(
        &self,
        options: &Options,
        section: &Input,
        strength: &[Front<'_>; 2],
        cracking: &[Front<'_>; 2],
        shear: f64,
    ) -> Result<Chosen, Failure> {
        let asked = section.service.as_ref().map(|s| &s.0);
        choose(
            options,
            section,
            self.cancel,
            |parts| resists_shear(parts, shear),
            |parts| {
                if !bends(parts, strength)? {
                    return Ok(false);
                }
                for (force, ..) in states(parts, cracking) {
                    if !cracks_fit(asked, parts, force)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            },
        )
    }

    /// Adds where the bars, and the concrete to shear, are closest to their strength.
    fn strength(
        &self,
        record: &mut Value,
        resisted: &Resisted,
        least: Least,
    ) -> Result<(), Failure> {
        let mut worst: Option<(f64, Value)> = None;
        let mut sheared: Option<(f64, Value)> = None;
        self.visit(Load::Strength, |s| {
            let demand = least.clean(s.demand);
            let needs = needs(&s, &demand, Sharing::Least)?;
            let most = worst.as_ref().map_or(0.0, |(most, _)| *most);
            // Most points resist at the scale of the worst one, and that is fast to see.
            let resists = |i: usize| {
                let left = resisted.strips[i].at(demand.tension[i] / most);
                left.is_some_and(|r| (0..2).all(|face| r[face] >= needs[face][i] / most))
            };
            if most == 0.0 || !directions(s.only).all(resists) {
                let share = share(&s, &demand, needs, &resisted.strips)?;
                if share > most || worst.is_none() {
                    let mut place = s.point.record();
                    place["utilization"] = json!(share);
                    place["moments"] = json!(s.panel.along(demand.moments));
                    if demand.tension != [0.0; 2] {
                        place["tension"] = json!(demand.tension);
                    }
                    if let Some(i) = s.only {
                        place["direction"] = json!(DIRECTIONS[i]);
                    }
                    worst = Some((share, place));
                }
            }
            if let Some([along, across]) = resisted.shear {
                let force = self.sheared(&s);
                let shares = [s.shear[0] / along, s.shear[1] / across];
                let governs = usize::from(shares[1] > shares[0]);
                let share = if s.panel.is_ribbed() {
                    shares[governs]
                } else if self.slab.is_skew() {
                    force[0] / along.min(across)
                } else {
                    math::hypot(shares[0], shares[1])
                };
                if share > sheared.as_ref().map_or(0.0, |(most, _)| *most) {
                    let mut place = s.point.record();
                    place["force"] = json!(force[governs]);
                    place["utilization"] = json!(share);
                    if s.panel.is_ribbed() {
                        place["direction"] = json!(DIRECTIONS[governs]);
                    }
                    sheared = Some((share, place));
                }
            }
            Ok(())
        })?;
        if let Some((_, place)) = worst {
            record["strength"] = place;
        }
        if let Some((_, place)) = sheared {
            record["shear"] = place;
        }
        Ok(())
    }
}

fn directions(only: Option<usize>) -> std::ops::Range<usize> {
    only.map_or(0..2, |i| i..i + 1)
}

/// Moments for the bars, by face and direction. Over a column each direction has its own
/// place, so none counts on the other.
fn needs(s: &Sample<'_>, demand: &Demand, sharing: Sharing) -> Result<[[f64; 2]; 2], EngineError> {
    let mesh = &s.panel.mesh;
    let apart = s.only.is_some() || (sharing == Sharing::Apart && demand.tension != [0.0; 2]);
    let found = if apart {
        mesh.apart(demand.moments)?
    } else {
        mesh.required(demand.moments)?
    };
    Ok([found.positive, found.negative])
}

/// Whether a section resists every pair of its direction.
fn bends(parts: &Built, fronts: &[Front<'_>; 2]) -> Result<bool, EngineError> {
    let strip = strip(parts, stretched(fronts))?;
    let resists = |pair: &Pair<'_>, face: usize| {
        let left = strip.at(pair.tension);
        left.is_some_and(|left| left[face] >= pair.moment)
    };
    let mut faces = fronts.iter().enumerate();
    Ok(faces.all(|(face, front)| front.pairs().iter().all(|pair| resists(pair, face))))
}

fn stretched(fronts: &[Front<'_>; 2]) -> bool {
    let mut pairs = fronts.iter().flat_map(Front::pairs);
    pairs.any(|p| p.tension > 0.0)
}

pub(super) fn strip(parts: &Built, tension: bool) -> Result<StripStrength, EngineError> {
    let strength = parts.strength.as_ref();
    let strength = strength
        .ok_or_else(|| EngineError::new("ENG-E-0012", "A slab section has no strength."))?;
    StripStrength::new(strength, tension)
}

/// Shear per width that a section resists, or `None` if nothing in it does.
pub(in crate::run) fn shear_strength(parts: &Built) -> Result<Option<f64>, EngineError> {
    let Some(shear) = &parts.shear else {
        return Ok(None);
    };
    let whole = shear.strength(1)?;
    Ok(whole.map(|whole| whole / width(parts)))
}

pub(in crate::run) fn resists_shear(parts: &Built, shear: f64) -> Result<bool, EngineError> {
    Ok(shear_strength(parts)?.is_none_or(|strength| shear <= strength))
}

/// Use of the bars at a point.
fn share(
    s: &Sample<'_>,
    demand: &Demand,
    needs: [[f64; 2]; 2],
    strips: &[StripStrength; 2],
) -> Result<f64, EngineError> {
    let found = match s.only {
        Some(i) => strip_utilization([needs[0][i], needs[1][i]], demand.tension[i], &strips[i])?,
        None => {
            let [first, second] = strips;
            s.panel
                .mesh
                .utilization_with_tension(demand, [first, second])?
        }
    };
    if let Some(share) = found {
        return Ok(share);
    }
    // Only rounding asks for bars that are not there.
    let mut most = 0.0_f64;
    for i in directions(s.only) {
        let resisted = strips[i].at(0.0).unwrap_or([0.0; 2]);
        for (face, r) in resisted.iter().enumerate().filter(|(_, r)| **r > 0.0) {
            most = most.max(needs[face][i] / r);
        }
    }
    Ok(most)
}

/// Largest moment for the bars of each face and direction that need it.
fn required(fronts: &Fronts<'_>, strips: Option<&[StripStrength; 2]>) -> Vec<Value> {
    let mut all = Vec::with_capacity(4);
    for (face, name) in FACES.iter().enumerate() {
        for (i, direction) in DIRECTIONS.iter().enumerate() {
            // The last pair has the largest moment.
            let last = fronts[i][face].pairs().last();
            let Some(pair) = last.filter(|p| p.moment > 0.0) else {
                continue;
            };
            let mut entry = pair.point.record();
            entry["face"] = json!(name);
            entry["direction"] = json!(direction);
            entry["moment"] = json!(pair.moment);
            if pair.tension > 0.0 {
                entry["tension"] = json!(pair.tension);
            }
            if let Some(strips) = strips {
                let left = strips[i].at(pair.tension).map_or(0.0, |r| r[face]);
                entry["resisted"] = json!(left.max(0.0));
            }
            all.push(entry);
        }
    }
    all
}

/// Tension per width that the struts of a shear per width give to the bars; none without a web.
pub(in crate::run) fn pull(parts: &Built, shear: f64) -> Result<f64, EngineError> {
    let Some(web) = &parts.shear else {
        return Ok(0.0);
    };
    let width = width(parts);
    Ok(web.usage([0.0, shear * width], 0.0)?.longitudinal / width)
}

/// Width of a section, across its bars.
pub(in crate::run) fn width(parts: &Built) -> f64 {
    parts.strength.as_ref().map_or(0.0, |s| s.height(0.0))
}

/// Forces `[N, My, Mz]` on a section in service, with their face and pair. Where the bars of a
/// face have no moment, those of the other one say it all. The tension acts at the middle of
/// the depth, and the section takes its moment about its own origin.
fn states<'f>(parts: &Built, fronts: &'f [Front<'f>; 2]) -> Vec<([f64; 3], usize, &'f Pair<'f>)> {
    let width = width(parts);
    let middle = parts.service.as_ref().map_or(0.0, |s| s.middle());
    let mut all = Vec::new();
    for (face, sense) in [(0, -1.0), (1, 1.0)] {
        for pair in fronts[face].pairs().iter().filter(|p| p.moment > 0.0) {
            let tension = pair.tension * width;
            let moment = sense * pair.moment * width + tension * middle;
            let force = [tension, moment, 0.0];
            all.push((force, face, pair));
        }
    }
    all
}

/// Adds the largest stresses and cracks.
fn service(
    record: &mut Value,
    sections: &[(&Input, &Built); 2],
    fronts: &Fronts<'_>,
) -> Result<(), Failure> {
    let (mut concrete, mut steel, mut cracks) = <(Worst, Worst, Worst)>::default();
    for (i, (input, parts)) in sections.iter().enumerate() {
        let (Some(section), Some(Object(limits))) = (&parts.service, &input.service) else {
            continue;
        };
        for (force, face, pair) in states(parts, &fronts[i]) {
            let at = |error: EngineError| {
                let error = error.with("section_id", input.id.as_str());
                within(format!("section {}, shell {}", input.id, pair.point.shell))(error)
            };
            let state = section.service_state(force).map_err(at)?;
            let entry = |key: &str, value: f64| {
                let mut entry = pair.point.record();
                entry["face"] = json!(FACES[face]);
                entry["direction"] = json!(DIRECTIONS[i]);
                entry["moment"] = json!(pair.moment);
                if pair.tension > 0.0 {
                    entry["tension"] = json!(pair.tension);
                }
                entry[key] = json!(value);
                entry
            };
            let most = state
                .concrete_stress
                .iter()
                .fold(0.0, |m: f64, s| m.max(*s));
            concrete.add(most, || entry("stress", most));
            let most = state.bars.iter().fold(0.0, |m: f64, b| m.max(b[1]));
            steel.add(most, || entry("stress", most));
            if let Some(width) = widest_crack(limits, section, &state).map_err(at)? {
                cracks.add(width, || entry("width", width));
            }
        }
    }
    concrete.write(record, "concrete_stress");
    steel.write(record, "steel_stress");
    cracks.write(record, "crack_width");
    Ok(())
}
