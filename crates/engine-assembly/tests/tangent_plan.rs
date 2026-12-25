//! SOURCE: own derivation, provenance/ENG-ANL-016.md.
use engine_assembly::{ElementContribution, LinearSystem, TangentPlan};
use engine_core::{Dim, Dof, DofIndex, EResult, NodeId};
use engine_linalg::{DMat, FactorPlan, LinAlgBackend, ReferenceBackend, SparseMatrix, Triplet};
use engine_model::{Model, Node, Support};

/// Chain of nodes with one DOF.
fn system(count: u32) -> EResult<LinearSystem<ReferenceBackend>> {
    let mut model = Model::new();
    for id in 0..count {
        let mut node = Node::new(NodeId(id), Dim::D2, [f64::from(id), 0.0, 0.0]);
        node.dofs = vec![Dof::Ux];
        model.nodes.push(node);
    }
    model.supports.push(Support {
        id: "base".into(),
        node: NodeId(0),
        restrained: vec![Dof::Ux],
    });
    let link = |i: u32| {
        Ok(ElementContribution {
            location: vec![DofIndex(i), DofIndex(i + 1)],
            stiffness: spring(2.0 + f64::from(i))?,
            mass_lumped: None,
            mass_consistent: None,
            geometric: None,
            loads: vec![],
        })
    };
    let links = (0..count - 1).map(link).collect::<EResult<Vec<_>>>()?;
    LinearSystem::from_model(ReferenceBackend, &model, &links, &[])
}

fn spring(k: f64) -> EResult<DMat> {
    DMat::new(2, 2, vec![k, -k, -k, k])
}

#[test]
fn plan_adds_the_same_as_a_new_assembly_and_solves_the_same() -> EResult<()> {
    const COUNT: u32 = 40;
    let mut system = system(COUNT)?;
    // Links that jump over nodes, which the constant stiffness does not join.
    let places: Vec<_> = (0..COUNT - 7)
        .map(|i| [DofIndex(i + 7), DofIndex(i)])
        .collect();
    let slices: Vec<_> = places.iter().map(|p| p.as_slice()).collect();
    let mut plan = TangentPlan::new(&system, &slices)?;
    // A mass that joins the ends, outside both patterns.
    let n = COUNT as usize - 1;
    let entries: Vec<_> = (0..n)
        .map(|i| Triplet {
            row: i,
            col: i,
            value: 3.0,
        })
        .chain([Triplet {
            row: n - 1,
            col: 0,
            value: 0.5,
        }])
        .collect();
    let mass = SparseMatrix::from_triplets(n, n, &entries)?;
    let mass = plan.widen(&mass)?;
    let mut factors = FactorPlan::default();
    for scale in [1.0, -0.02, 40.0] {
        let blocks = (0..places.len())
            .map(|i| spring(scale * (1.0 + i as f64)))
            .collect::<EResult<Vec<_>>>()?;
        let found = plan.assemble(1.0, Some(&mass), blocks.iter())?;
        let pairs: Vec<_> = slices.iter().copied().zip(&blocks).collect();
        let whole = system.tangent_with_blocks(&pairs)?;
        for row in 0..n {
            for col in 0..=row {
                let extra = match (row, col) {
                    (a, b) if a == b => 3.0,
                    (a, 0) if a == n - 1 => 0.5,
                    _ => 0.0,
                };
                let expected = whole.dense().get(row, col).unwrap_or_default() + extra;
                let value = found.dense().get(row, col).unwrap_or(f64::NAN);
                assert!((value - expected).abs() < 1e-12 * expected.abs().max(1.0));
            }
        }
        let force = DMat::new(n, 1, (0..n).map(|i| 1.0 / (1.0 + i as f64)).collect())?;
        let kept = ReferenceBackend.factorize_planned(&found, &mut factors, &mut || Ok(()))?;
        let fresh = ReferenceBackend.factorize(&found)?;
        assert_eq!(kept.solve(&force)?, fresh.solve(&force)?);
    }
    Ok(())
}
