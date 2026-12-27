//! Walls held by floors, struts or ties: basements, and walls with several rows of anchors.
use super::ground::{Acting, Face, Layer, Seismic as Shake, Soils, Theory, REACHES};
use super::*;
use engine_core::math;
use engine_geo::earth_pressure::basement::{candia_sitar, ostadan, seed_whitman, wood};
use engine_geo::earth_pressure::{Crack, Distribution, Segment, Water};
use engine_geo::footing::{Load, Plan};
use engine_geo::retaining::propped::{Pressing, Propped, Solution};

/// Vertical wall and level ground that pushes.
const LEVEL: Face = Face {
    batter: 0.0,
    slope: 0.0,
    passive: false,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProppedWall {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// From the top down.
    pieces: Vec<Object<Piece>>,
    /// Of the concrete, N/m³.
    unit_weight: f64,
    #[serde(default)]
    supports: Vec<Object<Support>>,
    /// `fixed` or `pinned`.
    foot: String,
    #[serde(default, deserialize_with = "optional")]
    backfill: Option<Object<Behind>>,
    #[serde(default, deserialize_with = "optional")]
    water_unit_weight: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pressure: Option<Object<Theory>>,
    /// Of the soil, given as they are.
    #[serde(default)]
    pressures: Vec<Object<Given>>,
    #[serde(default, deserialize_with = "optional")]
    seismic: Option<Object<Seismic>>,
    #[serde(default, deserialize_with = "optional")]
    pub footing: Option<Object<Footing>>,
    #[serde(default, deserialize_with = "optional")]
    soil: Option<String>,
    pub strength: Vec<String>,
    #[serde(default, deserialize_with = "optional")]
    pub concrete: Option<Object<Concrete>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Piece {
    height: f64,
    thickness: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Support {
    /// From the top of the wall, m.
    depth: f64,
    /// That the floor puts on the wall, N/m, downward.
    #[serde(default)]
    load: f64,
    /// Of that load from the middle toward the front, m.
    #[serde(default)]
    eccentricity: f64,
    /// Of a tie below the horizontal, rad.
    #[serde(default)]
    inclination: f64,
}

/// Level soil behind the wall.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Behind {
    /// Of its surface below the top of the wall, m.
    #[serde(default)]
    depth: f64,
    layers: Vec<Object<Layer>>,
    /// Below its surface, m.
    #[serde(default, deserialize_with = "optional")]
    water_depth: Option<f64>,
    #[serde(default)]
    surcharge: f64,
}

/// Straight piece of a pressure; depths from the top of the wall, m.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Given {
    top: f64,
    bottom: f64,
    at_top: f64,
    at_bottom: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Seismic {
    horizontal: f64,
    methods: Vec<String>,
    /// Of the push over the height, for `seed_whitman` and `mononobe_okabe`.
    #[serde(default, deserialize_with = "optional")]
    height_ratio: Option<f64>,
    /// Spectral coefficient with 30 % of damping, for `ostadan`.
    #[serde(default, deserialize_with = "optional")]
    spectral: Option<f64>,
    /// Of the soil, for `ostadan`.
    #[serde(default, deserialize_with = "optional")]
    poisson: Option<f64>,
}

/// Strip under the wall.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Footing {
    /// Beyond each face of the wall, m.
    front: f64,
    back: f64,
    thickness: f64,
    /// A slab takes the horizontal force of the foot, instead of the base.
    #[serde(default)]
    pub slab: bool,
    /// Water pressure under its front and back edges, Pa.
    #[serde(default, deserialize_with = "optional")]
    uplift: Option<[f64; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Concrete {
    pub strength: Vec<String>,
    #[serde(default)]
    pub service: Vec<String>,
    sections: Vec<Object<Cut>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cut {
    depth: f64,
    #[serde(default, deserialize_with = "optional")]
    section: Option<String>,
    #[serde(default)]
    shear_distance: f64,
}

/// A propped wall with its soil, ready to calculate.
pub(crate) struct Held {
    pub wall: Propped,
    unit_weight: f64,
    /// Load, eccentricity and inclination of each support.
    supports: Vec<[f64; 3]>,
    /// Of the backfill below the top of the wall, m.
    surface: f64,
    still: Vec<Acting>,
    given: Option<Distribution>,
    /// By method.
    shaken: Vec<(String, Distribution)>,
    inertia: Option<Distribution>,
    base: Option<Base>,
    pub coefficients: Vec<f64>,
}

/// Vertical forces on the strip, each with its action, N/m, and its place from the front edge, m.
struct Base {
    loads: Vec<(Action, f64, f64)>,
    width: f64,
    /// Of the middle of the wall from the front edge, m.
    middle: f64,
    /// Of the horizontal force of the foot over the base, m.
    arm: f64,
}

/// Forces of a section of the wall, per metre.
pub(crate) struct Section {
    pub compression: f64,
    /// Positive when it stretches the back.
    pub moment: f64,
    /// Just above it and just below it.
    pub shear: [f64; 2],
}

impl ProppedWall {
    pub fn rows(&self) -> usize {
        let methods = self.seismic.as_ref().map_or(1, |s| s.0.methods.len());
        let each = self.supports.len().saturating_add(2);
        let states = self.strength.len().saturating_mul(methods.max(1));
        states.saturating_mul(each)
    }

    pub fn soil<'o>(&self, options: &'o Options) -> EResult<Option<&'o Soil>> {
        options.soil(self.soil.as_deref())
    }

    fn wall(&self) -> EResult<Propped> {
        let mut pieces = Vec::with_capacity(self.pieces.len());
        for (i, Object(piece)) in self.pieces.iter().enumerate() {
            check_positive(&[("height", piece.height), ("thickness", piece.thickness)])
                .map_err(within(format!("piece {}", i + 1)))?;
            pieces.push([piece.height, piece.thickness]);
        }
        if pieces.is_empty() {
            return Err(invalid("it needs `pieces`."));
        }
        let fixed_foot = match self.foot.as_str() {
            "fixed" => true,
            "pinned" => false,
            other => {
                return Err(invalid(format!("foot {other} is not fixed or pinned.")));
            }
        };
        for (i, Object(support)) in self.supports.iter().enumerate() {
            let place = within(format!("support {}", i + 1));
            check_not_negative(&[("depth", support.depth)]).map_err(&place)?;
            if support.inclination.abs() >= FRAC_PI_2 {
                return Err(place(invalid(
                    "`inclination` must be less than a right angle; give it in radians.",
                )));
            }
        }
        Ok(Propped {
            pieces,
            supports: self.supports.iter().map(|s| s.0.depth).collect(),
            fixed_foot,
        })
    }

    fn soils<'a>(&self, behind: &'a Behind) -> EResult<Soils<'a>> {
        check_not_negative(&[("depth", behind.depth), ("surcharge", behind.surcharge)])?;
        let water = match behind.water_depth {
            None => None,
            Some(depth) => {
                let weight = self.water_unit_weight;
                let unit_weight =
                    weight.ok_or_else(|| missing("`water_unit_weight` is missing."))?;
                check_not_negative(&[("water_depth", depth)])?;
                check_positive(&[("water_unit_weight", unit_weight)])?;
                Some(Water { depth, unit_weight })
            }
        };
        Ok(Soils {
            layers: &behind.layers,
            water,
            surcharge: behind.surcharge,
        })
    }

    fn shaken(
        &self,
        seismic: &Seismic,
        soils: &Soils<'_>,
        behind: &Behind,
        height: f64,
    ) -> EResult<Vec<(String, Distribution)>> {
        check_not_negative(&[("horizontal", seismic.horizontal)])?;
        if seismic.methods.is_empty() {
            return Err(invalid("`methods` needs at least one."));
        }
        let mean = soils.weight_over(height) / height;
        let need = |value: Option<f64>, name: &str| {
            value.ok_or_else(|| missing(format!("`{name}` is missing.")))
        };
        let mut found: Vec<(String, Distribution)> = Vec::new();
        for method in &seismic.methods {
            if found.iter().any(|(name, _)| name == method) {
                return Err(invalid(format!("method {method} appears twice.")));
            }
            let k = seismic.horizontal;
            let pressure = match method.as_str() {
                "wood" => wood(height, mean, k)?,
                "candia_sitar" => candia_sitar(height, mean, k)?,
                "seed_whitman" => {
                    let ratio = need(seismic.height_ratio, "height_ratio")?;
                    seed_whitman(height, mean, k, ratio)?
                }
                "ostadan" => {
                    let spectral = need(seismic.spectral, "spectral")?;
                    ostadan(height, mean, spectral, need(seismic.poisson, "poisson")?)?
                }
                "mononobe_okabe" => {
                    let shake = Shake::of_soil(k, need(seismic.height_ratio, "height_ratio")?);
                    let laterals =
                        Theory::rankine().laterals(&behind.layers, LEVEL, Some(&shake))?;
                    let (pushes, _) = soils.pushes(&laterals, Crack::Dry, height, Some(&shake))?;
                    let added = pushes.into_iter().find(|a| a.cause == Cause::Seismic);
                    let added = added.ok_or_else(|| {
                        EngineError::new("ENG-E-0012", "Mononobe-Okabe gave no pressure.")
                    })?;
                    added.pressure
                }
                other => {
                    return Err(invalid(format!(
                        "method {other} is not wood, ostadan, seed_whitman, candia_sitar, or mononobe_okabe."
                    )));
                }
            };
            found.push((method.clone(), pressure));
        }
        Ok(found)
    }

    /// The pressures given as they are, down to the foot.
    fn given(&self, total: f64) -> EResult<Option<Distribution>> {
        let mut segments: Vec<Segment> = self
            .pressures
            .iter()
            .map(|Object(p)| Segment {
                top: p.top,
                bottom: p.bottom,
                at_top: p.at_top,
                at_bottom: p.at_bottom,
            })
            .collect();
        let Some(end) = segments.last().map(|s| s.bottom) else {
            return Ok(None);
        };
        // Nothing pushes under the last one.
        if end < total {
            segments.push(Segment {
                top: end,
                bottom: total,
                at_top: 0.0,
                at_bottom: 0.0,
            });
        }
        let found = Distribution::new(segments).map_err(within("pressures".into()))?;
        Ok(Some(found))
    }

    /// Of the weight of the wall.
    fn inertia(&self, wall: &Propped) -> EResult<Option<Distribution>> {
        let Some(Object(seismic)) = &self.seismic else {
            return Ok(None);
        };
        let mut segments = Vec::with_capacity(wall.pieces.len());
        let mut top = 0.0;
        for [height, thickness] in &wall.pieces {
            let push = seismic.horizontal * self.unit_weight * thickness;
            segments.push(Segment {
                top,
                bottom: top + height,
                at_top: push,
                at_bottom: push,
            });
            top += height;
        }
        Distribution::new(segments).map(Some)
    }

    pub fn model(&self) -> EResult<Held> {
        let wall = self.wall()?;
        check_positive(&[("unit_weight", self.unit_weight)])?;
        let total = wall.height();
        let (mut still, mut coefficients) = (Vec::new(), Vec::new());
        let (mut surface, mut shaken) = (0.0, Vec::new());
        // Vertical stress of the soil at the foot, surcharge, and whether there is water above it.
        let mut over = (0.0, 0.0, false);
        if let Some(Object(behind)) = &self.backfill {
            let place = within("backfill".into());
            let soils = self.soils(behind).map_err(&place)?;
            surface = behind.depth;
            if surface >= total {
                return Err(place(invalid("its surface must be above the foot.")));
            }
            let height = total - surface;
            soils.check(height).map_err(&place)?;
            if let Some(Object(theory)) = &self.pressure {
                let laterals = if theory.leans() {
                    Err(invalid(
                        "only horizontal pressures: at_rest, intermediate, rankine, or coefficients without `inclination`.",
                    ))
                } else {
                    theory.laterals(&behind.layers, LEVEL, None)
                };
                let laterals = laterals.map_err(within("pressure".into()))?;
                coefficients = laterals.still.iter().map(|l| l.coefficient).collect();
                still = soils.pushes(&laterals, Crack::Dry, height, None)?.0;
            } else if self.pressures.is_empty() {
                return Err(missing("`backfill` needs `pressure` or `pressures`."));
            }
            if let Some(Object(seismic)) = &self.seismic {
                let found = self.shaken(seismic, &soils, behind, height);
                shaken = found.map_err(within("seismic".into()))?;
            }
            let wet = soils.water.is_some_and(|w| w.depth < height);
            over = (soils.weight_over(height), soils.surcharge, wet);
        } else if self.pressure.is_some() || self.seismic.is_some() {
            return Err(missing("`pressure` and `seismic` need `backfill`."));
        } else if self.pressures.is_empty() {
            return Err(missing("it needs `backfill`, `pressures`, or both."));
        }
        let supports = self.supports.iter();
        Ok(Held {
            unit_weight: self.unit_weight,
            supports: supports
                .map(|Object(s)| [s.load, s.eccentricity, s.inclination])
                .collect(),
            surface,
            still,
            given: self.given(total)?,
            shaken,
            inertia: self.inertia(&wall)?,
            base: match &self.footing {
                Some(Object(footing)) => {
                    let found = self.base(footing, &wall, over);
                    Some(found.map_err(within("footing".into()))?)
                }
                None => None,
            },
            coefficients,
            wall,
        })
    }

    fn base(
        &self,
        footing: &Footing,
        wall: &Propped,
        (soil, surcharge, wet): (f64, f64, bool),
    ) -> EResult<Base> {
        check_not_negative(&[("front", footing.front), ("back", footing.back)])?;
        check_positive(&[("thickness", footing.thickness)])?;
        let foot = wall.thickness(wall.height());
        let width = footing.front + foot + footing.back;
        let own = width * footing.thickness * self.unit_weight;
        let mut loads = vec![(Action::Concrete, own, width / 2.0)];
        let back = width - footing.back / 2.0;
        if footing.back > 0.0 && soil > 0.0 {
            loads.push((Action::HeelSoil, footing.back * soil, back));
            if surcharge > 0.0 {
                loads.push((Action::SurchargeWeight, footing.back * surcharge, back));
            }
        }
        match footing.uplift {
            Some([front, behind]) => {
                check_not_negative(&[("uplift", front), ("uplift", behind)])?;
                let (even, rest) = (front * width, (behind - front) * width / 2.0);
                loads.push((Action::Uplift, -even, width / 2.0));
                loads.push((Action::Uplift, -rest, width * 2.0 / 3.0));
            }
            None if wet => {
                return Err(missing(
                    "there is water above it and `uplift` is missing; [0, 0] says that nothing lifts it.",
                ));
            }
            None => {}
        }
        Ok(Base {
            loads,
            width,
            middle: footing.front + foot / 2.0,
            arm: if footing.slab { 0.0 } else { footing.thickness },
        })
    }

    pub(super) fn check(&self, options: &Options, known: &[&str]) -> EResult<()> {
        if self.strength.is_empty() {
            return Err(invalid("it needs `strength`."));
        }
        let held = self.model()?;
        let mut used = vec![&self.strength];
        if let Some(Object(concrete)) = &self.concrete {
            if concrete.strength.is_empty() || concrete.sections.is_empty() {
                return Err(invalid("`concrete` needs `strength` and `sections`."));
            }
            used.extend([&concrete.strength, &concrete.service]);
        }
        let actions = held.actions();
        for name in used.into_iter().flatten() {
            named(Some(known), std::slice::from_ref(name)).map_err(missing)?;
            let factors = &options.case(name)?.factors.0;
            let mut needed = actions.iter().map(|a| factors.find(*a));
            if let Some((action, _)) = needed.find(|(_, factor)| factor.is_none()) {
                return Err(missing(format!(
                    "case {name} has no factor `{action}`, and the wall has that action; 0 leaves it out."
                )));
            }
        }
        // The supports are in order and above the foot.
        held.solve(&Factors::default(), None)?;
        if let Some(soil) = self.soil(options)? {
            if self.footing.is_none() {
                return Err(invalid("`soil` needs `footing`."));
            }
            if soil.bearing.is_some() {
                return Err(invalid(
                    "under a propped wall its soil takes `pressure` and `sliding`; for `bearing`, take the forces of the foot to `footings`.",
                ));
            }
        }
        if let Some(Object(concrete)) = &self.concrete {
            for part in concrete.parts() {
                let Place::Propped(depth) = part.place else {
                    continue;
                };
                let place = within(format!("concrete, {}", part.place.describe()));
                check_not_negative(&[("shear_distance", part.shear_distance)]).map_err(&place)?;
                if !(0.0..=held.wall.height() / REACHES).contains(&depth) {
                    return Err(place(invalid("`depth` must be in the wall.")));
                }
                let serves = !concrete.service.is_empty();
                part.fits(options, held.wall.thickness(depth), serves, false)
                    .map_err(place)?;
            }
        }
        Ok(())
    }

    pub(super) fn unchecked(&self, options: &Options) -> EResult<Vec<String>> {
        let mut left = Vec::new();
        if let Some(Object(footing)) = &self.footing {
            let soil = self.soil(options)?;
            if !footing.slab && soil.is_none_or(|s| s.sliding.is_none()) {
                left.push("sliding, without `sliding` in its soil".to_owned());
            }
            if soil.is_none_or(|s| s.pressure.is_none()) {
                left.push("the ground, without `pressure` in its soil".to_owned());
            }
        } else {
            left.push("the ground under it, without `footing`".to_owned());
        }
        left.push("what holds it: its supports, and a slab at its foot".to_owned());
        let parts = self.concrete.as_ref().map_or(vec![], |c| c.0.parts());
        if parts.is_empty() {
            left.push("its sections, without `concrete`".to_owned());
        }
        for part in parts {
            if part.section(options)?.is_none() {
                left.push(format!("the {}, without `section`", part.place.describe()));
            }
        }
        Ok(left)
    }
}

impl Concrete {
    pub fn parts(&self) -> Vec<Part<'_>> {
        let part = |Object(cut): &'_ Object<Cut>| (Place::Propped(cut.depth), cut.shear_distance);
        let all = self.sections.iter().map(|cut| {
            let (place, shear_distance) = part(cut);
            Part {
                place,
                section: cut.0.section.as_deref(),
                shear_distance,
            }
        });
        all.collect()
    }
}

impl Held {
    /// Seismic methods, in the order given.
    pub fn methods(&self) -> impl Iterator<Item = &str> {
        self.shaken.iter().map(|(name, _)| name.as_str())
    }

    fn actions(&self) -> Vec<Action> {
        let mut found = vec![Action::Concrete];
        found.extend(self.still.iter().map(|a| Action::Push(a.cause)));
        if self.given.is_some() {
            found.push(Action::Push(Cause::Earth));
        }
        if !self.shaken.is_empty() {
            found.extend([Action::Push(Cause::Seismic), Action::ConcreteInertia]);
        }
        if self.supports.iter().any(|s| s[0] != 0.0) {
            found.push(Action::TopLoad);
        }
        found.extend(self.base.iter().flat_map(|b| b.loads.iter().map(|l| l.0)));
        found
    }

    /// The wall in a case, with what one of the seismic methods adds.
    pub fn solve(&self, factors: &Factors, method: Option<&str>) -> EResult<Solution<'_>> {
        let press = |pressure, depth, action| Pressing {
            pressure,
            depth,
            factor: factors.of(action),
        };
        let still = self.still.iter();
        let mut all: Vec<_> = still
            .map(|a| press(&a.pressure, self.surface, Action::Push(a.cause)))
            .collect();
        let earth = Action::Push(Cause::Earth);
        all.extend(self.given.iter().map(|p| press(p, 0.0, earth)));
        let mut shaken = self.shaken.iter();
        let shaken = shaken.find(|(name, _)| Some(name.as_str()) == method);
        let seismic = Action::Push(Cause::Seismic);
        all.extend(shaken.map(|(_, p)| press(p, self.surface, seismic)));
        let own = Action::ConcreteInertia;
        all.extend(self.inertia.iter().map(|p| press(p, 0.0, own)));
        let floor = factors.of(Action::TopLoad);
        let couples: Vec<f64> = self.supports.iter().map(|s| floor * s[0] * s[1]).collect();
        self.wall.solve(&all, &couples)
    }

    /// Force along a support with this reaction, N/m: that of a floor is its reaction.
    pub fn along(&self, support: usize, reaction: f64) -> f64 {
        reaction / math::cos(self.supports[support][2])
    }

    pub fn section(&self, factors: &Factors, found: &Solution<'_>, depth: f64) -> EResult<Section> {
        let (mut top, mut area) = (0.0, 0.0);
        for [height, thickness] in &self.wall.pieces {
            area += thickness * (depth - top).clamp(0.0, *height);
            top += height;
        }
        let mut compression = factors.of(Action::Concrete) * self.unit_weight * area;
        let supports = self.wall.supports.iter().zip(&self.supports);
        for ((place, [load, _, inclination]), reaction) in supports.zip(&found.reactions) {
            if *place <= depth {
                compression += factors.of(Action::TopLoad) * load;
                compression += reaction * math::tan(*inclination);
            }
        }
        let below = found.at(depth)?;
        Ok(Section {
            compression,
            moment: below.moment,
            shear: [found.above(depth)?.shear, below.shear],
        })
    }

    /// Plan of the strip, and its vertical force and moment about its front edge.
    pub fn on_base(&self, factors: &Factors, foot: &Section) -> EResult<Option<(Plan, Load)>> {
        let Some(base) = &self.base else {
            return Ok(None);
        };
        let plan = Plan::rectangle(base.width, 1.0, [base.width / 2.0, 0.0], 0.0)?;
        let mut n = foot.compression;
        // The moment that stretches the back, and the push of the foot, load the front edge.
        let mut my = foot.compression * base.middle - foot.moment - foot.shear[0] * base.arm;
        for (action, force, x) in &base.loads {
            let force = factors.of(*action) * force;
            n += force;
            my += force * x;
        }
        let load = Load {
            n,
            mx: 0.0,
            my,
            about: [0.0, 0.0],
        };
        Ok(Some((plan, load)))
    }
}
