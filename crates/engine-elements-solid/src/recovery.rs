//! Smooth stresses at the nodes and the error that they reveal.
//!
//! Superconvergent patch recovery and the error estimate of Zienkiewicz and Zhu. Around each
//! corner node a polynomial of the degree of the displacements is fitted to the stresses at
//! the integration points of the elements that share the node, by least squares.
use crate::dense;
use crate::element::SolidElement;
use crate::mesh::Mesh;
use crate::voigt::{dot, Voigt};
use engine_core::math;
use engine_core::Real;
use std::collections::{BTreeMap, BTreeSet};

/// Smooth stresses and the estimated error of the mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct SmoothStress {
    /// Effective stress at each node of each element, Pa: `nodal[element][node]`. Elements of
    /// the same material that share a node have the same value there; the stress may jump
    /// between materials, so it is never averaged across them.
    pub nodal: Vec<Vec<Voigt>>,
    /// Estimated energy of the stress error in each element, J. Refine where it is largest.
    pub error_energy: Vec<Real>,
    /// Estimated error of the stresses in energy norm, divided by the norm of the solution:
    /// 0.05 is a typical stress error of 5 % on average, with more near a corner or a load.
    pub relative_error: Real,
}

/// Terms of the complete polynomial of a degree in `dim` variables.
fn terms(dim: usize, degree: usize, [x, y, z]: [Real; 3]) -> Vec<Real> {
    let mut t = vec![1.0];
    if degree >= 1 {
        t.extend(&[x, y, z][..dim]);
    }
    if degree >= 2 {
        t.extend([x * x, x * y, y * y]);
        if dim == 3 {
            t.extend([y * z, z * z, z * x]);
        }
    }
    t
}

/// Polynomial fitted around a node, in coordinates centered there.
struct Patch {
    center: [Real; 3],
    scale: Real,
    dim: usize,
    degree: usize,
    coefficients: Vec<Voigt>,
}

impl Patch {
    /// The highest degree up to `degree` that the samples determine.
    fn fit(center: [Real; 3], dim: usize, degree: usize, samples: &[([Real; 3], Voigt)]) -> Self {
        let scale = samples
            .iter()
            .flat_map(|(x, _)| (0..3).map(|k| (x[k] - center[k]).abs()))
            .fold(0.0, Real::max);
        let local = |x: [Real; 3]| std::array::from_fn(|k| (x[k] - center[k]) / scale);
        for degree in (1..=degree).rev() {
            let n = terms(dim, degree, [0.0; 3]).len();
            if samples.len() < n {
                continue;
            }
            let mut a = vec![0.0; n * n];
            let mut b = vec![0.0; n * 6];
            for (x, s) in samples {
                let t = terms(dim, degree, local(*x));
                for i in 0..n {
                    for j in 0..n {
                        a[i * n + j] += t[i] * t[j];
                    }
                    for c in 0..6 {
                        b[i * 6 + c] += t[i] * s[c];
                    }
                }
            }
            // Samples on a line or a conic leave a term undetermined.
            let smallest = smallest_pivot(&a, n);
            if smallest > 1e-8 && dense::solve(&mut a, n, &mut b, 6) {
                return Self {
                    center,
                    scale,
                    dim,
                    degree,
                    coefficients: b
                        .chunks_exact(6)
                        .map(|c| std::array::from_fn(|k| c[k]))
                        .collect(),
                };
            }
        }
        let mut mean = [0.0; 6];
        for (_, s) in samples {
            for (m, s) in mean.iter_mut().zip(s) {
                *m += s / samples.len() as Real;
            }
        }
        Self {
            center,
            scale: 1.0,
            dim,
            degree: 0,
            coefficients: vec![mean],
        }
    }
    fn at(&self, x: [Real; 3]) -> Voigt {
        let local = std::array::from_fn(|k| (x[k] - self.center[k]) / self.scale);
        let t = terms(self.dim, self.degree, local);
        let mut out = [0.0; 6];
        for (t, c) in t.iter().zip(&self.coefficients) {
            for (o, c) in out.iter_mut().zip(c) {
                *o += t * c;
            }
        }
        out
    }
}

/// Smallest pivot of a positive semidefinite matrix relative to its own diagonal.
fn smallest_pivot(a: &[Real], n: usize) -> Real {
    let mut l = a.to_vec();
    let mut smallest = 1.0;
    for k in 0..n {
        let pivot = l[k * n + k];
        smallest = Real::min(smallest, pivot / a[k * n + k]);
        if smallest.is_nan() || smallest <= 0.0 {
            return 0.0;
        }
        for i in k + 1..n {
            let factor = l[i * n + k] / pivot;
            for j in k..n {
                l[i * n + j] -= factor * l[k * n + j];
            }
        }
    }
    smallest
}

/// Smooths `stress[element][point]` over the mesh.
pub(crate) fn smooth(
    mesh: &Mesh,
    elements: &[SolidElement],
    stress: &[Vec<Voigt>],
) -> SmoothStress {
    let cells = mesh.cells();
    let dim = mesh.domain().dim();
    // Elements around each node, by material.
    let mut around: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for (e, c) in cells.iter().enumerate() {
        for &n in &c.nodes {
            around.entry((c.material, n)).or_default().push(e);
        }
    }
    let mut sums: BTreeMap<(usize, usize), (Voigt, Real)> = BTreeMap::new();
    let corners: BTreeSet<(usize, usize)> = cells
        .iter()
        .flat_map(|c| {
            c.nodes[..c.cell.n_corners()]
                .iter()
                .map(|&n| (c.material, n))
        })
        .collect();
    for &(material, node) in &corners {
        let own = &around[&(material, node)];
        let degree = own
            .iter()
            .map(|&e| cells[e].cell.degree())
            .max()
            .unwrap_or(1);
        let needed = terms(dim, degree, [0.0; 3]).len();
        // At an edge or a corner few elements share the node: their neighbours join.
        let mut members: BTreeSet<usize> = own.iter().copied().collect();
        for _ in 0..2 {
            let samples: usize = members.iter().map(|&e| stress[e].len()).sum();
            if samples >= 2 * needed {
                break;
            }
            let nodes: Vec<usize> = members
                .iter()
                .flat_map(|&e| cells[e].nodes.clone())
                .collect();
            for n in nodes {
                members.extend(&around[&(material, n)]);
            }
        }
        let samples: Vec<_> = members
            .iter()
            .flat_map(|&e| {
                elements[e]
                    .points()
                    .map(|p| p.0)
                    .zip(stress[e].iter().copied())
            })
            .collect();
        let patch = Patch::fit(mesh.nodes()[node], dim, degree, &samples);
        // The corner takes the value of its patch; a middle node, the mean of its patches.
        let mut targets: BTreeSet<usize> = BTreeSet::from([node]);
        for &e in own {
            let c = &cells[e];
            for (k, &(a, b)) in c.cell.middle_ends().iter().enumerate() {
                if c.nodes[a] == node || c.nodes[b] == node {
                    targets.insert(c.nodes[c.cell.n_corners() + k]);
                }
            }
        }
        for t in targets {
            let value = patch.at(mesh.nodes()[t]);
            let (sum, count) = sums.entry((material, t)).or_insert(([0.0; 6], 0.0));
            sum.iter_mut().zip(value).for_each(|(s, v)| *s += v);
            *count += 1.0;
        }
    }
    let nodal: Vec<Vec<Voigt>> = cells
        .iter()
        .map(|c| {
            c.nodes
                .iter()
                .map(|&n| {
                    let (sum, count) = sums[&(c.material, n)];
                    sum.map(|s| s / count)
                })
                .collect()
        })
        .collect();
    let mut solution = 0.0;
    let error_energy: Vec<Real> = elements
        .iter()
        .zip(&nodal)
        .zip(stress)
        .map(|((element, nodal), stress)| {
            let mut error = 0.0;
            for (p, s) in element.samples().iter().zip(stress) {
                let difference = std::array::from_fn(|c| {
                    nodal.iter().zip(&p.n).map(|(v, n)| v[c] * n).sum::<Real>() - s[c]
                });
                error += dot(&difference, &element.elastic_strain(&difference)) * p.volume;
                solution += dot(s, &element.elastic_strain(s)) * p.volume;
            }
            error
        })
        .collect();
    let error: Real = error_energy.iter().sum();
    SmoothStress {
        nodal,
        relative_error: if error > 0.0 {
            math::sqrt(error / (solution + error))
        } else {
            0.0
        },
        error_energy,
    }
}
