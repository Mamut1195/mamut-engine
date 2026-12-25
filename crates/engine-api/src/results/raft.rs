//! Results of `raft`.
use super::Scale;
use serde::Deserialize;

/// Slab on layered ground in one combination.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RaftResults {
    /// Force of the ground on the slab, global axes: friction, and the sum of the pressures.
    pub force: [f64; 3],
    /// Part of the base that presses the ground: 1 when the slab does not lift anywhere.
    pub contact: f64,
    /// The greatest pressure.
    pub max_pressure: RaftPressure,
    /// The greatest settlement of the slab.
    pub max_settlement: RaftSettlement,
    /// One per shell of the raft, in the order given.
    pub shells: Vec<RaftShell>,
    /// Steps of the calculation; ground that does not consolidate by indices needs one.
    pub iterations: usize,
}

/// Greatest pressure of a [`RaftResults`].
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct RaftPressure {
    /// Where.
    pub shell: u32,
    /// Force per area.
    pub pressure: f64,
}

/// Greatest settlement of a [`RaftResults`].
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct RaftSettlement {
    /// Where.
    pub shell: u32,
    /// Mean of the shell, positive down.
    pub settlement: f64,
}

/// Shell of a raft with the ground under it.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct RaftShell {
    /// The shell.
    pub id: u32,
    /// Pressure of the ground, even under the shell; zero where it lifts.
    pub pressure: f64,
    /// Mean settlement of the shell, positive down.
    pub settlement: f64,
    /// Between the ground and the shell where it lifts; zero elsewhere.
    pub gap: f64,
    /// Modulus of subgrade reaction that gives the same, pressure over settlement: another one
    /// in each combination.
    pub modulus: f64,
}

impl Scale {
    pub(super) fn raft(&self, raft: &mut RaftResults) {
        raft.force = raft.force.map(|v| self.force.from_si(v));
        raft.max_pressure.pressure = self.stress.from_si(raft.max_pressure.pressure);
        raft.max_settlement.settlement = self.length.from_si(raft.max_settlement.settlement);
        for shell in &mut raft.shells {
            shell.pressure = self.stress.from_si(shell.pressure);
            shell.settlement = self.length.from_si(shell.settlement);
            shell.gap = self.length.from_si(shell.gap);
            shell.modulus = self.stress.from_si(shell.modulus) / self.length.from_si(1.0);
        }
    }
}
