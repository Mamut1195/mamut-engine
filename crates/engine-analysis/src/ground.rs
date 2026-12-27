//! Pressure and force of the ground under slabs and members, read from the displacements of a
//! case.
//!
//! Ground that pushes and pulls gives values that are sums of displacements with constant
//! factors. Whoever builds its elements gives the factors, and every analysis combines the
//! values like any other response.
use crate::finite;
use engine_core::{EResult, EngineError, MemberId, NodeId, Real};

/// Value that is a sum over nodes of `factors · [Ux, Uy, Uz, Rx, Ry, Rz]`.
pub type Reading = Vec<(NodeId, [Real; 6])>;

/// Ground under one or more slabs, or along members.
#[derive(Clone, Debug, PartialEq)]
pub struct Bed {
    /// Name of the results.
    pub id: String,
    /// Pressure at each node, Pa, positive where the ground pushes the slab.
    pub pressures: Vec<(NodeId, Reading)>,
    /// Components of the force of the ground on the slabs along the global axes, N.
    pub force: [Reading; 3],
    /// Ground along members, whose force adds to `force`.
    pub line: Option<Line>,
}

/// Ground along members. Its readings only have nodes of the member that has them.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Point of the moments, global axes, m.
    pub about: [Real; 3],
    /// In the order of the results.
    pub members: Vec<LineMember>,
}

/// Ground along one member.
#[derive(Clone, Debug, PartialEq)]
pub struct LineMember {
    /// The member.
    pub id: MemberId,
    /// Force of the ground on it, global axes, N.
    pub force: [Reading; 3],
    /// Moment of that force about [`Line::about`], global axes, N·m.
    pub moment: [Reading; 3],
    /// Places along it, in order.
    pub stations: Vec<LineStation>,
}

/// Ground at a place of a member.
#[derive(Clone, Debug, PartialEq)]
pub struct LineStation {
    /// From 0 to 1 along the member.
    pub position: Real,
    /// Force on the member per length along its local y and z, N/m.
    pub load: [Reading; 2],
    /// Pa, positive where the ground pushes; `None` without a width.
    pub pressure: Option<Reading>,
}

/// What the ground does in one case.
#[derive(Clone, Debug, PartialEq)]
pub struct BedResult {
    /// Name of the bed.
    pub id: String,
    /// Pressure at each node, Pa, in the order of [`Bed::pressures`].
    pub pressures: Vec<(NodeId, Real)>,
    /// Force of the ground on the slabs or members, global axes, N.
    pub force: [Real; 3],
    /// With [`Bed::line`].
    pub line: Option<LineResult>,
}

/// What the ground does along members in one case.
#[derive(Clone, Debug, PartialEq)]
pub struct LineResult {
    /// Point of the moment, global axes, m.
    pub about: [Real; 3],
    /// Of the force of the ground, global axes, N·m.
    pub moment: [Real; 3],
    /// Those of every member, in the order of [`Line::members`].
    pub stations: Vec<LineValues>,
}

/// Ground at a place of a member in one case. See [`LineStation`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineValues {
    /// The member.
    pub member: MemberId,
    /// From 0 to 1 along it.
    pub position: Real,
    /// Along its local y and z, N/m.
    pub load: [Real; 2],
    /// Pa.
    pub pressure: Option<Real>,
}

/// Value of a reading.
fn sum(reading: &Reading, displacement: impl Fn(NodeId) -> Option<[Real; 6]>) -> EResult<Real> {
    let mut sum = 0.0;
    for (node, factors) in reading {
        let u = displacement(*node).ok_or_else(|| {
            EngineError::new("ENG-E-0003", "Ground: a node has no displacements.")
        })?;
        sum += factors.iter().zip(u).map(|(f, u)| f * u).sum::<Real>();
    }
    finite(&[sum])?;
    Ok(sum)
}

impl Line {
    /// Its force and the rest, with the displacements that each member sees.
    pub(crate) fn read(
        &self,
        displacement: impl Fn(MemberId, NodeId) -> Option<[Real; 6]>,
    ) -> EResult<([Real; 3], LineResult)> {
        let (mut force, mut moment) = ([0.0; 3], [0.0; 3]);
        let mut stations = Vec::new();
        for member in &self.members {
            let sum = |reading: &Reading| sum(reading, |node| displacement(member.id, node));
            for (total, own) in force.iter_mut().zip(&member.force) {
                *total += sum(own)?;
            }
            for (total, own) in moment.iter_mut().zip(&member.moment) {
                *total += sum(own)?;
            }
            for station in &member.stations {
                let [y, z] = &station.load;
                stations.push(LineValues {
                    member: member.id,
                    position: station.position,
                    load: [sum(y)?, sum(z)?],
                    pressure: station.pressure.as_ref().map(sum).transpose()?,
                });
            }
        }
        finite(&force)?;
        finite(&moment)?;
        let about = self.about;
        Ok((
            force,
            LineResult {
                about,
                moment,
                stations,
            },
        ))
    }
}

impl Bed {
    pub(crate) fn read(
        &self,
        displacement: impl Fn(NodeId) -> Option<[Real; 6]>,
    ) -> EResult<BedResult> {
        if let Some(line) = &self.line {
            let (force, found) = line.read(|_, node| displacement(node))?;
            return Ok(BedResult {
                id: self.id.clone(),
                pressures: vec![],
                force,
                line: Some(found),
            });
        }
        let sum = |reading: &Reading| sum(reading, &displacement);
        let mut pressures = Vec::with_capacity(self.pressures.len());
        for (node, reading) in &self.pressures {
            pressures.push((*node, sum(reading)?));
        }
        let [x, y, z] = &self.force;
        Ok(BedResult {
            id: self.id.clone(),
            pressures,
            force: [sum(x)?, sum(y)?, sum(z)?],
            line: None,
        })
    }
}

impl BedResult {
    /// Visits every value, always in the same order.
    pub(crate) fn visit(&mut self, visit: &mut dyn FnMut(&mut Real)) {
        self.pressures.iter_mut().for_each(|(_, p)| visit(p));
        self.force.iter_mut().for_each(&mut *visit);
        if let Some(line) = &mut self.line {
            line.visit(visit);
        }
    }

    /// Whether both have the same nodes.
    pub(crate) fn matches(&self, other: &Self) -> bool {
        let nodes = |bed: &Self| bed.pressures.iter().map(|(n, _)| *n).collect::<Vec<_>>();
        let places = |bed: &Self| {
            let stations = bed.line.iter().flat_map(|l| &l.stations);
            let places = stations.map(|s| (s.member, s.position.to_bits(), s.pressure.is_some()));
            places.collect::<Vec<_>>()
        };
        self.id == other.id && nodes(self) == nodes(other) && places(self) == places(other)
    }
}

impl LineResult {
    /// Visits every value, always in the same order.
    pub(crate) fn visit(&mut self, visit: &mut dyn FnMut(&mut Real)) {
        self.moment.iter_mut().for_each(&mut *visit);
        for station in &mut self.stations {
            station.load.iter_mut().for_each(&mut *visit);
            station.pressure.iter_mut().for_each(&mut *visit);
        }
    }

    /// Every value, in the order of [`Self::visit`].
    pub(crate) fn values(&self) -> Vec<Real> {
        let mut values = Vec::with_capacity(3 + 3 * self.stations.len());
        self.clone().visit(&mut |value| values.push(*value));
        values
    }
}
