//! Kg of the moments, shears, and torsion of a member: with it, a beam can turn over sideways.
//!
//! Second variation of the work of the section forces with the rotations taken as a vector:
//! ∫ Vy(θw′+½θβ) + Vz(½θγ−θv′) − ½T(βγ′−γβ′) − ½My(γθ′−θγ′) − ½Mz(θβ′−βθ′) dx,
//! where θ,β,γ turn the section about x,y,z. A nodal moment is then semitangential, so the
//! members of a joint add up whatever their directions. The inclined shear along x, of the
//! order of V γ, is left out. Without warping. Derived in provenance/ENG-ANL-019.md.
use crate::{
    finite,
    geometry::{multiply, Geometry},
    loads::Loads,
    recover, release, EulerFrame3D, Matrix, PLANES,
};
use engine_contracts::{Element, ElementCtx, ElementOutput, SectionReference};
use engine_core::{EResult, Real};
use engine_elements_frame::span::{gauss4, rotation, rotation_rate, slope, LocalLoad};

type Row = [Real; 12];

/// `[v′, w′]`, `[θ, β, γ]`, and `[θ′, β′, γ′]` at x/L for unit displacements of the ends.
fn fields(l: Real, r: Real, phi: [Real; 2]) -> ([Row; 2], [Row; 3], [Row; 3]) {
    let mut slopes = [[0.0; 12]; 2];
    let (mut turn, mut rate) = ([[0.0; 12]; 3], [[0.0; 12]; 3]);
    (turn[0][3], turn[0][9]) = (1.0 - r, r);
    (rate[0][3], rate[0][9]) = (-1.0 / l, 1.0 / l);
    for (plane, ((ids, sign), phi)) in PLANES.into_iter().zip(phi).enumerate() {
        let shapes = [
            slope(l, r, phi),
            rotation(l, r, phi),
            rotation_rate(l, r, phi),
        ];
        // Without shear, γ = v′ and β = −w′.
        let axis = 2 - plane;
        for (k, (id, own)) in ids.into_iter().zip([1.0, sign, 1.0, sign]).enumerate() {
            slopes[plane][id] = own * shapes[0][k];
            turn[axis][id] = sign * own * shapes[1][k];
            rate[axis][id] = sign * own * shapes[2][k];
        }
    }
    (slopes, turn, rate)
}

fn along(row: &Row, u: &Row) -> Real {
    row.iter().zip(u).map(|(a, b)| a * b).sum()
}

fn cross(a: [Real; 3], b: [Real; 3]) -> [Real; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Section forces `[N,Vy,Vz,T,My,Mz]` of the reference state, by station.
type Forces<'f> = dyn Fn(&[Real]) -> EResult<Vec<[Real; 6]>> + 'f;

/// Calls `f` with the member and the section forces that `element`, which has it inside, finds
/// with all the loads. Across a section, what moves with the member balances what it causes.
pub(crate) fn of<T>(
    beam: &EulerFrame3D,
    element: &dyn Element,
    ctx: &ElementCtx<'_>,
    g: &Geometry,
    reference: &SectionReference<'_>,
    f: impl FnOnce(&Lateral<'_>) -> EResult<T>,
) -> EResult<T> {
    let mut loads = reference.loads.to_vec();
    loads.extend(reference.inside.iter().cloned());
    let inside = Loads::new(g, reference.inside)?;
    let forces = |stations: &[Real]| {
        let found = element.recover(ctx, reference.displacements, &[], &loads, stations)?;
        let each = found.stations.into_iter().zip(stations);
        each.map(|(station, &x)| {
            let mut forces = station.forces_local;
            for (force, own) in forces.iter_mut().zip(inside.before(g.length, x)?) {
                *force = finite(*force - own, "Section force")?;
            }
            Ok(forces)
        })
        .collect()
    };
    let mut cuts = vec![0.0, 1.0];
    let own = Loads::new(g, reference.loads)?;
    cuts.extend(own.others.iter().flat_map(|load| load.sections()));
    cuts.sort_by(Real::total_cmp);
    cuts.dedup();
    f(&Lateral {
        beam,
        g,
        phi: beam.shear_ratios(g.length)?,
        forces: &forces,
        loads: own,
        pieces: cuts.windows(2).map(|w| [w[0], w[1]]).collect(),
    })
}

/// A member with the section forces that act on its displacements.
pub(crate) struct Lateral<'l> {
    beam: &'l EulerFrame3D,
    g: &'l Geometry,
    phi: [Real; 2],
    forces: &'l Forces<'l>,
    loads: Loads,
    /// Pieces x/L where the forces are smooth.
    pieces: Vec<[Real; 2]>,
}

impl Lateral<'_> {
    /// Gauss points `(x/L, weight)` of the pieces up to a station.
    fn points(&self, end: Real) -> Vec<(Real, Real)> {
        let mut out = Vec::new();
        for &[a, b] in &self.pieces {
            let b = b.min(end);
            if a < b {
                out.extend(gauss4().map(|(t, w)| (a + (b - a) * t, (b - a) * w)));
            }
        }
        out
    }

    fn at(&self, points: &[(Real, Real)]) -> EResult<Vec<[Real; 6]>> {
        (self.forces)(&points.iter().map(|p| p.0).collect::<Vec<_>>())
    }

    /// What the rotations add to the concentrated moments before a station.
    fn applied_before(&self, station: Real, turn: impl Fn(Real) -> [Real; 3]) -> [Real; 3] {
        let mut out = [0.0; 3];
        for load in &self.loads.others {
            if let LocalLoad::Point {
                position, moment, ..
            } = load
            {
                if station > *position {
                    for (sum, m) in out.iter_mut().zip(cross(turn(*position), *moment)) {
                        *sum += m / 2.0;
                    }
                }
            }
        }
        out
    }

    /// Kg in local axes, with the releases condensed.
    pub fn stiffness(&self) -> EResult<Matrix> {
        let l = self.g.length;
        let mut kg = [[0.0; 12]; 12];
        let points = self.points(1.0);
        for ((r, w), [_, vy, vz, t, my, mz]) in points.iter().zip(self.at(&points)?) {
            let ([slope_v, slope_w], [th, be, ga], [dth, dbe, dga]) = fields(l, *r, self.phi);
            // Each rotation by what it multiplies.
            let sum = |terms: &[(Real, Row)]| -> Row {
                std::array::from_fn(|j| terms.iter().map(|(f, row)| f * row[j]).sum::<Real>())
            };
            let with_twist = sum(&[
                (vy, slope_w),
                (vy / 2.0, be),
                (-vz, slope_v),
                (vz / 2.0, ga),
                (my / 2.0, dga),
                (-mz / 2.0, dbe),
            ]);
            let with_beta = sum(&[(-t / 2.0, dga), (mz / 2.0, dth)]);
            let with_gamma = sum(&[(t / 2.0, dbe), (-my / 2.0, dth)]);
            for (a, b) in [(th, with_twist), (be, with_beta), (ga, with_gamma)] {
                for (i, row) in kg.iter_mut().enumerate() {
                    for (j, k) in row.iter_mut().enumerate() {
                        *k += w * l * (a[i] * b[j] + b[i] * a[j]);
                    }
                }
            }
        }
        release::project(&kg, &self.beam.releases.transform(l, self.phi)?)
    }

    /// What it adds to the end actions and stations at the displacements `u`. The moments are
    /// those about the turned axes of each section, and the shears turn with its twist.
    pub fn output(&self, u: &Row, stations: &[Real]) -> EResult<ElementOutput> {
        let l = self.g.length;
        let own = multiply(&self.stiffness()?, u)?;
        let d = multiply(&self.beam.releases.transform(l, self.phi)?, u)?;
        let turn = |r: Real| fields(l, r, self.phi).1.map(|row| along(&row, &d));
        let mut places = vec![0.0, 1.0];
        places.extend(stations);
        let forces = (self.forces)(&places)?;
        let moments = |f: &[Real; 6]| [f[3], f[4], f[5]];
        let start = cross(turn(0.0), moments(&forces[0])).map(|m| m / 2.0);
        let mut ends = own;
        for (end, face) in [(0, 1.0), (1, -1.0)] {
            let first = 6 * end;
            let turned = turn(end as Real);
            let [_, vy, vz, ..] = forces[end];
            ends[first + 1] -= face * turned[0] * vz;
            ends[first + 2] += face * turned[0] * vy;
            let half = cross(turned, moments(&forces[end]));
            for (k, m) in half.into_iter().enumerate() {
                ends[first + 3 + k] += face * m / 2.0;
            }
        }
        let mut out = recover::stations(l, &own, &Loads::default(), stations)?;
        for (station, f) in out.iter_mut().zip(&forces[2..]) {
            let r = station.position;
            let points = self.points(r);
            let mut torque = 0.0;
            let mut applied = self.applied_before(r, turn);
            for ((r, w), [_, vy, vz, ..]) in points.iter().zip(self.at(&points)?) {
                let ([v, w1], ..) = fields(l, *r, self.phi);
                torque += (along(&v, &d) * vz - along(&w1, &d) * vy) * w * l;
                let [_, _, _, mx, my, mz] = self.loads.uniform;
                for (sum, m) in applied.iter_mut().zip(cross(turn(*r), [mx, my, mz])) {
                    *sum += m / 2.0 * w * l;
                }
            }
            let turned = turn(r);
            let sum = &mut station.forces_local;
            sum[1] += turned[0] * f[2];
            sum[2] -= turned[0] * f[1];
            sum[3] -= torque;
            for (k, m) in cross(turned, moments(f)).into_iter().enumerate() {
                sum[3 + k] += start[k] - m - applied[k];
            }
            for v in sum {
                finite(*v, "Station of the lateral Kg")?;
            }
        }
        for v in ends {
            finite(v, "End action of the lateral Kg")?;
        }
        Ok(ElementOutput {
            end_forces_local: ends.to_vec(),
            stations: out,
        })
    }
}
