//! u_r=−Krr⁻¹Kra u_a+Krr⁻¹fr; closed forms and energy projection.
use crate::{
    finite,
    geometry::{multiply, Geometry},
    positive, EulerFrame3D, Matrix, PLANES,
};
use engine_core::{EResult, EngineError, Real};

/// Torsion and moment releases about local x,y,z at i and j.
/// Does not release translations. Released nodal rotations remain disconnected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MomentReleases {
    /// End i: `[T,My,Mz]`, true releases the component.
    pub i: [bool; 3],
    /// End j: `[T,My,Mz]`, true releases the component.
    pub j: [bool; 3],
}
impl MomentReleases {
    pub(crate) fn transform(self, l: Real, phi: [Real; 2]) -> EResult<Matrix> {
        let mut h = [[0.0; 12]; 12];
        for (i, row) in h.iter_mut().enumerate() {
            row[i] = 1.0;
        }
        for (((ids, sign), axis), phi) in PLANES.into_iter().zip([2, 1]).zip(phi) {
            let both = self.i[axis] && self.j[axis];
            let coefficient = finite(
                if both {
                    1.0 / l
                } else {
                    1.5 / l / (1.0 + phi / 4.0)
                },
                "Condensation 1/L",
            )?;
            for (released, r, other) in [
                (self.i[axis], ids[1], ids[3]),
                (self.j[axis], ids[3], ids[1]),
            ] {
                if released {
                    h[r] = [0.0; 12];
                    h[r][ids[0]] = -sign * coefficient;
                    h[r][ids[2]] = sign * coefficient;
                    if !both {
                        h[r][other] = -(2.0 - phi) / (4.0 + phi);
                    }
                }
            }
        }
        for (released, r, other) in [(self.i[0], 3, 9), (self.j[0], 9, 3)] {
            if released {
                h[r] = [0.0; 12];
                if !(self.i[0] && self.j[0]) {
                    h[r][other] = 1.0;
                }
            }
        }
        Ok(h)
    }
}
pub(crate) fn torsion_equilibrium(
    beam: &EulerFrame3D,
    length: Real,
    f: &[Real; 12],
) -> EResult<()> {
    let net = finite(f[3] + f[9], "Net torque")?.abs();
    // The scale is used only with torsion released at both ends; its guard
    // must not reject finite loads on elements without that double release.
    if !(beam.releases.i[0] && beam.releases.j[0]) {
        return Ok(());
    }
    // Tolerance relative to the load scale: local projection rounding
    // leaves mx≈1e-16·|q| instead of 0 (J4 r6: false ENG-E-0006).
    // Scale in N·m: moments of f (N·m) and forces of f (N) times length (N·m);
    // magnitudes with different units are not summed. Local moment rounding
    // comes from projecting loads whose effects appear as shear forces.
    let moments = [3, 4, 5, 9, 10, 11]
        .iter()
        .fold(0.0_f64, |a, &i| a.max(f[i].abs()));
    let forces = [0, 1, 2, 6, 7, 8]
        .iter()
        .fold(0.0_f64, |a, &i| a.max(f[i].abs()));
    let force_scale = finite(length * forces, "L·forces scale")?;
    let scale = finite(moments.max(force_scale), "Torsional scale")?;
    if net > 1e-12 * scale {
        return Err(EngineError::new(
            "ENG-E-0006",
            "Torsion released at both ends: net torsional load is unbalanced.",
        ));
    }
    Ok(())
}
pub(crate) fn load(beam: &EulerFrame3D, g: &Geometry, f: &[Real; 12]) -> EResult<[Real; 12]> {
    torsion_equilibrium(beam, g.length, f)?;
    force(
        f,
        &beam
            .releases
            .transform(g.length, beam.shear_ratios(g.length)?)?,
    )
}
pub(crate) fn displacements(
    beam: &EulerFrame3D,
    g: &Geometry,
    u: &[Real; 12],
    f: &[Real; 12],
) -> EResult<[Real; 12]> {
    torsion_equilibrium(beam, g.length, f)?;
    let mut d = multiply(
        &beam
            .releases
            .transform(g.length, beam.shear_ratios(g.length)?)?,
        u,
    )?;
    let planes = PLANES.into_iter().zip([beam.eiz, beam.eiy]);
    for (((ids, _), ei), phi) in planes.zip(beam.shear_ratios(g.length)?) {
        let axis = ids[1] - 3;
        let ri = beam.releases.i[axis];
        let rj = beam.releases.j[axis];
        if !ri && !rj {
            continue;
        }
        let b = positive(ei / g.length, "EI/L")?;
        if ri && rj {
            let fi = finite(f[ids[1]] / b, "fi/(EI/L)")?;
            let fj = finite(f[ids[3]] / b, "fj/(EI/L)")?;
            // Shear adds Φ/12 to the four entries of the inverse.
            let shear = (fi + fj) * (phi / 12.0);
            d[ids[1]] = finite(
                d[ids[1]] + fi / 3.0 - fj / 6.0 + shear,
                "Recovered rotation i",
            )?;
            d[ids[3]] = finite(
                d[ids[3]] + fj / 3.0 - fi / 6.0 + shear,
                "Recovered rotation j",
            )?;
        } else {
            let r = if ri { ids[1] } else { ids[3] };
            d[r] = finite(
                d[r] + f[r] / positive((4.0 + phi) * b / (1.0 + phi), "4EI/L")?,
                "Recovered released rotation",
            )?;
        }
    }
    let ri = beam.releases.i[0];
    let rj = beam.releases.j[0];
    if ri || rj {
        let a = positive(beam.gj / g.length, "GJ/L")?;
        if ri && rj {
            // Pseudoinverse in the zero-mean-rotation subspace.
            d[3] = finite((f[3] / a) / 2.0, "Torsional rotation i")?;
            d[9] = -d[3];
        } else {
            let r = if ri { 3 } else { 9 };
            d[r] = finite(d[r] + f[r] / a, "Released torsional rotation")?;
        }
    }
    Ok(d)
}
pub(crate) fn force<const N: usize>(f: &[Real; N], h: &[[Real; N]; N]) -> EResult<[Real; N]> {
    let mut out = [0.0; N];
    for (i, v) in out.iter_mut().enumerate() {
        *v = finite((0..N).map(|r| h[r][i] * f[r]).sum(), "Transformed load")?;
    }
    Ok(out)
}
pub(crate) fn project<const N: usize>(
    m: &[[Real; N]; N],
    h: &[[Real; N]; N],
) -> EResult<[[Real; N]; N]> {
    let mut mh = [[0.0; N]; N];
    for (r, row) in mh.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = finite((0..N).map(|a| m[r][a] * h[a][j]).sum(), "M H")?;
        }
    }
    let mut out = [[0.0; N]; N];
    for i in 0..N {
        for j in 0..=i {
            let v = finite((0..N).map(|a| h[a][i] * mh[a][j]).sum(), "Hᵀ M H")?;
            out[i][j] = v;
            out[j][i] = v;
        }
    }
    Ok(out)
}
