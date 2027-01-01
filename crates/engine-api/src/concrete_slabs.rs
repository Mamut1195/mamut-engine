//! Slabs of `concrete_design`: shells with bars in two directions.
//!
//! Every shell has its own local axes, so here the bars and the moments go from one to the
//! other. See [`crate::run`] for the comparison and [`engine_design::slab`] for the mechanics.
use crate::concrete_line::{cross, dot, unit};
use crate::concrete_members::named;
use crate::concrete_punching::Punching;
use crate::concrete_sections::{unique, within, Choice, Input, Options, ShearParts};
use crate::concrete_slab_deflections::Deflections;
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use crate::shell_sections::{self, Body, Ready};
use engine_core::math;
use engine_core::{EResult, EngineError};
use engine_design::section::SectionStrength;
use engine_design::slab::{Mesh, Moments};
use engine_elements_shell::section::{FreeStrain, RibbedSlab, Softening};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::FRAC_PI_2;

/// Least part of a direction that has to lie on a shell to project it.
const ON_SHELL: f64 = 0.1;
/// Largest sine between the bars and the ribs that hold them, about one degree.
const OFF_RIBS: f64 = 0.02;
/// Relative difference between a rib and the section with its bars.
const LIKE: f64 = 0.01;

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
    /// Those of service, for stresses and cracks.
    #[serde(default)]
    pub service: Vec<String>,
    /// Sections with the bars of each direction, whose local z goes to the top face. They can
    /// have any width.
    #[serde(default, deserialize_with = "optional")]
    sections: Option<[String; 2]>,
    /// Adds to the bars the tension that the struts of shear give them, in `strength`.
    #[serde(default)]
    pub shear_tension: bool,
    /// Takes only the center of each shell, not its corners.
    #[serde(default)]
    pub centers: bool,
    #[serde(default)]
    pub columns: Vec<Object<Column>>,
    #[serde(default, deserialize_with = "optional")]
    pub deflections: Option<Object<Deflections>>,
}

/// Column under or over a slab.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Column {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub node: u32,
    /// Sides along the first bars and normal to them, or `diameter`.
    #[serde(default, deserialize_with = "optional")]
    pub size: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    pub diameter: Option<f64>,
    /// Width that shares the moment of the bars of each direction, across them. A finer mesh
    /// makes the moments over the column grow without limit, but not their mean over a width.
    #[serde(default, deserialize_with = "optional")]
    bands: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    pub punching: Option<Object<Punching>>,
}

impl Column {
    /// Sides of the column where it bends the slab: for a round one, those of the square
    /// inside it.
    fn faces(&self) -> EResult<[f64; 2]> {
        match (self.size, self.diameter) {
            (Some(size), None) => Ok(size),
            (None, Some(diameter)) => Ok([diameter * std::f64::consts::FRAC_1_SQRT_2; 2]),
            _ => Err(invalid("it needs one of `size` and `diameter`.")),
        }
    }

    fn check(&self) -> EResult<()> {
        let faces = self.faces()?;
        for size in faces.iter().chain(self.bands.iter().flatten()) {
            if !size.is_finite() || *size <= 0.0 {
                return Err(invalid(
                    "`size`, `diameter`, and `bands` must be strictly positive.",
                ));
            }
        }
        if self.bands.is_none() && self.punching.is_none() {
            return Err(invalid("it needs `bands`, `punching`, or both."));
        }
        Ok(())
    }
}

fn upward() -> [f64; 3] {
    [0.0, 0.0, 1.0]
}

/// Bars of a slab in the local axes of a shell.
#[derive(Clone)]
pub(crate) struct Panel {
    /// Place of the shell in the model.
    pub index: usize,
    pub mesh: Mesh,
    /// Between its faces, with the deepest ribs.
    pub thickness: f64,
    /// Height over the nodes, along local z, where the bars take `[Mx, My, Mxy]`: the middle
    /// of the depth of each direction, and that of the solid slab for the torsion.
    pub middle: [f64; 3],
    /// What holds the bars of each direction, with ribs.
    ribs: Option<[Held; 2]>,
    /// Along the first bars, and normal to them.
    axes: [[f64; 2]; 2],
    /// Turns the moments that stretch the local +z face into those that stretch the bottom.
    sign: f64,
}

/// Ribs, or the slab between them, that hold the bars of one direction.
#[derive(Clone, Copy)]
struct Held {
    /// Distance between ribs; `None` for the solid slab, which has any width.
    spacing: Option<f64>,
    /// With the solid slab.
    depth: f64,
    /// Whether the solid slab is at the top face.
    slab_on_top: bool,
}

/// What a slab of the design takes from the section of a shell.
struct Depths {
    thickness: f64,
    middle: [f64; 3],
    /// Along local x and local y.
    ribs: Option<[Held; 2]>,
}

impl Depths {
    /// `side` is positive when the top face is the +z one.
    fn new(body: &Body<'_>, side: f64) -> Option<Self> {
        let slab = match body {
            Body::Plain(thickness) => {
                return Some(Self {
                    thickness: *thickness,
                    middle: [0.0; 3],
                    ribs: None,
                })
            }
            Body::Section(Ready {
                ribbed: Some(slab), ..
            }) => slab,
            Body::Section(_) => return None,
        };
        let RibbedSlab {
            ribs, ribs_above, ..
        } = slab;
        let away = if *ribs_above { 0.5 } else { -0.5 };
        let depths = ribs.map(|rib| rib.map_or(0.0, |rib| rib.depth));
        let held = |i: usize| Held {
            spacing: ribs[i].map(|rib| rib.spacing),
            depth: slab.slab.thickness + depths[i],
            slab_on_top: (side > 0.0) != *ribs_above,
        };
        Some(Self {
            thickness: body.thickness(),
            middle: [
                slab.middle + away * depths[0],
                slab.middle + away * depths[1],
                slab.middle,
            ],
            ribs: Some([held(0), held(1)]),
        })
    }
}

impl Held {
    /// Whether a section is that of one rib, or of the slab between them.
    fn check(&self, section: &Input, strength: &SectionStrength) -> EResult<()> {
        let like = |size: f64, asked: f64| (size - asked).abs() <= LIKE * asked;
        let [width, depth] = [0.0, FRAC_PI_2].map(|angle| strength.height(angle));
        if !like(depth, self.depth) || self.spacing.is_some_and(|s| !like(width, s)) {
            let id = &section.id;
            return Err(invalid(match self.spacing {
                Some(spacing) => format!(
                    "section {id} measures {width} m by {depth} m; that of a rib is as wide as \
                     their spacing, {spacing} m along y, and as deep as the rib with its slab, \
                     {} m along z.",
                    self.depth
                ),
                None => format!(
                    "section {id} has a depth of {depth} m; without ribs along its bars it is \
                     that of the solid slab, {} m along z.",
                    self.depth
                ),
            }));
        }
        let body = strength.section();
        let above = body.shape().properties().centroid[1] - body.middle();
        if above.abs() > LIKE * self.depth && (above > 0.0) != self.slab_on_top {
            return Err(invalid(format!(
                "section {} is upside down: +z is the top face of the slab.",
                section.id
            )));
        }
        Ok(())
    }
}

impl Panel {
    /// Whether each direction of its bars has its own ribs, which take their own shear.
    pub fn is_ribbed(&self) -> bool {
        self.ribs.is_some()
    }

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

    /// How its strips bend, along the first bars and normal to them, and
    /// how much without cracks. `torsion` is the twist that the cracks add.
    pub fn softening(&self, flexibility: [f64; 2], torsion: f64, whole: [f64; 2]) -> Softening {
        let [along, _] = self.axes;
        let [x, y, xy] = self.middle;
        // Only ribs, which follow an axis of the shell, have heights.
        let turned = along[0].abs() < along[1].abs();
        Softening {
            along,
            flexibility,
            torsion,
            whole,
            middle: if turned { [y, x, xy] } else { self.middle },
        }
    }

    /// Strains of the shell when its strips take two curvatures by themselves, positive when
    /// they stretch the bottom, around the middle of the depth of each one.
    pub fn free(&self, curvatures: [f64; 2]) -> FreeStrain {
        let mut free = FreeStrain::default();
        for (axis, curvature) in self.axes.iter().zip(curvatures) {
            let own = self.sign * curvature;
            let parts = [
                axis[0] * axis[0],
                axis[1] * axis[1],
                2.0 * axis[0] * axis[1],
            ];
            for (sum, part) in free.curvature.iter_mut().zip(parts) {
                *sum += own * part;
            }
        }
        for k in 0..3 {
            free.membrane[k] = -self.middle[k] * free.curvature[k];
        }
        free
    }

    /// `[along, across, torsion]` of the moments about the middle of the depth, positive when
    /// they stretch the bottom, and the tension that the bars of each direction take.
    pub fn strips(&self, resultants: &[f64; 8]) -> ([f64; 3], [f64; 2]) {
        let moments = [0, 1, 2].map(|k| resultants[3 + k] - self.middle[k] * resultants[k]);
        let [first, second] = self.axes;
        let [x, y, xy] = [0, 1, 2].map(|k| resultants[k]);
        let between = |p: [f64; 2], q: [f64; 2]| {
            p[0] * q[0] * x + p[1] * q[1] * y + (p[0] * q[1] + p[1] * q[0]) * xy
        };
        let shear = between(first, second).abs();
        let tension = [first, second].map(|a| (between(a, a) + shear).max(0.0));
        (self.along(self.moments(moments)), tension)
    }

    /// The same bars in their own axes, for forces that are already there.
    fn turned(&self) -> Self {
        Self {
            index: self.index,
            thickness: self.thickness,
            middle: self.middle,
            ribs: self.ribs,
            mesh: Mesh::ORTHOGONAL,
            axes: [[1.0, 0.0], [0.0, 1.0]],
            sign: 1.0,
        }
    }

    /// Shear `[Vx, Vy]` across the first bars and along them, in magnitude, for the largest
    /// value of each component.
    pub fn shear(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        self.axes
            .map(|a| a[0].abs() * x.abs() + a[1].abs() * y.abs())
    }

    /// Factors that take `[xx, yy, xy]` of the shell to the axes of the bars.
    fn factors(&self) -> [[f64; 3]; 3] {
        let [a, b] = self.axes;
        [(a, a), (b, b), (a, b)].map(|(p, q)| [p[0] * q[0], p[1] * q[1], p[0] * q[1] + p[1] * q[0]])
    }
}

/// Where a slab is compared.
pub(crate) enum Spot<'a> {
    /// At the center and the corners of a shell.
    Shell(Panel),
    /// Bars of one direction over a column, with the mean over its band at the center of a
    /// shell.
    Band {
        panel: Panel,
        direction: usize,
        column: &'a str,
        parts: Vec<Part>,
    },
}

impl Spot<'_> {
    pub fn panel(&self) -> &Panel {
        match self {
            Self::Shell(panel) | Self::Band { panel, .. } => panel,
        }
    }
}

/// What one shell adds to the mean over a band.
pub(crate) struct Part {
    /// Place of the shell in the model.
    pub index: usize,
    /// See [`Panel::middle`].
    pub middle: [f64; 3],
    /// Share of the band that it covers.
    pub share: f64,
    /// Take its forces in the plane, and its moments, to the axes of the bars.
    pub factors: [[[f64; 3]; 3]; 2],
}

/// Nodes of a model seen from one of them, in the axes of a slab.
pub(crate) struct View<'e> {
    nodes: BTreeMap<u32, &'e [f64; 3]>,
    pub origin: [f64; 3],
    pub axes: [[f64; 3]; 3],
}

impl View<'_> {
    pub fn point(&self, id: u32) -> EResult<[f64; 3]> {
        let node = self.nodes.get(&id).map(|p| **p);
        node.ok_or_else(|| EngineError::new("ENG-E-0003", format!("node {id} is missing.")))
    }

    pub fn at(&self, id: u32) -> EResult<[f64; 3]> {
        let p = self.point(id)?;
        let arm = [0, 1, 2].map(|k| p[k] - self.origin[k]);
        Ok(self.axes.map(|axis| dot(axis, arm)))
    }
}

/// Corners and center of a shell in the plane of a slab, from a column, and its height.
struct Flat {
    corners: Vec<[f64; 2]>,
    center: [f64; 2],
    height: f64,
}

impl Flat {
    /// Length that a line at `at` along one axis has inside, between `-half` and `half`.
    fn inside(&self, axis: usize, at: f64, half: f64) -> f64 {
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        let next = self.corners.iter().cycle().skip(1);
        for (a, b) in self.corners.iter().zip(next) {
            if (a[axis] <= at) != (b[axis] <= at) {
                let share = (at - a[axis]) / (b[axis] - a[axis]);
                let across = a[1 - axis] + share * (b[1 - axis] - a[1 - axis]);
                (low, high) = (low.min(across), high.max(across));
            }
        }
        (high.min(half) - low.max(-half)).max(0.0)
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
        let sections = shell_sections::build(e)?;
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
            let body = Body::of(&e.shells[index], &sections)?;
            let depths = Depths::new(&body, side).ok_or_else(|| {
                let section = e.shells[index].section.as_deref().unwrap_or_default();
                invalid(format!(
                    "shell {id} has the section {section}; design needs `thickness` and `law`, or a \
                     `ribbed` section."
                ))
            })?;
            let first = flat(along, "along")?;
            let turn = side.signum();
            let normal = [-turn * first[1], turn * first[0]];
            let second = across.map_or(Ok(normal), |v| flat(v, "across"))?;
            let ribs = match depths.ribs {
                Some(_) if across.is_some() => {
                    return Err(invalid(format!(
                        "shell {id} has ribs, which are normal to each other: leave out `across`."
                    )))
                }
                Some([x, y]) if first[1].abs() <= OFF_RIBS => Some([x, y]),
                Some([x, y]) if first[0].abs() <= OFF_RIBS => Some([y, x]),
                Some(_) => {
                    return Err(invalid(format!(
                        "`along` is not the direction of the ribs of shell {id}, its local x or y."
                    )))
                }
                None => None,
            };
            let angle = |v: [f64; 2]| math::atan2(v[1], v[0]);
            panels.push(Panel {
                index,
                thickness: depths.thickness,
                middle: depths.middle,
                ribs,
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

    /// Its nodes, once each.
    pub fn nodes(&self, e: &Execution) -> EResult<BTreeSet<u32>> {
        let mut nodes = BTreeSet::new();
        for id in &self.shells {
            let shell = e.shells.iter().find(|s| s.id == *id);
            let shell = shell
                .ok_or_else(|| EngineError::new("ENG-E-0003", format!("shell {id} is missing.")))?;
            nodes.extend(&shell.nodes);
        }
        Ok(nodes)
    }

    /// Whether its bars are not normal to each other.
    pub fn is_skew(&self) -> bool {
        self.across.is_some()
    }

    /// Every place to compare: those over a column take the mean of its bands instead of the
    /// forces of their shell, and none between its faces.
    pub fn spots(&self, e: &Execution) -> EResult<Vec<Spot<'_>>> {
        let panels = self.panels(e)?;
        let mut taken = vec![false; panels.len()];
        let mut spots = Vec::with_capacity(panels.len());
        for Object(column) in &self.columns {
            let Some(bands) = column.bands else { continue };
            let place = within(format!("column {}", column.id));
            let found = self.bands(e, column, bands, &panels, &mut taken);
            spots.extend(found.map_err(place)?);
        }
        let free = panels.into_iter().zip(taken).filter(|(_, taken)| !taken);
        spots.extend(free.map(|(panel, _)| Spot::Shell(panel)));
        Ok(spots)
    }

    /// Axes of the slab at a node: along the first bars, normal to them, and up.
    pub fn view<'e>(&self, e: &'e Execution, node: u32) -> EResult<View<'e>> {
        let nodes = e.model.nodes.iter().map(|n| (n.id.0, &n.coordinates));
        let (up, _) = unit(self.up);
        let lean = dot(self.along, up);
        let (first, size) = unit([0, 1, 2].map(|k| self.along[k] - lean * up[k]));
        if !(size > 0.0 && size.is_finite()) {
            return Err(invalid("`along` and `up` need two directions."));
        }
        let mut view = View {
            nodes: nodes.collect(),
            origin: [0.0; 3],
            axes: [first, cross(up, first), up],
        };
        view.origin = view.point(node)?;
        Ok(view)
    }

    fn bands<'a>(
        &self,
        e: &Execution,
        column: &'a Column,
        bands: [f64; 2],
        panels: &[Panel],
        taken: &mut [bool],
    ) -> EResult<Vec<Spot<'a>>> {
        if self.across.is_some() {
            return Err(invalid(
                "it needs bars normal to each other, without `across`.",
            ));
        }
        let faces = column.faces()?;
        let view = self.view(e, column.node)?;
        let mut flat = Vec::with_capacity(panels.len());
        for panel in panels {
            let corners = e.shells[panel.index].nodes.iter().map(|id| view.at(*id));
            let corners = corners.collect::<EResult<Vec<_>>>()?;
            let count = corners.len() as f64;
            let mean = |k: usize| corners.iter().map(|c| c[k]).sum::<f64>() / count;
            flat.push(Flat {
                corners: corners.iter().map(|c| [c[0], c[1]]).collect(),
                center: [mean(0), mean(1)],
                height: mean(2),
            });
        }
        let level = |i: usize| flat[i].height.abs() <= panels[i].thickness;
        let half = bands.map(|w| w / 2.0);
        // The band of the bars along an axis is as wide as the zone is across it.
        let over = |i: usize| {
            let [u, v] = flat[i].center;
            level(i) && u.abs() <= half[1] && v.abs() <= half[0]
        };
        let mut spots = Vec::new();
        let mut any = false;
        for i in (0..panels.len()).filter(|i| over(*i)) {
            any = true;
            // The first of two columns that are too close takes it.
            if std::mem::replace(&mut taken[i], true) {
                continue;
            }
            for direction in 0..2 {
                let at = flat[i].center[direction];
                if at.abs() < faces[direction] / 2.0 {
                    continue;
                }
                let mut parts = Vec::new();
                for (j, shell) in flat.iter().enumerate().filter(|(j, _)| level(*j)) {
                    let length = shell.inside(direction, at, half[direction]);
                    if length > 0.0 {
                        let plane = panels[j].factors();
                        let moments = plane.map(|row| row.map(|c| panels[j].sign * c));
                        parts.push(Part {
                            index: panels[j].index,
                            middle: panels[j].middle,
                            share: length,
                            factors: [plane, moments],
                        });
                    }
                }
                let whole: f64 = parts.iter().map(|p| p.share).sum();
                for part in &mut parts {
                    part.share /= whole;
                }
                spots.push(Spot::Band {
                    panel: panels[i].turned(),
                    direction,
                    column: &column.id,
                    parts,
                });
            }
        }
        if !any {
            return Err(invalid(
                "no shell of the slab has its center in the `bands`: use a finer mesh or wider bands.",
            ));
        }
        Ok(spots)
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
        for names in [&self.strength, &self.service] {
            named(known, names).map_err(|text| EngineError::new("ENG-E-0003", text))?;
        }
        if !self.service.is_empty() && self.sections.is_none() {
            return Err(invalid("`service` needs `sections`."));
        }
        unique("column", self.columns.iter().map(|c| &c.0.id))?;
        for Object(column) in &self.columns {
            let place = within(format!("column {}", column.id));
            column.check().map_err(&place)?;
            if let Some(Object(punching)) = &column.punching {
                punching.perimeters(e, self, column).map_err(place)?;
            }
        }
        let sections = self.sections(options)?;
        let sheared = |sections: &[&Input; 2]| sections.iter().all(|s| s.shear.is_some());
        if self.shear_tension && !sections.as_ref().is_some_and(sheared) {
            return Err(invalid("`shear_tension` needs `sections` with `shear`."));
        }
        self.spots(e)?;
        if let Some(Object(deflections)) = &self.deflections {
            deflections
                .check(e, self, options)
                .map_err(within("`deflections`".into()))?;
        }
        let panels = self.panels(e)?;
        let mixed = panels.iter().any(Panel::is_ribbed) && !panels.iter().all(Panel::is_ribbed);
        if mixed && sections.is_some() {
            return Err(invalid(
                "its shells with ribs and its solid ones need other `sections`: put them in two slabs.",
            ));
        }
        for (i, section) in sections.into_iter().flatten().enumerate() {
            let strength = strip_section(
                options,
                section,
                !self.service.is_empty() || self.deflections.is_some(),
            )?;
            for panel in &panels {
                match &panel.ribs {
                    Some(ribs) => ribs[i].check(section, &strength),
                    None => not_turned(section, &strength, panel.thickness),
                }
                .map_err(within(format!("shell {}", e.shells[panel.index].id)))?;
            }
        }
        Ok(())
    }
}

/// Strength of a section of a slab or footing: its width goes along its y, and the thickness
/// along z.
pub(crate) fn strip_section(
    options: &Options,
    section: &Input,
    service: bool,
) -> EResult<SectionStrength> {
    if service && section.service.is_none() {
        let text = format!("section {} has nothing for `service`.", section.id);
        return Err(invalid(text));
    }
    Ok(fixed_section(options, section)?.0)
}

/// The strength of a section without options, and what resists its shear if it says it.
pub(crate) fn fixed_section(
    options: &Options,
    section: &Input,
) -> EResult<(SectionStrength, Option<ShearParts>)> {
    let choice = Choice {
        bars: vec![0; section.bar_options().len()],
        stirrups: 0,
        ..Choice::default()
    };
    let built = options.build(section, &choice)?;
    let strength = built.strength.ok_or_else(|| {
        invalid(format!(
            "section {} has nothing for `strength`.",
            section.id
        ))
    })?;
    Ok((strength, built.shear))
}

pub(crate) fn not_turned(
    section: &Input,
    strength: &SectionStrength,
    thickness: f64,
) -> EResult<()> {
    let like = |size: f64| (size - thickness).abs() <= 0.1 * thickness;
    let [width, depth] = [0.0, FRAC_PI_2].map(|angle| strength.height(angle));
    if like(width) && !like(depth) {
        return Err(invalid(format!(
            "section {} is turned: the thickness, {thickness} m, goes along local z of the \
             section, which is the `width` of a rectangle.",
            section.id
        )));
    }
    Ok(())
}

pub(crate) fn validate(e: &Execution, options: &Options, known: Option<&[&str]>) -> EResult<()> {
    unique("slab", options.slabs.iter().map(|s| &s.0.id))?;
    for (i, Object(slab)) in options.slabs.iter().enumerate() {
        let place = within(format!("concrete_design.slabs[{i}]"));
        slab.check(e, options, known)
            .map_err(|e| place(e.with("slab_id", slab.id.as_str())))?;
    }
    Ok(())
}
