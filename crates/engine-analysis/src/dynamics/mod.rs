//! Vibration: forces that change in time, machines, wind, moving loads, steps, and what is
//! read from a record.
//!
//! | Module | Method |
//! | --- | --- |
//! | [`modal_history`] | Forces and ground motion in time, by modes, exact in each interval |
//! | [`direct_history`] | The same with Newmark or HHT-α on the whole matrices |
//! | [`nonlinear_history`] | The same where the elements yield, crack, or slide |
//! | [`harmonic`] | Steady vibration and frequency sweeps, by modes and direct |
//! | [`random`] | Stationary random vibration: RMS and expected peaks |
//! | [`wind`] | Spectral density of the gusts on several points |
//! | [`moving`] | Trains of forces along a line of members, static and dynamic |
//! | [`footfall`] | Harmonics of walking and jumping, steady and from rest |
//! | [`response_spectrum`] | Response spectrum of a record, and floor spectra |
//! | [`comfort`] | Measures of a history of accelerations |
//! | [`fatigue`] | Rainflow counting and Miner's sum |
//!
//! Except in [`nonlinear_history`], the structures are linear. A response is a sum of static patterns `K u = f`, each one
//! with its coefficient: the patterns are recovered once by [`crate::superposition`] and the
//! whole model is available in every instant or frequency. **Forces are elastic**: those of
//! the members and supports are `K u`, plus the loads of the case. The forces of the
//! localized dampers are given apart, and those of any other damping are not given.
//!
//! The supports do not move, and in a ground motion the displacements are relative to it.
//! Everything is SI: m, N, kg, s, rad, and frequencies in Hz.

pub mod comfort;
pub mod complex;
pub mod damping;
pub mod direct_history;
pub mod energy_groups;
pub mod excitation;
pub mod fatigue;
pub mod footfall;
pub mod harmonic;
pub mod history;
pub mod modal_history;
pub mod moving;
pub mod nonlinear_history;
pub mod random;
pub mod response_spectrum;
pub mod wind;

mod basis;
mod fast_nonlinear;
mod gauss;
mod grid;
mod harmonic_direct;
mod matrices;
pub mod modes;
pub mod ritz_error;

use engine_core::{EngineError, Real};

pub(crate) fn invalid(message: &str) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Dynamics: {message}"))
}

/// Greatest magnitude of some values.
fn peak(values: impl IntoIterator<Item = Real>) -> Real {
    values.into_iter().fold(0.0, |peak, v| peak.max(v.abs()))
}
