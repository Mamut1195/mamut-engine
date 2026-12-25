//! `masonry_design`: walls, piers, spandrels, and infills of a structure, and which results load
//! them.
//!
//! The materials, their reinforcement, and the infills are those of `masonry`. [`crate::run`]
//! takes the forces from the finished analysis.
use crate::concrete_members::{loads, named};
use crate::concrete_sections::{unique, within};
use crate::concrete_walls;
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use crate::masonry::{self, Reinforcement};
use engine_core::{Dim, EResult, EngineError};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    masonries: Vec<Object<masonry::Material>>,
    #[serde(default)]
    walls: Vec<Object<Wall>>,
    #[serde(default)]
    infills: Vec<Object<masonry::plane::Infill>>,
    #[serde(default)]
    struts: Vec<Object<Strut>>,
    #[serde(default, deserialize_with = "optional")]
    concrete_design: Option<Object<crate::concrete_sections::Options>>,
}

#[derive(Deserialize)]
#[serde(from = "Raw")]
pub(crate) struct Options {
    /// Materials, sections, and infills.
    pub masonry: masonry::Options,
    pub walls: Vec<Object<Wall>>,
    pub struts: Vec<Object<Strut>>,
}

impl From<Raw> for Options {
    fn from(raw: Raw) -> Self {
        Self {
            masonry: masonry::Options::shared(raw.masonries, raw.infills, raw.concrete_design),
            walls: raw.walls,
            struts: raw.struts,
        }
    }
}

/// Rectangular wall, pier, or spandrel, read from a member, a strip, or a group by stories.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Wall {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub masonry: String,
    #[serde(default, deserialize_with = "optional")]
    pub member: Option<u32>,
    #[serde(default, deserialize_with = "optional")]
    pub strip: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    pub group: Option<String>,
    /// Of the group; all those that it crosses without this.
    #[serde(default)]
    pub stories: Vec<String>,
    /// Horizontal direction of the length of the group.
    #[serde(default, deserialize_with = "optional")]
    pub along: Option<[f64; 3]>,
    /// In its plane, m: the height of a spandrel.
    pub length: f64,
    pub thickness: f64,
    /// Local axis of the member or strip along `length`; y unless given.
    #[serde(default, deserialize_with = "optional")]
    pub in_plane: Option<Local>,
    /// Between floors, m; that of the member, the strip, or the story unless given.
    #[serde(default, deserialize_with = "optional")]
    pub height: Option<f64>,
    /// Compression that a tie or bars along a spandrel can add, N.
    #[serde(default)]
    pub tie: f64,
    pub strength: Vec<String>,
    #[serde(default, deserialize_with = "optional")]
    pub reinforcement: Option<Object<Reinforcement>>,
    #[serde(default, deserialize_with = "optional")]
    pub out_of_plane: Option<Object<OutOfPlane>>,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Local {
    Y,
    Z,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OutOfPlane {
    /// Of the crushing stress.
    pub factor: f64,
}

/// Members that stand for the diagonals of an infill.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Strut {
    pub infill: String,
    pub members: Vec<u32>,
    pub strength: Vec<String>,
}

/// What gives the forces of a wall.
pub(crate) enum Source<'a> {
    /// ID and place in the model.
    Member(u32, usize),
    Strip(&'a str),
    /// One part for each story.
    Group(Box<concrete_walls::Wall>),
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

fn place(e: &Execution, id: u32) -> EResult<usize> {
    let found = e.model.members.iter().position(|m| m.id.0 == id);
    found.ok_or_else(|| missing(format!("member {id} is missing.")))
}

impl Wall {
    pub fn source(&self, e: &Execution) -> EResult<Source<'_>> {
        match (self.member, &self.strip, &self.group) {
            (Some(id), None, None) => Ok(Source::Member(id, place(e, id)?)),
            (None, Some(id), None) => {
                if !e.strips.iter().any(|s| s.id == *id) {
                    return Err(missing(format!("strip {id} is missing.")));
                }
                Ok(Source::Strip(id))
            }
            (None, None, Some(group)) => {
                let along = self.along.ok_or_else(|| {
                    missing("a group needs `along`, the horizontal direction of its length.")
                })?;
                let wall = concrete_walls::Wall::plain(group.clone(), self.stories.clone(), along);
                Ok(Source::Group(Box::new(wall)))
            }
            _ => Err(invalid(
                "it needs one of `member`, `strip`, and `group` to give its forces.",
            )),
        }
    }

    /// Between floors, m, when the source has this length.
    pub fn height(&self, length: f64) -> f64 {
        self.height.unwrap_or(length)
    }

    fn check(&self, e: &Execution, options: &Options, sections: &masonry::Sections) -> EResult<()> {
        let sizes = [
            ("length", Some(self.length)),
            ("thickness", Some(self.thickness)),
            ("height", self.height),
            (
                "out_of_plane.factor",
                self.out_of_plane.as_ref().map(|o| o.0.factor),
            ),
        ];
        for (name, value) in sizes {
            if value.is_some_and(|v| !(v.is_finite() && v > 0.0)) {
                return Err(invalid(format!("`{name}` must be strictly positive.")));
            }
        }
        if !(self.tie.is_finite() && self.tie >= 0.0) {
            return Err(invalid("`tie` cannot be negative."));
        }
        let source = self.source(e)?;
        if let Source::Group(wall) = &source {
            if e.model.nodes.iter().any(|n| n.dim != Dim::D3) {
                return Err(invalid("a group needs a model in space: use its members."));
            }
            if self.in_plane.is_some() {
                return Err(invalid(
                    "`in_plane` is for a member or a strip: give `along`.",
                ));
            }
            wall.placed(e)?;
        } else if self.along.is_some() || !self.stories.is_empty() {
            return Err(invalid("`stories` and `along` are only for a group."));
        }
        if let Source::Member(_, index) = source {
            if e.elements[index].kind.starts_with("truss") {
                return Err(invalid("a truss has no bending: put it in `struts`."));
            }
            if e.model.nodes.iter().all(|n| n.dim == Dim::D2)
                && (self.out_of_plane.is_some() || self.in_plane == Some(Local::Z))
            {
                return Err(invalid(
                    "a plane model only bends in its plane, along local y.",
                ));
            }
        }
        options
            .masonry
            .section_of(&self.masonry, self.length, self.thickness, 1.0)?;
        if self.out_of_plane.is_some() {
            options.masonry.strip_of(&self.masonry)?;
        }
        if let Some(Object(given)) = &self.reinforcement {
            given
                .along(sections, self.length)
                .map_err(within("reinforcement".into()))?;
        }
        Ok(())
    }
}

impl Strut {
    fn check(&self, e: &Execution, options: &Options) -> EResult<()> {
        options.masonry.infill(&self.infill)?;
        if self.members.is_empty() {
            return Err(invalid("it needs `members`, the diagonals of the model."));
        }
        for id in &self.members {
            place(e, *id)?;
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(options) = &e.masonry_design else {
        return Ok(());
    };
    if !e.allow_experimental {
        return Err(EngineError::new(
            "ENG-E-0013",
            "`masonry_design` is experimental: it needs options.allow_experimental = true.",
        ));
    }
    let known = loads(e)?;
    check(options, e, known.as_deref()).map_err(within("masonry_design".into()))
}

fn check(options: &Options, e: &Execution, known: Option<&[&str]>) -> EResult<()> {
    if options.walls.is_empty() && options.struts.is_empty() {
        return Err(invalid("it needs `walls` or `struts`."));
    }
    let sections = options.masonry.check_shared()?;
    unique("wall", options.walls.iter().map(|w| &w.0.id))?;
    let strength = |names: &[String]| {
        if names.is_empty() {
            return Err(invalid("`strength` needs a case or combination."));
        }
        named(known, names).map_err(missing)
    };
    for Object(wall) in &options.walls {
        let place = within(format!("wall {}", wall.id));
        strength(&wall.strength).map_err(&place)?;
        wall.check(e, options, &sections).map_err(place)?;
    }
    for (i, Object(strut)) in options.struts.iter().enumerate() {
        let place = within(format!("struts[{i}]"));
        strength(&strut.strength).map_err(&place)?;
        strut.check(e, options).map_err(place)?;
    }
    Ok(())
}
