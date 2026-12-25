//! Stresses of `solids`: materials, supports, stages of loads, and strength reductions.
use super::{axes, vector, Body, Options};
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::Object;
use crate::retaining_walls::{check_not_negative, check_positive, invalid, missing};
use engine_core::EResult;
use engine_elements_solid::{
    Cone, DruckerPrager, Elastic, FaceLoad, MohrCoulomb, NewtonSettings, Orthotropic,
    ReductionSettings, SolidLaw, SolidLoads, SolidMaterial, Strength, Support,
};
use serde::Deserialize;
use std::sync::Arc;

/// Most steps that a stage may ask for.
const MAX_STEPS: usize = 1000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stress {
    materials: Vec<Object<Material>>,
    pub supports: Vec<Object<Hold>>,
    pub stages: Vec<Object<Stage>>,
    #[serde(default)]
    pub strength_reductions: Vec<Object<Reduction>>,
    /// Writes the stresses at the integration points.
    #[serde(default)]
    pub points: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Material {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    law: String,
    #[serde(default, deserialize_with = "optional")]
    modulus: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    poisson: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    moduli: Option<[f64; 3]>,
    #[serde(default, deserialize_with = "optional")]
    poissons: Option<[f64; 3]>,
    #[serde(default, deserialize_with = "optional")]
    shear_moduli: Option<[f64; 3]>,
    #[serde(default, deserialize_with = "optional")]
    axis: Option<Vec<f64>>,
    #[serde(default, deserialize_with = "optional")]
    in_plane: Option<Vec<f64>>,
    #[serde(default, deserialize_with = "optional")]
    cohesion: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    friction_angle: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    dilatancy_angle: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    cone: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    density: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    expansion: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Hold {
    #[serde(deserialize_with = "nonempty")]
    pub place: String,
    axes: Vec<String>,
    #[serde(default)]
    displacement: f64,
}

/// Everything that acts at the end of a stage.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stage {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Stage from which it goes on; the one before unless given.
    #[serde(default, deserialize_with = "optional")]
    after: Option<String>,
    /// Starts from the body without loads.
    #[serde(default)]
    restart: bool,
    #[serde(default, deserialize_with = "optional")]
    acceleration: Option<Vec<f64>>,
    #[serde(default)]
    forces: Vec<Object<Force>>,
    #[serde(default)]
    pressures: Vec<Object<Pressure>>,
    #[serde(default)]
    tractions: Vec<Object<Traction>>,
    #[serde(default, deserialize_with = "optional")]
    seepage: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    temperature: Option<Object<Temperature>>,
    #[serde(default, deserialize_with = "optional")]
    steps: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Force {
    #[serde(deserialize_with = "nonempty")]
    place: String,
    /// On each node of the place.
    force: Vec<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pressure {
    #[serde(deserialize_with = "nonempty")]
    place: String,
    #[serde(default, deserialize_with = "optional")]
    pressure: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    level: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    unit_weight: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Traction {
    #[serde(deserialize_with = "nonempty")]
    place: String,
    traction: Vec<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Temperature {
    #[serde(default, deserialize_with = "optional")]
    change: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    run: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    interval: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    reference: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reduction {
    #[serde(deserialize_with = "nonempty")]
    pub stage: String,
    #[serde(default, deserialize_with = "optional")]
    first: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    smallest: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    largest: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    precision: Option<f64>,
}

/// Stage with its places found. The fields that come from a flow or from a heat run are filled
/// once those are solved.
pub(crate) struct Plan {
    pub loads: SolidLoads,
    /// Index of the flow that gives the pore pressure.
    pub flow: Option<usize>,
    pub heat: Option<HeatSource>,
    /// Index of the stage from which it goes on.
    pub after: Option<usize>,
    pub settings: NewtonSettings,
}

/// Temperatures of a run at the end of an interval; 0 if steady.
pub(crate) struct HeatSource {
    pub run: usize,
    pub interval: usize,
    pub reference: f64,
}

fn axis_index(name: &str, dim: usize) -> EResult<usize> {
    let found = ["x", "y", "z"][..dim].iter().position(|a| *a == name);
    found.ok_or_else(|| {
        let known = if dim == 2 { "x or y" } else { "x, y, or z" };
        invalid(format!("axis {name} is not {known}."))
    })
}

impl Material {
    /// Error for a field that the law does not read.
    fn only(&self, allowed: &[&str]) -> EResult<()> {
        let given = [
            ("modulus", self.modulus.is_some()),
            ("poisson", self.poisson.is_some()),
            ("moduli", self.moduli.is_some()),
            ("poissons", self.poissons.is_some()),
            ("shear_moduli", self.shear_moduli.is_some()),
            ("axis", self.axis.is_some()),
            ("in_plane", self.in_plane.is_some()),
            ("cohesion", self.cohesion.is_some()),
            ("friction_angle", self.friction_angle.is_some()),
            ("dilatancy_angle", self.dilatancy_angle.is_some()),
            ("cone", self.cone.is_some()),
        ];
        match given
            .iter()
            .find(|(name, given)| *given && !allowed.contains(name))
        {
            Some((name, _)) => Err(invalid(format!("the law {} takes no `{name}`.", self.law))),
            None => Ok(()),
        }
    }

    fn need<T: Copy>(&self, name: &str, value: Option<T>) -> EResult<T> {
        value.ok_or_else(|| missing(format!("the law {} needs `{name}`.", self.law)))
    }

    fn strength(&self) -> EResult<Strength> {
        Ok(Strength {
            cohesion: self.need("cohesion", self.cohesion)?,
            friction: self.need("friction_angle", self.friction_angle)?,
            dilatancy: self.need("dilatancy_angle", self.dilatancy_angle)?,
        })
    }

    fn law(&self, dim: usize) -> EResult<Arc<dyn SolidLaw>> {
        let isotropic = || {
            Ok((
                self.need("modulus", self.modulus)?,
                self.need("poisson", self.poisson)?,
            ))
        };
        Ok(match self.law.as_str() {
            "elastic" => {
                self.only(&["modulus", "poisson"])?;
                let (e, nu) = isotropic()?;
                Arc::new(Elastic::isotropic(e, nu)?)
            }
            "orthotropic" => {
                self.only(&["moduli", "poissons", "shear_moduli", "axis", "in_plane"])?;
                let [axis, in_plane] = axes(self.axis.as_ref(), self.in_plane.as_ref(), dim)?;
                Arc::new(Elastic::orthotropic(&Orthotropic {
                    e: self.need("moduli", self.moduli)?,
                    nu: self.need("poissons", self.poissons)?,
                    g: self.need("shear_moduli", self.shear_moduli)?,
                    axis,
                    in_plane,
                })?)
            }
            "mohr_coulomb" => {
                self.only(&[
                    "modulus",
                    "poisson",
                    "cohesion",
                    "friction_angle",
                    "dilatancy_angle",
                ])?;
                let (e, nu) = isotropic()?;
                Arc::new(MohrCoulomb::new(e, nu, self.strength()?)?)
            }
            "drucker_prager" => {
                self.only(&[
                    "modulus",
                    "poisson",
                    "cohesion",
                    "friction_angle",
                    "dilatancy_angle",
                    "cone",
                ])?;
                let (e, nu) = isotropic()?;
                let strength = self.strength()?;
                let cone = match self.cone.as_deref() {
                    Some("plane_strain") => Cone::plane_strain(&strength)?,
                    Some("compression") => Cone::compression(&strength)?,
                    Some("extension") => Cone::extension(&strength)?,
                    Some(other) => {
                        return Err(invalid(format!(
                            "`cone` {other} is not plane_strain, compression, or extension."
                        )))
                    }
                    None => return Err(missing("the law drucker_prager needs `cone`.")),
                };
                Arc::new(DruckerPrager::new(e, nu, cone)?)
            }
            other => {
                return Err(invalid(format!(
                    "`law` {other} is not elastic, orthotropic, mohr_coulomb, or drucker_prager."
                )))
            }
        })
    }

    fn build(&self, dim: usize) -> EResult<SolidMaterial> {
        SolidMaterial::new(
            self.law(dim)?,
            self.density.unwrap_or(0.0),
            self.expansion.unwrap_or(0.0),
        )
    }
}

impl Hold {
    /// Axes that it holds.
    pub fn axes(&self, dim: usize) -> EResult<Vec<usize>> {
        if self.axes.is_empty() {
            return Err(invalid("`axes` cannot be empty."));
        }
        self.axes.iter().map(|name| axis_index(name, dim)).collect()
    }
}

impl Stress {
    pub fn materials(&self, body: &Body) -> EResult<Vec<SolidMaterial>> {
        body.per_material(&self.materials, |m| &m.id, |m| m.build(body.dim()))
    }

    pub fn supports(&self, body: &Body) -> EResult<Vec<Support>> {
        let mut supports = Vec::new();
        for Object(hold) in &self.supports {
            let place = within(format!("support at {}", hold.place));
            for axis in hold.axes(body.dim()).map_err(&place)? {
                let nodes = body.nodes(&hold.place).map_err(&place)?;
                supports.extend(nodes.iter().map(|&node| Support {
                    node,
                    axis,
                    displacement: hold.displacement,
                }));
            }
        }
        Ok(supports)
    }

    /// Error if a material of the mesh lacks something that a stage needs.
    fn need(
        &self,
        body: &Body,
        name: &str,
        value: fn(&Material) -> Option<f64>,
        why: &str,
    ) -> EResult<()> {
        for id in &body.materials {
            let lacks = |m: &&Object<Material>| m.0.id == *id && value(&m.0).is_none();
            if self.materials.iter().any(|m| lacks(&m)) {
                return Err(missing(format!(
                    "material {id} needs `{name}` for the {why}; 0 is valid."
                )));
            }
        }
        Ok(())
    }

    /// Every stage, in order.
    pub fn plans(&self, body: &Body, options: &Options) -> EResult<Vec<Plan>> {
        let each = self.stages.iter().enumerate().map(|(i, Object(stage))| {
            self.plan(i, stage, body, options)
                .map_err(within(format!("stage {}", stage.id)))
        });
        each.collect()
    }

    fn plan(&self, i: usize, stage: &Stage, body: &Body, options: &Options) -> EResult<Plan> {
        let dim = body.dim();
        let after = match (&stage.after, stage.restart) {
            (Some(_), true) => {
                return Err(invalid("give `after` or `restart`, and not both."));
            }
            (Some(id), false) => {
                let found = self.stages[..i].iter().position(|s| s.0.id == *id);
                Some(found.ok_or_else(|| {
                    missing(format!(
                        "`after`: stage {id} is not one of those before it."
                    ))
                })?)
            }
            (None, true) => None,
            (None, false) => i.checked_sub(1),
        };
        let mut loads = SolidLoads::default();
        if let Some(acceleration) = &stage.acceleration {
            loads.acceleration = vector("acceleration", acceleration, dim)?;
            self.need(body, "density", |m| m.density, "acceleration")?;
        }
        for Object(f) in &stage.forces {
            let force = vector("force", &f.force, dim)?;
            loads
                .nodal
                .extend(body.nodes(&f.place)?.iter().map(|&n| (n, force)));
        }
        for Object(p) in &stage.pressures {
            let load = match (p.pressure, p.level, p.unit_weight) {
                (Some(pressure), None, None) => FaceLoad::Pressure(vec![pressure]),
                (None, Some(level), Some(unit_weight)) => {
                    check_not_negative(&[("unit_weight", unit_weight)])?;
                    FaceLoad::Hydrostatic { level, unit_weight }
                }
                _ => {
                    return Err(invalid(format!(
                        "the pressure at {} needs `pressure`, or `level` and `unit_weight`.",
                        p.place
                    )))
                }
            };
            let faces = body.faces(&p.place)?.iter();
            loads
                .faces
                .extend(faces.map(|&(c, f)| (c, f, load.clone())));
        }
        for Object(t) in &stage.tractions {
            let load = FaceLoad::Traction(vec![vector("traction", &t.traction, dim)?]);
            let faces = body.faces(&t.place)?.iter();
            loads
                .faces
                .extend(faces.map(|&(c, f)| (c, f, load.clone())));
        }
        let mut flow = None;
        if let Some(id) = &stage.seepage {
            let seepage = options.seepage.as_ref();
            let Object(seepage) = seepage
                .ok_or_else(|| missing(format!("flow {id} is missing: there is no `seepage`.")))?;
            let found = seepage.flows.iter().position(|f| f.0.id == *id);
            let found = found.ok_or_else(|| missing(format!("flow {id} is missing.")))?;
            let pushes = seepage.flows[found]
                .0
                .pushes(body, seepage.water_unit_weight)?;
            loads.faces.extend(pushes);
            flow = Some(found);
        }
        let mut heat = None;
        if let Some(Object(t)) = &stage.temperature {
            heat = t.source(options)?;
            self.need(body, "expansion", |m| m.expansion, "temperature")?;
            if let Some(change) = t.change {
                loads.temperature = Some(vec![change; body.mesh.nodes().len()]);
            }
        }
        let steps = stage.steps.unwrap_or(1);
        if !(1..=MAX_STEPS).contains(&steps) {
            return Err(invalid(format!("`steps` must be from 1 to {MAX_STEPS}.")));
        }
        Ok(Plan {
            loads,
            flow,
            heat,
            after,
            settings: NewtonSettings {
                steps,
                ..NewtonSettings::default()
            },
        })
    }

    pub fn check(&self, body: &Body, options: &Options) -> EResult<()> {
        self.materials(body)?;
        self.supports(body)?;
        if self.stages.is_empty() {
            return Err(invalid("`stages` cannot be empty."));
        }
        unique("stage", self.stages.iter().map(|s| &s.0.id))?;
        self.plans(body, options)?;
        for Object(reduction) in &self.strength_reductions {
            reduction
                .stage(self)
                .and(reduction.settings())
                .map_err(within("strength_reductions".into()))?;
        }
        Ok(())
    }
}

impl Temperature {
    /// None for a change given as a number.
    fn source(&self, options: &Options) -> EResult<Option<HeatSource>> {
        let (id, reference) = match (self.change, &self.run, self.reference) {
            (Some(_), None, None) if self.interval.is_none() => return Ok(None),
            (None, Some(run), Some(reference)) => (run, reference),
            _ => {
                return Err(invalid(
                    "`temperature` needs `change`, or `run` and `reference`, the temperature without stress.",
                ))
            }
        };
        let heat = options.heat.as_ref();
        let Object(heat) =
            heat.ok_or_else(|| missing(format!("run {id} is missing: there is no `heat`.")))?;
        let run = heat.runs.iter().position(|r| r.0.id == *id);
        let run = run.ok_or_else(|| missing(format!("run {id} is missing.")))?;
        let intervals = &heat.runs[run].0.intervals;
        let interval = match &self.interval {
            None if intervals.is_empty() => 0,
            None => {
                return Err(missing(format!(
                    "run {id} changes in time: say the `interval` at whose end it is taken."
                )))
            }
            Some(name) => {
                let found = intervals.iter().position(|i| i.0.id == *name);
                found.ok_or_else(|| missing(format!("run {id} has no interval {name}.")))?
            }
        };
        Ok(Some(HeatSource {
            run,
            interval,
            reference,
        }))
    }
}

impl Reduction {
    /// Index of its stage.
    pub fn stage(&self, stress: &Stress) -> EResult<usize> {
        let found = stress.stages.iter().position(|s| s.0.id == self.stage);
        found.ok_or_else(|| missing(format!("stage {} is missing.", self.stage)))
    }

    pub fn settings(&self) -> EResult<ReductionSettings> {
        let usual = ReductionSettings::default();
        let range = [
            self.smallest.unwrap_or(usual.range[0]),
            self.largest.unwrap_or(usual.range[1]),
        ];
        let first = self
            .first
            .unwrap_or_else(|| usual.first.clamp(range[0].min(range[1]), range[1]));
        let precision = self.precision.unwrap_or(usual.precision);
        check_positive(&[("smallest", range[0]), ("precision", precision)])?;
        if precision < 1e-6 {
            return Err(invalid("`precision` must not be below 0.000001."));
        }
        if !(range[0] <= first && first <= range[1]) {
            return Err(invalid("`first` must be between `smallest` and `largest`."));
        }
        Ok(ReductionSettings {
            first,
            range,
            precision,
            ..usual
        })
    }
}
