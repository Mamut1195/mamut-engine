//! Piles, pile groups, pile caps, and foundations that work in uplift.
//!
//! One pile:
//! - [`capacity`]: ultimate shaft and toe resistance by layers, each method on its own: total
//!   stresses, effective stresses, SPT, and CPT. Compression, tension, weight, and water.
//! - [`neutral_plane`]: drag force of ground that settles around the pile, from forces alone.
//! - [`axial`]: load against settlement with t-z and q-z curves, and downdrag with the
//!   settlement of the ground.
//! - [`bending`]: lateral load on nonlinear p-y curves, with any condition at the head.
//! - [`curves`]: p-y and t-z curves at each depth, from the properties of the layers.
//! - [`broms`]: ultimate lateral load of short and long piles, as a hand check.
//! - [`lateral`]: closed form of a very long pile on a uniform linear ground.
//!
//! Several piles:
//! - [`group`]: forces of each pile under a rigid cap with six degrees of freedom.
//! - [`block`]: the group as a single block: capacity, uplift, and settlement.
//! - [`cap`]: forces on sections and control perimeters of the cap, and its struts and ties.
//!
//! [`uplift`] covers the spread foundations of towers. Units are unprefixed SI: m, N, Pa, rad.
//! No factor of any code is built in: the caller gives them. Formulas, sources, and limits are in
//! `provenance/ENG-GEO-017.md`.
//!
//! [`PileDiscretization`] and [`spring`] serve the pile of `engine-analysis`, which puts nodal
//! springs on frame elements; see provenance/ENG-GEO-005.md.
use engine_core::{EResult, EngineError, Real};

pub mod axial;
pub mod bending;
pub mod block;
pub mod broms;
pub mod cap;
pub mod capacity;
pub mod curves;
pub mod group;
pub mod neutral_plane;
pub mod uplift;

mod check;

/// Analytical lateral response on a semi-infinite linear foundation.
pub mod lateral;

/// Dimensional conversion of soil curves to nodal spring tables.
pub mod spring;

/// Ordered pile-axis nodes and their trapezoidal tributary lengths, in m.
#[derive(Clone, Debug, PartialEq)]
pub struct PileDiscretization {
    depths_m: Vec<Real>,
    tributaries_m: Vec<Real>,
}

impl PileDiscretization {
    /// Constructs a uniform mesh from ground level to `length_m`.
    ///
    /// `elements` is explicit and must be in `1..=4096`. The last depth is
    /// exactly `length_m`; intermediate depths are computed from their indices,
    /// without accumulating increments. Rounding that makes two nodes coincide
    /// is rejected by [`Self::new`]. This mesh does not itself assemble a pile.
    pub fn uniform(length_m: Real, elements: usize) -> EResult<Self> {
        if !length_m.is_finite() {
            return Err(nonfinite());
        }
        if length_m <= 0.0 || !(1..=4096).contains(&elements) {
            return Err(invalid(
                "positive length and 1 to 4096 elements are required",
            ));
        }
        let mut depths = Vec::with_capacity(elements + 1);
        for i in 0..elements {
            let depth = length_m * (i as Real / elements as Real);
            if !depth.is_finite() {
                return Err(nonfinite());
            }
            depths.push(depth);
        }
        depths.push(length_m);
        Self::new(depths)
    }

    /// Requires at least two finite, nonnegative, strictly increasing depths.
    /// Returns ENG-E-0008 for nonfinite values, ENG-E-0010 for invalid geometry.
    pub fn new(depths_m: Vec<Real>) -> EResult<Self> {
        if depths_m.len() < 2 {
            return Err(invalid("at least two depths are required"));
        }
        for &depth in &depths_m {
            if !depth.is_finite() {
                return Err(nonfinite());
            }
        }
        let mut spans = Vec::with_capacity(depths_m.len() - 1);
        for pair in depths_m.windows(2) {
            let span = pair[1] - pair[0];
            if !span.is_finite() {
                return Err(nonfinite());
            }
            if pair[0] < 0.0 || span <= 0.0 {
                return Err(invalid(
                    "depths must be nonnegative and strictly increasing",
                ));
            }
            let half = span * 0.5;
            if half == 0.0 {
                return Err(invalid("half-span underflows"));
            }
            spans.push(half);
        }
        let mut tributaries_m = Vec::with_capacity(depths_m.len());
        tributaries_m.push(spans[0]);
        for pair in spans.windows(2) {
            let weight = pair[0] + pair[1];
            if !weight.is_finite() {
                return Err(nonfinite());
            }
            tributaries_m.push(weight);
        }
        tributaries_m.push(spans[spans.len() - 1]);
        Ok(Self {
            depths_m,
            tributaries_m,
        })
    }

    /// Node depths in m, in the supplied order.
    pub fn depths_m(&self) -> &[Real] {
        &self.depths_m
    }
    /// Nodal tributary lengths in m, in the same order as the depths.
    pub fn tributaries_m(&self) -> &[Real] {
        &self.tributaries_m
    }
}

fn invalid(message: &str) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Pile discretization: {message} (m)."))
}
fn nonfinite() -> EngineError {
    EngineError::new(
        "ENG-E-0008",
        "Pile discretization: non-finite depth or result (m).",
    )
}
