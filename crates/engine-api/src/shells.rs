//! Walls and slabs (`model.shells`): input, construction, assembly, and results.
use crate::shell_loads::ByShell;
use crate::shell_sections::{self, Body};
use crate::{analysis_input::Analysis, extensions, input::Execution};
use engine_analysis::edge_moments::{EdgeMoments, PanelPart};
use engine_analysis::pdelta::geometric_producer;
use engine_analysis::results::{SurfaceRecovery, SurfaceResult};
use engine_assembly::{DofMap, ElementContribution, ElementLoad, GeometricProducer};
use engine_contracts::{
    CaseRef, Element, ElementCtx, ElementParams, MemberLoad, SurfaceElement, SurfacePoint,
};
use engine_core::{Dim, Dof, DofIndex, EResult, EngineError, EntityRef, MemberId, NodeId};
use engine_elements_shell::reinforced::{ReinforcedShell, Strains};
use engine_elements_shell::second_order::SecondOrderSlab;
use engine_elements_shell::section::Section;
use engine_elements_shell::soil::SoilBed;
use engine_elements_shell::{Founded, Shell, Slab, Triangle};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(crate) const KINDS: [&str; 2] = ["shell.quad_elastic", "shell.triangle_elastic"];
const DOFS: [Dof; 6] = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    pub id: u32,
    /// Three or four, in order around it.
    pub nodes: Vec<u32>,
    /// Zero, and `law` empty, with `section`.
    #[serde(default)]
    pub thickness: f64,
    #[serde(default)]
    pub law: String,
    #[serde(default, deserialize_with = "extensions::optional")]
    pub section: Option<String>,
    #[serde(default, deserialize_with = "extensions::optional")]
    pub axis: Option<[f64; 3]>,
}

/// Uniform force over the whole element, in global axes.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SurfaceLoad {
    pub shell: u32,
    pub force_per_area: [f64; 3],
}

/// Pressure of a fluid or a soil, along the local +z of each shell.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PressureLoad {
    pub shells: Vec<u32>,
    /// Global Z of the free surface.
    pub level: f64,
    #[serde(default)]
    pub unit_weight: f64,
    /// At the free surface and below.
    #[serde(default)]
    pub pressure: f64,
}

/// Slab that is not linear.
#[derive(Clone)]
pub(crate) enum Own {
    /// Concrete that cracks.
    Reinforced(ReinforcedShell),
    /// Elastic, with its membrane forces on the deformed shape.
    SecondOrder(SecondOrderSlab),
}

impl Own {
    pub fn element(&self) -> &dyn Element {
        match self {
            Self::Reinforced(shell) => shell,
            Self::SecondOrder(slab) => slab,
        }
    }

    /// Resultants for the accepted history, with `loads` acting.
    pub fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[f64],
        state: &[f64],
        loads: &[MemberLoad],
    ) -> EResult<Vec<SurfacePoint>> {
        match self {
            Self::Reinforced(shell) => shell.recover_state(ctx, u_e, state, loads),
            Self::SecondOrder(slab) => slab.recover_state(ctx, u_e, state, loads),
        }
    }

    /// Strains of the concrete and its bars.
    pub fn strains(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[f64],
        state: &[f64],
        loads: &[MemberLoad],
    ) -> EResult<Option<Strains>> {
        match self {
            Self::Reinforced(shell) => shell.strains(ctx, u_e, state, loads).map(Some),
            Self::SecondOrder(_) => Ok(None),
        }
    }
}

/// Shell ready to assemble and recover.
pub(crate) struct Built {
    id: MemberId,
    nodes: Vec<NodeId>,
    coords: Vec<[f64; 3]>,
    element: Founded,
    /// Ground that does not pull.
    loose: Option<SoilBed>,
    /// The slab when it is not linear, whose stiffness at rest is `element`.
    own: Option<Own>,
    thickness: f64,
    /// Per case, without scaling.
    loads: Vec<Vec<MemberLoad>>,
}

impl Built {
    pub fn id(&self) -> MemberId {
        self.id
    }

    pub fn nodes(&self) -> &[NodeId] {
        &self.nodes
    }

    pub fn element(&self) -> &Founded {
        &self.element
    }

    /// The same shell with another section, and with a free strain in one case.
    pub fn softened(&self, section: Section, case: usize, free: MemberLoad) -> Self {
        let mut loads = self.loads.clone();
        loads[case].push(free);
        Self {
            id: self.id,
            nodes: self.nodes.clone(),
            coords: self.coords.clone(),
            element: self.element.clone().with_section(section),
            loose: None,
            own: None,
            thickness: self.thickness,
            loads,
        }
    }

    /// Ground that does not pull, which is not in [`Self::element`].
    pub fn loose(&self) -> Option<&SoilBed> {
        self.loose.as_ref()
    }

    /// What is not linear, instead of the slab of [`Self::element`].
    pub fn own(&self) -> Option<&Own> {
        self.own.as_ref()
    }

    /// Whether part of it can lose its stiffness at once.
    pub fn sudden(&self) -> bool {
        self.loose.is_some() || matches!(self.own, Some(Own::Reinforced(_)))
    }

    /// The parts that are not linear: ground that does not pull, and then the slab.
    pub fn variable_parts(&self) -> Vec<Arc<dyn Element>> {
        let mut parts: Vec<Arc<dyn Element>> = vec![];
        if let Some(bed) = &self.loose {
            parts.push(Arc::new(bed.clone()));
        }
        match &self.own {
            Some(Own::Reinforced(shell)) => parts.push(Arc::new(shell.clone())),
            Some(Own::SecondOrder(slab)) => parts.push(Arc::new(*slab)),
            None => {}
        }
        parts
    }

    pub fn loads(&self, case: usize) -> &[MemberLoad] {
        &self.loads[case]
    }

    /// Global index of each displacement of the element.
    pub fn location(&self, map: &DofMap) -> EResult<Vec<DofIndex>> {
        let mut location = Vec::with_capacity(6 * self.nodes.len());
        for &node in &self.nodes {
            for &dof in self.element.dofs_per_node() {
                location.push(map.global_index(node, dof)?);
            }
        }
        Ok(location)
    }

    pub fn with_ctx<T>(&self, run: impl FnOnce(&ElementCtx<'_>) -> EResult<T>) -> EResult<T> {
        run(&ElementCtx {
            dim: Dim::D3,
            coords: &self.coords,
            params: &ElementParams::default(),
        })
        .map_err(|e| with_id(e, self.id.0))
    }
}

fn with_id(mut e: EngineError, id: u32) -> EngineError {
    e.entities.push(EntityRef::Member(MemberId(id)));
    e
}

impl Input {
    /// The two nodes of each side, in order around it.
    pub fn sides(&self) -> impl Iterator<Item = [u32; 2]> + '_ {
        let next = self.nodes.iter().cycle().skip(1);
        self.nodes.iter().zip(next).map(|(a, b)| [*a, *b])
    }
}

/// Sides of the shells of four nodes, which stay straight in the plane: a triangle beside one
/// has to know.
struct QuadSides(BTreeSet<[u32; 2]>);

impl QuadSides {
    fn new(shells: &[Input]) -> Self {
        // Without triangles nobody asks.
        let mixed = shells.iter().any(|s| s.nodes.len() == 3);
        let quads = shells.iter().filter(|s| mixed && s.nodes.len() == 4);
        Self(quads.flat_map(Input::sides).map(sorted).collect())
    }

    fn beside(&self, nodes: &[u32]) -> [bool; 3] {
        std::array::from_fn(|i| self.0.contains(&sorted([nodes[i], nodes[(i + 1) % 3]])))
    }
}

fn sorted([a, b]: [u32; 2]) -> [u32; 2] {
    [a.min(b), a.max(b)]
}

/// Whether the model has nothing about shells.
fn none(e: &Execution) -> bool {
    e.shells.is_empty()
        && e.shell_beds.is_empty()
        && e.shell_sections.is_empty()
        && e.shell_materials.is_empty()
}

/// Homogeneous element of the law and the thickness of a shell.
fn plain(
    s: &Input,
    laws: &BTreeMap<&str, &extensions::Law>,
    beside: impl Fn() -> [bool; 3],
) -> EResult<Slab> {
    let law = laws
        .get(s.law.as_str())
        .ok_or_else(|| EngineError::new("ENG-E-0003", "Shell: missing law."))?;
    if !matches!(law.kind.as_str(), "" | "elastic") {
        return Err(EngineError::new(
            "ENG-E-0013",
            "Shells require an elastic law.",
        ));
    }
    // Rejects parameters that the law does not have.
    law.build()?;
    let (modulus, shear) = (law.number("E")?, law.number("G")?);
    if modulus <= 0.0 || 3.0 * shear <= modulus {
        return Err(EngineError::new(
            "ENG-E-0010",
            "Shell: the law requires E > 0 and G > E/3, with G = E/(2(1+nu)).",
        ));
    }
    let density = law.number("rho").unwrap_or(0.0);
    let nu = modulus / (2.0 * shear) - 1.0;
    match s.nodes.len() {
        4 => Shell::new(modulus, nu, s.thickness, density, s.axis).map(Slab::Quad),
        3 => {
            let triangle = Triangle::new(modulus, nu, s.thickness, density, s.axis)?;
            Ok(Slab::Triangle(triangle.beside_quads(beside())))
        }
        _ => Err(wrong_count()),
    }
}

fn wrong_count() -> EngineError {
    EngineError::new(
        "ENG-E-0010",
        "Shell: `nodes` needs three or four nodes, in order around it.",
    )
}

pub(crate) fn build(e: &Execution) -> EResult<Vec<Built>> {
    if none(e) {
        return Ok(vec![]);
    }
    let nodes: BTreeMap<_, _> = e.model.nodes.iter().map(|n| (n.id.0, n)).collect();
    let laws: BTreeMap<_, _> = e.laws.iter().map(|l| (l.name.as_str(), l)).collect();
    let mut loads: BTreeMap<u32, Vec<Vec<MemberLoad>>> = BTreeMap::new();
    let cases = e.surface_loads.len();
    let sides = QuadSides::new(&e.shells);
    let sections = shell_sections::build(e)?;
    let mut grounds = crate::shell_beds::grounds(e, &sections)?;
    crate::rafts::springs(e, &sections, &mut grounds)?;
    let more = ByShell::new(e);
    let second_order = e.analyses.first().is_some_and(Analysis::second_order);
    let mut add = |shell, case: usize, load| {
        loads.entry(shell).or_insert_with(|| vec![vec![]; cases])[case].push(load);
    };
    for (case, records) in e.surface_loads.iter().enumerate() {
        for load in records {
            let force_per_area = load.force_per_area;
            add(load.shell, case, MemberLoad::Surface { force_per_area });
        }
    }
    for (case, records) in e.pressure_loads.iter().enumerate() {
        for load in records {
            for &shell in &load.shells {
                let load = MemberLoad::Pressure {
                    level: load.level,
                    at_level: load.pressure,
                    gradient: load.unit_weight,
                };
                add(shell, case, load);
            }
        }
    }
    e.shells
        .iter()
        .map(|s| {
            let mut loads = loads
                .remove(&s.id)
                .unwrap_or_else(|| vec![vec![]; e.surface_loads.len()]);
            let mut build = || {
                let mut coords = Vec::with_capacity(s.nodes.len());
                for id in &s.nodes {
                    let node = nodes
                        .get(id)
                        .ok_or_else(|| EngineError::new("ENG-E-0003", "Shell: missing node."))?;
                    if DOFS.iter().any(|dof| !node.dofs.contains(dof)) {
                        return Err(EngineError::new(
                            "ENG-E-0011",
                            "Shell: its nodes need the six D3 DOFs.",
                        ));
                    }
                    coords.push(node.coordinates);
                }
                let body = Body::of(s, &sections)?;
                let beside = || sides.beside(&s.nodes);
                let element = match (&body, s.nodes.len()) {
                    (Body::Plain(_), _) => plain(s, &laws, beside)?,
                    (Body::Section(ready), 4) => {
                        Slab::Quad(Shell::with_section(*ready.faced.section(), s.axis)?)
                    }
                    (Body::Section(ready), 3) => {
                        let triangle = Triangle::with_section(*ready.faced.section(), s.axis)?;
                        Slab::Triangle(triangle.beside_quads(beside()))
                    }
                    _ => return Err(wrong_count()),
                };
                let reinforced = match &body {
                    Body::Section(ready) => ready.reinforced.clone(),
                    Body::Plain(_) => None,
                };
                if reinforced.is_some() && s.nodes.len() != 4 {
                    return Err(EngineError::new(
                        "ENG-E-0013",
                        "Shell: a `reinforced` section needs four nodes.",
                    ));
                }
                let own = match reinforced {
                    Some(section) => {
                        let shell = ReinforcedShell::new(section, s.axis)?;
                        Some(Own::Reinforced(if second_order {
                            shell.with_second_order()
                        } else {
                            shell
                        }))
                    }
                    None => second_order.then(|| Own::SecondOrder(SecondOrderSlab::new(element))),
                };
                let mut element = Founded::new(element);
                let mut loose = None;
                if let Some(mut ground) = grounds.remove(&s.id) {
                    loose = ground.take_loose();
                    element = ground.under(element, s.nodes.len());
                }
                for (loads, acceleration) in loads.iter_mut().zip(&e.self_weight) {
                    if let Some(acceleration) = *acceleration {
                        loads.push(element.self_weight(acceleration)?);
                    }
                }
                let ctx = ElementCtx {
                    dim: Dim::D3,
                    coords: &coords,
                    params: &ElementParams::default(),
                };
                more.add_to(&mut loads, s, &body, &element, &ctx)?;
                Ok(Built {
                    id: MemberId(s.id),
                    nodes: s.nodes.iter().copied().map(NodeId).collect(),
                    coords,
                    element,
                    loose,
                    own,
                    thickness: body.thickness(),
                    loads: std::mem::take(&mut loads),
                })
            };
            build().map_err(|error| with_id(error, s.id))
        })
        .collect()
}

/// Global directions of local x, y, and z of every shell.
pub(crate) fn axes(e: &Execution) -> EResult<Vec<[[f64; 3]; 3]>> {
    let shells = build(e)?;
    let axes = shells.iter().map(|s| s.with_ctx(|ctx| s.element.axes(ctx)));
    axes.collect()
}

pub(crate) fn validate(e: &Execution, ids: &mut BTreeSet<u32>) -> EResult<()> {
    if none(e) {
        return Ok(());
    }
    let method = e.methods.first().copied().unwrap_or("");
    if !matches!(
        method,
        "linearStatic"
            | "modal"
            | "responseSpectrum"
            | "timeHistory"
            | "harmonic"
            | "randomVibration"
            | "movingLoads"
            | "footfall"
            | "pDelta"
            | "pDeltaCombinations"
            | "buckling.linear"
            | "raft"
            | "stagedConstruction"
            | "nonlinearStatic"
            | "pushover"
    ) {
        return Err(EngineError::new(
            "ENG-E-0013",
            format!("Shells: {method} is not supported."),
        ));
    }
    let own = e.shell_sections.iter().find(|s| s.reinforced.is_some());
    if let Some(section) = own.filter(|_| !e.nonlinear()) {
        return Err(EngineError::new(
            "ENG-E-0013",
            format!(
                "Shell section {}: `reinforced` requires nonlinearStatic, pushover, or timeHistory with nonlinear.",
                section.id
            ),
        ));
    }
    if let Some(s) = e.shells.iter().find(|s| !ids.insert(s.id)) {
        return Err(with_id(
            EngineError::new("ENG-E-0002", "Duplicate member/spring/shell ID."),
            s.id,
        ));
    }
    for shell in build(e)? {
        shell.with_ctx(|ctx| shell.element.axes(ctx))?;
    }
    Ok(())
}

pub(crate) fn contributions(
    shells: &[Built],
    map: &DofMap,
    cases: &[engine_model::LoadCase],
) -> EResult<Vec<ElementContribution>> {
    shells
        .iter()
        .map(|s| {
            s.with_ctx(|ctx| {
                let location = s.location(map)?;
                let mut loads = Vec::new();
                for (case, records) in cases.iter().zip(&s.loads) {
                    for load in records {
                        loads.push(ElementLoad {
                            case: CaseRef(case.name.clone()),
                            values: s.element.load_vector(ctx, load)?,
                        });
                    }
                }
                Ok(ElementContribution {
                    // The variable parts are apart.
                    stiffness: if s.own.is_some() {
                        s.element.ground_stiffness(ctx)?
                    } else {
                        let still = vec![0.0; location.len()];
                        s.element.respond(ctx, &still, &[])?.tangent
                    },
                    location,
                    // As with members, mass comes only from nodes or from a load case.
                    mass_lumped: None,
                    mass_consistent: None,
                    geometric: None,
                    loads,
                })
            })
        })
        .collect()
}

/// Kg producers, in the order of [`contributions`], with the loads of the reference cases.
pub(crate) fn geometric_producers(
    shells: &[Built],
    contributions: &[ElementContribution],
    loads: Vec<Vec<MemberLoad>>,
) -> EResult<Vec<GeometricProducer>> {
    shells
        .iter()
        .zip(contributions)
        .zip(loads)
        .map(|((s, contribution), loads)| {
            s.with_ctx(|ctx| {
                let location = contribution.location.clone();
                geometric_producer(Arc::new(s.element.clone()), ctx, location, vec![], loads)
            })
        })
        .collect()
}

pub(crate) fn views(shells: &[Built], case: usize) -> Vec<SurfaceRecovery<'_>> {
    views_with(shells, shells.iter().map(|s| s.loads[case].as_slice()))
}

pub(crate) fn views_with<'a>(
    shells: &'a [Built],
    loads: impl Iterator<Item = &'a [MemberLoad]>,
) -> Vec<SurfaceRecovery<'a>> {
    shells
        .iter()
        .zip(loads)
        .map(|(s, loads)| SurfaceRecovery {
            id: s.id,
            nodes: &s.nodes,
            element: &s.element,
            loads,
            reference: &[],
        })
        .collect()
}

/// Loads of several cases together, each one multiplied by its factor.
pub(crate) fn scaled_loads(
    shells: &[Built],
    cases: &[engine_model::LoadCase],
    terms: &[(&str, f64)],
) -> EResult<Vec<Vec<MemberLoad>>> {
    let terms: Vec<_> = terms
        .iter()
        .map(|&(name, factor)| (cases.iter().position(|c| c.name == name), factor))
        .collect();
    shells
        .iter()
        .map(|s| {
            let mut out = Vec::new();
            for &(case, factor) in &terms {
                for load in case.map_or(&[][..], |case| s.loads[case].as_slice()) {
                    out.push(load.scaled(factor)?);
                }
            }
            Ok(out)
        })
        .collect()
}

/// Panels of `model.edge_moments`.
pub(crate) fn edge_moments(e: &Execution, shells: &[Built]) -> EResult<EdgeMoments> {
    let known: BTreeMap<u32, &Built> = shells.iter().map(|s| (s.id.0, s)).collect();
    let mut panels = Vec::with_capacity(e.edge_moments.len());
    for ids in &e.edge_moments {
        if ids.is_empty() {
            return Err(EngineError::new(
                "ENG-E-0010",
                "Edge moments: each entry needs `shells`.",
            ));
        }
        let mut parts = Vec::with_capacity(ids.len());
        for id in ids {
            let shell = known.get(id).ok_or_else(|| {
                let text = format!("Edge moments: shell {id} does not exist.");
                with_id(EngineError::new("ENG-E-0003", text), *id)
            })?;
            parts.push(PanelPart {
                id: shell.id,
                nodes: shell
                    .nodes
                    .iter()
                    .copied()
                    .zip(shell.coords.iter().copied())
                    .collect(),
                axes: shell.with_ctx(|ctx| shell.element.axes(ctx))?,
            });
        }
        panels.push(parts);
    }
    EdgeMoments::new(&panels)
}

pub(crate) fn identities(inputs: &[Input], shells: &[Built]) -> EResult<Value> {
    let rows = inputs.iter().zip(shells).map(|(s, built)| {
        let axes = built.with_ctx(|ctx| built.element.axes(ctx))?;
        let mut row = json!({"id": s.id, "nodes": s.nodes, "thickness": built.thickness,
            "law": s.law, "kind": built.element.kind(), "axes": axes});
        if let Some(section) = &s.section {
            row["section"] = json!(section);
        }
        Ok(row)
    });
    Ok(Value::Array(rows.collect::<EResult<_>>()?))
}

pub(crate) fn results(surfaces: &[SurfaceResult]) -> Value {
    let rows = surfaces.iter().map(|s| {
        let points = s
            .points
            .iter()
            .map(|p| json!({"position": p.natural, "resultants": p.resultants}));
        json!({"id": s.id.0, "points": points.collect::<Vec<_>>()})
    });
    Value::Array(rows.collect())
}
