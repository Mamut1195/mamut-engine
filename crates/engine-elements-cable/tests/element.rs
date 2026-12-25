//! The elements inside the Newton method of the engine, next to a frame.
use engine_analysis::newton::{NewtonElement, NewtonOptions, NewtonSystem, StaticNewton};
use engine_assembly::LinearSystem;
use engine_contracts::{CaseRef, Element, ElementCtx, ElementParams, MassKind, MemberLoad, Status};
use engine_core::{Dim, Dof, DofIndex, NodeId};
use engine_elements_cable::bar::Bar;
use engine_elements_cable::catenary::Cable;
use engine_elements_cable::element::{BarElement, CableElement};
use engine_elements_cable::equilibrium::{follow_loads, Newton};
use engine_elements_cable::network::{Member, Network, Node, Part};
use engine_linalg::ReferenceBackend;
use engine_model::{DofValue, LoadCase, Model, NodalLoad, Support};

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} vs {expected}, off by {:e}",
        (actual - expected).abs()
    );
}

#[test]
fn newton_of_the_engine_and_of_this_crate_agree() {
    let points = [
        [0.0, 0.0, 0.0],
        [40.0, 5.0, 0.0],
        [-20.0, 30.0, 0.0],
        [-22.0, -33.0, 0.0],
        [0.0, 0.0, 50.0],
    ];
    let guy = Cable::new(63.9, 3e7, [0.0, 0.0, -20.0]).unwrap();
    let guys = [
        (1, guy),
        (2, Cable::new(61.4, 3e7, guy.load()).unwrap()),
        (3, Cable::new(63.5, 3e7, guy.load()).unwrap()),
    ];
    let mast = Bar::new(50.0, 1e9).unwrap();
    let load = [25e3, -8e3, -40e3];

    let mut nodes: Vec<Node> = points.iter().map(|p| Node::support(*p)).collect();
    nodes[4] = Node {
        variable_load: load,
        ..Node::free(points[4])
    };
    let mut members = vec![Member::new([0, 4], Part::Bar(mast))];
    members.extend(
        guys.iter()
            .map(|(i, c)| Member::new([*i, 4], Part::Cable(*c))),
    );
    let net = Network::new(nodes, members).unwrap();
    let own = follow_loads(
        &net,
        &mut ReferenceBackend,
        &[0.0; 3],
        &[1.0],
        &Newton::default(),
    )
    .unwrap();

    let dofs = [Dof::Ux, Dof::Uy, Dof::Uz];
    let mut model = Model::new();
    for (i, p) in points.iter().enumerate() {
        let id = NodeId(i as u32 + 1);
        let mut node = engine_model::Node::new(id, Dim::D3, *p);
        node.dofs = dofs.to_vec();
        model.nodes.push(node);
        if i < 4 {
            model.supports.push(Support {
                id: format!("S{i}"),
                node: id,
                restrained: dofs.to_vec(),
            });
        }
    }
    let values = dofs
        .iter()
        .zip(load)
        .map(|(&dof, value)| DofValue { dof, value })
        .collect();
    model.cases.push(LoadCase {
        name: "P".into(),
        loads: vec![NodalLoad {
            node: NodeId(5),
            values,
        }],
    });
    let params = ElementParams::default();
    let join = |i: usize, element: Box<dyn Element>| {
        let coords = [points[i], points[4]];
        let ctx = ElementCtx {
            dim: Dim::D3,
            coords: &coords,
            params: &params,
        };
        let location = [i, 4]
            .into_iter()
            .flat_map(|n| (0..3).map(move |a| DofIndex((3 * n + a) as u32)));
        NewtonElement::new(element, location.collect(), &ctx).unwrap()
    };
    let mut elements = vec![join(
        0,
        Box::new(BarElement::new(Dim::D3, mast, 0.0).unwrap()),
    )];
    for (i, cable) in guys {
        elements.push(join(
            i,
            Box::new(CableElement::new(Dim::D3, cable, 0.0).unwrap()),
        ));
    }
    let linear = LinearSystem::from_model(ReferenceBackend, &model, &[], &[]).unwrap();
    let mut system = NewtonSystem::new(linear, elements).unwrap();
    let options = NewtonOptions {
        force_tolerance: Some(1e-6),
        ..NewtonOptions::default()
    };
    let result =
        StaticNewton::run(&mut system, &CaseRef("P".into()), &[0.5, 1.0], options).unwrap();
    assert_eq!(result.status, Status::Completed);
    for (a, b) in result
        .free_displacements
        .iter()
        .zip(&own.points[0].displacements)
    {
        close(*a, *b, 1e-9);
    }
}

#[test]
fn span_loads_change_the_curve_and_keep_the_balance() {
    let cable = Cable::new(32.0, 2e6, [0.0, -10.0, 0.0]).unwrap();
    let element = CableElement::new(Dim::D2, cable, 1.5).unwrap();
    let params = ElementParams::default();
    let coords = [[1.0, 2.0, 0.0], [31.0, 5.0, 0.0]];
    let ctx = ElementCtx {
        dim: Dim::D2,
        coords: &coords,
        params: &params,
    };
    let load = MemberLoad::Uniform {
        force_per_length: [4.0, -30.0, 0.0],
        moment_per_length: [0.0; 3],
    };
    let loads = [load.clone()];
    let u = [0.1, 0.0, -0.2, 0.3];
    let (response, rate) = element
        .respond_loaded(&ctx, &u, &[], &loads, &loads)
        .unwrap();
    let nodal = element.load_vector(&ctx, &load).unwrap();
    // Internal force less the load at the nodes is what the whole cable does.
    let hung = cable
        .with_load([4.0, -40.0, 0.0])
        .unwrap()
        .hang([29.7, 3.3, 0.0])
        .unwrap();
    let [start, end] = hung.end_tensions();
    for (i, expected) in [-start[0], -start[1], end[0], end[1]]
        .into_iter()
        .enumerate()
    {
        close(response.internal_force[i] - nodal[i], expected, 1e-9);
    }
    // Derivatives by differences.
    let h = 1e-4;
    let at = |factor: f64| {
        let loads = [load.scaled(factor).unwrap()];
        element
            .respond_loaded(&ctx, &u, &[], &loads, &[])
            .unwrap()
            .0
            .internal_force
    };
    let (more, less) = (at(1.0 + h), at(1.0 - h));
    for i in 0..4 {
        close((more[i] - less[i]) / (2.0 * h), rate[i], 1e-4);
    }
    let out = element.recover(&ctx, &u, &[], &loads, &[0.0, 1.0]).unwrap();
    close(
        out.stations[0].forces_local[0],
        -out.end_forces_local[0],
        1e-9,
    );
    // Weight of 1.5 kg/m × 32 m, and a load that it does not take.
    let mass = element.mass(&ctx, MassKind::Consistent).unwrap().unwrap();
    close(mass.values().iter().sum::<f64>(), 2.0 * 48.0, 1e-12);
    let point = MemberLoad::Point {
        position: 0.5,
        force: [0.0, -1.0, 0.0],
        moment: [0.0; 3],
    };
    assert_eq!(
        element.load_vector(&ctx, &point).unwrap_err().code,
        "ENG-E-0010"
    );
}
