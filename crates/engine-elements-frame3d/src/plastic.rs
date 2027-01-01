//! Spatial bars that start from equilibrium: `frame3d.fiber`, and `frame3d.euler_elastic` with
//! second order or plastic hinges.
//!
//! The end actions and the span loads give N, My, and Mz at every section, and the strains of
//! seven Lobatto sections follow from them, so one bar per beam or column is enough: no shape
//! is assumed for the strains. The sections are of fibers, or elastic. Each end may also have
//! a plastic hinge, which turns without length, or a release.
//!
//! With second order, the axial force acts on the rotation of the chord and on the deflection
//! from the chord in both planes. Rotations must remain moderate. Torsion is elastic and
//! apart, and shear strains, if there are areas for them, are elastic too.
//!
//! Where concrete softens, the strain gathers in one section. Its law is stretched so that
//! the shortening that crushes it is always that of `crushing_length`, whatever the length
//! the section stands for.
//!
//! In an elastic bar the unknown curvatures between its ends are those of the modes in which the
//! axial force joins them, so each strain only meets the end actions.
//!
//! History is the unknowns of the bar, the history of each section, and that of each hinge.
//! Derivation: `provenance/ENG-ELM-016.md` and, for the hinges, `provenance/ENG-ELM-017.md`.

mod basis;
mod damping;
mod dense;
mod solve;

use crate::{
    finite, geometry::Geometry, invalid, loads::Loads, positive, recover, vector, EulerFrame3D,
    Matrix, MomentReleases, PLANES,
};
use basis::Basis;
use damping::{Damping, DAMPING_STATE};
use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, HingeState, MassKind, MemberLoad, Moving,
    SectionState,
};
use engine_core::math;
use engine_core::{ContractId, Dof, EResult, EngineError, Real};
use engine_elements_frame::lobatto::{Rule, SECTIONS};
use engine_laws::hinge::{InteractionHinge, HINGE_STATE};
use engine_laws::section::SpatialFiberSection;
use engine_linalg::DMat;
use std::sync::Arc;

/// Stiffness of a hinge before it turns, over 6EI/L. The solution takes it away exactly, so
/// it only has to be greater than what the hinge loses while it softens.
const STIFF: Real = 10.0;
/// Local components that bend in both planes: section `[κ, M]` = sign · `[κ, M]` of the plane.
/// Plane xy bends about +z and plane xz about −y.
const ABOUT: [(usize, Real); 2] = [(1, 1.0), (0, -1.0)];

/// What gives the resistance along the bar.
#[derive(Clone)]
enum Sections {
    /// `[EA, EIz, EIy]`.
    Elastic([Real; 3]),
    /// One per Lobatto point, with its laws over the length the point stands for.
    Fibers(Vec<SpatialFiberSection>),
}

/// How an end joins its node.
#[derive(Clone, Default)]
enum End {
    #[default]
    Rigid,
    /// `[plane xy, plane xz]` without moment.
    Released([bool; 2]),
    Hinge(Arc<InteractionHinge>),
}

/// Two-node spatial bar with material and geometric nonlinearity.
#[derive(Clone)]
pub struct PlasticFrame3D {
    kind: &'static str,
    sections: Sections,
    ends: [End; 2],
    /// Plane and end of each rotation that is an unknown.
    joints: Vec<(usize, usize)>,
    /// Elastic stiffness of the hinges about `[y, z]`, N·m, at each end.
    stiff: [[Real; 2]; 2],
    /// Scaled rotation that this elastic stiffness adds for a unit scaled moment, at each end and
    /// in each plane. It is not of the bar.
    own: [[Real; 2]; 2],
    rule: Rule,
    basis: Basis,
    orientation: [Real; 3],
    length: Real,
    /// Elastic EA, N, and the greatest √(EI/EA), m: scales of the internal equations.
    axial: Real,
    radius: Real,
    /// Inverse of the scaled elastic section, for the loads between sections.
    flexibility: [[Real; 3]; 3],
    /// GJ, N·m²; zero with torsion released.
    torsion: Real,
    /// Ends that do not take torsion.
    untwisted: [bool; 2],
    /// Scaled end rotation for unit scaled end moments in each plane due to shear.
    shear: [Real; 2],
    second_order: bool,
    /// Coefficients of its equations that never change.
    constant: Vec<[Real; solve::MOST]>,
    /// An elastic bar with the same mass, if there is any.
    mass: Option<EulerFrame3D>,
    /// That of the bar between its hinges, if they must not feel more than they resist.
    damping: Option<Damping>,
}

/// Resultants of the span loads on the bar with N, My, and Mz zero at both ends, except N at
/// end i.
struct Span {
    ends: [Real; 12],
    /// `[N, M, M]` at each section, by planes; the moments, as the curvatures of the basis.
    sections: [[Real; 3]; SECTIONS],
    /// Mean of N along the bar.
    mean: Real,
    /// Elastic strains that the seven sections miss when a load starts, ends, or acts between
    /// them, and those of shear; scaled like the unknowns.
    missed: [Real; 5],
    /// Curvature without stress in each plane, over the radius, and the arm that the axial
    /// force has on the deflection that it makes, for the curvatures of the basis. The
    /// strains without stress are in `missed`: the unknowns are those that make stress.
    bow: [Real; 2],
    bent: [[Real; 2]; SECTIONS],
    /// Equivalent nodal forces. Those of a strain without stress are the ones that hold the bar
    /// at rest.
    equivalent: [Real; 12],
}

impl Span {
    const NONE: Self = Self {
        ends: [0.0; 12],
        sections: [[0.0; 3]; SECTIONS],
        mean: 0.0,
        missed: [0.0; 5],
        bow: [0.0; 2],
        bent: [[0.0; 2]; SECTIONS],
        equivalent: [0.0; 12],
    };
}

/// Displacements without rigid motion.
struct Basic {
    /// Elongation, and the rotations of both ends from the chord in each plane.
    strain: [Real; 5],
    /// ∂strain/∂u.
    shape: [[Real; 12]; 5],
    /// Rotation of the chord in each plane if it counts, and its derivative.
    chord: [Real; 2],
    turn: [[Real; 12]; 2],
    twist: Real,
}

/// Section from the unknown strains by planes `[ε, κ, κ]` to those of a law `[ε, κy, κz]`.
fn about([axial, first, second]: [Real; 3]) -> [Real; 3] {
    let mut out = [axial, 0.0, 0.0];
    for (value, (axis, sign)) in [first, second].into_iter().zip(ABOUT) {
        out[1 + axis] = sign * value;
    }
    out
}

impl PlasticFrame3D {
    /// Bar of `length` meters made of fibers, whose concrete crushes over `crushing_length`.
    /// `orientation` is as in [`EulerFrame3D`]. ENG-E-0010 unless the lengths are positive and
    /// the section is elastic at rest in every direction.
    pub fn fibers(
        section: &SpatialFiberSection,
        orientation: [Real; 3],
        second_order: bool,
        length: Real,
        crushing_length: Real,
    ) -> EResult<Self> {
        positive(length, "Length (m)")?;
        positive(crushing_length, "Crushing length (m)")?;
        let rule = Rule::new();
        let over = |w: &Real| section.over_length((crushing_length / (w * length)).max(1.0));
        let sections = rule.weight.iter().map(over).collect::<EResult<Vec<_>>>()?;
        Self::build(
            "frame3d.fiber",
            Sections::Fibers(sections),
            orientation,
            section.torsion(),
            second_order,
            length,
        )
    }

    /// Bar of `length` meters with the properties, shear areas, mass, and releases of `beam`,
    /// for second order or to put hinges at its ends.
    ///
    /// Its deflection with an axial force is that of the beam-column, without dividing it.
    /// ENG-E-0010 for a length that is not positive.
    pub fn elastic(beam: &EulerFrame3D, second_order: bool, length: Real) -> EResult<Self> {
        positive(length, "Length (m)")?;
        let mut bar = Self::build(
            "frame3d.euler_elastic",
            Sections::Elastic([beam.ea, beam.eiz, beam.eiy]),
            beam.orientation,
            beam.gj,
            second_order,
            length,
        )?;
        for (shear, area) in bar.shear.iter_mut().zip(beam.shear) {
            if let Some(rigidity) = area {
                let slenderness = bar.radius / length;
                *shear = finite(bar.axial / rigidity * slenderness * slenderness, "Shear")?;
            }
        }
        let MomentReleases { i, j } = beam.releases;
        bar.untwisted = [i[0], j[0]];
        for (end, released) in bar.ends.iter_mut().zip([i, j]) {
            if released[1] || released[2] {
                *end = End::Released([released[2], released[1]]);
            }
            if released[0] {
                bar.torsion = 0.0;
            }
        }
        bar.join()?;
        if beam.density > 0.0 {
            bar.mass = Some(*beam);
        }
        Ok(bar)
    }

    fn build(
        kind: &'static str,
        sections: Sections,
        orientation: [Real; 3],
        torsion: Real,
        second_order: bool,
        length: Real,
    ) -> EResult<Self> {
        let rule = Rule::new();
        let basis = match &sections {
            Sections::Elastic(_) => Basis::modes(&rule)?,
            Sections::Fibers(_) => Basis::sections(&rule),
        };
        let bad = || {
            invalid("Nonlinear spatial bar: the section needs initial stiffness in both planes.")
        };
        let mut bar = Self {
            kind,
            sections,
            ends: [End::Rigid, End::Rigid],
            joints: Vec::new(),
            stiff: [[0.0; 2]; 2],
            own: [[0.0; 2]; 2],
            rule,
            basis,
            orientation,
            length,
            axial: 1.0,
            radius: 1.0,
            flexibility: [[0.0; 3]; 3],
            torsion,
            untwisted: [false; 2],
            shear: [0.0; 2],
            second_order,
            constant: Vec::new(),
            mass: None,
            damping: None,
        };
        let start = bar.section_start();
        let mut trial = vec![0.0; start];
        let (_, k) = bar.section(0, [0.0; 3], &bar.first_history(), &mut trial)?;
        bar.axial = k[0][0];
        bar.radius = math::sqrt((k[1][1].max(k[2][2]) / k[0][0]).max(0.0));
        if !(bar.axial > 0.0 && bar.radius > 0.0) {
            return Err(bad());
        }
        // Gauss–Jordan on the scaled 3×3, which must be positive definite.
        let scale = [1.0, 1.0 / bar.radius, 1.0 / bar.radius];
        let mut a = [[0.0; 6]; 3];
        for i in 0..3 {
            for j in 0..3 {
                a[i][j] = k[i][j] / bar.axial * scale[i] * scale[j];
            }
            a[i][3 + i] = 1.0;
        }
        for k in 0..3 {
            let pivot = a[k][k];
            if !(pivot.is_finite() && pivot > 1e-12) {
                return Err(bad());
            }
            a[k] = a[k].map(|v| v / pivot);
            let row = a[k];
            for (i, other) in a.iter_mut().enumerate() {
                if i != k {
                    let factor = other[k];
                    for (value, v) in other.iter_mut().zip(row) {
                        *value -= factor * v;
                    }
                }
            }
        }
        bar.flexibility = std::array::from_fn(|i| std::array::from_fn(|j| a[i][3 + j]));
        bar.constant = bar.constants();
        Ok(bar)
    }

    /// Same bar with a plastic hinge at each end that has one. Hinges with fibers keep the fibers between them. ENG-E-0010 at an end already released.
    pub fn with_hinges(mut self, hinges: [Option<Arc<InteractionHinge>>; 2]) -> EResult<Self> {
        for (end, hinge) in self.ends.iter_mut().zip(hinges) {
            if let Some(hinge) = hinge {
                if matches!(end, End::Released(_)) {
                    return Err(invalid(
                        "Hinged bar: an end cannot have a release and a hinge.",
                    ));
                }
                *end = End::Hinge(hinge);
            }
        }
        self.join()?;
        Ok(self)
    }

    /// Same bar with mass `density` in kg/m³ over `area` m², and polar inertia `polar` m⁴ in
    /// torsion. ENG-E-0010 for values that are not positive; a density of zero has no mass.
    pub fn with_mass(mut self, density: Real, area: Real, polar: Real) -> EResult<Self> {
        self.mass = if density == 0.0 {
            None
        } else {
            // Only its mass is used; the rest keeps the constructor content.
            Some(EulerFrame3D::new(
                1.0,
                1.0,
                area,
                1.0,
                polar / 2.0,
                polar / 2.0,
                positive(density, "Density (kg/m³)")?,
                self.orientation,
                MomentReleases::default(),
            )?)
        };
        Ok(self)
    }

    /// Whether the bar has hinges.
    pub fn hinged(&self) -> bool {
        self.ends.iter().any(|end| matches!(end, End::Hinge(_)))
    }

    /// Lists the rotations that are unknowns, and sets the stiffness of the hinges.
    fn join(&mut self) -> EResult<()> {
        self.joints.clear();
        let mut trial = vec![0.0; self.section_start()];
        let (_, k) = self.section(0, [0.0; 3], &self.first_history(), &mut trial)?;
        for (at, end) in self.ends.iter().enumerate() {
            match end {
                End::Rigid => {}
                End::Released(planes) => {
                    let free = (0..2).filter(|plane| planes[*plane]);
                    self.joints.extend(free.map(|plane| (plane, at)));
                }
                End::Hinge(hinge) => {
                    self.joints.extend([(0, at), (1, at)]);
                    let loss = hinge.steepest_loss();
                    for (plane, (axis, _)) in ABOUT.iter().enumerate() {
                        let bending = 6.0 * k[1 + plane][1 + plane] / self.length;
                        self.stiff[at][*axis] =
                            finite(STIFF * bending.max(loss[*axis]), "Hinge stiffness")?;
                        self.own[at][plane] = self.axial * self.radius / self.stiff[at][*axis]
                            * self.radius
                            / self.length;
                    }
                }
            }
        }
        self.constant = self.constants();
        Ok(())
    }

    /// Length of the history of one section.
    fn section_start(&self) -> usize {
        match &self.sections {
            Sections::Elastic(_) => 0,
            Sections::Fibers(sections) => engine_contracts::SectionLaw::state_len(&sections[0]),
        }
    }

    fn first_history(&self) -> Vec<Real> {
        match &self.sections {
            Sections::Elastic(_) => Vec::new(),
            Sections::Fibers(sections) => engine_contracts::SectionLaw::initial_state(&sections[0]),
        }
    }

    /// `[N, M, M]` of section `k` by planes, and its derivative.
    fn section(
        &self,
        k: usize,
        strain: [Real; 3],
        committed: &[Real],
        trial: &mut [Real],
    ) -> EResult<([Real; 3], [[Real; 3]; 3])> {
        match &self.sections {
            Sections::Elastic(rigidity) => {
                let mut tangent = [[0.0; 3]; 3];
                for (i, r) in rigidity.iter().enumerate() {
                    tangent[i][i] = *r;
                }
                Ok((std::array::from_fn(|i| rigidity[i] * strain[i]), tangent))
            }
            Sections::Fibers(sections) => {
                let (sum, tangent) = sections[k].bend(about(strain), committed, trial)?;
                let map = [
                    (0, 1.0),
                    (1 + ABOUT[0].0, ABOUT[0].1),
                    (1 + ABOUT[1].0, ABOUT[1].1),
                ];
                Ok((
                    map.map(|(i, sign)| sign * sum[i]),
                    map.map(|(i, s)| map.map(|(j, t)| s * t * tangent[i][j])),
                ))
            }
        }
    }

    fn geometry(&self, ctx: &ElementCtx<'_>) -> EResult<Geometry> {
        let g = Geometry::new(ctx, self.orientation)?;
        if (g.length - self.length).abs() > 1e-9 * self.length {
            return Err(invalid("Nonlinear spatial bar: built for another length."));
        }
        Ok(g)
    }

    /// What the loads do, with the strains without stress among them.
    fn span(&self, g: &Geometry, loads: &[MemberLoad]) -> EResult<Span> {
        let mut free = [0.0; 3];
        let mut forces = Vec::with_capacity(loads.len());
        for load in loads {
            let MemberLoad::InitialStrain { axial, curvature } = load else {
                forces.push(load.clone());
                continue;
            };
            free[0] += axial;
            for (plane, (axis, sign)) in ABOUT.into_iter().enumerate() {
                free[1 + plane] += sign * curvature[axis] * self.radius;
            }
        }
        let mut span = self.forced(g, &forces)?;
        if free == [0.0; 3] {
            return Ok(span);
        }
        let [axial, bow @ ..] = free;
        span.missed[0] = finite(span.missed[0] + axial, "Free strain")?;
        for (plane, bow) in bow.into_iter().enumerate() {
            // ∫ (s − 1) and ∫ s along the bar.
            span.missed[1 + 2 * plane] -= bow / 2.0;
            span.missed[2 + 2 * plane] += finite(bow / 2.0, "Free curvature")?;
        }
        span.bow = bow;
        let mut trial = vec![0.0; self.section_start()];
        let (_, k) = self.section(0, [0.0; 3], &self.first_history(), &mut trial)?;
        let strain = [axial, bow[0] / self.radius, bow[1] / self.radius];
        let held = k.map(|row| row.iter().zip(strain).map(|(k, e)| k * e).sum::<Real>());
        span.equivalent[0] -= held[0];
        span.equivalent[6] += held[0];
        for (([_, ri, _, rj], sign), moment) in PLANES.into_iter().zip([held[1], held[2]]) {
            span.equivalent[ri] -= sign * moment;
            span.equivalent[rj] += sign * moment;
        }
        let slenderness = self.length / self.radius;
        let mut bent = [[0.0; 3]; SECTIONS];
        for (row, at) in bent.iter_mut().zip(self.rule.position) {
            let unit = slenderness * slenderness * 0.5 * (at * at - at);
            *row = [0.0, unit * bow[0], unit * bow[1]];
        }
        self.basis.project(&self.rule, bent.as_flattened_mut());
        span.bent = bent.map(|[_, first, second]| [first, second]);
        Ok(span)
    }

    /// The same for loads that are forces.
    fn forced(&self, g: &Geometry, loads: &[MemberLoad]) -> EResult<Span> {
        let beside = |load: &MemberLoad| matches!(load, MemberLoad::Eccentric { .. });
        if loads.iter().any(beside) {
            return Err(EngineError::new(
                "ENG-E-0013",
                "Nonlinear spatial bar: its loads act on its axis.",
            ));
        }
        if loads.is_empty() {
            return Ok(Span::NONE);
        }
        let (l, loads) = (self.length, Loads::new(g, loads)?);
        let equivalent = loads.vector(l, [0.0; 3], [0.0; 2])?;
        let mut ends = [0.0; 12];
        // Torsion, which is elastic, with the ends held that can hold it.
        let torque = equivalent[3] + equivalent[9];
        [ends[3], ends[9]] = match self.untwisted {
            [false, false] => [-equivalent[3], -equivalent[9]],
            [true, false] => [0.0, -torque],
            [false, true] => [-torque, 0.0],
            [true, true] => {
                let most = equivalent.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
                if torque.abs() > 1e-12 * most * l.max(1.0) {
                    return Err(EngineError::new(
                        "ENG-E-0006",
                        "Torsion released at both ends: net torsional load is unbalanced.",
                    ));
                }
                [0.0; 2]
            }
        };
        let far = recover::station(l, &ends, &loads, 1.0)?;
        ends[0] = far[0];
        ends[1] = -far[5] / l;
        ends[2] = far[4] / l;
        ends[7] = far[1] - ends[1];
        ends[8] = far[2] - ends[2];
        let planes = |f: [Real; 6]| [f[0], f[5], -f[4]];
        let moment = self.axial * self.radius;
        let mut missed = [0.0; 5];
        let mut add = |at: Real, weight: Real, forces: [Real; 3]| {
            let [n, first, second] = forces;
            let scaled = [n / self.axial, first / moment, second / moment];
            let strain = self.flexibility.map(|row| {
                let terms = row.iter().zip(scaled).map(|(f, s)| f * s);
                weight * terms.sum::<Real>()
            });
            missed[0] += strain[0];
            for plane in 0..2 {
                missed[1 + 2 * plane] += (at - 1.0) * strain[1 + plane];
                missed[2 + 2 * plane] += at * strain[1 + plane];
            }
        };
        let mut sections = [[0.0; 3]; SECTIONS];
        let places = self.rule.position.into_iter().zip(self.rule.weight);
        for (section, (at, weight)) in sections.iter_mut().zip(places) {
            *section = planes(recover::station(l, &ends, &loads, at)?);
            if !loads.others.is_empty() {
                add(at, -weight, *section);
            }
        }
        // Exact between loads: a cubic moment by a linear shape, three Gauss points.
        let d = math::sqrt(0.6);
        let mut cuts = vec![0.0, 1.0];
        cuts.extend(loads.others.iter().flat_map(|load| load.sections()));
        cuts.sort_by(Real::total_cmp);
        let (mut mean, mut sheared) = (0.0, [0.0; 2]);
        for piece in cuts.windows(2) {
            let (middle, half) = (0.5 * (piece[0] + piece[1]), 0.5 * (piece[1] - piece[0]));
            if half <= 0.0 {
                continue;
            }
            for (at, weight) in [
                (middle - d * half, half * 5.0 / 9.0),
                (middle, half * 8.0 / 9.0),
                (middle + d * half, half * 5.0 / 9.0),
            ] {
                let forces = recover::station(l, &ends, &loads, at)?;
                mean += weight * forces[0];
                sheared[0] -= weight * forces[1];
                sheared[1] -= weight * forces[2];
                if !loads.others.is_empty() {
                    add(at, weight, planes(forces));
                }
            }
        }
        for plane in 0..2 {
            // A unit end moment has the shear 1/L all along.
            let turned = self.shear[plane] * sheared[plane] * l / moment;
            missed[1 + 2 * plane] += turned;
            missed[2 + 2 * plane] += turned;
        }
        self.basis.project(&self.rule, sections.as_flattened_mut());
        Ok(Span {
            ends,
            sections,
            mean,
            missed,
            equivalent,
            ..Span::NONE
        })
    }

    fn basic(&self, u: &[Real; 12]) -> Basic {
        self.strains(u, self.second_order)
    }

    /// [`Self::basic`] with the rotation of the chord or without it.
    fn strains(&self, u: &[Real; 12], second_order: bool) -> Basic {
        let l = self.length;
        let mut basic = Basic {
            strain: [u[6] - u[0], 0.0, 0.0, 0.0, 0.0],
            shape: [[0.0; 12]; 5],
            chord: [0.0; 2],
            turn: [[0.0; 12]; 2],
            twist: u[9] - u[3],
        };
        basic.shape[0][0] = -1.0;
        basic.shape[0][6] = 1.0;
        for (plane, ([vi, ri, vj, rj], sign)) in PLANES.into_iter().enumerate() {
            let turn = &mut basic.turn[plane];
            turn[vi] = -1.0 / l;
            turn[vj] = 1.0 / l;
            let rotation = (u[vj] - u[vi]) / l;
            for (row, end) in [(1 + 2 * plane, ri), (2 + 2 * plane, rj)] {
                basic.strain[row] = sign * u[end] - rotation;
                basic.shape[row][end] = sign;
                basic.shape[row][vi] = 1.0 / l;
                basic.shape[row][vj] = -1.0 / l;
            }
            if second_order {
                basic.chord[plane] = rotation;
                basic.strain[0] += 0.5 * rotation * rotation * l;
                basic.shape[0][vi] = -rotation;
                basic.shape[0][vj] = rotation;
            }
        }
        basic
    }

    /// Local actions on the ends, with the span loads acting.
    fn end_actions(&self, basic: &Basic, x: &[Real], span: &Span) -> [Real; 12] {
        let actions = self.actions(x);
        let mut out: [Real; 12] = std::array::from_fn(|i| {
            let internal: Real = basic.shape.iter().zip(actions).map(|(b, s)| b[i] * s).sum();
            let turned: Real = (0..2).map(|p| basic.chord[p] * basic.turn[p][i]).sum();
            internal + span.mean * self.length * turned + span.ends[i]
        });
        let torque = self.torsion / self.length * basic.twist;
        out[3] -= torque;
        out[9] += torque;
        out
    }

    /// Moments of the axial force on the deflection between end i and `at`, by planes.
    fn axial_moments(&self, basic: &Basic, x: &[Real], span: &Span, at: Real) -> [Real; 2] {
        if !self.second_order {
            return [0.0; 2];
        }
        let force = self.actions(x)[0] + span.mean;
        [0, 1].map(|plane| {
            let bow = span.bow[plane] / self.radius * 0.5 * (at * at - at);
            let mut deflection = basic.chord[plane] * at * self.length;
            deflection += bow * self.length * self.length;
            for (j, shape) in self.basis.deflection.iter().enumerate() {
                let unit = shape.iter().rev().fold(0.0, |sum, c| sum * at + c);
                let curvature = x[3 * (j + 1) + 1 + plane] / self.radius;
                deflection += unit * curvature * self.length * self.length;
            }
            force * deflection
        })
    }

    /// Columns of ∂(N, M…)/∂(elongation, rotations).
    fn columns(&self, solved: &solve::Solved) -> [[Real; 5]; 5] {
        let l = self.length;
        std::array::from_fn(|j| {
            let unit = if j == 0 { 1.0 / l } else { self.radius / l };
            self.actions(&solved.system.actions_for(j, unit))
        })
    }

    /// Local tangent, symmetric.
    fn tangent(&self, basic: &Basic, solved: &solve::Solved, span: &Span) -> EResult<Matrix> {
        let l = self.length;
        let columns = self.columns(solved);
        let force = self.actions(&solved.unknowns)[0] + span.mean;
        let chord = if self.second_order { force * l } else { 0.0 };
        let hinged = self.hinged();
        let mut half = [[0.0; 12]; 5];
        for (a, row) in half.iter_mut().enumerate() {
            for (b, shape) in basic.shape.iter().enumerate() {
                let k = match (a, b) {
                    // The axial force changes the moments of a hinge, but its rotation does
                    // not change the axial force: half in each side would invent one.
                    (0, b) if hinged => columns[b][0],
                    (a, 0) if hinged => columns[a][0],
                    _ => 0.5 * (columns[a][b] + columns[b][a]),
                };
                for (value, right) in row.iter_mut().zip(shape) {
                    *value += k * right;
                }
            }
        }
        let mut out = [[0.0; 12]; 12];
        for i in 0..12 {
            for j in i..12 {
                let turns: Real = basic.turn.iter().map(|t| t[i] * t[j]).sum();
                let bent = (0..5).map(|a| basic.shape[a][i] * half[a][j]);
                let value = finite(chord * turns + bent.sum::<Real>(), "Tangent")?;
                out[i][j] = value;
                out[j][i] = value;
            }
        }
        let twist = self.torsion / l;
        for (i, j, sign) in [(3, 3, 1.0), (9, 9, 1.0), (3, 9, -1.0), (9, 3, -1.0)] {
            out[i][j] += sign * twist;
        }
        Ok(out)
    }

    /// Derivative of the local internal force along `rate`, at fixed displacements and from the
    /// loads of `span`.
    fn rate(&self, basic: &Basic, solved: &solve::Solved, span: &Span, rate: &Span) -> [Real; 12] {
        let ends = self.end_actions(
            &Basic {
                twist: 0.0,
                ..*basic
            },
            &solved.system.solve(&self.load_change(solved, span, rate)),
            rate,
        );
        std::array::from_fn(|i| ends[i] + rate.equivalent[i])
    }
}

impl Element for PlasticFrame3D {
    fn kind(&self) -> &'static str {
        self.kind
    }

    fn contract(&self) -> ContractId {
        ContractId::new("element", 1, 0)
    }

    fn n_nodes(&self) -> usize {
        2
    }

    fn dofs_per_node(&self) -> &'static [Dof] {
        &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz]
    }

    fn state_len(&self) -> usize {
        let damping = if self.damping.is_some() {
            DAMPING_STATE
        } else {
            0
        };
        let hinges = self.hinge_count() * HINGE_STATE;
        self.unknowns() + SECTIONS * self.section_start() + hinges + damping
    }

    fn initial_state(&self) -> Vec<Real> {
        self.first_state()
    }

    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        Ok(self.respond_loaded(ctx, u_e, committed, &[], &[])?.0)
    }

    fn respond_loaded(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        rate: &[MemberLoad],
    ) -> EResult<(ElementResponse, Vec<Real>)> {
        let g = self.geometry(ctx)?;
        let basic = self.basic(&g.local_vector(u_e)?);
        let span = self.span(&g, loads)?;
        let mut solved = self.solve(&basic, committed, &span)?;
        self.factorize(&mut solved)?;
        let rate = if rate.is_empty() {
            vec![0.0; 12]
        } else {
            g.global_vector(&self.rate(&basic, &solved, &span, &self.span(&g, rate)?))?
                .to_vec()
        };
        Ok((self.response(&g, (&basic, &span), &solved)?, rate))
    }

    fn respond_moving(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        moving: &Moving<'_>,
    ) -> EResult<(ElementResponse, Vec<Real>)> {
        let Some(damping) = &self.damping else {
            let (response, _) = self.respond_loaded(ctx, u_e, committed, loads, &[])?;
            return Ok((response, vec![]));
        };
        let g = self.geometry(ctx)?;
        let basic = self.basic(&g.local_vector(u_e)?);
        let rate = self.strains(&g.local_vector(moving.velocity)?, false);
        let viscous = self.moving(damping, &rate, positive(moving.step, "Step (s)")?);
        let span = self.span(&g, loads)?;
        let mut solved = self.solve_moving(&basic, committed, &span, &viscous)?;
        self.factorize(&mut solved)?;
        let response = self.response(&g, (&basic, &span), &solved)?;
        if !Self::turns(&solved) {
            return Ok((response, vec![]));
        }
        let parts = (&viscous, &solved);
        let (less, more) = self.loss(damping, [&basic, &rate], parts, moving.rate);
        let mut tangent = response.tangent.values().to_vec();
        let more = g.global_matrix(&more)?;
        for (value, more) in tangent.iter_mut().zip(more.values()) {
            *value = finite(*value + more, "Tangent")?;
        }
        let response = ElementResponse {
            tangent: DMat::new(12, 12, tangent)?,
            ..response
        };
        Ok((response, g.global_vector(&less)?.to_vec()))
    }

    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>> {
        self.geometry(ctx)?;
        match &self.mass {
            Some(bar) => bar.mass(ctx, kind),
            None => Ok(None),
        }
    }

    fn self_weight(&self, acceleration: [Real; 3]) -> EResult<MemberLoad> {
        match &self.mass {
            Some(bar) => bar.self_weight(acceleration),
            None => Err(EngineError::new(
                "ENG-E-0013",
                "Nonlinear spatial bar: its section needs a density to weigh it.",
            )),
        }
    }

    fn geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        _u_e: &[Real],
        _committed: &[Real],
    ) -> EResult<Option<DMat>> {
        self.geometry(ctx).map(|_| None)
    }

    fn load_vector(&self, ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>> {
        let g = self.geometry(ctx)?;
        let span = self.span(&g, std::slice::from_ref(load))?;
        Ok(g.global_vector(&span.equivalent)?.to_vec())
    }

    fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        stations: &[Real],
    ) -> EResult<ElementOutput> {
        let g = self.geometry(ctx)?;
        let basic = self.basic(&g.local_vector(u_e)?);
        let span = self.span(&g, loads)?;
        let x = self.solve(&basic, committed, &span)?.unknowns;
        let ends = self.end_actions(&basic, &x, &span);
        let mut out = recover::stations(self.length, &ends, &Loads::new(&g, loads)?, stations)?;
        for station in &mut out {
            let [first, second] = self.axial_moments(&basic, &x, &span, station.position);
            station.forces_local[5] += first;
            station.forces_local[4] -= second;
        }
        Ok(ElementOutput {
            end_forces_local: ends.to_vec(),
            stations: out,
        })
    }

    fn section_states(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Vec<SectionState>> {
        let Sections::Fibers(sections) = &self.sections else {
            return Ok(Vec::new());
        };
        let g = self.geometry(ctx)?;
        let basic = self.basic(&g.local_vector(u_e)?);
        let solved = self.solve(&basic, committed, &self.span(&g, loads)?)?;
        let one = self.section_start();
        let mut trial = vec![0.0; one];
        let mut out = Vec::with_capacity(SECTIONS);
        for (k, section) in sections.iter().enumerate() {
            let x = &solved.unknowns[3 * k..3 * k + 3];
            let strain = about([x[0], x[1] / self.radius, x[2] / self.radius]);
            let start = self.unknowns() + k * one;
            let (sum, _) = section.bend(strain, &committed[start..start + one], &mut trial)?;
            let strains = section.strain_range(strain);
            out.push(SectionState {
                position: self.rule.position[k],
                axial_strain: strain[0],
                curvature: strain[2],
                axial_force: sum[0],
                moment: sum[2],
                about_y: Some([strain[1], sum[1]]),
                written: section.written(&strains),
                strains,
            });
        }
        Ok(out)
    }

    /// The capacity of a hinge changes with the axial force, but does not stretch the bar.
    fn symmetrized(&self) -> bool {
        self.hinged()
    }

    fn hinge_states(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Vec<HingeState>> {
        if !self.hinged() {
            return Ok(Vec::new());
        }
        let g = self.geometry(ctx)?;
        let basic = self.basic(&g.local_vector(u_e)?);
        let span = self.span(&g, loads)?;
        let solved = self.solve(&basic, committed, &span)?;
        let actions = self.felt(&solved.unknowns, &solved.history);
        let mut out = Vec::new();
        let mut at = SECTIONS * self.section_start();
        for (position, end) in self.ends.iter().enumerate() {
            let End::Hinge(hinge) = end else { continue };
            let mut state = [0.0; HINGE_STATE];
            state.copy_from_slice(&solved.history[at..at + HINGE_STATE]);
            at += HINGE_STATE;
            let axial = actions[0] + span.sections[position * (SECTIONS - 1)][0];
            // The positive face: at end i it is the action with its sign changed.
            let side = if position == 0 { -1.0 } else { 1.0 };
            let mut moment = [0.0; 2];
            for (plane, (axis, sign)) in ABOUT.into_iter().enumerate() {
                moment[axis] = sign * side * actions[1 + 2 * plane + position];
            }
            out.push(HingeState {
                position: position as Real,
                plastic_rotation: [state[0], state[1]],
                traveled: state[2] + state[3],
                axial_force: axial,
                moment,
                usage: hinge.usage(axial, moment, &state),
            });
        }
        Ok(out)
    }

    /// The history has the actions of the bar, so nothing is solved again.
    fn hinge_work(&self, from: &[Real], to: &[Real]) -> EResult<[Real; 2]> {
        self.check(from)?;
        self.check(to)?;
        let own = [from, to].map(|history| self.actions(history));
        let felt = [from, to].map(|history| self.felt(history, history));
        let mut at = self.unknowns() + SECTIONS * self.section_start();
        let mut work = [0.0; 2];
        for (position, end) in self.ends.iter().enumerate() {
            if !matches!(end, End::Hinge(_)) {
                continue;
            }
            // The positive face, as in the states of the hinges.
            let side = if position == 0 { -1.0 } else { 1.0 };
            for (plane, (axis, sign)) in ABOUT.into_iter().enumerate() {
                let action = 1 + 2 * plane + position;
                let turned = sign * side * (to[at + axis] - from[at + axis]);
                let [own, felt] = [own, felt].map(|[a, b]| (a[action] + b[action]) / 2.0);
                work[0] += felt * turned;
                work[1] += (felt - own) * turned;
            }
            at += HINGE_STATE;
        }
        Ok(work)
    }
}

impl PlasticFrame3D {
    fn first_state(&self) -> Vec<Real> {
        let mut state = vec![0.0; self.unknowns()];
        for _ in 0..SECTIONS {
            state.extend(self.first_history());
        }
        state.resize(self.state_len(), 0.0);
        state
    }

    /// N and the end moments that the hinges feel: those of the bar and of its damping, which
    /// is at the end of the history.
    fn felt(&self, unknowns: &[Real], history: &[Real]) -> [Real; 5] {
        let mut actions = self.actions(unknowns);
        if self.damping.is_some() {
            let damping = &history[history.len() - DAMPING_STATE..];
            actions.iter_mut().zip(damping).for_each(|(a, d)| *a += d);
        }
        actions
    }

    /// Force, tangent, and history of a bar in equilibrium, whose equations are factorized.
    fn response(
        &self,
        g: &Geometry,
        (basic, span): (&Basic, &Span),
        solved: &solve::Solved,
    ) -> EResult<ElementResponse> {
        let mut force = self.end_actions(basic, &solved.unknowns, span);
        for (value, equivalent) in force.iter_mut().zip(span.equivalent) {
            *value = finite(*value + equivalent, "Internal force")?;
        }
        Ok(ElementResponse {
            internal_force: g.global_vector(&force)?.to_vec(),
            tangent: g.global_matrix(&self.tangent(basic, solved, span)?)?,
            trial_state: self.history(solved),
        })
    }

    fn hinge_count(&self) -> usize {
        let hinges = self.ends.iter().filter(|end| matches!(end, End::Hinge(_)));
        hinges.count()
    }

    fn check(&self, committed: &[Real]) -> EResult<()> {
        vector(committed, self.state_len(), "Accepted history")
    }
}
