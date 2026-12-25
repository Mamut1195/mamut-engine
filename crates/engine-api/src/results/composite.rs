//! Results of `compositeBeams`.
use super::Scale;
use serde::Deserialize;

/// Beam of `compositeBeams`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CompositeBeamResults {
    /// Its ID.
    pub beam: String,
    /// Bending stiffness without connection and with a rigid one.
    pub stiffness: [f64; 2],
    /// In the order given.
    pub loads: Vec<CompositeBeamLoad>,
}

/// A [`CompositeBeamResults`] under one load.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CompositeBeamLoad {
    /// Its ID.
    pub load: String,
    /// From the start of the beam.
    pub stations: Vec<CompositeBeamStation>,
    /// Largest deflection, positive upward.
    pub largest_deflection: BeamPeak,
    /// Largest slip; `None` for a load on the lower part alone.
    #[serde(default)]
    pub largest_slip: Option<BeamPeak>,
}

/// Largest value along a beam.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct BeamPeak {
    /// Distance from the start.
    pub at: f64,
    /// Value with its sign.
    pub value: f64,
}

/// Place of a composite beam.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CompositeBeamStation {
    /// Distance from the start.
    pub at: f64,
    /// Positive upward.
    pub deflection: f64,
    /// Of the whole section, positive when it compresses the top.
    pub moment: f64,
    /// `None` for a load on the lower part alone.
    #[serde(default)]
    pub upper: Option<CompositeBeamPart>,
    /// Lower part.
    pub lower: CompositeBeamPart,
    /// Displacement of the upper part over the lower one at their joint.
    #[serde(default)]
    pub slip: Option<f64>,
    /// What the connectors resist from here to the nearest place without moment; `None` if
    /// some has no strength given.
    #[serde(default)]
    pub connection: Option<f64>,
}

/// Forces of a part of a composite beam.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct CompositeBeamPart {
    /// Tension positive.
    pub axial: f64,
    /// About its own centroid.
    pub moment: f64,
    /// At both `faces`, tension positive.
    #[serde(default)]
    pub stress: Option<[f64; 2]>,
}

impl Scale {
    pub(super) fn composite_beam(&self, beam: &mut CompositeBeamResults) {
        let stiffness = |v: f64| self.length.from_si(self.moment.from_si(v));
        beam.stiffness = beam.stiffness.map(stiffness);
        for load in &mut beam.loads {
            for peak in std::iter::once(&mut load.largest_deflection).chain(&mut load.largest_slip)
            {
                peak.at = self.length.from_si(peak.at);
                peak.value = self.length.from_si(peak.value);
            }
            for s in &mut load.stations {
                s.at = self.length.from_si(s.at);
                s.deflection = self.length.from_si(s.deflection);
                s.moment = self.moment.from_si(s.moment);
                s.slip = s.slip.map(|v| self.length.from_si(v));
                s.connection = s.connection.map(|v| self.force.from_si(v));
                for part in std::iter::once(&mut s.lower).chain(&mut s.upper) {
                    part.axial = self.force.from_si(part.axial);
                    part.moment = self.moment.from_si(part.moment);
                    part.stress = part.stress.map(|s| s.map(|v| self.stress.from_si(v)));
                }
            }
        }
    }
}
