//! Work ∫(qx u+qy v+qz w+mx rx−my w′+mz v′)dx; restrained ends=−f.
use crate::{finite, geometry::Geometry};
use engine_contracts::MemberLoad;
use engine_core::{EResult, Real};
use engine_elements_frame::span::LocalLoad;

/// Loads of one member: uniform intensities `[q, m]` and the rest, in local axes.
#[derive(Default)]
pub(crate) struct Loads {
    pub uniform: [Real; 6],
    pub others: Vec<LocalLoad>,
    /// Forces that `others` has beside the axis, as if on it, and their arms.
    pub beside: Vec<(LocalLoad, [Real; 3])>,
}
impl Loads {
    pub fn new(g: &Geometry, loads: &[MemberLoad]) -> EResult<Self> {
        let mut out = Self::default();
        for load in loads {
            if let MemberLoad::Eccentric { arm, load } = load {
                out.add_beside(g, load, *arm)?;
                continue;
            }
            match LocalLoad::new(load, |v| g.local_triplet(v))? {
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
    fn add_beside(&mut self, g: &Geometry, load: &MemberLoad, arm: [Real; 3]) -> EResult<()> {
        let arm = g.local_triplet(arm)?;
        let on_axis = match LocalLoad::new(load, |v| g.local_triplet(v))? {
            Some(other) => other,
            None => {
                let [x, y, z, mx, my, mz] = components(g, load)?;
                LocalLoad::Linear {
                    range: [0.0, 1.0],
                    q: [[x, y, z]; 2],
                    m: [[mx, my, mz]; 2],
                }
            }
        };
        self.others.push(on_axis.beside(arm));
        self.beside.push((on_axis, arm));
        Ok(())
    }
    /// Equivalent nodal forces of all the loads, before releases.
    /// `rigidity` is `[EA, EIy, EIz]`.
    pub fn vector(&self, l: Real, rigidity: [Real; 3], phi: [Real; 2]) -> EResult<[Real; 12]> {
        let mut f = local_vector(l, self.uniform, phi)?;
        for load in &self.others {
            for (f, value) in f.iter_mut().zip(load.equivalent(l, rigidity, phi)?) {
                *f = finite(*f + value, "Sum of span loads")?;
            }
        }
        Ok(f)
    }
    /// Change of `[N,Vy,Vz,T,My,Mz]` at a station due to the nonuniform loads before it.
    pub fn before(&self, l: Real, station: Real) -> EResult<[Real; 6]> {
        let mut sum = [0.0; 6];
        for load in &self.others {
            for (sum, value) in sum.iter_mut().zip(load.before(l, station)?) {
                *sum += value;
            }
        }
        Ok(sum)
    }
}
fn components(g: &Geometry, load: &MemberLoad) -> EResult<[Real; 6]> {
    let (force, moment) = load.uniform()?;
    let q = g.local_triplet(force)?;
    let m = g.local_triplet(moment)?;
    Ok([q[0], q[1], q[2], m[0], m[1], m[2]])
}
fn local_vector(
    l: Real,
    [qx, qy, qz, mx, my, mz]: [Real; 6],
    phi: [Real; 2],
) -> EResult<[Real; 12]> {
    let axial = finite(qx * (l / 2.0), "qx L/2")?;
    let vy = finite(qy * (l / 2.0), "qy L/2")?;
    let vz = finite(qz * (l / 2.0), "qz L/2")?;
    let t = finite(mx * (l / 2.0), "mx L/2")?;
    let by = finite((qz * (l / 12.0)) * l, "qz L²/12")?;
    let bz = finite((qy * (l / 12.0)) * l, "qy L²/12")?;
    // ∫θᵀm dx: with shear, part of a distributed moment stays in the end rotations.
    let [mz, my] = [mz / (1.0 + phi[0]), my / (1.0 + phi[1])];
    let [rz, ry] = [mz * phi[0] * (l / 2.0), my * phi[1] * (l / 2.0)];
    Ok([
        axial,
        finite(vy - mz, "fy i")?,
        finite(vz + my, "fz i")?,
        t,
        finite(ry - by, "my i")?,
        finite(rz + bz, "mz i")?,
        axial,
        finite(vy + mz, "fy j")?,
        finite(vz - my, "fz j")?,
        t,
        finite(ry + by, "my j")?,
        finite(rz - bz, "mz j")?,
    ])
}
