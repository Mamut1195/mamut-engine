//! Stiffness of a wall in its plane: bending plus shear, solid or with openings.
//!
//! [`Wall`] is a solid wall. For openings there are two methods:
//! [`replace_bands`] is the one by hand, that takes away the band of the openings and puts its
//! piers back, and [`Perforated`] solves the piers joined by their lintels, which also gives
//! the forces of each one. Neither includes cracks: the caller reduces the moduli.
//!
//! ```
//! use engine_design::masonry::stiffness::*;
//! let masonry = Elastic { young: 2e9, shear: 0.8e9 };
//! let wall = Wall::rectangle(2.5, 4.0, 0.15)?;
//! let cantilever = wall.stiffness(&masonry, false)?;
//! let fixed = wall.stiffness(&masonry, true)?;
//! let door = Opening { from: 1.5, to: 2.4, sill: 0.0, head: 2.1 };
//! let open = Perforated { length: 4.0, height: 2.5, thickness: 0.15, openings: vec![door] };
//! let joined = open.joined(&masonry)?;
//! assert!(cantilever < fixed && joined.stiffness < fixed);
//! let shears: f64 = joined.piers.iter().map(|pier| pier.shear).sum();
//! assert!((shears - 1.0).abs() < 1e-9);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Elastic masonry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Elastic {
    /// Modulus of elasticity, Pa.
    pub young: Real,
    /// Shear modulus, Pa.
    pub shear: Real,
}

/// Wall of constant section, for bending in its plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wall {
    /// Height, m.
    pub height: Real,
    /// Second moment of area, m⁴, with the flanges that work with it.
    pub inertia: Real,
    /// Area that works in shear, m²: five sixths of a rectangle.
    pub shear_area: Real,
}

/// Rectangular hole in a wall, measured from its lower corner at one end, m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opening {
    /// Where it starts along the wall.
    pub from: Real,
    /// Where it ends.
    pub to: Real,
    /// Height of its lower side; zero for a door.
    pub sill: Real,
    /// Height of its upper side.
    pub head: Real,
}

/// Wall of one story with openings, fixed at its base.
#[derive(Clone, Debug, PartialEq)]
pub struct Perforated {
    /// Length, m.
    pub length: Real,
    /// Height, m.
    pub height: Real,
    /// Thickness, m.
    pub thickness: Real,
    /// Openings in order, with some wall at each side and above.
    pub openings: Vec<Opening>,
}

/// Forces of a pier for a unit load on the whole wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PierShare {
    /// Middle of the pier along the wall, m.
    pub center: Real,
    /// Length of the pier, m.
    pub length: Real,
    /// Heights between which it bends, m.
    pub between: [Real; 2],
    /// Shear, N.
    pub shear: Real,
    /// Compression that the lateral load adds, N; negative lifts it. The load pushes toward
    /// the far end of the wall.
    pub compression: Real,
    /// Moment at the lower and the upper of those heights, N·m, positive when each bends the
    /// pier as a fixed end does.
    pub moments: [Real; 2],
}

/// Wall with openings solved as piers joined by lintels.
#[derive(Clone, Debug, PartialEq)]
pub struct Joined {
    /// Force that moves its top 1 m, N/m.
    pub stiffness: Real,
    /// Its piers, in order, for a shear of 1 N at its top.
    pub piers: Vec<PierShare>,
    /// The same piers for a moment of 1 N·m at its top without shear, from the story above. It
    /// arrives as stresses that change in a line along the wall.
    pub tipped: Vec<PierShare>,
}

/// Gravity that goes down through a pier.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carried {
    /// Part of a uniform load on the top of the wall: up to the middle of each opening.
    pub share: Real,
    /// Area of wall above the pier in that part, m².
    pub above: Real,
}

/// Band of a wall that has openings: the stiffness of the solid band, and that of its piers
/// together, N/m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// Band as if it were solid.
    pub solid: Real,
    /// Sum of its piers.
    pub piers: Real,
}

impl Joined {
    /// Forces of each pier with this shear, N, and moment, N·m, at the top of the wall.
    pub fn under(&self, shear: Real, moment: Real) -> Vec<PierShare> {
        let sum = |a: Real, b: Real| shear * a + moment * b;
        let piers = self.piers.iter().zip(&self.tipped);
        piers
            .map(|(one, two)| PierShare {
                shear: sum(one.shear, two.shear),
                compression: sum(one.compression, two.compression),
                moments: [0, 1].map(|i| sum(one.moments[i], two.moments[i])),
                ..*one
            })
            .collect()
    }
}

impl Elastic {
    fn check(&self) -> EResult<()> {
        positive(self.young, "masonry modulus (Pa)")?;
        positive(self.shear, "masonry shear modulus (Pa)").map(|_| ())
    }
}

impl Wall {
    /// Rectangular wall.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn rectangle(height: Real, length: Real, thickness: Real) -> EResult<Self> {
        positive(length, "wall length (m)")?;
        positive(thickness, "wall thickness (m)")?;
        Ok(Self {
            height: positive(height, "wall height (m)")?,
            inertia: thickness * length * length * length / 12.0,
            shear_area: thickness * length * 5.0 / 6.0,
        })
    }

    /// Force that moves its top 1 m with a fixed base, N/m. With `fixed_top` the top does not
    /// turn, as under a stiff lintel; without it the wall is a cantilever.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn stiffness(&self, masonry: &Elastic, fixed_top: bool) -> EResult<Real> {
        masonry.check()?;
        let h = positive(self.height, "wall height (m)")?;
        let bending = masonry.young * positive(self.inertia, "wall inertia (m⁴)")?;
        let shear = masonry.shear * positive(self.shear_area, "wall shear area (m²)")?;
        let restraint = if fixed_top { 12.0 } else { 3.0 };
        Ok(1.0 / (h * h * h / (restraint * bending) + h / shear))
    }
}

/// Stiffness of a wall with openings from the solid one: the flexibility of each band leaves
/// and that of its piers enters. `solid` and the bands take the end conditions that the
/// caller chose.
///
/// It is a rule by hand. It does not see how stiff the lintels are, so check it against
/// [`Perforated::joined`] when the walls of a story differ much.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range, or bands that leave no flexibility.
pub fn replace_bands(solid: Real, bands: &[Band]) -> EResult<Real> {
    let mut flexibility = 1.0 / positive(solid, "wall stiffness (N/m)")?;
    for band in bands {
        flexibility += 1.0 / positive(band.piers, "stiffness of the piers (N/m)")?
            - 1.0 / positive(band.solid, "stiffness of the solid band (N/m)")?;
    }
    if flexibility <= 0.0 {
        return Err(invalid(
            "The solid bands are more flexible than the whole wall: check their heights.",
        ));
    }
    Ok(1.0 / flexibility)
}

/// Pier between openings, with the wall below and above it.
struct Pier {
    center: Real,
    length: Real,
    between: [Real; 2],
    /// Length of the wall below and above that goes with it: up to the middle of each opening
    /// at its sides, unless it is a door.
    wide: [Real; 2],
    /// Ends along the wall of that length above.
    top: [Real; 2],
}

/// Force of a bar per unit of displacement and rotation of its ends: `[d₀, s₀, d₁, s₁]`, with
/// the slopes in the direction of the displacements.
fn bar(length: Real, bending: Real, shear: Real) -> [[Real; 4]; 4] {
    let l = length;
    let phi = 12.0 * bending / (shear * l * l);
    let k = bending / (l * l * l * (1.0 + phi));
    let (near, far) = ((4.0 + phi) * l * l, (2.0 - phi) * l * l);
    let s = 6.0 * l;
    [
        [12.0, s, -12.0, s],
        [s, near, -s, far],
        [-12.0, -s, 12.0, -s],
        [s, far, -s, near],
    ]
    .map(|row| row.map(|v| k * v))
}

impl Perforated {
    /// Solves the piers between openings, with the lintels above them.
    ///
    /// Piers bend, shear, and stretch, and so does the wall below and above each one, as long
    /// as the pier plus half of the openings at its sides. Lintels bend and shear along their
    /// openings, and join the piers at half their depth. The base is fixed and the top moves
    /// all at once. A pier goes from the mean sill to the mean head of the openings at its
    /// sides.
    ///
    /// Against plane stress, the stiffness of six walls came out between 9 % less and 4 % more.
    /// A slab that does not stretch along the top makes them stiffer than this, most of all
    /// when the lintels are shallow.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, openings out of order, or one
    /// that reaches an end or the top of the wall.
    pub fn joined(&self, masonry: &Elastic) -> EResult<Joined> {
        masonry.check()?;
        let piers = self.piers()?;
        let (e, g, t) = (masonry.young, masonry.shear, self.thickness);
        let bend = |length: Real, depth: Real| {
            let inertia = t * depth * depth * depth / 12.0;
            bar(length, e * inertia, g * t * depth * 5.0 / 6.0)
        };
        // Pieces of each pier from the base up, as height and length: the wall below, the
        // pier, and the wall above up to the lintels and from them to the top.
        let chains: Vec<Vec<[Real; 2]>> = piers
            .iter()
            .map(|pier| {
                let [low, high] = pier.between;
                let half = (self.height - high) / 2.0;
                let [below, above] = pier.wide;
                let all = [
                    [low, below],
                    [high - low, pier.length],
                    [half, above],
                    [half, above],
                ];
                all.into_iter().filter(|piece| piece[0] > 0.0).collect()
            })
            .collect();
        // Degrees of freedom: the displacement of the top; the rise of each pier; and the
        // displacement and slope of the upper end of each piece. A slope moves the top forward
        // and lowers what is ahead.
        let count = piers.len();
        let mut size = 1 + count;
        let nodes: Vec<Vec<[usize; 2]>> = chains
            .iter()
            .map(|chain| {
                let mut ends = Vec::with_capacity(chain.len());
                for i in 0..chain.len() {
                    let top = i + 1 == chain.len();
                    ends.push([if top { 0 } else { size }, size + 1]);
                    size += 2;
                }
                ends
            })
            .collect();
        let mut matrix = vec![vec![0.0; size]; size];
        let mut add = |k: [[Real; 4]; 4], ends: &[Vec<(usize, Real)>; 4]| {
            for (row, forces) in ends.iter().zip(k) {
                for (column, stiffness) in ends.iter().zip(forces) {
                    for (i, a) in row {
                        for (j, b) in column {
                            matrix[*i][*j] += a * stiffness * b;
                        }
                    }
                }
            }
        };
        for (chain, ends) in chains.iter().zip(&nodes) {
            let mut below = [vec![], vec![]];
            for ([length, depth], [moved, slope]) in chain.iter().zip(ends) {
                let above = [vec![(*moved, 1.0)], vec![(*slope, 1.0)]];
                let [u0, s0] = below;
                let [u1, s1] = above.clone();
                add(bend(*length, *depth), &[u0, s0, u1, s1]);
                below = above;
            }
        }
        for (i, hole) in self.openings.iter().enumerate() {
            let joint = |i: usize| nodes[i][nodes[i].len() - 2][1];
            let (left, right) = (piers[i].length / 2.0, piers[i + 1].length / 2.0);
            let ends = [
                vec![(1 + i, 1.0), (joint(i), -left)],
                vec![(joint(i), -1.0)],
                vec![(2 + i, 1.0), (joint(i + 1), right)],
                vec![(joint(i + 1), -1.0)],
            ];
            add(bend(hole.to - hole.from, self.height - hole.head), &ends);
        }
        let axial: Vec<Real> = chains
            .iter()
            .map(|chain| {
                // The rise that counts is that of the lintels: the last piece is above them.
                let pieces = &chain[..chain.len().saturating_sub(1).max(1)];
                e * t / pieces.iter().map(|[h, l]| h / l).sum::<Real>()
            })
            .collect();
        for (i, stiffness) in axial.iter().enumerate() {
            matrix[1 + i][1 + i] += stiffness;
            // The top moves with all the others: its own displacement only has to stay at zero.
            if let Some([_, slope]) = nodes[i].last() {
                matrix[slope - 1][slope - 1] = 1.0;
            }
        }
        let mut shear = vec![0.0; size];
        shear[0] = 1.0;
        // 12 (x − L/2) / L³ per length, down, over the part of the top that each pier carries.
        let mut moment = vec![0.0; size];
        let middle = self.length / 2.0;
        let cube = self.length * self.length * self.length;
        for (i, pier) in piers.iter().enumerate() {
            let [a, b] = pier.top.map(|x| x - middle);
            let down = 6.0 * (b * b - a * a) / cube;
            let own = 4.0 * (b * b * b - a * a * a) / cube;
            moment[1 + i] = -down;
            if let Some([_, slope]) = nodes[i].last() {
                moment[*slope] = own + (middle - pier.center) * down;
            }
        }
        let [moved, turned] = solve(matrix, [shear, moment]);
        if !(moved[0].is_finite() && moved[0] > 0.0) {
            return Err(invalid(
                "The wall with openings has no stiffness: check its dimensions and moduli.",
            ));
        }
        let shares = |moved: &[Real]| -> Vec<PierShare> {
            let share = |(i, pier): (usize, &Pier)| {
                let at = usize::from(pier.between[0] > 0.0);
                let [u1, s1] = nodes[i][at].map(|dof| moved[dof]);
                let [u0, s0] = if at == 0 {
                    [0.0; 2]
                } else {
                    nodes[i][0].map(|dof| moved[dof])
                };
                let ends = [u0, s0, u1, s1];
                let [height, depth] = chains[i][at];
                let force = bend(height, depth)
                    .map(|row| row.iter().zip(ends).map(|(k, d)| k * d).sum::<Real>());
                PierShare {
                    center: pier.center,
                    length: pier.length,
                    between: pier.between,
                    shear: force[2],
                    compression: -axial[i] * moved[1 + i],
                    moments: [-force[1], -force[3]],
                }
            };
            piers.iter().enumerate().map(share).collect()
        };
        Ok(Joined {
            stiffness: 1.0 / moved[0],
            piers: shares(&moved),
            tipped: shares(&turned),
        })
    }

    /// What each pier carries down, in order.
    ///
    /// # Errors
    /// As [`Self::joined`].
    pub fn carried(&self) -> EResult<Vec<Carried>> {
        let above = |i: usize, pier: &Pier| {
            let sides = [i.checked_sub(1), Some(i)].into_iter().flatten();
            let holes = sides.filter_map(|side| self.openings.get(side));
            let over = holes.map(|hole| (hole.to - hole.from) / 2.0 * (self.height - hole.head));
            pier.length * (self.height - pier.between[1]) + over.sum::<Real>()
        };
        let piers = self.piers()?;
        let carried = piers.iter().enumerate().map(|(i, pier)| Carried {
            share: (pier.top[1] - pier.top[0]) / self.length,
            above: above(i, pier),
        });
        Ok(carried.collect())
    }

    fn piers(&self) -> EResult<Vec<Pier>> {
        positive(self.length, "wall length (m)")?;
        positive(self.height, "wall height (m)")?;
        positive(self.thickness, "wall thickness (m)")?;
        let mut from = 0.0;
        for hole in &self.openings {
            for value in [hole.from, hole.to, hole.sill, hole.head] {
                finite(value, "side of an opening (m)")?;
            }
            if hole.from <= from || hole.to <= hole.from || hole.to >= self.length {
                return Err(invalid(
                    "Openings go in order along the wall, with some wall at both sides of each.",
                ));
            }
            if hole.sill < 0.0 || hole.head <= hole.sill || hole.head >= self.height {
                return Err(invalid(
                    "An opening goes from its sill up to its head, below the top of the wall.",
                ));
            }
            from = hole.to;
        }
        if self.openings.is_empty() {
            return Ok(vec![Pier {
                center: self.length / 2.0,
                length: self.length,
                between: [0.0, self.height],
                wide: [self.length; 2],
                top: [0.0, self.length],
            }]);
        }
        let last = self.openings.len();
        Ok((0..=last)
            .map(|i| {
                let before = i.checked_sub(1).map(|i| &self.openings[i]);
                let after = self.openings.get(i);
                let start = before.map_or(0.0, |hole| hole.to);
                let end = after.map_or(self.length, |hole| hole.from);
                let mean = |side: fn(&Opening) -> Real| {
                    let sides = [before, after].into_iter().flatten().map(side);
                    sides.sum::<Real>() / if i == 0 || i == last { 1.0 } else { 2.0 }
                };
                let sides = || [before, after].into_iter().flatten();
                let half = |hole: &Opening| (hole.to - hole.from) / 2.0;
                let below = sides().filter(|hole| hole.sill > 0.0).map(half);
                let length = end - start;
                Pier {
                    wide: [
                        length + below.sum::<Real>(),
                        length + sides().map(half).sum::<Real>(),
                    ],
                    top: [
                        start - before.map_or(0.0, half),
                        end + after.map_or(0.0, half),
                    ],
                    center: (start + end) / 2.0,
                    length,
                    between: [mean(|hole| hole.sill), mean(|hole| hole.head)],
                }
            })
            .collect())
    }
}

/// Solves a symmetric positive definite system by Cholesky; a matrix that is not gives NaN.
fn solve<const M: usize>(mut a: Vec<Vec<Real>>, mut loads: [Vec<Real>; M]) -> [Vec<Real>; M] {
    let n = a.len();
    for j in 0..n {
        for i in j..n {
            let used: Real = (0..j).map(|k| a[i][k] * a[j][k]).sum();
            let left = a[i][j] - used;
            a[i][j] = if i == j {
                math::sqrt(left)
            } else {
                left / a[j][j]
            };
        }
    }
    for b in &mut loads {
        for j in 0..n {
            let used: Real = (0..j).map(|k| a[j][k] * b[k]).sum();
            b[j] = (b[j] - used) / a[j][j];
        }
        for j in (0..n).rev() {
            let used: Real = (j + 1..n).map(|k| a[k][j] * b[k]).sum();
            b[j] = (b[j] - used) / a[j][j];
        }
    }
    loads
}
