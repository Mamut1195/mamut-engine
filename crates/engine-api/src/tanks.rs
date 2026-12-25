//! `tanks`: cylindrical walls, rectangular cells, flotation, and the liquid in an earthquake.
//!
//! Here are the input and its checks, turned into what `engine-hydro` takes. [`crate::run`]
//! calculates. The method needs no structure.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::{string_enum, Execution, Object};
use engine_analysis::spectrum::{Extrapolation, Interpolation, SpectrumUnits, TabulatedSpectrum};
use engine_core::{EResult, EngineError};
use engine_geo::earth_pressure::{self, Distribution};
use engine_hydro::tank::{self, Basin, BasinPlan, Edge, Liquid, Rule, Temperature};
use serde::Deserialize;

/// Points where the results are written, both ends included.
const STATIONS: std::ops::RangeInclusive<usize> = 2..=1001;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    #[serde(default)]
    pub walls: Vec<Object<Wall>>,
    #[serde(default)]
    pub cells: Vec<Object<Cells>>,
    #[serde(default)]
    pub flotation: Vec<Object<Flotation>>,
    #[serde(default)]
    pub liquids: Vec<Object<Contents>>,
    #[serde(default)]
    pub elevated: Vec<Object<Elevated>>,
}

string_enum!(Hold {
    Free => "free", Hinged => "hinged", Fixed => "fixed", Elastic => "elastic",
});

/// Cylindrical wall, per metre.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Wall {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    radius: f64,
    pub height: f64,
    young: f64,
    poisson: f64,
    #[serde(default, deserialize_with = "optional")]
    expansion: Option<f64>,
    /// The same at every depth, m; or else `thicknesses`.
    #[serde(default, deserialize_with = "optional")]
    thickness: Option<f64>,
    /// `[depth, thickness]` from the top to the base, m.
    #[serde(default)]
    thicknesses: Vec<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    top: Option<Hold>,
    base: Hold,
    /// Against the rotation of an elastic base, N·m/m/rad.
    #[serde(default, deserialize_with = "optional")]
    base_stiffness: Option<f64>,
    loads: Vec<Object<WallLoad>>,
    pub cases: Vec<Object<WallCase>>,
    #[serde(default = "twenty_one")]
    pub stations: usize,
}

pub(crate) fn twenty_one() -> usize {
    21
}

pub(crate) fn eleven() -> usize {
    11
}

/// One of its three.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WallLoad {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    #[serde(default, deserialize_with = "optional")]
    liquid: Option<Object<StillLiquid>>,
    #[serde(default)]
    pressures: Vec<Object<Segment>>,
    #[serde(default, deserialize_with = "optional")]
    temperature: Option<Object<Warmth>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StillLiquid {
    /// Of its surface below the top of the wall, m.
    #[serde(default)]
    surface: f64,
    unit_weight: f64,
}

/// Pressure along a straight line between two depths, positive outward.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Segment {
    top: f64,
    bottom: f64,
    at_top: f64,
    at_bottom: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Warmth {
    #[serde(default)]
    mean: f64,
    #[serde(default)]
    inner_minus_outer: f64,
}

/// Loads that act together; one that it does not name does not act.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WallCase {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub factors: Vec<Object<LoadFactor>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LoadFactor {
    load: String,
    factor: f64,
}

/// Rectangular tank.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Cells {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    along_x: Vec<f64>,
    along_y: Vec<f64>,
    height: f64,
    /// Of the liquid, N/m³.
    pub unit_weight: f64,
    /// On the outer walls, by depth below their top, positive inward.
    #[serde(default)]
    outside: Vec<Object<Segment>>,
    pub fillings: Vec<Object<Filling>>,
}

string_enum!(Arrangement {
    Full => "full", Empty => "empty", Alternate => "alternate", AlternateOther => "alternate_other",
});

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Filling {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// With `depth`, or else `depths`.
    #[serde(default, deserialize_with = "optional")]
    arrangement: Option<Arrangement>,
    /// Of the liquid in the full cells, m.
    #[serde(default, deserialize_with = "optional")]
    depth: Option<f64>,
    /// One per cell, first along x, m.
    #[serde(default)]
    depths: Vec<f64>,
    /// Whether `outside` acts.
    #[serde(default, deserialize_with = "optional")]
    pub outside: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Flotation {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Of the underside of the floor, m².
    pub area: f64,
    pub water_unit_weight: f64,
    /// Of the weight.
    #[serde(default = "whole")]
    pub resistance_factor: f64,
    pub states: Vec<Object<Floating>>,
}

fn whole() -> f64 {
    1.0
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Floating {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Of all that is there, N.
    pub weight: f64,
    /// Of the ground water above the underside, m.
    pub head: f64,
}

string_enum!(Method { Housner => "housner", Potential => "potential" });
string_enum!(Combine { Srss => "srss", Sum => "sum" });

impl Combine {
    pub fn rule(self) -> Rule {
        match self {
            Self::Srss => Rule::Srss,
            Self::Sum => Rule::Sum,
        }
    }
}

/// Liquid of a tank in an earthquake.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Contents {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Along the motion, with `width`; or else `radius`.
    #[serde(default, deserialize_with = "optional")]
    length: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    width: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    radius: Option<f64>,
    pub depth: f64,
    density: f64,
    #[serde(default = "standard_gravity")]
    gravity: f64,
    method: Method,
    /// Of the sloshing, for `potential`.
    #[serde(default, deserialize_with = "optional")]
    modes: Option<usize>,
    #[serde(default, deserialize_with = "optional")]
    combine: Option<Combine>,
    #[serde(default)]
    pub motions: Vec<Object<Motion>>,
    /// Of the wall above the surface, m.
    #[serde(default, deserialize_with = "optional")]
    pub freeboard: Option<f64>,
    #[serde(default = "eleven")]
    pub stations: usize,
}

fn standard_gravity() -> f64 {
    9.806_65
}

/// Accelerations, m/s².
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Motion {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub impulsive: f64,
    /// One per convective mass, or else `spectrum`.
    #[serde(default)]
    convective: Vec<f64>,
    /// `[period, acceleration]`, for the sloshing.
    #[serde(default)]
    spectrum: Vec<[f64; 2]>,
    #[serde(default)]
    pub vertical: f64,
}

/// Tank on a support, with one of `liquids`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Elevated {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    liquid: String,
    /// Of the container and the part of the support that moves with it, kg.
    pub structure_mass: f64,
    /// Of that mass above the base of the support, m.
    pub structure_height: f64,
    /// Of the floor of the liquid above the base of the support, m.
    pub floor_height: f64,
    support_stiffness: f64,
    pub combine: Combine,
    pub motions: Vec<Object<Shake>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Shake {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Of the slow and of the fast mode, m/s², or else `spectrum`.
    #[serde(default)]
    accelerations: Vec<f64>,
    #[serde(default)]
    spectrum: Vec<[f64; 2]>,
}

pub(crate) fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

pub(crate) fn missing(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

/// Not empty, and with IDs of its own.
pub(crate) fn listed<'a>(
    key: &str,
    what: &str,
    ids: impl ExactSizeIterator<Item = &'a String>,
) -> EResult<()> {
    if ids.len() == 0 {
        return Err(invalid(format!("it needs at least one of `{key}`.")));
    }
    unique(what, ids)
}

pub(crate) fn check_stations(count: usize) -> EResult<()> {
    if !STATIONS.contains(&count) {
        return Err(invalid(format!(
            "`stations` must be from {} to {}.",
            STATIONS.start(),
            STATIONS.end()
        )));
    }
    Ok(())
}

fn distribution(segments: &[Object<Segment>]) -> EResult<Distribution> {
    let segment = |Object(s): &Object<Segment>| earth_pressure::Segment {
        top: s.top,
        bottom: s.bottom,
        at_top: s.at_top,
        at_bottom: s.at_bottom,
    };
    Distribution::new(segments.iter().map(segment).collect())
}

/// The accelerations given, or those of a spectrum, straight between its points.
fn accelerations(
    given: &[f64],
    spectrum: &[[f64; 2]],
    periods: &[f64],
    key: &str,
) -> EResult<Vec<f64>> {
    if given.is_empty() == spectrum.is_empty() {
        return Err(invalid(format!("it needs either `{key}` or `spectrum`.")));
    }
    if spectrum.is_empty() {
        if given.len() != periods.len() {
            return Err(invalid(format!(
                "`{key}` needs {} values, one per mode, the slowest first.",
                periods.len()
            )));
        }
        return Ok(given.to_vec());
    }
    let pairs: Vec<_> = spectrum.iter().map(|p| (p[0], p[1])).collect();
    let table = TabulatedSpectrum::new(
        &pairs,
        SpectrumUnits::PeriodSecondsAccelerationMetersPerSecondSquared,
        0.0,
        Interpolation::Linear,
        Extrapolation::Error,
    )
    .map_err(within("spectrum".into()))?;
    let read = |&period: &f64| {
        table
            .acceleration(period)
            .map_err(within(format!("spectrum at the period {period} s")))
    };
    periods.iter().map(read).collect()
}

/// A wall under one of its loads alone.
pub(crate) struct Solved {
    pub pressure: Option<Distribution>,
    forces: Forces,
}

enum Forces {
    Uniform(tank::UniformWall),
    Varying(tank::VaryingWall),
}

impl Solved {
    pub fn at(&self, depth: f64) -> EResult<tank::WallForces> {
        match &self.forces {
            Forces::Uniform(wall) => wall.at(depth),
            Forces::Varying(wall) => wall.at(depth),
        }
    }
}

impl WallCase {
    /// Factor and place of each load.
    pub fn parts(&self, wall: &Wall) -> EResult<Vec<(f64, usize)>> {
        let mut parts: Vec<(f64, usize)> = Vec::with_capacity(self.factors.len());
        for Object(f) in &self.factors {
            let place = wall.loads.iter().position(|l| l.0.id == f.load);
            let place = place.ok_or_else(|| missing(format!("load {} is missing.", f.load)))?;
            if parts.iter().any(|p| p.1 == place) {
                return Err(invalid(format!("load {} appears twice.", f.load)));
            }
            if !f.factor.is_finite() {
                return Err(invalid("`factor` must be finite."));
            }
            parts.push((f.factor, place));
        }
        if parts.is_empty() {
            return Err(invalid("it needs at least one of `factors`."));
        }
        Ok(parts)
    }
}

impl Wall {
    pub fn shell(&self) -> EResult<tank::Wall> {
        if self.base_stiffness.is_some() != matches!(self.base, Hold::Elastic) {
            return Err(invalid("`base_stiffness` goes with an elastic `base`."));
        }
        let edge = |hold| match hold {
            Hold::Free => Edge::Free,
            Hold::Hinged => Edge::Hinged,
            Hold::Fixed => Edge::Fixed,
            Hold::Elastic => Edge::Elastic {
                rotation: self.base_stiffness.unwrap_or(0.0),
            },
        };
        if matches!(self.top, Some(Hold::Elastic)) {
            return Err(invalid("`top` must be free, hinged, or fixed."));
        }
        Ok(tank::Wall {
            radius: self.radius,
            height: self.height,
            young: self.young,
            poisson: self.poisson,
            expansion: self.expansion.unwrap_or(0.0),
            top: self.top.map_or(Edge::Free, edge),
            base: edge(self.base),
        })
    }

    /// Least thickness, and the depths where thickness or pressure may jump.
    pub fn jumps(&self, solved: &[Solved]) -> (f64, Vec<f64>) {
        let all = self.thicknesses.iter();
        let thinnest = self.thickness.unwrap_or(f64::INFINITY);
        let thinnest = all.clone().fold(thinnest, |least, p| least.min(p[1]));
        let pressures = solved.iter().flat_map(|s| &s.pressure);
        let ends = pressures.flat_map(|p| p.segments().iter().flat_map(|s| [s.top, s.bottom]));
        (thinnest, all.map(|p| p[0]).chain(ends).collect())
    }

    /// Each load alone, in their order: the wall is linear.
    pub fn solve(&self, shell: &tank::Wall) -> EResult<Vec<Solved>> {
        if self.thickness.is_some() != self.thicknesses.is_empty() {
            return Err(invalid("it needs either `thickness` or `thicknesses`."));
        }
        let solve = |Object(load): &Object<WallLoad>| {
            let place = within(format!("load {}", load.id));
            let (pressure, warmth) = self.load(load).map_err(&place)?;
            let forces = match self.thickness {
                Some(t) => shell
                    .solve_uniform(t, pressure.as_ref(), warmth)
                    .map(Forces::Uniform),
                None => shell
                    .solve_varying(&self.thicknesses, pressure.as_ref(), warmth)
                    .map(Forces::Varying),
            };
            let forces = forces.map_err(place)?;
            Ok(Solved { pressure, forces })
        };
        self.loads.iter().map(solve).collect()
    }

    fn load(&self, load: &WallLoad) -> EResult<(Option<Distribution>, Temperature)> {
        let none = Temperature::default();
        match (&load.liquid, &load.pressures[..], &load.temperature) {
            (Some(Object(l)), [], None) => {
                let liquid = tank::hydrostatic(l.surface, self.height, l.unit_weight)?;
                Ok((Some(liquid), none))
            }
            (None, segments @ [_, ..], None) => Ok((Some(distribution(segments)?), none)),
            (None, [], Some(Object(t))) => {
                if self.expansion.is_none() {
                    return Err(missing("the wall needs `expansion`."));
                }
                let warmth = Temperature {
                    mean: t.mean,
                    inner_minus_outer: t.inner_minus_outer,
                };
                Ok((None, warmth))
            }
            _ => Err(invalid(
                "it needs one of `liquid`, `pressures`, and `temperature`.",
            )),
        }
    }

    fn check(&self) -> EResult<()> {
        check_stations(self.stations)?;
        listed("loads", "load", self.loads.iter().map(|l| &l.0.id))?;
        listed("cases", "case", self.cases.iter().map(|c| &c.0.id))?;
        let mut used = vec![false; self.loads.len()];
        for Object(case) in &self.cases {
            let parts = case.parts(self);
            for (_, load) in parts.map_err(within(format!("case {}", case.id)))? {
                used[load] = true;
            }
        }
        if let Some(i) = used.iter().position(|used| !used) {
            return Err(invalid(format!(
                "no case has the load {}; add it, or leave the load out.",
                self.loads[i].0.id
            )));
        }
        self.solve(&self.shell()?)?;
        Ok(())
    }
}

impl Cells {
    pub fn build(&self) -> tank::Cells {
        tank::Cells {
            along_x: self.along_x.clone(),
            along_y: self.along_y.clone(),
            height: self.height,
        }
    }

    /// On the outer walls, if there is anything.
    pub fn outside(&self) -> EResult<Option<Distribution>> {
        if self.outside.is_empty() {
            return Ok(None);
        }
        let found = distribution(&self.outside).map_err(within("outside".into()))?;
        if found.height() < self.height * (1.0 - 1e-9) {
            return Err(invalid(format!(
                "`outside` must reach the foot of the walls, at {} m.",
                self.height
            )));
        }
        Ok(Some(found))
    }

    fn check(&self) -> EResult<()> {
        let cells = self.build();
        // The cell count of a mistaken input must not reach the memory.
        if self.along_x.len().saturating_mul(self.along_y.len()) > crate::MAX_JSON_ARRAY_ITEMS {
            return Err(invalid("it has too many cells."));
        }
        let outside = self.outside()?;
        listed("fillings", "filling", self.fillings.iter().map(|f| &f.0.id))?;
        for Object(filling) in &self.fillings {
            let place = within(format!("filling {}", filling.id));
            if filling.outside.is_some() != outside.is_some() {
                return Err(place(missing(
                    "`outside` says whether the pressure outside acts, and goes with `outside` in its tank.",
                )));
            }
            let depths = filling.depths(&cells).map_err(&place)?;
            cells.floors(&depths, self.unit_weight).map_err(&place)?;
        }
        Ok(())
    }
}

impl Filling {
    /// Of the liquid in each cell, m.
    pub fn depths(&self, cells: &tank::Cells) -> EResult<Vec<f64>> {
        let filling =
            match (self.arrangement, &self.depths[..], self.depth) {
                (None, [_, ..], None) => return Ok(self.depths.clone()),
                (Some(Arrangement::Empty), [], None) => tank::Filling::Empty,
                (Some(Arrangement::Full), [], Some(_)) => tank::Filling::Full,
                (Some(Arrangement::Alternate), [], Some(_)) => tank::Filling::Alternate,
                (Some(Arrangement::AlternateOther), [], Some(_)) => tank::Filling::AlternateOther,
                _ => return Err(invalid(
                    "it needs `arrangement` with `depth`, only `arrangement` if it is empty, or `depths`.",
                )),
            };
        Ok(cells.depths(filling, self.depth.unwrap_or(0.0)))
    }
}

impl Contents {
    pub fn build(&self) -> EResult<(Basin, Liquid)> {
        let plan = match (self.length, self.width, self.radius) {
            (Some(length), Some(width), None) => BasinPlan::Rectangular { length, width },
            (None, None, Some(radius)) => BasinPlan::Circular { radius },
            _ => return Err(invalid("it needs `length` and `width`, or `radius` alone.")),
        };
        let basin = Basin {
            plan,
            depth: self.depth,
            density: self.density,
            gravity: self.gravity,
        };
        let liquid = match (self.method, self.modes) {
            (Method::Housner, None) => Liquid::housner(&basin)?,
            (Method::Housner, Some(_)) => {
                return Err(invalid("`modes` is for potential; housner has one."))
            }
            (Method::Potential, Some(0)) => return Err(invalid("`modes` must be at least 1.")),
            (Method::Potential, modes) => Liquid::potential(&basin, modes.unwrap_or(1))?,
        };
        Ok((basin, liquid))
    }

    /// Of the floor from its center to the wall along the motion, m.
    pub fn reach(&self) -> f64 {
        self.radius.or(self.length.map(|l| l / 2.0)).unwrap_or(0.0)
    }

    pub fn rule(&self) -> EResult<Rule> {
        let combine = self.combine;
        let combine = combine.ok_or_else(|| missing("`motions` need `combine`: srss or sum."))?;
        Ok(combine.rule())
    }

    fn check(&self) -> EResult<()> {
        check_stations(self.stations)?;
        let (_, liquid) = self.build()?;
        unique("motion", self.motions.iter().map(|m| &m.0.id))?;
        if self
            .freeboard
            .is_some_and(|f| !crate::foundations::positive(f))
        {
            return Err(invalid("`freeboard` must be strictly positive."));
        }
        if self.motions.is_empty() {
            return Ok(());
        }
        self.rule()?;
        for Object(motion) in &self.motions {
            motion
                .convective(&liquid)
                .map_err(within(format!("motion {}", motion.id)))?;
        }
        Ok(())
    }
}

impl Motion {
    /// Acceleration of each convective mass.
    pub fn convective(&self, liquid: &Liquid) -> EResult<Vec<f64>> {
        let periods: Vec<_> = liquid.convective().iter().map(|c| c.period).collect();
        accelerations(&self.convective, &self.spectrum, &periods, "convective")
    }
}

impl Elevated {
    /// The two masses, and the heights of the lower and the convective one above the base of the
    /// support, m.
    pub fn build(&self, options: &Options) -> EResult<(tank::TwoMass, [f64; 2])> {
        let found = options.liquids.iter().find(|l| l.0.id == self.liquid);
        let found = found.ok_or_else(|| missing(format!("liquid {} is missing.", self.liquid)))?;
        let (_, liquid) = found.0.build()?;
        for (name, value) in [
            ("structure_mass", self.structure_mass),
            ("structure_height", self.structure_height),
            ("floor_height", self.floor_height),
        ] {
            if !crate::foundations::not_negative(value) {
                return Err(invalid(format!("`{name}` cannot be negative.")));
            }
        }
        let rigid = liquid.impulsive();
        let slow = liquid.convective()[0];
        let lower_mass = rigid.mass + self.structure_mass;
        let first = rigid.mass * (self.floor_height + rigid.height_with_floor);
        let height = (first + self.structure_mass * self.structure_height) / lower_mass;
        let masses = tank::TwoMass {
            lower_mass,
            support_stiffness: self.support_stiffness,
            convective_mass: slow.mass,
            convective_stiffness: slow.stiffness,
        };
        Ok((masses, [height, self.floor_height + slow.height_with_floor]))
    }

    fn check(&self, options: &Options) -> EResult<()> {
        let modes = self.build(options)?.0.modes()?;
        listed("motions", "motion", self.motions.iter().map(|m| &m.0.id))?;
        for Object(shake) in &self.motions {
            shake
                .accelerations(&modes)
                .map_err(within(format!("motion {}", shake.id)))?;
        }
        Ok(())
    }
}

impl Shake {
    pub fn accelerations(&self, modes: &[tank::ElevatedMode; 2]) -> EResult<Vec<f64>> {
        let periods = modes.map(|m| m.period);
        accelerations(
            &self.accelerations,
            &self.spectrum,
            &periods,
            "accelerations",
        )
    }
}

impl Options {
    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let walls = self
            .walls
            .iter()
            .map(|w| w.0.cases.len().saturating_mul(w.0.stations));
        let cells = self.cells.iter().map(|c| {
            let count = c.0.along_x.len().saturating_mul(c.0.along_y.len());
            count
                .saturating_mul(4)
                .saturating_add(count.saturating_mul(c.0.fillings.len()))
        });
        let liquids = self.liquids.iter().map(|l| {
            let points = l.0.stations.saturating_mul(2).saturating_add(1);
            l.0.motions.len().saturating_mul(points)
        });
        let elevated = self.elevated.iter().map(|e| e.0.motions.len());
        let all = walls.chain(cells).chain(liquids).chain(elevated);
        all.fold(self.flotation.len(), usize::saturating_add)
    }

    fn check(&self) -> EResult<()> {
        if self.walls.is_empty()
            && self.cells.is_empty()
            && self.flotation.is_empty()
            && self.liquids.is_empty()
        {
            return Err(invalid(
                "it needs at least one of `walls`, `cells`, `flotation`, and `liquids`.",
            ));
        }
        unique("wall", self.walls.iter().map(|w| &w.0.id))?;
        unique("tank of cells", self.cells.iter().map(|c| &c.0.id))?;
        unique("flotation", self.flotation.iter().map(|f| &f.0.id))?;
        unique("liquid", self.liquids.iter().map(|l| &l.0.id))?;
        unique("elevated tank", self.elevated.iter().map(|e| &e.0.id))?;
        for Object(wall) in &self.walls {
            wall.check().map_err(within(format!("wall {}", wall.id)))?;
        }
        for Object(cells) in &self.cells {
            cells
                .check()
                .map_err(within(format!("cells {}", cells.id)))?;
        }
        for Object(tank) in &self.flotation {
            tank.check()
                .map_err(within(format!("flotation {}", tank.id)))?;
        }
        for Object(liquid) in &self.liquids {
            liquid
                .check()
                .map_err(within(format!("liquid {}", liquid.id)))?;
        }
        for Object(tank) in &self.elevated {
            tank.check(self)
                .map_err(within(format!("elevated {}", tank.id)))?;
        }
        Ok(())
    }
}

impl Flotation {
    /// Against each state, in their order.
    pub fn compare(&self) -> EResult<Vec<tank::Flotation>> {
        let plan = engine_geo::footing::Plan::rectangle(self.area, 1.0, [0.0; 2], 0.0)?;
        let state = |Object(s): &Object<Floating>| {
            if !crate::foundations::positive(s.weight) {
                return Err(invalid(format!(
                    "state {}: `weight` must be strictly positive.",
                    s.id
                )));
            }
            let weight = self.resistance_factor * s.weight;
            tank::flotation(&plan, weight, s.head, self.water_unit_weight)
                .map_err(within(format!("state {}", s.id)))
        };
        self.states.iter().map(state).collect()
    }

    fn check(&self) -> EResult<()> {
        for (name, value) in [
            ("area", self.area),
            ("resistance_factor", self.resistance_factor),
        ] {
            if !crate::foundations::positive(value) {
                return Err(invalid(format!("`{name}` must be strictly positive.")));
            }
        }
        listed("states", "state", self.states.iter().map(|s| &s.0.id))?;
        self.compare().map(|_| ())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::Tanks {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    if e.has_structure() {
        return Err(invalid(
            "tanks requires an empty structural model, cases, and combinations.",
        ));
    }
    options.check().map_err(within("tanks".into()))
}
