//! Ground under walls and slabs (`model.shell_beds`): input, elements, and readings.
use crate::analysis_input::Analysis;
use crate::input::{Execution, Object};
use crate::shell_sections::{self, Body, Ready};
use crate::shells::{Built, Input as Shell};
use engine_analysis::ground::{Bed as Readings, BedResult, Reading};
use engine_core::{EResult, EngineError, NodeId};
use engine_elements_shell::soil::{
    border, Border, Contact, Face, Soil, SoilBed, SoilCorner, SoilEdge, SoilReaction, Spread,
};
use engine_elements_shell::Founded;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Bed {
    pub id: String,
    pub shells: Vec<u32>,
    /// Pressure per settlement, N/m³.
    pub modulus: f64,
    /// Nodes with another modulus.
    #[serde(default)]
    node_moduli: Vec<Object<NodeModulus>>,
    /// Shear stress per sliding, N/m³.
    #[serde(default)]
    friction: f64,
    /// Second parameter, N/m.
    #[serde(default)]
    shear_stiffness: f64,
    /// Whether the ground goes on beyond the border of the shells.
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    beyond: Option<bool>,
    /// Global direction from the shells to the ground.
    #[serde(default = "down")]
    toward: [f64; 3],
    /// The ground does not pull, and the shells may come off it.
    #[serde(default)]
    pub compression_only: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeModulus {
    node: u32,
    modulus: f64,
}

fn down() -> [f64; 3] {
    [0.0, 0.0, -1.0]
}

fn invalid(text: String) -> EngineError {
    EngineError::new("ENG-E-0010", text)
}

/// Ground of one shell, on the nodes given by their place in it.
#[derive(Default)]
pub(crate) struct Ground {
    bed: Option<SoilBed>,
    edges: Vec<(Vec<usize>, SoilEdge)>,
    corners: Vec<(Vec<usize>, SoilCorner)>,
}

impl Ground {
    pub fn of(bed: SoilBed) -> Self {
        Self {
            bed: Some(bed),
            ..Self::default()
        }
    }

    /// Takes the bed whose response is not linear, which Newton's method adds apart.
    pub fn take_loose(&mut self) -> Option<SoilBed> {
        self.bed
            .take_if(|bed| bed.soil().contact == Contact::NoTension)
    }

    pub fn under(self, slab: Founded, nodes: usize) -> Founded {
        let mut slab = slab;
        if let Some(bed) = self.bed {
            slab = slab.on((0..nodes).collect(), bed);
        }
        for (nodes, edge) in self.edges {
            slab = slab.on(nodes, edge);
        }
        for (nodes, corner) in self.corners {
            slab = slab.on(nodes, corner);
        }
        slab
    }
}

/// A bed with its shells and the nodes of all of them.
struct Plan<'a> {
    bed: &'a Bed,
    shells: Vec<&'a Shell>,
    /// In ascending order.
    nodes: Vec<u32>,
    points: Vec<[f64; 3]>,
    moduli: Vec<f64>,
    /// With shear stiffness.
    border: Option<Border>,
}

impl<'a> Plan<'a> {
    fn new(
        bed: &'a Bed,
        shells: &BTreeMap<u32, &'a Shell>,
        points: &BTreeMap<u32, [f64; 3]>,
    ) -> EResult<Self> {
        let name = &bed.id;
        let mut own = Vec::with_capacity(bed.shells.len());
        for id in &bed.shells {
            let missing = || {
                let text = format!("Bed {name}: shell {id} is missing.");
                EngineError::new("ENG-E-0003", text)
            };
            own.push(*shells.get(id).ok_or_else(missing)?);
        }
        let nodes: BTreeSet<u32> = own.iter().flat_map(|s| s.nodes.iter().copied()).collect();
        let nodes: Vec<_> = nodes.into_iter().collect();
        let mut at = Vec::with_capacity(nodes.len());
        for id in &nodes {
            let missing = || {
                let text = format!("Bed {name}: node {id} is missing.");
                EngineError::new("ENG-E-0003", text)
            };
            at.push(*points.get(id).ok_or_else(missing)?);
        }
        let mut moduli = vec![bed.modulus; nodes.len()];
        let mut seen = BTreeSet::new();
        for Object(own) in &bed.node_moduli {
            let place = nodes.binary_search(&own.node).map_err(|_| {
                invalid(format!(
                    "Bed {name}: node {} of `node_moduli` is not in its shells.",
                    own.node
                ))
            })?;
            if !seen.insert(own.node) {
                return Err(invalid(format!(
                    "Bed {name}: node {} is twice in `node_moduli`.",
                    own.node
                )));
            }
            moduli[place] = own.modulus;
        }
        let mut plan = Self {
            bed,
            shells: own,
            nodes,
            points: at,
            moduli,
            border: None,
        };
        if bed.shear_stiffness > 0.0 {
            let slabs: Vec<_> = plan.shells.iter().map(|s| plan.places(s)).collect();
            plan.border = Some(border(&plan.points, &slabs)?);
        }
        Ok(plan)
    }

    /// The nodes of a shell as indices of `nodes`.
    fn places(&self, shell: &Shell) -> Vec<usize> {
        let found = |id: &u32| self.nodes.binary_search(id).unwrap_or(usize::MAX);
        shell.nodes.iter().map(found).collect()
    }

    /// Normal of a shell, by the order of its nodes, and the face that looks to the ground.
    fn face(&self, places: &[usize], shell: u32) -> EResult<([f64; 3], Face)> {
        let at = |i: usize| self.points[places[i]];
        let between = |a: [f64; 3], b: [f64; 3]| [0, 1, 2].map(|i| b[i] - a[i]);
        let [a, b] = [between(at(0), at(2)), between(at(1), at(places.len() - 1))];
        let normal = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let toward = self.bed.toward;
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let along = dot(normal, toward);
        // Less than about 6 degrees out of the plane of the shell.
        if along * along <= 0.01 * dot(normal, normal) * dot(toward, toward) {
            return Err(invalid(format!(
                "Bed {}: `toward` lies in the plane of shell {shell}; give the direction that \
                 goes from the shell to the ground.",
                self.bed.id
            )));
        }
        let face = if along > 0.0 {
            Face::Positive
        } else {
            Face::Negative
        };
        Ok((normal, face))
    }

    fn grounds(&self, sections: &BTreeMap<&str, Ready>) -> EResult<BTreeMap<u32, Ground>> {
        let bed = self.bed;
        let mut all = Vec::with_capacity(self.shells.len());
        for shell in &self.shells {
            let places = self.places(shell);
            let normal: Vec<_> = places.iter().map(|i| self.moduli[*i]).collect();
            let (direction, face) = self.face(&places, shell.id)?;
            let soil = Soil {
                tangential: if bed.friction == 0.0 {
                    vec![]
                } else {
                    vec![bed.friction; places.len()]
                },
                normal,
                shear: bed.shear_stiffness,
                face,
                depth: Body::of(shell, sections)?.reach(face == Face::Positive)?,
                contact: if bed.compression_only {
                    Contact::NoTension
                } else {
                    Contact::Bonded
                },
                spread: Spread::Pointwise,
            };
            let ground = Ground::of(SoilBed::new(soil)?);
            all.push((shell.id, places, direction, ground));
        }
        if let (Some(border), Some(true)) = (&self.border, bed.beyond) {
            for side in &border.sides {
                let (_, places, direction, ground) = &mut all[side.slab];
                let moduli = side.nodes.map(|n| self.moduli[n]);
                let edge = SoilEdge::new(moduli, bed.shear_stiffness, *direction)?;
                ground
                    .edges
                    .push((vec![side.side, (side.side + 1) % places.len()], edge));
            }
            for corner in &border.corners {
                let holder = all.iter_mut().find_map(|(_, places, _, ground)| {
                    let place = places.iter().position(|n| *n == corner.node)?;
                    Some((place, ground))
                });
                if let Some((place, ground)) = holder {
                    let found = SoilCorner::new(bed.shear_stiffness, corner.turn, corner.normal)?;
                    ground.corners.push((vec![place], found));
                }
            }
        }
        Ok(all.into_iter().map(|(id, _, _, g)| (id, g)).collect())
    }
}

/// Checks what concerns more than one bed, and calls `each` with every one.
fn plans<T>(e: &Execution, mut each: impl FnMut(Plan<'_>) -> EResult<T>) -> EResult<Vec<T>> {
    let shells: BTreeMap<_, _> = e.shells.iter().map(|s| (s.id, s)).collect();
    let nodes = e.model.nodes.iter();
    let points: BTreeMap<_, _> = nodes.map(|n| (n.id.0, n.coordinates)).collect();
    let mut names = BTreeSet::new();
    let mut taken = BTreeSet::new();
    let mut borders: BTreeMap<[u32; 2], &str> = BTreeMap::new();
    let mut out = Vec::with_capacity(e.shell_beds.len());
    for bed in &e.shell_beds {
        let name = &bed.id;
        let fail = |text: String| Err(invalid(format!("Bed {name}: {text}")));
        if !names.insert(name) {
            return Err(EngineError::new(
                "ENG-E-0002",
                format!("Bed {name}: another bed has that id."),
            ));
        }
        if bed.shells.is_empty() {
            return fail("list its `shells`.".into());
        }
        if let Some(id) = bed.shells.iter().find(|id| !taken.insert(**id)) {
            return fail(format!(
                "shell {id} already rests on a bed; for ground that changes, use one bed with \
                 `node_moduli`."
            ));
        }
        if !(bed.modulus.is_finite() && bed.modulus > 0.0) {
            return fail("`modulus` must be positive, in N/m³.".into());
        }
        if bed.compression_only && bed.shear_stiffness > 0.0 {
            return fail(
                "with `compression_only` it cannot have `shear_stiffness`: where the shells come \
                 off, the surface of that ground moves apart from them. Leave the springs alone, \
                 or give the ground in layers to the method raft."
                    .into(),
            );
        }
        if bed.compression_only && !e.nonlinear() {
            return Err(EngineError::new(
                "ENG-E-0013",
                format!(
                    "Bed {name}: `compression_only` needs nonlinearStatic, pushover, or timeHistory with nonlinear, because the shells \
                     that come off depend on all the loads together; put them in one case. The \
                     method raft solves each combination, with ground in layers."
                ),
            ));
        }
        if bed.shear_stiffness > 0.0 && bed.beyond.is_none() {
            return fail(
                "with `shear_stiffness`, say in `beyond` whether the ground goes on outside the \
                 shells."
                    .into(),
            );
        }
        if bed.shear_stiffness == 0.0 && bed.beyond == Some(true) {
            return fail(
                "`beyond` needs `shear_stiffness`: separate springs do not hold the ground \
                 outside."
                    .into(),
            );
        }
        let named = |mut error: EngineError| {
            if !error.message.starts_with("Bed ") {
                error.message = format!("Bed {name}: {}", error.message);
            }
            error
        };
        let plan = Plan::new(bed, &shells, &points).map_err(named)?;
        if let (Some(border), Some(true)) = (&plan.border, bed.beyond) {
            for side in &border.sides {
                let [a, b] = side.nodes.map(|n| plan.nodes[n]);
                if let Some(other) = borders.insert([a.min(b), a.max(b)], name) {
                    return fail(format!(
                        "it shares the side of nodes {a} and {b} with the bed {other}, and the \
                         ground beyond would count twice; join them, with `node_moduli`."
                    ));
                }
            }
        }
        out.push(each(plan).map_err(named)?);
    }
    Ok(out)
}

/// The ground of every shell that has it.
pub(crate) fn grounds(
    e: &Execution,
    sections: &BTreeMap<&str, Ready>,
) -> EResult<BTreeMap<u32, Ground>> {
    Ok(plans(e, |plan| plan.grounds(sections))?
        .into_iter()
        .flatten()
        .collect())
}

/// What every case reads, in the order of the input, for the ground that pushes and pulls.
pub(crate) fn readings(e: &Execution, shells: &[Built]) -> EResult<Vec<Readings>> {
    if e.shell_beds.is_empty() {
        return Ok(vec![]);
    }
    let built: BTreeMap<u32, &Built> = shells.iter().map(|s| (s.id().0, s)).collect();
    let mut grounds = grounds(e, &shell_sections::build(e)?)?;
    let readings = plans(e, |plan| {
        if plan.bed.compression_only {
            return Ok(None);
        }
        let border: BTreeSet<usize> = plan
            .border
            .iter()
            .flat_map(|b| &b.sides)
            .flat_map(|s| s.nodes)
            .collect();
        let mut pressures = vec![(Sum::default(), 0.0); plan.nodes.len()];
        let mut force: [Sum; 3] = Default::default();
        for shell in &plan.shells {
            let (Some(built), Some(bed)) = (
                built.get(&shell.id),
                grounds.remove(&shell.id).and_then(|g| g.bed),
            ) else {
                continue;
            };
            let rows = built.with_ctx(|ctx| bed.pressure_rows(ctx))?;
            for (place, row) in plan.places(shell).into_iter().zip(rows) {
                // The shear stiffness puts a force along the border, which is no pressure.
                let own = if plan.border.is_none() || border.contains(&place) {
                    &row.springs
                } else {
                    &row.ground
                };
                add(&mut pressures[place].0, &shell.nodes, own, 1.0);
                pressures[place].1 += row.area;
            }
            let stiffness = built.with_ctx(|ctx| built.element().ground_stiffness(ctx))?;
            let size = 6 * shell.nodes.len();
            for (i, row) in stiffness.values().chunks_exact(size).enumerate() {
                if i % 6 < 3 {
                    add(&mut force[i % 6], &shell.nodes, row, -1.0);
                }
            }
        }
        let reading = |sum: Sum, factor: f64| -> Reading {
            let rows = sum
                .into_iter()
                .filter(|(_, row)| row.iter().any(|v| *v != 0.0));
            rows.map(|(node, row)| (NodeId(node), row.map(|v| v * factor)))
                .collect()
        };
        Ok(Some(Readings {
            id: plan.bed.id.clone(),
            pressures: plan
                .nodes
                .iter()
                .zip(pressures)
                .map(|(node, (sum, area))| (NodeId(*node), reading(sum, 1.0 / area)))
                .collect(),
            force: force.map(|sum| reading(sum, 1.0)),
            line: None,
        }))
    })?;
    Ok(readings.into_iter().flatten().collect())
}

/// Ground of each bed for some displacements, in the order of the input. `linear` are those that
/// push and pull, and `reactions`, what the others do under each of their shells.
pub(crate) fn mixed_results(
    e: &Execution,
    linear: Vec<BedResult>,
    reactions: &BTreeMap<u32, (&Built, SoilReaction)>,
) -> serde_json::Value {
    let linear = linear.into_iter().filter(|b| b.line.is_none());
    let mut linear: BTreeMap<_, _> = linear.map(|b| (b.id.clone(), b)).collect();
    let mut out = vec![];
    for bed in &e.shell_beds {
        if let Some(found) = linear.remove(&bed.id) {
            out.push(result(&found));
            continue;
        }
        let mut nodes: BTreeMap<NodeId, [f64; 2]> = BTreeMap::new();
        let (mut force, mut contact, mut area) = ([0.0; 3], 0.0, 0.0);
        for (shell, ground) in bed.shells.iter().filter_map(|id| reactions.get(id)) {
            let each = shell.nodes().iter().zip(&ground.pressures);
            for ((node, pressure), share) in each.zip(&ground.nodal_areas) {
                let sum = nodes.entry(*node).or_default();
                *sum = [sum[0] + pressure * share, sum[1] + share];
                area += share;
            }
            for (sum, force) in force.iter_mut().zip(ground.force) {
                *sum += force;
            }
            contact += ground.contact_area;
        }
        let found = BedResult {
            id: bed.id.clone(),
            pressures: nodes.into_iter().map(|(n, [f, a])| (n, f / a)).collect(),
            force,
            line: None,
        };
        let mut found = result(&found);
        // The areas are sums of the same terms in another order.
        found["contact"] = serde_json::json!((contact / area).min(1.0));
        out.push(found);
    }
    serde_json::Value::Array(out)
}

/// Factors of the displacements of each node.
type Sum = BTreeMap<u32, [f64; 6]>;

fn add(sum: &mut Sum, nodes: &[u32], row: &[f64], factor: f64) {
    for (node, own) in nodes.iter().zip(row.chunks_exact(6)) {
        let target = sum.entry(*node).or_default();
        for (target, value) in target.iter_mut().zip(own) {
            *target += factor * value;
        }
    }
}

/// Nodes in the results of each case.
pub(crate) fn rows(e: &Execution) -> usize {
    if e.shell_beds.is_empty() {
        return 0;
    }
    let shells: BTreeMap<_, _> = e.shells.iter().map(|s| (s.id, s)).collect();
    let nodes = |bed: &Bed| {
        let own = bed.shells.iter().filter_map(|id| shells.get(id));
        own.flat_map(|s| &s.nodes).collect::<BTreeSet<_>>().len()
    };
    e.shell_beds.iter().map(nodes).sum()
}

/// Adds `ground` to a case, if some of its beds are under shells.
pub(crate) fn add_results(case: &mut serde_json::Value, beds: &[BedResult]) {
    let shells = beds.iter().filter(|b| b.line.is_none());
    let found: Vec<_> = shells.map(result).collect();
    if !found.is_empty() {
        case["ground"] = serde_json::Value::Array(found);
    }
}

fn result(bed: &BedResult) -> serde_json::Value {
    use serde_json::json;
    let extreme = |sign: f64| {
        let mut found: Option<(NodeId, f64)> = None;
        for (node, pressure) in &bed.pressures {
            if found.is_none_or(|(_, best)| sign * pressure > sign * best) {
                found = Some((*node, *pressure));
            }
        }
        found.map(|(node, pressure)| json!({"node": node.0, "pressure": pressure}))
    };
    let nodes = bed.pressures.iter();
    let nodes = nodes.map(|(node, p)| json!({"node": node.0, "pressure": p}));
    json!({"id": bed.id, "force": bed.force, "max": extreme(1.0), "min": extreme(-1.0),
        "pressures": nodes.collect::<Vec<_>>()})
}

/// Part of the greatest pressure that is rounding, and not a pull.
const PULLS: f64 = 1e-6;

/// Results whose loads act together, each with its name.
pub(crate) fn together<'v>(
    e: &Execution,
    document: &'v serde_json::Value,
) -> Vec<(String, &'v serde_json::Value)> {
    // Without what the structure carries before, a vibration pulls half of the time.
    let alone = match e.analyses.first() {
        Some(Analysis::TimeHistory { options }) => options.0.static_loads.is_empty(),
        Some(Analysis::Harmonic { options }) => options.0.static_loads.is_empty(),
        Some(Analysis::RandomVibration { options }) => options.0.static_loads.is_empty(),
        Some(Analysis::MovingLoads { .. }) => true,
        _ => false,
    };
    if alone {
        return vec![];
    }
    let list = |key: &str| document[key].as_array().into_iter().flatten();
    let named = |c: &'_ serde_json::Value| c["id"].as_str().unwrap_or_default().to_owned();
    // The cases alone are only parts of the combinations.
    let mut states: Vec<_> = list("combinations")
        .map(|c| (format!("combination {}", named(c)), &c["results"]))
        .chain(
            list("seismic_combinations")
                .map(|c| (format!("combination {}", named(c)), &c["minimum"])),
        )
        .collect();
    if states.is_empty() {
        let name = |c: &'_ serde_json::Value| c["case"].as_str().unwrap_or_default().to_owned();
        states = list("cases")
            .map(|c| (format!("case {}", name(c)), c))
            .collect();
    }
    states
}

/// Of the grounds that would have to pull, the name and the least pressure of the worst, and how
/// many they are.
pub(crate) fn pulls<'v>(
    grounds: impl Iterator<Item = (&'v String, &'v serde_json::Value)>,
) -> Option<(&'v String, &'v serde_json::Value, usize)> {
    let mut worst: Option<(&String, f64, &serde_json::Value)> = None;
    let mut count = 0;
    for (name, ground) in grounds {
        let pressure = |key: &str| ground[key]["pressure"].as_f64().unwrap_or(0.0);
        let least = pressure("min");
        if least >= 0.0 || -least <= PULLS * pressure("max").abs() {
            continue;
        }
        count += 1;
        if worst.is_none_or(|(_, pull, _)| least < pull) {
            worst = Some((name, least, &ground["min"]));
        }
    }
    worst.map(|(name, _, at)| (name, at, count))
}

/// One warning per bed that pulls where its loads act together.
pub(crate) fn tension(e: &Execution, document: &serde_json::Value) -> Vec<String> {
    if e.shell_beds.is_empty() {
        return vec![];
    }
    let states = together(e, document);
    let mut warnings = vec![];
    for (place, bed) in e.shell_beds.iter().enumerate() {
        let grounds = states
            .iter()
            .map(|(name, results)| (name, &results["ground"][place]));
        if let Some((name, worst, count)) = pulls(grounds) {
            let (pull, node) = (worst["pressure"].as_f64().unwrap_or(0.0), &worst["node"]);
            let others = match count {
                1 => String::new(),
                _ => format!(" It pulls in {count} of them."),
            };
            warnings.push(format!(
                "The ground of shell_beds {} would have to pull {:.1} Pa at node {node} in \
                 {name}, the worst.{others} Ground only pushes: the shells come off it there, and \
                 the rest takes more pressure than these results say. Give \
                 `compression_only` to the bed in nonlinearStatic, or use the method raft.",
                bed.id, -pull
            ));
        }
    }
    warnings
}
