//! Custom exchange data; without a JSON parser or external dependency.
use crate::*;
use std::{collections::BTreeMap, sync::Arc};

/// Minimal JSON value constructed in memory, without a parser or serializer.
///
/// Finite numbers required when each consumer validates; ordered objects and
/// no duplicate keys. Schemas are supplied as JSON String. The serialization
/// boundary and complete results schema are left to other tickets.
#[derive(Clone, Debug, PartialEq)]
pub enum JsonValue {
    /// Null value.
    Null,
    /// Boolean value.
    Bool(bool),
    /// Real number (its unit is declared by the field).
    Number(Real),
    /// Unicode text.
    String(String),
    /// Ordered sequence.
    Array(Vec<JsonValue>),
    /// Object with unique keys.
    Object(BTreeMap<String, JsonValue>),
}

/// Motion of an element at the end of a step of time.
#[derive(Clone, Copy, Debug)]
pub struct Moving<'a> {
    /// Velocities in the order of its displacements, m/s and rad/s.
    pub velocity: &'a [Real],
    /// Time since its accepted history, s, above zero.
    pub step: Real,
    /// What the velocities change for a unit change of the displacements, 1/s.
    pub rate: Real,
}

/// Trial uniaxial response, preserving the committed state intact.
#[derive(Clone, Debug, PartialEq)]
pub struct UniaxialResponse {
    /// Stress in Pa, or force in N for a spring law.
    pub stress: Real,
    /// Consistent derivative: Pa, or N/m for a spring.
    pub tangent: Real,
    /// Finite trial history of length state_len; units according to the law.
    pub trial_state: Vec<Real>,
}
/// Generalized section response.
#[derive(Clone, Debug, PartialEq)]
pub struct SectionResponse {
    /// D2: [N, Mz]; D3: [N, My, Mz, T], in N and N·m.
    pub resultants: Vec<Real>,
    /// Derivative of resultants with respect to strains; square and symmetric v1.
    pub tangent: DMat,
    /// Finite flat history, length declared by the section.
    pub trial_state: Vec<Real>,
}
/// Resolved parameters: SI properties and optional constitutive references.
///
/// Each kind documents keys and requirements; no automatic validation.
#[derive(Clone, Default)]
pub struct ElementParams {
    /// SI scalar properties with custom names (for example area in m²).
    pub scalars: BTreeMap<String, Real>,
    /// Already resolved section, if the element needs it.
    pub section: Option<Arc<dyn SectionLaw>>,
    /// Already resolved law, if the element needs it.
    pub law: Option<Arc<dyn UniaxialLaw>>,
}
/// Minimal borrowed view for factories; neither assembles nor modifies engine-model.
pub struct ModelView<'a> {
    /// Dimension that the requested element must support.
    pub dim: Dim,
    /// Available identifiers and SI coordinates; unique and finite.
    pub nodes: &'a [(NodeId, [Real; 3])],
}
/// Borrowed element context, independent of trial state.
pub struct ElementCtx<'a> {
    /// Global dimension; D2 in X-Y.
    pub dim: Dim,
    /// Coordinates in m, per node; D2 requires Z = 0.
    pub coords: &'a [[Real; 3]],
    /// Previously resolved parameters; the consumer checks requirements.
    pub params: &'a ElementParams,
}
/// Global element response.
#[derive(Clone, Debug, PartialEq)]
pub struct ElementResponse {
    /// Forces in N and moments in N·m, node then DOF.
    pub internal_force: Vec<Real>,
    /// Derivative with respect to displacements in m and rotations in rad; symmetric v1.
    pub tangent: DMat,
    /// Finite trial history, length state_len.
    pub trial_state: Vec<Real>,
}
/// Mass distribution; translations in kg and rotations in kg·m².
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MassKind {
    /// Mass lumped at nodes.
    Lumped,
    /// Mass consistent with the element interpolation.
    Consistent,
}
/// Load applied between the ends of a member.
///
/// Forces and moments use global axes; positions are x/L in `[0, 1]`.
/// An enum, so that adding a variant forces every element to decide:
/// implementations must reject what they do not support, never omit it.
#[derive(Clone, Debug, PartialEq)]
pub enum MemberLoad {
    /// Constant intensity over the whole length.
    Uniform {
        /// Global `[qx, qy, qz]` in N/m.
        force_per_length: [Real; 3],
        /// Global `[mx, my, mz]` in N·m/m.
        moment_per_length: [Real; 3],
    },
    /// Own weight of an element without bending stiffness, constant over its length.
    /// Its part across the axis goes half to each node and bends the element between them
    /// as a beam on two hinges. Elements that bend take their weight as [`Self::Uniform`].
    Weight {
        /// Global `[qx, qy, qz]` in N/m.
        force_per_length: [Real; 3],
    },
    /// Force that varies linearly from `start` to `end`; zero outside.
    Trapezoidal {
        /// Start x/L; requires 0 ≤ start < end ≤ 1.
        start: Real,
        /// End x/L.
        end: Real,
        /// Global intensity at `start`, N/m.
        force_per_length_start: [Real; 3],
        /// Global intensity at `end`, N/m.
        force_per_length_end: [Real; 3],
    },
    /// Concentrated force and moment at an interior section.
    Point {
        /// Section x/L; requires 0 < position < 1. At an end, use a nodal load.
        position: Real,
        /// Global force, N.
        force: [Real; 3],
        /// Global moment, N·m.
        moment: [Real; 3],
    },
    /// Stress-free strain, constant along the member, in LOCAL axes.
    InitialStrain {
        /// Elongation per length.
        axial: Real,
        /// `[ry′, rz′]`, rotation per length about local y and z, 1/m.
        curvature: [Real; 2],
    },
    /// Load of a member whose forces act beside its axis and move with the section, such as
    /// those on the top flange of a beam. [`Self::beside`] builds it.
    Eccentric {
        /// Global vector from the axis to the point where the forces act, m.
        arm: [Real; 3],
        /// The load; never another eccentric one.
        load: Box<Self>,
    },
    /// Constant force over the area of a surface element.
    Surface {
        /// Global `[px, py, pz]` in N/m².
        force_per_area: [Real; 3],
    },
    /// Pressure of a fluid or a soil on a surface element, along its local +z. It is
    /// `at_level + gradient · (level − Z)` where Z ≤ `level`, and zero above.
    Pressure {
        /// Global Z of the free surface, m. A factor does not change it.
        level: Real,
        /// Pressure at the free surface, N/m².
        at_level: Real,
        /// Increase per meter of depth, N/m³.
        gradient: Real,
    },
    /// Forces at the nodes that a surface element has already found for a load along a side or
    /// that changes inside it. Only for the element that found them.
    SurfaceNodal {
        /// `[Fx, Fy, Fz, Mx, My, Mz]` of each node, global axes, N and N·m.
        forces: Vec<[Real; 6]>,
    },
    /// Strain without stress of a surface element, in LOCAL axes.
    SurfaceStrain {
        /// `[εx, εy, γxy]` in the plane of the nodes.
        membrane: [Real; 3],
        /// `[κx, κy, κxy]`, 1/m; positive when the +z face stretches.
        curvature: [Real; 3],
    },
}
impl MemberLoad {
    /// Uniform intensities, for elements without other span loads.
    /// ENG-E-0013 for any other variant.
    pub fn uniform(&self) -> EResult<([Real; 3], [Real; 3])> {
        match *self {
            Self::Uniform {
                force_per_length,
                moment_per_length,
            } => Ok((force_per_length, moment_per_length)),
            _ => Err(EngineError::new(
                "ENG-E-0013",
                "This element accepts only uniform span loads.",
            )),
        }
    }
    /// The same load with its forces at `arm` from the axis, in global axes, m.
    /// ENG-E-0010 unless it is uniform, trapezoidal, or concentrated; ENG-E-0008 for a
    /// nonfinite arm.
    pub fn beside(self, arm: [Real; 3]) -> EResult<Self> {
        finite(&arm)?;
        match self {
            Self::Uniform { .. } | Self::Trapezoidal { .. } | Self::Point { .. } => {
                Ok(Self::Eccentric {
                    arm,
                    load: Box::new(self),
                })
            }
            _ => Err(EngineError::new(
                "ENG-E-0010",
                "Only the forces along a member can act beside its axis.",
            )),
        }
    }
    /// The load as if on the axis, and the arm from there to its forces.
    pub fn on_axis(&self) -> (&Self, [Real; 3]) {
        match self {
            Self::Eccentric { arm, load } => (load, *arm),
            _ => (self, [0.0; 3]),
        }
    }
    /// Checks that the positions are finite and in the range of each variant.
    /// ENG-E-0008 for nonfinite, ENG-E-0010 for out of range.
    pub fn check_positions(&self) -> EResult<()> {
        let (values, valid, message) = match *self {
            Self::Trapezoidal { start, end, .. } => (
                [start, end],
                0.0 <= start && start < end && end <= 1.0,
                "Trapezoidal load: requires 0 ≤ start < end ≤ 1.",
            ),
            Self::Point { position, .. } => (
                [position; 2],
                0.0 < position && position < 1.0,
                "Point load: requires 0 < position < 1; at an end use a nodal load.",
            ),
            Self::Eccentric { arm, ref load } => {
                finite(&arm)?;
                return load.check_positions();
            }
            Self::Uniform { .. }
            | Self::Weight { .. }
            | Self::InitialStrain { .. }
            | Self::Surface { .. }
            | Self::Pressure { .. }
            | Self::SurfaceNodal { .. }
            | Self::SurfaceStrain { .. } => return Ok(()),
        };
        finite(&values)?;
        if !valid {
            return Err(EngineError::new("ENG-E-0010", message));
        }
        Ok(())
    }
    /// Same load with every magnitude multiplied by `factor`; positions stay.
    /// ENG-E-0008 for a nonfinite input or product.
    pub fn scaled(&self, factor: Real) -> EResult<Self> {
        let mut out = self.clone();
        let values: Vec<&mut Real> = match &mut out {
            Self::Eccentric { load, .. } => {
                **load = load.scaled(factor)?;
                vec![]
            }
            Self::Uniform {
                force_per_length: a,
                moment_per_length: b,
            }
            | Self::Trapezoidal {
                force_per_length_start: a,
                force_per_length_end: b,
                ..
            }
            | Self::Point {
                force: a,
                moment: b,
                ..
            } => a.iter_mut().chain(b).collect(),
            Self::SurfaceNodal { forces } => forces.iter_mut().flatten().collect(),
            Self::SurfaceStrain {
                membrane,
                curvature,
            } => membrane.iter_mut().chain(curvature).collect(),
            Self::InitialStrain { axial, curvature } => {
                std::iter::once(axial).chain(curvature).collect()
            }
            Self::Pressure {
                at_level, gradient, ..
            } => vec![at_level, gradient],
            Self::Weight {
                force_per_length: force,
            }
            | Self::Surface {
                force_per_area: force,
            } => force.iter_mut().collect(),
        };
        for value in values {
            finite(&[*value])?;
            *value *= factor;
            finite(&[*value])?;
        }
        Ok(out)
    }
}
/// Resultants at an interior station, local positive face.
#[derive(Clone, Debug, PartialEq)]
pub struct StationResult {
    /// Dimensionless position x/L in [0, 1].
    pub position: Real,
    /// [N, Vy, Vz, T, My, Mz], forces in N and moments in N·m.
    pub forces_local: [Real; 6],
}
/// Recovery of local results, including supported span loads.
#[derive(Clone, Debug, PartialEq)]
pub struct ElementOutput {
    /// End actions: node and local DOF, negative face i and positive face j.
    pub end_forces_local: Vec<Real>,
    /// Stations in the requested order, with resultants per positive face.
    pub stations: Vec<StationResult>,
}
/// State of one integrated section of an element made of fibers.
#[derive(Clone, Debug, PartialEq)]
pub struct SectionState {
    /// Dimensionless position x/L in [0, 1].
    pub position: Real,
    /// Strain at the member axis.
    pub axial_strain: Real,
    /// Curvature about local z, 1/m.
    pub curvature: Real,
    /// Axial force, N, positive in tension.
    pub axial_force: Real,
    /// Moment about local z, N·m.
    pub moment: Real,
    /// `[curvature, moment]` about local y of a spatial bar; `None` in the plane.
    pub about_y: Option<[Real; 2]>,
    /// Least and greatest fiber strain per law, in the order of the section.
    pub strains: Vec<[Real; 2]>,
    /// The same on each law as it was written, before
    /// [`UniaxialLaw::over_length`](crate::UniaxialLaw::over_length).
    pub written: Vec<[Real; 2]>,
}
/// State of a plastic hinge at one end of a bar.
#[derive(Clone, Debug, PartialEq)]
pub struct HingeState {
    /// Dimensionless position x/L: 0 or 1.
    pub position: Real,
    /// Plastic rotation about local `[y, z]`, rad.
    pub plastic_rotation: [Real; 2],
    /// Rotation that the curve of the hinge has consumed, rad.
    pub traveled: Real,
    /// Axial force, N, positive in tension.
    pub axial_force: Real,
    /// Moment about local `[y, z]` on the positive face, N·m.
    pub moment: [Real; 2],
    /// Moment over what the hinge resists now with its axial force: 1 while it turns.
    pub usage: Real,
}
/// State of a seismic isolator.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IsolatorState {
    /// Horizontal displacement of the upper end from the axis of the isolator, along X and Y, m.
    pub displacement: [Real; 2],
    /// Horizontal force along X and Y, N.
    pub force: [Real; 2],
    /// Axial force, N, positive in tension.
    pub axial_force: Real,
    /// Vertical elongation of what is elastic, m; positive where a pendulum has lifted.
    pub elongation: Real,
}
/// Resultants of a surface element at one point, per meter of width.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfacePoint {
    /// Natural coordinates in `[-1, 1]`; the corners follow the node order.
    pub natural: [Real; 2],
    /// `[Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy]` in local axes: N/m, N·m/m, and N/m.
    /// Tension is positive; a positive moment stretches the face of the +z normal.
    pub resultants: [Real; 8],
}
/// What a constant geometric stiffness adds to the recovery of an element.
#[derive(Clone, Debug, PartialEq)]
pub struct GeometricOutput {
    /// Terms to add to the end actions and stations of `Element::recover`. Forces keep
    /// the axes of the undeformed element; moments include the axial force acting on
    /// the deflection.
    pub added: ElementOutput,
    /// `[N v′, N w′]` per station, in N: the transverse force minus this is the shear
    /// normal to the deflected axis, which is the slope of the moment.
    pub inclined_axial: Vec<[Real; 2]>,
}
/// State whose section forces act on the displacements of a member, in the calls
/// `lateral_stiffness` and `lateral_recover` of `Element`.
#[derive(Clone, Copy, Debug)]
pub struct SectionReference<'a> {
    /// Global displacements of its nodes.
    pub displacements: &'a [Real],
    /// Span loads.
    pub loads: &'a [MemberLoad],
    /// Concentrated span loads of something that moves with the sections and balances them, as
    /// a tendon in its duct. The section forces are those of the member and that together.
    pub inside: &'a [MemberLoad],
}
/// Nominal case reference, without normalization or an implicit case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseRef(pub String);
/// Terminal analysis state, independent of input or I/O errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// All requested steps were committed.
    Completed,
    /// The last committed step is preserved; without hidden retries.
    NotConverged,
    /// Loss of stability detected and documented.
    Unstable,
    /// Cooperatively cancelled; the last committed state is preserved.
    Cancelled,
}
/// Dimensionless, finite, positive relative tolerances.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tolerances {
    /// Relative force criterion.
    pub force_rel: Real,
    /// Relative displacement criterion.
    pub disp_rel: Real,
    /// Relative energy criterion.
    pub energy_rel: Real,
}
/// Explicit step report; norms are relative and dimensionless.
#[derive(Clone, Debug, PartialEq)]
pub struct StepReport {
    /// Step index counted from one.
    pub step: u32,
    /// Dimensionless load factor.
    pub load_factor: Real,
    /// Number of iterations executed.
    pub iterations: u32,
    /// Relative force imbalance norm.
    pub residual_norm: Real,
    /// Relative displacement increment norm.
    pub displacement_norm: Real,
    /// Relative energy increment norm.
    pub energy_norm: Real,
    /// Whether the declared tolerances were met.
    pub converged: bool,
    /// Tolerances actually used, without implicit values.
    pub tolerances: Tolerances,
}
/// Convergence history ordered by step, including the failed attempt.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConvergenceReport {
    /// Reports of attempts made; empty list if cancelled beforehand.
    pub steps: Vec<StepReport>,
}
/// Terminal result; EResult is reserved for input, contract, or I/O failures.
#[derive(Clone, Debug)]
pub struct AnalysisOutcome {
    /// Final state, without turning lack of convergence into success.
    pub status: Status,
    /// Norms and tolerances of all attempts.
    pub report: ConvergenceReport,
    /// Diagnostics from the core catalog, with relevant context.
    pub diagnostics: Vec<Diagnostic>,
}
/// Capabilities a method requires before starting.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Requirements {
    /// Requires assembled mass.
    pub mass: bool,
    /// Requires geometric stiffness.
    pub geometric: bool,
    /// Requires nonlinear constitutive response.
    pub nonlinear: bool,
    /// Required cases by name; empty allows selection through settings.
    pub cases: Vec<CaseRef>,
}
/// Address of a field in a results/1 block; no serialization in this ticket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultKey {
    /// Block: nodes, members, modes, cases, combinations, envelopes,
    /// convergence, diagnostics, or provenance.
    pub block: String,
    /// Custom text identifier for an entity or case; None for global metadata.
    pub entity: Option<String>,
    /// Field name; its units and semantics are declared by the producer.
    pub field: String,
}
/// Minimal value transportable by ResultSink; finite numerics in SI.
///
/// Full provenance and results/1 filters belong to ENG-CORE-005.
#[derive(Clone, Debug)]
pub enum ResultValue {
    /// SI scalar value.
    Scalar(Real),
    /// SI vector in the order documented by the field.
    Vector(Vec<Real>),
    /// Text, also useful for provenance metadata.
    Text(String),
    /// Local member result.
    Element(ElementOutput),
    /// Convergence report.
    Convergence(ConvergenceReport),
    /// Diagnostics with core codes.
    Diagnostics(Vec<Diagnostic>),
}
