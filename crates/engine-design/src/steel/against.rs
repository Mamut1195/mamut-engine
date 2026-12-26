//! Buckling of a wall that touches a rigid medium on one side, such as the concrete in a tube.
//!
//! The wall can only leave the medium, so it buckles in bumps with contact between them, where
//! it lies flat again: its deflection, slope, and curvature along the plate are zero at the
//! ends of a bump. A beam on an elastic bed that can only lift has the exact shape
//! `cos³(πx/L)`, for any stiffness of the bed. Here the bump has that shape along the plate,
//! and across it that of the same strips as [`PlateField::buckling`].
use super::bar::hermite;
use super::pencil::Pencil;
use super::plate::{least, Edge, PlateBuckling, PlateField, PlateStress, GAUSS, STRIPS};
use super::properties::Elasticity;
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Mean squares of the slope and the curvature of `cos³ x`, over that of its value.
const SLOPE: Real = 9.0 / 5.0;
const CURVATURE: Real = 9.0;

/// How much the factor with the assumed shape is over that of the whole problem of contact, as
/// `(stress of the other end over the most compressed one, excess)`. They are not below any of
/// the solutions of `provenance/ENG-SEC-015.md`: with bending the line of contact curves toward
/// the side in tension, and this shape has it straight.
const HELD: [(Real, Real); 7] = [
    (-0.75, 0.15),
    (-0.5, 0.12),
    (-0.25, 0.06),
    (0.0, 0.026),
    (0.25, 0.0135),
    (0.5, 0.0075),
    (1.0, 0.003),
];
/// With the least compressed edge free. In tension it is close to the plate without the medium.
const FAR_FREE: [(Real, Real); 6] = [
    (-0.4, 0.37),
    (-0.1, 0.15),
    (0.0, 0.071),
    (0.25, 0.028),
    (0.5, 0.018),
    (1.0, 0.0125),
];
/// With the most compressed edge free.
const NEAR_FREE: [(Real, Real); 3] = [(-9.0, 0.45), (-3.0, 0.065), (-1.0, 0.0125)];

/// The same for a round tube that buckles in rings: with `D w⁗ + N w″ + c w = 0`, two waves of
/// numbers `a` and `3a` meet the three conditions at the ends of a bump, and `N = 10/3 √(D c)`
/// instead of the `2 √(D c)` of a tube that can also move inward.
pub(crate) const RINGS: Real = 5.0 / 3.0;

/// Excess of the assumed shape for the stresses of both edges, one of them in compression.
pub(crate) fn excess(edges: [Edge; 2], [a, b]: [Real; 2]) -> Real {
    let (most, other, far) = if a >= b { (a, b, 1) } else { (b, a, 0) };
    let table: &[(Real, Real)] = if edges[far] == Edge::Free {
        &FAR_FREE
    } else if edges[1 - far] == Edge::Free {
        &NEAR_FREE
    } else {
        &HELD
    };
    let ratio = other / most;
    match table.iter().position(|p| p.0 >= ratio) {
        Some(0) => table[0].1,
        Some(i) => {
            let ((x0, y0), (x1, y1)) = (table[i - 1], table[i]);
            y0 + (y1 - y0) * (ratio - x0) / (x1 - x0)
        }
        None => table[table.len() - 1].1,
    }
}

impl PlateField {
    /// Critical stresses, linear between both edges and positive in compression, Pa, of a long
    /// plate that a rigid medium holds on one side. `half_wavelength` is the length of a bump.
    ///
    /// The shape along the plate is assumed, and the excess of its factor is taken away with
    /// the envelope of solutions without that assumption: the result is on the safe side, less
    /// than 1 % with uniform compression and a few times more with bending.
    ///
    /// `None` when the stresses do not buckle it.
    ///
    /// # Errors
    /// Those of [`PlateField::buckling`].
    pub fn buckling_against(
        &self,
        material: Elasticity,
        edges: [Real; 2],
    ) -> EResult<Option<PlateBuckling>> {
        let stress = PlateStress { edges, shear: 0.0 };
        let material = self.checked(material, stress)?;
        let eval = |bump: Real| self.solve_against(material, edges, PI / bump);
        let found = {
            let (range, steps) = self.waves();
            least(eval, range, steps + 2)?
        };
        let first = found.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
        Ok(first.map(|(factor, bump)| {
            let factor = factor / (1.0 + excess(self.edges, edges));
            self.record(material, stress, (factor, bump))
        }))
    }

    /// Lowest factor with bumps `cos³(k x)`.
    fn solve_against(
        &self,
        material: Elasticity,
        edges: [Real; 2],
        k: Real,
    ) -> EResult<Option<Real>> {
        let h = self.width / STRIPS as Real;
        let nu = material.poisson();
        let rigidity = material.e * math::powi(self.thickness, 3) / (12.0 * (1.0 - nu * nu));
        let (slope_term, curvature_term) = (SLOPE * k * k, CURVATURE * k * k * k * k);
        let mut order = 0;
        let mut place = [None; 2 * STRIPS + 2];
        for (i, place) in place.iter_mut().enumerate() {
            let edge = match i / 2 {
                0 => Some(self.edges[0]),
                STRIPS => Some(self.edges[1]),
                _ => None,
            };
            let held = match edge {
                None | Some(Edge::Free) => false,
                Some(Edge::Clamped) => true,
                Some(Edge::Simple | Edge::Elastic(_)) => i % 2 == 0,
            };
            if !held {
                *place = Some(order);
                order += 1;
            }
        }
        let mut pencil = Pencil::new(order, 4);
        for strip in 0..STRIPS {
            for (s, weight) in GAUSS {
                let [value, slope, bend] = hermite(s, h);
                let share = (strip as Real + s) / STRIPS as Real;
                let compression = edges[0] + (edges[1] - edges[0]) * share;
                let w = weight * h;
                for i in 0..4 {
                    for j in 0..4 {
                        let (Some(a), Some(b)) = (place[2 * strip + i], place[2 * strip + j])
                        else {
                            continue;
                        };
                        let crossed = value[i] * bend[j] + bend[i] * value[j];
                        let energy = bend[i] * bend[j] + curvature_term * value[i] * value[j]
                            - nu * slope_term * crossed
                            + 2.0 * (1.0 - nu) * slope_term * slope[i] * slope[j];
                        pencil.add_stiffness(a, b, w * rigidity * energy);
                        let work = self.thickness * compression * slope_term;
                        pencil.add_load(a, b, w * work * value[i] * value[j]);
                    }
                }
            }
        }
        for (edge, i) in self.edges.iter().zip([1, 2 * STRIPS + 1]) {
            if let (Edge::Elastic(stiffness), Some(i)) = (edge, place[i]) {
                pencil.add_stiffness(i, i, *stiffness);
            }
        }
        let found = pencil.lowest("The plate is loose.")?;
        Ok(found.map(|(factor, _)| factor))
    }
}
