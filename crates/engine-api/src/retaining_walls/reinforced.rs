//! Reinforcement of the soil on the heel of a wall, whose stem is then its facing.
use super::*;
use engine_geo::earth_pressure::{self as earth, Ground, Lateral};
use engine_geo::retaining::reinforced::{Layer, Mass, Profile, Stretch};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reinforcement {
    /// Of the reinforced soil.
    unit_weight: f64,
    friction_angle: f64,
    /// `inextensible` or `extensible`.
    kind: String,
    /// `simplified` or `coherent_gravity`.
    method: String,
    /// Over the active coefficient, at the top and from `transition_depth` down.
    stress_ratio: [f64; 2],
    #[serde(default, deserialize_with = "optional")]
    transition_depth: Option<f64>,
    /// Part of `pullout` that is left with an earthquake.
    #[serde(default, deserialize_with = "optional")]
    seismic_pullout: Option<f64>,
    pub layers: Vec<Object<Sheet>>,
    pub strength: Vec<String>,
}

/// Layer of reinforcement, per metre of wall.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Sheet {
    /// From the top of the facing, m.
    depth: f64,
    /// From the back of the facing, m; without it, the heel.
    #[serde(default, deserialize_with = "optional")]
    length: Option<f64>,
    /// N/m.
    pub strength: f64,
    /// N/m.
    #[serde(default, deserialize_with = "optional")]
    pub connection: Option<f64>,
    /// Force over the vertical stress and the length, at the top and from `transition_depth` down.
    pullout: [f64; 2],
}

impl Reinforcement {
    /// Weights of the soil on the heel.
    pub(super) fn fill(&self, height: f64, surcharge: f64) -> Ground {
        Ground {
            layers: vec![earth::Layer {
                thickness: 2.0 * height,
                unit_weight: self.unit_weight,
                saturated_unit_weight: self.unit_weight,
                lateral: Lateral::cohesionless(0.0),
            }],
            water: None,
            surcharge,
        }
    }

    /// Whether the thrust behind adds to the vertical stress.
    pub fn tilts(&self) -> bool {
        self.method == "coherent_gravity"
    }

    pub fn mass(&self, wall: &Wall) -> EResult<Mass> {
        let stretch = match self.kind.as_str() {
            "inextensible" => Stretch::Inextensible,
            "extensible" => Stretch::Extensible,
            other => {
                return Err(invalid(format!(
                    "`kind` {other} is not inextensible or extensible."
                )))
            }
        };
        Ok(Mass {
            height: wall.backfill.0.height,
            slope: wall.backfill.0.slope,
            unit_weight: self.unit_weight,
            friction_angle: self.friction_angle,
            stretch,
        })
    }

    /// The layers with their geometry.
    pub fn built(&self, wall: &Wall) -> EResult<Vec<Layer>> {
        let place =
            |Object(sheet): &Object<Sheet>| [sheet.depth, sheet.length.unwrap_or(wall.heel)];
        let places: Vec<_> = self.layers.iter().map(place).collect();
        self.mass(wall)?.layers(&places)
    }

    /// Of the pressure over the vertical stress, at a depth.
    pub fn coefficient(&self, mass: &Mass, depth: f64) -> f64 {
        self.profile(self.stress_ratio).at(depth) * mass.coefficient()
    }

    pub fn pullout(&self, sheet: &Sheet, depth: f64, shaken: bool) -> f64 {
        let left = if shaken { self.seismic_pullout } else { None };
        self.profile(sheet.pullout).at(depth) * left.unwrap_or(1.0)
    }

    fn profile(&self, [top, below]: [f64; 2]) -> Profile {
        Profile {
            top,
            below,
            depth: self.transition_depth.unwrap_or(0.0),
        }
    }

    pub(super) fn check(&self, wall: &Wall) -> EResult<()> {
        let stem = wall.stem.as_ref().map(|s| &s.0);
        let upright = stem.is_some_and(|s| {
            s.front_batter == 0.0 && s.back_batter == 0.0 && s.height == wall.backfill.0.height
        });
        if wall.base_thickness != 0.0 || wall.toe != 0.0 || !upright {
            return Err(invalid(
                "its wall needs `base_thickness` 0, `toe` 0, and a `stem` for the facing, without batter and as high as the backfill.",
            ));
        }
        if wall.counterforts.is_some()
            || wall.key.is_some()
            || wall.concrete.is_some()
            || !wall.ties.is_empty()
            || !wall.joints.is_empty()
        {
            return Err(invalid(
                "its wall takes no `counterforts`, `ties`, `joints`, `key`, or `concrete`.",
            ));
        }
        let dry = |depth: Option<f64>, height: f64| depth.is_none_or(|d| d >= height);
        let behind = &wall.backfill.0;
        let ahead = wall.front.as_ref().map(|f| &f.0);
        if !dry(behind.water_depth, behind.height)
            || ahead.is_some_and(|f| !dry(f.water_depth, f.height))
        {
            return Err(invalid(
                "the reinforced soil must be drained: put the water below the wall, or check it in `slopes`.",
            ));
        }
        if !["simplified", "coherent_gravity"].contains(&self.method.as_str()) {
            return Err(invalid(format!(
                "`method` {} is not simplified or coherent_gravity.",
                self.method
            )));
        }
        if self.tilts() && (behind.slope != 0.0 || wall.plane_pressure.0.leans()) {
            return Err(invalid(
                "coherent_gravity needs level ground and a horizontal `plane_pressure`.",
            ));
        }
        if self.tilts() && self.kind == "extensible" {
            return Err(invalid(
                "coherent_gravity is for inextensible reinforcement; use simplified.",
            ));
        }
        if self.strength.is_empty() {
            return Err(invalid("it needs `strength`."));
        }
        let mut varies = self.stress_ratio[0] != self.stress_ratio[1];
        check_positive(&[
            ("stress_ratio", self.stress_ratio[0]),
            ("stress_ratio", self.stress_ratio[1]),
            ("transition_depth", self.transition_depth.unwrap_or(1.0)),
            ("seismic_pullout", self.seismic_pullout.unwrap_or(1.0)),
        ])?;
        if wall.seismic.is_some() && self.seismic_pullout.is_none() {
            return Err(missing(
                "`seismic_pullout` is missing; 1 says that the earthquake does not weaken the pullout.",
            ));
        }
        for (i, Object(sheet)) in self.layers.iter().enumerate() {
            let place = within(format!("layer {}", i + 1));
            check_positive(&[
                ("strength", sheet.strength),
                ("connection", sheet.connection.unwrap_or(1.0)),
                ("pullout", sheet.pullout[0]),
                ("pullout", sheet.pullout[1]),
            ])
            .map_err(place)?;
            varies |= sheet.pullout[0] != sheet.pullout[1];
        }
        if varies && self.transition_depth.is_none() {
            return Err(missing(
                "`transition_depth` is missing, and `stress_ratio` or `pullout` changes with the depth.",
            ));
        }
        self.built(wall)?;
        Ok(())
    }
}
