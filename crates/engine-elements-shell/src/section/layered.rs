//! Shells made of plies: cross-laminated timber, sandwich panels, slabs of two concretes.
use super::profile::{Profile, Strip};
use super::{FreeStrain, Plane, Section};
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};

/// Elastic material with three planes of symmetry, in its own axes: 1 along the grain or the
/// stiff direction, 2 across it in the plane of the shell, and 3 along the thickness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orthotropic {
    /// `[E1, E2]`, Pa.
    pub modulus: [Real; 2],
    /// `ν12`: contraction along 2 for a unit stretch along 1 by a stress along 1.
    pub poisson: Real,
    /// `G12`, in the plane of the shell, Pa.
    pub shear: Real,
    /// `[G13, G23]`, transverse to the shell, Pa. In timber `G23` is the rolling shear.
    pub transverse_shear: [Real; 2],
    /// kg/m³.
    pub density: Real,
    /// Thermal expansion along 1 and 2, 1/K.
    pub expansion: [Real; 2],
}

impl Orthotropic {
    /// The same modulus and expansion in every direction.
    pub fn isotropic(modulus: Real, poisson: Real, density: Real, expansion: Real) -> Self {
        let shear = modulus / (2.0 * (1.0 + poisson));
        Self {
            modulus: [modulus; 2],
            poisson,
            shear,
            transverse_shear: [shear; 2],
            density,
            expansion: [expansion; 2],
        }
    }

    fn check(&self) -> EResult<()> {
        let [e1, e2] = self.modulus;
        let [g13, g23] = self.transverse_shear;
        finite(&[e1, e2, self.poisson, self.shear, g13, g23, self.density])?;
        finite(&self.expansion)?;
        if [e1, e2, self.shear, g13, g23].iter().any(|v| *v <= 0.0) || self.density < 0.0 {
            return Err(invalid(
                "Ply: the moduli must be positive and the density must not be negative.",
            ));
        }
        if self.poisson * self.poisson * e2 >= e1 {
            return Err(invalid(
                "Ply: requires nu12² < E1/E2; nu12 goes with a stress along the direction 1, so \
                 check that it is not nu21.",
            ));
        }
        Ok(())
    }

    /// Stresses `[σ1, σ2, τ12]` for the strains `[ε1, ε2, γ12]`.
    fn plane(&self) -> Plane {
        let [e1, e2] = self.modulus;
        let scale = 1.0 / (1.0 - self.poisson * self.poisson * e2 / e1);
        let cross = self.poisson * e2 * scale;
        [
            [e1 * scale, cross, 0.0],
            [cross, e2 * scale, 0.0],
            [0.0, 0.0, self.shear],
        ]
    }
}

/// Layer of one material.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ply {
    /// Its material.
    pub material: Orthotropic,
    /// m.
    pub thickness: Real,
    /// Angle from local x of the shell to the direction 1 of the material, about +z, rad.
    pub angle: Real,
}

/// Cosine and sine of the angle; exact for multiples of a right angle, so that crossed plies
/// leave no false coupling.
fn direction(angle: Real) -> [Real; 2] {
    let quarters = angle / std::f64::consts::FRAC_PI_2;
    let nearest = quarters.round();
    if (quarters - nearest).abs() < 1e-12 {
        return match nearest.rem_euclid(4.0) as u8 {
            0 => [1.0, 0.0],
            1 => [0.0, 1.0],
            2 => [-1.0, 0.0],
            _ => [0.0, -1.0],
        };
    }
    let (s, c) = math::sin_cos(angle);
    [c, s]
}

impl Ply {
    /// Rows that turn strains `[εx, εy, γxy]` of the shell into those of the material. Its
    /// transpose turns stresses of the material into those of the shell.
    fn turn(&self) -> Plane {
        let [c, s] = direction(self.angle);
        [
            [c * c, s * s, c * s],
            [s * s, c * c, -c * s],
            [-2.0 * c * s, 2.0 * c * s, c * c - s * s],
        ]
    }

    pub(super) fn strip(&self, from: Real) -> EResult<Strip> {
        self.material.check()?;
        finite(&[self.thickness, self.angle, from])?;
        if self.thickness <= 0.0 {
            return Err(invalid("Ply: the thickness must be positive."));
        }
        let (turn, own) = (self.turn(), self.material.plane());
        let half: Plane = std::array::from_fn(|i| {
            std::array::from_fn(|j| (0..3).map(|k| own[i][k] * turn[k][j]).sum())
        });
        let mut plane = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..=i {
                plane[i][j] = (0..3).map(|k| turn[k][i] * half[k][j]).sum();
                plane[j][i] = plane[i][j];
            }
        }
        let [c, s] = direction(self.angle);
        let [g1, g2] = self.material.transverse_shear;
        let cross = c * s * (g1 - g2);
        let [a1, a2] = self.material.expansion;
        let thermal = std::array::from_fn(|i| {
            (0..3)
                .map(|k| turn[k][i] * (own[k][0] * a1 + own[k][1] * a2))
                .sum()
        });
        Ok(Strip {
            from,
            to: from + self.thickness,
            plane,
            shear: [
                [c * c * g1 + s * s * g2, cross],
                [cross, s * s * g1 + c * c * g2],
            ],
            thermal,
            density: self.material.density,
        })
    }
}

/// Stresses of a ply at one height, in the axes of its material.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlyStress {
    /// Index of the ply, from the −z face.
    pub ply: usize,
    /// Height over the plane of the nodes, m.
    pub height: Real,
    /// `[σ1, σ2]`, Pa, positive in tension.
    pub normal: [Real; 2],
    /// `τ12`, Pa.
    pub shear: Real,
    /// `[τ13, τ23]`, Pa. In timber `τ23` is the rolling shear.
    pub transverse_shear: [Real; 2],
}

/// Plies glued to each other, listed from the −z face to the +z face.
///
/// Cross-laminated timber is a list of plies at 0 and π/2 with the modulus across the grain
/// and the rolling shear modulus of its boards. The transverse shear stiffness comes from the
/// shear stresses in equilibrium with the bending, so there is no factor to choose. When the
/// boards of a ply are not glued at their edges, their modulus across the grain and their
/// shear modulus in the plane must be reduced by whoever gives them.
///
/// ```
/// use engine_core::math;
/// use engine_elements_shell::section::{Laminate, Orthotropic, Ply};
/// use std::f64::consts::FRAC_PI_2;
/// let board = Orthotropic {
///     modulus: [11e9, 0.37e9],
///     poisson: 0.0,
///     shear: 0.69e9,
///     transverse_shear: [0.69e9, 0.05e9],
///     density: 420.0,
///     expansion: [5e-6, 35e-6],
/// };
/// let ply = |angle| Ply { material: board, thickness: 0.04, angle };
/// let panel = Laminate::centered(vec![ply(0.0), ply(FRAC_PI_2), ply(0.0)])?;
/// let stiffness = panel.section().stiffness();
/// // Two outer plies along x and the middle one across it.
/// let along = 11e9 * (math::powi(0.12, 3) - math::powi(0.04, 3)) / 12.0;
/// let across = 0.37e9 * math::powi(0.04, 3) / 12.0;
/// assert!((stiffness.bending[0][0] / (along + across) - 1.0).abs() < 1e-12);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Laminate {
    plies: Vec<Ply>,
    /// Heights of the faces of the plies, one more than the plies.
    faces: Vec<Real>,
    profile: Profile,
    section: Section,
}

impl Laminate {
    /// Plies whose −z face is at the height `bottom` over the plane of the nodes, usually
    /// negative.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` without plies, or for
    /// thicknesses or moduli that are not positive, a negative density, or a Poisson's ratio
    /// that no material has.
    pub fn new(plies: Vec<Ply>, bottom: Real) -> EResult<Self> {
        if plies.is_empty() {
            return Err(invalid("Laminate: give at least one ply."));
        }
        let mut faces = vec![bottom];
        let mut strips = Vec::with_capacity(plies.len());
        let mut from = bottom;
        for ply in &plies {
            let strip = ply.strip(from)?;
            from = strip.to;
            faces.push(from);
            strips.push(strip);
        }
        let (profile, section) = Profile::new(strips, vec![], 0.0)?;
        Ok(Self {
            plies,
            faces,
            profile,
            section,
        })
    }

    /// Plies whose middle is at the plane of the nodes.
    ///
    /// # Errors
    /// As [`Self::new`].
    pub fn centered(plies: Vec<Ply>) -> EResult<Self> {
        let whole: Real = plies.iter().map(|p| p.thickness).sum();
        Self::new(plies, -whole / 2.0)
    }

    /// Section for the elements.
    pub fn section(&self) -> &Section {
        &self.section
    }

    /// Heights of the faces of the plies over the plane of the nodes, from the −z face, m.
    pub fn faces(&self) -> &[Real] {
        &self.faces
    }

    /// Checks one temperature per face.
    fn temperatures(&self, rises: &[Real]) -> EResult<()> {
        if rises.len() != self.faces.len() {
            return Err(invalid(&format!(
                "Laminate: {} plies have {} faces; give the rise of temperature at each one, \
                 from the -z face.",
                self.plies.len(),
                self.faces.len()
            )));
        }
        finite(rises)
    }

    /// Free strains for the rise of temperature at each face of the plies, K, from the −z
    /// face and linear inside each ply.
    ///
    /// # Errors
    /// `ENG-E-0010` unless there is one value more than plies; `ENG-E-0008` for values that
    /// are not finite.
    pub fn free_strain(&self, rises: &[Real]) -> EResult<FreeStrain> {
        self.temperatures(rises)?;
        let free = self.profile.free_strain(|z| {
            let ply = self.faces[1..].iter().position(|to| z < *to);
            let ply = ply.unwrap_or(self.plies.len() - 1);
            let part = (z - self.faces[ply]) / (self.faces[ply + 1] - self.faces[ply]);
            rises[ply] + part * (rises[ply + 1] - rises[ply])
        });
        finite(&free.components())?;
        Ok(free)
    }

    /// Stresses at the −z face, the middle, and the +z face of each ply for the resultants
    /// `[Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy]` of a point of the shell. `rises` are the
    /// temperatures of [`Self::free_strain`] that those resultants already include, or empty
    /// without temperature.
    ///
    /// The transverse shear stresses are those in equilibrium with the bending along each
    /// axis: exact for a panel that bends into a cylinder.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for a wrong number of
    /// temperatures.
    pub fn stresses(&self, resultants: &[Real; 8], rises: &[Real]) -> EResult<Vec<PlyStress>> {
        finite(resultants)?;
        let free = if rises.is_empty() {
            FreeStrain::default()
        } else {
            self.free_strain(rises)?
        };
        let forces = std::array::from_fn(|i| resultants[i]);
        let elastic = self.profile.strains(forces);
        let free = free.components();
        let strain: [Real; 6] = std::array::from_fn(|i| elastic[i] + free[i]);
        let mut out = Vec::with_capacity(3 * self.plies.len());
        for (index, ply) in self.plies.iter().enumerate() {
            let (turn, own) = (ply.turn(), ply.material.plane());
            let [c, s] = direction(ply.angle);
            let (from, to) = (self.faces[index], self.faces[index + 1]);
            for part in [0.0, 0.5, 1.0] {
                let height = from + part * (to - from);
                let here: [Real; 3] = std::array::from_fn(|i| strain[i] + height * strain[3 + i]);
                let mut strains = turn.map(|row| crate::matrices::dot(&row, &here));
                if !rises.is_empty() {
                    let rise = rises[index] + part * (rises[index + 1] - rises[index]);
                    for (strain, expansion) in strains.iter_mut().zip(ply.material.expansion) {
                        *strain -= expansion * rise;
                    }
                }
                let [first, second, shear] = own.map(|row| crate::matrices::dot(&row, &strains));
                let [x, y] = self
                    .profile
                    .flow(height)
                    .map(|row| row[0] * resultants[6] + row[1] * resultants[7]);
                let stress = PlyStress {
                    ply: index,
                    height,
                    normal: [first, second],
                    shear,
                    transverse_shear: [c * x + s * y, c * y - s * x],
                };
                finite(&[first, second, shear])?;
                finite(&stress.transverse_shear)?;
                out.push(stress);
            }
        }
        Ok(out)
    }
}
