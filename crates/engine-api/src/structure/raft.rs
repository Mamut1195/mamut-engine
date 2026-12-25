//! `raft` of a [`Structure`]: slabs on layered ground.
use super::{si, Structure};
use crate::{AnalysisFault, Dimension, Results};
use serde_json::{json, Value};

/// Slabs on layered ground, for [`Structure::raft`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RaftOptions {
    /// Rectangles of four nodes, all at one level and turned the same. They may be of several
    /// slabs, which then settle each other.
    pub shells: Vec<u32>,
    /// The ground from the base down; under the last layer nothing deforms.
    pub layers: Vec<GroundLayer>,
    /// Effective vertical stress of the ground at the base before building; only
    /// [`Consolidation::Indices`] needs it.
    pub overburden: f64,
    /// Shear stress over the sliding on the ground, also where the slab lifts. Without it,
    /// something else must hold the structure horizontally.
    pub friction: f64,
}

/// Layer of the ground of a [`RaftOptions`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GroundLayer {
    /// Thickness.
    pub thickness: f64,
    /// Young's modulus for the immediate settlement.
    pub modulus: f64,
    /// Poisson's ratio for the immediate settlement.
    pub poisson: f64,
    /// Effective unit weight.
    pub unit_weight: f64,
    /// What it settles later, besides the immediate settlement.
    pub consolidation: Option<Consolidation>,
}

/// Primary consolidation of a [`GroundLayer`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Consolidation {
    /// Coefficient of volume compressibility, strain per stress.
    Volume(f64),
    /// Compression curves against the logarithm of the stress.
    Indices {
        /// Compression index, per decade.
        compression: f64,
        /// Recompression index, per decade.
        recompression: f64,
        /// Initial void ratio.
        void_ratio: f64,
        /// Largest effective stress of the past over the present one.
        overconsolidation_ratio: f64,
    },
}

impl Structure {
    /// Every combination of the structure with some of its slabs on layered ground, which only
    /// pushes: each combination is solved on its own, and the slab lifts where the ground would
    /// have to pull. [`CaseResults::raft`] has the pressures, the settlements, and the part of
    /// the base in contact.
    ///
    /// The settlement of each point comes from the pressures of the whole base, so the edges
    /// and the center differ without choosing moduli by zones. Results cannot be added: combine
    /// loads, never these results. Needs [`Self::allow_experimental`].
    ///
    /// [`CaseResults::raft`]: crate::CaseResults::raft
    pub fn raft(&self, options: &RaftOptions) -> Result<Results, AnalysisFault> {
        let one = |value: f64, quantity| si(self.units, [value], quantity)[0];
        let layer = |layer: &GroundLayer| {
            let mut value = json!({"thickness": one(layer.thickness, Dimension::LENGTH),
                "modulus": one(layer.modulus, Dimension::STRESS), "poisson": layer.poisson,
                "unit_weight": one(layer.unit_weight, Dimension::UNIT_WEIGHT)});
            match layer.consolidation {
                None => {}
                Some(Consolidation::Volume(volume)) => {
                    let volume = volume / one(1.0, Dimension::STRESS);
                    value["consolidation"] = json!({"volume_compressibility": volume});
                }
                Some(Consolidation::Indices {
                    compression,
                    recompression,
                    void_ratio,
                    overconsolidation_ratio,
                }) => {
                    value["consolidation"] = json!({"indices": {"compression": compression,
                        "recompression": recompression, "void_ratio": void_ratio,
                        "overconsolidation_ratio": overconsolidation_ratio}});
                }
            }
            value
        };
        let layers: Vec<Value> = options.layers.iter().map(layer).collect();
        self.run(
            json!({"method": "raft", "options": {"shells": options.shells,
            "layers": layers, "overburden": one(options.overburden, Dimension::STRESS),
            "friction": one(options.friction, Dimension::UNIT_WEIGHT)}}),
        )
    }
}
