//! Whole buildings: their stories from the lowest up, the walls of each one, and the cases.
use super::{check_length, invalid, missing, Hole, Options, Reinforcement, Sections};
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::Object;
use engine_core::EResult;
use engine_design::masonry::building as whole;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Building {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// `rigid` or `flexible`.
    floor: String,
    /// Lets the torsion that opposes the direct shear reduce it.
    #[serde(default)]
    torsion_helps: bool,
    pub stories: Vec<Object<Story>>,
    pub cases: Vec<Object<Case>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Story {
    height: f64,
    floor_area: f64,
    /// Opposite corners of the floor, for a flexible one.
    #[serde(default, deserialize_with = "optional")]
    extent: Option<[[f64; 2]; 2]>,
    pub walls: Vec<Object<Wall>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Wall {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    masonry: String,
    start: [f64; 2],
    end: [f64; 2],
    thickness: f64,
    #[serde(default)]
    openings: Vec<Object<Hole>>,
    #[serde(default, deserialize_with = "optional")]
    stiffness: Option<f64>,
    /// Of its floor, N, without the wall.
    #[serde(default)]
    dead_load: f64,
    #[serde(default)]
    live_load: f64,
    /// Walls of the story above that rest on it; the one with its `id` unless given.
    #[serde(default, deserialize_with = "optional")]
    carries: Option<Vec<String>>,
    #[serde(default)]
    transferred: bool,
    #[serde(default)]
    pub reinforcement: Vec<Object<Reinforcement>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Case {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    dead: f64,
    #[serde(default, deserialize_with = "optional")]
    live: Option<f64>,
    lateral: Vec<Object<Lateral>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lateral {
    force: [f64; 2],
    at: [f64; 2],
    #[serde(default)]
    torque: f64,
}

impl Wall {
    /// Whether a pier has ties or bars.
    pub fn reinforces(&self, pier: usize) -> bool {
        let mut given = self.reinforcement.iter();
        given.any(|r| r.0.pier.unwrap_or(0) == pier)
    }

    fn build<'a>(
        &'a self,
        options: &Options,
        sections: &'a Sections,
        above: Option<&Story>,
    ) -> EResult<whole::Wall<'a>> {
        let masonry = options.material(&self.masonry)?;
        let mut material = masonry.in_plane()?;
        material.unit_weight = masonry.need("unit_weight", masonry.unit_weight)?;
        if self.stiffness.is_none() || !self.openings.is_empty() {
            material.elastic = Some(masonry.elastic()?);
        }
        let find = |id: &String| {
            let walls = above.map_or(&[][..], |story| &story.walls);
            walls.iter().position(|wall| wall.0.id == *id)
        };
        let carries = match &self.carries {
            None => find(&self.id).into_iter().collect(),
            Some(ids) => {
                let found = ids.iter().map(|id| {
                    find(id).ok_or_else(|| {
                        missing(format!(
                            "it carries wall {id}, which the story above does not have."
                        ))
                    })
                });
                found.collect::<EResult<_>>()?
            }
        };
        let open = !self.openings.is_empty();
        let mut strengthening = Vec::with_capacity(self.reinforcement.len());
        for (i, Object(given)) in self.reinforcement.iter().enumerate() {
            let place = within(format!("reinforcement[{i}]"));
            let pier = match given.pier {
                Some(pier) => pier,
                None if open => {
                    return Err(place(missing(
                        "a wall with openings needs `pier`, from 0 at its start.",
                    )))
                }
                None => 0,
            };
            strengthening.push((pier, given.build(sections).map_err(place)?));
        }
        Ok(whole::Wall {
            name: &self.id,
            start: self.start,
            end: self.end,
            thickness: self.thickness,
            material,
            openings: self.openings.iter().map(|hole| hole.0.build()).collect(),
            stiffness: self.stiffness,
            loads: [self.dead_load, self.live_load],
            carries,
            transferred: self.transferred,
            strengthening,
        })
    }
}

impl Building {
    pub fn rows(&self) -> usize {
        let walls = self.stories.iter().map(|s| {
            let piers = |w: &Object<Wall>| w.0.openings.len().saturating_add(1);
            let piers = s.0.walls.iter().map(piers).fold(0, usize::saturating_add);
            let states = s.0.walls.len().saturating_add(1);
            states
                .saturating_mul(self.cases.len())
                .saturating_add(piers)
        });
        walls.fold(0, usize::saturating_add)
    }

    pub fn build<'a>(
        &'a self,
        options: &Options,
        sections: &'a Sections,
    ) -> EResult<whole::Building<'a>> {
        let mut stories = Vec::with_capacity(self.stories.len());
        for (i, Object(story)) in self.stories.iter().enumerate() {
            let above = self.stories.get(i + 1).map(|s| &s.0);
            let wall = |Object(wall): &'a Object<Wall>| {
                wall.build(options, sections, above)
                    .map_err(within(format!("story {i}, wall {}", wall.id)))
            };
            stories.push(whole::Story {
                height: story.height,
                area: story.floor_area,
                extent: story.extent,
                walls: story.walls.iter().map(wall).collect::<EResult<_>>()?,
            });
        }
        Ok(whole::Building {
            diaphragm: match self.floor.as_str() {
                "rigid" => whole::Diaphragm::Rigid,
                "flexible" => whole::Diaphragm::Flexible,
                other => {
                    return Err(invalid(format!(
                        "`floor` is rigid or flexible, not {other}."
                    )))
                }
            },
            torsion_helps: self.torsion_helps,
            stories,
        })
    }

    pub fn load(&self, case: &Case) -> EResult<whole::LoadCase> {
        let mut walls = self.stories.iter().flat_map(|s| &s.0.walls);
        let live = match case.live {
            Some(live) => live,
            None if walls.any(|w| w.0.live_load != 0.0) => return Err(missing(
                "it needs `live`, the factor of `live_load`, which some wall has; 0 leaves it out.",
            )),
            None => 0.0,
        };
        let lateral = case.lateral.iter().map(|Object(load)| whole::Lateral {
            force: load.force,
            at: load.at,
            torque: load.torque,
        });
        Ok(whole::LoadCase {
            gravity: [case.dead, live],
            lateral: lateral.collect(),
        })
    }

    pub fn check(&self, options: &Options, sections: &Sections) -> EResult<()> {
        for (i, Object(story)) in self.stories.iter().enumerate() {
            unique(
                &format!("wall in story {i}:"),
                story.walls.iter().map(|w| &w.0.id),
            )?;
        }
        if self.cases.is_empty() {
            return Err(invalid("it needs at least one of `cases`."));
        }
        unique("case", self.cases.iter().map(|c| &c.0.id))?;
        let built = self.build(options, sections)?;
        let ready = built.prepare()?;
        for (i, story) in built.stories.iter().enumerate() {
            for (j, wall) in story.walls.iter().enumerate() {
                let piers = ready.piers(i, j);
                for (pier, added) in &wall.strengthening {
                    // `prepare` found every pier.
                    let length = piers.get(*pier).map_or(0.0, |p| p.0);
                    check_length(added, length)
                        .map_err(within(format!("story {i}, wall {}", wall.name)))?;
                }
            }
        }
        for Object(case) in &self.cases {
            let place = within(format!("case {}", case.id));
            let load = self.load(case).map_err(&place)?;
            ready.forces(&load).map_err(place)?;
        }
        Ok(())
    }
}
