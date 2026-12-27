//! Construction by stages, with creep, shrinkage, and prestressing.
//!
//! Each [`Stage`] is an instant where parts and supports appear or go, loads act, supports
//! settle, and tendons are stressed. Between two stages time passes: concrete creeps and
//! shrinks and the steel of the tendons relaxes. [`run`] follows the structure through all of
//! them, and [`Outcome`] reads the forces and displacements of any stage, alone or together
//! with other loads.
//!
//! - **A new part has no stress** on the position that its nodes have when it appears. Forces
//!   come only from what happens later. [`Placement`] says where its new nodes start.
//! - **A part that goes** leaves its forces on the rest, and its loads go with it. A support
//!   that goes leaves its reaction.
//! - **Creep** is linear with stress and follows the superposition of every past change of
//!   stress, or the age-adjusted effective modulus, see [`Ageing`]. The whole stiffness of a
//!   part ages together, with a constant Poisson's ratio. A section with two ages needs two
//!   parts.
//! - **Tendons** push on their members and slabs with their own force, chord by chord. The
//!   force follows the strain of the structure, so the elastic shortening caused by later
//!   stages, creep, and shrinkage takes it away without further formulas.
//!
//! # How it works
//!
//! The state of each part is the elastic displacement `w` whose stresses, with the modulus of
//! the model, are the real ones. With `c` from the compliance of the material, a step gives
//! `Δw = r (Δu − ε₀ x − Σ cᵢ Δwᵢ)`: `r` divides the modulus, `ε₀ x` is the free shrinkage,
//! and the sum what all the past stresses creep in the step. Equilibrium is written with the
//! total forces, not with their changes, so what is removed discharges by itself and errors do
//! not accumulate.
//!
//! # Rigid links
//!
//! A slave starts at its design position, or where the rigid piece takes it with
//! [`Placement::Deformed`], and from then on it follows its master. What its master had moved
//! before stays between them: in second order the force of the link has that arm too.
//!
//! # Moments at the edges
//!
//! The correction of [`EdgeMoments`] takes the twist at a corner from the elements that meet
//! there. Each change of the moments uses those that exist while it happens, so a new element
//! without stress changes nothing in its neighbours.
//!
//! # Second order
//!
//! With [`Job::second_order`], the axial force that each part has at a moment acts on its
//! displaced position at that moment, `Σ K₀ w + Kg(N) d = F`, so what creep adds to a
//! deflection bends the columns more.
//!
//! - `d` is the whole displacement of the nodes, not only the one since the part appeared: a
//!   column built on a floor that has already moved takes its load out of the plumb line. A
//!   member that starts at the [`Placement::Design`] position is straight between the nodes that
//!   it joins; one that starts [`Placement::Deformed`] follows their rotations. Neither has
//!   stress from it.
//! - The axial force of a member includes the tendons inside it. A tendon in its duct moves with
//!   the section, so its tension straightens what the compression that it causes bends: a
//!   prestressed column buckles under its external load and not under its tendon. A cable that
//!   only touches the structure at its ends is a bar, not a tendon.
//! - The moments, shears, and torsion of a spatial member act too, so a beam can turn over
//!   sideways, with the warping and the shear center that its element has. Rotations are taken as
//!   a vector: a moment on a node is semitangential. The moments of its sections are those about their turned axes.
//! - A spring between two separated nodes acts along the line that joins them. One without
//!   length, or to the ground, adds nothing.
//! - Every step ends with a stable structure, or [`run`] says the stage and the time when it
//!   buckles.
//! - Creep can make a structure buckle later under forces that it holds now, without any time
//!   when it has no equilibrium: [`StageState::long_term`] says what part it can hold for ever.
//! - Results do not add up. A [`Combination`] with factors other than one follows the whole
//!   construction again with its factors.
//!
//! # Limits
//!
//! Small rotations and linear elements without a foundation of their own when they age.
//! The deformation of a member between its nodes does not change the force of a tendon:
//! divide members that carry one into parts.

mod ageing;
mod combine;
mod hosts;
mod links;
mod parts;
mod read;
mod second_order;
mod shortening;
mod solve;

pub use ageing::{Ageing, Creep, CreepTerm, Curve, Growth};
pub use combine::Combination;
pub use hosts::{Segment, Tendon};
pub use parts::{Body, Part};
pub use shortening::{shortening, ColumnLevel};
pub use solve::{run, Outcome, StageState};

use crate::edge_moments::EdgeMoments;
use engine_assembly::{PrescribedDof, RigidDiaphragm, RigidLink};
use engine_core::{EResult, EngineError, MemberId, Real};
use engine_model::Model;

/// Where the new nodes of a stage start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    /// At the position of the drawings: each floor is levelled when it is built, and the
    /// displacements of its nodes count from there.
    #[default]
    Design,
    /// Following the structure already deformed, as a member that prolongs another one keeps
    /// its slope. It changes the displacements and not the forces.
    Deformed,
}

/// Load case of the model that acts from a stage on.
#[derive(Clone, Debug, PartialEq)]
pub struct StageLoad {
    /// Position in the cases of the model.
    pub case: usize,
    /// What multiplies it.
    pub factor: Real,
    /// Only on the nodes and parts that appear in this stage, as own weight does.
    pub only_new: bool,
}

/// Instant of the construction.
#[derive(Clone, Debug, Default)]
pub struct Stage {
    /// Name, for messages.
    pub id: String,
    /// When it happens; the same unit for the whole run.
    pub time: Real,
    /// Parts that appear.
    pub add: Vec<MemberId>,
    /// Parts that go.
    pub remove: Vec<MemberId>,
    /// Age of the parts that appear, needed by those that age.
    pub age: Option<Real>,
    /// Where their new nodes start.
    pub placement: Placement,
    /// Supports of the model that start to hold, by id.
    pub add_supports: Vec<String>,
    /// Supports that stop holding.
    pub remove_supports: Vec<String>,
    /// Loads that start to act and stay.
    pub loads: Vec<StageLoad>,
    /// Movements of supported nodes, besides those of earlier stages, m or rad.
    pub settlements: Vec<PrescribedDof>,
    /// Tendons that are stressed, by position in [`Job::tendons`]. Those of one stage are
    /// stressed together: they do not take force from each other.
    pub tendons: Vec<usize>,
}

/// Everything that a run needs. The results of the parts and cuts come from the same data.
#[derive(Clone, Copy)]
pub struct Job<'a> {
    /// Nodes, supports, and nodal loads of the cases.
    pub model: &'a Model,
    /// Rigid floors; each one joins its nodes as they appear.
    pub diaphragms: &'a [RigidDiaphragm],
    /// Rigid links; each slave joins its master when some part reaches it. One that no part ever
    /// reaches, as the end of an arm that only carries a load, exists while its master does.
    pub links: &'a [RigidLink],
    /// Walls and slabs whose moments at the corners are corrected, as those of
    /// [`crate::cuts::Cuts::edges`], which are not used here.
    pub edges: &'a EdgeMoments,
    /// Every member, spring, and surface element.
    pub parts: &'a [Part<'a>],
    /// Materials of [`Part::ageing`].
    pub ageing: &'a [Ageing],
    /// Every tendon.
    pub tendons: &'a [Tendon],
    /// In order of time.
    pub stages: &'a [Stage],
    /// Steps of the superposition between two stages; one, for the age-adjusted modulus.
    pub steps: usize,
    /// Whether the axial forces accumulated at each moment act on the displaced structure.
    pub second_order: bool,
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Stages: {}", message.into()))
}

fn within<T>(stage: &str, result: EResult<T>) -> EResult<T> {
    result.map_err(|mut e| {
        e.message = format!("Stage {stage}: {}", e.message);
        e
    })
}
