//! Kg of the moments, shears, and torsion of a member: with it, a beam can turn over sideways.
//!
//! Second variation of the work of the section forces with the rotations taken as a vector:
//! ∫ Vy(θw′+½θβ) + Vz(½θγ−θv′) − ½T(βγ′−γβ′) − ½My(γθ′−θγ′) − ½Mz(θβ′−βθ′)
//! + ½(My·bz − Mz·by)θ′² dx,
//! where v and w are those of the axis, θ,β,γ turn the section about x,y,z, and by, bz are the
//! monosymmetry of the section. A nodal moment is then semitangential, so the members of a joint
//! add up whatever their directions. A force F that acts at `a` from the axis adds
//! ½[ϑ²(a·F) − (ϑ·a)(ϑ·F)]. The inclined shear along x, of the order of V γ, is left out.
//! Derived in provenance/ENG-ANL-019.md.
use crate::{
    finite,
    geometry::{multiply, Geometry},
    loads::Loads,
    recover, release, EulerFrame3D, PLANES,
};
use engine_contracts::{Element, ElementCtx, ElementOutput, SectionReference};
use engine_core::{EResult, Real};
use engine_elements_frame::span::{gauss4, rotation, rotation_rate, slope, LocalLoad};

type Row<const N: usize> = [Real; N];
type Square<const N: usize> = [[Real; N]; N];

/// How a section moves for unit displacements of the ends.
pub(crate) struct Fields<const N: usize> {
    /// `[v′, w′]` of the axis.
    pub slopes: [Row<N>; 2],
    /// `[θ, β, γ]`.
    pub turn: [Row<N>; 3],
    /// `[θ′, β′, γ′]`.
    pub rate: [Row<N>; 3],
}

/// Shapes of a member. Its first 12 displacements are those of its ends.
pub(crate) trait Motions<const N: usize> {
    /// At x/L.
    fn fields(&self, r: Real) -> Fields<N>;
    /// All the displacements from those left after condensing.
    fn condensation(&self) -> &Square<N>;
    /// How the stress of the bending along y and z changes the torsional stiffness, m.
    fn monosymmetry(&self) -> [Real; 2] {
        [0.0; 2]
    }
}

/// Bending about two axes, and twist linear along the member.
pub(crate) struct Plain {
    l: Real,
    phi: [Real; 2],
    condensation: Square<12>,
}

impl Plain {
    pub fn new(beam: &EulerFrame3D, l: Real) -> EResult<Self> {
        let phi = beam.shear_ratios(l)?;
        let condensation = beam.releases.transform(l, phi)?;
        Ok(Self {
            l,
            phi,
            condensation,
        })
    }
}

impl Motions<12> for Plain {
    fn fields(&self, r: Real) -> Fields<12> {
        let l = self.l;
        let mut fields = bending(l, r, self.phi);
        (fields.turn[0][3], fields.turn[0][9]) = (1.0 - r, r);
        (fields.rate[0][3], fields.rate[0][9]) = (-1.0 / l, 1.0 / l);
        fields
    }
    fn condensation(&self) -> &Square<12> {
        &self.condensation
    }
}

/// The fields of the bending; the twist is zero.
pub(crate) fn bending<const N: usize>(l: Real, r: Real, phi: [Real; 2]) -> Fields<N> {
    let mut fields = Fields {
        slopes: [[0.0; N]; 2],
        turn: [[0.0; N]; 3],
        rate: [[0.0; N]; 3],
    };
    for (plane, ((ids, sign), phi)) in PLANES.into_iter().zip(phi).enumerate() {
        let shapes = [
            slope(l, r, phi),
            rotation(l, r, phi),
            rotation_rate(l, r, phi),
        ];
        // Without shear, γ = v′ and β = −w′.
        let axis = 2 - plane;
        for (k, (id, own)) in ids.into_iter().zip([1.0, sign, 1.0, sign]).enumerate() {
            fields.slopes[plane][id] = own * shapes[0][k];
            fields.turn[axis][id] = sign * own * shapes[1][k];
            fields.rate[axis][id] = sign * own * shapes[2][k];
        }
    }
    fields
}

pub(crate) fn along<const N: usize>(row: &Row<N>, u: &Row<N>) -> Real {
    row.iter().zip(u).map(|(a, b)| a * b).sum()
}

fn cross(a: [Real; 3], b: [Real; 3]) -> [Real; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Pieces x/L of a member in which its loads do not change their expression.
pub(crate) fn pieces(loads: &[LocalLoad]) -> Vec<[Real; 2]> {
    let mut cuts = vec![0.0, 1.0];
    cuts.extend(loads.iter().flat_map(|load| load.sections()));
    cuts.sort_by(Real::total_cmp);
    cuts.dedup();
    cuts.windows(2).map(|w| [w[0], w[1]]).collect()
}

/// Gauss points `(x/L, weight)` of some pieces up to a station.
pub(crate) fn points(pieces: &[[Real; 2]], end: Real) -> Vec<(Real, Real)> {
    let mut out = Vec::new();
    for &[a, b] in pieces {
        let b = b.min(end);
        if a < b {
            out.extend(gauss4().map(|(t, w)| (a + (b - a) * t, (b - a) * w)));
        }
    }
    out
}

/// Section forces `[N,Vy,Vz,T,My,Mz]` of the reference state, by station.
type Forces<'f> = dyn Fn(&[Real]) -> EResult<Vec<[Real; 6]>> + 'f;

/// Calls `f` with the member and the section forces that `element`, which has it inside, finds
/// with all the loads. Across a section, what moves with the member balances what it causes.
pub(crate) fn of<T, const N: usize>(
    motions: &dyn Motions<N>,
    element: &dyn Element,
    ctx: &ElementCtx<'_>,
    g: &Geometry,
    reference: &SectionReference<'_>,
    f: impl FnOnce(&Lateral<'_, N>) -> EResult<T>,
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
    let own = Loads::new(g, reference.loads)?;
    f(&Lateral {
        motions,
        g,
        forces: &forces,
        pieces: pieces(&own.others),
        loads: own,
    })
}

/// A member with the section forces that act on its displacements.
pub(crate) struct Lateral<'l, const N: usize> {
    motions: &'l dyn Motions<N>,
    g: &'l Geometry,
    forces: &'l Forces<'l>,
    loads: Loads,
    /// Pieces x/L where the forces are smooth.
    pieces: Vec<[Real; 2]>,
}

impl<const N: usize> Lateral<'_, N> {
    fn at(&self, points: &[(Real, Real)]) -> EResult<Vec<[Real; 6]>> {
        (self.forces)(&points.iter().map(|p| p.0).collect::<Vec<_>>())
    }

    /// What the rotations add to the moments of the loads before a station, besides the
    /// uniform ones.
    fn applied_before(&self, station: Real, turn: impl Fn(Real) -> [Real; 3]) -> [Real; 3] {
        let l = self.g.length;
        let mut out = [0.0; 3];
        for load in &self.loads.others {
            for (r, _, moment) in load.shares(l, station) {
                for (sum, m) in out.iter_mut().zip(cross(turn(r), moment)) {
                    *sum += m / 2.0;
                }
            }
        }
        // The arm of a force turns whole, and its moment above only half.
        for (load, arm) in &self.loads.beside {
            for (r, force, _) in load.shares(l, station) {
                let turned = turn(r);
                let whole = cross(cross(turned, *arm), force);
                let half = cross(turned, cross(*arm, force));
                for (k, sum) in out.iter_mut().enumerate() {
                    *sum += whole[k] - half[k] / 2.0;
                }
            }
        }
        out
    }

    /// Kg in local axes, condensed.
    pub fn stiffness(&self) -> EResult<Square<N>> {
        let l = self.g.length;
        let [by, bz] = self.motions.monosymmetry();
        let mut kg = [[0.0; N]; N];
        let mut add = |f: Real, a: &Row<N>, b: &Row<N>| {
            for (i, row) in kg.iter_mut().enumerate() {
                for (j, k) in row.iter_mut().enumerate() {
                    *k += f * (a[i] * b[j] + b[i] * a[j]);
                }
            }
        };
        let points = points(&self.pieces, 1.0);
        for ((r, w), [_, vy, vz, t, my, mz]) in points.iter().zip(self.at(&points)?) {
            let fields = self.motions.fields(*r);
            let ([slope_v, slope_w], [th, be, ga]) = (fields.slopes, fields.turn);
            let [dth, dbe, dga] = fields.rate;
            // Each rotation by what it multiplies.
            let sum = |terms: &[(Real, Row<N>)]| -> Row<N> {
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
                add(w * l, &a, &b);
            }
            let own = my * bz - mz * by;
            if own != 0.0 {
                add(w * l * own / 2.0, &dth, &dth);
            }
        }
        for (load, arm) in &self.loads.beside {
            for (r, force, _) in load.shares(l, 1.0) {
                let turn = self.motions.fields(r).turn;
                let height: Real = arm.iter().zip(force).map(|(a, f)| a * f).sum();
                for i in 0..3 {
                    add(height / 2.0, &turn[i], &turn[i]);
                    for j in 0..3 {
                        add(-arm[i] * force[j] / 2.0, &turn[i], &turn[j]);
                    }
                }
            }
        }
        release::project(&kg, self.motions.condensation())
    }

    /// What it adds to the end actions and stations at the displacements `u`. The moments are
    /// those about the turned axes of each section, and the shears turn with its twist.
    pub fn output(&self, u: &Row<N>, stations: &[Real]) -> EResult<ElementOutput> {
        let l = self.g.length;
        let all = multiply(&self.stiffness()?, u)?;
        let own: [Real; 12] = std::array::from_fn(|i| all[i]);
        let d = multiply(self.motions.condensation(), u)?;
        let turn = |r: Real| self.motions.fields(r).turn.map(|row| along(&row, &d));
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
            let points = points(&self.pieces, r);
            let mut torque = 0.0;
            let mut applied = self.applied_before(r, turn);
            for ((r, w), [_, vy, vz, ..]) in points.iter().zip(self.at(&points)?) {
                let [v, w1] = self.motions.fields(*r).slopes;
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
