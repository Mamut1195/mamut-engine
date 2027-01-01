//! Builds an `engine-input/1` document with functions and runs it.
//!
//! [`Structure`] adds no calculations: every analysis goes through [`crate::run`] with
//! the document that [`Structure::document`] returns.
use crate::{run::complete, AnalysisFault, Results};
use engine_core::units::{Dimension, UnitSystem};
use engine_core::{Dim, Dof};
use engine_loads::seismic::TorsionAmplification;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

mod newton;
mod raft;
mod staged;
mod vibration;
pub use raft::{Consolidation, GroundLayer, RaftOptions};
pub use staged::{
    AgeCurve, AgeingMaterial, ConstructionStage, CreepCoefficient, CreepTerm, RelaxationLaw,
    ShorteningOptions, StageCombination, StageLoad, StagedOptions, StagedTendon, Stressing,
    TendonLine, TendonPiece, TendonShape,
};
pub use vibration::{
    Control, ControlValue, Crossing, CrossingVibration, Damper, DirectIntegration, EnergyGroup,
    Excitation, FootfallOptions, Gust, Gusts, HarmonicFactor, HarmonicLoad, HarmonicOptions,
    HistoryStates, InitialMotion, LocalDamping, MovingLoadsOptions, NonlinearHistory, PartDamping,
    PowerDamper, RandomCorrelation, RandomSource, RandomVibrationOptions, Rayleigh, StepHarmonic,
    StepImpulse, StepRule, TimeForce, Train, Walk,
};

const TRANSLATIONS: [Dof; 3] = [Dof::Ux, Dof::Uy, Dof::Uz];
const ALL: [Dof; 6] = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];
const PLANE: [Dof; 3] = [Dof::Ux, Dof::Uy, Dof::Rz];

#[derive(Clone, Debug)]
enum Hold {
    Fixed,
    Pinned,
    Only(Vec<Dof>),
}

#[derive(Clone, Debug)]
struct Case {
    name: String,
    lists: BTreeMap<&'static str, Vec<Value>>,
    self_weight: Option<[f64; 3]>,
    seismic: Option<Value>,
}

/// Spectrum for one direction, with pseudo-accelerations supplied by the user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spectrum {
    /// Global direction.
    pub direction: [f64; 3],
    /// `(period in s, acceleration)`, by ascending period, with the acceleration in the
    /// length unit of the structure per s². Linear between points; a period outside the
    /// table is an error.
    pub points: Vec<(f64, f64)>,
    /// Damping ratio of the table, also used by the CQC combination.
    pub damping: f64,
    /// Acceleration of the mass that the modes do not represent, in the units of `points`;
    /// zero leaves it out. It is usually the acceleration at period zero.
    pub residual_acceleration: f64,
    /// Least base shear along the direction, such as a share of the static one; zero asks
    /// for none. If the shear is smaller, all the values of this direction grow in the same
    /// proportion, drifts too, and [`Envelope::scale`] says how much.
    ///
    /// [`Envelope::scale`]: crate::Envelope::scale
    pub minimum_base_shear: f64,
    /// Accidental eccentricity over the width of each story across the direction, such as
    /// 0.05; zero asks for none. The story shears act at that distance to both sides, and its response adds to every value. Needs a [`Structure::story`] for
    /// each floor. [`Envelope::accidental_torsion`] has the moments.
    ///
    /// [`Envelope::accidental_torsion`]: crate::Envelope::accidental_torsion
    pub eccentricity: f64,
    /// Increases that torsion where the building already twists; none leaves it.
    pub torsion_amplification: Option<TorsionAmplification>,
}

/// Base shear of a [`SeismicLoad`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SeismicShear {
    /// Its ratio to the seismic weight.
    Coefficient(f64),
    /// Its value, a force.
    Total(f64),
}

/// Equivalent lateral force of an earthquake, for [`Structure::seismic_load`]. Every number
/// comes from the user or from a code: there are none here.
#[derive(Clone, Debug, PartialEq)]
pub struct SeismicLoad {
    /// Horizontal global direction.
    pub direction: [f64; 3],
    /// Cases whose downward loads are the seismic weight, with their factors, such as the
    /// dead load and a quarter of the live load.
    pub weight: Vec<(String, f64)>,
    /// Total force.
    pub shear: SeismicShear,
    /// Exponent of the height in the share of each story: 1 is an inverted triangle.
    pub exponent: f64,
    /// Accidental eccentricity over the width of the story across the direction, such as
    /// 0.05 or -0.05. Positive turns the building about +Z.
    pub eccentricity: f64,
    /// Increases the torsion where the building already twists; none leaves it. It needs one
    /// more linear solution.
    pub torsion_amplification: Option<TorsionAmplification>,
    /// Height of the base, a length; `None` is the lowest story level. The weight at the
    /// base or below it gets no force.
    pub base: Option<f64>,
}

fn amplify(object: &mut Value, rule: Option<TorsionAmplification>) {
    if let Some(TorsionAmplification { limit, maximum }) = rule {
        object["torsion_amplification"] = json!({"limit": limit, "maximum": maximum});
    }
}

/// How [`Structure::response_spectrum`] adds the directions of the earthquake.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Directions {
    /// Square root of the sum of squares.
    #[default]
    Srss,
    /// Each direction in full with this share of the others, such as 0.3; the greatest.
    Percentage(f64),
    /// The critical angle of the first two spectra about the third axis, for each value.
    /// The directions must be perpendicular.
    Cqc3,
}

/// Combination of the modes of a spectrum.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Modes {
    /// Complete quadratic combination: right also for modes with close periods.
    #[default]
    Cqc,
    /// Square root of the sum of squares: only for modes with periods far apart.
    Srss,
}

/// Options of [`Structure::response_spectrum`]; `..Default::default()` leaves the rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpectrumOptions {
    /// Number of modes.
    pub modes: usize,
    /// One spectrum per direction.
    pub spectra: Vec<Spectrum>,
    /// Combination of the modes.
    pub modal: Modes,
    /// Combination of the directions.
    pub directions: Directions,
    /// Static loads that act with the earthquake, for the design of the members.
    pub combinations: Vec<SpectrumCombination>,
    /// Solves also the combinations of [`Structure::combination`], without the earthquake, in
    /// [`Results::combinations`]: the envelopes and designs then take them all.
    pub with_loads: bool,
}

/// Static loads together with the earthquake of all the directions, in both senses.
#[derive(Clone, Debug, PartialEq)]
pub struct SpectrumCombination {
    /// Identifier, for [`Results::seismic_combination`].
    pub id: String,
    /// Cases, such as gravity, with their factors.
    pub static_loads: Vec<(String, f64)>,
    /// What multiplies the earthquake; not negative.
    pub spectrum_factor: f64,
}

fn terms_json(terms: &[(String, f64)]) -> Vec<Value> {
    let terms = terms.iter();
    terms
        .map(|(case, factor)| json!({"case": case, "factor": factor}))
        .collect()
}

/// Recorded ground acceleration along one direction, linear between points.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundMotion {
    /// Global direction.
    pub direction: [f64; 3],
    /// Accelerations at equal time steps from t = 0, in the length unit of the structure
    /// per s².
    pub accelerations: Vec<f64>,
}

/// Options of [`Structure::time_history`]; `..Default::default()` leaves the rest empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimeHistoryOptions {
    /// Modes that respond dynamically; the rest respond statically. Unused with `direct`.
    pub modes: usize,
    /// Ground motions acting together, all with the same number of points unless there is
    /// something else.
    pub motions: Vec<GroundMotion>,
    /// Time between points, s.
    pub time_step: f64,
    /// Number of points; 0 takes those of the longest motion.
    pub steps: usize,
    /// Damping ratio of every mode, unless `mode_damping` or `rayleigh` gives it.
    pub damping: f64,
    /// Damping ratio of each mode.
    pub mode_damping: Vec<f64>,
    /// Damping of Rayleigh.
    pub rayleigh: Option<Rayleigh>,
    /// Loads that change in time.
    pub forces: Vec<TimeForce>,
    /// Motion at t = 0; `None` is rest.
    pub initial: Option<InitialMotion>,
    /// Integrates the whole matrices step by step instead of the modes.
    pub direct: Option<DirectIntegration>,
    /// Lets the elements that can yield, crack, or slide do it, from the equilibrium with
    /// `static_loads`. It needs `direct`, where `modes` with their damping, if there are any,
    /// add to the rest of the damping.
    pub nonlinear: Option<NonlinearHistory>,
    /// Cases, such as gravity, and factors whose linear response adds in every instant.
    pub static_loads: Vec<(String, f64)>,
    /// Nodes whose motion is given in each step.
    pub nodes: Vec<u32>,
    /// Members and springs whose end forces are given in each step.
    pub members: Vec<u32>,
}

/// Rectangle of a fiber section, divided into equal strips along local y.
#[derive(Clone, Debug, PartialEq)]
pub struct FiberPatch {
    /// Name given to [`Structure::concrete`], [`Structure::steel`], or [`Structure::material`].
    pub material: String,
    /// Least and greatest local y, from the member axis.
    pub y: [f64; 2],
    /// Least and greatest local z.
    pub z: [f64; 2],
    /// Number of strips.
    pub strips: usize,
}

/// Area of a section of fibers for a member of space, about its local axes. Coordinates are
/// `[y, z]` from the member axis, and `strips` divides along y and z.
#[derive(Clone, Debug, PartialEq)]
pub enum FiberArea {
    /// Rectangle.
    Rectangle {
        /// Name of the material.
        material: String,
        /// Least and greatest local y.
        y: [f64; 2],
        /// Least and greatest local z.
        z: [f64; 2],
        /// Strips along y and z.
        strips: [usize; 2],
    },
    /// Polygon, concave or not, whose sides do not cross.
    Polygon {
        /// Name of the material.
        material: String,
        /// Corners in order.
        points: Vec<[f64; 2]>,
        /// Polygons inside it without material.
        holes: Vec<Vec<[f64; 2]>>,
        /// Strips of its bounding box along y and z.
        strips: [usize; 2],
    },
    /// Circle or tube.
    Circle {
        /// Name of the material.
        material: String,
        /// Center.
        center: [f64; 2],
        /// Outer radius.
        radius: f64,
        /// Zero for a whole circle.
        inner_radius: f64,
        /// Rings of equal thickness.
        rings: usize,
        /// Equal angles.
        sectors: usize,
    },
}

/// Bar of reinforcement of a section of [`FiberArea`].
#[derive(Clone, Debug, PartialEq)]
pub struct SpatialFiberBar {
    /// Name of the material.
    pub material: String,
    /// Its area.
    pub area: f64,
    /// Local `[y, z]`, from the member axis.
    pub at: [f64; 2],
}

/// Moments that a [`Hinge`] resists with one axial force.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HingePoint {
    /// Axial force, positive in tension.
    pub axial: f64,
    /// Magnitudes of the negative and the positive moment about local y.
    pub about_y: [f64; 2],
    /// The same about local z.
    pub about_z: [f64; 2],
}

/// Plastic hinge for the ends of spatial members, given to [`Structure::hinge`].
#[derive(Clone, Debug, PartialEq)]
pub struct Hinge {
    /// Points in increasing order of axial force, straight between them.
    pub capacity: Vec<HingePoint>,
    /// `n` of `(|My|/cy)ⁿ + (|Mz|/cz)ⁿ = 1`, greater than 1; 2 is an ellipse.
    pub exponent: f64,
    /// `[plastic rotation, part of the capacity]` about y, from rotation 0.
    pub curve_y: Vec<[f64; 2]>,
    /// The same about z.
    pub curve_z: Vec<[f64; 2]>,
    /// Part of the rotation inside the greatest one reached that also moves along the curve: 0
    /// follows the envelope, and 1 counts every cycle in full.
    pub repeated: f64,
}

/// Horizontal behavior of an [`Isolator`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IsolatorBehavior {
    /// Elastic rubber.
    Rubber {
        /// Force per length.
        stiffness: f64,
    },
    /// Rubber with a lead core.
    LeadRubber {
        /// After yielding.
        stiffness: f64,
        /// Before yielding, greater than the other one.
        initial_stiffness: f64,
        /// Force at zero displacement of a wide cycle.
        strength: f64,
    },
    /// Slider on a spherical dish. It lifts instead of pulling.
    FrictionPendulum {
        /// Of its motion.
        radius: f64,
        /// Coefficient of friction, constant.
        friction: f64,
        /// Before sliding.
        initial_stiffness: f64,
    },
}

/// Seismic isolator with a vertical axis, given to [`Structure::isolator`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Isolator {
    /// Both horizontal directions together.
    pub behavior: IsolatorBehavior,
    /// Vertical stiffness in compression, force per length.
    pub vertical_stiffness: f64,
    /// In tension; by default the same, and none in a pendulum.
    pub tension_stiffness: Option<f64>,
    /// Part of the moment of the weight on the displacement that the lower node takes. By default
    /// 0.5; 1 for a pendulum with its dish below.
    pub moment_at_bottom: Option<f64>,
}

/// Reinforcement at one local y of a fiber section.
#[derive(Clone, Debug, PartialEq)]
pub struct FiberBar {
    /// Name of the material.
    pub material: String,
    /// Area of the whole layer.
    pub area: f64,
    /// Local y, from the member axis.
    pub y: f64,
}

/// Lateral loads that a pushover scales. A `&str` is a case.
#[derive(Clone, Debug, PartialEq)]
pub enum LateralPattern {
    /// Sum of cases with their factors, such as one along X and part of another along Y.
    Cases(Vec<(String, f64)>),
    /// The mass times a direction.
    Uniform([f64; 3]),
    /// The mass times a mode of the structure at rest, with its torsion.
    Modal {
        /// Global direction, along which the resultant is one unit of force of the SI.
        direction: [f64; 3],
        /// Modes that are looked for.
        modes: usize,
        /// The one that pushes, from 1; by default, that with the most mass along `direction`.
        mode: Option<usize>,
    },
    /// Modal pushover: one push with each mode, and the combination of what each one adds to
    /// gravity at its performance point. [`Results::envelopes`] has it.
    EachMode {
        /// Global direction.
        direction: [f64; 3],
        /// Modes that are looked for. Those without mass along `direction` do not push.
        modes: usize,
        /// Damping ratio for CQC; without it, SRSS.
        damping: Option<f64>,
    },
}

impl From<&str> for LateralPattern {
    fn from(case: &str) -> Self {
        Self::Cases(vec![(case.into(), 1.0)])
    }
}

/// From the elastic displacement of an oscillator to the inelastic one.
#[derive(Clone, Debug, PartialEq)]
pub enum DemandRule {
    /// N2 method of Fajfar.
    N2 {
        /// End of the constant acceleration of the spectrum, s.
        corner_period: f64,
    },
    /// Coefficients of the caller, straight between their points and constant beyond.
    Coefficients {
        /// Periods, s, ascending.
        periods: Vec<f64>,
        /// Ratios of the elastic force over the yield one, ascending.
        strengths: Vec<f64>,
        /// One row per period with one coefficient per ratio.
        values: Vec<Vec<f64>>,
    },
}

/// Earthquake whose displacement is looked for on the curve of a pushover.
#[derive(Clone, Debug, PartialEq)]
pub struct PushoverDemand {
    /// Global direction of the earthquake.
    pub direction: [f64; 3],
    /// Elastic spectrum: `(period in s, acceleration)`, linear between points.
    pub spectrum: Vec<(f64, f64)>,
    /// Damping ratio of the spectrum.
    pub damping: f64,
    /// Displacement of the inelastic oscillator.
    pub rule: DemandRule,
    /// Without it, the bilinear curve is horizontal after yielding. With it, the curve hardens
    /// or softens, and its first line crosses the curve at this part of the yield force.
    pub secant: Option<f64>,
    /// Fits the curve up to the displacement found, repeating, instead of up to its end.
    pub iterate: bool,
    /// Control displacement over that of the oscillator; by default, the participation factor.
    pub control_ratio: Option<f64>,
}

/// Concrete that cracks and crushes in walls and slabs. Positive magnitudes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CrackedConcrete {
    /// Strength in compression.
    pub fc: f64,
    /// Strain at that strength. The modulus is `2 fc/ec0`.
    pub ec0: f64,
    /// Stress kept after crushing.
    pub fcu: f64,
    /// Strain where the stress is `fcu`.
    pub ecu: f64,
    /// Strength in tension.
    pub ft: f64,
    /// Energy that opens a crack, force per length; needed with `ft`.
    pub fracture_energy: f64,
    /// Density of the section with its bars.
    pub density: f64,
}

/// Layer of bars of a [`ReinforcedSection`].
#[derive(Clone, Debug, PartialEq)]
pub struct ShellBars {
    /// Name of a steel, as in [`Structure::steel`].
    pub material: String,
    /// Area per width: a length.
    pub area: f64,
    /// Height over the plane of the nodes along local z.
    pub z: f64,
    /// Angle from local x to the bars, rad.
    pub angle: f64,
}

/// Wall or slab up to damage, for [`Structure::reinforced_section`].
#[derive(Clone, Debug, PartialEq)]
pub struct ReinforcedSection {
    /// Thickness, centered on the nodes.
    pub thickness: f64,
    /// Strips of the thickness: about ten for a slab.
    pub strips: usize,
    /// Concrete.
    pub concrete: CrackedConcrete,
    /// Length of the zone that crushes with `ecu`; by default, the thickness.
    pub crushing_length: Option<f64>,
    /// Layers of bars.
    pub bars: Vec<ShellBars>,
}

/// Displacement that a pushover controls. A node and its DOF turn into the first one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PushoverControl {
    /// A DOF of a node.
    Dof(u32, Dof),
    /// The horizontal displacement of a node along an angle, rad, from global X towards Y. The
    /// base shear of the curve is along it.
    Angle(u32, f64),
}

impl From<(u32, Dof)> for PushoverControl {
    fn from((node, dof): (u32, Dof)) -> Self {
        Self::Dof(node, dof)
    }
}

/// Options of [`Structure::pushover`].
#[derive(Clone, Debug, PartialEq)]
pub struct PushoverOptions {
    /// Cases and factors that act first and stay.
    pub gravity: Vec<(String, f64)>,
    /// Lateral pattern, scaled along the curve.
    pub lateral: LateralPattern,
    /// Eccentricity of a pattern by the mass, as a share of the width of each floor across its
    /// direction, from -1 to 1: it adds the moment about Z of the force of the floor. Positive
    /// moments are about +Z. It needs [`Structure::story`]; zero for none.
    pub eccentricity: f64,
    /// Displacement that is controlled, usually that of the roof.
    pub control: PushoverControl,
    /// Displacements to go through, length or rad; several make cycles.
    pub targets: Vec<f64>,
    /// Greatest increment between points of the curve, length or rad.
    pub step: f64,
    /// Adds P-Delta to members and shells. Needs fiber members, or elastic ones in the space.
    pub second_order: bool,
    /// Displacements of the control whose results are wanted, as cases `state1`, `state2`…
    pub states: Vec<f64>,
    /// Earthquake whose displacement is looked for; the case `performance` has its results.
    pub performance: Option<PushoverDemand>,
}

/// A model written with functions, with Z upward.
///
/// Values and results are in SI, or in the system given to [`Self::with_units`]:
///
/// | System | Force | Length | Stress | Mass |
/// | --- | --- | --- | --- | --- |
/// | `Si` | N | m | Pa | kg |
/// | `KilonewtonMeter` | kN | m | kPa | t |
/// | `NewtonMillimeter` | N | mm | MPa | t |
/// | `TonneForceMeter` | tonf | m | tonf/m² | tonf·s²/m |
/// | `KipInch` | kip | in | ksi | kip·s²/in |
///
/// The other quantities follow from these, such as density in t/mm³ with N and mm. Time is
/// in s, angles in rad, and changes of temperature in K. The engine always computes in SI.
///
/// Nodes get the DOFs that their elements use, so nodes with only trusses do not
/// rotate. Errors in the model are reported by the analysis, not by these functions.
///
/// ```
/// use engine_api::Structure;
/// let mut s = Structure::plane();
/// s.node(1, [0.0, 0.0, 0.0]).node(2, [4.0, 0.0, 0.0]);
/// s.material("steel", &[("E", 200e9)]);
/// s.section("beam", &[("A", 0.01), ("I", 8e-5)]);
/// s.member(1, [1, 2], "beam", "steel");
/// s.fixed(1);
/// s.node_load("Q", 2, [0.0, -12e3, 0.0, 0.0, 0.0, 0.0]);
/// let results = s.static_linear()?;
/// let tip = results.case("Q").and_then(|c| c.node(2)).map(|n| n.uy());
/// assert!((tip.unwrap_or(0.0) + 0.016).abs() < 1e-12); // P L³ / (3 E I)
/// # Ok::<(), engine_api::AnalysisFault>(())
/// ```
#[derive(Clone, Debug)]
pub struct Structure {
    dim: Dim,
    units: UnitSystem,
    nodes: Vec<(u32, [f64; 3])>,
    /// Positions in [`ALL`] of the DOFs that something uses.
    active: BTreeMap<u32, BTreeSet<usize>>,
    members: Vec<Value>,
    sections: Vec<Value>,
    laws: Vec<Value>,
    supports: Vec<(u32, Hold)>,
    masses: Vec<Value>,
    prescribed: Vec<Value>,
    diaphragms: Vec<Value>,
    rigid_links: Vec<Value>,
    base_springs: Vec<Value>,
    edge_moments: Vec<Value>,
    springs: Vec<Value>,
    shells: Vec<Value>,
    shell_beds: Vec<Value>,
    member_beds: Vec<Value>,
    shell_materials: Vec<Value>,
    shell_sections: Vec<Value>,
    hinges: Vec<Value>,
    isolators: Vec<Value>,
    stories: Vec<Value>,
    groups: Vec<Value>,
    strips: Vec<Value>,
    struts: Vec<Value>,
    cases: Vec<Case>,
    combinations: Vec<Value>,
    mass_source: Option<Value>,
    concrete_design: Option<Value>,
    steel_design: Option<Value>,
    load_envelopes: Vec<Value>,
    connection_design: Option<Value>,
    masonry_design: Option<Value>,
    foundations: Option<Value>,
    allow_experimental: bool,
}

/// Parts of the structure read as one bar, by [`Structure::strip`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Strip {
    /// Members and springs.
    pub members: Vec<u32>,
    /// Walls and slabs.
    pub shells: Vec<u32>,
    /// Points where its axis starts and ends; the moments are about it.
    pub from: [f64; 3],
    /// See [`Self::from`].
    pub to: [f64; 3],
    /// Global reference for local z. By default +Z, or +X for a vertical strip.
    pub orientation: Option<[f64; 3]>,
    /// Where to cut, x/L in increasing order. Empty: at both ends and at every line of nodes.
    pub positions: Vec<f64>,
}

/// Elastic ground under walls and slabs, for [`Structure::shell_bed`]. Moduli are pressures per
/// displacement.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShellBed {
    /// Walls and slabs that rest on it.
    pub shells: Vec<u32>,
    /// Modulus of subgrade reaction.
    pub modulus: f64,
    /// Nodes with another modulus.
    pub node_moduli: Vec<(u32, f64)>,
    /// Shear stress over the sliding on the ground; zero without friction.
    pub friction: f64,
    /// Second parameter of Pasternak and Vlasov, a force per length; zero without it.
    pub shear_stiffness: f64,
    /// Whether the ground goes on outside the border of the shells and helps there. Needed
    /// with `shear_stiffness`.
    pub beyond: Option<bool>,
    /// Global direction from the shells to the ground; by default −Z.
    pub toward: Option<[f64; 3]>,
    /// The ground does not pull and the shells come off it. Only for
    /// [`Structure::static_nonlinear`], and without `shear_stiffness`.
    pub compression_only: bool,
}

/// Members whose ground is wanted, as one foundation beam, for [`Structure::member_bed`]. The
/// ground itself is in [`MemberOptions::winkler`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemberBed {
    /// Members in the order of the results.
    pub members: Vec<u32>,
    /// Width of the contact, for the pressure.
    pub width: Option<f64>,
    /// Global direction from the members to the ground; by default down.
    pub toward: Option<[f64; 3]>,
    /// Even places along each member, both ends included; by default 5.
    pub stations: Option<usize>,
    /// The ground does not pull, and the members come off it. Only for
    /// [`Structure::static_nonlinear`].
    pub compression_only: bool,
}

/// Rigid rectangular footing on its ground, for [`Structure::base_springs`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FootingBase {
    /// Side along X, or along the first axis of `rotation`.
    pub width_x: f64,
    /// Side along Y, or along the second one.
    pub width_y: f64,
    /// Of the base, with firm ground against the sides.
    pub depth: f64,
    /// Of the ground at the strain that it will have.
    pub shear_modulus: f64,
    /// Of the ground.
    pub poisson: f64,
    /// Density of the ground and frequency of the motion, 1/s; without them, static springs.
    pub shaking: Option<[f64; 2]>,
    /// Axes of the footing by rows, if they are not those of the model.
    pub rotation: Option<[[f64; 3]; 3]>,
}

/// Options of the member just added. The defaults are none of them.
pub struct MemberOptions<'a>(&'a mut Value, UnitSystem);

impl MemberOptions<'_> {
    /// Plastic hinges at both ends, by the id given to [`Structure::hinge`]. Only in space, for
    /// [`Structure::pushover`], `nonlinearStatic`, and [`TimeHistoryOptions::nonlinear`].
    pub fn hinges(self, i: Option<&str>, j: Option<&str>) -> Self {
        let mut options = self;
        for (key, id) in [("hinge_i", i), ("hinge_j", j)] {
            if let Some(id) = id {
                options = options.set(key, json!(id));
            }
        }
        options
    }
    fn set(self, key: &str, value: Value) -> Self {
        self.0[key] = value;
        self
    }
    /// Rests it along its length on elastic ground, which pushes and pulls. Force per length and
    /// per displacement: `[ky, kz]` along its local axes in space, and `[k]` along y in 2D.
    pub fn winkler(self, stiffness: &[f64]) -> Self {
        let unit = self.1.unit(Dimension::STRESS);
        let names: &[&str] = if stiffness.len() == 1 {
            &["k"]
        } else {
            &["ky", "kz"]
        };
        let mut winkler = json!({});
        for (name, value) in names.iter().zip(stiffness) {
            winkler[*name] = json!(unit.to_si(*value));
        }
        let kind = ["frame3d.winkler", "frame2d.winkler"][usize::from(stiffness.len() == 1)];
        self.set("element", json!(kind)).set("winkler", winkler)
    }
    /// Global reference for local z. By default +Z, or +X for a vertical member.
    pub fn orientation(self, reference: [f64; 3]) -> Self {
        self.set("orientation", json!(reference))
    }
    /// Released moments `[T, My, Mz]` at the first node; in 2D only Mz counts.
    pub fn release_i(self, released: [bool; 3]) -> Self {
        self.set("release_i", json!(released))
    }
    /// Released moments `[T, My, Mz]` at the second node; in 2D only Mz counts.
    pub fn release_j(self, released: [bool; 3]) -> Self {
        self.set("release_j", json!(released))
    }
    /// Stiffness of the joint at the first node about local `[x, y, z]`, moment per rad; none is
    /// rigid. In 2D only z counts.
    pub fn spring_i(self, stiffness: [Option<f64>; 3]) -> Self {
        self.springs("spring_i", stiffness)
    }
    /// The same at the second node.
    pub fn spring_j(self, stiffness: [Option<f64>; 3]) -> Self {
        self.springs("spring_j", stiffness)
    }
    fn springs(self, key: &str, stiffness: [Option<f64>; 3]) -> Self {
        let mut springs = json!({});
        for (axis, value) in ["t", "my", "mz"].into_iter().zip(stiffness) {
            if let Some(value) = value {
                springs[axis] = json!(self.1.unit(Dimension::MOMENT).to_si(value));
            }
        }
        self.set(key, springs)
    }
    /// Rigid arms: global vectors from each node to the deformable part.
    pub fn offsets(self, i: [f64; 3], j: [f64; 3]) -> Self {
        let [i, j] = [i, j].map(|v| si(self.1, v, Dimension::LENGTH));
        self.set("offset_i", json!(i)).set("offset_j", json!(j))
    }
    /// Where the loads of its span act: `[y, z]` from the centroid of the section, in local axes,
    /// such as the flange under a slab. Only in space. Its own weight stays at the centroid.
    pub fn load_point(self, point: [f64; 2]) -> Self {
        let point = si(self.1, point, Dimension::LENGTH);
        self.set("load_point", json!(point))
    }
}

/// The same value with every number, which is a length, in SI.
fn si_lengths(units: UnitSystem, value: Value) -> Value {
    match value {
        Value::Array(items) => items.into_iter().map(|v| si_lengths(units, v)).collect(),
        Value::Object(fields) => {
            let fields = fields.into_iter();
            Value::Object(fields.map(|(k, v)| (k, si_lengths(units, v))).collect())
        }
        Value::Number(n) => match n.as_f64() {
            Some(v) => json!(units.unit(Dimension::LENGTH).to_si(v)),
            None => Value::Number(n),
        },
        other => other,
    }
}

fn si<const N: usize>(units: UnitSystem, values: [f64; N], quantity: Dimension) -> [f64; N] {
    let unit = units.unit(quantity);
    values.map(|value| unit.to_si(value))
}

/// Global `[Fx, Fy, Fz, Mx, My, Mz]`, or six values with other quantities.
fn si6(units: UnitSystem, values: [f64; 6], quantities: [Dimension; 2]) -> [f64; 6] {
    let [a, b, c, d, e, f] = values;
    let [a, b, c] = si(units, [a, b, c], quantities[0]);
    let [d, e, f] = si(units, [d, e, f], quantities[1]);
    [a, b, c, d, e, f]
}

fn parameters(units: UnitSystem, values: &[(&str, f64)]) -> Vec<Value> {
    values
        .iter()
        .map(|(name, value)| {
            // The analysis rejects any other name.
            let quantity = match *name {
                "E" | "G" | "fc" | "fcu" | "fy" => Dimension::STRESS,
                "rho" => Dimension::DENSITY,
                "A" | "Asy" | "Asz" => Dimension::AREA,
                "I" | "J" | "Iy" | "Iz" => Dimension::INERTIA,
                "Iw" => Dimension::WARPING,
                "ys" | "zs" | "beta_y" | "beta_z" => Dimension::LENGTH,
                _ => Dimension::NONE,
            };
            json!({"name": name, "value": units.unit(quantity).to_si(*value)})
        })
        .collect()
}

fn labels<'a>(dofs: impl IntoIterator<Item = &'a Dof>) -> Vec<String> {
    dofs.into_iter().map(|d| format!("{d:?}")).collect()
}

fn components(values: [f64; 6]) -> Vec<Value> {
    ALL.iter()
        .zip(values)
        .filter(|(_, value)| *value != 0.0)
        .map(|(dof, value)| json!({"dof": format!("{dof:?}"), "value": value}))
        .collect()
}

/// Parts of each frame member that keep the moment of a column within 0.1 % up to 0.3 times
/// its Euler load, and its buckling load within 1 %.
const P_DELTA_PARTS: usize = 2;
const BUCKLING_PARTS: usize = 4;

/// Material of a layer, a rib, or a deck, for [`Structure::shell_material`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShellMaterial {
    /// Young's modulus along direction 1, or in every one without `modulus_across`.
    pub modulus: f64,
    /// Along direction 2; with it, `shear_modulus` and `transverse_shear` are required.
    pub modulus_across: Option<f64>,
    /// Strain along 2 over the one of a stress along 1, with its sign changed.
    pub poisson: f64,
    /// In the plane; by default that of an isotropic material.
    pub shear_modulus: Option<f64>,
    /// `[G13, G23]`; by default `shear_modulus`.
    pub transverse_shear: Option<[f64; 2]>,
    /// Mass per volume, for the self-weight.
    pub density: f64,
    /// Linear expansion along 1 and 2, 1/K; needed for temperatures.
    pub expansion: Option<[f64; 2]>,
}

/// Layer of a [`Structure::layered_section`].
#[derive(Clone, Debug, PartialEq)]
pub struct ShellLayer {
    /// Id of a [`Structure::shell_material`].
    pub material: String,
    /// Thickness of the layer.
    pub thickness: f64,
    /// From local x to its direction 1, rad.
    pub angle: f64,
}

/// Ribs of a [`RibbedSection`].
#[derive(Clone, Debug, PartialEq)]
pub struct ShellRibs {
    /// Id of a [`Structure::shell_material`].
    pub material: String,
    /// Width of a rib.
    pub width: f64,
    /// From the face of the solid slab.
    pub depth: f64,
    /// Between the middles of the ribs.
    pub spacing: f64,
}

/// Steel deck of a [`RibbedSection`], which helps along local x.
#[derive(Clone, Debug, PartialEq)]
pub struct ShellDeck {
    /// Id of a [`Structure::shell_material`].
    pub material: String,
    /// Area per width.
    pub area: f64,
    /// Second moment per width about its own centroid.
    pub inertia: f64,
    /// From the face of the solid slab to the centroid.
    pub depth: f64,
}

/// Solid slab with ribs, for [`Structure::ribbed_section`].
#[derive(Clone, Debug, PartialEq)]
pub struct RibbedSection {
    /// Solid slab.
    pub slab: ShellLayer,
    /// Ribs along local x and along local y.
    pub ribs: [Option<ShellRibs>; 2],
    /// Deck on the side of the ribs.
    pub deck: Option<ShellDeck>,
    /// Height of the middle of the solid slab over the nodes.
    pub middle: f64,
    /// Ribs on the +z face instead of the −z one.
    pub ribs_above: bool,
}

/// Known matrices in local axes, for [`Structure::stiffness_section`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StiffnessSection {
    /// Distance between the faces.
    pub thickness: f64,
    /// Force per length.
    pub membrane: [[f64; 3]; 3],
    /// Force.
    pub coupling: [[f64; 3]; 3],
    /// Moment.
    pub bending: [[f64; 3]; 3],
    /// Force per length.
    pub shear: [[f64; 2]; 2],
    /// Mass per area.
    pub mass_per_area: f64,
    /// 1/K; needed for temperatures.
    pub expansion: Option<f64>,
}

impl Structure {
    fn new(dim: Dim) -> Self {
        Self {
            dim,
            units: UnitSystem::Si,
            nodes: vec![],
            active: BTreeMap::new(),
            members: vec![],
            sections: vec![],
            laws: vec![],
            supports: vec![],
            masses: vec![],
            prescribed: vec![],
            diaphragms: vec![],
            rigid_links: vec![],
            base_springs: vec![],
            edge_moments: vec![],
            springs: vec![],
            shells: vec![],
            shell_beds: vec![],
            member_beds: vec![],
            shell_materials: vec![],
            shell_sections: vec![],
            hinges: vec![],
            isolators: vec![],
            stories: vec![],
            groups: vec![],
            strips: vec![],
            struts: vec![],
            cases: vec![],
            combinations: vec![],
            mass_source: None,
            concrete_design: None,
            steel_design: None,
            load_envelopes: vec![],
            connection_design: None,
            masonry_design: None,
            foundations: None,
            allow_experimental: false,
        }
    }

    /// Structure in the X-Y plane, with Ux, Uy, and Rz. Coordinates need Z = 0.
    pub fn plane() -> Self {
        Self::new(Dim::D2)
    }

    /// Structure in space, with six DOFs per node.
    pub fn space() -> Self {
        Self::new(Dim::D3)
    }

    /// Chooses the units of the values that follow and of the results.
    ///
    /// ```
    /// use engine_api::{Dimension, Structure, UnitSystem};
    /// let units = UnitSystem::KilonewtonMeter;
    /// let mut s = Structure::plane().with_units(units);
    /// s.node(1, [0.0; 3]).node(2, [4.0, 0.0, 0.0]);
    /// // Values with their unit are converted; another quantity is an error.
    /// s.material("steel", &[("E", units.read("200 GPa", Dimension::STRESS)?)]);
    /// s.section("beam", &[("A", 0.01), ("I", units.read("8000 cm4", Dimension::INERTIA)?)]);
    /// s.member(1, [1, 2], "beam", "steel");
    /// s.fixed(1);
    /// s.node_load("Q", 2, [0.0, -12.0, 0.0, 0.0, 0.0, 0.0]); // kN
    /// let results = s.static_linear()?;
    /// let moment = results.case("Q").and_then(|c| c.node(1)).map(|n| n.reactions[5]);
    /// assert!((moment.unwrap_or(0.0) - 48.0).abs() < 1e-9); // kN·m
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn with_units(mut self, units: UnitSystem) -> Self {
        self.units = units;
        self
    }

    fn dofs(&self) -> &'static [Dof] {
        match self.dim {
            Dim::D2 => &PLANE,
            Dim::D3 => &ALL,
        }
    }

    fn translations(&self) -> &'static [Dof] {
        match self.dim {
            Dim::D2 => &TRANSLATIONS[..2],
            Dim::D3 => &TRANSLATIONS,
        }
    }

    fn activate(&mut self, nodes: &[u32], dofs: &[Dof]) {
        for node in nodes {
            let active = self.active.entry(*node).or_default();
            active.extend((0..ALL.len()).filter(|i| dofs.contains(&ALL[*i])));
        }
    }

    /// Adds a node.
    pub fn node(&mut self, id: u32, coordinates: [f64; 3]) -> &mut Self {
        let coordinates = si(self.units, coordinates, Dimension::LENGTH);
        self.nodes.push((id, coordinates));
        self
    }

    /// Adds an elastic material: E, G, and rho, the mass per volume (0 if missing). Frames
    /// in space and shells need G.
    pub fn material(&mut self, name: &str, values: &[(&str, f64)]) -> &mut Self {
        let mut list = parameters(self.units, values);
        if !values.iter().any(|(key, _)| *key == "rho") {
            list.push(json!({"name": "rho", "value": 0.0}));
        }
        self.laws.push(json!({"name": name, "parameters": list}));
        self
    }

    fn nonlinear(&mut self, name: &str, kind: &str, values: &[(&str, f64)]) -> &mut Self {
        let list = parameters(self.units, values);
        self.laws
            .push(json!({"name": name, "kind": kind, "parameters": list}));
        self
    }

    /// Adds concrete for fibers, without tensile strength: strength `fc` at strain `ec0`,
    /// then a line down to `fcu` at `ecu`. The four are positive magnitudes.
    pub fn concrete(&mut self, name: &str, values: &[(&str, f64)]) -> &mut Self {
        self.nonlinear(name, "concrete.parabolic", values)
    }

    /// Adds steel for fibers: modulus `E`, yield stress `fy`, and `b`, the stiffness after
    /// yielding over `E`.
    pub fn steel(&mut self, name: &str, values: &[(&str, f64)]) -> &mut Self {
        self.nonlinear(name, "steel.bilinear_kinematic", values)
    }

    /// Adds a section made of fibers, for [`Self::fiber_member`]. Bars add to the patches:
    /// the concrete they displace is not removed. `crushing_length` is the length of member
    /// over which the concrete crushes with the strains of its law; without it, the depth of
    /// the section. The strength past the peak depends on it, and not on the mesh.
    pub fn fiber_section(
        &mut self,
        name: &str,
        patches: &[FiberPatch],
        bars: &[FiberBar],
        crushing_length: Option<f64>,
    ) -> &mut Self {
        let units = self.units;
        let length = |v: [f64; 2]| si(units, v, Dimension::LENGTH);
        let patches = patches.iter().map(
            |p| json!({"law": p.material, "y": length(p.y), "z": length(p.z), "strips": p.strips}),
        );
        let area = units.unit(Dimension::AREA);
        let bars = bars.iter().map(|b| {
            let [y, _] = length([b.y, 0.0]);
            json!({"law": b.material, "area": area.to_si(b.area), "y": y})
        });
        let mut fibers = json!({"patches": patches.collect::<Vec<_>>(),
            "bars": bars.collect::<Vec<_>>()});
        if let Some(value) = crushing_length {
            fibers["crushing_length"] = json!(length([value, 0.0])[0]);
        }
        self.sections
            .push(json!({"id": name, "properties": [], "fibers": fibers}));
        self
    }

    /// Asks for the strains of a fiber section on its laws as they were written, besides those of
    /// its fibers: [`crate::StrainRange::law_min`] and `law_max`. The section is already added.
    pub fn law_strains(&mut self, section: &str) -> &mut Self {
        match self.sections.iter_mut().find(|s| s["id"] == section) {
            Some(found) => found["fibers"]["law_strains"] = json!(true),
            // The analysis says that it has no areas.
            None => self
                .sections
                .push(json!({"id": section, "properties": [], "fibers": {"law_strains": true}})),
        }
        self
    }

    /// Adds a section of fibers of any shape, for [`Self::fiber_member`] in space. Bars add to
    /// the areas. `torsion` is the elastic GJ, force·length². `crushing_length` is as in
    /// [`Self::fiber_section`]; without it, the lesser depth of the section.
    pub fn spatial_fiber_section(
        &mut self,
        name: &str,
        areas: &[FiberArea],
        bars: &[SpatialFiberBar],
        torsion: f64,
        crushing_length: Option<f64>,
    ) -> &mut Self {
        let units = self.units;
        let length = |v: [f64; 2]| si(units, v, Dimension::LENGTH);
        let path = |points: &[[f64; 2]]| points.iter().map(|p| length(*p)).collect::<Vec<_>>();
        let (mut patches, mut polygons, mut circles) = (vec![], vec![], vec![]);
        for area in areas {
            match area {
                FiberArea::Rectangle {
                    material,
                    y,
                    z,
                    strips,
                } => patches.push(json!({"law": material, "y": length(*y), "z": length(*z),
                    "strips": strips[0], "strips_z": strips[1]})),
                FiberArea::Polygon {
                    material,
                    points,
                    holes,
                    strips,
                } => polygons.push(json!({"law": material, "points": path(points),
                    "holes": holes.iter().map(|hole| path(hole)).collect::<Vec<_>>(),
                    "strips": strips[0], "strips_z": strips[1]})),
                FiberArea::Circle {
                    material,
                    center,
                    radius,
                    inner_radius,
                    rings,
                    sectors,
                } => {
                    let [radius, inner] = length([*radius, *inner_radius]);
                    circles.push(json!({"law": material, "center": length(*center),
                        "radius": radius, "inner_radius": inner, "rings": rings,
                        "sectors": sectors}));
                }
            }
        }
        let area = units.unit(Dimension::AREA);
        let bars = bars.iter().map(|b| {
            let [y, z] = length(b.at);
            json!({"law": b.material, "area": area.to_si(b.area), "y": y, "z": z})
        });
        // GJ is a moment by a length.
        let torsion = units
            .unit(Dimension::MOMENT)
            .to_si(length([torsion, 0.0])[0]);
        let mut fibers = json!({"patches": patches, "polygons": polygons, "circles": circles,
            "bars": bars.collect::<Vec<_>>(), "torsion": torsion});
        if let Some(value) = crushing_length {
            fibers["crushing_length"] = json!(length([value, 0.0])[0]);
        }
        self.sections
            .push(json!({"id": name, "properties": [], "fibers": fibers}));
        self
    }

    /// Gives a fiber section the density of its whole area, for [`Self::self_weight`].
    pub fn fiber_density(&mut self, section: &str, density: f64) -> &mut Self {
        let [density] = si(self.units, [density], Dimension::DENSITY);
        for found in self.sections.iter_mut().filter(|s| s["id"] == section) {
            found["fibers"]["density"] = json!(density);
        }
        self
    }

    /// Adds a beam or column whose section can crack and yield anywhere along it, for
    /// [`Self::pushover`] and `nonlinearStatic`. Its section is a [`Self::fiber_section`] in
    /// the plane and a [`Self::spatial_fiber_section`] in space. It has no end releases.
    pub fn fiber_member(&mut self, id: u32, nodes: [u32; 2], section: &str) -> MemberOptions<'_> {
        let kind = match self.dim {
            Dim::D2 => "frame2d.fiber",
            Dim::D3 => "frame3d.fiber",
        };
        let options = self.member(id, nodes, section, "");
        options.0["element"] = json!(kind);
        options
    }

    /// Adds a plastic hinge for [`MemberOptions::hinges`].
    pub fn hinge(&mut self, id: &str, hinge: &Hinge) -> &mut Self {
        let units = self.units;
        let moment = |v: [f64; 2]| si(units, v, Dimension::MOMENT);
        let capacity = hinge.capacity.iter().map(|p| {
            let [axial] = si(units, [p.axial], Dimension::FORCE);
            json!({"axial": axial, "about_y": moment(p.about_y), "about_z": moment(p.about_z)})
        });
        let capacity: Vec<_> = capacity.collect();
        self.hinges.push(
            json!({"id": id, "capacity": capacity, "exponent": hinge.exponent,
            "curve_y": hinge.curve_y, "curve_z": hinge.curve_z, "repeated": hinge.repeated}),
        );
        self
    }

    /// Adds a section: A for trusses; A and I in the plane; A, J, Iy, and Iz
    /// in space. Asy and Asz, optional, are shear areas. Also optional in space: the warping
    /// constant Iw, the shear center ys and zs from the centroid, and the asymmetries
    /// beta_y = ∫y(y²+z²)dA/Iz − 2ys and beta_z = ∫z(y²+z²)dA/Iy − 2zs, along the local axes,
    /// which are the principal ones. [`Self::profile_section`] calculates them.
    pub fn section(&mut self, name: &str, values: &[(&str, f64)]) -> &mut Self {
        let properties = parameters(self.units, values);
        self.sections
            .push(json!({"id": name, "properties": properties}));
        self
    }

    /// Adds the section of a steel profile for beams and columns in space, with its warping and
    /// its shear center. `shape` is a `steel_shape` of the schema with its lengths in the units
    /// of the structure, such as `{"kind": "tee", "height": 0.15, "flange_width": 0.15,
    /// "flange_thickness": 0.015, "web_thickness": 0.01}`: its height is along local y. `values`
    /// are those of [`Self::section`] that replace its own, such as those of a table.
    pub fn profile_section(
        &mut self,
        name: &str,
        shape: Value,
        values: &[(&str, f64)],
    ) -> &mut Self {
        self.section(name, values);
        if let Some(section) = self.sections.last_mut() {
            section["profile"] = si_lengths(self.units, shape);
        }
        self
    }

    /// Adds a beam or column.
    pub fn member(
        &mut self,
        id: u32,
        nodes: [u32; 2],
        section: &str,
        material: &str,
    ) -> MemberOptions<'_> {
        self.activate(&nodes, self.dofs());
        self.members
            .push(json!({"id": id, "nodes": nodes, "section": section, "law": material}));
        let last = self.members.len() - 1;
        MemberOptions(&mut self.members[last], self.units)
    }

    /// Adds a member with axial force only.
    pub fn truss(&mut self, id: u32, nodes: [u32; 2], section: &str, material: &str) -> &mut Self {
        self.activate(&nodes, self.translations());
        let kind = match self.dim {
            Dim::D2 => "truss2d.linear",
            Dim::D3 => "truss3d.linear",
        };
        self.members
            .push(json!({"id": id, "nodes": nodes, "section": section,
            "law": material, "element": kind}));
        self
    }

    /// Adds a wall or slab element, with its three or four nodes in order around it. `axis` is the
    /// global direction of local x; without it, the sides give it.
    pub fn shell(
        &mut self,
        id: u32,
        nodes: impl AsRef<[u32]>,
        thickness: f64,
        material: &str,
        axis: Option<[f64; 3]>,
    ) -> &mut Self {
        let nodes = nodes.as_ref();
        self.activate(nodes, &ALL);
        let [thickness] = si(self.units, [thickness], Dimension::LENGTH);
        let mut shell = json!({"id": id, "nodes": nodes, "thickness": thickness, "law": material});
        if let Some(axis) = axis {
            shell["axis"] = json!(axis);
        }
        self.shells.push(shell);
        self
    }

    /// Adds a wall or slab element of a section instead of a thickness and a material. `axis`
    /// is needed unless the section is the same in every direction.
    pub fn section_shell(
        &mut self,
        id: u32,
        nodes: impl AsRef<[u32]>,
        section: &str,
        axis: Option<[f64; 3]>,
    ) -> &mut Self {
        let nodes = nodes.as_ref();
        self.activate(nodes, &ALL);
        let mut shell = json!({"id": id, "nodes": nodes, "section": section});
        if let Some(axis) = axis {
            shell["axis"] = json!(axis);
        }
        self.shells.push(shell);
        self
    }

    /// Adds a material for the sections of walls and slabs.
    pub fn shell_material(&mut self, id: &str, material: &ShellMaterial) -> &mut Self {
        let stress = |v: f64| si(self.units, [v], Dimension::STRESS)[0];
        let [density] = si(self.units, [material.density], Dimension::DENSITY);
        let mut value = json!({"id": id, "modulus": stress(material.modulus),
            "poisson": material.poisson, "density": density});
        for (key, modulus) in [
            ("modulus_across", material.modulus_across),
            ("shear_modulus", material.shear_modulus),
        ] {
            if let Some(modulus) = modulus {
                value[key] = json!(stress(modulus));
            }
        }
        if let Some(shear) = material.transverse_shear {
            value["transverse_shear"] = json!(shear.map(stress));
        }
        if let Some(expansion) = material.expansion {
            value["expansion"] = json!(expansion);
        }
        self.shell_materials.push(value);
        self
    }

    fn layer(&self, layer: &ShellLayer) -> Value {
        let [thickness] = si(self.units, [layer.thickness], Dimension::LENGTH);
        json!({"material": layer.material, "thickness": thickness, "angle": layer.angle})
    }

    /// Adds a section of layers, from the −z face to the +z one, such as cross-laminated
    /// timber. `bottom` is the height of the −z face over the nodes; without it, the layers
    /// are centered on them.
    pub fn layered_section(
        &mut self,
        id: &str,
        layers: &[ShellLayer],
        bottom: Option<f64>,
    ) -> &mut Self {
        let layers: Vec<_> = layers.iter().map(|l| self.layer(l)).collect();
        let mut value = json!({"id": id, "layers": layers});
        if let Some(bottom) = bottom {
            value["bottom"] = json!(si(self.units, [bottom], Dimension::LENGTH)[0]);
        }
        self.shell_sections.push(value);
        self
    }

    /// Adds the section of a slab with ribs, a deck, or both.
    pub fn ribbed_section(&mut self, id: &str, section: &RibbedSection) -> &mut Self {
        let length = |v: f64| si(self.units, [v], Dimension::LENGTH)[0];
        let mut ribbed = json!({"slab": self.layer(&section.slab),
            "middle": length(section.middle), "ribs_above": section.ribs_above});
        for (key, ribs) in ["ribs_x", "ribs_y"].iter().zip(&section.ribs) {
            if let Some(ribs) = ribs {
                ribbed[*key] = json!({"material": ribs.material, "width": length(ribs.width),
                    "depth": length(ribs.depth), "spacing": length(ribs.spacing)});
            }
        }
        if let Some(deck) = &section.deck {
            // Per width: a length and its cube.
            let inertia = length(1.0) * length(1.0) * length(deck.inertia);
            ribbed["deck"] = json!({"material": deck.material, "area": length(deck.area),
                "inertia": inertia, "depth": length(deck.depth)});
        }
        self.shell_sections
            .push(json!({"id": id, "ribbed": ribbed}));
        self
    }

    /// Adds a section of concrete that cracks and crushes, with bars that yield, for walls and
    /// slabs of four nodes in [`Self::pushover`] and `nonlinearStatic`.
    /// [`ShellResults::strains`](crate::ShellResults::strains) has their strains.
    pub fn reinforced_section(&mut self, id: &str, section: &ReinforcedSection) -> &mut Self {
        let units = self.units;
        let c = &section.concrete;
        let [fc, fcu, ft] = si(units, [c.fc, c.fcu, c.ft], Dimension::STRESS);
        let [energy] = si(units, [c.fracture_energy], Dimension::FORCE_PER_LENGTH);
        let [density] = si(units, [c.density], Dimension::DENSITY);
        let length = |v: f64| si(units, [v], Dimension::LENGTH)[0];
        let bars = section.bars.iter().map(|b| {
            json!({"law": b.material, "area": length(b.area), "z": length(b.z), "angle": b.angle})
        });
        let bars: Vec<_> = bars.collect();
        let mut value = json!({"thickness": length(section.thickness), "strips": section.strips,
            "concrete": {"fc": fc, "ec0": c.ec0, "fcu": fcu, "ecu": c.ecu, "ft": ft,
            "fracture_energy": energy, "density": density}, "bars": bars});
        if let Some(crushing) = section.crushing_length {
            value["crushing_length"] = json!(length(crushing));
        }
        self.shell_sections
            .push(json!({"id": id, "reinforced": value}));
        self
    }

    /// Adds a section by its known matrices.
    pub fn stiffness_section(&mut self, id: &str, section: &StiffnessSection) -> &mut Self {
        let units = self.units;
        let plane = |m: [[f64; 3]; 3], quantity| m.map(|row| si(units, row, quantity));
        let shear = section
            .shear
            .map(|row| si(units, row, Dimension::FORCE_PER_LENGTH));
        let [thickness, length] = si(units, [section.thickness, 1.0], Dimension::LENGTH);
        let [mass] = si(units, [section.mass_per_area], Dimension::DENSITY);
        let mut stiffness = json!({"thickness": thickness, "shear": shear,
            "membrane": plane(section.membrane, Dimension::FORCE_PER_LENGTH),
            "coupling": plane(section.coupling, Dimension::FORCE),
            "bending": plane(section.bending, Dimension::MOMENT),
            "mass_per_area": mass * length});
        if let Some(expansion) = section.expansion {
            stiffness["expansion"] = json!(expansion);
        }
        self.shell_sections
            .push(json!({"id": id, "stiffness": stiffness}));
        self
    }

    /// Rests walls and slabs on elastic ground, which pushes and, unless
    /// [`ShellBed::compression_only`], pulls.
    /// [`CaseResults::ground`] has its pressures.
    ///
    /// [`CaseResults::ground`]: crate::CaseResults::ground
    pub fn shell_bed(&mut self, id: &str, bed: &ShellBed) -> &mut Self {
        let modulus = |k: f64| si(self.units, [k], Dimension::UNIT_WEIGHT)[0];
        let [shear] = si(
            self.units,
            [bed.shear_stiffness],
            Dimension::FORCE_PER_LENGTH,
        );
        let mut value = json!({"id": id, "shells": bed.shells, "modulus": modulus(bed.modulus),
            "friction": modulus(bed.friction), "shear_stiffness": shear});
        if !bed.node_moduli.is_empty() {
            let nodes = bed.node_moduli.iter();
            value["node_moduli"] = nodes
                .map(|(node, k)| json!({"node": node, "modulus": modulus(*k)}))
                .collect();
        }
        if let Some(beyond) = bed.beyond {
            value["beyond"] = json!(beyond);
        }
        if let Some(toward) = bed.toward {
            value["toward"] = json!(toward);
        }
        if bed.compression_only {
            value["compression_only"] = json!(true);
        }
        self.shell_beds.push(value);
        self
    }

    /// Asks for the ground along some members with [`MemberOptions::winkler`]: its force, its
    /// moment about the middle of all of them, and its load and pressure by stations, in
    /// [`CaseResults::member_ground`].
    ///
    /// [`CaseResults::member_ground`]: crate::CaseResults::member_ground
    pub fn member_bed(&mut self, id: &str, bed: &MemberBed) -> &mut Self {
        let mut value = json!({"id": id, "members": bed.members});
        if let Some(width) = bed.width {
            value["width"] = json!(self.units.unit(Dimension::LENGTH).to_si(width));
        }
        if let Some(toward) = bed.toward {
            value["toward"] = json!(toward);
        }
        if let Some(stations) = bed.stations {
            value["stations"] = json!(stations);
        }
        if bed.compression_only {
            value["compression_only"] = json!(true);
        }
        self.member_beds.push(value);
        self
    }

    /// Adds a linear spring in one global DOF, force per length or moment per rad: to the
    /// ground with one node, or between two.
    pub fn spring(&mut self, id: u32, nodes: &[u32], dof: Dof, stiffness: f64) -> &mut Self {
        self.activate(nodes, &[dof]);
        let quantity = if TRANSLATIONS.contains(&dof) {
            Dimension::FORCE_PER_LENGTH
        } else {
            Dimension::ROTATIONAL_STIFFNESS
        };
        let [stiffness] = si(self.units, [stiffness], quantity);
        self.springs
            .push(json!({"id": id, "nodes": nodes, "kind": "spring.linear",
            "dof": format!("{dof:?}"), "k": stiffness}));
        self
    }

    /// Adds the six springs of the ground under a rigid footing, with ids from `id` on: from its
    /// node to the ground, or between two at the same place, the first of them the support.
    pub fn base_springs(&mut self, id: u32, nodes: &[u32], base: &FootingBase) -> &mut Self {
        self.activate(nodes, self.dofs());
        let sizes = [base.width_x, base.width_y, base.depth];
        let [width_x, width_y, depth] = si(self.units, sizes, Dimension::LENGTH);
        let [modulus] = si(self.units, [base.shear_modulus], Dimension::STRESS);
        let mut value = json!({"id": id, "nodes": nodes, "width_x": width_x, "width_y": width_y,
            "depth": depth, "shear_modulus": modulus, "poisson": base.poisson});
        if let Some([density, frequency]) = base.shaking {
            let [density] = si(self.units, [density], Dimension::DENSITY);
            value["density"] = json!(density);
            value["frequency"] = json!(frequency);
        }
        if let Some(rotation) = base.rotation {
            value["rotation"] = json!(rotation);
        }
        self.base_springs.push(value);
        self
    }

    /// Adds a spring in one global DOF that is elastic up to a greatest force, or moment, with
    /// positive and with negative displacement, and unloads with the same `stiffness`. Beyond
    /// it the force stays, and what it moved is permanent. `None` has no limit, and zero lets
    /// go without a gap: a footing with `[Some(0.0), Some(bearing)]` along Z can lift and can
    /// sink. To the ground with one node, or between two. For [`Self::static_nonlinear`],
    /// [`Self::pushover`], and [`TimeHistoryOptions::nonlinear`].
    pub fn limited_spring(
        &mut self,
        id: u32,
        nodes: &[u32],
        dof: Dof,
        stiffness: f64,
        limits: [Option<f64>; 2],
    ) -> &mut Self {
        let name = format!("limited_spring {id}");
        let (rate, force) = match TRANSLATIONS.contains(&dof) {
            true => (Dimension::FORCE_PER_LENGTH, Dimension::FORCE),
            false => (Dimension::ROTATIONAL_STIFFNESS, Dimension::MOMENT),
        };
        let [stiffness] = si(self.units, [stiffness], rate);
        let mut values = vec![json!({"name": "E", "value": stiffness})];
        for (side, limit) in ["positive", "negative"].into_iter().zip(limits) {
            if let Some(limit) = limit {
                let [limit] = si(self.units, [limit], force);
                values.push(json!({"name": side, "value": limit}));
            }
        }
        self.laws
            .push(json!({"name": name, "kind": "elastic_plastic", "parameters": values}));
        self.activate(nodes, &[dof]);
        self.springs.push(
            json!({"id": id, "nodes": nodes, "kind": "spring.nonlinear", "law": name,
                "dof": format!("{dof:?}")}),
        );
        self
    }

    /// Adds a hysteretic damper, or a brace that yields alike in tension and compression, along a
    /// fixed global direction: to the ground with one node, or between two. `stiffness` is the
    /// initial one, and `hardening` the part of it after `yield_force`. For
    /// [`Self::static_nonlinear`], [`Self::pushover`], and [`TimeHistoryOptions::nonlinear`].
    pub fn yielding_spring(
        &mut self,
        id: u32,
        nodes: &[u32],
        direction: [f64; 3],
        (stiffness, yield_force, hardening): (f64, f64, f64),
    ) -> &mut Self {
        let name = format!("yielding_spring {id}");
        let [stiffness] = si(self.units, [stiffness], Dimension::FORCE_PER_LENGTH);
        let [yield_force] = si(self.units, [yield_force], Dimension::FORCE);
        self.laws.push(
            json!({"name": name, "kind": "steel.bilinear_kinematic", "parameters": [
                {"name": "E", "value": stiffness}, {"name": "fy", "value": yield_force},
                {"name": "b", "value": hardening}]}),
        );
        let dofs = if self.dim == Dim::D3 {
            &TRANSLATIONS[..]
        } else {
            &TRANSLATIONS[..2]
        };
        self.activate(nodes, dofs);
        self.springs.push(
            json!({"id": id, "nodes": nodes, "kind": "spring.nonlinear", "law": name,
                "dof": "Ux", "direction": direction}),
        );
        self
    }

    /// Adds a seismic isolator, in space: from its lower node to the upper one, or from the
    /// ground to its only node. For [`Self::static_nonlinear`], [`Self::pushover`], and
    /// [`TimeHistoryOptions::nonlinear`].
    pub fn isolator(&mut self, id: u32, nodes: &[u32], isolator: &Isolator) -> &mut Self {
        self.activate(nodes, self.dofs());
        let units = self.units;
        let per_length = |value: f64| si(units, [value], Dimension::FORCE_PER_LENGTH)[0];
        let (kind, own) = match isolator.behavior {
            IsolatorBehavior::Rubber { stiffness } => {
                ("rubber", vec![("stiffness", per_length(stiffness))])
            }
            IsolatorBehavior::LeadRubber {
                stiffness,
                initial_stiffness,
                strength,
            } => (
                "lead_rubber",
                vec![
                    ("stiffness", per_length(stiffness)),
                    ("initial_stiffness", per_length(initial_stiffness)),
                    ("strength", si(units, [strength], Dimension::FORCE)[0]),
                ],
            ),
            IsolatorBehavior::FrictionPendulum {
                radius,
                friction,
                initial_stiffness,
            } => (
                "friction_pendulum",
                vec![
                    ("radius", si(units, [radius], Dimension::LENGTH)[0]),
                    ("friction", friction),
                    ("initial_stiffness", per_length(initial_stiffness)),
                ],
            ),
        };
        let mut value = json!({"id": id, "nodes": nodes, "kind": kind,
            "vertical_stiffness": per_length(isolator.vertical_stiffness)});
        for (key, own) in own {
            value[key] = json!(own);
        }
        if let Some(stiffness) = isolator.tension_stiffness {
            value["tension_stiffness"] = json!(per_length(stiffness));
        }
        if let Some(part) = isolator.moment_at_bottom {
            value["moment_at_bottom"] = json!(part);
        }
        self.isolators.push(value);
        self
    }

    /// Restrains every DOF of the node.
    pub fn fixed(&mut self, node: u32) -> &mut Self {
        self.supports.push((node, Hold::Fixed));
        self
    }

    /// Restrains the translations of the node.
    pub fn pinned(&mut self, node: u32) -> &mut Self {
        self.supports.push((node, Hold::Pinned));
        self
    }

    /// Restrains the given DOFs.
    pub fn support(&mut self, node: u32, dofs: &[Dof]) -> &mut Self {
        self.activate(&[node], dofs);
        self.supports.push((node, Hold::Only(dofs.to_vec())));
        self
    }

    /// Imposes a displacement or a rotation in rad, in every load case and without load factors.
    pub fn settlement(&mut self, node: u32, dof: Dof, value: f64) -> &mut Self {
        self.activate(&[node], &[dof]);
        let quantity = if TRANSLATIONS.contains(&dof) {
            Dimension::LENGTH
        } else {
            Dimension::ANGLE
        };
        let [value] = si(self.units, [value], quantity);
        self.prescribed
            .push(json!({"node": node, "dof": format!("{dof:?}"), "value": value}));
        self
    }

    /// Imposes a displacement or a rotation in rad in one load case, which is multiplied by the
    /// factor of the case. The DOF must be restrained: the other cases hold it still.
    pub fn case_settlement(&mut self, case: &str, node: u32, dof: Dof, value: f64) -> &mut Self {
        let quantity = if TRANSLATIONS.contains(&dof) {
            Dimension::LENGTH
        } else {
            Dimension::ANGLE
        };
        let [value] = si(self.units, [value], quantity);
        let moved = json!({"node": node, "dof": format!("{dof:?}"), "value": value});
        self.load(case, "prescribed", moved)
    }

    /// Ties the nodes of a horizontal floor to its master as a rigid body in X-Y.
    pub fn diaphragm(&mut self, master: u32, slaves: &[u32]) -> &mut Self {
        self.activate(&[master], &PLANE);
        self.activate(slaves, &PLANE);
        self.diaphragms
            .push(json!({"master": master, "slaves": slaves}));
        self
    }

    /// Makes nodes follow a master as if a rigid piece joined them, for small rotations. `dofs`
    /// are the components that follow it, in global axes; empty, all of each slave.
    pub fn rigid_link(&mut self, master: u32, slaves: &[u32], dofs: &[Dof]) -> &mut Self {
        let mut link = json!({"master": master, "slaves": slaves});
        if dofs.is_empty() {
            self.activate(&[master], self.dofs());
        } else {
            self.activate(&[master], dofs);
            self.activate(slaves, dofs);
            link["dofs"] = json!(labels(dofs));
        }
        self.rigid_links.push(link);
        self
    }

    /// Takes the bending moments of some shells to their edges by equilibrium, also in
    /// [`Self::concrete_design`]. `shells` continue one another in a wall or slab.
    pub fn edge_moments(&mut self, shells: &[u32]) -> &mut Self {
        self.edge_moments.push(json!({"shells": shells}));
        self
    }

    /// Makes the two bars that cross a bay work as one strut, each one with half of its area:
    /// in each case and combination of [`Self::static_linear`], the one that the sway compresses takes
    /// it all, and the other one nothing. [`CaseResults::struts`] has its force. Other analyses
    /// reject it. Needs [`Self::allow_experimental`].
    ///
    /// [`CaseResults::struts`]: crate::CaseResults::struts
    pub fn strut(&mut self, id: &str, members: [u32; 2]) -> &mut Self {
        self.struts.push(json!({"id": id, "members": members}));
        self
    }

    /// Declares the story between two heights: Z in space and Y in the plane. The cases then
    /// have its drifts and the forces that cross its levels in [`CaseResults::story`], and
    /// [`Results::stories`] has its mass and centers. Loads at a level belong to the story
    /// below it.
    ///
    /// [`CaseResults::story`]: crate::CaseResults::story
    pub fn story(&mut self, id: &str, bottom: f64, top: f64) -> &mut Self {
        let [bottom, top] = si(self.units, [bottom, top], Dimension::LENGTH);
        self.stories
            .push(json!({"id": id, "bottom": bottom, "top": top}));
        self
    }

    /// Names members and shells whose forces are read together in each story, such as a wall
    /// or all the columns of the frames. Groups may share members.
    pub fn group(&mut self, id: &str, members: &[u32], shells: &[u32]) -> &mut Self {
        self.groups
            .push(json!({"id": id, "members": members, "shells": shells}));
        self
    }

    /// Reads the forces of a group in axes of its own: `along`, which is horizontal, Z × `along`,
    /// and Z. A wall in any direction needs it to have its own shear in a spectrum, which
    /// combines the modes in these axes.
    pub fn group_axis(&mut self, id: &str, along: [f64; 3]) -> &mut Self {
        for group in self.groups.iter_mut().filter(|g| g["id"] == id) {
            group["along"] = json!(along);
        }
        self
    }

    /// Declares members and shells whose forces are read as those of one bar, in
    /// [`CaseResults::strip`]: a coupling beam or a wall made of shells, or a band of a slab.
    ///
    /// [`CaseResults::strip`]: crate::CaseResults::strip
    pub fn strip(&mut self, id: &str, strip: &Strip) -> &mut Self {
        let [from, to] = [strip.from, strip.to].map(|p| si(self.units, p, Dimension::LENGTH));
        let mut value = json!({"id": id, "members": strip.members, "shells": strip.shells,
            "from": from, "to": to});
        if let Some(orientation) = strip.orientation {
            value["orientation"] = json!(orientation);
        }
        if !strip.positions.is_empty() {
            value["positions"] = json!(strip.positions);
        }
        self.strips.push(value);
        self
    }

    /// Adds nodal mass per DOF, `[Ux, Uy, Uz, Rx, Ry, Rz]`: mass and mass by length².
    pub fn mass(&mut self, node: u32, values: [f64; 6]) -> &mut Self {
        let id = format!("m{}", self.masses.len() + 1);
        let values = si6(
            self.units,
            values,
            [Dimension::MASS, Dimension::ROTATIONAL_MASS],
        );
        self.masses
            .push(json!({"id": id, "node": node, "values": components(values)}));
        self
    }

    /// Takes the mass from the downward loads of a case, including those on elements:
    /// `factor` times the load over `gravity`, an acceleration. Excludes [`Self::mass`].
    pub fn mass_from_case(&mut self, case: &str, factor: f64, gravity: f64) -> &mut Self {
        self.mass_from_cases((case, factor), &[], gravity)
    }

    /// [`Self::mass_from_case`] with other cases that add their mass, each one with its
    /// factor, such as the dead load and a quarter of the live load.
    pub fn mass_from_cases(
        &mut self,
        (case, factor): (&str, f64),
        others: &[(&str, f64)],
        gravity: f64,
    ) -> &mut Self {
        let [gravity] = si(self.units, [gravity], Dimension::ACCELERATION);
        let mut source = json!({"method": "system_case", "case": case, "factor": factor,
            "direction": self.down(1.0), "gravity": gravity});
        if !others.is_empty() {
            let term = |(case, factor): &(&str, f64)| json!({"case": case, "factor": factor});
            source["additional_cases"] = others.iter().map(term).collect();
        }
        self.mass_source = Some(source);
        self
    }

    fn down(&self, value: f64) -> [f64; 3] {
        match self.dim {
            Dim::D2 => [0.0, -value, 0.0],
            Dim::D3 => [0.0, 0.0, -value],
        }
    }

    /// Adds to a case the weight of all members and shells, from the density `rho` of their
    /// materials. `gravity` is a downward acceleration, 9.80665 m/s² on the Earth. With
    /// [`Self::mass_from_case`], the same case also gives the mass of the structure.
    pub fn self_weight(&mut self, case: &str, gravity: f64) -> &mut Self {
        let [gravity] = si(self.units, [gravity], Dimension::ACCELERATION);
        let position = self.position(case);
        self.cases[position].self_weight = Some(self.down(gravity));
        self
    }

    /// Declares a load case. The loads also declare theirs on first use.
    pub fn case(&mut self, name: &str) -> &mut Self {
        self.position(name);
        self
    }

    fn position(&mut self, name: &str) -> usize {
        if let Some(found) = self.cases.iter().position(|c| c.name == name) {
            return found;
        }
        self.cases.push(Case {
            name: name.into(),
            lists: BTreeMap::new(),
            self_weight: None,
            seismic: None,
        });
        self.cases.len() - 1
    }

    fn load(&mut self, case: &str, list: &'static str, value: Value) -> &mut Self {
        let position = self.position(case);
        self.cases[position]
            .lists
            .entry(list)
            .or_default()
            .push(value);
        self
    }

    /// Loads a node with global `[Fx, Fy, Fz, Mx, My, Mz]`.
    pub fn node_load(&mut self, case: &str, node: u32, force: [f64; 6]) -> &mut Self {
        let values = components(si6(
            self.units,
            force,
            [Dimension::FORCE, Dimension::MOMENT],
        ));
        self.load(case, "loads", json!({"node": node, "values": values}))
    }

    /// Loads a whole member with a constant global force per length.
    pub fn uniform_load(&mut self, case: &str, member: u32, force: [f64; 3]) -> &mut Self {
        let force = si(self.units, force, Dimension::FORCE_PER_LENGTH);
        self.load(
            case,
            "member_loads",
            json!({"member": member, "force_per_length": force,
                "moment_per_length": [0.0, 0.0, 0.0]}),
        )
    }

    /// Loads a member from x/L = `span[0]` to `span[1]` with a global force per
    /// length that varies from `start` to `end`.
    pub fn trapezoidal_load(
        &mut self,
        case: &str,
        member: u32,
        span: [f64; 2],
        start: [f64; 3],
        end: [f64; 3],
    ) -> &mut Self {
        let [start, end] =
            [start, end].map(|force| si(self.units, force, Dimension::FORCE_PER_LENGTH));
        self.load(
            case,
            "member_trapezoidal_loads",
            json!({"member": member, "start": span[0], "end": span[1],
                "force_per_length_start": start, "force_per_length_end": end}),
        )
    }

    /// Loads a member at x/L = `position`, strictly inside it, with global
    /// `[Fx, Fy, Fz, Mx, My, Mz]`.
    pub fn point_load(
        &mut self,
        case: &str,
        member: u32,
        position: f64,
        force: [f64; 6],
    ) -> &mut Self {
        let [fx, fy, fz, mx, my, mz] =
            si6(self.units, force, [Dimension::FORCE, Dimension::MOMENT]);
        self.load(
            case,
            "member_point_loads",
            json!({"member": member, "position": position,
                "force": [fx, fy, fz], "moment": [mx, my, mz]}),
        )
    }

    /// Heats a member by `change` kelvin, with `gradient` in K per length along
    /// local y and z. `expansion` is in 1/K.
    pub fn temperature_load(
        &mut self,
        case: &str,
        member: u32,
        expansion: f64,
        change: f64,
        gradient: [f64; 2],
    ) -> &mut Self {
        let gradient = si(self.units, gradient, Dimension::TEMPERATURE_GRADIENT);
        let mut load =
            json!({"member": member, "alpha_per_kelvin": expansion, "delta_t_kelvin": change});
        for (key, value) in ["gradient_y_kelvin_per_m", "gradient_z_kelvin_per_m"]
            .iter()
            .zip(gradient)
        {
            if value != 0.0 {
                load[*key] = json!(value);
            }
        }
        self.load(case, "temperature_loads", load)
    }

    /// Loads a shell with a constant global force per area.
    pub fn surface_load(&mut self, case: &str, shell: u32, force: [f64; 3]) -> &mut Self {
        let force = si(self.units, force, Dimension::STRESS);
        self.load(
            case,
            "surface_loads",
            json!({"shell": shell, "force_per_area": force}),
        )
    }

    /// Loads a shell with a global force per area at each of its nodes, in their order.
    pub fn varying_load(&mut self, case: &str, shell: u32, forces: &[[f64; 3]]) -> &mut Self {
        let units = self.units;
        let forces: Vec<_> = forces
            .iter()
            .map(|f| si(units, *f, Dimension::STRESS))
            .collect();
        self.load(
            case,
            "varying_loads",
            json!({"shell": shell, "force_per_area": forces}),
        )
    }

    /// Pushes a shell along its local +z with a pressure at each of its nodes, in their order.
    pub fn varying_pressure(&mut self, case: &str, shell: u32, pressures: &[f64]) -> &mut Self {
        let unit = self.units.unit(Dimension::STRESS);
        let pressures: Vec<_> = pressures.iter().map(|p| unit.to_si(*p)).collect();
        self.load(
            case,
            "varying_loads",
            json!({"shell": shell, "pressure": pressures}),
        )
    }

    /// Loads the side of a shell between two of its nodes with a global force per length at
    /// each of them. On a side that two shells share, load only one.
    pub fn edge_load(
        &mut self,
        case: &str,
        shell: u32,
        nodes: [u32; 2],
        forces: [[f64; 3]; 2],
    ) -> &mut Self {
        let forces = forces.map(|f| si(self.units, f, Dimension::FORCE_PER_LENGTH));
        self.load(
            case,
            "edge_loads",
            json!({"shell": shell, "nodes": nodes, "force_per_length": forces}),
        )
    }

    /// Heats shells by `change` kelvin at the middle between their faces, with `gradient` in
    /// K per length along local z. `expansion`, in 1/K, is only for shells of a thickness and
    /// a material or with a [`ReinforcedSection`]: another section has that of its materials.
    pub fn shell_temperature(
        &mut self,
        case: &str,
        shells: &[u32],
        change: f64,
        gradient: f64,
        expansion: Option<f64>,
    ) -> &mut Self {
        let [gradient] = si(self.units, [gradient], Dimension::TEMPERATURE_GRADIENT);
        let mut load = json!({"shells": shells, "delta_t_kelvin": change,
            "gradient_kelvin_per_m": gradient});
        if let Some(expansion) = expansion {
            load["alpha_per_kelvin"] = json!(expansion);
        }
        self.load(case, "shell_temperatures", load)
    }

    /// Pushes shells along their local +z with the pressure of a fluid or a soil: `pressure`
    /// at the height `level` plus `unit_weight` by the depth, and zero above. `level` is a
    /// global Z and may cut a shell. Negative values push along −z.
    pub fn pressure_load(
        &mut self,
        case: &str,
        shells: &[u32],
        level: f64,
        unit_weight: f64,
        pressure: f64,
    ) -> &mut Self {
        let [level] = si(self.units, [level], Dimension::LENGTH);
        let [unit_weight] = si(self.units, [unit_weight], Dimension::UNIT_WEIGHT);
        let [pressure] = si(self.units, [pressure], Dimension::STRESS);
        self.load(
            case,
            "pressure_loads",
            json!({"shells": shells, "level": level, "unit_weight": unit_weight,
                "pressure": pressure}),
        )
    }

    /// Loads a flat convex panel that the model does not mesh, such as a floor or a facade,
    /// with a global force per area. `nodes` are its corners in order. Its edges pass the
    /// load to the members along them, or to shells where there is no member. `span` is the
    /// direction of a one-way panel; without it the panel is a rectangle and works two ways.
    pub fn area_load(
        &mut self,
        case: &str,
        nodes: &[u32],
        force: [f64; 3],
        span: Option<[f64; 3]>,
    ) -> &mut Self {
        let force = si(self.units, force, Dimension::STRESS);
        let mut load = json!({"nodes": nodes, "force_per_area": force});
        if let Some(span) = span {
            load["span"] = json!(span);
        }
        self.load(case, "area_loads", load)
    }

    /// Makes a case the equivalent lateral force of an earthquake. The case has no other
    /// loads, and any analysis or combination can use it. Needs a [`Self::story`] for each
    /// floor. [`Results::seismic_load`] has the force of each story, and
    /// [`StoryResults::lateral`] its stiffness, for soft stories.
    ///
    /// [`StoryResults::lateral`]: crate::StoryResults::lateral
    pub fn seismic_load(&mut self, case: &str, load: &SeismicLoad) -> &mut Self {
        let weight = load.weight.iter();
        let weight: Vec<_> = weight
            .map(|(case, factor)| json!({"case": case, "factor": factor}))
            .collect();
        let mut value = json!({"direction": load.direction, "weight": weight,
            "exponent": load.exponent, "eccentricity": load.eccentricity});
        amplify(&mut value, load.torsion_amplification);
        match load.shear {
            SeismicShear::Coefficient(ratio) => value["coefficient"] = json!(ratio),
            SeismicShear::Total(force) => {
                value["base_shear"] = json!(self.units.unit(Dimension::FORCE).to_si(force));
            }
        }
        if let Some(base) = load.base {
            value["base"] = json!(self.units.unit(Dimension::LENGTH).to_si(base));
        }
        let position = self.position(case);
        self.cases[position].seismic = Some(value);
        self
    }

    /// Adds a combination of cases, used by [`Self::static_linear`].
    pub fn combination(&mut self, id: &str, terms: &[(&str, f64)]) -> &mut Self {
        let terms: Vec<_> = terms
            .iter()
            .map(|(case, factor)| json!({"case": case, "factor": factor}))
            .collect();
        self.combinations.push(json!({"id": id, "terms": terms}));
        self
    }

    /// Accepts methods that `capabilities()` marks Experimental, such as buckling.
    pub fn allow_experimental(&mut self) -> &mut Self {
        self.allow_experimental = true;
        self
    }

    fn node_dofs(&self, id: u32) -> Vec<Dof> {
        match self.active.get(&id) {
            Some(dofs) => dofs.iter().map(|i| ALL[*i]).collect(),
            None => self.dofs().to_vec(),
        }
    }

    // Members keep the user's options; the document adapts them to the dimension.
    fn member_document(&self, member: &Value, coordinates: &BTreeMap<u32, [f64; 3]>) -> Value {
        let mut member = member.clone();
        if self.dim == Dim::D2 {
            for key in ["release_i", "release_j"] {
                if let Some(released) = member.get(key).map(|r| r[2].clone()) {
                    member[key] = released;
                }
            }
        } else if member.get("orientation").is_none()
            && matches!(
                member.get("element").and_then(Value::as_str),
                None | Some("frame3d.fiber" | "frame3d.winkler")
            )
        {
            let end = |i: usize| {
                let id = member["nodes"][i]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok());
                id.and_then(|id| coordinates.get(&id))
            };
            if let (Some(i), Some(j)) = (end(0), end(1)) {
                let [dx, dy, dz] = std::array::from_fn(|k| (j[k] - i[k]).abs());
                let vertical = dx <= 1e-3 * dz && dy <= 1e-3 * dz;
                member["orientation"] = if vertical {
                    json!([1.0, 0.0, 0.0])
                } else {
                    json!([0.0, 0.0, 1.0])
                };
            }
        }
        member
    }

    /// Complete `engine-input/1` document, always in SI, for one entry of `analyses`, such as
    /// `{"method": "linearStatic"}`.
    pub fn document(&self, analysis: Value) -> Value {
        let coordinates: BTreeMap<_, _> = self.nodes.iter().copied().collect();
        let dim = format!("{:?}", self.dim);
        let nodes: Vec<_> = self
            .nodes
            .iter()
            .map(|(id, xyz)| {
                json!({"id": id, "dim": dim, "coordinates": xyz,
                    "dofs": labels(&self.node_dofs(*id))})
            })
            .collect();
        let supports: Vec<_> = self
            .supports
            .iter()
            .enumerate()
            .map(|(i, (node, hold))| {
                let mut held = match hold {
                    Hold::Only(dofs) => dofs.clone(),
                    _ => self.node_dofs(*node),
                };
                if matches!(hold, Hold::Pinned) {
                    held.retain(|dof| TRANSLATIONS.contains(dof));
                }
                json!({"id": format!("s{}", i + 1), "node": node, "restrained": labels(&held)})
            })
            .collect();
        let members: Vec<_> = self
            .members
            .iter()
            .map(|m| self.member_document(m, &coordinates))
            .collect();
        let mut model = json!({"axes": "Z-up", "nodes": nodes, "members": members,
            "sections": self.sections, "laws": self.laws, "supports": supports,
            "masses": self.masses});
        for (key, list) in [
            ("prescribed", &self.prescribed),
            ("diaphragms", &self.diaphragms),
            ("rigid_links", &self.rigid_links),
            ("edge_moments", &self.edge_moments),
            ("springs", &self.springs),
            ("base_springs", &self.base_springs),
            ("shells", &self.shells),
            ("shell_beds", &self.shell_beds),
            ("member_beds", &self.member_beds),
            ("shell_materials", &self.shell_materials),
            ("shell_sections", &self.shell_sections),
            ("hinges", &self.hinges),
            ("isolators", &self.isolators),
            ("stories", &self.stories),
            ("groups", &self.groups),
            ("strips", &self.strips),
            ("struts", &self.struts),
        ] {
            if !list.is_empty() {
                model[key] = json!(list);
            }
        }
        let cases: Vec<_> = self
            .cases
            .iter()
            .map(|case| {
                let mut value = json!({"name": case.name, "loads": []});
                if let Some(gravity) = case.self_weight {
                    value["self_weight"] = json!(gravity);
                }
                if let Some(load) = &case.seismic {
                    value["seismic_load"] = load.clone();
                }
                for (list, loads) in &case.lists {
                    value[*list] = json!(loads);
                }
                value
            })
            .collect();
        // The other methods reject them.
        let combinations = match analysis["method"].as_str() {
            Some("linearStatic" | "pDeltaCombinations" | "raft") => self.combinations.as_slice(),
            _ => &[],
        };
        let mut options = Map::new();
        if self.allow_experimental {
            options.insert("allow_experimental".into(), json!(true));
        }
        let bare = matches!(
            analysis["method"].as_str(),
            Some("modal" | "buckling.linear" | "randomVibration" | "footfall")
        );
        let mut document = json!({"schema": "engine-input/1", "units": "SI", "model": model,
            "cases": cases, "combinations": combinations, "analyses": [analysis],
            "options": options});
        if let Some(design) = self.concrete_design.as_ref().filter(|_| !bare) {
            document["concrete_design"] = design.clone();
        }
        if let Some(design) = self.steel_design.as_ref().filter(|_| !bare) {
            document["steel_design"] = design.clone();
        }
        if let Some(foundations) = self.foundations.as_ref().filter(|_| !bare) {
            document["foundations"] = foundations.clone();
        }
        if let Some(design) = self.connection_design.as_ref().filter(|_| !bare) {
            document["connection_design"] = design.clone();
        }
        if let Some(design) = self.masonry_design.as_ref().filter(|_| !bare) {
            document["masonry_design"] = design.clone();
        }
        if !self.load_envelopes.is_empty() && !bare {
            document["load_envelopes"] = json!(self.load_envelopes);
        }
        document
    }

    /// Reinforced concrete sections compared with the forces of the analyses that follow, in
    /// the members that have them: the `concrete_design` of the `engine-input/1` schema, in
    /// SI. It replaces the one before. [`Results::concrete_members`] has the worst place of
    /// each member, and the other lists `concrete_*` those of walls, strips, and
    /// trusses. `modal`, `buckling`, `random_vibration`, and `footfall`, which give no
    /// forces that act together, leave it out.
    /// Needs [`Self::allow_experimental`].
    pub fn concrete_design(&mut self, design: Value) -> &mut Self {
        self.concrete_design = Some(design);
        self
    }

    /// Steel members compared with the forces of the analyses that follow: the `steel_design` of
    /// the `engine-input/1` schema, in SI. It replaces the one before.
    /// [`Results::steel_members`] has the worst place of each member with its cause. `modal` and
    /// `buckling`, which give no forces, leave it out. Needs [`Self::allow_experimental`].
    pub fn steel_design(&mut self, design: Value) -> &mut Self {
        self.steel_design = Some(design);
        self
    }

    /// Rigid footings under supports, compared with their ground in the analyses that follow:
    /// the `foundations` of the `engine-input/1` schema, in SI. It replaces the one before.
    /// [`Results::footings`] has the worst case of each check. `footings` of
    /// [`Self::concrete_design`] gives them their bars. The analyses that leave out the
    /// concrete design leave them out too. Needs [`Self::allow_experimental`].
    pub fn foundations(&mut self, foundations: Value) -> &mut Self {
        self.foundations = Some(foundations);
        self
    }

    /// Connections and base plates compared with the forces at their nodes in the analyses that
    /// follow: the `connection_design` of the `engine-input/1` schema, in SI. It replaces the
    /// one before. [`Results::connection_design`] has the worst state of each with its cause, and
    /// [`Results::connections`] its detail. The analyses that leave out the concrete design leave
    /// it out too. Needs [`Self::allow_experimental`].
    pub fn connection_design(&mut self, design: Value) -> &mut Self {
        self.connection_design = Some(design);
        self
    }

    /// Masonry compared with the forces of the analyses that follow: walls, piers, and spandrels
    /// made of members or shells, and the diagonals of infills. It is the `masonry_design` of the
    /// `engine-input/1` schema, in SI, and replaces the one before. The results are in
    /// [`Results::masonry_design`]. The analyses that leave out the concrete design leave it out
    /// too. Needs [`Self::allow_experimental`].
    pub fn masonry_design(&mut self, design: Value) -> &mut Self {
        self.masonry_design = Some(design);
        self
    }

    /// Envelope of the analyses that follow over some of their cases and combinations: the
    /// greatest and the least of each response of nodes, members, walls, slabs, stories,
    /// strips, and ground, what gives it, and what acts at the same time. On a tie the first
    /// name governs. `modal`, `buckling`, `random_vibration`, and `footfall` leave it out.
    /// [`Results::load_envelopes`] has them. Needs [`Self::allow_experimental`].
    pub fn load_envelope(&mut self, id: &str, of: &[&str]) -> &mut Self {
        self.load_envelopes.push(json!({"id": id, "of": of}));
        self
    }

    /// [`Self::load_envelope`] with the curves of the members at `stations` places, evenly
    /// spaced from end to end, and on both sides of each load at a point.
    pub fn load_envelope_curve(&mut self, id: &str, of: &[&str], stations: usize) -> &mut Self {
        self.load_envelopes
            .push(json!({"id": id, "of": of, "stations": stations}));
        self
    }

    /// Runs one entry of `analyses`, with the options of the `engine-input/1` schema, in SI.
    /// The other methods are shortcuts for this one.
    pub fn run(&self, analysis: Value) -> Result<Results, AnalysisFault> {
        self.solve(&self.document(analysis))
    }

    fn solve(&self, document: &Value) -> Result<Results, AnalysisFault> {
        Ok(Results::read(complete(&document.to_string())?, self.units)?)
    }

    /// Linear static analysis of every case and combination.
    pub fn static_linear(&self) -> Result<Results, AnalysisFault> {
        self.run(json!({"method": "linearStatic"}))
    }

    fn weigh(&self, analysis: &mut Value) {
        if let Some(source) = &self.mass_source {
            analysis["options"]["mass_source"] = source.clone();
        }
    }

    fn dynamic(&self, mut analysis: Value) -> Result<Results, AnalysisFault> {
        self.weigh(&mut analysis);
        self.run(analysis)
    }

    /// The first `modes` vibration modes, with participation along X and Y. The equals of
    /// the last one, usual in symmetric buildings, come with it.
    pub fn modal(&self, modes: usize) -> Result<Results, AnalysisFault> {
        self.dynamic(json!({"method": "modal", "options": {"mode_count": modes,
            "mass_kind": "lumped", "directions": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]}}))
    }

    /// Response spectrum analysis, with CQC between modes unless `modal` says otherwise.
    ///
    /// [`Results::envelopes`] has the greatest displacements, forces, and drifts for each
    /// direction and, last, for all of them. They have no sign and do not act together.
    /// [`Results::seismic_combinations`] adds them to static loads, with their sign.
    pub fn response_spectrum(&self, options: &SpectrumOptions) -> Result<Results, AnalysisFault> {
        let spectra = &options.spectra;
        let acceleration = self.units.unit(Dimension::ACCELERATION);
        let force = self.units.unit(Dimension::FORCE);
        let directions: Vec<_> = spectra
            .iter()
            .map(|s| {
                let pairs: Vec<_> = s
                    .points
                    .iter()
                    .map(|(period, value)| (period, acceleration.to_si(*value)))
                    .collect();
                let mut direction = json!({"direction": s.direction,
                    "eccentricity": s.eccentricity,
                    "minimum_base_shear": force.to_si(s.minimum_base_shear),
                    "residual_acceleration": acceleration.to_si(s.residual_acceleration),
                    "spectra": [{"pairs": pairs,
                    "units": "periodSecondsAccelerationMetersPerSecondSquared",
                    "damping": s.damping, "interpolation": "linear",
                    "extrapolation": "error"}]});
                amplify(&mut direction, s.torsion_amplification);
                direction
            })
            .collect();
        let mut analysis = json!({"method": "responseSpectrum", "options": {
            "mode_count": options.modes, "mass_kind": "lumped", "directions": directions,
            "directional_factors": vec![1.0; spectra.len()]}});
        analysis["options"]["modal_combination"] = json!(match options.modal {
            Modes::Cqc => "cqc",
            Modes::Srss => "srss",
        });
        analysis["options"]["directional_combination"] = json!(match options.directions {
            Directions::Srss => "srss",
            Directions::Percentage(_) => "percentage",
            Directions::Cqc3 => "cqc3",
        });
        if let Directions::Percentage(secondary) = options.directions {
            analysis["options"]["secondary_factor"] = json!(secondary);
        }
        let combinations = options.combinations.iter();
        let combinations = combinations.map(|c| {
            json!({"id": c.id, "static_loads": terms_json(&c.static_loads),
                "spectrum_factor": c.spectrum_factor})
        });
        analysis["options"]["combinations"] = combinations.collect();
        self.weigh(&mut analysis);
        let mut document = self.document(analysis);
        if options.with_loads {
            document["combinations"] = json!(self.combinations);
        }
        self.solve(&document)
    }

    /// Response in time to recorded ground motions and forces acting together, from rest or
    /// from an initial motion.
    ///
    /// The cases `maximum` and `minimum` of the results have the extremes of every value,
    /// which are not simultaneous. `peak1`, `peak2`… have the values that act together when
    /// the base shear along each motion is greatest. [`Results::time_history`] has the base
    /// shear and the requested histories. With forces or an initial motion there is also one
    /// `peakN` per global axis. Needs [`Self::allow_experimental`].
    pub fn time_history(&self, options: &TimeHistoryOptions) -> Result<Results, AnalysisFault> {
        let acceleration = self.units.unit(Dimension::ACCELERATION);
        let motions: Vec<_> = options
            .motions
            .iter()
            .map(|m| {
                let values = m.accelerations.iter().map(|a| acceleration.to_si(*a));
                json!({"direction": m.direction, "accelerations": values.collect::<Vec<_>>()})
            })
            .collect();
        let static_loads = terms_json(&options.static_loads);
        let mut fields = json!({"mass_kind": "lumped",
            "time_step": options.time_step, "motions": motions, "static_loads": static_loads,
            "history_nodes": options.nodes, "history_members": options.members});
        let damped = options.nonlinear.is_some() && options.modes > 0;
        let modes = (options.direct.is_none() || damped).then_some(options.modes);
        vibration::damping(
            &mut fields,
            modes,
            options.damping,
            &options.mode_damping,
            options.rayleigh,
        );
        self.time_options(&mut fields, options);
        self.dynamic(json!({"method": "timeHistory", "options": fields}))
    }

    /// Pushes the structure until the control DOF goes through `targets`, with constant
    /// gravity. The curve continues past the greatest resistance.
    ///
    /// [`Results::pushover`] has the curve, and the cases `gravity`, `peak`, and `final` have
    /// the results at its start, at the greatest load factor, and at its end. If it cannot
    /// reach the last target, the curve ends earlier and [`Results::warnings`] says why.
    /// One member per beam or column is enough. Needs [`Self::allow_experimental`].
    pub fn pushover(&self, options: &PushoverOptions) -> Result<Results, AnalysisFault> {
        let (control, quantity) = match options.control {
            PushoverControl::Angle(node, angle) => {
                (json!({"node": node, "angle": angle}), Dimension::LENGTH)
            }
            PushoverControl::Dof(node, dof) => (
                json!({"node": node, "dof": format!("{dof:?}")}),
                match TRANSLATIONS.contains(&dof) {
                    true => Dimension::LENGTH,
                    false => Dimension::ANGLE,
                },
            ),
        };
        let unit = self.units.unit(quantity);
        let targets: Vec<_> = options.targets.iter().map(|t| unit.to_si(*t)).collect();
        let gravity = options.gravity.iter();
        let gravity: Vec<_> = gravity
            .map(|(case, factor)| json!({"case": case, "factor": factor}))
            .collect();
        let mut fields = json!({
            "gravity": gravity,
            "control": control, "targets": targets,
            "step": unit.to_si(options.step), "second_order": options.second_order,
            "tolerance": 1e-8, "max_iterations": 25});
        match &options.lateral {
            LateralPattern::Cases(cases) => match cases.as_slice() {
                [(case, 1.0)] => fields["lateral"] = json!(case),
                cases => fields["lateral_cases"] = json!(terms_json(cases)),
            },
            LateralPattern::Uniform(direction) => {
                fields["lateral_pattern"] = json!({"kind": "uniform", "direction": direction});
            }
            LateralPattern::Modal {
                direction,
                modes,
                mode,
            } => {
                fields["lateral_pattern"] =
                    json!({"kind": "modal", "direction": direction, "mode_count": modes});
                if let Some(mode) = mode {
                    fields["lateral_pattern"]["mode"] = json!(mode);
                }
            }
            LateralPattern::EachMode {
                direction,
                modes,
                damping,
            } => {
                fields["lateral_pattern"] = json!({"kind": "modal", "direction": direction,
                    "mode_count": modes, "combination": "srss"});
                if let Some(damping) = damping {
                    fields["lateral_pattern"]["combination"] = json!("cqc");
                    fields["lateral_pattern"]["damping"] = json!(damping);
                }
            }
        }
        if options.eccentricity != 0.0 {
            // With cases it is refused: their moments are theirs.
            fields["lateral_pattern"]["eccentricity"] = json!(options.eccentricity);
        }
        if !options.states.is_empty() {
            fields["states"] = options.states.iter().map(|t| unit.to_si(*t)).collect();
        }
        if let Some(demand) = &options.performance {
            let acceleration = self.units.unit(Dimension::ACCELERATION);
            let pairs = demand.spectrum.iter();
            let pairs: Vec<_> = pairs.map(|(t, a)| (t, acceleration.to_si(*a))).collect();
            let rule = match &demand.rule {
                DemandRule::N2 { corner_period } => {
                    json!({"kind": "n2", "corner_period": corner_period})
                }
                DemandRule::Coefficients {
                    periods,
                    strengths,
                    values,
                } => json!({"kind": "coefficients", "periods": periods,
                    "strengths": strengths, "values": values}),
            };
            let fit = match demand.secant {
                Some(secant) => json!({"kind": "hardening", "secant": secant}),
                None => json!({"kind": "plastic"}),
            };
            fields["performance"] = json!({"direction": demand.direction, "rule": rule,
                "fit": fit, "iterate": demand.iterate, "spectrum": {"pairs": pairs,
                "units": "periodSecondsAccelerationMetersPerSecondSquared",
                "damping": demand.damping, "interpolation": "linear",
                "extrapolation": "error"}});
            if let Some(ratio) = demand.control_ratio {
                fields["performance"]["control_ratio"] = json!(ratio);
            }
        }
        let analysis = |fields| json!({"method": "pushover", "options": fields});
        // The others do not take the mass.
        if matches!(options.lateral, LateralPattern::Cases(_)) && options.performance.is_none() {
            return self.run(analysis(fields));
        }
        fields["mass_kind"] = json!("lumped");
        self.dynamic(analysis(fields))
    }

    /// P-Delta with a gravity and a lateral case, each with its factor. The
    /// combination `pDelta` of the results has both together. Every frame member is divided
    /// in two inside; for another number, [`Self::run`] takes `member_parts`.
    pub fn p_delta(
        &self,
        gravity: (&str, f64),
        lateral: (&str, f64),
    ) -> Result<Results, AnalysisFault> {
        self.run(json!({"method": "pDelta", "options": {
            "gravity": {"case": gravity.0, "factor": gravity.1},
            "lateral": {"case": lateral.0, "factor": lateral.1},
            "tolerance": 1e-8, "max_iterations": 100,
            "displacement_scale": 1.0, "rotation_scale": 1.0,
            "member_parts": P_DELTA_PARTS}}))
    }

    /// P-Delta of every combination of the structure, with all its loads at once and the
    /// axial forces that they cause together. [`Results::combination`] has each one.
    ///
    /// Second-order results cannot be added: combine loads, never these results. Every frame
    /// member is divided in two inside, as in [`Self::p_delta`].
    /// Needs [`Self::allow_experimental`].
    pub fn p_delta_combinations(&self) -> Result<Results, AnalysisFault> {
        self.run(json!({"method": "pDeltaCombinations", "options": {
            "tolerance": 1e-8, "max_iterations": 50, "member_parts": P_DELTA_PARTS}}))
    }

    /// The lowest `modes` factors that make the case buckle. Every frame member is divided in
    /// four inside, so a column can buckle between its nodes; for another number,
    /// [`Self::run`] takes `member_parts`.
    /// Needs [`Self::allow_experimental`].
    pub fn buckling(&self, case: (&str, f64), modes: usize) -> Result<Results, AnalysisFault> {
        self.run(json!({"method": "buckling.linear", "options": {
            "mode_count": modes, "reference": {"case": case.0, "factor": case.1},
            "member_parts": BUCKLING_PARTS}}))
    }
}
