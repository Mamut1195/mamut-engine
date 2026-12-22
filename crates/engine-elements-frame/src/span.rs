//! Span loads of a two-node cubic beam, in the 12-DOF local order of a 3D frame.
//!
//! Shared by `frame2d` and `frame3d`: the plane beam reads the entries
//! `[u, v, rz]` of each end. Signs: v′=rz and w′=−ry.
//! Derivation in provenance/ENG-LOAD-003.md.
use crate::finite;
use engine_contracts::MemberLoad;
use engine_core::math;
use engine_core::{EResult, Real};

/// Nonuniform load resolved in local axes; positions are x/L.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LocalLoad {
    /// Force that varies linearly between two sections.
    Linear {
        /// Start and end x/L.
        range: [Real; 2],
        /// Intensity at each of them, N/m.
        q: [[Real; 3]; 2],
    },
    /// Concentrated force (N) and moment (N·m).
    Point {
        /// Section x/L.
        position: Real,
        /// Local force.
        force: [Real; 3],
        /// Local moment.
        moment: [Real; 3],
    },
    /// Stress-free elongation and `[ry′, rz′]`.
    Strain {
        /// Elongation per length.
        axial: Real,
        /// Rotation per length about local y and z, 1/m.
        curvature: [Real; 2],
    },
}

impl LocalLoad {
    /// Validates positions and rotates the vectors with `to_local`.
    /// `None` for a uniform load, which each element integrates in closed form.
    /// ENG-E-0010 for positions out of range; ENG-E-0008 for nonfinite values.
    pub fn new(
        load: &MemberLoad,
        to_local: impl Fn([Real; 3]) -> EResult<[Real; 3]>,
    ) -> EResult<Option<Self>> {
        load.check_positions()?;
        Ok(Some(match *load {
            MemberLoad::Uniform { .. } => return Ok(None),
            MemberLoad::Trapezoidal {
                start,
                end,
                force_per_length_start,
                force_per_length_end,
            } => Self::Linear {
                range: [start, end],
                q: [
                    to_local(force_per_length_start)?,
                    to_local(force_per_length_end)?,
                ],
            },
            MemberLoad::Point {
                position,
                force,
                moment,
            } => Self::Point {
                position,
                force: to_local(force)?,
                moment: to_local(moment)?,
            },
            MemberLoad::InitialStrain { axial, curvature } => {
                finite(axial, "Initial strain")?;
                finite(curvature[0], "Initial curvature y")?;
                finite(curvature[1], "Initial curvature z")?;
                Self::Strain { axial, curvature }
            }
        }))
    }

    /// Equivalent nodal forces ∫Hᵀq dx, Hᵀ(x)P or ∫BᵀDε₀ dx of a member of length `l`.
    /// `rigidity` is `[EA, EIy, EIz]`, used only by an initial strain.
    pub fn equivalent(&self, l: Real, rigidity: [Real; 3]) -> EResult<[Real; 12]> {
        let mut out = [0.0; 12];
        match *self {
            Self::Point {
                position,
                force,
                moment,
            } => add_point(&mut out, l, position, force, moment),
            Self::Linear {
                range: [a, b],
                q: [qa, qb],
            } => {
                // Three Gauss points integrate degree 5: cubic shapes by a linear load.
                let d = math::sqrt(0.6);
                for (t, weight) in [
                    (0.5 * (1.0 - d), 5.0 / 18.0),
                    (0.5, 4.0 / 9.0),
                    (0.5 * (1.0 + d), 5.0 / 18.0),
                ] {
                    let dx = (b - a) * l * weight;
                    let force = std::array::from_fn(|i| (qa[i] * (1.0 - t) + qb[i] * t) * dx);
                    add_point(&mut out, l, a * (1.0 - t) + b * t, force, [0.0; 3]);
                }
            }
            Self::Strain { axial, curvature } => {
                for (dof, value) in [
                    (0, rigidity[0] * axial),
                    (4, rigidity[1] * curvature[0]),
                    (5, rigidity[2] * curvature[1]),
                ] {
                    out[dof] = -value;
                    out[dof + 6] = value;
                }
            }
        }
        for &value in &out {
            finite(value, "Equivalent span load")?;
        }
        Ok(out)
    }

    /// Change of `[N, Vy, Vz, T, My, Mz]` at `station` due to the load before it.
    /// A concentrated load acts right after its own section, so that section
    /// reports the values before the jump.
    pub fn before(&self, l: Real, station: Real) -> EResult<[Real; 6]> {
        // Resultant force, its first moment about the section, and moment.
        let (force, first, moment) = match *self {
            Self::Point {
                position,
                force,
                moment,
            } if station > position => {
                (force, force.map(|p| p * ((station - position) * l)), moment)
            }
            Self::Linear {
                range: [a, b],
                q: [qa, qb],
            } if station > a => {
                let end = station.min(b);
                let t = (end - a) / (b - a);
                let d = (end - a) * l;
                let arm = (station - end) * l;
                let mut force = [0.0; 3];
                let mut first = [0.0; 3];
                for i in 0..3 {
                    let q = qa[i] * (1.0 - t) + qb[i] * t;
                    force[i] = (qa[i] + q) * (d / 2.0);
                    first[i] = force[i] * arm + (2.0 * qa[i] + q) * (d / 6.0) * d;
                }
                (force, first, [0.0; 3])
            }
            _ => return Ok([0.0; 6]),
        };
        let out = [
            -force[0],
            -force[1],
            -force[2],
            -moment[0],
            -first[2] - moment[1],
            first[1] - moment[2],
        ];
        for value in out {
            finite(value, "Span load resultant")?;
        }
        Ok(out)
    }
}

/// Adds H(r)ᵀP + H′(r)ᵀM: linear in u and rx, cubic in v and w.
fn add_point(out: &mut [Real; 12], l: Real, r: Real, p: [Real; 3], m: [Real; 3]) {
    let t = 1.0 - r;
    let shape = [
        t * t * (1.0 + 2.0 * r),
        r * t * t * l,
        r * r * (1.0 + 2.0 * t),
        -(r * r * t) * l,
    ];
    let slope = [
        -6.0 * r * t / l,
        t * (1.0 - 3.0 * r),
        6.0 * r * t / l,
        r * (3.0 * r - 2.0),
    ];
    out[0] += p[0] * t;
    out[6] += p[0] * r;
    out[3] += m[0] * t;
    out[9] += m[0] * r;
    for (i, dof) in [1, 5, 7, 11].into_iter().enumerate() {
        out[dof] += p[1] * shape[i] + m[2] * slope[i];
    }
    // w uses −ry: the rotation entries and the work of my change sign.
    for (i, (dof, sign)) in [(2, 1.0), (4, -1.0), (8, 1.0), (10, -1.0)]
        .into_iter()
        .enumerate()
    {
        out[dof] += sign * (p[2] * shape[i] - m[1] * slope[i]);
    }
}
