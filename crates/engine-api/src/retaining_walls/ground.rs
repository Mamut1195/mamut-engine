//! Soil and water of a wall, turned into the pressures of `engine-geo`.
use super::{action_name, check, check_not_negative, check_positive, invalid, missing, Wall};
use crate::concrete_sections::within;
use crate::extensions::optional;
use crate::input::Object;
use crate::sheet_walls::{given, Pressure};
use engine_core::math;
use engine_core::{EResult, EngineError};
use engine_geo::earth_pressure::{
    self as earth, coulomb_active, coulomb_passive, mononobe_okabe_active, mononobe_okabe_passive,
    rankine_active, rankine_passive, Crack, Cut, Distribution, Ground, Lateral, Segment, Thrust,
    Water,
};
use engine_geo::footing::CutLoad;
use engine_geo::retaining::{self, Action, Cause, Cover, Fill, Loading, Passive, Push};
use serde::Deserialize;
use serde_json::{json, Value};

/// Part of a depth that rounded layers must reach.
pub(super) const REACHES: f64 = 1.0 - 1e-9;

/// Soil behind the wall.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Backfill {
    /// Of its surface at the back of the stem, above the base, m.
    pub height: f64,
    /// Radians, positive when it rises away from the wall.
    #[serde(default)]
    pub slope: f64,
    /// From the surface down, parallel to it.
    layers: Vec<Object<Layer>>,
    /// Below the surface at the back of the stem, m.
    #[serde(default, deserialize_with = "optional")]
    pub water_depth: Option<f64>,
    /// On the surface, Pa.
    #[serde(default)]
    pub surcharge: f64,
    /// Fills with water the crack that cohesion opens.
    #[serde(default)]
    crack_water: bool,
}

/// Soil in front of the wall, level.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Front {
    /// Of its surface above the base, m.
    pub height: f64,
    layers: Vec<Object<Layer>>,
    /// Below its surface, m.
    #[serde(default, deserialize_with = "optional")]
    pub water_depth: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    passive: Option<Object<Resistance>>,
}

/// What the soil in front resists: a [`Theory`] or typed pressures, with two fields more.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Resistance {
    #[serde(default, deserialize_with = "optional")]
    pressure: Option<Object<Theory>>,
    /// Instead of `pressure`, by depth from the surface in front.
    #[serde(default)]
    pressures: Vec<Object<Pressure>>,
    /// Depth from the surface that does not count, m.
    #[serde(default)]
    ignored_depth: f64,
    /// Part of it that counts for the sliding.
    #[serde(default = "whole")]
    factor: f64,
}

fn whole() -> f64 {
    1.0
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layer {
    thickness: f64,
    unit_weight: f64,
    /// Under water, with the water.
    #[serde(default, deserialize_with = "optional")]
    saturated_unit_weight: Option<f64>,
    /// Radians.
    #[serde(default, deserialize_with = "optional")]
    friction_angle: Option<f64>,
    #[serde(default)]
    cohesion: f64,
    #[serde(default = "whole")]
    overconsolidation_ratio: f64,
}

/// How the pressure on a face comes from the vertical stress.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Theory {
    method: String,
    /// Between the soil and the face, rad, for `coulomb`.
    #[serde(default, deserialize_with = "optional")]
    wall_friction: Option<f64>,
    /// One per layer, for `coefficients`.
    #[serde(default)]
    coefficients: Vec<f64>,
    /// Of the force from the horizontal, rad, for `coefficients`.
    #[serde(default, deserialize_with = "optional")]
    inclination: Option<f64>,
    /// What the earthquake adds to the coefficient of each layer; without them, by
    /// Mononobe-Okabe.
    #[serde(default)]
    seismic_increments: Vec<f64>,
    /// From 0, that of rankine, to 1, that of at_rest, for `intermediate`.
    #[serde(default, deserialize_with = "optional")]
    rest_share: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Seismic {
    /// Coefficients of the weight of the soil; `vertical` is positive when it lightens it.
    horizontal: f64,
    #[serde(default)]
    vertical: f64,
    /// Height of the added push over that of the face, from its foot.
    height_ratio: f64,
    /// Coefficient of the wall and the soil above its heel; without it, `horizontal`.
    #[serde(default, deserialize_with = "optional")]
    inertia: Option<f64>,
    /// Surcharge during the earthquake, Pa; without it, that of the backfill.
    #[serde(default, deserialize_with = "optional")]
    surcharge: Option<f64>,
}

/// Plane that the soil touches.
#[derive(Clone, Copy)]
pub(super) struct Face {
    pub batter: f64,
    pub slope: f64,
    pub passive: bool,
}

/// Pressure of a layer and what an earthquake adds to its coefficient.
pub(super) struct Laterals {
    pub still: Vec<Lateral>,
    increments: Vec<f64>,
    /// Of the force from the horizontal, rad.
    inclination: f64,
}

/// Layers with their water, before their pressure.
#[derive(Clone, Copy)]
pub(super) struct Soils<'a> {
    pub layers: &'a [Object<Layer>],
    pub water: Option<Water>,
    pub surcharge: f64,
}

pub(super) struct Acting {
    pub cause: Cause,
    pub pressure: Distribution,
    inclination: f64,
}

/// Passive pressure without an earthquake and with it.
pub(crate) struct Resisting {
    still: Distribution,
    shaken: Option<Distribution>,
    /// Horizontal part of the force.
    horizontal: f64,
    depth: f64,
    ignored: f64,
    /// Part of it that counts for the sliding.
    factor: f64,
}

/// A wall with its soil, ready to calculate.
pub(crate) struct Model {
    pub wall: retaining::Wall,
    pub passive: Option<Resisting>,
    /// Typed resistance of the ground in front, N/m.
    typed_passive: f64,
    fill: Ground,
    height: f64,
    slope: f64,
    cover: Option<(Ground, f64)>,
    plane: Vec<Acting>,
    stem: Vec<Acting>,
    uplift: Option<[f64; 2]>,
    inertia: f64,
    ties: Vec<retaining::Tie>,
    top: Option<retaining::TopLoad>,
    /// Coefficients of each layer, by face.
    pub coefficients: Value,
    /// Height of the plane, and depths of the cracks on it and on the stem, m.
    plane_height: f64,
    cracks: [f64; 2],
}

impl Layer {
    fn friction(&self) -> EResult<f64> {
        self.friction_angle
            .ok_or_else(|| missing("`friction_angle` is missing."))
    }

    fn without_cohesion(&self, what: &str) -> EResult<()> {
        if self.cohesion > 0.0 {
            return Err(invalid(format!("{what} needs `cohesion` 0.")));
        }
        Ok(())
    }
}

impl Theory {
    pub(super) fn rankine() -> Self {
        Self {
            method: "rankine".into(),
            wall_friction: None,
            coefficients: Vec::new(),
            inclination: None,
            seismic_increments: Vec::new(),
            rest_share: None,
        }
    }

    /// Whether its force may not be horizontal.
    pub(super) fn leans(&self) -> bool {
        self.method == "coulomb" || self.inclination.is_some()
    }

    /// Coefficient of a layer and what the earthquake adds to it.
    fn lateral(
        &self,
        index: usize,
        layer: &Layer,
        face: Face,
        seismic: Option<&Seismic>,
    ) -> EResult<(Lateral, f64)> {
        let level = face.slope == 0.0;
        let backfill = |wall_friction, batter| {
            Ok::<_, EngineError>(earth::Backfill {
                friction_angle: layer.friction()?,
                wall_friction,
                batter,
                slope: face.slope,
            })
        };
        // Faces that Mononobe-Okabe can take, if any.
        let (still, soil) = match self.method.as_str() {
            "at_rest" => {
                if !level {
                    return Err(invalid("at_rest needs level ground."));
                }
                let ratio = layer.overconsolidation_ratio;
                (Lateral::at_rest(layer.friction()?, ratio)?, None)
            }
            "rankine" => {
                let (phi, c) = (layer.friction()?, layer.cohesion);
                let still = if level && face.passive {
                    Lateral::rankine_passive(phi, c)?
                } else if level {
                    Lateral::rankine_active(phi, c)?
                } else {
                    layer.without_cohesion("rankine with a slope")?;
                    let k = if face.passive {
                        rankine_passive(phi, face.slope)?
                    } else {
                        rankine_active(phi, face.slope)?
                    };
                    Lateral::cohesionless(k)
                };
                (still, Some(backfill(face.slope, 0.0)?))
            }
            "intermediate" => {
                if !level || face.passive {
                    return Err(invalid("intermediate needs level ground that pushes."));
                }
                let phi = layer.friction()?;
                let active = Lateral::rankine_active(phi, layer.cohesion)?;
                let rest = Lateral::at_rest(phi, layer.overconsolidation_ratio)?;
                let share = self.rest_share.unwrap_or(0.0);
                let between = |a: f64, b: f64| a + share * (b - a);
                let still = Lateral {
                    coefficient: between(active.coefficient, rest.coefficient),
                    cohesion: between(active.cohesion, rest.cohesion),
                    ..active
                };
                (still, None)
            }
            "coulomb" => {
                layer.without_cohesion("coulomb")?;
                let friction = self.wall_friction;
                let friction = friction.ok_or_else(|| missing("`wall_friction` is missing."))?;
                let soil = backfill(friction, face.batter)?;
                let k = if face.passive {
                    coulomb_passive(&soil)?
                } else {
                    coulomb_active(&soil)?
                };
                (Lateral::cohesionless(k), Some(soil))
            }
            _ => {
                layer.without_cohesion("coefficients")?;
                (Lateral::cohesionless(self.coefficients[index]), None)
            }
        };
        let Some(seismic) = seismic else {
            return Ok((still, 0.0));
        };
        if let Some(increment) = self.seismic_increments.get(index) {
            return Ok((still, *increment));
        }
        let soil = soil.ok_or_else(|| {
            let method = &self.method;
            invalid(format!(
                "Mononobe-Okabe does not cover {method}: `seismic` needs `seismic_increments`."
            ))
        })?;
        layer.without_cohesion("Mononobe-Okabe")?;
        let shake = earth::Seismic {
            horizontal: seismic.horizontal,
            vertical: seismic.vertical,
        };
        let k = if face.passive {
            mononobe_okabe_passive(&soil, &shake)?
        } else {
            mononobe_okabe_active(&soil, &shake)?
        };
        Ok((still, k * (1.0 - seismic.vertical) - still.coefficient))
    }

    pub(super) fn laterals(
        &self,
        layers: &[Object<Layer>],
        face: Face,
        seismic: Option<&Seismic>,
    ) -> EResult<Laterals> {
        let method = self.method.as_str();
        if ![
            "at_rest",
            "intermediate",
            "rankine",
            "coulomb",
            "coefficients",
        ]
        .contains(&method)
        {
            return Err(invalid(format!(
                "method {method} is not at_rest, intermediate, rankine, coulomb, or coefficients."
            )));
        }
        match self.rest_share {
            None if method == "intermediate" => {
                return Err(missing("`rest_share` is missing."));
            }
            Some(_) if method != "intermediate" => {
                return Err(invalid("`rest_share` is for intermediate."));
            }
            Some(share) if !(0.0..=1.0).contains(&share) => {
                return Err(invalid("`rest_share` must be from 0 to 1."));
            }
            _ => {}
        }
        if self.wall_friction.is_some() && method != "coulomb" {
            return Err(invalid("`wall_friction` is for coulomb."));
        }
        let given = !self.coefficients.is_empty();
        if (given || self.inclination.is_some()) && method != "coefficients" {
            return Err(invalid(
                "`coefficients` and `inclination` are for the method coefficients.",
            ));
        }
        let one_each = |list: &[f64]| list.len() == layers.len();
        if method == "coefficients" && !one_each(&self.coefficients) {
            return Err(invalid("`coefficients` needs one value per layer."));
        }
        if !self.seismic_increments.is_empty() {
            if seismic.is_none() {
                return Err(invalid("`seismic_increments` needs `seismic`."));
            }
            if !one_each(&self.seismic_increments) {
                return Err(invalid("`seismic_increments` needs one value per layer."));
            }
        }
        let (mut still, mut increments) = (Vec::new(), Vec::new());
        for (i, Object(layer)) in layers.iter().enumerate() {
            let place = within(format!("layer {}", i + 1));
            let (own, more) = self.lateral(i, layer, face, seismic).map_err(place)?;
            still.push(own);
            increments.push(more);
        }
        let inclination = match method {
            "rankine" => face.slope,
            "coulomb" => {
                let sense = if face.passive { -1.0 } else { 1.0 };
                self.wall_friction.unwrap_or(0.0) + sense * face.batter
            }
            _ => self.inclination.unwrap_or(0.0),
        };
        Ok(Laterals {
            still,
            increments,
            inclination,
        })
    }
}

impl Laterals {
    /// Those of the layers during an earthquake.
    fn shaken(&self) -> Vec<Lateral> {
        let pairs = self.still.iter().zip(&self.increments);
        let add = |(still, more): (&Lateral, &f64)| Lateral {
            coefficient: still.coefficient + more,
            ..*still
        };
        pairs.map(add).collect()
    }

    fn record(&self, object: &mut Value, face: &str, seismic: bool) {
        let still: Vec<_> = self.still.iter().map(|l| l.coefficient).collect();
        object[face] = json!(still);
        if seismic {
            object[format!("{face}_increments")] = json!(self.increments);
        }
    }
}

impl Soils<'_> {
    /// `needed` is how deep the wall goes below the surface, m.
    pub(super) fn check(&self, needed: f64) -> EResult<()> {
        let mut depth = 0.0;
        for (i, Object(layer)) in self.layers.iter().enumerate() {
            let place = within(format!("layer {}", i + 1));
            let saturated = layer.saturated_unit_weight;
            check_positive(&[
                ("thickness", layer.thickness),
                ("unit_weight", layer.unit_weight),
                ("saturated_unit_weight", saturated.unwrap_or(1.0)),
            ])
            .map_err(&place)?;
            check_not_negative(&[("cohesion", layer.cohesion)]).map_err(&place)?;
            let bottom = (depth + layer.thickness).min(needed);
            let wet = self
                .water
                .is_some_and(|w| w.depth < bottom && depth < needed);
            if wet && saturated.is_none() {
                return Err(place(missing(
                    "it is under water and `saturated_unit_weight` is missing.",
                )));
            }
            depth += layer.thickness;
        }
        if depth < needed * REACHES {
            return Err(invalid(format!(
                "the layers are {depth} m thick and must reach {needed} m below the surface."
            )));
        }
        Ok(())
    }

    fn ground(&self, laterals: &[Lateral]) -> Ground {
        let layer = |(Object(layer), lateral): (&Object<Layer>, &Lateral)| earth::Layer {
            thickness: layer.thickness,
            unit_weight: layer.unit_weight,
            saturated_unit_weight: layer.saturated_unit_weight.unwrap_or(layer.unit_weight),
            lateral: *lateral,
        };
        Ground {
            layers: self.layers.iter().zip(laterals).map(layer).collect(),
            water: self.water,
            surcharge: self.surcharge,
        }
    }

    /// For its weights alone.
    fn weights(&self) -> Ground {
        self.ground(&vec![Lateral::cohesionless(0.0); self.layers.len()])
    }

    /// Total vertical stress of the soil alone at a depth, Pa.
    pub(super) fn weight_over(&self, depth: f64) -> f64 {
        let (mut top, mut sum) = (0.0, 0.0);
        for Object(layer) in self.layers {
            let bottom = (top + layer.thickness).min(depth);
            let dry = self.water.map_or(bottom, |w| w.depth.max(top).min(bottom));
            let saturated = layer.saturated_unit_weight.unwrap_or(layer.unit_weight);
            sum += layer.unit_weight * (dry - top) + saturated * (bottom - dry);
            top = bottom;
        }
        sum
    }

    /// What pushes a face `height` high, m.
    pub(super) fn pushes(
        &self,
        laterals: &Laterals,
        crack: Crack,
        height: f64,
        seismic: Option<&Seismic>,
    ) -> EResult<(Vec<Acting>, f64)> {
        let pressure = self.ground(&laterals.still).pressure(crack)?;
        let inclination = laterals.inclination;
        let mut all = vec![Acting {
            cause: Cause::Earth,
            pressure: pressure.soil,
            inclination,
        }];
        if self.surcharge > 0.0 {
            all.push(Acting {
                cause: Cause::Surcharge,
                pressure: pressure.surcharge,
                inclination,
            });
        }
        if self.water.is_some_and(|w| w.depth < height) || crack != Crack::Dry {
            all.push(Acting {
                cause: Cause::Water,
                pressure: pressure.water,
                inclination: 0.0,
            });
        }
        if let Some(seismic) = seismic {
            let shaken = Soils {
                surcharge: seismic.surcharge.unwrap_or(self.surcharge),
                ..*self
            };
            let force = |laterals: &[Lateral]| -> EResult<f64> {
                let pressure = shaken.ground(laterals).pressure(Crack::Dry)?;
                let parts = [&pressure.soil, &pressure.surcharge];
                let [soil, surcharge] = parts.map(|p| p.above(height).map(|cut| cut.force));
                Ok(soil? + surcharge?)
            };
            let added = force(&laterals.shaken())? - force(&laterals.still)?;
            let arm = seismic.height_ratio * height;
            all.push(Acting {
                cause: Cause::Seismic,
                pressure: Distribution::with_resultant(height, added, arm)?,
                inclination,
            });
        }
        Ok((all, pressure.crack_depth))
    }
}

/// Water in front of a face, whose foot is `height` below the surface of the backfill, and
/// `level` below that of the water.
fn water_in_front(height: f64, level: f64, unit_weight: f64) -> EResult<Option<Acting>> {
    if level <= 0.0 {
        return Ok(None);
    }
    if level > height {
        return Err(invalid(
            "the water in front must not be above the surface of the backfill.",
        ));
    }
    let pressure = Distribution::new(vec![Segment {
        top: height - level,
        bottom: height,
        at_top: 0.0,
        at_bottom: -unit_weight * level,
    }])?;
    Ok(Some(Acting {
        cause: Cause::Water,
        pressure,
        inclination: 0.0,
    }))
}

impl Resisting {
    fn passive(&self, shaken: bool) -> Passive<'_> {
        let shaken = self.shaken.as_ref().filter(|_| shaken);
        Passive {
            thrust: shaken.unwrap_or(&self.still),
            depth: self.depth,
            ignored: self.ignored,
        }
    }

    /// On the part of the key below a section, N/m and N·m/m.
    fn on_key(&self, key: &retaining::Key, from_root: f64, shaken: bool) -> EResult<CutLoad> {
        let load = self.passive(shaken).on_key(key, from_root)?;
        Ok(CutLoad {
            force: self.horizontal * load.force,
            moment: self.horizontal * load.moment,
        })
    }

    /// Against the sliding, N/m.
    fn against_sliding(&self, key: Option<&retaining::Key>, shaken: bool) -> EResult<f64> {
        let mut force = self.horizontal * self.passive(shaken).on_base()?;
        if let Some(key) = key {
            force += self.on_key(key, 0.0, shaken)?.force;
        }
        Ok(self.factor * force)
    }
}

impl Resistance {
    fn build(
        &self,
        ahead: &Soils<'_>,
        front: &Front,
        wall: &retaining::Wall,
        seismic: Option<&Seismic>,
        coefficients: &mut Value,
    ) -> EResult<Resisting> {
        check_not_negative(&[
            ("ignored_depth", self.ignored_depth),
            ("factor", self.factor),
        ])?;
        let (still, shaken, horizontal) = match (&self.pressure, self.pressures.is_empty()) {
            (Some(Object(theory)), true) => {
                let face = Face {
                    batter: 0.0,
                    slope: 0.0,
                    passive: true,
                };
                let laterals = theory.laterals(&front.layers, face, seismic);
                let laterals = laterals.map_err(within("pressure".into()))?;
                laterals.record(coefficients, "front", seismic.is_some());
                let soil =
                    |laterals: &[Lateral]| Ok(ahead.ground(laterals).pressure(Crack::Dry)?.soil);
                (
                    soil(&laterals.still)?,
                    seismic.map(|_| soil(&laterals.shaken())).transpose()?,
                    math::cos(laterals.inclination),
                )
            }
            (None, false) => {
                for Object(p) in &self.pressures {
                    check_not_negative(&[("at_top", p.at_top), ("at_bottom", p.at_bottom)])
                        .map_err(within("pressures".into()))?;
                }
                (given(&self.pressures)?, None, 1.0)
            }
            _ => return Err(missing("it needs `pressure` or `pressures`, and not both.")),
        };
        let resisting = Resisting {
            still,
            shaken,
            horizontal,
            depth: front.height + wall.base_thickness,
            ignored: self.ignored_depth,
            factor: self.factor,
        };
        resisting.against_sliding(wall.key.as_ref(), false)?;
        Ok(resisting)
    }
}

impl Seismic {
    /// The push of the soil alone, for a wall that takes its inertia apart.
    pub(super) fn of_soil(horizontal: f64, height_ratio: f64) -> Self {
        Self {
            horizontal,
            vertical: 0.0,
            height_ratio,
            inertia: None,
            surcharge: None,
        }
    }

    fn check(&self) -> EResult<()> {
        check_not_negative(&[
            ("horizontal", self.horizontal),
            ("inertia", self.inertia.unwrap_or(0.0)),
            ("surcharge", self.surcharge.unwrap_or(0.0)),
        ])?;
        // A line does not reach other heights without changing its sign.
        check(
            &[("height_ratio", self.height_ratio)],
            |ratio| (0.333..=0.667).contains(&ratio),
            "must be between 1/3 and 2/3",
        )
    }
}

impl Model {
    /// Push behind the soil of the heel down to a depth from its surface there: its horizontal
    /// force and its moment about that level, with a factor for each cause.
    pub fn behind(&self, depth: f64, factor: impl Fn(Action) -> f64) -> EResult<Cut> {
        let mut sum = Cut::ZERO;
        for push in &self.plane {
            let cut = push.pressure.above(depth)?;
            let share = factor(Action::Push(push.cause)) * math::cos(push.inclination);
            sum.force += share * cut.force;
            sum.moment += share * cut.moment;
        }
        Ok(sum)
    }

    /// Horizontal coefficient of the inertia.
    pub fn inertia(&self) -> f64 {
        self.inertia
    }

    /// Of the ground in front, on the part of the key below a section, N/m and N·m/m.
    pub fn on_key(&self, from_root: f64, shaken: bool) -> EResult<CutLoad> {
        match (&self.wall.key, &self.passive) {
            (Some(key), Some(passive)) if from_root < key.depth => {
                passive.on_key(key, from_root, shaken)
            }
            _ => Ok(CutLoad {
                force: 0.0,
                moment: 0.0,
            }),
        }
    }

    /// Of the ground in front against the sliding, N/m.
    pub fn against_sliding(&self, shaken: bool) -> EResult<f64> {
        let key = self.wall.key.as_ref();
        let passive = self.passive.as_ref();
        passive.map_or(Ok(self.typed_passive), |p| p.against_sliding(key, shaken))
    }

    /// Pressures on the virtual plane, down to the underside of the base, and on the back of
    /// the stem, down to its foot. Depths are from the surface at each face.
    pub fn pressures(&self) -> Value {
        let face = |all: &[Acting], height: f64, crack: f64| {
            let acting = |a: &Acting| {
                let pieces = a.pressure.segments().iter().filter(|s| s.top < height);
                let piece = |s: &Segment| {
                    let bottom = s.bottom.min(height);
                    let share = (bottom - s.top) / (s.bottom - s.top);
                    json!({"top": s.top, "bottom": bottom, "at_top": s.at_top,
                        "at_bottom": s.at_top + share * (s.at_bottom - s.at_top)})
                };
                json!({"action": action_name(Action::Push(a.cause)),
                    "inclination": a.inclination,
                    "segments": pieces.map(piece).collect::<Vec<_>>()})
            };
            json!({"crack_depth": crack.min(height),
                "actions": all.iter().map(acting).collect::<Vec<_>>()})
        };
        json!({
            "plane": face(&self.plane, self.plane_height, self.cracks[0]),
            "stem": face(&self.stem, self.height, self.cracks[1]),
        })
    }

    /// Calls `use_it` with everything that acts on the wall, unfactored.
    pub fn with_loading<T>(&self, use_it: impl FnOnce(&Loading<'_>) -> T) -> T {
        fn push(acting: &Acting) -> Push<'_> {
            Push {
                cause: acting.cause,
                thrust: &acting.pressure,
                inclination: acting.inclination,
            }
        }
        let plane: Vec<_> = self.plane.iter().map(push).collect();
        let stem: Vec<_> = self.stem.iter().map(push).collect();
        use_it(&Loading {
            fill: Fill {
                ground: &self.fill,
                height: self.height,
                slope: self.slope,
            },
            cover: self.cover.as_ref().map(|(ground, height)| Cover {
                ground,
                height: *height,
            }),
            plane: &plane,
            stem: &stem,
            uplift: self.uplift,
            inertia: self.inertia,
            ties: &self.ties,
            top: self.top,
        })
    }
}

impl Front {
    /// Why its passive pressure is unsafe, if it is.
    pub fn unsafe_passive(&self) -> Option<String> {
        let Object(passive) = self.passive.as_ref()?;
        let friction = passive.pressure.as_ref()?.0.wall_friction?;
        let angles = self.layers.iter().filter_map(|l| l.0.friction_angle);
        let least = angles.fold(f64::INFINITY, f64::min);
        (friction > least / 3.0).then(|| {
            format!(
                "the passive pressure of coulomb with `wall_friction` {friction} rad, above a third of the friction angle, {least} rad, resists more than the ground does."
            )
        })
    }
}

impl Wall {
    fn water(&self, depth: Option<f64>) -> EResult<Option<Water>> {
        let Some(depth) = depth else {
            return Ok(None);
        };
        check_not_negative(&[("water_depth", depth)])?;
        Ok(Some(Water {
            depth,
            unit_weight: self.water_weight()?,
        }))
    }

    fn water_weight(&self) -> EResult<f64> {
        let weight = self.water_unit_weight;
        let weight = weight.ok_or_else(|| missing("`water_unit_weight` is missing."))?;
        check_positive(&[("water_unit_weight", weight)])?;
        Ok(weight)
    }

    /// Soil behind the stem and behind the virtual plane, where the slope leaves the water
    /// deeper, and the height of that plane.
    fn behind(&self, wall: &retaining::Wall) -> EResult<(Soils<'_>, Soils<'_>, f64)> {
        let Object(backfill) = &self.backfill;
        check_positive(&[("height", backfill.height)])?;
        check_not_negative(&[("surcharge", backfill.surcharge)])?;
        let stem = Soils {
            layers: &backfill.layers,
            water: self.water(backfill.water_depth)?,
            surcharge: backfill.surcharge,
        };
        let height = wall.plane_height(&Fill {
            ground: &stem.weights(),
            height: backfill.height,
            slope: backfill.slope,
        })?;
        let rise = height - wall.base_thickness - backfill.height;
        let plane = Soils {
            water: stem.water.map(|w| Water {
                depth: w.depth + rise,
                ..w
            }),
            ..stem
        };
        plane.check(height)?;
        Ok((stem, plane, height))
    }

    fn ahead<'a>(&self, front: &'a Front, wall: &retaining::Wall) -> EResult<Soils<'a>> {
        check_not_negative(&[("height", front.height)])?;
        let soils = Soils {
            layers: &front.layers,
            water: self.water(front.water_depth)?,
            surcharge: 0.0,
        };
        let deep = match (&front.passive, &wall.key) {
            (None, _) => 0.0,
            (Some(_), key) => wall.base_thickness + key.map_or(0.0, |k| k.depth),
        };
        soils.check(front.height + deep)?;
        Ok(soils)
    }

    pub fn model(&self) -> EResult<Model> {
        let wall = self.solid()?;
        let seismic = self.seismic.as_ref().map(|s| &s.0);
        if let Some(s) = seismic {
            s.check().map_err(within("seismic".into()))?;
        }
        let Object(backfill) = &self.backfill;
        let at_backfill = within("backfill".into());
        let (stem, plane, plane_height) = self.behind(&wall).map_err(&at_backfill)?;
        let crack = if backfill.crack_water {
            Crack::Filled {
                unit_weight: self.water_weight()?,
            }
        } else {
            Crack::Dry
        };
        let mut coefficients = json!({});
        let mut push = |name: &str, soils: &Soils<'_>, theory: &Theory, batter, height| {
            let face = Face {
                batter,
                slope: backfill.slope,
                passive: false,
            };
            let found = theory.laterals(&backfill.layers, face, seismic);
            let place = within(format!("{name}_pressure"));
            let laterals = found.map_err(&place)?;
            laterals.record(&mut coefficients, name, seismic.is_some());
            let pushes = soils.pushes(&laterals, crack, height, seismic);
            pushes.map_err(&at_backfill)
        };
        let theory = &self.plane_pressure.0;
        let (mut on_plane, plane_crack) = push("plane", &plane, theory, 0.0, plane_height)?;
        let on_stem = self.stem_pressure.as_ref().map_or(theory, |t| &t.0);
        let batter = math::atan2(wall.stem.back_batter, wall.stem.height);
        let (mut on_stem, stem_crack) = push("stem", &stem, on_stem, batter, backfill.height)?;

        let mut level = plane.water.map_or(0.0, |w| plane_height - w.depth);
        let (mut cover, mut passive) = (None, None);
        if let Some(Object(front)) = &self.front {
            let place = within("front".into());
            let ahead = self.ahead(front, &wall).map_err(&place)?;
            if let Some(water) = ahead.water {
                let above_base = front.height - water.depth;
                let above_foot = above_base + wall.base_thickness;
                level = level.max(above_foot);
                let weight = water.unit_weight;
                let on = |height, level| water_in_front(height, level, weight).map_err(&place);
                on_plane.extend(on(plane_height, above_foot)?);
                on_stem.extend(on(backfill.height, above_base)?);
            }
            if front.height > 0.0 {
                cover = Some((ahead.weights(), front.height));
            }
            if let Some(Object(resistance)) = &front.passive {
                let found = resistance.build(&ahead, front, &wall, seismic, &mut coefficients);
                passive = Some(found.map_err(within("front.passive".into()))?);
            }
        }
        if let Some(force) = self.passive {
            check_not_negative(&[("passive", force)])?;
            if passive.is_some() {
                return Err(invalid(
                    "`passive` is the whole resistance of the ground in front: leave it or that of `front` out.",
                ));
            }
        }
        if level > 0.0 && self.uplift.is_none() {
            return Err(missing(
                "there is water above the underside of the base and `uplift` is missing; [0, 0] says that nothing lifts it.",
            ));
        }
        if let Some([toe, heel]) = self.uplift {
            check_not_negative(&[("uplift", toe), ("uplift", heel)])?;
        }
        let tie = |Object(tie): &Object<super::Tie>| retaining::Tie {
            height: tie.height,
            inclination: tie.inclination,
            force: tie.force,
        };
        Ok(Model {
            ties: self.ties.iter().map(tie).collect(),
            top: self
                .top_load
                .as_ref()
                .map(|Object(top)| retaining::TopLoad {
                    force: top.force,
                    eccentricity: top.eccentricity,
                }),
            passive,
            typed_passive: self.passive.unwrap_or(0.0),
            fill: match &self.reinforcement {
                Some(Object(own)) => own.fill(plane_height, backfill.surcharge),
                None => plane.weights(),
            },
            height: backfill.height,
            slope: backfill.slope,
            cover,
            plane: on_plane,
            stem: on_stem,
            uplift: self.uplift,
            inertia: seismic.map_or(0.0, |s| s.inertia.unwrap_or(s.horizontal)),
            coefficients,
            plane_height,
            cracks: [plane_crack, stem_crack],
            wall,
        })
    }
}
