//! `groundImprovement`: ground with stone columns or rigid inclusions under a wide load.
//!
//! Here are the input and its results, with [`engine_geo::improvement`]; [`crate::run`] only
//! writes them. The method needs no structure.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use crate::retaining_walls::{check_positive, invalid, missing};
use engine_core::math;
use engine_core::{EResult, EngineError};
use engine_geo::improvement::columns::{self, bulging, Clay, Columns};
use engine_geo::improvement::inclusions::{self, Cell, Ground, Installation, Platform, Top};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    #[serde(default)]
    stone_columns: Vec<Object<StoneColumns>>,
    #[serde(default)]
    rigid_inclusions: Vec<Object<RigidInclusions>>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Pattern {
    Triangle,
    Square,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoneColumns {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    diameter: f64,
    #[serde(default, deserialize_with = "optional")]
    pattern: Option<Pattern>,
    #[serde(default, deserialize_with = "optional")]
    spacing: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    cell_area: Option<f64>,
    friction_angle: f64,
    modulus: f64,
    unit_weight: f64,
    load: f64,
    layers: Vec<Object<ColumnLayer>>,
    #[serde(default, deserialize_with = "optional")]
    bulging: Option<Object<BulgingFactors>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ColumnLayer {
    thickness: f64,
    modulus: f64,
    unit_weight: f64,
    #[serde(default, deserialize_with = "optional")]
    poisson: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    friction_angle: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    cohesion: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    undrained_strength: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BulgingFactors {
    bearing_factor: f64,
    stress_ratio: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RigidInclusions {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    diameter: f64,
    #[serde(default, deserialize_with = "optional")]
    pattern: Option<Pattern>,
    #[serde(default, deserialize_with = "optional")]
    spacing: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    cell_area: Option<f64>,
    length: f64,
    young_modulus: f64,
    toe_resistance: f64,
    installation: InstallationKind,
    platform: Object<PlatformData>,
    layers: Vec<Object<InclusionLayer>>,
    load: f64,
    top: TopKind,
    #[serde(default, deserialize_with = "optional")]
    max_element: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlatformData {
    thickness: f64,
    modulus: f64,
    pressuremeter_modulus: f64,
    unit_weight: f64,
    friction_angle: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InclusionLayer {
    thickness: f64,
    modulus: f64,
    pressuremeter_modulus: f64,
    shaft_friction: f64,
    ground: GroundKind,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum InstallationKind {
    Bored,
    DrivenClosed,
    DrivenOpen,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum GroundKind {
    Fine,
    Coarse,
    Chalk,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TopKind {
    Slab,
    Fill,
}

/// Area of a cell, m², from the grid or as it is given.
fn cell_area(pattern: Option<Pattern>, spacing: Option<f64>, own: Option<f64>) -> EResult<f64> {
    let area = match (pattern, spacing, own) {
        (Some(Pattern::Square), Some(s), None) => s * s,
        (Some(Pattern::Triangle), Some(s), None) => 0.5 * math::sqrt(3.0) * s * s,
        (None, None, Some(area)) => area,
        _ => {
            return Err(invalid(
                "give `pattern` and `spacing`, or `cell_area`, not both.",
            ))
        }
    };
    check_positive(&[("spacing", spacing.unwrap_or(1.0)), ("cell_area", area)])?;
    Ok(area)
}

fn area_ratio(diameter: f64, cell: f64) -> EResult<f64> {
    check_positive(&[("diameter", diameter)])?;
    Ok(0.25 * std::f64::consts::PI * diameter * diameter / cell)
}

impl StoneColumns {
    fn solve(&self) -> EResult<Value> {
        let cell = cell_area(self.pattern, self.spacing, self.cell_area)?;
        let grid = Columns {
            area_ratio: area_ratio(self.diameter, cell)?,
            friction_angle: self.friction_angle,
            modulus: self.modulus,
            unit_weight: self.unit_weight,
            load: self.load,
        };
        if self.layers.is_empty() {
            return Err(missing("`layers` needs the soil along the columns."));
        }
        let layers: Vec<_> = (self.layers.iter())
            .map(|Object(l)| columns::Layer {
                thickness: l.thickness,
                modulus: l.modulus,
                poisson: l.poisson.unwrap_or(1.0 / 3.0),
                unit_weight: l.unit_weight,
                friction_angle: l.friction_angle.unwrap_or(0.0),
                cohesion: l.cohesion.unwrap_or(0.0),
            })
            .collect();
        let found = grid.improve(&layers)?;
        let rows: Vec<_> = (found.iter())
            .map(|l| {
                json!({"basic": l.basic, "compressible": l.compressible,
                    "depth_factor": l.depth_factor, "factor": l.factor,
                    "stress_ratio": l.stress_ratio, "share": l.share,
                    "friction_angle": l.friction_angle, "cohesion": l.cohesion,
                    "settlement": l.settlement, "untreated": l.untreated})
            })
            .collect();
        let mut out = json!({
            "id": self.id, "area_ratio": grid.area_ratio,
            "settlement": found.iter().map(|l| l.settlement).sum::<f64>(),
            "untreated": found.iter().map(|l| l.untreated).sum::<f64>(),
            "layers": rows,
        });
        if let Some(Object(factors)) = &self.bulging {
            out["bulging"] = self.bulge(&grid, factors)?;
        }
        Ok(out)
    }

    fn bulge(&self, grid: &Columns, factors: &BulgingFactors) -> EResult<Value> {
        let (mut top, mut soils, mut places) = (0.0, vec![], vec![]);
        for (i, Object(layer)) in self.layers.iter().enumerate() {
            let bottom = top + layer.thickness;
            if let Some(strength) = layer.undrained_strength {
                let depths = [top, bottom];
                soils.push(Clay { depths, strength });
                places.push(i);
            }
            top = bottom;
        }
        if places.first() != Some(&0) {
            return Err(missing(
                "`bulging` needs `undrained_strength` in the first layer, and in the others that have one.",
            ));
        }
        let found = bulging(
            grid,
            self.diameter,
            factors.bearing_factor,
            factors.stress_ratio,
            &soils,
        )?;
        Ok(json!({
            "column": found.column, "soil": found.soil, "load": found.load,
            "layer": places[found.layer],
        }))
    }
}

impl RigidInclusions {
    fn max_element(&self) -> f64 {
        self.max_element
            .unwrap_or((self.length + self.platform.0.thickness) / 400.0)
    }

    /// Stations at most.
    fn rows(&self) -> usize {
        let depth = self.length + self.platform.0.thickness;
        // A size that is not a number is an error of its own later.
        let whole = (depth / self.max_element()).clamp(0.0, 4096.0) as usize;
        whole + 5 * (self.layers.len() + 2)
    }

    fn solve(&self) -> EResult<Value> {
        let area = cell_area(self.pattern, self.spacing, self.cell_area)?;
        let p = &self.platform.0;
        let cell = Cell {
            area,
            diameter: self.diameter,
            length: self.length,
            modulus: self.young_modulus,
            toe: self.toe_resistance,
            installation: match self.installation {
                InstallationKind::Bored => Installation::Bored,
                InstallationKind::DrivenClosed => Installation::DrivenClosed,
                InstallationKind::DrivenOpen => Installation::DrivenOpen,
            },
            platform: Platform {
                thickness: p.thickness,
                modulus: p.modulus,
                pressuremeter_modulus: p.pressuremeter_modulus,
                unit_weight: p.unit_weight,
                friction_angle: p.friction_angle,
            },
            layers: (self.layers.iter())
                .map(|Object(l)| inclusions::Layer {
                    thickness: l.thickness,
                    modulus: l.modulus,
                    pressuremeter_modulus: l.pressuremeter_modulus,
                    shaft: l.shaft_friction,
                    ground: match l.ground {
                        GroundKind::Fine => Ground::Fine,
                        GroundKind::Coarse => Ground::Coarse,
                        GroundKind::Chalk => Ground::Chalk,
                    },
                })
                .collect(),
            load: self.load,
            top: match self.top {
                TopKind::Slab => Top::Slab,
                TopKind::Fill => Top::Fill,
            },
            spacing: self.max_element(),
        };
        let found = cell.solve()?;
        let ratio = area_ratio(self.diameter, area)?;
        let stations: Vec<_> = (found.stations.iter())
            .map(|s| {
                json!({"depth": s.depth, "inclusion": s.inclusion, "soil": s.soil,
                    "force": s.force, "stress": s.stress})
            })
            .collect();
        let mut out = json!({
            "id": self.id, "area_ratio": ratio,
            "settlement": found.settlement, "untreated": found.untreated,
            "head": found.head, "soil": found.soil,
            "head_stress": found.head_stress, "head_limit": found.head_limit,
            "efficacy": found.efficacy, "largest_force": found.largest_force,
            "largest_stress": found.largest_force / (ratio * area),
            "resistance": found.resistance, "toe_stress": found.toe_stress,
            "stations": stations,
        });
        if let Some(depth) = found.neutral_plane {
            out["neutral_plane"] = json!(depth);
        }
        Ok(out)
    }
}

/// Results by kinds, in the order given.
pub(crate) struct Solved {
    pub stone_columns: Vec<Value>,
    pub rigid_inclusions: Vec<Value>,
}

impl Options {
    /// Rows that the results will have at most, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let columns = self.stone_columns.iter().map(|c| c.0.layers.len() + 2);
        let inclusions = self.rigid_inclusions.iter().map(|i| i.0.rows());
        columns.chain(inclusions).fold(0, usize::saturating_add)
    }

    /// `tick` runs before each grid.
    pub fn solve<E: From<EngineError>>(
        &self,
        tick: &mut dyn FnMut() -> Result<(), E>,
    ) -> Result<Solved, E> {
        if self.stone_columns.is_empty() && self.rigid_inclusions.is_empty() {
            return Err(missing("it needs `stone_columns` or `rigid_inclusions`.").into());
        }
        unique("stone columns", self.stone_columns.iter().map(|c| &c.0.id))?;
        unique(
            "rigid inclusions",
            self.rigid_inclusions.iter().map(|c| &c.0.id),
        )?;
        let mut found = Solved {
            stone_columns: vec![],
            rigid_inclusions: vec![],
        };
        for Object(c) in &self.stone_columns {
            tick()?;
            let place = within(format!("stone columns {}", c.id));
            found.stone_columns.push(c.solve().map_err(place)?);
        }
        for Object(c) in &self.rigid_inclusions {
            tick()?;
            let place = within(format!("rigid inclusions {}", c.id));
            found.rigid_inclusions.push(c.solve().map_err(place)?);
        }
        Ok(found)
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::GroundImprovement {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    e.without_structure("groundImprovement")?;
    (options.solve::<EngineError>(&mut || Ok(())))
        .map(|_| ())
        .map_err(within("groundImprovement".into()))
}
