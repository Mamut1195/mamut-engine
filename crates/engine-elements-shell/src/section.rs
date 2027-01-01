//! Stiffness, mass, and free strains of a shell per unit area: homogeneous, layered, ribbed,
//! or given by its matrices.
//!
//! Everything refers to the plane of the nodes, `z = 0`, with the local axes of the shell:
//! `z` grows along its normal. Resultants and strains keep the order `[x, y, xy]`, with the
//! engineering shear strain `γxy` and the twist `κxy = −2 w,xy`. A section whose centroid is
//! not on the plane of the nodes couples forces and moments.
//!
//! Derivations in `provenance/ENG-ELM-015.md`.
mod faced;
mod layered;
mod profile;
mod ribbed;
mod softened;

pub use faced::Faced;
pub use layered::{Laminate, Orthotropic, Ply, PlyStress};
pub use ribbed::{Deck, Rib, RibbedSlab};
pub use softened::Softening;

use crate::{finite, invalid, matrices::solve};
use engine_core::math;
use engine_core::{EResult, Real};

/// Symmetric matrix over `[x, y, xy]`.
pub type Plane = [[Real; 3]; 3];

/// Elastic matrices of a shell per unit width: `N = A ε + B κ`, `M = B ε + D κ`, `V = S γ`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stiffness {
    /// `A`, forces for strains of the plane of the nodes, N/m.
    pub membrane: Plane,
    /// `B`, forces for curvatures and moments for strains, N.
    pub coupling: Plane,
    /// `D`, moments for curvatures about the plane of the nodes, N·m.
    pub bending: Plane,
    /// `S` over `[x, y]`, transverse shear forces for shear strains, N/m.
    pub shear: [[Real; 2]; 2],
}

/// Mass of a shell per unit area and its moments about the plane of the nodes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AreaMass {
    /// `∫ρ dz`, kg/m².
    pub total: Real,
    /// `∫ρz dz`, kg/m.
    pub first_moment: Real,
    /// `∫ρz² dz`, kg.
    pub second_moment: Real,
}

/// Strains that a shell takes when nothing holds it, as those of temperature or shrinkage.
/// The curvature is that of the rotations: `κx = θy,x`, positive when the +z face stretches.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FreeStrain {
    /// `[εx, εy, γxy]` of the plane of the nodes.
    pub membrane: [Real; 3],
    /// `[κx, κy, κxy]`, 1/m.
    pub curvature: [Real; 3],
}

impl FreeStrain {
    /// Those of a homogeneous shell centered on its nodes, whose temperature rises by
    /// `bottom` on the −z face and by `top` on the +z face, linearly between them.
    /// `expansion` is the coefficient in 1/K.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for a thickness that is not
    /// positive.
    pub fn homogeneous(
        expansion: Real,
        thickness: Real,
        [bottom, top]: [Real; 2],
    ) -> EResult<Self> {
        finite(&[expansion, thickness, bottom, top])?;
        if thickness <= 0.0 {
            return Err(invalid("Free strain: the thickness must be positive."));
        }
        let mean = expansion * (bottom + top) / 2.0;
        let slope = expansion * (top - bottom) / thickness;
        finite(&[mean, slope])?;
        Ok(Self {
            membrane: [mean, mean, 0.0],
            curvature: [slope, slope, 0.0],
        })
    }

    pub(crate) fn components(&self) -> [Real; 6] {
        let ([a, b, c], [d, e, f]) = (self.membrane, self.curvature);
        [a, b, c, d, e, f]
    }

    /// Mean stretch of the plane, which the rigid arms of a warped element follow.
    pub(crate) fn arm_rate(&self) -> Real {
        (self.membrane[0] + self.membrane[1]) / 2.0
    }

    pub(crate) fn of([a, b, c, d, e, f]: [Real; 6]) -> Self {
        Self {
            membrane: [a, b, c],
            curvature: [d, e, f],
        }
    }
}

/// Elastic section of a shell per unit area. [`Shell::with_section`](crate::Shell::with_section)
/// and [`Triangle::with_section`](crate::Triangle::with_section) take it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    /// Symmetric 9×9: membrane, bending, shear, and normal rotation.
    pub(crate) moduli: [[Real; 9]; 9],
    /// Product of the two Poisson's ratios of the membrane.
    pub(crate) poisson_squared: Real,
    /// Membrane strains that a curvature gives when no membrane force acts, `−A⁻¹B`; `None`
    /// without coupling.
    pub(crate) follow: Option<Plane>,
    /// Mass per area.
    pub(crate) mass: Real,
    pub(crate) first_moment: Real,
    /// Thickness of a homogeneous shell with the same mass and second moment.
    pub(crate) inertia_thickness: Real,
}

impl Section {
    /// Homogeneous and isotropic, centered on its nodes, with 5/6 of the thickness in shear.
    pub(crate) fn isotropic(e: Real, nu: Real, t: Real, density: Real) -> EResult<Self> {
        finite(&[e, nu, t, density])?;
        if e <= 0.0 || t <= 0.0 || density < 0.0 || nu <= -1.0 || nu >= 0.5 {
            return Err(invalid(
                "Shell: requires E > 0, -1 < nu < 0.5, thickness > 0, and rho >= 0.",
            ));
        }
        let plane = e / (1.0 - nu * nu);
        let shear = e / (2.0 * (1.0 + nu));
        let mut d = [[0.0; 9]; 9];
        for (at, scale) in [(0, t), (3, t * t * t / 12.0)] {
            d[at][at] = plane * scale;
            d[at + 1][at + 1] = plane * scale;
            d[at][at + 1] = nu * plane * scale;
            d[at + 1][at] = nu * plane * scale;
            d[at + 2][at + 2] = shear * scale;
        }
        d[6][6] = 5.0 / 6.0 * shear * t;
        d[7][7] = d[6][6];
        d[8][8] = shear * t;
        Ok(Self {
            moduli: d,
            poisson_squared: nu * nu,
            follow: None,
            mass: density * t,
            first_moment: 0.0,
            inertia_thickness: t,
        })
    }

    /// Section with known matrices, for what the other constructors do not cover: a slab with
    /// voids, a tested panel, a cracked slab with a different stiffness each way.
    ///
    /// The normal rotation of the nodes is tied to the shell with the in-plane shear
    /// stiffness `membrane[2][2]`.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for matrices that are not
    /// symmetric or not positive definite, a negative mass, or moments that no mass has.
    pub fn from_stiffness(stiffness: &Stiffness, mass: AreaMass) -> EResult<Self> {
        let Stiffness {
            membrane,
            coupling,
            bending,
            shear,
        } = stiffness;
        for m in [membrane, coupling, bending] {
            finite(m.as_flattened())?;
        }
        finite(shear.as_flattened())?;
        finite(&[mass.total, mass.first_moment, mass.second_moment])?;
        let mut d = [[0.0; 9]; 9];
        for i in 0..3 {
            for j in 0..3 {
                d[i][j] = membrane[i][j];
                d[i][3 + j] = coupling[i][j];
                d[3 + j][i] = coupling[i][j];
                d[3 + i][3 + j] = bending[i][j];
            }
        }
        for i in 0..2 {
            for j in 0..2 {
                d[6 + i][6 + j] = shear[i][j];
            }
        }
        d[8][8] = membrane[2][2];
        check_positive(&d)?;
        // The rounding of whoever computed the matrices must not leave the element unsymmetric.
        let given = d;
        let d: [[Real; 9]; 9] =
            std::array::from_fn(|i| std::array::from_fn(|j| (given[i][j] + given[j][i]) / 2.0));
        // The coupling itself may be unsymmetric only by that rounding.
        let size = |i: usize, j: usize| math::sqrt(d[i][i] * d[3 + j][3 + j]);
        for i in 0..3 {
            for j in 0..i {
                if (d[i][3 + j] - d[j][3 + i]).abs() > SYMMETRY * size(i, j).max(size(j, i)) {
                    return Err(invalid("Section: the coupling matrix must be symmetric."));
                }
            }
        }
        let AreaMass {
            total,
            first_moment,
            second_moment,
        } = mass;
        if total < 0.0
            || second_moment < 0.0
            || first_moment * first_moment > total * second_moment * (1.0 + 1e-9)
        {
            return Err(invalid(
                "Section: the mass must not be negative, and its first moment squared must not \
                 exceed the mass times the second moment.",
            ));
        }
        let follow = if coupling.as_flattened().iter().all(|v| *v == 0.0) {
            None
        } else {
            let strains = solve(*membrane, *coupling)?;
            Some(strains.map(|row| row.map(|v| -v)))
        };
        Ok(Self {
            moduli: d,
            poisson_squared: membrane[0][1] * membrane[0][1] / (membrane[0][0] * membrane[1][1]),
            follow,
            mass: total,
            first_moment,
            inertia_thickness: if total > 0.0 {
                math::sqrt(12.0 * second_moment / total)
            } else {
                0.0
            },
        })
    }

    /// The matrices of the section.
    pub fn stiffness(&self) -> Stiffness {
        let d = &self.moduli;
        let block = |row: usize, col: usize| {
            std::array::from_fn(|i| std::array::from_fn(|j| d[row + i][col + j]))
        };
        Stiffness {
            membrane: block(0, 0),
            coupling: block(0, 3),
            bending: block(3, 3),
            shear: [[d[6][6], d[6][7]], [d[7][6], d[7][7]]],
        }
    }

    /// Mass per unit area, kg/m².
    pub fn mass_per_area(&self) -> Real {
        self.mass
    }

    /// Resultants that hold a free strain back: `D [ε, κ]`, with nothing in shear.
    pub(crate) fn held(&self, free: &FreeStrain) -> [Real; 9] {
        let strain = free.components();
        std::array::from_fn(|i| (0..6).map(|j| self.moduli[i][j] * strain[j]).sum())
    }
}

/// Largest difference between two symmetric entries, over the size of their diagonal.
const SYMMETRY: Real = 1e-9;

/// Checks that the 9×9 is symmetric and positive definite, by elimination with its diagonal
/// scaled to one: the entries have different units.
fn check_positive(d: &[[Real; 9]; 9]) -> EResult<()> {
    let bad = || {
        invalid(
            "Section: the stiffness must be symmetric and positive definite; check the units, \
             the signs, and that every direction has some stiffness.",
        )
    };
    if (0..9).any(|i| d[i][i] <= 0.0) {
        return Err(bad());
    }
    let size: [Real; 9] = std::array::from_fn(|i| math::sqrt(d[i][i]));
    let mut a: [[Real; 9]; 9] =
        std::array::from_fn(|i| std::array::from_fn(|j| d[i][j] / size[i] / size[j]));
    if (0..81).any(|at| (a[at / 9][at % 9] - a[at % 9][at / 9]).abs() > SYMMETRY) {
        return Err(bad());
    }
    for k in 0..9 {
        if a[k][k] <= 1e-12 {
            return Err(bad());
        }
        let pivot = a[k];
        for row in &mut a[k + 1..] {
            let factor = row[k] / pivot[k];
            for (value, above) in row.iter_mut().zip(pivot) {
                *value -= factor * above;
            }
        }
    }
    Ok(())
}
