//! Linear system of a scalar field with values given at some nodes.
use crate::invalid;
use crate::mesh::Mesh;
use crate::system::{self, Unknowns};
use engine_contracts::DMat;
use engine_core::{EResult, Real};
use engine_linalg::SymFactorization;

pub(super) struct LinearField {
    unknowns: Unknowns,
    matrices: Vec<DMat>,
    factor: Box<dyn SymFactorization>,
}

impl LinearField {
    /// `matrices` are the exactly symmetric ones of each element.
    pub fn new(mesh: &Mesh, given: &[bool], matrices: Vec<DMat>) -> EResult<Self> {
        let location = mesh.cells().iter().map(|c| c.nodes.clone()).collect();
        let unknowns = Unknowns::new(mesh.nodes().len(), given, location)?;
        let factor = system::factorize(&unknowns.assemble(&matrices)?).map_err(|mut e| {
            if e.code == "ENG-E-0006" {
                e.message =
                    "Part of the mesh has no given value or exchange with the outside: its level is undetermined.".into();
            }
            e
        })?;
        Ok(Self {
            unknowns,
            matrices,
            factor,
        })
    }
    /// Values at every node: `given` where the value is given, solved for `source` elsewhere.
    pub fn solve(&self, given: &[Real], source: &[Real]) -> EResult<Vec<Real>> {
        let mut values = given.to_vec();
        self.unknowns.free.iter().for_each(|&i| values[i] = 0.0);
        let missing = self.outflow(&values);
        let b: Vec<Real> = self
            .unknowns
            .free
            .iter()
            .map(|&i| source[i] - missing[i])
            .collect();
        let x = system::back_substitute(self.factor.as_ref(), &b)?;
        for (&i, x) in self.unknowns.free.iter().zip(x) {
            values[i] = x;
        }
        Ok(values)
    }
    /// `Σ matrices · values`: what each node must receive from outside.
    pub fn outflow(&self, values: &[Real]) -> Vec<Real> {
        product(&self.unknowns, &self.matrices, values)
    }
    /// Correction that cancels a residual with nonsymmetric matrices, zero at the given nodes.
    /// The matrices of the field guide the search.
    pub fn correction(&self, tangents: &[DMat], residual: &[Real]) -> EResult<Vec<Real>> {
        let b = self.unknowns.reduce(residual);
        let x = self
            .unknowns
            .solve(tangents, self.factor.as_ref(), &b, 1e-6)?;
        let mut full = vec![0.0; residual.len()];
        for (&i, x) in self.unknowns.free.iter().zip(x) {
            full[i] = x;
        }
        Ok(full)
    }
}

fn product(unknowns: &Unknowns, matrices: &[DMat], values: &[Real]) -> Vec<Real> {
    let mut out = vec![0.0; values.len()];
    for (e, m) in matrices.iter().enumerate() {
        let local = unknowns.gather(e, values);
        let f: Vec<Real> = m
            .values()
            .chunks_exact(m.cols())
            .map(|row| row.iter().zip(&local).map(|(k, x)| k * x).sum())
            .collect();
        unknowns.scatter(e, &f, &mut out);
    }
    out
}

/// Marks the nodes with a given value and lists it; ENG-E-0010 for a node that does not exist
/// or has two values.
pub(super) fn given_values(
    count: usize,
    pairs: &[(usize, Real)],
    name: &str,
) -> EResult<(Vec<bool>, Vec<Real>)> {
    let mut is_given = vec![false; count];
    let mut values = vec![0.0; count];
    for &(node, value) in pairs {
        crate::finite(&[value], name)?;
        if node >= count {
            return Err(invalid(format!("{name}: node {node} does not exist.")));
        }
        if is_given[node] && values[node] != value {
            return Err(invalid(format!("{name}: node {node} has two values.")));
        }
        is_given[node] = true;
        values[node] = value;
    }
    Ok((is_given, values))
}
