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
    /// Force and moment that vary linearly between two sections.
    Linear {
        /// Start and end x/L.
        range: [Real; 2],
        /// Intensity at each of them, N/m.
        q: [[Real; 3]; 2],
        /// Moment per length at each of them, N·m/m.
        m: [[Real; 3]; 2],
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
    /// Uniform axial load of intensity `qx` over the whole member.
    pub fn along(qx: Real) -> Self {
        Self::Linear {
            range: [0.0, 1.0],
            q: [[qx, 0.0, 0.0]; 2],
            m: [[0.0; 3]; 2],
        }
    }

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
            MemberLoad::Weight { .. } => {
                return Err(crate::unsupported(
                    "A beam takes its weight as a uniform load.",
                ))
            }
            MemberLoad::Eccentric { .. } => {
                return Err(crate::unsupported(
                    "This member takes its loads only on its axis.",
                ))
            }
            MemberLoad::Surface { .. }
            | MemberLoad::Pressure { .. }
            | MemberLoad::SurfaceNodal { .. }
            | MemberLoad::SurfaceStrain { .. } => {
                return Err(crate::unsupported("A beam does not take surface loads."))
            }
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
                m: [[0.0; 3]; 2],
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

    /// The same load with its forces at `arm` from the axis: they add their moment to it.
    pub fn beside(self, arm: [Real; 3]) -> Self {
        let moved = |m: [Real; 3], f: [Real; 3]| {
            [0, 1, 2].map(|i| {
                let (j, k) = ((i + 1) % 3, (i + 2) % 3);
                m[i] + (arm[j] * f[k] - arm[k] * f[j])
            })
        };
        match self {
            Self::Linear { range, q, m } => Self::Linear {
                range,
                q,
                m: [moved(m[0], q[0]), moved(m[1], q[1])],
            },
            Self::Point {
                position,
                force,
                moment,
            } => Self::Point {
                position,
                force,
                moment: moved(moment, force),
            },
            Self::Strain { .. } => self,
        }
    }

    /// Sections x/L before `end`, each with its share of the force and of the moment, that
    /// integrate the load with any shape up to degree 6. None for a strain.
    pub fn shares(&self, l: Real, end: Real) -> Vec<(Real, [Real; 3], [Real; 3])> {
        match *self {
            Self::Point {
                position,
                force,
                moment,
            } if end > position => vec![(position, force, moment)],
            Self::Linear {
                range: [a, b],
                q,
                m,
            } if end > a => {
                let last = end.min(b);
                let share = |(t, w): (Real, Real)| {
                    let r = a + (last - a) * t;
                    let (s, dx) = ((r - a) / (b - a), (last - a) * l * w);
                    let at = |v: [[Real; 3]; 2]| {
                        [0, 1, 2].map(|i| (v[0][i] * (1.0 - s) + v[1][i] * s) * dx)
                    };
                    (r, at(q), at(m))
                };
                gauss4().map(share).to_vec()
            }
            _ => vec![],
        }
    }

    /// Sections x/L where the resultants of the load change their expression.
    pub fn sections(&self) -> [Real; 2] {
        match *self {
            Self::Point { position, .. } => [position; 2],
            Self::Linear { range, .. } => range,
            Self::Strain { .. } => [0.0; 2],
        }
    }

    /// Equivalent nodal forces ∫Hᵀq dx, Hᵀ(x)P or ∫BᵀDε₀ dx of a member of length `l`.
    /// `rigidity` is `[EA, EIy, EIz]`, used only by an initial strain; `phi` holds the
    /// [`shear_ratio`] of the planes xy and xz.
    pub fn equivalent(&self, l: Real, rigidity: [Real; 3], phi: [Real; 2]) -> EResult<[Real; 12]> {
        let mut out = [0.0; 12];
        match *self {
            Self::Point {
                position,
                force,
                moment,
            } => add_point(&mut out, l, position, phi, force, moment),
            Self::Linear {
                range: [a, b],
                q: [qa, qb],
                m: [ma, mb],
            } => {
                // Three Gauss points integrate degree 5: cubic shapes by a linear load.
                let at = |v: [Real; 3], w: [Real; 3], t: Real, dx: Real| {
                    std::array::from_fn(|i| (v[i] * (1.0 - t) + w[i] * t) * dx)
                };
                let d = math::sqrt(0.6);
                for (t, weight) in [
                    (0.5 * (1.0 - d), 5.0 / 18.0),
                    (0.5, 4.0 / 9.0),
                    (0.5 * (1.0 + d), 5.0 / 18.0),
                ] {
                    let dx = (b - a) * l * weight;
                    let (force, moment) = (at(qa, qb, t, dx), at(ma, mb, t, dx));
                    add_point(&mut out, l, a * (1.0 - t) + b * t, phi, force, moment);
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
                m: [ma, mb],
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
                let moment = [0, 1, 2].map(|i| {
                    let m = ma[i] * (1.0 - t) + mb[i] * t;
                    (ma[i] + m) * (d / 2.0)
                });
                (force, first, moment)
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

    /// ∫ΔN(x) v′ᵀv′ dx for unit `[v_i, θ_i, v_j, θ_j]`, where ΔN is the change of axial
    /// force that [`Self::before`] reports: what this load adds to Kg besides N(0).
    pub fn axial_stiffness(&self, l: Real, phi: Real) -> EResult<[[Real; 4]; 4]> {
        let pieces = match *self {
            Self::Point { position, .. } => [[position, 1.0], [1.0, 1.0]],
            Self::Linear { range: [a, b], .. } => [[a, b], [b, 1.0]],
            Self::Strain { .. } => return Ok([[0.0; 4]; 4]),
        };
        let mut out = [[0.0; 4]; 4];
        for [a, b] in pieces {
            if a >= b {
                continue;
            }
            // Degree 6: quadratic axial force by the square of a quadratic slope.
            for (t, w) in gauss4() {
                let r = a * (1.0 - t) + b * t;
                let n = self.before(l, r)?[0] * ((b - a) * l * w);
                let slope = slope(l, r, phi);
                for i in 0..4 {
                    for j in 0..4 {
                        out[i][j] += n * (slope[i] * slope[j]);
                    }
                }
            }
        }
        for &value in out.iter().flatten() {
            finite(value, "Kg of a span load")?;
        }
        Ok(out)
    }

    /// ∫ΔN v′ dx from end i to `station`, for the end displacements `[v_i, θ_i, v_j, θ_j]`.
    /// Same ΔN, slopes, and quadrature as [`Self::axial_stiffness`].
    fn axial_moment(&self, l: Real, phi: Real, u: [Real; 4], station: Real) -> EResult<Real> {
        let pieces = match *self {
            Self::Point { position, .. } => [[position, 1.0], [1.0, 1.0]],
            Self::Linear { range: [a, b], .. } => [[a, b], [b, 1.0]],
            Self::Strain { .. } => return Ok(0.0),
        };
        let mut sum = 0.0;
        for [a, b] in pieces {
            let b = b.min(station);
            if a >= b {
                continue;
            }
            for (t, w) in gauss4() {
                let r = a * (1.0 - t) + b * t;
                sum += self.before(l, r)?[0] * dot(slope(l, r, phi), u) * ((b - a) * l * w);
            }
        }
        Ok(sum)
    }
}

/// `[N v′, ∫N v′ dx from end i]` at `station` of one bending plane, for the end
/// displacements `[v_i, θ_i, v_j, θ_j]`: the inclined axial force and the moment of N(x)
/// on the deflection. `n` is N at end i and `loads` make it vary.
pub fn axial_on_deflection(
    l: Real,
    phi: Real,
    n: Real,
    loads: &[LocalLoad],
    u: [Real; 4],
    station: Real,
) -> EResult<[Real; 2]> {
    let mut axial = n;
    let mut moment = n * (dot(deflection(l, station, phi), u) - u[0]);
    for load in loads {
        axial += load.before(l, station)?[0];
        moment += load.axial_moment(l, phi, u, station)?;
    }
    Ok([
        finite(axial * dot(slope(l, station, phi), u), "N v' (N)")?,
        finite(moment, "Moment of N on the deflection (N·m)")?,
    ])
}

fn dot(shape: [Real; 4], u: [Real; 4]) -> Real {
    shape.iter().zip(u).map(|(a, b)| a * b).sum()
}

/// Shear flexibility ratio Φ = 12 EI/(G As L²) of one bending plane.
/// `None` is a section rigid in shear, Φ = 0.
pub fn shear_ratio(ei: Real, shear_rigidity: Option<Real>, l: Real) -> EResult<Real> {
    match shear_rigidity {
        None => Ok(0.0),
        Some(ga) => finite(12.0 * (ei / ga) / l / l, "Shear ratio"),
    }
}

/// Exact static deflection for unit `[v_i, θ_i, v_j, θ_j]`; Hermite when Φ = 0.
pub fn deflection(l: Real, r: Real, phi: Real) -> [Real; 4] {
    let (t, s) = (1.0 - r, 1.0 + phi);
    [
        t * (t * (1.0 + 2.0 * r) + phi) / s,
        r * t * (t + phi / 2.0) * l / s,
        r * (r * (1.0 + 2.0 * t) + phi) / s,
        -r * t * (r + phi / 2.0) * l / s,
    ]
}

/// Derivative v′ of `deflection`; equal to [`rotation`] when Φ = 0.
pub fn slope(l: Real, r: Real, phi: Real) -> [Real; 4] {
    let (t, s) = (1.0 - r, 1.0 + phi);
    let side = (6.0 * r * t + phi) / l / s;
    let shear = phi / 2.0 * (1.0 - 2.0 * r);
    [
        -side,
        (t * (1.0 - 3.0 * r) + shear) / s,
        side,
        (r * (3.0 * r - 2.0) - shear) / s,
    ]
}

/// Four Gauss points `(x/L, weight)` on [0, 1]; exact up to degree 7.
pub fn gauss4() -> [(Real, Real); 4] {
    let root = 2.0 / 7.0 * math::sqrt(6.0 / 5.0);
    let weight = math::sqrt(30.0) / 72.0;
    let inner = math::sqrt(3.0 / 7.0 - root);
    let outer = math::sqrt(3.0 / 7.0 + root);
    [
        (0.5 * (1.0 - inner), 0.25 + weight),
        (0.5 * (1.0 + inner), 0.25 + weight),
        (0.5 * (1.0 - outer), 0.25 - weight),
        (0.5 * (1.0 + outer), 0.25 - weight),
    ]
}

/// Rotation of the section for the same unit displacements; v′ when Φ = 0.
pub fn rotation(l: Real, r: Real, phi: Real) -> [Real; 4] {
    let (t, s) = (1.0 - r, 1.0 + phi);
    [
        -6.0 * r * t / l / s,
        t * (1.0 - 3.0 * r + phi) / s,
        6.0 * r * t / l / s,
        r * (3.0 * r - 2.0 + phi) / s,
    ]
}

/// Derivative of [`rotation`] along the member.
pub fn rotation_rate(l: Real, r: Real, phi: Real) -> [Real; 4] {
    let s = l * (1.0 + phi);
    [
        (12.0 * r - 6.0) / l / s,
        (6.0 * r - 4.0 - phi) / s,
        (6.0 - 12.0 * r) / l / s,
        (6.0 * r - 2.0 + phi) / s,
    ]
}

/// ∫NᵀN dx/L of the deflections, for the consistent mass of a beam flexible in shear.
pub fn deflection_products(l: Real, phi: Real) -> [[Real; 4]; 4] {
    let mut out = [[0.0; 4]; 4];
    // The product has degree 6.
    for (r, w) in gauss4() {
        let n = deflection(l, r, phi);
        for i in 0..4 {
            for j in 0..4 {
                out[i][j] += w * n[i] * n[j];
            }
        }
    }
    out
}

/// Adds NᵀP + θᵀM: linear in u and rx, exact beam deflections in v and w.
fn add_point(out: &mut [Real; 12], l: Real, r: Real, phi: [Real; 2], p: [Real; 3], m: [Real; 3]) {
    let t = 1.0 - r;
    out[0] += p[0] * t;
    out[6] += p[0] * r;
    out[3] += m[0] * t;
    out[9] += m[0] * r;
    let (shape, slope) = (deflection(l, r, phi[0]), rotation(l, r, phi[0]));
    for (i, dof) in [1, 5, 7, 11].into_iter().enumerate() {
        out[dof] += p[1] * shape[i] + m[2] * slope[i];
    }
    // w uses −ry: the rotation entries and the work of my change sign.
    let (shape, slope) = (deflection(l, r, phi[1]), rotation(l, r, phi[1]));
    for (i, (dof, sign)) in [(2, 1.0), (4, -1.0), (8, 1.0), (10, -1.0)]
        .into_iter()
        .enumerate()
    {
        out[dof] += sign * (p[2] * shape[i] - m[1] * slope[i]);
    }
}
