//! Steady seepage of water through ground or concrete, by Darcy's law.
//!
//! The unknown is the head `h = y + p/γw`, with the height measured as in
//! [`crate::Domain::vertical`]. [`confined`] fills the whole mesh with water. [`unconfined`]
//! also finds the free surface, above which the ground is dry.
use super::element::{add_face, elements, square, ScalarElement};
use super::linear::{given_values, LinearField};
use super::{Conductivity, FlowPoint};
use crate::geometry::Point;
use crate::krylov::norm;
use crate::mesh::Mesh;
use crate::{finite, invalid};
use engine_contracts::DMat;
use engine_core::{EResult, EngineError, Real};
use std::collections::BTreeSet;

/// Where the water enters and leaves. Everything else is impervious.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeepageBoundary {
    /// Head at a node, m: the level of the water in contact with it.
    pub heads: Vec<(usize, Real)>,
    /// Water that enters through a face, m/s per area: rain, or negative for pumping.
    pub inflows: Vec<(usize, usize, Real)>,
    /// Nodes on a surface open to the air, or on a drain, where water may come out at zero
    /// pressure but never enters. Give all that could be wet: which ones are is part of the
    /// solution. Only for [`unconfined`].
    pub seepage_nodes: Vec<usize>,
}

/// Solution of a seepage problem.
#[derive(Clone, Debug, PartialEq)]
pub struct Flow {
    /// Head at each node, m. Above the free surface it is the height of the node.
    pub heads: Vec<Real>,
    /// Water that enters the body at each node, m³/s, negative where it leaves; zero inside
    /// up to rounding.
    pub inflow: Vec<Real>,
    /// Gradient and velocity of each element at its points.
    pub points: Vec<Vec<FlowPoint>>,
    /// Pressure head at each node that marks the free surface.
    surface: Vec<Real>,
}

impl Flow {
    /// Water that enters through some nodes, m³/s, negative if it leaves: give all those of
    /// the upstream face to know what a dam loses. Single nodes of a quadratic element
    /// share the flow unevenly, even with opposite signs; their sum is right.
    /// ENG-E-0010 for a node that does not exist.
    pub fn discharge(&self, nodes: &[usize]) -> EResult<Real> {
        nodes
            .iter()
            .try_fold(0.0, |sum, &n| match self.inflow.get(n) {
                Some(q) => Ok(sum + q),
                None => Err(invalid(format!("Discharge: node {n} does not exist."))),
            })
    }
    /// Pore pressure at each node, Pa, for a unit weight of the water in N/m³: what
    /// [`crate::SolidLoads::pore_pressure`] takes. Zero above the free surface, without
    /// suction, which would add strength that rain takes away.
    pub fn pore_pressure(&self, mesh: &Mesh, unit_weight: Real) -> Vec<Real> {
        let up = mesh.domain().vertical();
        self.heads
            .iter()
            .zip(mesh.nodes())
            .map(|(h, x)| unit_weight * (h - x[up]).max(0.0))
            .collect()
    }
    /// Points of the free surface on the sides of the elements.
    pub fn free_surface(&self, mesh: &Mesh) -> Vec<[Real; 3]> {
        let up = mesh.domain().vertical();
        let pressure = |n: usize| self.heads[n] - mesh.nodes()[n][up] - self.surface[n];
        let mut sides = BTreeSet::new();
        for c in mesh.cells() {
            for face in c.cell.faces() {
                // Along a side with a middle node, both halves.
                let line: Vec<usize> = match **face {
                    [a, b, m] => vec![a, m, b],
                    _ => face.to_vec(),
                };
                for pair in line.windows(2) {
                    let (a, b) = (c.nodes[pair[0]], c.nodes[pair[1]]);
                    sides.insert((a.min(b), a.max(b)));
                }
            }
        }
        sides
            .into_iter()
            .filter_map(|(a, b)| {
                let (p, q) = (pressure(a), pressure(b));
                ((p > 0.0) != (q > 0.0)).then(|| {
                    let t = p / (p - q);
                    let (x, y) = (mesh.nodes()[a], mesh.nodes()[b]);
                    std::array::from_fn(|k| x[k] + t * (y[k] - x[k]))
                })
            })
            .collect()
    }
}

/// Flow with every pore full of water: under a dam or a sheet pile. `conductivities` are
/// those of the materials of the mesh, in m/s.
/// ENG-E-0006 without any head; ENG-E-0010 if there are seepage nodes.
pub fn confined(
    mesh: &Mesh,
    conductivities: &[Conductivity],
    boundary: &SeepageBoundary,
) -> EResult<Flow> {
    if !boundary.seepage_nodes.is_empty() {
        return Err(invalid(
            "Confined seepage has no seepage nodes: give their head, or solve it as unconfined.",
        ));
    }
    let elements = elements(mesh, conductivities)?;
    let count = mesh.nodes().len();
    let (is_given, given) = given_values(count, &boundary.heads, "Head")?;
    let source = sources(mesh, boundary)?;
    let matrices = elements
        .iter()
        .map(|e| square(e.conduction()))
        .collect::<EResult<_>>()?;
    let field = LinearField::new(mesh, &is_given, matrices)?;
    let heads = field.solve(&given, &source)?;
    let inflow = field.outflow(&heads);
    let points = elements
        .iter()
        .enumerate()
        .map(|(e, element)| element.flows(&mesh.gather(e, &heads), |_| [0.0; 3]))
        .collect();
    Ok(Flow {
        heads,
        inflow,
        points,
        surface: vec![0.0; count],
    })
}

fn sources(mesh: &Mesh, boundary: &SeepageBoundary) -> EResult<Vec<Real>> {
    let mut source = vec![0.0; mesh.nodes().len()];
    for &(cell, face, rate) in &boundary.inflows {
        add_face(mesh, (cell, face), &[rate], &mut source)?;
    }
    Ok(source)
}

const MAX_ITERATIONS: usize = 60;

/// Flow with a free surface: through an earth dam, or towards a drain or a slope.
///
/// The mesh is fixed and covers the dry part too. Darcy's law is written as
/// `velocity = −k (grad p/γw + wet · up)`, where `wet` goes from 0 to 1 as the pressure head
/// rises from zero to half the height of the element: dry ground keeps zero pressure and
/// carries no flow, and the surface is found with the heads. With zero pressure on the
/// seepage nodes water can only come out of them, so none has to be switched. This is the
/// extended pressure of Brezis, Kinderlehrer and Stampacchia. Capillarity is not modeled.
///
/// Heads must not be below the height of their node. Without seepage nodes on the surfaces
/// open to the air the water piles up behind them.
/// ENG-E-0007 if the surface does not settle: refine the mesh around it.
pub fn unconfined(
    mesh: &Mesh,
    conductivities: &[Conductivity],
    boundary: &SeepageBoundary,
) -> EResult<Flow> {
    let ground = Ground::new(mesh, conductivities)?;
    let up = mesh.domain().vertical();
    let height = |n: usize| mesh.nodes()[n][up];
    let count = mesh.nodes().len();
    let heights = (0..count).map(height);
    let size = heights.clone().fold(Real::NEG_INFINITY, Real::max)
        - heights.fold(Real::INFINITY, Real::min);
    let mut given = boundary.heads.clone();
    for &(n, h) in &given {
        if n < count && h < height(n) - 1e-9 * size {
            return Err(invalid(format!(
                "Head at node {n} is below its height: water there would be in suction. If it is open to the air, make it a seepage node."
            )));
        }
    }
    for &n in &boundary.seepage_nodes {
        if n >= count {
            return Err(invalid(format!("Seepage node {n} does not exist.")));
        }
        if !boundary.heads.iter().any(|&(m, _)| m == n) {
            given.push((n, height(n)));
        }
    }
    let (is_given, given) = given_values(count, &given, "Head")?;
    let source = sources(mesh, boundary)?;
    let matrices = ground
        .elements
        .iter()
        .map(|e| square(e.conduction()))
        .collect::<EResult<_>>()?;
    let field = LinearField::new(mesh, &is_given, matrices)?;
    let unbalanced = |outflow: &[Real]| -> Vec<Real> {
        (0..count)
            .map(|n| {
                if is_given[n] {
                    0.0
                } else {
                    source[n] - outflow[n]
                }
            })
            .collect()
    };
    // From ground full of water.
    let mut heads = field.solve(&given, &source)?;
    let mut outflow = ground.outflow(&heads);
    let mut residual = unbalanced(&outflow);
    for _ in 0..MAX_ITERATIONS {
        let error = norm(&residual);
        if error <= 1e-10 * norm(&outflow).max(norm(&source)) {
            return Ok(Flow {
                points: ground.flows(&heads),
                heads,
                inflow: outflow,
                surface: ground.surface,
            });
        }
        let step = field.correction(&ground.tangents(&heads)?, &residual)?;
        let mut best = Real::INFINITY;
        let mut fraction = 1.0;
        let start = heads.clone();
        for _ in 0..6 {
            let next: Vec<Real> = start
                .iter()
                .zip(&step)
                .map(|(h, s)| h + fraction * s)
                .collect();
            finite(&next, "Head")?;
            let next_outflow = ground.outflow(&next);
            let next_residual = unbalanced(&next_outflow);
            let next_error = norm(&next_residual);
            if next_error < best {
                best = next_error;
                (heads, outflow, residual) = (next, next_outflow, next_residual);
            }
            if best < error {
                break;
            }
            fraction *= 0.5;
        }
    }
    Err(EngineError::new(
        "ENG-E-0007",
        "Seepage: the free surface does not settle; refine the mesh around it.",
    ))
}

/// Ground that is wet where the pressure is positive.
struct Ground<'a> {
    mesh: &'a Mesh,
    elements: Vec<ScalarElement>,
    /// Pressure head at which each element is fully wet, m.
    bands: Vec<Real>,
    /// Pressure head at each node that marks the surface, m.
    surface: Vec<Real>,
    up: [Real; 3],
}

impl<'a> Ground<'a> {
    fn new(mesh: &'a Mesh, conductivities: &[Conductivity]) -> EResult<Self> {
        let vertical = mesh.domain().vertical();
        let mut bands = Vec::with_capacity(mesh.cells().len());
        let mut surface = vec![0.0; mesh.nodes().len()];
        for (c, cell) in mesh.cells().iter().enumerate() {
            let heights: Vec<Real> = mesh.coords(c).into_iter().map(|x| x[vertical]).collect();
            let high = heights.iter().fold(Real::NEG_INFINITY, |m, &y| m.max(y));
            let low = heights.iter().fold(Real::INFINITY, |m, &y| m.min(y));
            let band = 0.5 * (high - low);
            bands.push(band);
            // In still water the pressure decays above the level as exp(−z/band), and the
            // amount of water is right if the surface is drawn at 1/e of the band.
            for &n in &cell.nodes {
                surface[n] = Real::max(surface[n], band / std::f64::consts::E);
            }
        }
        let mut up = [0.0; 3];
        up[vertical] = 1.0;
        Ok(Self {
            mesh,
            elements: elements(mesh, conductivities)?,
            bands,
            surface,
            up,
        })
    }
    /// How wet a point is and the derivative with the head, 1/m.
    fn wet(&self, element: usize, p: &Point, heads: &[Real]) -> (Real, Real) {
        let head: Real = heads.iter().zip(&p.n).map(|(h, n)| h * n).sum();
        let wet = (head - p.position[self.mesh.domain().vertical()]) / self.bands[element];
        if wet <= 0.0 {
            (0.0, 0.0)
        } else if wet >= 1.0 {
            (1.0, 0.0)
        } else {
            (wet, 1.0 / self.bands[element])
        }
    }
    fn tangents(&self, heads: &[Real]) -> EResult<Vec<DMat>> {
        self.elements
            .iter()
            .enumerate()
            .map(|(e, element)| {
                let local = self.mesh.gather(e, heads);
                square(element.tangent(self.up, |p| self.wet(e, p, &local).1))
            })
            .collect()
    }
    fn flows(&self, heads: &[Real]) -> Vec<Vec<FlowPoint>> {
        self.elements
            .iter()
            .enumerate()
            .map(|(e, element)| {
                let local = self.mesh.gather(e, heads);
                // grad h = grad p/γw + up: dry ground takes its own weight of water out.
                element.flows(&local, |p| {
                    let dry = 1.0 - self.wet(e, p, &local).0;
                    self.up.map(|u| -dry * u)
                })
            })
            .collect()
    }
    /// Water that each node must receive from outside for these heads, m³/s.
    fn outflow(&self, heads: &[Real]) -> Vec<Real> {
        let mut out = vec![0.0; heads.len()];
        for ((element, flows), cell) in self
            .elements
            .iter()
            .zip(self.flows(heads))
            .zip(self.mesh.cells())
        {
            for (&n, q) in cell.nodes.iter().zip(element.outflow(&flows)) {
                out[n] += q;
            }
        }
        out
    }
}
