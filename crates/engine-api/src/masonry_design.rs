//! `masonry_design`: walls, piers, spandrels, and infills of a structure, and which results load
//! them.
//!
//! The materials, their reinforcement, and the infills are those of `masonry`. [`crate::run`]
//! takes the forces from the finished analysis.
pub(crate) mod shared;

use crate::concrete_members::{loads, named};
use crate::concrete_sections::{unique, within};
use crate::concrete_walls;
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use crate::masonry::{self, Reinforcement};
use engine_core::{Dim, EResult, EngineError};
use engine_design::masonry::confinement::Confinement as Truss;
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
    #[serde(default)]
    shared_ties_detail: bool,
}

#[derive(Deserialize)]
#[serde(from = "Raw")]
pub(crate) struct Options {
    /// Materials, sections, and infills.
    pub masonry: masonry::Options,
    pub walls: Vec<Object<Wall>>,
    pub struts: Vec<Object<Strut>>,
    /// Each shared tie also in each case, and where only one wall has it.
    pub shared_ties_detail: bool,
}

impl From<Raw> for Options {
    fn from(raw: Raw) -> Self {
        Self {
            masonry: masonry::Options::shared(raw.masonries, raw.infills, raw.concrete_design),
            walls: raw.walls,
            struts: raw.struts,
            shared_ties_detail: raw.shared_ties_detail,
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
    /// Global `[x, y]` of the middle of the length of the group; its centroid without this.
    #[serde(default, deserialize_with = "optional")]
    pub origin: Option<[f64; 2]>,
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
    #[serde(default, deserialize_with = "optional")]
    pub confinement: Option<Object<Confinement>>,
}

/// Concrete ties around the panels of a wall, for when its masonry cracks along the diagonal.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Confinement {
    /// Vertical ones, along the wall.
    pub ties: Vec<Object<Tie>>,
    /// Section of the horizontal ones.
    #[serde(default, deserialize_with = "optional")]
    pub beam: Option<String>,
    /// Part of the push of a strut that enters through the vertical tie, and the rest through the
    /// horizontal one; without it, each of them is given the whole push.
    #[serde(default, deserialize_with = "optional")]
    pub push_on_ties: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Tie {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Its axis from the middle of the length of the wall, m.
    pub at: f64,
    #[serde(default, deserialize_with = "optional")]
    pub section: Option<String>,
    /// Name of a tie of several walls, the same one in all of them.
    #[serde(default, deserialize_with = "optional")]
    pub shared: Option<String>,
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
                let (stories, origin) = (self.stories.clone(), self.origin);
                let wall = concrete_walls::Wall::plain(group.clone(), stories, along, origin);
                Ok(Source::Group(Box::new(wall)))
            }
            _ => Err(invalid(
                "it needs one of `member`, `strip`, and `group` to give its forces.",
            )),
        }
    }

    /// Its ties that other walls share, by position.
    pub fn shared(&self) -> impl Iterator<Item = (usize, &Tie, &String)> {
        let ties = self.confinement.iter().flat_map(|c| &c.0.ties);
        let ties = ties.enumerate();
        ties.filter_map(|(i, Object(tie))| Some((i, tie, tie.shared.as_ref()?)))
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
            if self.confinement.is_some() && self.origin.is_none() {
                return Err(missing(
                    "`confinement` of a group needs `origin`, the `[x, y]` of the middle of its length.",
                ));
            }
        } else if self.along.is_some() || !self.stories.is_empty() {
            return Err(invalid("`stories` and `along` are only for a group."));
        } else if self.origin.is_some() {
            return Err(invalid("`origin` is only for a group."));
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
        if let Some(Object(given)) = &self.confinement {
            given
                .check(self, sections)
                .map_err(within("confinement".into()))?;
        }
        Ok(())
    }
}

impl Confinement {
    /// Its truss in a panel of some height between floors.
    pub fn truss(&self, height: f64) -> EResult<Truss> {
        Truss::new(self.ties.iter().map(|t| t.0.at).collect(), height)
    }

    fn check(&self, wall: &Wall, sections: &masonry::Sections) -> EResult<()> {
        if wall.tie > 0.0 {
            return Err(invalid(
                "`tie` is for a spandrel, and this is for a wall that stands.",
            ));
        }
        unique("tie", self.ties.iter().map(|t| &t.0.id))?;
        unique("shared tie", wall.shared().map(|(.., name)| name))?;
        self.truss(1.0)?;
        for Object(tie) in &self.ties {
            let place = within(format!("tie {}", tie.id));
            if tie.at.abs() > wall.length / 2.0 {
                return Err(place(invalid(
                    "`at` is out of the wall: it goes from the middle of `length`.",
                )));
            }
            if let Some(id) = &tie.section {
                masonry::section_named(sections, id).map_err(place)?;
            }
        }
        if let Some(id) = &self.beam {
            masonry::section_named(sections, id).map_err(within("`beam`".into()))?;
        }
        if self.push_on_ties.is_some_and(|p| !(0.0..=1.0).contains(&p)) {
            return Err(invalid("`push_on_ties` goes from 0 to 1."));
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
    let pushes = e
        .concrete_design
        .iter()
        .any(|d| !d.infill_pushes.is_empty());
    if options.walls.is_empty() && options.struts.is_empty() && !pushes {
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
    shared::stretches(e, options, &sections)?;
    for (i, Object(strut)) in options.struts.iter().enumerate() {
        let place = within(format!("struts[{i}]"));
        strength(&strut.strength).map_err(&place)?;
        strut.check(e, options).map_err(place)?;
    }
    Ok(())
}
