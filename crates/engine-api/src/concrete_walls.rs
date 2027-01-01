//! Walls of `concrete_design`: a group of the model with one section in some stories.
//!
//! The forces of a wall are those that its group carries across the levels of each story, so
//! shells, members, and both together serve alike. Here are the input and its geometry; see
//! [`crate::run`] for the comparison.
use crate::concrete_line::{cross, dot, unit};
use crate::concrete_members::{bends_once, Asked, Slenderness, BENDS_TWICE};
use crate::concrete_sections::{Input, Options};
use crate::extensions::optional;
use crate::input::{Execution, Object};
use engine_analysis::stories::Stories;
use engine_core::math;
use engine_core::{Dim, EResult, EngineError};
use serde::Deserialize;

const UP: [f64; 3] = [0.0, 0.0, 1.0];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Wall {
    pub group: String,
    /// All those that the group crosses without this.
    #[serde(default)]
    pub stories: Vec<String>,
    pub section: String,
    /// Horizontal direction of local y of the section; local x points up.
    pub along: [f64; 3],
    /// Global `[x, y]` of the origin of the section. Without it, a centered section has its
    /// centroid where the group has it at each level.
    #[serde(default, deserialize_with = "optional")]
    pub origin: Option<[f64; 2]>,
    /// Cases and combinations compared with the strength and the shear of the section.
    #[serde(default)]
    pub strength: Vec<String>,
    /// Those compared with its service state.
    #[serde(default)]
    pub service: Vec<String>,
    /// Adds the vertical tension of shear and torsion to the axial force.
    #[serde(default)]
    pub shear_tension: bool,
    /// Multiplies the shear of `strength`, for codes that ask more shear than bending.
    #[serde(default, deserialize_with = "optional")]
    pub shear_factor: Option<f64>,
    /// Moments that the wall adds between the floors that hold it.
    #[serde(default, deserialize_with = "optional")]
    pub slenderness: Option<Object<Slenderness>>,
    /// Horizontal directions in which the wall sways, both ways, to know its compressed zone.
    #[serde(default)]
    pub sway: Vec<[f64; 3]>,
}

/// Story of a wall.
pub(crate) struct Panel {
    pub story: String,
    pub height: f64,
    /// Axes in which the results give the forces of the group.
    pub axes: [[f64; 3]; 3],
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: String) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

/// Unit vector of a horizontal direction.
fn horizontal(v: [f64; 3], name: &str) -> EResult<[f64; 3]> {
    let (v, size) = unit(v);
    if size == 0.0 || dot(v, UP).abs() > 1e-9 {
        return Err(invalid(format!("`{name}` needs a horizontal direction.")));
    }
    Ok(v)
}

impl Wall {
    /// One that only says where its forces are, about the centroid of the group without `origin`.
    pub fn plain(
        group: String,
        stories: Vec<String>,
        along: [f64; 3],
        origin: Option<[f64; 2]>,
    ) -> Self {
        Self {
            group,
            stories,
            section: String::new(),
            along,
            origin,
            strength: vec![],
            service: vec![],
            shear_tension: false,
            shear_factor: None,
            slenderness: None,
            sway: vec![],
        }
    }

    /// Checks where it is, and gives its stories.
    pub fn placed(&self, e: &Execution) -> EResult<Vec<Panel>> {
        if !e.stories.groups.iter().any(|g| g.id == self.group) {
            return Err(missing(format!("group {} is missing.", self.group)));
        }
        for id in &self.stories {
            if !e.stories.stories.iter().any(|s| s.id == *id) {
                return Err(missing(format!("story {id} is missing.")));
            }
        }
        self.axes()?;
        self.panels(e, &crate::stories::build(e)?)
    }

    pub fn asked<'a>(&'a self, section: &'a Input) -> Asked<'a> {
        Asked {
            section,
            strength: &self.strength,
            service: &self.service,
            shear_tension: self.shear_tension,
            slenderness: self.slenderness.as_ref().map(|s| &s.0),
        }
    }

    /// Local y and z of the section in global axes.
    pub fn axes(&self) -> EResult<[[f64; 3]; 2]> {
        let y = horizontal(self.along, "along")?;
        Ok([y, cross(UP, y)])
    }

    /// Angle of a direction of sway from local y toward z.
    pub fn angle(&self, toward: [f64; 3]) -> EResult<f64> {
        let toward = horizontal(toward, "sway")?;
        let [y, z] = self.axes()?;
        Ok(math::atan2(dot(toward, z), dot(toward, y)))
    }

    /// Stories of the wall, in the order of the model.
    pub fn panels(&self, e: &Execution, stories: &Stories) -> EResult<Vec<Panel>> {
        let group = e.stories.groups.iter().find(|g| g.id == self.group);
        let along = group.and_then(|g| g.along).unwrap_or([1.0, 0.0, 0.0]);
        let along = horizontal(along, "along")?;
        let axes = [along, cross(UP, along), UP];
        let mut panels = Vec::new();
        for (levels, points) in stories.points() {
            let named = self.stories.contains(&levels.id);
            if !(named || self.stories.is_empty()) {
                continue;
            }
            let own = points[1..].iter().find(|(id, _)| *id == self.group);
            if own.is_some_and(|(_, p)| p.bottom.is_some() && p.top.is_some()) {
                panels.push(Panel {
                    story: levels.id.clone(),
                    height: levels.top - levels.bottom,
                    axes,
                });
            } else if named {
                return Err(invalid(format!(
                    "group {} does not cross both levels of story {}.",
                    self.group, levels.id
                )));
            }
        }
        if panels.is_empty() {
            return Err(invalid(format!(
                "group {} does not cross both levels of any story.",
                self.group
            )));
        }
        Ok(panels)
    }

    fn check(
        &self,
        e: &Execution,
        options: &Options,
        stories: &Stories,
        known: Option<&[&str]>,
    ) -> EResult<()> {
        if !e.stories.groups.iter().any(|g| g.id == self.group) {
            return Err(missing(format!("group {} is missing.", self.group)));
        }
        for (i, id) in self.stories.iter().enumerate() {
            if !e.stories.stories.iter().any(|s| s.id == *id) {
                return Err(missing(format!("story {id} is missing.")));
            }
            if self.stories[..i].contains(id) {
                let text = format!("story {id} appears twice.");
                return Err(EngineError::new("ENG-E-0002", text));
            }
        }
        self.panels(e, stories)?;
        self.axes()?;
        let section = options.section(&self.section)?;
        if self.origin.is_none() && !section.centered {
            return Err(invalid(
                "it needs `origin`, or a section with `centered`, to place the section in the plan.",
            ));
        }
        if self.strength.is_empty() && self.service.is_empty() {
            return Err(invalid("it needs `strength` or `service`."));
        }
        self.asked(section).validate(known)?;
        if self.slenderness.is_some() && !bends_once(e, &self.strength) {
            return Err(invalid(BENDS_TWICE));
        }
        if self.shear_factor.is_some_and(|f| f <= 0.0) {
            return Err(invalid("`shear_factor` must be strictly positive."));
        }
        if !self.sway.is_empty() && (self.strength.is_empty() || section.strength.is_none()) {
            return Err(invalid("`sway` needs `strength` in it and in its section."));
        }
        self.sway
            .iter()
            .try_for_each(|d| self.angle(*d).map(|_| ()))
    }
}

pub(crate) fn validate(e: &Execution, options: &Options, known: Option<&[&str]>) -> EResult<()> {
    if options.walls.is_empty() {
        return Ok(());
    }
    if e.model.nodes.iter().any(|n| n.dim != Dim::D3) {
        return Err(invalid(
            "concrete_design.walls needs a model in space; in the plane, use `members`.",
        ));
    }
    let stories = crate::stories::build(e)?;
    for (i, Object(wall)) in options.walls.iter().enumerate() {
        let place = format!("concrete_design.walls[{i}]");
        wall.check(e, options, &stories, known)
            .map_err(crate::concrete_sections::within(place))?;
    }
    Ok(())
}
