//! Slabs of `concrete_design`: shells with bars in two directions.
//!
//! Every shell has its own local axes, so here the bars and the moments go from one to the
//! other. See [`crate::run`] for the comparison and [`engine_design::slab`] for the mechanics.
use crate::concrete_line::{dot, unit};
use crate::concrete_members::named;
use crate::concrete_sections::{unique, within, Choice, Input, Options};
use crate::extensions::optional;
use crate::input::{Execution, Object};
use engine_core::math;
use engine_core::{EResult, EngineError};
use engine_design::slab::{Mesh, Moments};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::FRAC_PI_2;

/// Least part of a direction that has to lie on a shell to project it.
const ON_SHELL: f64 = 0.1;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Slab {
    pub id: String,
    pub shells: Vec<u32>,
    /// Global direction of the first bars; each shell takes its projection.
    along: [f64; 3],
    /// That of the second ones; without it, normal to the first ones on each shell.
    #[serde(default, deserialize_with = "optional")]
    across: Option<[f64; 3]>,
    /// Global direction that the top face looks at.
    #[serde(default = "upward")]
    up: [f64; 3],
    /// Cases and combinations that bend it.
    pub strength: Vec<String>,
    /// Sections with the bars of each direction, whose local z goes to the top face. They can
    /// have any width.
    #[serde(default, deserialize_with = "optional")]
    sections: Option<[String; 2]>,
    /// Takes only the center of each shell, not its corners.
    #[serde(default)]
    pub centers: bool,
}

fn upward() -> [f64; 3] {
    [0.0, 0.0, 1.0]
}

/// Bars of a slab in the local axes of a shell.
pub(crate) struct Panel {
    /// Place of the shell in the model.
    pub index: usize,
    pub mesh: Mesh,
    /// Along the first bars, and normal to them.
    axes: [[f64; 2]; 2],
    /// Turns the moments that stretch the local +z face into those that stretch the bottom.
    sign: f64,
}

impl Panel {
    /// From `[Mx, My, Mxy]` of the shell to moments that stretch the bottom when positive.
    pub fn moments(&self, [x, y, xy]: [f64; 3]) -> Moments {
        Moments {
            x: self.sign * x,
            y: self.sign * y,
            xy: self.sign * xy,
        }
    }

    /// `[along, across, torsion]` in the axes of the first bars. Adding zero turns −0 into 0.
    pub fn along(&self, m: Moments) -> [f64; 3] {
        let [a, b] = self.axes;
        let between = |p: [f64; 2], q: [f64; 2]| {
            p[0] * q[0] * m.x + p[1] * q[1] * m.y + (p[0] * q[1] + p[1] * q[0]) * m.xy + 0.0
        };
        [between(a, a), between(b, b), between(a, b)]
    }
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

impl Slab {
    pub fn sections<'a>(&self, options: &'a Options) -> EResult<Option<[&'a Input; 2]>> {
        let Some([first, second]) = &self.sections else {
            return Ok(None);
        };
        Ok(Some([options.section(first)?, options.section(second)?]))
    }

    pub fn panels(&self, e: &Execution) -> EResult<Vec<Panel>> {
        let all = crate::shells::axes(e)?;
        let direction = |v: [f64; 3], name: &str| match unit(v) {
            (_, 0.0) => Err(invalid(format!("`{name}` needs a direction."))),
            (v, _) => Ok(v),
        };
        let along = direction(self.along, "along")?;
        let across = self.across.map(|v| direction(v, "across")).transpose()?;
        let up = direction(self.up, "up")?;
        let places: BTreeMap<_, _> = (0..e.shells.len()).map(|i| (e.shells[i].id, i)).collect();
        let mut panels = Vec::with_capacity(self.shells.len());
        for &id in &self.shells {
            let &index = places
                .get(&id)
                .ok_or_else(|| EngineError::new("ENG-E-0003", format!("shell {id} is missing.")))?;
            let [x, y, z] = all[index];
            let flat = |v: [f64; 3], name: &str| {
                let v = [dot(v, x), dot(v, y)];
                let size = math::hypot(v[0], v[1]);
                if size < ON_SHELL {
                    return Err(invalid(format!("`{name}` is normal to shell {id}.")));
                }
                Ok(v.map(|c| c / size))
            };
            let side = dot(up, z);
            if side.abs() < ON_SHELL {
                return Err(invalid(format!(
                    "`up` lies on shell {id}: it needs the direction that its top face looks at."
                )));
            }
            let first = flat(along, "along")?;
            let turn = side.signum();
            let normal = [-turn * first[1], turn * first[0]];
            let second = across.map_or(Ok(normal), |v| flat(v, "across"))?;
            let angle = |v: [f64; 2]| math::atan2(v[1], v[0]);
            panels.push(Panel {
                index,
                mesh: if across.is_none() && first == [1.0, 0.0] {
                    Mesh::ORTHOGONAL
                } else {
                    Mesh::new([angle(first), angle(second)])?
                },
                axes: [first, normal],
                sign: -turn,
            });
        }
        Ok(panels)
    }

    fn check(&self, e: &Execution, options: &Options, known: Option<&[&str]>) -> EResult<()> {
        if self.shells.is_empty() || self.strength.is_empty() {
            return Err(invalid("it needs `shells` and `strength`."));
        }
        let mut seen = BTreeSet::new();
        if let Some(id) = self.shells.iter().find(|id| !seen.insert(**id)) {
            let text = format!("shell {id} appears twice.");
            return Err(EngineError::new("ENG-E-0002", text));
        }
        named(known, &self.strength).map_err(|text| EngineError::new("ENG-E-0003", text))?;
        let panels = self.panels(e)?;
        for section in self.sections(options)?.into_iter().flatten() {
            let choice = Choice {
                bars: vec![0; section.bar_options().len()],
                stirrups: 0,
            };
            let Some(strength) = options.build(section, &choice)?.strength else {
                let text = format!("section {} has nothing for `strength`.", section.id);
                return Err(invalid(text));
            };
            // The width of the section goes along its y, and the thickness of the slab along z.
            let [width, depth] = [0.0, FRAC_PI_2].map(|angle| strength.height(angle));
            for panel in &panels {
                let shell = &e.shells[panel.index];
                let like = |size: f64| (size - shell.thickness).abs() <= 0.1 * shell.thickness;
                if like(width) && !like(depth) {
                    return Err(invalid(format!(
                        "section {} is turned: shell {} is {} m thick, and the thickness goes along \
                         local z of the section, which is the `width` of a rectangle.",
                        section.id, shell.id, shell.thickness
                    )));
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution, options: &Options, known: Option<&[&str]>) -> EResult<()> {
    unique("slab", options.slabs.iter().map(|s| &s.0.id))?;
    for (i, Object(slab)) in options.slabs.iter().enumerate() {
        let place = within(format!("concrete_design.slabs[{i}]"));
        slab.check(e, options, known).map_err(place)?;
    }
    Ok(())
}
