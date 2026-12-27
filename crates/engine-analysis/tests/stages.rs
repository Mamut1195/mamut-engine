//! Construction by stages against solutions by hand and an independent integration in time.
use engine_analysis::cuts::Cuts;
use engine_analysis::results::CaseResults;
use engine_analysis::stages::*;
use engine_analysis::StaticLinear;
use engine_assembly::{
    DofMap, ElementContribution, ElementLoad, LinearSystem, PrescribedDof, RigidLink,
};
use engine_contracts::{CaseRef, Element, ElementCtx, ElementParams, MemberLoad};
use engine_core::math;
use engine_core::{Dim, Dof, MemberId, NodeId};
use engine_elements_frame::{DividedMember, EulerFrame2D, MomentReleases};
use engine_linalg::ReferenceBackend;
use engine_loads::tendon::{self, Friction, Jacking, Path, Piece, Relaxation, Shape};
use engine_model::{DofValue, LoadCase, Model, NodalLoad, Node, Support};

#[path = "stages/lateral.rs"]
mod lateral;
#[path = "stages/second_order.rs"]
mod second_order;
#[path = "stages/springs.rs"]
mod springs;

const E: f64 = 30e9;
const A: f64 = 0.18;
const I: f64 = 0.0054;

/// Identifier, nodes, element, and ageing.
type Member = (MemberId, Vec<NodeId>, Box<dyn Element>, Option<usize>);

/// Frame, most often plane, that a test describes in a few lines.
#[derive(Default)]
struct Frame {
    model: Model,
    members: Vec<Member>,
    loads: Vec<Vec<Vec<MemberLoad>>>,
    ageing: Vec<Ageing>,
    tendons: Vec<Tendon>,
    params: ElementParams,
    links: Vec<RigidLink>,
    second_order: bool,
}

fn element(ends: (bool, bool)) -> Box<dyn Element> {
    let releases = MomentReleases {
        i: ends.0,
        j: ends.1,
    };
    Box::new(EulerFrame2D::new(E, A, I, 0.0, releases).unwrap())
}

impl Frame {
    fn new(nodes: &[[f64; 2]], cases: &[&str]) -> Self {
        let mut frame = Self::default();
        for (i, [x, y]) in nodes.iter().enumerate() {
            let node = Node::new(NodeId(i as u32 + 1), Dim::D2, [*x, *y, 0.0]);
            frame.model.nodes.push(node);
        }
        for case in cases {
            frame.model.cases.push(LoadCase {
                name: (*case).into(),
                loads: vec![],
            });
        }
        frame
    }

    fn support(&mut self, id: &str, node: u32, restrained: &[Dof]) {
        self.model.supports.push(Support {
            id: id.into(),
            node: NodeId(node),
            restrained: restrained.to_vec(),
        });
    }

    /// Member between two nodes, in as many parts as asked for.
    fn member(&mut self, nodes: [u32; 2], parts: usize, ageing: Option<usize>) {
        let id = MemberId(self.members.len() as u32 + 1);
        let mut all = nodes.map(NodeId).to_vec();
        let mut body = element((false, false));
        if parts > 1 {
            let at = |n: u32| {
                let node = self.model.nodes.iter().find(|m| m.id == NodeId(n));
                node.unwrap().coordinates
            };
            for p in DividedMember::joint_coordinates([at(nodes[0]), at(nodes[1])], parts) {
                let id = NodeId(self.model.nodes.len() as u32 + 1);
                self.model.nodes.push(Node::new(id, Dim::D2, p));
                all.push(id);
            }
            let inner = (0..parts).map(|_| element((false, false))).collect();
            body = Box::new(DividedMember::new(body, inner).unwrap());
        }
        self.members.push((id, all, body, ageing));
        self.loads.push(vec![vec![]; self.model.cases.len()]);
    }

    fn uniform(&mut self, case: usize, member: usize, force: [f64; 2]) {
        self.loads[member - 1][case].push(MemberLoad::Uniform {
            force_per_length: [force[0], force[1], 0.0],
            moment_per_length: [0.0; 3],
        });
    }

    fn nodal(&mut self, case: usize, node: u32, dof: Dof, value: f64) {
        self.model.cases[case].loads.push(NodalLoad {
            node: NodeId(node),
            values: vec![DofValue { dof, value }],
        });
    }

    fn parts(&self) -> Vec<Part<'_>> {
        let each = self.members.iter().zip(&self.loads);
        each.map(|((id, nodes, body, ageing), loads)| Part {
            id: *id,
            nodes,
            dim: match body.dofs_per_node().len() {
                6 => Dim::D3,
                _ => Dim::D2,
            },
            params: &self.params,
            body: Body::Member(body.as_ref()),
            loads,
            places: &[],
            ageing: *ageing,
        })
        .collect()
    }

    fn run_with<T>(
        &self,
        stages: &[Stage],
        steps: usize,
        combinations: &[Combination],
        read: impl FnOnce(&Outcome<'_>) -> T,
    ) -> engine_core::EResult<T> {
        let parts = self.parts();
        let job = Job {
            model: &self.model,
            diaphragms: &[],
            links: &self.links,
            edges: &Default::default(),
            parts: &parts,
            ageing: &self.ageing,
            tendons: &self.tendons,
            stages,
            steps,
            second_order: self.second_order,
        };
        run(|| ReferenceBackend, job, combinations, &mut || Ok(())).map(|o| read(&o))
    }

    fn run(&self, stages: &[Stage], steps: usize) -> Vec<CaseResults> {
        let all = |o: &Outcome<'_>| {
            let read = |i| o.stage(i, &Cuts::default()).unwrap().unwrap();
            (0..stages.len()).map(read).collect()
        };
        self.run_with(stages, steps, &[], all).unwrap()
    }

    fn whole(&self) -> Vec<MemberId> {
        self.members.iter().map(|m| m.0).collect()
    }
}

fn ids(list: &[u32]) -> Vec<MemberId> {
    list.iter().map(|i| MemberId(*i)).collect()
}

fn load(case: usize, factor: f64, only_new: bool) -> StageLoad {
    StageLoad {
        case,
        factor,
        only_new,
    }
}

fn close(a: f64, b: f64, relative: f64) {
    assert!((a - b).abs() <= relative * b.abs().max(1e-9), "{a} != {b}");
}

fn moment(case: &CaseResults, member: usize, position: f64) -> f64 {
    force(case, member, position)[5]
}

fn force(case: &CaseResults, member: usize, position: f64) -> [f64; 6] {
    let m = &case
        .members
        .iter()
        .find(|m| m.id.0 == member as u32)
        .unwrap();
    let at = |s: &&engine_analysis::results::StationResult| (s.position - position).abs() < 1e-9;
    m.stations.iter().find(at).unwrap().forces_local
}

fn moved(case: &CaseResults, node: u32) -> [f64; 6] {
    case.nodes
        .iter()
        .find(|n| n.id.0 == node)
        .unwrap()
        .displacements
}

const HOLD: [Dof; 3] = [Dof::Ux, Dof::Uy, Dof::Rz];

/// Beam of two spans, 6 m and 9 m, on three supports.
fn two_spans(cases: &[&str], parts: usize, ageing: Option<usize>) -> Frame {
    let mut f = Frame::new(&[[0.0, 0.0], [6.0, 0.0], [15.0, 0.0]], cases);
    f.support("a", 1, &[Dof::Ux, Dof::Uy]);
    f.support("b", 2, &[Dof::Uy]);
    f.support("c", 3, &[Dof::Uy]);
    f.member([1, 2], parts, ageing);
    f.member([2, 3], parts, ageing);
    f
}

fn creep(coefficient: Option<f64>) -> Ageing {
    Ageing {
        modulus: Some(Curve::Exponential {
            rate: 0.1,
            reference: 28.0,
            power: 0.5,
        }),
        creep: Some(Creep::Terms(vec![CreepTerm {
            factor: 5.0,
            shift: 0.1,
            power: 0.2,
            growth: Growth {
                delay: 400.0,
                power: 1.0,
                exponent: 0.3,
            },
        }])),
        shrinkage: None,
        coefficient,
    }
}

/// The compliance of [`creep`] by the modulus of the model, written apart.
fn compliance(t: f64, s: f64) -> f64 {
    let modulus = math::exp(0.1 * (1.0 - math::sqrt(28.0 / s)));
    let grown = math::powf((t - s) / (400.0 + t - s), 0.3);
    1.0 / modulus + 5.0 / (0.1 + math::powf(s, 0.2)) * grown
}

#[test]
fn one_stage_is_the_static_solution() {
    let mut f = Frame::new(
        &[[0.0, 0.0], [1.0, 4.0], [7.0, 5.0], [8.0, -1.0]],
        &["q", "t"],
    );
    f.support("a", 1, &HOLD);
    f.support("d", 4, &[Dof::Ux, Dof::Uy]);
    for (n, parts) in [([1, 2], 1), ([2, 3], 4), ([4, 3], 1)] {
        f.member(n, parts, None);
    }
    f.uniform(0, 2, [3e3, -20e3]);
    f.nodal(0, 2, Dof::Ux, 15e3);
    f.loads[1][0].push(MemberLoad::Point {
        position: 0.3,
        force: [0.0, -9e3, 0.0],
        moment: [0.0, 0.0, 4e3],
    });
    for m in 0..2 {
        f.loads[m][1].push(MemberLoad::InitialStrain {
            axial: 2e-4,
            curvature: [0.0, 3e-4],
        });
    }
    let settled = PrescribedDof {
        node: NodeId(4),
        dof: Dof::Uy,
        value: -0.004,
    };
    let mut contributions = Vec::new();
    let map = DofMap::new(&f.model.nodes).unwrap();
    for ((_, nodes, body, _), loads) in f.members.iter().zip(&f.loads) {
        let coords: Vec<_> = nodes.iter().map(|n| map.coordinates(*n).unwrap()).collect();
        let ctx = ElementCtx {
            dim: Dim::D2,
            coords: &coords,
            params: &f.params,
        };
        let place = |n: &NodeId| HOLD.map(|d| map.global_index(*n, d).unwrap());
        let location: Vec<_> = nodes.iter().flat_map(place).collect();
        // Both cases together, as in the stage.
        let all = loads[0].iter().chain(&loads[1]).map(|l| ElementLoad {
            case: CaseRef("q".into()),
            values: body.load_vector(&ctx, l).unwrap(),
        });
        contributions.push(ElementContribution {
            stiffness: body
                .respond(&ctx, &vec![0.0; location.len()], &[])
                .unwrap()
                .tangent,
            location,
            mass_lumped: None,
            mass_consistent: None,
            geometric: None,
            loads: all.collect(),
        });
    }
    let mut system =
        LinearSystem::from_model(ReferenceBackend, &f.model, &contributions, &[settled]).unwrap();
    let whole = StaticLinear::run(&mut system, &[(CaseRef("q".into()), 1.0)]).unwrap();
    let stage = Stage {
        id: "all".into(),
        add: f.whole(),
        loads: vec![load(0, 1.0, false), load(1, 1.0, true)],
        settlements: vec![settled],
        ..Stage::default()
    };
    let found = &f.run(&[stage], 1)[0];
    let expected = &whole.cases[0];
    let largest = expected
        .global_displacements
        .iter()
        .fold(0.0, |m: f64, u| m.max(u.abs()));
    for (i, u) in expected.global_displacements.iter().enumerate() {
        let (node, dof) = map.label(engine_core::DofIndex(i as u32)).unwrap();
        assert!((moved(found, node.0)[dof.index()] - u).abs() < 1e-11 * largest);
    }
    for r in &expected.reactions {
        let node = found.nodes.iter().find(|n| n.id == r.node).unwrap();
        close(node.reactions[r.dof.index()], r.value, 1e-9);
    }
}

#[test]
fn a_column_grows_floor_by_floor() {
    // Own weight w of each piece plus a load on its top; every floor is levelled.
    let mut f = Frame::new(&[[0.0, 0.0], [0.0, 3.0], [0.0, 7.0], [0.0, 12.0]], &["w"]);
    f.support("base", 1, &HOLD);
    let tops = [50e3, 80e3, 20e3];
    for i in 1..=3 {
        f.member([i, i + 1], 1, None);
        f.uniform(0, i as usize, [0.0, -4e3]);
        f.nodal(0, i + 1, Dof::Uy, -tops[i as usize - 1]);
    }
    let stages: Vec<_> = (1..=3)
        .map(|i| Stage {
            id: format!("floor {i}"),
            time: f64::from(i),
            add: ids(&[i]),
            loads: vec![load(0, 1.0, true)],
            ..Stage::default()
        })
        .collect();
    let lengths = [3.0, 4.0, 5.0];
    let (cases, levels) = f
        .run_with(&stages, 1, &[], |o| {
            let columns = [2, 3, 4].map(NodeId).to_vec();
            let levels = shortening(o, &[columns], 0, 2).unwrap();
            (o.stage(2, &Cuts::default()).unwrap().unwrap(), levels)
        })
        .unwrap();
    // Each piece shortens by what is above it since it was built.
    let above = |piece: usize, from: usize| -> f64 {
        (from..3)
            .filter(|s| *s >= piece)
            .map(|s| {
                let own = if s == piece { 0.5 } else { 1.0 };
                (tops[s] + own * 4e3 * lengths[s]) * lengths[piece] / (E * A)
            })
            .sum()
    };
    for (top, level) in levels[0].iter().enumerate() {
        let expected: f64 = (0..=top).map(|p| above(p, top)).sum();
        close(-moved(&cases, top as u32 + 2)[1], expected, 1e-10);
        close(level.raised, expected, 1e-10);
    }
    // The first floor had gone down by its own stage when the second one was levelled.
    let first = (tops[0] + 0.5 * 4e3 * 3.0) * 3.0 / (E * A);
    close(levels[0][1].before, first, 1e-10);
    // Raised pieces of these lengths end at the design levels: shortening is elastic.
    let mut level = 0.0;
    for piece in 0..3 {
        level += lengths[piece] + levels[0][piece].longer - above(piece, piece);
    }
    close(level, 12.0, 1e-13);
}

#[test]
fn a_continuous_beam_built_span_by_span_keeps_its_history() {
    let mut f = two_spans(&["q"], 1, None);
    let q = [12e3, 7e3];
    f.uniform(0, 1, [0.0, -q[0]]);
    f.uniform(0, 2, [0.0, -q[1]]);
    let stage = |i: u32| Stage {
        id: format!("span {i}"),
        add: ids(&[i]),
        add_supports: if i == 2 { vec!["c".into()] } else { vec![] },
        placement: Placement::Deformed,
        loads: vec![load(0, 1.0, true)],
        ..Stage::default()
    };
    let cases = f.run(&[stage(1), stage(2)], 1);
    close(moment(&cases[0], 1, 0.5), q[0] * 36.0 / 8.0, 1e-10);
    // Only the load of the second span meets a continuous beam: three moments.
    let over = -q[1] * 729.0 / (8.0 * 15.0);
    close(moment(&cases[1], 1, 1.0), over, 1e-9);
    close(
        moment(&cases[1], 1, 0.5),
        q[0] * 36.0 / 8.0 + over / 2.0,
        1e-9,
    );
    close(
        moment(&cases[1], 2, 0.5),
        q[1] * 81.0 / 8.0 + over / 2.0,
        1e-9,
    );
}

#[test]
fn a_new_piece_follows_the_slope_of_the_one_before() {
    // A cantilever of 4 m bends and then goes on 3 m more without load.
    let mut f = Frame::new(&[[0.0, 0.0], [4.0, 0.0], [7.0, 0.0]], &["p"]);
    f.support("a", 1, &HOLD);
    f.member([1, 2], 1, None);
    f.member([2, 3], 1, None);
    f.nodal(0, 2, Dof::Uy, -30e3);
    let mut stages = vec![
        Stage {
            add: ids(&[1]),
            loads: vec![load(0, 1.0, false)],
            ..Stage::default()
        },
        Stage {
            add: ids(&[2]),
            placement: Placement::Deformed,
            ..Stage::default()
        },
    ];
    let case = &f.run(&stages, 1)[1];
    let (down, turn) = (30e3 * 64.0 / (3.0 * E * I), 30e3 * 16.0 / (2.0 * E * I));
    close(moved(case, 3)[1], -down - 3.0 * turn, 1e-9);
    assert!(moment(case, 2, 0.0).abs() < 1e-3);
    stages[1].placement = Placement::Design;
    let case = &f.run(&stages, 1)[1];
    assert!(moved(case, 3)[1].abs() < 1e-15 && moment(case, 2, 0.0).abs() < 1e-3);
}

#[test]
fn removing_a_support_or_a_bar_loads_the_rest_with_its_force() {
    let mut f = Frame::new(
        &[[0.0, 0.0], [5.0, 0.0], [14.0, 0.0], [5.0, -3.0]],
        &["q", "r"],
    );
    f.support("a", 1, &HOLD);
    f.support("c", 3, &[Dof::Uy]);
    f.support("prop", 4, &HOLD);
    f.member([1, 2], 1, None);
    f.member([2, 3], 1, None);
    f.member([4, 2], 1, None);
    f.uniform(0, 1, [0.0, -10e3]);
    f.uniform(0, 2, [0.0, -4e3]);
    let build = |remove: bool| {
        vec![
            Stage {
                add: ids(&[1, 2, 3]),
                loads: vec![load(0, 1.0, false)],
                ..Stage::default()
            },
            Stage {
                remove: if remove { ids(&[3]) } else { vec![] },
                remove_supports: if remove { vec![] } else { vec!["prop".into()] },
                ..Stage::default()
            },
        ]
    };
    // Without the prop from the start: the structure is linear, so the end is the same.
    let mut free = Frame::new(&[[0.0, 0.0], [5.0, 0.0], [14.0, 0.0]], &["q"]);
    free.support("a", 1, &HOLD);
    free.support("c", 3, &[Dof::Uy]);
    free.member([1, 2], 1, None);
    free.member([2, 3], 1, None);
    free.uniform(0, 1, [0.0, -10e3]);
    free.uniform(0, 2, [0.0, -4e3]);
    let alone = Stage {
        add: ids(&[1, 2]),
        loads: vec![load(0, 1.0, false)],
        ..Stage::default()
    };
    let expected = &free.run(&[alone], 1)[0];
    for remove in [true, false] {
        let cases = f.run(&build(remove), 1);
        assert!(force(&cases[0], 3, 0.0)[0] < -10e3);
        close(moment(&cases[1], 1, 0.0), moment(expected, 1, 0.0), 1e-9);
        close(moved(&cases[1], 2)[1], moved(expected, 2)[1], 1e-9);
        assert_eq!(cases[1].members.len(), if remove { 2 } else { 3 });
    }
}

#[test]
fn uniform_creep_keeps_forces_and_relaxes_imposed_movements() {
    let run = |steps: usize| {
        let mut f = two_spans(&["q"], 1, Some(0));
        f.ageing = vec![creep(None)];
        f.uniform(0, 1, [0.0, -12e3]);
        let first = Stage {
            time: 10.0,
            add: f.whole(),
            age: Some(10.0),
            loads: vec![load(0, 1.0, false)],
            ..Stage::default()
        };
        let mut settle = first.clone();
        settle.loads.clear();
        settle.settlements = vec![PrescribedDof {
            node: NodeId(2),
            dof: Dof::Uy,
            value: -0.01,
        }];
        let last = Stage {
            time: 3000.0,
            ..Stage::default()
        };
        [
            f.run(&[first, last.clone()], steps),
            f.run(&[settle, last], steps),
        ]
    };
    let [dead, settled] = run(60);
    close(moment(&dead[1], 1, 1.0), moment(&dead[0], 1, 1.0), 1e-10);
    let grown = compliance(3000.0, 10.0) / compliance(10.0, 10.0);
    close(moved(&dead[1], 1)[5] / moved(&dead[0], 1)[5], grown, 1e-9);
    // Relaxation of a constant strain, by the same integral equation on a fine grid of its own.
    let relaxed = |n: usize| {
        let mut times = vec![10.0];
        times.extend((0..=n).map(|i| {
            10.0 + math::powf(
                10.0,
                -4.0 + (4.0 + math::log10(2990.0)) * i as f64 / n as f64,
            )
        }));
        let mut stress = vec![1.0 / compliance(10.0, 10.0)];
        for i in 1..times.len() {
            // Middle of each past interval for its change of stress.
            let mut strain = 1.0 - stress[0] * compliance(times[i], 10.0);
            for j in 1..i {
                let middle = (times[j] + times[j - 1]) / 2.0;
                strain -= stress[j] * compliance(times[i], middle);
            }
            let middle = (times[i] + times[i - 1]) / 2.0;
            stress.push(strain / compliance(times[i], middle));
        }
        stress.iter().sum::<f64>()
    };
    let exact = relaxed(1500);
    close(relaxed(750), exact, 2e-4);
    let first = compliance(10.0, 10.0);
    let found = moment(&settled[1], 1, 1.0) / moment(&settled[0], 1, 1.0);
    close(found, exact * first, 3e-3);
    // The default number of steps of the interfaces.
    let coarse = &run(20)[1];
    let found = moment(&coarse[1], 1, 1.0) / moment(&coarse[0], 1, 1.0);
    close(found, exact * first, 1e-2);
}

#[test]
fn two_simple_spans_made_continuous_creep_toward_the_continuous_beam() {
    // Precast spans joined later: a hinge that closes is a third short member with its supports.
    let mut f = Frame::new(&[[0.0, 0.0], [6.0, 0.0], [15.0, 0.0]], &["q"]);
    f.support("a", 1, &[Dof::Ux, Dof::Uy]);
    f.support("b", 2, &[Dof::Uy]);
    f.support("lock", 2, &[Dof::Rz]);
    f.support("c", 3, &[Dof::Uy]);
    f.member([1, 2], 1, Some(0));
    f.member([2, 3], 1, Some(0));
    f.ageing = vec![creep(Some(0.8))];
    f.uniform(0, 1, [0.0, -12e3]);
    f.uniform(0, 2, [0.0, -5e3]);
    // Both spans start fixed at the support, which then lets go: the moment that was there
    // jumps to its elastic value, and creep changes nothing more. Holding it again later and
    // moving the end gives the classical formula of a change of system.
    let stages = [
        Stage {
            time: 7.0,
            add: f.whole(),
            age: Some(7.0),
            add_supports: vec![],
            remove_supports: vec!["lock".into()],
            loads: vec![load(0, 1.0, false)],
            ..Stage::default()
        },
        Stage {
            time: 60.0,
            add_supports: vec![],
            ..Stage::default()
        },
        Stage {
            time: 9000.0,
            ..Stage::default()
        },
    ];
    let cases = f.run(&stages, 1);
    let elastic = -(12e3 * 216.0 + 5e3 * 729.0) / (8.0 * 15.0);
    close(moment(&cases[2], 1, 1.0), elastic, 1e-9);
    // One span of a cantilever that receives a prop when it has already bent: the reaction of
    // the prop is that of the elastic propped beam by Δφ / (1/m + χ φ).
    let mut g = Frame::new(&[[0.0, 0.0], [6.0, 0.0]], &["q"]);
    g.support("a", 1, &HOLD);
    g.support("prop", 2, &[Dof::Uy]);
    g.member([1, 2], 1, Some(0));
    g.uniform(0, 1, [0.0, -12e3]);
    g.ageing = vec![creep(Some(0.8))];
    let stages = [
        Stage {
            time: 107.0,
            add: g.whole(),
            age: Some(7.0),
            loads: vec![load(0, 1.0, false)],
            ..Stage::default()
        },
        Stage {
            time: 160.0,
            add_supports: vec!["prop".into()],
            ..Stage::default()
        },
        Stage {
            time: 9100.0,
            ..Stage::default()
        },
    ];
    let cases = g.run(&stages, 1);
    let crept = compliance(9000.0, 7.0) - compliance(60.0, 7.0);
    let modulus = math::exp(0.1 * (1.0 - math::sqrt(28.0 / 60.0)));
    let soft = 1.0 / modulus + 0.8 * (compliance(9000.0, 60.0) - 1.0 / modulus);
    let reaction = 3.0 / 8.0 * 12e3 * 6.0 * crept / soft;
    let node = cases[2].nodes.iter().find(|n| n.id.0 == 2).unwrap();
    close(node.reactions[1], reaction, 1e-9);
    assert!(cases[1].nodes[1].reactions[1].abs() < 1e-6);
}

#[test]
fn restrained_shrinkage_and_creep_give_the_stress_of_the_formula() {
    let mut f = Frame::new(&[[0.0, 0.0], [5.0, 0.0], [8.0, 0.0]], &["q"]);
    f.support("a", 1, &HOLD);
    f.support("b", 3, &HOLD);
    f.member([1, 2], 1, Some(0));
    f.member([2, 3], 1, None);
    let mut ageing = creep(Some(0.7));
    ageing.shrinkage = Some(Curve::Growth {
        final_value: -4e-4,
        start: 3.0,
        growth: Growth {
            delay: 35.0,
            power: 1.0,
            exponent: 1.0,
        },
    });
    f.ageing = vec![ageing];
    let first = Stage {
        time: 3.0,
        add: f.whole(),
        age: Some(3.0),
        ..Stage::default()
    };
    let last = Stage {
        time: 500.0,
        ..Stage::default()
    };
    let case = &f.run(&[first, last], 1)[1];
    let strain = 4e-4 * 497.0 / 532.0;
    let first = math::exp(0.1 * (1.0 - math::sqrt(28.0 / 3.0)));
    let soft = 1.0 / first + 0.7 * (compliance(500.0, 3.0) - 1.0 / first);
    let axial = strain * 5.0 * E * A / (5.0 * soft + 3.0);
    close(force(case, 1, 0.5)[0], axial, 1e-9);
    close(moved(case, 2)[0], -axial * 3.0 / (E * A), 1e-9);
}

/// Tendon of a path over the whole beam from x = 0, cut at the members.
fn tendon(path: &Path, spans: &[(u32, f64, f64)], force: impl Fn(usize) -> f64) -> Tendon {
    let cuts: Vec<_> = spans.iter().map(|s| s.2).collect();
    let chords = path.chords(64, &cuts).unwrap();
    let segments = chords.iter().enumerate().map(|(i, c)| {
        let middle = (c.ends[0][0] + c.ends[1][0]) / 2.0;
        let host = spans.iter().find(|s| s.1 < middle && middle < s.2).unwrap();
        Segment {
            part: MemberId(host.0),
            ends: c.ends,
            force: force(i),
        }
    });
    Tendon {
        id: "t".into(),
        segments: segments.collect(),
        area: 1e-3,
        modulus: 195e9,
        bonded: true,
        pretensioned: false,
        relaxation: None,
    }
}

#[test]
fn a_parabola_balances_its_load_and_two_spans_have_the_secondary_moment_of_the_forces() {
    // A flat tendon, so that its horizontal force is the whole one.
    // Local y of a horizontal member is up: positive offsets are over the axis.
    let mut f = two_spans(&["q"], 4, None);
    let piece = |to, end, middle| Piece {
        to,
        offset: [end, 0.0],
        shape: Shape::Parabola {
            middle: [middle, 0.0],
        },
    };
    let path = Path {
        start: [0.0, 0.0],
        pieces: vec![piece(6.0, 0.015, -0.01), piece(15.0, 0.0, -0.02)],
    };
    let p = 900e3;
    f.tendons = vec![tendon(&path, &[(1, 0.0, 6.0), (2, 6.0, 15.0)], |_| p)];
    let stage = Stage {
        add: f.whole(),
        tendons: vec![0],
        ..Stage::default()
    };
    let secondary = Combination {
        id: "secondary".into(),
        stage: 0,
        factor: 0.0,
        prestress_factor: 1.0,
        loads: vec![],
        primary: false,
    };
    let list = [secondary];
    let (case, second) = f
        .run_with(&[stage], 1, &list, |o| {
            let all = o.combinations(&list, &Cuts::default()).unwrap();
            (o.stage(0, &Cuts::default()).unwrap().unwrap(), all)
        })
        .unwrap();
    // Forces: ∫ (P e + X x/L) x/L over both spans is zero, with e of both parabolas.
    // ∫ e x/L dx = L (e_support / 3 + s / 3), with the sag s from the chord at mid-span.
    let area = |l: f64, middle: f64| l * (0.015 / 3.0 + (middle - 0.0075) / 3.0);
    let x = -p * (area(6.0, -0.01) + area(9.0, -0.02)) / (15.0 / 3.0);
    close(moment(&second[0], 1, 1.0), x, 1e-3);
    close(moment(&second[0], 1, 0.25), x / 4.0, 1e-3);
    close(moment(&second[0], 2, 0.5), x / 2.0, 1e-3);
    close(moment(&case, 2, 0.5), x / 2.0 - p * 0.02, 1e-3);
    close(force(&case, 2, 0.5)[0], -p, 1e-3);
    // One span with a load of 8 P sag / L²: no bending, and the axial force of the tendon.
    let mut g = Frame::new(&[[0.0, 0.0], [10.0, 0.0]], &["q"]);
    g.support("a", 1, &[Dof::Ux, Dof::Uy]);
    g.support("b", 2, &[Dof::Uy]);
    g.member([1, 2], 4, None);
    let path = Path {
        start: [0.0, 0.0],
        pieces: vec![piece(10.0, 0.0, -0.025)],
    };
    g.tendons = vec![tendon(&path, &[(1, 0.0, 10.0)], |_| p)];
    g.uniform(0, 1, [0.0, -8.0 * p * 0.025 / 100.0]);
    let stage = Stage {
        add: g.whole(),
        tendons: vec![0],
        loads: vec![load(0, 1.0, false)],
        ..Stage::default()
    };
    let case = &g.run(&[stage], 1)[0];
    let largest = p * 0.025;
    assert!(moment(case, 1, 0.5).abs() < 5e-4 * largest);
    assert!(moment(case, 1, 0.25).abs() < 5e-4 * largest);
}

#[test]
fn a_tendon_loses_force_with_the_strain_of_its_beam() {
    let mut f = Frame::new(&[[0.0, 0.0], [10.0, 0.0]], &["pull"]);
    f.support("a", 1, &[Dof::Ux, Dof::Uy]);
    f.support("b", 2, &[Dof::Uy]);
    f.member([1, 2], 1, Some(0));
    f.nodal(0, 2, Dof::Ux, 200e3);
    let mut ageing = creep(Some(0.8));
    ageing.modulus = None;
    ageing.shrinkage = Some(Curve::Table(vec![[28.0, 0.0], [5000.0, -3e-4]]));
    f.ageing = vec![ageing];
    let line = |offset: f64| Path {
        start: [offset, 0.0],
        pieces: vec![Piece {
            to: 10.0,
            offset: [offset, 0.0],
            shape: Shape::Line,
        }],
    };
    let e = -0.2;
    let p = 1.2e6;
    let mut t = tendon(&line(e), &[(1, 0.0, 10.0)], |_| p);
    let stiffness = t.area * t.modulus;
    let flexible = 1.0 / (E * A) + e * e / (E * I);
    let build = |loads: Vec<StageLoad>| {
        vec![
            Stage {
                time: 28.0,
                add: ids(&[1]),
                age: Some(28.0),
                tendons: vec![0],
                ..Stage::default()
            },
            Stage {
                time: 28.0,
                loads,
                ..Stage::default()
            },
            Stage {
                time: 5000.0,
                ..Stage::default()
            },
        ]
    };
    let forces = |f: &Frame, stages: &[Stage]| {
        f.run_with(stages, 1, &[], |o| {
            [0, 1, 2].map(|i| o.stages[i].tendon(0).unwrap().to_vec())
        })
        .unwrap()
    };
    for (pretensioned, bonded) in [(false, true), (true, true), (true, false)] {
        (t.pretensioned, t.bonded) = (pretensioned, bonded);
        f.tendons = vec![t.clone()];
        let found = forces(&f, &build(vec![load(0, 1.0, false)]));
        let first = if pretensioned {
            p / (1.0 + stiffness * flexible)
        } else {
            p
        };
        close(found[0][9], first, 1e-6);
        // A pull on the axis stretches the tendon as the axis.
        let pulled = 200e3 / (E * A) / (1.0 / stiffness + flexible);
        close(found[1][9], first + pulled, 1e-6);
        // Creep and shrinkage with the age-adjusted modulus, by equilibrium of the section.
        let phi = compliance(5000.0, 28.0) - 1.0;
        let creep = phi * (found[1][9] * flexible - 200e3 / (E * A));
        let lost = (creep + 3e-4) / (1.0 / stiffness + (1.0 + 0.8 * phi) * flexible);
        close(found[2][9], found[1][9] - lost, 1e-6);
    }
    // At constant strain, relaxation alone.
    let relaxation = Relaxation::Table {
        reference: 1860e6,
        ratios: vec![0.5, 0.8],
        times: vec![0.0, 100.0, 10000.0],
        values: vec![vec![0.0, 0.005, 0.01], vec![0.0, 0.04, 0.08]],
    };
    f.ageing.clear();
    f.members[0].3 = None;
    t.relaxation = Some(relaxation.clone());
    f.tendons = vec![t.clone()];
    f.nodal(0, 2, Dof::Ux, 0.0);
    let held = t.modulus * t.area * flexible;
    let found = forces(&f, &build(vec![]));
    let near = found[0][9] * relaxation.lost(found[0][9] / t.area, 4972.0).unwrap();
    close(found[0][9] - found[2][9], near / (1.0 + held), 1e-6);
}

#[test]
fn friction_and_slip_of_an_anchorage() {
    // A straight tendon with friction only by length has a solution by hand.
    let path = Path {
        start: [0.0, 0.0],
        pieces: vec![Piece {
            to: 60.0,
            offset: [0.0, 0.0],
            shape: Shape::Line,
        }],
    };
    let chords = path.chords(600, &[]).unwrap();
    let (k, stiffness, pull) = (0.004, 150e6, 1e6);
    let steel = Friction {
        curvature: 0.2,
        wobble: k,
        stiffness,
    };
    let from = |end, slip| Jacking {
        end,
        force: pull,
        slip,
    };
    let start = tendon::End::Start;
    let one = tendon::stress(&chords, &steel, &[from(start, 0.004)]).unwrap();
    close(
        one.elongation,
        pull * (1.0 - math::exp(-60.0 * k)) / (k * stiffness),
        1e-6,
    );
    // The slip loses P₀ (1 − e^{−kz})² / k over its length z.
    let z = -math::ln(1.0 - math::sqrt(0.004 * k * stiffness / pull)) / k;
    close(one.forces[0][0], pull * math::exp(-2.0 * k * z), 1e-5);
    close(one.forces[599][1], pull * math::exp(-60.0 * k), 1e-12);
    // From both ends without slip, the least force is in the middle.
    let both = [from(start, 0.0), from(tendon::End::Finish, 0.0)];
    let two = tendon::stress(&chords, &steel, &both).unwrap();
    close(two.forces[299][1], pull * math::exp(-30.0 * k), 1e-12);
    // A long slip moves the whole tendon: the friction turns round everywhere.
    let long = tendon::stress(&chords, &steel, &[from(start, 0.2)]).unwrap();
    let ratio = long.forces[599][1] / long.forces[0][0];
    close(ratio, math::exp(60.0 * k), 1e-12);
    let left: f64 = long
        .forces
        .iter()
        .map(|f| (f[0] + f[1]) / 2.0 * 0.1 / stiffness)
        .sum();
    close(one.elongation - left, 0.2, 1e-9);
    // A parabola turns by the change of its slope.
    let path = Path {
        start: [0.0, 0.3],
        pieces: vec![Piece {
            to: 20.0,
            offset: [0.0, 0.1],
            shape: Shape::Parabola {
                middle: [0.0, -0.4],
            },
        }],
    };
    let chords = path.chords(7, &[3.3]).unwrap();
    assert_eq!(chords.len(), 8);
    let slope = |s: f64| math::atan2(s, 1.0);
    let turned = slope((-0.2 + 2.4) / 20.0) - slope((-0.2 - 2.4) / 20.0);
    close(chords[7].turned[1], turned, 1e-12);
}

#[test]
fn a_combination_adds_loads_that_do_not_stay() {
    let mut f = two_spans(&["dead", "live"], 1, None);
    f.uniform(0, 1, [0.0, -12e3]);
    f.uniform(1, 2, [0.0, -5e3]);
    let stage = |id: &str, loads| Stage {
        id: id.into(),
        loads,
        ..Stage::default()
    };
    let mut first = stage("dead", vec![load(0, 1.0, false)]);
    first.add = f.whole();
    let combination = Combination {
        id: "u".into(),
        stage: 0,
        factor: 1.2,
        prestress_factor: 1.0,
        loads: vec![(1, 1.6)],
        primary: true,
    };
    let list = [combination];
    let stages = [first, stage("after", vec![])];
    let read = |o: &Outcome<'_>| {
        let change = o.change(1, &Cuts::default()).unwrap().unwrap();
        (o.combinations(&list, &Cuts::default()).unwrap(), change)
    };
    let (found, change) = f.run_with(&stages, 1, &list, read).unwrap();
    let expected = -(1.2 * 12e3 * 216.0 + 1.6 * 5e3 * 729.0) / (8.0 * 15.0);
    close(moment(&found[0], 1, 1.0), expected, 1e-9);
    assert!(moment(&change, 1, 0.5).abs() < 1e-6);
}

#[test]
fn mistakes_say_what_to_change() {
    let f = two_spans(&["q"], 1, None);
    let fails = |stages: &[Stage], text: &str| {
        let error = f.run_with(stages, 1, &[], |_| ()).unwrap_err();
        assert!(error.message.contains(text), "{}", error.message);
    };
    let both = Stage {
        id: "one".into(),
        add: ids(&[1, 2]),
        ..Stage::default()
    };
    fails(&[both.clone(), both.clone()], "appears twice");
    let mut empty = both.clone();
    empty.loads = vec![load(0, 1.0, false)];
    fails(&[empty], "loads nothing");
    let mut part = both.clone();
    part.add = ids(&[1]);
    fails(&[part], "no stage builds this part");
    let mut loose = both;
    loose.remove_supports = vec!["a".into(), "b".into()];
    fails(&[loose], "Stage one");
}
