//! Matrices and vectors of one element for a scalar field.
use super::{Conductivity, FlowPoint};
use crate::element::{face_nodes, interpolation_product};
use crate::geometry::{self, Point};
use crate::load::at_point;
use crate::mesh::Mesh;
use crate::{finite, invalid};
use engine_contracts::{DMat, MassKind};
use engine_core::{EResult, Real};

pub(super) struct ScalarElement {
    index: usize,
    conductivity: Conductivity,
    points: Vec<Point>,
}

/// One element per cell of the mesh, with the conductivity of its material.
pub(super) fn elements(
    mesh: &Mesh,
    conductivities: &[Conductivity],
) -> EResult<Vec<ScalarElement>> {
    for k in conductivities {
        k.check(mesh.domain())?;
    }
    mesh.cells()
        .iter()
        .enumerate()
        .map(|(index, c)| {
            let conductivity = *conductivities.get(c.material).ok_or_else(|| {
                invalid(format!(
                    "Element {index}: material {} does not exist; there are {}.",
                    c.material,
                    conductivities.len()
                ))
            })?;
            let rule = c.cell.full_rule();
            Ok(ScalarElement {
                index,
                conductivity,
                points: geometry::points(c.cell, mesh.domain(), &mesh.coords(index), &rule)?,
            })
        })
        .collect()
}

impl ScalarElement {
    pub fn points(&self) -> &[Point] {
        &self.points
    }
    fn n_nodes(&self) -> usize {
        self.points[0].n.len()
    }
    /// `∫ gradᵀ k grad`, exactly symmetric.
    pub fn conduction(&self) -> Vec<Real> {
        let n = self.n_nodes();
        let mut m = vec![0.0; n * n];
        for p in &self.points {
            for i in 0..n {
                let flow = self.conductivity.flow(p.grad[i]);
                for j in 0..=i {
                    let v = -dot(flow, p.grad[j]) * p.volume;
                    m[i * n + j] += v;
                    if i != j {
                        m[j * n + i] += v;
                    }
                }
            }
        }
        m
    }
    /// Derivative of [`Self::outflow`] when each point adds to the gradient `share(value)`
    /// times a constant one, `slope` being the derivative of the share.
    pub fn tangent(&self, constant: [Real; 3], slope: impl Fn(&Point) -> Real) -> Vec<Real> {
        let n = self.n_nodes();
        let mut m = self.conduction();
        let flow = self.conductivity.flow(constant);
        for p in &self.points {
            let weight = slope(p) * p.volume;
            for (g, row) in p.grad.iter().zip(m.chunks_exact_mut(n)) {
                let f = -dot(*g, flow) * weight;
                for (m, shape) in row.iter_mut().zip(&p.n) {
                    *m += f * shape;
                }
            }
        }
        m
    }
    /// What each node must receive from outside to keep these flows.
    pub fn outflow(&self, flows: &[FlowPoint]) -> Vec<Real> {
        let mut out = vec![0.0; self.n_nodes()];
        for (p, q) in self.points.iter().zip(flows) {
            for (out, g) in out.iter_mut().zip(&p.grad) {
                *out -= dot(*g, q.flow) * p.volume;
            }
        }
        out
    }
    /// `∫ N value`, with a value per volume at each point.
    pub fn source(&self, value: impl Fn(usize) -> Real) -> Vec<Real> {
        let mut f = vec![0.0; self.n_nodes()];
        for (k, p) in self.points.iter().enumerate() {
            let v = value(k) * p.volume;
            for (f, n) in f.iter_mut().zip(&p.n) {
                *f += n * v;
            }
        }
        f
    }
    /// Gradient and flow at each point; `extra` is added to the gradient that causes flow.
    pub fn flows(&self, values: &[Real], extra: impl Fn(&Point) -> [Real; 3]) -> Vec<FlowPoint> {
        self.points
            .iter()
            .map(|p| {
                let gradient: [Real; 3] = std::array::from_fn(|k| {
                    values.iter().zip(&p.grad).map(|(v, g)| v * g[k]).sum()
                });
                let extra = extra(p);
                let driving = std::array::from_fn(|k| gradient[k] + extra[k]);
                FlowPoint {
                    position: p.position,
                    gradient,
                    flow: self.conductivity.flow(driving),
                }
            })
            .collect()
    }
}

fn dot(a: [Real; 3], b: [Real; 3]) -> Real {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `capacity · ∫ Ni Nj dV`.
pub(super) fn storage(mesh: &Mesh, element: &ScalarElement, capacity: Real) -> EResult<Vec<Real>> {
    let cell = mesh.cells()[element.index].cell;
    let coords = mesh.coords(element.index);
    let mut m = interpolation_product(cell, mesh.domain(), &coords, MassKind::Consistent)?;
    m.iter_mut().for_each(|v| *v *= capacity);
    Ok(m)
}

/// `∫ N value` over a face, added to a vector with one entry per node of the mesh. `values`
/// is one per area for the whole face or one per node of the face.
pub(super) fn add_face(
    mesh: &Mesh,
    (cell, face): (usize, usize),
    values: &[Real],
    out: &mut [Real],
) -> EResult<()> {
    let nodes = mesh.face_nodes(cell, face)?;
    finite(values, "Flow through a face")?;
    if values.len() != 1 && values.len() != nodes.len() {
        return Err(invalid(format!(
            "Flow through a face: give one value or one per node of the face ({}), not {}.",
            nodes.len(),
            values.len()
        )));
    }
    let coords: Vec<_> = nodes.iter().map(|&n| mesh.nodes()[n]).collect();
    for p in geometry::face_points(mesh.domain(), &coords) {
        let v = at_point(values, &p.n) * p.size();
        for (&node, n) in nodes.iter().zip(&p.n) {
            out[node] += n * v;
        }
    }
    Ok(())
}

/// Adds `factor · ∫ Ni Nj dA` over a face to the matrix of its element.
pub(super) fn add_face_exchange(
    mesh: &Mesh,
    (cell, face): (usize, usize),
    factor: Real,
    matrix: &mut [Real],
) -> EResult<()> {
    let shape = mesh.cells()[cell].cell;
    let local = face_nodes(shape, face)?;
    let coords = mesh.coords(cell);
    let coords: Vec<_> = local.iter().map(|&n| coords[n]).collect();
    let n = shape.n_nodes();
    for p in geometry::face_points(mesh.domain(), &coords) {
        let weight = factor * p.size();
        for (a, &i) in local.iter().enumerate() {
            for (b, &j) in local.iter().enumerate() {
                matrix[i * n + j] += p.n[a] * p.n[b] * weight;
            }
        }
    }
    Ok(())
}

pub(super) fn square(values: Vec<Real>) -> EResult<DMat> {
    let n = engine_core::math::sqrt(values.len() as Real) as usize;
    DMat::new(n, n, values)
}
