//! Linear elasticity, isotropic or orthotropic.
use crate::law::{frame, LawResponse, SolidLaw};
use crate::voigt::{inverse, strain_rotation, times, to_global, Tangent, Voigt};
use crate::{finite, invalid};
use engine_core::{EResult, Real};

/// Linear elastic law without history: σ = D ε.
#[derive(Clone, Debug, PartialEq)]
pub struct Elastic {
    d: Tangent,
}

/// Moduli of an orthotropic material along its own axes 1, 2, and 3.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orthotropic {
    /// Young's moduli E1, E2, E3, Pa.
    pub e: [Real; 3],
    /// ν12, ν23, ν31: νij is the shortening along j per stretch along i under stress along
    /// i, so νij/Ei = νji/Ej.
    pub nu: [Real; 3],
    /// Shear moduli G12, G23, G31, Pa.
    pub g: [Real; 3],
    /// Global direction of axis 1.
    pub axis: [Real; 3],
    /// Another global direction in the plane of axes 1 and 2.
    pub in_plane: [Real; 3],
}

impl Elastic {
    /// E > 0 in Pa and −1 < ν < 0.5.
    pub fn isotropic(e: Real, nu: Real) -> EResult<Self> {
        finite(&[e, nu], "Elastic constants")?;
        if e <= 0.0 || nu <= -1.0 || nu >= 0.5 {
            return Err(invalid(
                "Isotropic material: requires E > 0 and -1 < nu < 0.5.",
            ));
        }
        let shear = e / (2.0 * (1.0 + nu));
        let lame = e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu));
        let d: Tangent = std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                let volume = if i < 3 && j < 3 { lame } else { 0.0 };
                let own = match (i == j, i < 3) {
                    (true, true) => 2.0 * shear,
                    (true, false) => shear,
                    _ => 0.0,
                };
                volume + own
            })
        });
        finite(d.as_flattened(), "Elastic stiffness")?;
        Ok(Self { d })
    }
    /// Moduli above zero and Poisson ratios for which every deformation stores energy.
    pub fn orthotropic(material: &Orthotropic) -> EResult<Self> {
        let Orthotropic { e, nu, g, .. } = *material;
        finite(&[e, nu, g].concat(), "Orthotropic constants")?;
        if e.iter().chain(&g).any(|&v| v <= 0.0) {
            return Err(invalid(
                "Orthotropic material: every E and G must be greater than zero.",
            ));
        }
        let mut c = [[0.0; 6]; 6];
        for i in 0..3 {
            let j = (i + 1) % 3;
            c[i][i] = 1.0 / e[i];
            c[i][j] = -nu[i] / e[i];
            c[j][i] = c[i][j];
            c[3 + i][3 + i] = 1.0 / g[i];
        }
        let local = inverse(&c).ok_or_else(|| {
            invalid("Orthotropic material: these Poisson ratios would let it release energy; reduce them (for each pair, nu_ij² < E_i/E_j).")
        })?;
        let rotation = strain_rotation(&frame(material.axis, material.in_plane)?);
        let d = to_global(&rotation, &local);
        finite(d.as_flattened(), "Elastic stiffness")?;
        // Rounding of the rotation must not spoil the symmetry.
        Ok(Self {
            d: std::array::from_fn(|i| std::array::from_fn(|j| 0.5 * (d[i][j] + d[j][i]))),
        })
    }
}

impl SolidLaw for Elastic {
    fn kind(&self) -> &'static str {
        "solid.elastic"
    }
    fn elastic(&self) -> &Tangent {
        &self.d
    }
    fn respond(&self, strain: &Voigt, _: &[Real], _: &mut [Real]) -> EResult<LawResponse> {
        let stress = times(&self.d, strain);
        finite(&stress, "Stress")?;
        Ok(LawResponse {
            stress,
            tangent: self.d,
            plastic_strain: 0.0,
        })
    }
}
