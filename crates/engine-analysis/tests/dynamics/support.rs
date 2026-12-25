//! Plane frames and chains of masses with known matrices, for the tests of this folder.
use engine_analysis::cuts::Cuts;
use engine_analysis::results::MemberRecovery;
use engine_analysis::static_state::{StaticLoads, StaticState};
use engine_analysis::superposition::ModelParts;
use engine_assembly::{DofMap, ElementContribution, ElementLoad, LinearSystem};
use engine_contracts::{CaseRef, Element, ElementCtx, ElementParams, MassKind, MemberLoad};
use engine_core::{Dim, Dof, EResult, MemberId, NodeId};
use engine_elements_frame::{EulerFrame2D, MomentReleases};
use engine_elements_spring::{LinearSpring, SpringAxes, SpringConnection};
use engine_linalg::ReferenceBackend;
use engine_model::{DofValue, LoadCase, Model, NodalLoad, NodalMass, Node, Support};

pub type System = LinearSystem<ReferenceBackend>;

pub fn go() -> EResult<()> {
    Ok(())
}

#[track_caller]
pub fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} != {expected}, by {:e} > {tolerance:e}",
        (actual - expected).abs()
    );
}

pub fn case(name: &str) -> CaseRef {
    CaseRef(name.into())
}

/// Bars with the loads of each case.
pub struct Built {
    pub system: System,
    bars: Vec<Bar>,
    loads: Vec<(String, usize, MemberLoad)>,
    params: ElementParams,
    cuts: Cuts,
}

impl Built {
    /// Runs `read` with the system and the model without loads.
    pub fn view<T>(&mut self, read: impl FnOnce(&mut System, ModelParts<'_>) -> T) -> T {
        let members = members(&self.bars, &self.params, |_| &[]);
        let parts = ModelParts {
            members: &members,
            surfaces: &[],
            cuts: &self.cuts,
        };
        read(&mut self.system, parts)
    }

    /// Static states of these cases with factor 1, with the same sections.
    pub fn states(&mut self, cases: &[CaseRef]) -> Vec<StaticState> {
        let loads: Vec<_> = cases
            .iter()
            .map(|c| {
                let own = |i: usize| {
                    let mut loads = self.loads.iter();
                    let load = loads.find(|(name, bar, _)| *name == c.0 && *bar == i);
                    load.map_or(&[][..], |(_, _, load)| std::slice::from_ref(load))
                };
                StaticLoads {
                    terms: vec![(c.clone(), 1.0)],
                    members: members(&self.bars, &self.params, own),
                    surfaces: vec![],
                }
            })
            .collect();
        StaticState::solve_with_check(&mut self.system, &loads, &self.cuts, &mut go).unwrap()
    }
}

type Bar = (MemberId, [NodeId; 2], Box<dyn Element>);

fn members<'a>(
    bars: &'a [Bar],
    params: &'a ElementParams,
    loads: impl Fn(usize) -> &'a [MemberLoad],
) -> Vec<MemberRecovery<'a>> {
    let member = |(i, (id, nodes, element)): (usize, &'a Bar)| MemberRecovery {
        id: *id,
        nodes,
        element: element.as_ref(),
        dim: Dim::D2,
        params,
        committed: &[],
        loads: loads(i),
        stations: None,
    };
    bars.iter().enumerate().map(member).collect()
}

/// Model under construction.
pub struct Draft {
    pub model: Model,
    bars: Vec<Bar>,
    loads: Vec<(String, usize, MemberLoad)>,
}

impl Draft {
    pub fn new(points: &[[f64; 2]], cases: &[&str]) -> Self {
        let mut model = Model::new();
        for (i, p) in points.iter().enumerate() {
            let mut node = Node::new(NodeId(i as u32 + 1), Dim::D2, [p[0], p[1], 0.0]);
            node.dofs = vec![Dof::Ux, Dof::Uy, Dof::Rz];
            model.nodes.push(node);
        }
        model.cases = cases
            .iter()
            .map(|name| LoadCase {
                name: (*name).into(),
                loads: vec![],
            })
            .collect();
        Self {
            model,
            bars: vec![],
            loads: vec![],
        }
    }

    pub fn support(&mut self, node: u32, dofs: &[Dof]) {
        self.model.supports.push(Support {
            id: format!("s{}", self.model.supports.len()),
            node: NodeId(node),
            restrained: dofs.to_vec(),
        });
    }

    pub fn mass(&mut self, node: u32, mass: f64) {
        self.model.masses.push(NodalMass {
            id: format!("m{}", self.model.masses.len()),
            node: NodeId(node),
            values: [Dof::Ux, Dof::Uy]
                .map(|dof| DofValue { dof, value: mass })
                .to_vec(),
        });
    }

    pub fn force(&mut self, name: &str, node: u32, dof: Dof, value: f64) {
        let case = self.model.cases.iter_mut().find(|c| c.name == name);
        case.unwrap().loads.push(NodalLoad {
            node: NodeId(node),
            values: vec![DofValue { dof, value }],
        });
    }

    /// `[E, A, I, density]`.
    pub fn beam(&mut self, a: u32, b: u32, [e, area, inertia, rho]: [f64; 4]) {
        let beam = EulerFrame2D::new(e, area, inertia, rho, MomentReleases::default()).unwrap();
        self.add(a, b, Box::new(beam));
    }

    pub fn spring(&mut self, a: u32, b: u32, k: f64) {
        let between = SpringConnection::BetweenNodes;
        let spring = LinearSpring::new(Dim::D2, between, k, &[Dof::Ux], SpringAxes::Global);
        self.add(a, b, Box::new(spring.unwrap()));
    }

    fn add(&mut self, a: u32, b: u32, element: Box<dyn Element>) {
        let id = MemberId(self.bars.len() as u32 + 1);
        self.bars.push((id, [NodeId(a), NodeId(b)], element));
    }

    /// Load of a case on a member, numbered from 1.
    pub fn load(&mut self, name: &str, member: usize, load: MemberLoad) {
        self.loads.push((name.into(), member - 1, load));
    }

    pub fn build(self) -> Built {
        let map = DofMap::new(&self.model.nodes).unwrap();
        let params = ElementParams::default();
        let contributions: Vec<_> = self
            .bars
            .iter()
            .enumerate()
            .map(|(i, (_, nodes, element))| {
                let coords = nodes.map(|n| map.coordinates(n).unwrap());
                let ctx = ElementCtx {
                    dim: Dim::D2,
                    coords: &coords,
                    params: &params,
                };
                let dofs = element.dofs_per_node();
                let location: Vec<_> = nodes
                    .iter()
                    .flat_map(|n| dofs.iter().map(|d| map.global_index(*n, *d).unwrap()))
                    .collect();
                let zero = vec![0.0; location.len()];
                ElementContribution {
                    stiffness: element.respond(&ctx, &zero, &[]).unwrap().tangent,
                    location,
                    mass_lumped: element.mass(&ctx, MassKind::Lumped).unwrap(),
                    mass_consistent: element.mass(&ctx, MassKind::Consistent).unwrap(),
                    geometric: None,
                    loads: self
                        .loads
                        .iter()
                        .filter(|(_, bar, _)| *bar == i)
                        .map(|(name, _, load)| ElementLoad {
                            case: case(name),
                            values: element.load_vector(&ctx, load).unwrap(),
                        })
                        .collect(),
                }
            })
            .collect();
        let system = LinearSystem::from_model(ReferenceBackend, &self.model, &contributions, &[]);
        Built {
            system: system.unwrap(),
            bars: self.bars,
            loads: self.loads,
            params,
            cuts: Cuts::default(),
        }
    }
}

/// Masses along X joined by springs, the first one to the fixed node 1. Case `P` pulls each
/// mass with its force.
pub fn chain(springs: &[f64], masses: &[f64], forces: &[f64]) -> Built {
    let points: Vec<_> = (0..=springs.len()).map(|i| [0.0, i as f64]).collect();
    let mut draft = Draft::new(&points, &["P"]);
    draft.support(1, &[Dof::Ux, Dof::Uy, Dof::Rz]);
    for (i, k) in springs.iter().enumerate() {
        let node = i as u32 + 2;
        draft.support(node, &[Dof::Uy, Dof::Rz]);
        draft.mass(node, masses[i]);
        draft.force("P", node, Dof::Ux, forces[i]);
        draft.spring(node - 1, node, *k);
    }
    draft.build()
}

/// Portal of unequal columns with a loaded beam, masses in its members, and a tip mass.
/// `Q` acts on the beam and a column, and `H` at node 2.
pub fn portal() -> Built {
    let mut draft = Draft::new(
        &[[0.0, 0.0], [0.0, 3.0], [2.5, 3.4], [5.0, 3.0], [5.0, -1.0]],
        &["Q", "H"],
    );
    draft.support(1, &[Dof::Ux, Dof::Uy, Dof::Rz]);
    draft.support(5, &[Dof::Ux, Dof::Uy]);
    let column = [30e9, 0.09, 6.75e-4, 2500.0];
    let beam = [30e9, 0.12, 1.6e-3, 6000.0];
    draft.beam(1, 2, column);
    draft.beam(2, 3, beam);
    draft.beam(3, 4, beam);
    draft.beam(5, 4, column);
    draft.mass(3, 3000.0);
    draft.force("H", 2, Dof::Ux, 1.0);
    draft.load(
        "Q",
        2,
        MemberLoad::Uniform {
            force_per_length: [0.0, -9000.0, 0.0],
            moment_per_length: [0.0; 3],
        },
    );
    draft.load(
        "Q",
        4,
        MemberLoad::Point {
            position: 0.3,
            force: [4000.0, 0.0, 0.0],
            moment: [0.0; 3],
        },
    );
    draft.build()
}

/// Two masses as in [`chain`], with a case for the force on each one: `A` and `B`.
pub fn two_cases(springs: &[f64; 2], masses: &[f64; 2], forces: [f64; 2]) -> Built {
    let mut draft = Draft::new(&[[0.0, 0.0], [0.0, 1.0], [0.0, 2.0]], &["A", "B"]);
    draft.support(1, &[Dof::Ux, Dof::Uy, Dof::Rz]);
    for (i, name) in ["A", "B"].into_iter().enumerate() {
        let node = i as u32 + 2;
        draft.support(node, &[Dof::Uy, Dof::Rz]);
        draft.mass(node, masses[i]);
        draft.force(name, node, Dof::Ux, forces[i]);
        draft.spring(node - 1, node, springs[i]);
    }
    draft.build()
}

/// Simply supported beam of equal bars along X, `[E, A, I, density]`.
pub fn simple_beam(length: f64, bars: usize, section: [f64; 4]) -> Built {
    let step = length / bars as f64;
    let points: Vec<_> = (0..=bars).map(|i| [step * i as f64, 0.0]).collect();
    let mut draft = Draft::new(&points, &["P"]);
    draft.support(1, &[Dof::Ux, Dof::Uy]);
    draft.support(bars as u32 + 1, &[Dof::Uy]);
    for i in 1..=bars as u32 {
        // Some bars go backwards.
        let (a, b) = if i % 3 == 0 { (i + 1, i) } else { (i, i + 1) };
        draft.beam(a, b, section);
    }
    draft.force("P", bars as u32 / 2 + 1, Dof::Uy, -1.0);
    draft.build()
}
