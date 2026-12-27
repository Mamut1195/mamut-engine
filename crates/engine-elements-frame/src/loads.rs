//! ∫ Hᵀq + H′ᵀmz dx; local f_eq, fully restrained ends = −f_eq.
use crate::{finite, geometry::Geometry, span::LocalLoad, unsupported, vector, EulerFrame2D};
use engine_contracts::MemberLoad;
use engine_core::{EResult, Real};

/// Loads of one member: uniform intensities `[qx,qy,mz]` and the rest, in local axes.
#[derive(Default)]
pub(crate) struct Loads {
    pub uniform: [Real; 3],
    pub others: Vec<LocalLoad>,
}
impl Loads {
    pub fn new(g: &Geometry, loads: &[MemberLoad]) -> EResult<Self> {
        let mut out = Self::default();
        for load in loads {
            match plane(g, load)? {
                Some(other) => out.others.push(other),
                None => {
                    for (sum, value) in out.uniform.iter_mut().zip(components(g, load)?) {
                        *sum = finite(*sum + value, "Sum of uniform loads")?;
                    }
                }
            }
        }
        Ok(out)
    }
    /// Equivalent nodal forces of all the loads, before releases.
    pub fn vector(&self, l: Real, beam: &EulerFrame2D) -> EResult<[Real; 6]> {
        self.equivalent(l, [beam.ea, 0.0, beam.ei], beam.shear_ratio(l)?)
    }
    /// The same for a bar without shear strain; an initial strain must not be present.
    pub fn rigid_in_shear(&self, l: Real) -> EResult<[Real; 6]> {
        self.equivalent(l, [0.0; 3], 0.0)
    }
    fn equivalent(&self, l: Real, rigidity: [Real; 3], phi: Real) -> EResult<[Real; 6]> {
        let mut f = local_vector(l, self.uniform, phi)?;
        for load in &self.others {
            let all = load.equivalent(l, rigidity, [phi, 0.0])?;
            for (f, i) in f.iter_mut().zip([0, 1, 5, 6, 7, 11]) {
                *f = finite(*f + all[i], "Sum of span loads")?;
            }
        }
        Ok(f)
    }
    /// Change of `[N,Vy,Mz]` at a station due to the nonuniform loads before it.
    pub fn before(&self, l: Real, station: Real) -> EResult<[Real; 3]> {
        let mut sum = [0.0; 3];
        for load in &self.others {
            let all = load.before(l, station)?;
            for (sum, i) in sum.iter_mut().zip([0, 1, 5]) {
                *sum += all[i];
            }
        }
        Ok(sum)
    }
}
fn plane(g: &Geometry, load: &MemberLoad) -> EResult<Option<LocalLoad>> {
    let outside = match load {
        MemberLoad::Uniform { .. } => return Ok(None),
        MemberLoad::Trapezoidal {
            force_per_length_start: a,
            force_per_length_end: b,
            ..
        } => a[2] != 0.0 || b[2] != 0.0,
        MemberLoad::Point { force, moment, .. } => {
            force[2] != 0.0 || moment[0] != 0.0 || moment[1] != 0.0
        }
        MemberLoad::InitialStrain { curvature, .. } => curvature[0] != 0.0,
        // Rejected by LocalLoad::new.
        MemberLoad::Eccentric { .. } => return Err(beside_axis()),
        MemberLoad::Weight { .. }
        | MemberLoad::Surface { .. }
        | MemberLoad::Pressure { .. }
        | MemberLoad::SurfaceNodal { .. }
        | MemberLoad::SurfaceStrain { .. } => false,
    };
    if outside {
        return Err(out_of_plane());
    }
    LocalLoad::new(load, |v| {
        vector(&v, 3, "Span load")?;
        Ok([
            finite(g.c * v[0] + g.s * v[1], "x local")?,
            finite(-g.s * v[0] + g.c * v[1], "y local")?,
            v[2],
        ])
    })
}
fn beside_axis() -> engine_core::EngineError {
    unsupported("D2 beam: its loads act on its axis.")
}
fn out_of_plane() -> engine_core::EngineError {
    unsupported("D2 beam: out-of-plane loads are not supported.")
}
fn components(g: &Geometry, load: &MemberLoad) -> EResult<[Real; 3]> {
    let (force, moment) = load.uniform()?;
    vector(&force, 3, "q global (N/m)")?;
    vector(&moment, 3, "m global (N)")?;
    if force[2] != 0.0 || moment[0] != 0.0 || moment[1] != 0.0 {
        return Err(out_of_plane());
    }
    let [qx, qy, _] = force;
    Ok([
        finite(g.c * qx + g.s * qy, "qx local")?,
        finite(-g.s * qx + g.c * qy, "qy local")?,
        moment[2],
    ])
}
fn local_vector(l: Real, [qx, qy, mz]: [Real; 3], phi: Real) -> EResult<[Real; 6]> {
    let axial = finite(qx * (l / 2.0), "qx L/2")?;
    let shear = finite(qy * (l / 2.0), "qy L/2")?;
    let moment = finite((qy * (l / 12.0)) * l, "qy L²/12")?;
    // ∫θᵀmz dx: with shear, part of a distributed moment stays in the end rotations.
    let couple = mz / (1.0 + phi);
    let rest = couple * phi * (l / 2.0);
    Ok([
        axial,
        finite(shear - couple, "f_y i")?,
        finite(moment + rest, "m_z i")?,
        axial,
        finite(shear + couple, "f_y j")?,
        finite(-moment + rest, "m_z j")?,
    ])
}
