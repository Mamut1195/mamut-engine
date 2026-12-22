//! Builds an `engine-input/1` document with functions and runs it.
//!
//! [`Structure`] adds no calculations: every analysis goes through [`crate::run`] with
//! the document that [`Structure::document`] returns.
use crate::{run::complete, AnalysisFault, Results};
use engine_core::{Dim, Dof};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

const TRANSLATIONS: [Dof; 3] = [Dof::Ux, Dof::Uy, Dof::Uz];
const ALL: [Dof; 6] = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];
const PLANE: [Dof; 3] = [Dof::Ux, Dof::Uy, Dof::Rz];

#[derive(Clone, Debug)]
enum Hold {
    Fixed,
    Pinned,
    Only(Vec<Dof>),
}

#[derive(Clone, Debug)]
struct Case {
    name: String,
    lists: BTreeMap<&'static str, Vec<Value>>,
}

/// Spectrum for one direction, with pseudo-accelerations supplied by the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Spectrum {
    /// Global direction.
    pub direction: [f64; 3],
    /// `(period in s, acceleration in m/s²)`, by ascending period. Linear between points;
    /// a period outside the table is an error.
    pub points: Vec<(f64, f64)>,
    /// Damping ratio of the table, also used by the CQC combination.
    pub damping: f64,
}

/// A model written with functions, in SI units and with Z upward.
///
/// Nodes get the DOFs that their elements use, so nodes with only trusses do not
/// rotate. Errors in the model are reported by the analysis, not by these functions.
///
/// ```
/// use engine_api::Structure;
/// let mut s = Structure::plane();
/// s.node(1, [0.0, 0.0, 0.0]).node(2, [4.0, 0.0, 0.0]);
/// s.material("steel", &[("E", 200e9)]);
/// s.section("beam", &[("A", 0.01), ("I", 8e-5)]);
/// s.member(1, [1, 2], "beam", "steel");
/// s.fixed(1);
/// s.node_load("Q", 2, [0.0, -12e3, 0.0, 0.0, 0.0, 0.0]);
/// let results = s.static_linear()?;
/// let tip = results.case("Q").and_then(|c| c.node(2)).map(|n| n.uy());
/// assert!((tip.unwrap_or(0.0) + 0.016).abs() < 1e-12); // P L³ / (3 E I)
/// # Ok::<(), engine_api::AnalysisFault>(())
/// ```
#[derive(Clone, Debug)]
pub struct Structure {
    dim: Dim,
    nodes: Vec<(u32, [f64; 3])>,
    /// Positions in [`ALL`] of the DOFs that something uses.
    active: BTreeMap<u32, BTreeSet<usize>>,
    members: Vec<Value>,
    sections: Vec<Value>,
    laws: Vec<Value>,
    supports: Vec<(u32, Hold)>,
    masses: Vec<Value>,
    prescribed: Vec<Value>,
    diaphragms: Vec<Value>,
    springs: Vec<Value>,
    shells: Vec<Value>,
    cases: Vec<Case>,
    combinations: Vec<Value>,
    mass_source: Option<Value>,
    allow_experimental: bool,
}

/// Options of the member just added. The defaults are none of them.
pub struct MemberOptions<'a>(&'a mut Value);

impl MemberOptions<'_> {
    fn set(self, key: &str, value: Value) -> Self {
        self.0[key] = value;
        self
    }
    /// Global reference for local z. By default +Z, or +X for a vertical member.
    pub fn orientation(self, reference: [f64; 3]) -> Self {
        self.set("orientation", json!(reference))
    }
    /// Released moments `[T, My, Mz]` at the first node; in 2D only Mz counts.
    pub fn release_i(self, released: [bool; 3]) -> Self {
        self.set("release_i", json!(released))
    }
    /// Released moments `[T, My, Mz]` at the second node; in 2D only Mz counts.
    pub fn release_j(self, released: [bool; 3]) -> Self {
        self.set("release_j", json!(released))
    }
    /// Rigid arms: global vectors from each node to the deformable part, m.
    pub fn offsets(self, i: [f64; 3], j: [f64; 3]) -> Self {
        self.set("offset_i", json!(i)).set("offset_j", json!(j))
    }
}

fn parameters(values: &[(&str, f64)]) -> Vec<Value> {
    values
        .iter()
        .map(|(name, value)| json!({"name": name, "value": value}))
        .collect()
}

fn labels<'a>(dofs: impl IntoIterator<Item = &'a Dof>) -> Vec<String> {
    dofs.into_iter().map(|d| format!("{d:?}")).collect()
}

fn components(values: [f64; 6]) -> Vec<Value> {
    ALL.iter()
        .zip(values)
        .filter(|(_, value)| *value != 0.0)
        .map(|(dof, value)| json!({"dof": format!("{dof:?}"), "value": value}))
        .collect()
}

impl Structure {
    fn new(dim: Dim) -> Self {
        Self {
            dim,
            nodes: vec![],
            active: BTreeMap::new(),
            members: vec![],
            sections: vec![],
            laws: vec![],
            supports: vec![],
            masses: vec![],
            prescribed: vec![],
            diaphragms: vec![],
            springs: vec![],
            shells: vec![],
            cases: vec![],
            combinations: vec![],
            mass_source: None,
            allow_experimental: false,
        }
    }

    /// Structure in the X-Y plane, with Ux, Uy, and Rz. Coordinates need Z = 0.
    pub fn plane() -> Self {
        Self::new(Dim::D2)
    }

    /// Structure in space, with six DOFs per node.
    pub fn space() -> Self {
        Self::new(Dim::D3)
    }

    fn dofs(&self) -> &'static [Dof] {
        match self.dim {
            Dim::D2 => &PLANE,
            Dim::D3 => &ALL,
        }
    }

    fn translations(&self) -> &'static [Dof] {
        match self.dim {
            Dim::D2 => &TRANSLATIONS[..2],
            Dim::D3 => &TRANSLATIONS,
        }
    }

    fn activate(&mut self, nodes: &[u32], dofs: &[Dof]) {
        for node in nodes {
            let active = self.active.entry(*node).or_default();
            active.extend((0..ALL.len()).filter(|i| dofs.contains(&ALL[*i])));
        }
    }

    /// Adds a node, m.
    pub fn node(&mut self, id: u32, coordinates: [f64; 3]) -> &mut Self {
        self.nodes.push((id, coordinates));
        self
    }

    /// Adds an elastic material: E and G in Pa, rho in kg/m³ (0 if missing). Frames in
    /// space and shells need G.
    pub fn material(&mut self, name: &str, values: &[(&str, f64)]) -> &mut Self {
        let mut list = parameters(values);
        if !values.iter().any(|(key, _)| *key == "rho") {
            list.push(json!({"name": "rho", "value": 0.0}));
        }
        self.laws.push(json!({"name": name, "parameters": list}));
        self
    }

    /// Adds a section, in m² and m⁴: A for trusses; A and I in the plane; A, J, Iy, and Iz
    /// in space. Asy and Asz, optional, are shear areas.
    pub fn section(&mut self, name: &str, values: &[(&str, f64)]) -> &mut Self {
        self.sections
            .push(json!({"id": name, "properties": parameters(values)}));
        self
    }

    /// Adds a beam or column.
    pub fn member(
        &mut self,
        id: u32,
        nodes: [u32; 2],
        section: &str,
        material: &str,
    ) -> MemberOptions<'_> {
        self.activate(&nodes, self.dofs());
        self.members
            .push(json!({"id": id, "nodes": nodes, "section": section, "law": material}));
        let last = self.members.len() - 1;
        MemberOptions(&mut self.members[last])
    }

    /// Adds a member with axial force only.
    pub fn truss(&mut self, id: u32, nodes: [u32; 2], section: &str, material: &str) -> &mut Self {
        self.activate(&nodes, self.translations());
        let kind = match self.dim {
            Dim::D2 => "truss2d.linear",
            Dim::D3 => "truss3d.linear",
        };
        self.members
            .push(json!({"id": id, "nodes": nodes, "section": section,
            "law": material, "element": kind}));
        self
    }

    /// Adds a wall or slab element, with its nodes in order around it. `axis` is the
    /// global direction of local x; without it, the sides give it.
    pub fn shell(
        &mut self,
        id: u32,
        nodes: [u32; 4],
        thickness: f64,
        material: &str,
        axis: Option<[f64; 3]>,
    ) -> &mut Self {
        self.activate(&nodes, &ALL);
        let mut shell = json!({"id": id, "nodes": nodes, "thickness": thickness, "law": material});
        if let Some(axis) = axis {
            shell["axis"] = json!(axis);
        }
        self.shells.push(shell);
        self
    }

    /// Adds a linear spring in one global DOF, N/m or N·m/rad: to the ground with one
    /// node, or between two.
    pub fn spring(&mut self, id: u32, nodes: &[u32], dof: Dof, stiffness: f64) -> &mut Self {
        self.activate(nodes, &[dof]);
        self.springs
            .push(json!({"id": id, "nodes": nodes, "kind": "spring.linear",
            "dof": format!("{dof:?}"), "k": stiffness}));
        self
    }

    /// Restrains every DOF of the node.
    pub fn fixed(&mut self, node: u32) -> &mut Self {
        self.supports.push((node, Hold::Fixed));
        self
    }

    /// Restrains the translations of the node.
    pub fn pinned(&mut self, node: u32) -> &mut Self {
        self.supports.push((node, Hold::Pinned));
        self
    }

    /// Restrains the given DOFs.
    pub fn support(&mut self, node: u32, dofs: &[Dof]) -> &mut Self {
        self.activate(&[node], dofs);
        self.supports.push((node, Hold::Only(dofs.to_vec())));
        self
    }

    /// Imposes a displacement, m or rad, in every load case and without load factors.
    pub fn settlement(&mut self, node: u32, dof: Dof, value: f64) -> &mut Self {
        self.activate(&[node], &[dof]);
        self.prescribed
            .push(json!({"node": node, "dof": format!("{dof:?}"), "value": value}));
        self
    }

    /// Ties the nodes of a horizontal floor to its master as a rigid body in X-Y.
    pub fn diaphragm(&mut self, master: u32, slaves: &[u32]) -> &mut Self {
        self.activate(&[master], &PLANE);
        self.activate(slaves, &PLANE);
        self.diaphragms
            .push(json!({"master": master, "slaves": slaves}));
        self
    }

    /// Adds nodal mass per DOF, `[Ux, Uy, Uz, Rx, Ry, Rz]`, kg and kg·m².
    pub fn mass(&mut self, node: u32, values: [f64; 6]) -> &mut Self {
        let id = format!("m{}", self.masses.len() + 1);
        self.masses
            .push(json!({"id": id, "node": node, "values": components(values)}));
        self
    }

    /// Takes the mass from the downward loads of a case, including those on elements:
    /// `factor` times the load over `gravity`, m/s². Excludes [`Self::mass`].
    pub fn mass_from_case(&mut self, case: &str, factor: f64, gravity: f64) -> &mut Self {
        let down = match self.dim {
            Dim::D2 => [0.0, -1.0, 0.0],
            Dim::D3 => [0.0, 0.0, -1.0],
        };
        self.mass_source = Some(json!({"method": "system_case", "case": case,
            "factor": factor, "direction": down, "gravity": gravity}));
        self
    }

    /// Declares a load case. The loads also declare theirs on first use.
    pub fn case(&mut self, name: &str) -> &mut Self {
        self.position(name);
        self
    }

    fn position(&mut self, name: &str) -> usize {
        if let Some(found) = self.cases.iter().position(|c| c.name == name) {
            return found;
        }
        self.cases.push(Case {
            name: name.into(),
            lists: BTreeMap::new(),
        });
        self.cases.len() - 1
    }

    fn load(&mut self, case: &str, list: &'static str, value: Value) -> &mut Self {
        let position = self.position(case);
        self.cases[position]
            .lists
            .entry(list)
            .or_default()
            .push(value);
        self
    }

    /// Loads a node with global `[Fx, Fy, Fz, Mx, My, Mz]`, N and N·m.
    pub fn node_load(&mut self, case: &str, node: u32, force: [f64; 6]) -> &mut Self {
        let values = components(force);
        self.load(case, "loads", json!({"node": node, "values": values}))
    }

    /// Loads a whole member with a constant global force, N/m.
    pub fn uniform_load(&mut self, case: &str, member: u32, force: [f64; 3]) -> &mut Self {
        self.load(
            case,
            "member_loads",
            json!({"member": member, "force_per_length": force,
                "moment_per_length": [0.0, 0.0, 0.0]}),
        )
    }

    /// Loads a member from x/L = `span[0]` to `span[1]` with a global force that varies
    /// from `start` to `end`, N/m.
    pub fn trapezoidal_load(
        &mut self,
        case: &str,
        member: u32,
        span: [f64; 2],
        start: [f64; 3],
        end: [f64; 3],
    ) -> &mut Self {
        self.load(
            case,
            "member_trapezoidal_loads",
            json!({"member": member, "start": span[0], "end": span[1],
                "force_per_length_start": start, "force_per_length_end": end}),
        )
    }

    /// Loads a member at x/L = `position`, strictly inside it, with global
    /// `[Fx, Fy, Fz, Mx, My, Mz]`, N and N·m.
    pub fn point_load(
        &mut self,
        case: &str,
        member: u32,
        position: f64,
        force: [f64; 6],
    ) -> &mut Self {
        let [fx, fy, fz, mx, my, mz] = force;
        self.load(
            case,
            "member_point_loads",
            json!({"member": member, "position": position,
                "force": [fx, fy, fz], "moment": [mx, my, mz]}),
        )
    }

    /// Heats a member by `change` kelvin, with `gradient` in K/m along local y and z.
    pub fn temperature_load(
        &mut self,
        case: &str,
        member: u32,
        expansion: f64,
        change: f64,
        gradient: [f64; 2],
    ) -> &mut Self {
        let mut load =
            json!({"member": member, "alpha_per_kelvin": expansion, "delta_t_kelvin": change});
        for (key, value) in ["gradient_y_kelvin_per_m", "gradient_z_kelvin_per_m"]
            .iter()
            .zip(gradient)
        {
            if value != 0.0 {
                load[*key] = json!(value);
            }
        }
        self.load(case, "temperature_loads", load)
    }

    /// Loads a shell with a constant global force per area, N/m².
    pub fn surface_load(&mut self, case: &str, shell: u32, force: [f64; 3]) -> &mut Self {
        self.load(
            case,
            "surface_loads",
            json!({"shell": shell, "force_per_area": force}),
        )
    }

    /// Adds a combination of cases, used by [`Self::static_linear`].
    pub fn combination(&mut self, id: &str, terms: &[(&str, f64)]) -> &mut Self {
        let terms: Vec<_> = terms
            .iter()
            .map(|(case, factor)| json!({"case": case, "factor": factor}))
            .collect();
        self.combinations.push(json!({"id": id, "terms": terms}));
        self
    }

    /// Accepts methods that `capabilities()` marks Experimental, such as buckling.
    pub fn allow_experimental(&mut self) -> &mut Self {
        self.allow_experimental = true;
        self
    }

    fn node_dofs(&self, id: u32) -> Vec<Dof> {
        match self.active.get(&id) {
            Some(dofs) => dofs.iter().map(|i| ALL[*i]).collect(),
            None => self.dofs().to_vec(),
        }
    }

    // Members keep the user's options; the document adapts them to the dimension.
    fn member_document(&self, member: &Value, coordinates: &BTreeMap<u32, [f64; 3]>) -> Value {
        let mut member = member.clone();
        if self.dim == Dim::D2 {
            for key in ["release_i", "release_j"] {
                if let Some(released) = member.get(key).map(|r| r[2].clone()) {
                    member[key] = released;
                }
            }
        } else if member.get("element").is_none() && member.get("orientation").is_none() {
            let end = |i: usize| {
                let id = member["nodes"][i]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok());
                id.and_then(|id| coordinates.get(&id))
            };
            if let (Some(i), Some(j)) = (end(0), end(1)) {
                let [dx, dy, dz] = std::array::from_fn(|k| (j[k] - i[k]).abs());
                let vertical = dx <= 1e-3 * dz && dy <= 1e-3 * dz;
                member["orientation"] = if vertical {
                    json!([1.0, 0.0, 0.0])
                } else {
                    json!([0.0, 0.0, 1.0])
                };
            }
        }
        member
    }

    /// Complete `engine-input/1` document for one entry of `analyses`, such as
    /// `{"method": "linearStatic"}`.
    pub fn document(&self, analysis: Value) -> Value {
        let coordinates: BTreeMap<_, _> = self.nodes.iter().copied().collect();
        let dim = format!("{:?}", self.dim);
        let nodes: Vec<_> = self
            .nodes
            .iter()
            .map(|(id, xyz)| {
                json!({"id": id, "dim": dim, "coordinates": xyz,
                    "dofs": labels(&self.node_dofs(*id))})
            })
            .collect();
        let supports: Vec<_> = self
            .supports
            .iter()
            .enumerate()
            .map(|(i, (node, hold))| {
                let mut held = match hold {
                    Hold::Only(dofs) => dofs.clone(),
                    _ => self.node_dofs(*node),
                };
                if matches!(hold, Hold::Pinned) {
                    held.retain(|dof| TRANSLATIONS.contains(dof));
                }
                json!({"id": format!("s{}", i + 1), "node": node, "restrained": labels(&held)})
            })
            .collect();
        let members: Vec<_> = self
            .members
            .iter()
            .map(|m| self.member_document(m, &coordinates))
            .collect();
        let mut model = json!({"axes": "Z-up", "nodes": nodes, "members": members,
            "sections": self.sections, "laws": self.laws, "supports": supports,
            "masses": self.masses});
        for (key, list) in [
            ("prescribed", &self.prescribed),
            ("diaphragms", &self.diaphragms),
            ("springs", &self.springs),
            ("shells", &self.shells),
        ] {
            if !list.is_empty() {
                model[key] = json!(list);
            }
        }
        let cases: Vec<_> = self
            .cases
            .iter()
            .map(|case| {
                let mut value = json!({"name": case.name, "loads": []});
                for (list, loads) in &case.lists {
                    value[*list] = json!(loads);
                }
                value
            })
            .collect();
        let combinations = if analysis["method"] == "linearStatic" {
            self.combinations.as_slice()
        } else {
            &[]
        };
        let mut options = Map::new();
        if self.allow_experimental {
            options.insert("allow_experimental".into(), json!(true));
        }
        json!({"schema": "engine-input/1", "units": "SI", "model": model, "cases": cases,
            "combinations": combinations, "analyses": [analysis], "options": options})
    }

    /// Runs one entry of `analyses`, with the options of the `engine-input/1` schema.
    /// The other methods are shortcuts for this one.
    pub fn run(&self, analysis: Value) -> Result<Results, AnalysisFault> {
        let document = self.document(analysis).to_string();
        Ok(Results::read(complete(&document)?)?)
    }

    /// Linear static analysis of every case and combination.
    pub fn static_linear(&self) -> Result<Results, AnalysisFault> {
        self.run(json!({"method": "linearStatic"}))
    }

    fn dynamic(&self, mut analysis: Value) -> Result<Results, AnalysisFault> {
        if let Some(source) = &self.mass_source {
            analysis["options"]["mass_source"] = source.clone();
        }
        self.run(analysis)
    }

    /// The first `modes` vibration modes, with participation along X and Y.
    pub fn modal(&self, modes: usize) -> Result<Results, AnalysisFault> {
        self.dynamic(json!({"method": "modal", "options": {"mode_count": modes,
            "mass_kind": "lumped", "directions": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]}}))
    }

    /// Response spectrum analysis: CQC between modes and SRSS between directions.
    pub fn response_spectrum(
        &self,
        modes: usize,
        spectra: &[Spectrum],
    ) -> Result<Results, AnalysisFault> {
        let directions: Vec<_> = spectra
            .iter()
            .map(|s| {
                json!({"direction": s.direction, "spectra": [{"pairs": s.points,
                    "units": "periodSecondsAccelerationMetersPerSecondSquared",
                    "damping": s.damping, "interpolation": "linear",
                    "extrapolation": "error"}]})
            })
            .collect();
        self.dynamic(json!({"method": "responseSpectrum", "options": {
            "mode_count": modes, "mass_kind": "lumped", "directions": directions,
            "modal_combination": "cqc", "directional_combination": "srss",
            "directional_factors": vec![1.0; spectra.len()]}}))
    }

    /// P-Delta with a gravity and a lateral case, each with its factor. The
    /// combination `pDelta` of the results has both together.
    pub fn p_delta(
        &self,
        gravity: (&str, f64),
        lateral: (&str, f64),
    ) -> Result<Results, AnalysisFault> {
        self.run(json!({"method": "pDelta", "options": {
            "gravity": {"case": gravity.0, "factor": gravity.1},
            "lateral": {"case": lateral.0, "factor": lateral.1},
            "tolerance": 1e-8, "max_iterations": 100,
            "displacement_scale": 1.0, "rotation_scale": 1.0}}))
    }

    /// The lowest `modes` factors that make the case buckle.
    /// Needs [`Self::allow_experimental`].
    pub fn buckling(&self, case: (&str, f64), modes: usize) -> Result<Results, AnalysisFault> {
        self.run(json!({"method": "buckling.linear", "options": {
            "mode_count": modes, "reference": {"case": case.0, "factor": case.1}}}))
    }
}
