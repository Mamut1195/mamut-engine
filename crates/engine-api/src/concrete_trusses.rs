//! Trusses of `concrete_design`: struts and ties that carry the forces of a strip, or given
//! forces in `concreteSections`.
//!
//! The truss lies on the axis of the strip and on one of its local axes, so one truss serves
//! every strip with the same shape. Here are the input, how it becomes a [`Shape`], and how a
//! force enters its nodes; see [`crate::run`] for the comparison and the choice of ties, and
//! [`engine_design::struts`] for the strength.
use crate::concrete_members::{bends_once, named, Asked, Slenderness, BENDS_TWICE};
use crate::concrete_sections::{unique, within, Options};
use crate::extensions::optional;
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use engine_design::struts::{Concrete, Grid, Layout, NodeForce, Part, Truss, TrussBar, Zone};
use serde::Deserialize;

/// Most ways of taking one area for each tie.
const MAX_CHOICES: usize = 1000;

/// Sides that a node can take when the engine chooses them: this many per meter, and how many.
const SIZES_PER_METER: usize = 20;
const MAX_SIZES: usize = 40;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TrussInput {
    pub id: String,
    /// Strips of the model that have this truss. Its supports are at their start.
    #[serde(default)]
    pub strips: Vec<String>,
    /// Local axis of the strip along which the second coordinate goes.
    #[serde(default, deserialize_with = "optional")]
    across: Option<Across>,
    #[serde(default)]
    nodes: Vec<Object<NodeInput>>,
    #[serde(default)]
    bars: Vec<Object<BarInput>>,
    #[serde(default)]
    supports: Vec<String>,
    #[serde(default)]
    loads: Vec<Object<Entry>>,
    /// Draws the truss instead of the four lists above.
    #[serde(default, deserialize_with = "optional")]
    grid: Option<Object<GridInput>>,
    /// Gives the strength of the struts and nodes from their size.
    #[serde(default, deserialize_with = "optional")]
    concrete: Option<Object<ConcreteInput>>,
    #[serde(default)]
    ties: Vec<Object<TieInput>>,
    /// The whole section, which resists what the truss does not: forces out of its plane and
    /// torsion. The shares of both add up, so they can have the same bars.
    #[serde(default, deserialize_with = "optional")]
    pub section: Option<String>,
    /// Moments out of its plane that compression adds for the section to resist.
    #[serde(default, deserialize_with = "optional")]
    slenderness: Option<Object<SideBending>>,
    /// Cases and combinations that load it.
    #[serde(default)]
    pub strength: Vec<String>,
    /// Only without a structure.
    #[serde(default)]
    pub demands: Vec<Object<DemandInput>>,
}

/// [`Slenderness`] out of the plane of a truss.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SideBending {
    stiffness: f64,
    #[serde(default, deserialize_with = "optional")]
    length_factor: Option<f64>,
    #[serde(default)]
    bow: f64,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Across {
    Y,
    Z,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeInput {
    id: String,
    /// Distances from the start of the strip along its axis, and from its axis, m.
    at: [f64; 2],
    /// Sides along and across the strip, m; with `concrete`.
    #[serde(default, deserialize_with = "optional")]
    size: Option<[f64; 2]>,
    /// Stress of its faces, Pa; that of `concrete` without this.
    #[serde(default, deserialize_with = "optional")]
    stress: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BarInput {
    id: String,
    nodes: [String; 2],
    #[serde(default)]
    compression: f64,
    #[serde(default)]
    tension: f64,
    /// Whether `concrete` gives its compression.
    #[serde(default)]
    strut: bool,
    /// Entry of `ties` that gives its tension.
    #[serde(default, deserialize_with = "optional")]
    tie: Option<String>,
}

/// Nodes in one plane normal to the axis, where the loads near it enter.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    /// Those that take the axial force and the moment, as a rigid plate would share them.
    nodes: Vec<String>,
    /// Those that take the shear in equal parts; `nodes` without this.
    #[serde(default)]
    shear: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GridInput {
    /// Distances of the loaded planes from the start; the end of the strips without this.
    #[serde(default)]
    planes: Vec<f64>,
    #[serde(default, deserialize_with = "optional")]
    columns: Option<usize>,
    /// Sides of every node along and across the strip, m. Without it the engine chooses them.
    #[serde(default, deserialize_with = "optional")]
    size: Option<[f64; 2]>,
    /// Largest area of a tie over that of the concrete that it grips; instead of `size`.
    #[serde(default, deserialize_with = "optional")]
    steel_ratio: Option<f64>,
    /// Entries of `ties` of the bars at the faces, at each plane, and between the faces.
    edge: String,
    floor: String,
    #[serde(default, deserialize_with = "optional")]
    web: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConcreteInput {
    thickness: f64,
    /// Lower and upper coordinate of the part across the strip, m.
    faces: [f64; 2],
    strut_stress: f64,
    node_stress: f64,
}

/// Steel of one or several bars: `areas` has one, or those to choose from.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TieInput {
    id: String,
    stress: f64,
    areas: Vec<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DemandInput {
    pub id: String,
    forces: Vec<Object<ForceInput>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ForceInput {
    node: String,
    force: [f64; 2],
}

/// Axial force, shear, and couple `Σ N·c` at a plane of the strip, with `c` the distance from
/// the axis. The couple has the same sign in both local axes, unlike `My` and `Mz`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PlaneForce {
    pub axial: f64,
    pub shear: f64,
    pub couple: f64,
}

impl PlaneForce {
    /// From the forces `[N, Vy, Vz, T, My, Mz]` of a station.
    pub fn read(f: [f64; 6], across: Across) -> Self {
        let [shear, couple] = match across {
            Across::Y => [f[1], -f[5]],
            Across::Z => [f[2], f[4]],
        };
        Self {
            axial: f[0],
            shear,
            couple,
        }
    }

    /// The same force about a plane `distance` farther from the start.
    pub fn moved(self, distance: f64) -> Self {
        Self {
            couple: self.couple + distance * self.shear,
            ..self
        }
    }

    pub fn less(self, other: Self) -> Self {
        Self {
            axial: self.axial - other.axial,
            shear: self.shear - other.shear,
            couple: self.couple - other.couple,
        }
    }

    /// `[N, V, M]` with the signs of the results.
    pub fn local(self, across: Across) -> [f64; 3] {
        let sign = if across == Across::Y { -1.0 } else { 1.0 };
        // Adding zero turns −0 into 0.
        [self.axial, self.shear, sign * self.couple + 0.0]
    }
}

/// Nodes where loads enter, ready to share a force.
#[derive(Clone)]
pub(crate) struct Gate {
    /// Distance of its plane from the start of the strip.
    pub at: f64,
    nodes: Vec<(usize, f64)>,
    shear: Vec<usize>,
}

impl Gate {
    /// Forces on the nodes that equal one at the plane of the gate.
    pub fn share(&self, force: PlaneForce) -> EResult<Vec<NodeForce>> {
        let count = self.nodes.len() as f64;
        let center = self.nodes.iter().map(|(_, c)| c).sum::<f64>() / count;
        let spread: f64 = self
            .nodes
            .iter()
            .map(|(_, c)| (c - center) * (c - center))
            .sum();
        let couple = force.couple - force.axial * center;
        let mut shared: Vec<NodeForce> = Vec::new();
        for (node, c) in &self.nodes {
            let bent = if spread > 0.0 {
                couple * (c - center) / spread
            } else {
                0.0
            };
            shared.push((*node, [force.axial / count + bent, 0.0]));
        }
        if spread == 0.0 {
            // What rounding leaves of a moment about the plane.
            let size = force.shear.abs() * self.at + force.axial.abs() * (self.at + center.abs());
            if couple.abs() > 1e-6 * size {
                return Err(invalid(format!(
                    "a moment of {couple:.4e} N·m enters at {} m, and its entry in `loads` needs two nodes apart to take it.",
                    self.at
                )));
            }
        }
        let each = force.shear / self.shear.len() as f64;
        shared.extend(self.shear.iter().map(|node| (*node, [0.0, each])));
        Ok(shared)
    }
}

/// Bar of a [`Shape`].
#[derive(Clone)]
pub(crate) struct ShapeBar {
    pub id: String,
    pub nodes: [usize; 2],
    pub compression: f64,
    tension: f64,
    tie: Option<usize>,
}

/// Areas of a tie, from the least one, with their places in the input.
#[derive(Clone)]
pub(crate) struct Tie {
    pub id: String,
    pub areas: Vec<(usize, f64)>,
    stress: f64,
    /// Length of all its bars, m; zero for the `web` of a grid with two columns.
    pub length: f64,
    /// Largest area that fits in the nodes of all its bars.
    largest: f64,
}

/// Sides of the nodes of a grid that the engine chooses, m. Each column has the same side across
/// the strip and each row the same one along it, so the bars of a tie keep their spread.
#[derive(Clone)]
pub(crate) struct Sides {
    /// Along the strip: at its start and at each plane.
    along: Vec<f64>,
    /// Across it: at both faces, and between them.
    outer: f64,
    inner: f64,
    columns: usize,
}

/// A truss ready to take one area for each tie.
#[derive(Clone)]
pub(crate) struct Shape {
    pub names: Vec<String>,
    pub points: Vec<[f64; 2]>,
    pub bars: Vec<ShapeBar>,
    pub ties: Vec<Tie>,
    supports: Vec<usize>,
    concrete: Option<Concrete>,
    /// From the start of the strip on.
    pub gates: Vec<Gate>,
    /// Whether a grid drew it, so the results tell where everything is.
    pub drawn: bool,
    /// Sides of its nodes, if the engine chooses them.
    pub sides: Option<Sides>,
}

/// What a grid needs besides its input.
struct Drawing<'a> {
    grid: &'a GridInput,
    concrete: &'a ConcreteInput,
    planes: &'a [f64],
    sides: Sides,
    /// Largest area of a tie over that of the concrete that it grips.
    steel_ratio: f64,
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: String) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

fn find<'a>(what: &str, id: &str, mut ids: impl Iterator<Item = &'a String>) -> EResult<usize> {
    ids.position(|other| other == id)
        .ok_or_else(|| missing(format!("{what} {id} is missing.")))
}

impl Shape {
    /// The truss with one area of each tie, by its place in [`Tie::areas`].
    pub fn truss(&self, choice: &[usize]) -> EResult<Truss> {
        let bar = |bar: &ShapeBar| TrussBar {
            nodes: bar.nodes,
            compression: bar.compression,
            tension: self.tension(bar, choice),
        };
        let bars = self.bars.iter().map(bar).collect();
        let supports = self.supports.iter().map(|n| (*n, [true, true])).collect();
        let truss = Truss::new(self.points.clone(), bars, supports)?;
        match &self.concrete {
            Some(concrete) => truss.within(concrete),
            None => Ok(truss),
        }
    }

    /// Strength in tension of a bar.
    pub fn tension(&self, bar: &ShapeBar, choice: &[usize]) -> f64 {
        bar.tie.map_or(bar.tension, |tie| {
            self.ties[tie].stress * self.ties[tie].areas[choice[tie]].1
        })
    }

    /// Whether the nodes hold the area of every tie.
    pub fn fits(&self, choice: &[usize]) -> bool {
        let mut ties = self.ties.iter().zip(choice);
        ties.all(|(tie, taken)| tie.areas[*taken].1 <= tie.largest)
    }

    /// Largest area of each tie that fits in the nodes, or the least one if none does.
    pub fn largest(&self) -> Vec<usize> {
        let fits = |tie: &Tie| tie.areas.iter().rposition(|a| a.1 <= tie.largest);
        let ties = self.ties.iter().map(fits);
        ties.map(Option::unwrap_or_default).collect()
    }

    /// Whether the engine chooses its nodes or the area of some tie.
    pub fn chooses(&self) -> bool {
        self.sides.is_some() || self.ties.iter().any(|t| t.areas.len() > 1)
    }

    /// Volume of steel in the ties, m³.
    pub fn steel(&self, choice: &[usize]) -> f64 {
        let ties = self.ties.iter().zip(choice);
        ties.map(|(tie, taken)| tie.areas[*taken].1 * tie.length)
            .sum()
    }

    pub fn has_faces(&self) -> bool {
        self.concrete.is_some()
    }

    /// Sides of a node, m, if the truss has `concrete`.
    pub fn size(&self, node: usize) -> Option<[f64; 2]> {
        self.concrete.as_ref().map(|c| c.zones[node].size)
    }

    /// Places of a demand on the nodes.
    pub fn demand(&self, demand: &DemandInput) -> EResult<Vec<NodeForce>> {
        let force = |Object(f): &Object<ForceInput>| {
            Ok((find("node", &f.node, self.names.iter())?, f.force))
        };
        demand.forces.iter().map(force).collect()
    }
}

impl TrussInput {
    pub fn across(&self) -> Across {
        self.across.unwrap_or(Across::Y)
    }

    /// Rows that its demands give to the results: a grid has at most some 5 bars per node.
    pub fn rows(&self) -> usize {
        let bars = match &self.grid {
            Some(_) => 5 * engine_design::struts::MAX_GRID_NODES,
            None => self.bars.len(),
        };
        self.demands.len().saturating_mul(bars)
    }

    /// `section` as something to compare with the cases of the truss.
    pub fn asked<'a>(&'a self, options: &'a Options) -> EResult<Option<Asked<'a>>> {
        let Some(id) = &self.section else {
            return Ok(None);
        };
        let section = options.section(id)?;
        Ok(Some(Asked {
            section,
            strength: &self.strength,
            service: &[],
            shear_tension: section.strength.is_some() && section.shear.is_some(),
            slenderness: None,
        }))
    }

    /// `slenderness` with the same values about both axes: only the moment out of the plane
    /// goes to the section.
    pub fn slenderness(&self) -> Option<Slenderness> {
        let Object(input) = self.slenderness.as_ref()?;
        Some(Slenderness {
            stiffness: [input.stiffness; 2],
            length_factors: input.length_factor.map(|f| [f; 2]),
            bow: match self.across() {
                Across::Y => [input.bow, 0.0],
                Across::Z => [0.0, input.bow],
            },
        })
    }

    /// The truss, or those with the sides that the nodes of a grid can take when the engine
    /// chooses them, from the least ones at the faces. `e` gives the length of the strips.
    ///
    /// For each side at the faces there are two: with square nodes, and with other sides of half
    /// the way to the next node, which leaves room for the struts and can then be less.
    pub fn shapes(&self, e: &Execution) -> EResult<Vec<Shape>> {
        let Some(Object(grid)) = &self.grid else {
            return Ok(vec![self.shape(None)?]);
        };
        let Some(Object(concrete)) = &self.concrete else {
            return Err(invalid("`grid` needs `concrete`."));
        };
        let planes = self.planes(grid, e)?;
        let columns = |node: [f64; 2]| -> EResult<usize> {
            let layout = Grid {
                planes: planes.clone(),
                faces: concrete.faces,
                node,
                columns: grid.columns,
            };
            Ok(layout.layout()?.columns)
        };
        match (grid.size, grid.steel_ratio) {
            (Some(size), None) => {
                let drawing = Drawing {
                    grid,
                    concrete,
                    planes: &planes,
                    sides: Sides::equal(size, planes.len(), columns(size)?),
                    steel_ratio: f64::INFINITY,
                };
                return Ok(vec![self.shape(Some(&drawing))?]);
            }
            (None, Some(ratio)) if ratio > 0.0 => {}
            _ => {
                return Err(invalid(
                    "`grid` needs `size`, or a positive `steel_ratio` to choose it.",
                ))
            }
        }
        // The columns of the least nodes serve all, so the names do not depend on the size.
        let least = 1.0 / SIZES_PER_METER as f64;
        let columns = columns([least; 2])?;
        let starts = [0.0].iter().chain(&planes);
        let gap = starts.zip(&planes).map(|(from, to)| to - from);
        let along = sides(gap.fold(f64::INFINITY, f64::min)).last();
        let across = sides((concrete.faces[1] - concrete.faces[0]) / columns as f64).last();
        let (Some(along), Some(across)) = (along, across) else {
            return Err(invalid(format!(
                "nodes of {least} m do not fit in the part: give `size`."
            )));
        };
        let mut shapes = Vec::new();
        for outer in sides(across) {
            if outer <= along {
                let square = Sides::equal([outer; 2], planes.len(), columns);
                shapes.push(self.resized(e, square)?);
            }
            let half = |most: f64| sides(most / 2.0).last().unwrap_or(least);
            let mut wide = Sides::equal([half(along), half(across)], planes.len(), columns);
            wide.outer = outer;
            shapes.push(self.resized(e, wide)?);
        }
        Ok(shapes)
    }

    /// The truss of a grid with some sides of its nodes.
    pub fn resized(&self, e: &Execution, sides: Sides) -> EResult<Shape> {
        let (Some(Object(grid)), Some(Object(concrete))) = (&self.grid, &self.concrete) else {
            return self.shape(None);
        };
        let drawing = Drawing {
            grid,
            concrete,
            planes: &self.planes(grid, e)?,
            sides: sides.clone(),
            steel_ratio: grid.steel_ratio.unwrap_or(f64::INFINITY),
        };
        let mut shape = self.shape(Some(&drawing))?;
        shape.sides = Some(sides);
        Ok(shape)
    }

    /// Distances of the loaded planes of a grid.
    fn planes(&self, grid: &GridInput, e: &Execution) -> EResult<Vec<f64>> {
        if !grid.planes.is_empty() {
            return Ok(grid.planes.clone());
        }
        let own = e.strips.iter().filter(|s| self.strips.contains(&s.id));
        let lengths: Vec<_> = own.map(|s| s.axis().1).collect();
        let first = lengths.first().copied().unwrap_or(0.0);
        if lengths.is_empty() || lengths.iter().any(|l| (l - first).abs() > 1e-6 * first) {
            return Err(invalid(
                "`grid` needs `planes`, unless all its strips have the same length.",
            ));
        }
        Ok(vec![first])
    }

    /// Resolves names, draws the grid, and sizes the struts.
    fn shape(&self, drawing: Option<&Drawing<'_>>) -> EResult<Shape> {
        let tie = |Object(t): &Object<TieInput>| {
            if t.stress <= 0.0 || t.areas.is_empty() || t.areas.iter().any(|a| *a <= 0.0) {
                return Err(invalid(format!(
                    "tie {} needs a positive `stress` and at least one positive area.",
                    t.id
                )));
            }
            let mut areas: Vec<_> = t.areas.iter().copied().enumerate().collect();
            areas.sort_by(|a, b| a.1.total_cmp(&b.1));
            Ok(Tie {
                id: t.id.clone(),
                areas,
                stress: t.stress,
                length: 0.0,
                largest: f64::INFINITY,
            })
        };
        let ties = self.ties.iter().map(tie).collect::<EResult<Vec<_>>>()?;
        let choices = ties.iter().map(|t| t.areas.len());
        if choices.fold(1, usize::saturating_mul) > MAX_CHOICES {
            return Err(invalid(format!(
                "the areas of `ties` make more than {MAX_CHOICES} choices."
            )));
        }
        let mut shape = Shape {
            names: Vec::new(),
            points: Vec::new(),
            bars: Vec::new(),
            ties,
            supports: Vec::new(),
            concrete: None,
            gates: Vec::new(),
            drawn: drawing.is_some(),
            sides: None,
        };
        match drawing {
            Some(drawing) => self.draw(drawing, &mut shape)?,
            None => self.read(&mut shape)?,
        }
        for bar in &shape.bars {
            if let Some(tie) = bar.tie {
                let [a, b] = bar.nodes.map(|n| shape.points[n]);
                shape.ties[tie].length += engine_core::math::hypot(b[0] - a[0], b[1] - a[1]);
            }
        }
        Ok(shape)
    }

    fn tie(&self, id: &str) -> EResult<usize> {
        find("tie", id, self.ties.iter().map(|t| &t.0.id))
    }

    fn all_used(&self, used: impl Fn(usize) -> bool) -> EResult<()> {
        match (0..self.ties.len()).find(|tie| !used(*tie)) {
            Some(tie) => Err(invalid(format!("no bar has tie {}.", self.ties[tie].0.id))),
            None => Ok(()),
        }
    }

    fn draw(&self, drawing: &Drawing<'_>, shape: &mut Shape) -> EResult<()> {
        let apart = self.nodes.is_empty() && self.bars.is_empty();
        if !(apart && self.supports.is_empty() && self.loads.is_empty()) {
            return Err(invalid(
                "`grid` replaces `nodes`, `bars`, `supports`, and `loads`.",
            ));
        }
        let layout = drawing.layout()?;
        let Drawing {
            grid,
            concrete,
            sides,
            ..
        } = drawing;
        let count = layout.columns;
        let edge = self.tie(&grid.edge)?;
        let floor = self.tie(&grid.floor)?;
        let web = grid.web.as_ref().map(|id| self.tie(id)).transpose()?;
        shape.names = (0..layout.nodes.len())
            .map(|n| layout.node_name(n))
            .collect();
        shape.points = layout.nodes;
        shape.supports = (0..count).collect();
        shape.gates = (drawing.planes.iter().enumerate())
            .map(|(i, at)| {
                let nodes = (i + 1) * count..(i + 2) * count;
                Gate {
                    at: *at,
                    nodes: nodes.clone().map(|n| (n, shape.points[n][1])).collect(),
                    shear: nodes.collect(),
                }
            })
            .collect();
        let zone = |node: usize| Zone {
            size: [sides.along[node / count], sides.across(node % count)],
            stress: concrete.node_stress,
        };
        let thickness = concrete.thickness;
        let concrete = concrete.build((0..shape.points.len()).map(zone).collect());
        for bar in &layout.bars {
            let (tie, grip) = match bar.part {
                Part::Edge | Part::Web => {
                    let tie = if bar.part == Part::Edge {
                        Some(edge)
                    } else {
                        web
                    };
                    (tie, sides.across(bar.column))
                }
                Part::Floor => (Some(floor), sides.along[bar.panel]),
                Part::Rising | Part::Falling => (None, 0.0),
            };
            if let Some(tie) = tie {
                // The margin is for rounding.
                let most = drawing.steel_ratio * grip * thickness * (1.0 + 1e-9);
                shape.ties[tie].largest = shape.ties[tie].largest.min(most);
            }
            shape.bars.push(ShapeBar {
                id: bar.name(),
                nodes: bar.nodes,
                compression: concrete.strut(&shape.points, bar.nodes)?,
                tension: 0.0,
                tie,
            });
        }
        shape.concrete = Some(concrete);
        let given = [Some(edge), Some(floor), web];
        self.all_used(|tie| given.contains(&Some(tie)))
    }

    fn read(&self, shape: &mut Shape) -> EResult<()> {
        if self.nodes.is_empty() || self.bars.is_empty() || self.supports.is_empty() {
            return Err(invalid(
                "it needs `grid`, or `nodes`, `bars`, and `supports`.",
            ));
        }
        shape.names = self.nodes.iter().map(|n| n.0.id.clone()).collect();
        shape.points = self.nodes.iter().map(|n| n.0.at).collect();
        let node = |id: &String| find("node", id, self.nodes.iter().map(|n| &n.0.id));
        shape.supports = self.supports.iter().map(node).collect::<EResult<_>>()?;
        shape.concrete = match &self.concrete {
            Some(Object(c)) => {
                let zone = |Object(n): &Object<NodeInput>| {
                    let size = n.size.ok_or_else(|| {
                        let text = "needs `size`, because the truss has `concrete`.";
                        invalid(format!("node {} {text}", n.id))
                    })?;
                    let stress = n.stress.unwrap_or(c.node_stress);
                    Ok(Zone { size, stress })
                };
                Some(c.build(self.nodes.iter().map(zone).collect::<EResult<_>>()?))
            }
            None if self
                .nodes
                .iter()
                .any(|n| (n.0.size, n.0.stress) != (None, None)) =>
            {
                return Err(invalid("`size` and `stress` of a node need `concrete`."));
            }
            None => None,
        };
        for Object(b) in &self.bars {
            let wrong = |text: &str| Err(invalid(format!("bar {}: {text}", b.id)));
            let nodes = [node(&b.nodes[0])?, node(&b.nodes[1])?];
            let compression = match (&shape.concrete, b.strut) {
                (_, false) => b.compression,
                (Some(_), true) if b.compression != 0.0 => {
                    return wrong("it takes `strut` or `compression`, not both.");
                }
                (Some(concrete), true) => concrete.strut(&shape.points, nodes)?,
                (None, true) => return wrong("`strut` needs `concrete`."),
            };
            if b.tie.is_some() && b.tension != 0.0 {
                return wrong("it takes `tie` or `tension`, not both.");
            }
            shape.bars.push(ShapeBar {
                id: b.id.clone(),
                nodes,
                compression,
                tension: b.tension,
                tie: b.tie.as_ref().map(|id| self.tie(id)).transpose()?,
            });
        }
        self.all_used(|tie| shape.bars.iter().any(|b| b.tie == Some(tie)))?;
        for Object(entry) in &self.loads {
            shape.gates.push(self.gate(entry, &shape.points)?);
        }
        let gates = &mut shape.gates;
        gates.sort_by(|a, b| a.at.total_cmp(&b.at));
        if gates.windows(2).any(|pair| pair[0].at == pair[1].at) {
            return Err(invalid("two entries of `loads` are in the same plane."));
        }
        Ok(())
    }

    fn gate(&self, entry: &Entry, points: &[[f64; 2]]) -> EResult<Gate> {
        let shear = if entry.shear.is_empty() {
            &entry.nodes
        } else {
            &entry.shear
        };
        let node = |id: &String| find("node", id, self.nodes.iter().map(|n| &n.0.id));
        let mut at = None;
        for id in entry.nodes.iter().chain(shear) {
            let x = points[node(id)?][0];
            if self.supports.contains(id) {
                return Err(invalid(format!("node {id} has a support and a load.")));
            }
            if *at.get_or_insert(x) != x {
                return Err(invalid(
                    "the nodes of an entry of `loads` need the same distance along the strip.",
                ));
            }
        }
        if entry.nodes.is_empty() {
            return Err(invalid("an entry of `loads` needs `nodes`."));
        }
        let place = |id: &String| node(id).map(|i| (i, points[i][1]));
        Ok(Gate {
            at: at.unwrap_or(0.0),
            nodes: entry.nodes.iter().map(place).collect::<EResult<_>>()?,
            shear: shear.iter().map(node).collect::<EResult<_>>()?,
        })
    }

    /// What does not depend on where the loads come from.
    fn check(&self, e: &Execution) -> EResult<Vec<Shape>> {
        unique("node", self.nodes.iter().map(|n| &n.0.id))?;
        unique("bar", self.bars.iter().map(|b| &b.0.id))?;
        unique("tie", self.ties.iter().map(|t| &t.0.id))?;
        let shapes = self.shapes(e)?;
        for shape in &shapes {
            shape.truss(&vec![0; shape.ties.len()])?;
        }
        Ok(shapes)
    }

    fn check_strips(
        &self,
        e: &Execution,
        options: &Options,
        known: Option<&[&str]>,
        spectrum: bool,
    ) -> EResult<()> {
        if !self.demands.is_empty() {
            return Err(invalid(
                "`demands` are for `concreteSections`; with a structure, use `strips` and `strength`.",
            ));
        }
        if self.strips.is_empty() || self.strength.is_empty() || self.across.is_none() {
            return Err(invalid("it needs `strips`, `across`, and `strength`."));
        }
        unique("strip", self.strips.iter())?;
        for entry in &self.loads {
            unique("node in `loads`:", entry.0.nodes.iter())?;
            unique("node in `shear`:", entry.0.shear.iter())?;
        }
        for id in &self.strips {
            let strip = e.strips.iter().find(|s| s.id == *id);
            let strip = strip.ok_or_else(|| missing(format!("strip {id} is missing.")))?;
            if strip.positions.first().is_some_and(|p| *p != 0.0) {
                return Err(invalid(format!("strip {id} needs a cut at position 0.")));
            }
        }
        named(known, &self.strength).map_err(missing)?;
        let bent = self.slenderness();
        match self.asked(options)? {
            Some(mut asked) => {
                asked.slenderness = bent.as_ref();
                asked.validate(known)?;
            }
            None if bent.is_some() => return Err(invalid("`slenderness` needs `section`.")),
            None => {}
        }
        if bent.is_some() {
            if !bends_once(e, &self.strength) {
                return Err(invalid(BENDS_TWICE));
            }
            let mut own = e.strips.iter().filter(|s| self.strips.contains(&s.id));
            if own.any(|s| !s.whole()) {
                return Err(invalid(
                    "`slenderness` needs strips with positions 0 and 1.",
                ));
            }
        }
        let shape = &self.check(e)?[0];
        if shape.gates.is_empty() {
            return Err(invalid("it needs at least one entry in `loads`."));
        }
        if spectrum && shape.gates.len() > 1 {
            return Err(invalid(
                "with a spectrum it takes one entry in `loads`, or one plane in `grid`, because the loads of each one do not act together: use one strip and one truss per story.",
            ));
        }
        Ok(())
    }

    fn check_demands(&self, e: &Execution) -> EResult<()> {
        let apart = self.strips.is_empty() && self.strength.is_empty() && self.across.is_none();
        let alone = self.section.is_none() && self.slenderness.is_none() && self.loads.is_empty();
        if !(apart && alone) {
            return Err(invalid(
                "`strips`, `across`, `strength`, `section`, `slenderness`, and `loads` need a structure: use `concrete_design` with another analysis.",
            ));
        }
        if self.demands.is_empty() {
            return Err(invalid("it needs `demands`."));
        }
        unique("demand", self.demands.iter().map(|d| &d.0.id))?;
        let shape = &self.check(e)?[0];
        for Object(demand) in &self.demands {
            let forces = shape.demand(demand)?;
            let loaded = |(node, force): &NodeForce| {
                !shape.supports.contains(node) && force.iter().any(|v| *v != 0.0)
            };
            if !forces.iter().any(loaded) {
                return Err(invalid(format!(
                    "demand {} has no force outside the supports.",
                    demand.id
                )));
            }
        }
        Ok(())
    }
}

impl Drawing<'_> {
    fn layout(&self) -> EResult<Layout> {
        let grid = Grid {
            planes: self.planes.to_vec(),
            faces: self.concrete.faces,
            node: [self.sides.along[0], self.sides.outer],
            columns: Some(self.sides.columns),
        };
        grid.layout()
    }
}

impl Sides {
    fn equal(size: [f64; 2], planes: usize, columns: usize) -> Self {
        Self {
            along: vec![size[0]; planes + 1],
            outer: size[1],
            inner: size[1],
            columns,
        }
    }

    fn across(&self, column: usize) -> f64 {
        if column == 0 || column == self.columns - 1 {
            self.outer
        } else {
            self.inner
        }
    }

    /// How many sides can be less without moving any node: that of the inner columns, and that
    /// of each row.
    pub fn free(&self) -> usize {
        1 + self.along.len()
    }

    pub fn free_side(&mut self, place: usize) -> &mut f64 {
        match place.checked_sub(1) {
            None => &mut self.inner,
            Some(row) => &mut self.along[row],
        }
    }
}

/// Sides up to `most`, from the least one, m.
pub(crate) fn sides(most: f64) -> impl Iterator<Item = f64> {
    let side = |i: usize| i as f64 / SIZES_PER_METER as f64;
    let fits = move |side: &f64| *side <= most * (1.0 + 1e-9);
    (1..=MAX_SIZES).map(side).take_while(fits)
}

impl ConcreteInput {
    fn build(&self, zones: Vec<Zone>) -> Concrete {
        Concrete {
            thickness: self.thickness,
            strut_stress: self.strut_stress,
            faces: self.faces,
            zones,
        }
    }
}

/// Trusses of `concrete_design`.
pub(crate) fn validate(
    e: &Execution,
    options: &Options,
    known: Option<&[&str]>,
    spectrum: bool,
) -> EResult<()> {
    each(options, "concrete_design", |truss| {
        truss.check_strips(e, options, known, spectrum)
    })
}

/// Trusses of `concreteSections`.
pub(crate) fn validate_alone(e: &Execution, options: &Options) -> EResult<()> {
    each(options, "concreteSections", |truss| truss.check_demands(e))
}

fn each(
    options: &Options,
    parent: &str,
    check: impl Fn(&TrussInput) -> EResult<()>,
) -> EResult<()> {
    unique("truss", options.trusses.iter().map(|t| &t.0.id))?;
    for (i, Object(truss)) in options.trusses.iter().enumerate() {
        check(truss).map_err(within(format!("{parent}.trusses[{i}]")))?;
    }
    Ok(())
}
