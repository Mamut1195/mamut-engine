//! Struts and ties: deep parts whose sections do not stay plane, such as low walls, short
//! coupling beams, deep beams, and corbels.
//!
//! The part is a plane truss: concrete struts, which only push, and steel ties. Any set of
//! forces in equilibrium that no bar exceeds is safe when the bars are ductile, so the strength
//! is the largest of all those sets. It needs no stiffness, and it lets several paths work
//! together. The model says nothing about cracks or deflections. The caller gives the truss and
//! the strength of each bar, with the reductions of its code, or lets [`Concrete`] take that of the
//! struts and nodes from their size. [`Grid`] draws a truss for a rectangular part.
//!
//! ```
//! use engine_design::struts::*;
//! // Wall 4 m long and 3 m high with a load at its top: one strut and one tie at the edge.
//! let truss = Truss::new(
//!     vec![[0.0, 0.0], [4.0, 0.0], [0.0, 3.0]],
//!     vec![TrussBar::tie([0, 2], 300e3), TrussBar::strut([1, 2], 2e6)],
//!     vec![(0, [true, true]), (1, [true, true])],
//! )?;
//! let strength = truss.strength(&[], &[(2, [100e3, 0.0])])?.expect("it has no fixed loads");
//! assert!((strength.factor - 4.0).abs() < 1e-9); // 300 kN · 4 m / 3 m
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

mod concrete;
mod grid;
mod simplex;

pub use concrete::{Concrete, Zone};
pub use grid::{Grid, GridBar, Layout, Part, MAX_GRID_NODES};

/// Bar of a [`Truss`] between two nodes, with its largest forces, N, both positive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrussBar {
    /// Positions of its nodes in the list of the truss.
    pub nodes: [usize; 2],
    /// Strength in compression.
    pub compression: Real,
    /// Strength in tension.
    pub tension: Real,
}

impl TrussBar {
    /// Bar that only pushes.
    #[must_use]
    pub const fn strut(nodes: [usize; 2], strength: Real) -> Self {
        Self {
            nodes,
            compression: strength,
            tension: 0.0,
        }
    }

    /// Bar that only pulls.
    #[must_use]
    pub const fn tie(nodes: [usize; 2], strength: Real) -> Self {
        Self {
            nodes,
            compression: 0.0,
            tension: strength,
        }
    }
}

/// Force `[Fx, Fy]`, N, at a node.
pub type NodeForce = (usize, [Real; 2]);

/// Plane truss of struts and ties.
#[derive(Clone, Debug)]
pub struct Truss {
    points: Vec<[Real; 2]>,
    bars: Vec<TrussBar>,
    /// Unit vector of each bar, from its first node to the second.
    along: Vec<[Real; 2]>,
    held: Vec<[bool; 2]>,
    shared: Vec<Shared>,
}

/// Compressions that share concrete: the sum of each bar times its share has a limit, N.
#[derive(Clone, Debug)]
struct Shared {
    parts: Vec<(usize, Real)>,
    most: Real,
    /// Node whose face it is, unless it is where two struts cross.
    node: Option<usize>,
}

/// Largest load that a [`Truss`] balances.
#[derive(Clone, Debug, PartialEq)]
pub struct TrussStrength {
    /// Times that it resists the load, besides the fixed loads. Zero when no set of forces
    /// balances the load, however small.
    pub factor: Real,
    /// Force of each bar at that load, N, tension positive. Other sets may balance it too.
    pub forces: Vec<Real>,
    /// Force of the support on each node, N.
    pub reactions: Vec<[Real; 2]>,
    /// Compression on the busiest face of each node over its strength, with the concrete of
    /// [`Truss::within`]; zero without it.
    pub faces: Vec<Real>,
}

impl Truss {
    /// Truss with nodes at `[x, y]`, m, and supports that hold a node along x, y, or both.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for unknown nodes, bars
    /// without length, negative strengths, or a bar with no strength at all.
    pub fn new(
        nodes: Vec<[Real; 2]>,
        bars: Vec<TrussBar>,
        supports: Vec<(usize, [bool; 2])>,
    ) -> EResult<Self> {
        for value in nodes.iter().flatten() {
            finite(*value, "node coordinate (m)")?;
        }
        let mut along = Vec::with_capacity(bars.len());
        for bar in &bars {
            let [from, to] = bar.nodes.map(|node| nodes.get(node));
            let (Some(from), Some(to)) = (from, to) else {
                return Err(invalid("A bar names a node that is not in the truss."));
            };
            for strength in [bar.compression, bar.tension] {
                if finite(strength, "bar strength (N)")? < 0.0 {
                    return Err(invalid("The strengths of a bar are magnitudes."));
                }
            }
            positive(bar.compression.max(bar.tension), "bar strength (N)")?;
            let [x, y] = [to[0] - from[0], to[1] - from[1]];
            let length = positive(math::hypot(x, y), "bar length (m)")?;
            along.push([x / length, y / length]);
        }
        let mut held = vec![[false; 2]; nodes.len()];
        for (node, axes) in supports {
            let held = held
                .get_mut(node)
                .ok_or_else(|| invalid("A support names a node that is not in the truss."))?;
            *held = [held[0] || axes[0], held[1] || axes[1]];
        }
        Ok(Self {
            points: nodes,
            bars,
            along,
            held,
            shared: Vec::new(),
        })
    }

    /// Largest factor of `load` that the truss balances together with the `fixed` loads, such
    /// as gravity with an earthquake. `None` when it does not resist the fixed loads alone.
    /// For the opposite sense, call it with the load reversed.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for loads out of range or that go straight to the supports.
    pub fn strength(
        &self,
        fixed: &[NodeForce],
        load: &[NodeForce],
    ) -> EResult<Option<TrussStrength>> {
        let fixed = self.at_nodes(fixed)?;
        let load = self.at_nodes(load)?;
        let free: Vec<(usize, usize)> = (0..self.held.len())
            .flat_map(|node| [(node, 0), (node, 1)])
            .filter(|&(node, axis)| !self.held[node][axis])
            .collect();
        let size = free
            .iter()
            .fold(0.0, |most: Real, &(n, a)| most.max(load[n][a].abs()));
        if size == 0.0 {
            return Err(invalid("The load does not reach any bar of the truss."));
        }
        // Unknowns: the magnitude of each force that a bar can have, and the factor.
        let mut unknowns = Vec::new();
        for (bar, values) in self.bars.iter().enumerate() {
            for (sign, strength) in [(-1.0, values.compression), (1.0, values.tension)] {
                if strength > 0.0 {
                    unknowns.push((bar, sign, strength));
                }
            }
        }
        let rows = free
            .iter()
            .map(|&(node, axis)| {
                let mut row: Vec<Real> = unknowns
                    .iter()
                    .map(|&(bar, sign, _)| sign * self.pull(bar, node, axis))
                    .collect();
                row.push(load[node][axis] / size);
                (row, -fixed[node][axis])
            })
            .collect();
        let caps: Vec<Real> = unknowns.iter().map(|&(_, _, strength)| strength).collect();
        let limit = |Shared { parts, most, .. }: &Shared| {
            let share = |&(bar, sign, _): &(usize, Real, Real)| {
                let own = parts.iter().find(|(other, _)| *other == bar && sign < 0.0);
                own.map_or(0.0, |(_, share)| *share)
            };
            (unknowns.iter().map(share).collect(), *most)
        };
        let limits = self.shared.iter().map(limit).collect();
        let Some(solution) = simplex::largest_last(rows, &caps, limits)? else {
            return Ok(None);
        };
        let factor = solution[unknowns.len()] / size;
        let mut forces = vec![0.0; self.bars.len()];
        for (&(bar, sign, _), value) in unknowns.iter().zip(&solution) {
            forces[bar] += sign * value;
        }
        let reactions = self.reactions(&forces, |node, axis| {
            fixed[node][axis] + factor * load[node][axis]
        })?;
        let mut faces = vec![0.0; self.held.len()];
        for Shared { parts, most, node } in &self.shared {
            if let Some(node) = node {
                let push = parts
                    .iter()
                    .map(|&(bar, share)| share * -forces[bar].min(0.0));
                faces[*node] = push.sum::<Real>().max(faces[*node] * most) / most;
            }
        }
        Ok(Some(TrussStrength {
            faces,
            factor,
            forces,
            reactions,
        }))
    }

    /// Component along an axis of the force on a node per unit of tension in a bar.
    fn pull(&self, bar: usize, node: usize, axis: usize) -> Real {
        let [from, to] = self.bars[bar].nodes;
        if node == from {
            self.along[bar][axis]
        } else if node == to {
            -self.along[bar][axis]
        } else {
            0.0
        }
    }

    fn at_nodes(&self, forces: &[NodeForce]) -> EResult<Vec<[Real; 2]>> {
        let mut total = vec![[0.0; 2]; self.held.len()];
        for (node, force) in forces {
            let total = total
                .get_mut(*node)
                .ok_or_else(|| invalid("A load names a node that is not in the truss."))?;
            for (total, value) in total.iter_mut().zip(force) {
                *total += finite(*value, "load (N)")?;
            }
        }
        Ok(total)
    }

    /// What the supports give, after checking that the free directions are in equilibrium.
    fn reactions(
        &self,
        forces: &[Real],
        applied: impl Fn(usize, usize) -> Real,
    ) -> EResult<Vec<[Real; 2]>> {
        let mut reactions = vec![[0.0; 2]; self.held.len()];
        let mut largest = forces.iter().fold(0.0, |most: Real, f| most.max(f.abs()));
        let mut unbalanced: Real = 0.0;
        for (node, reaction) in reactions.iter_mut().enumerate() {
            for (axis, reaction) in reaction.iter_mut().enumerate() {
                let mut sum = applied(node, axis);
                largest = largest.max(sum.abs());
                for (bar, force) in forces.iter().enumerate() {
                    sum += force * self.pull(bar, node, axis);
                }
                if self.held[node][axis] {
                    *reaction = -sum;
                } else {
                    unbalanced = unbalanced.max(sum.abs());
                }
            }
        }
        if unbalanced > 1e-9 * largest {
            return Err(lost());
        }
        Ok(reactions)
    }
}

/// Width, m, of a strut that leaves a node held by a bearing and a tie at a right angle to it.
///
/// `bearing` is the length of the bearing along the tie, `tie` the height of concrete that the
/// tie grips, and `angle` that between the strut and the tie, rad.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for lengths that are not positive or an angle out of 0 to π/2.
pub fn strut_width(bearing: Real, tie: Real, angle: Real) -> EResult<Real> {
    let (sine, cosine) = math::sin_cos(finite(angle, "strut angle (rad)")?);
    if sine <= 0.0 || cosine < 0.0 {
        return Err(invalid("The angle of a strut goes from 0 to π/2."));
    }
    Ok(positive(bearing, "bearing length (m)")? * sine + positive(tie, "tie height (m)")? * cosine)
}

fn lost() -> EngineError {
    invalid("The truss is too ill-conditioned to find its strength.")
}
