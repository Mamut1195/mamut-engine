//! Seepage of `solids`: grounds and flows.
use super::{Body, Directions};
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::Object;
use crate::retaining_walls::{check_positive, invalid};
use engine_core::EResult;
use engine_elements_solid::seepage::SeepageBoundary;
use engine_elements_solid::{Conductivity, FaceLoad};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Seepage {
    materials: Vec<Object<Ground>>,
    pub water_unit_weight: f64,
    pub flows: Vec<Object<Flow>>,
    /// Writes the gradient and velocity at the integration points.
    #[serde(default)]
    pub points: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ground {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    #[serde(default, deserialize_with = "optional")]
    conductivity: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    conductivities: Option<Vec<f64>>,
    #[serde(default, deserialize_with = "optional")]
    axis: Option<Vec<f64>>,
    #[serde(default, deserialize_with = "optional")]
    in_plane: Option<Vec<f64>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Flow {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub free_surface: bool,
    pub heads: Vec<Object<Head>>,
    #[serde(default)]
    inflows: Vec<Object<Inflow>>,
    /// Places open to the air, where water may come out.
    #[serde(default)]
    pub exits: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Head {
    #[serde(deserialize_with = "nonempty")]
    pub place: String,
    head: f64,
    /// The water outside pushes on the sides of the place in the stages that take this flow.
    #[serde(default = "yes")]
    pushes: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inflow {
    #[serde(deserialize_with = "nonempty")]
    place: String,
    rate: f64,
}

fn yes() -> bool {
    true
}

impl Seepage {
    pub fn grounds(&self, body: &Body) -> EResult<Vec<Conductivity>> {
        body.per_material(
            &self.materials,
            |m| &m.id,
            |m| {
                Directions {
                    conductivity: m.conductivity,
                    conductivities: m.conductivities.as_ref(),
                    axis: m.axis.as_ref(),
                    in_plane: m.in_plane.as_ref(),
                }
                .build(body.dim())
            },
        )
    }

    pub fn check(&self, body: &Body) -> EResult<()> {
        self.grounds(body)?;
        check_positive(&[("water_unit_weight", self.water_unit_weight)])?;
        if self.flows.is_empty() {
            return Err(invalid("`flows` cannot be empty."));
        }
        unique("flow", self.flows.iter().map(|f| &f.0.id))?;
        for Object(flow) in &self.flows {
            flow.boundary(body)
                .map_err(within(format!("flow {}", flow.id)))?;
        }
        Ok(())
    }
}

impl Flow {
    pub fn boundary(&self, body: &Body) -> EResult<SeepageBoundary> {
        if self.heads.is_empty() {
            return Err(invalid("it needs one of `heads` or more."));
        }
        if !self.free_surface && !self.exits.is_empty() {
            return Err(invalid(
                "`exits` are only for `free_surface`; without it, give their head.",
            ));
        }
        let mut boundary = SeepageBoundary::default();
        for Object(given) in &self.heads {
            let nodes = body.nodes(&given.place)?;
            boundary
                .heads
                .extend(nodes.iter().map(|&n| (n, given.head)));
        }
        for Object(inflow) in &self.inflows {
            let faces = body.faces(&inflow.place)?;
            let faces = faces.iter().map(|&(c, f)| (c, f, inflow.rate));
            boundary.inflows.extend(faces);
        }
        for place in &self.exits {
            boundary.seepage_nodes.extend(body.nodes(place)?);
        }
        Ok(boundary)
    }

    /// Pressure of the water outside on the body.
    pub fn pushes(&self, body: &Body, unit_weight: f64) -> EResult<Vec<(usize, usize, FaceLoad)>> {
        let mut loads = Vec::new();
        for Object(given) in self.heads.iter().filter(|h| h.0.pushes) {
            let load = FaceLoad::Hydrostatic {
                level: given.head,
                unit_weight,
            };
            let faces = body.some_faces(&given.place)?;
            loads.extend(faces.iter().map(|&(c, f)| (c, f, load.clone())));
        }
        Ok(loads)
    }
}
