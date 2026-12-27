//! Explicit analysis options, without default factors or spectra.
use crate::input::Object;
use engine_core::math;
use engine_core::EResult;
use serde::{Deserialize, Deserializer};

#[derive(Deserialize)]
#[serde(tag = "method", deny_unknown_fields)]
pub(crate) enum Analysis {
    #[serde(rename = "linearStatic")]
    LinearStatic {},
    #[serde(rename = "nonlinearStatic")]
    Nonlinear {
        options: Object<crate::extensions::Newton>,
    },
    #[serde(rename = "pushover")]
    Pushover { options: Object<Pushover> },
    #[serde(rename = "soilProfile")]
    SoilProfile {
        options: Object<crate::geo_input::Soil>,
    },
    #[serde(rename = "consolidation1d")]
    Consolidation {
        options: Object<crate::geo_input::Consolidation>,
    },
    #[serde(rename = "concreteSections")]
    ConcreteSections {
        options: Object<crate::concrete_sections::Options>,
    },
    #[serde(rename = "retainingWalls")]
    RetainingWalls {
        options: Object<crate::retaining_walls::Options>,
    },
    #[serde(rename = "connections")]
    Connections {
        options: Object<crate::connections::Options>,
    },
    #[serde(rename = "cableNetwork")]
    CableNetwork {
        options: Object<crate::cable_network::Options>,
    },
    #[serde(rename = "powerLines")]
    PowerLines {
        options: Object<crate::power_lines::Options>,
    },
    #[serde(rename = "tanks")]
    Tanks {
        options: Object<crate::tanks::Options>,
    },
    #[serde(rename = "compositeBeams")]
    CompositeBeams {
        options: Object<crate::composite_beams::Options>,
    },
    #[serde(rename = "silos")]
    Silos {
        options: Object<crate::silos::Options>,
    },
    #[serde(rename = "gravityDams")]
    GravityDams {
        options: Object<crate::gravity_dams::Options>,
    },
    #[serde(rename = "masonry")]
    Masonry {
        options: Object<crate::masonry::Options>,
    },
    #[serde(rename = "steelMembers")]
    SteelMembers {
        options: Object<crate::steel_members::Options>,
    },
    #[serde(rename = "slopes")]
    Slopes {
        options: Object<crate::slopes::Options>,
    },
    #[serde(rename = "liquefaction")]
    Liquefaction {
        options: Object<crate::liquefaction::Options>,
    },
    #[serde(rename = "sheetWalls")]
    SheetWalls {
        options: Object<crate::sheet_walls::Options>,
    },
    #[serde(rename = "siteResponse")]
    SiteResponse {
        options: Object<crate::site_response::Options>,
    },
    #[serde(rename = "footings")]
    Footings {
        options: Object<crate::footings::Options>,
    },
    #[serde(rename = "recordSpectrum")]
    RecordSpectrum {
        options: Object<crate::record_spectrum::Options>,
    },
    #[serde(rename = "soilTests")]
    SoilTests {
        options: Object<crate::soil_tests::Options>,
    },
    #[serde(rename = "groundImprovement")]
    GroundImprovement {
        options: Object<crate::ground_improvement::Options>,
    },
    #[serde(rename = "soilStructure")]
    SoilStructure {
        options: Object<crate::soil_structure::Options>,
    },
    #[serde(rename = "piles")]
    Piles {
        options: Object<crate::piles::Options>,
    },
    #[serde(rename = "solids")]
    Solids {
        options: Object<crate::solids::Options>,
    },
    #[serde(rename = "pDelta")]
    PDelta { options: Object<PDelta> },
    #[serde(rename = "pDeltaCombinations")]
    PDeltaCombinations { options: Object<PDeltaCombinations> },
    #[serde(rename = "raft")]
    Raft {
        options: Object<crate::rafts::Options>,
    },
    #[serde(rename = "stagedConstruction")]
    Staged {
        options: Object<crate::staged::Options>,
    },
    #[serde(rename = "modal")]
    Modal { options: Object<Modal> },
    #[serde(rename = "responseSpectrum")]
    Spectrum { options: Object<Spectrum> },
    #[serde(rename = "timeHistory")]
    TimeHistory { options: Object<TimeHistory> },
    #[serde(rename = "buckling.linear")]
    Buckling { options: Object<BucklingOptions> },
    #[serde(rename = "harmonic")]
    Harmonic {
        options: Object<crate::vibration::harmonic::Options>,
    },
    #[serde(rename = "randomVibration")]
    RandomVibration {
        options: Object<crate::vibration::random_vibration::Options>,
    },
    #[serde(rename = "movingLoads")]
    MovingLoads {
        options: Object<crate::vibration::moving_loads::Options>,
    },
    #[serde(rename = "footfall")]
    Footfall {
        options: Object<crate::vibration::footfall::Options>,
    },
}
impl Analysis {
    pub fn method(&self) -> &'static str {
        match self {
            Self::LinearStatic { .. } => "linearStatic",
            Self::Nonlinear { .. } => "nonlinearStatic",
            Self::Pushover { .. } => "pushover",
            Self::SoilProfile { .. } => "soilProfile",
            Self::Consolidation { .. } => "consolidation1d",
            Self::ConcreteSections { .. } => "concreteSections",
            Self::RetainingWalls { .. } => "retainingWalls",
            Self::Connections { .. } => "connections",
            Self::CableNetwork { .. } => "cableNetwork",
            Self::PowerLines { .. } => "powerLines",
            Self::Tanks { .. } => "tanks",
            Self::CompositeBeams { .. } => "compositeBeams",
            Self::Silos { .. } => "silos",
            Self::GravityDams { .. } => "gravityDams",
            Self::Masonry { .. } => "masonry",
            Self::SteelMembers { .. } => "steelMembers",
            Self::Slopes { .. } => "slopes",
            Self::Liquefaction { .. } => "liquefaction",
            Self::SheetWalls { .. } => "sheetWalls",
            Self::SiteResponse { .. } => "siteResponse",
            Self::RecordSpectrum { .. } => "recordSpectrum",
            Self::SoilTests { .. } => "soilTests",
            Self::GroundImprovement { .. } => "groundImprovement",
            Self::SoilStructure { .. } => "soilStructure",
            Self::Piles { .. } => "piles",
            Self::Footings { .. } => "footings",
            Self::Solids { .. } => "solids",
            Self::PDelta { .. } => "pDelta",
            Self::PDeltaCombinations { .. } => "pDeltaCombinations",
            Self::Raft { .. } => "raft",
            Self::Staged { .. } => "stagedConstruction",
            Self::Modal { .. } => "modal",
            Self::Spectrum { .. } => "responseSpectrum",
            Self::TimeHistory { .. } => "timeHistory",
            Self::Buckling { .. } => "buckling.linear",
            Self::Harmonic { .. } => "harmonic",
            Self::RandomVibration { .. } => "randomVibration",
            Self::MovingLoads { .. } => "movingLoads",
            Self::Footfall { .. } => "footfall",
        }
    }
    /// Whether the elements can yield, crack, or slide.
    pub fn nonlinear(&self) -> bool {
        match self {
            Self::Nonlinear { .. } | Self::Pushover { .. } => true,
            Self::TimeHistory { options } => options.0.nonlinear.is_some(),
            _ => false,
        }
    }
    /// Whether the elements that can yield carry their axial force in the deformed shape.
    pub fn second_order(&self) -> bool {
        match self {
            Self::Nonlinear { options } => options.0.second_order,
            Self::Pushover { options } => options.0.second_order,
            Self::TimeHistory { options } => {
                let nonlinear = options.0.nonlinear.as_ref();
                nonlinear.is_some_and(|n| n.0.second_order)
            }
            _ => false,
        }
    }
    /// Equal parts in which the method divides every frame member; 1 leaves them whole.
    pub fn member_parts(&self) -> usize {
        let parts = match self {
            Self::PDelta { options } => options.0.member_parts,
            Self::PDeltaCombinations { options } => options.0.member_parts,
            Self::Buckling { options } => options.0.member_parts,
            Self::Staged { options } => options.0.member_parts(),
            _ => None,
        };
        parts.unwrap_or(1)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CaseFactor {
    pub case: String,
    pub factor: f64,
}
/// Constant `gravity` and then the `lateral` pattern, with the displacement of `control`
/// going through `targets` in increments of at most `step`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pushover {
    pub gravity: Vec<Object<CaseFactor>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub lateral: Option<String>,
    #[serde(default)]
    pub lateral_cases: Vec<Object<CaseFactor>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub lateral_pattern: Option<Object<crate::run::pushover::Pattern>>,
    pub control: Object<Control>,
    pub targets: Vec<f64>,
    pub step: f64,
    pub second_order: bool,
    pub tolerance: f64,
    pub max_iterations: u32,
    #[serde(default)]
    pub states: Vec<f64>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub mass_kind: Option<String>,
    #[serde(default, deserialize_with = "mass_source")]
    pub mass_source: Option<Object<MassSource>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub performance: Option<Object<crate::run::pushover::Performance>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Control {
    pub node: u32,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub dof: Option<crate::input::Component>,
    /// In plan, from global X towards Y, rad.
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub angle: Option<f64>,
}

impl Control {
    /// Components of the node with the weights of the controlled displacement.
    pub fn weights(&self) -> EResult<Vec<(engine_core::Dof, f64)>> {
        use engine_core::Dof;
        match (&self.dof, self.angle) {
            (Some(dof), None) => Ok(vec![(dof.dof(), 1.0)]),
            (None, Some(angle)) if angle.is_finite() => {
                let parts = [(Dof::Ux, math::cos(angle)), (Dof::Uy, math::sin(angle))];
                // A right angle leaves nothing of the other axis.
                Ok(parts.into_iter().filter(|(_, w)| w.abs() > 1e-12).collect())
            }
            _ => Err(crate::extensions::invalid(
                "Pushover: control needs either dof or angle.",
            )),
        }
    }
}
/// `mode_count` lowest finite factors of `K + λ Kg = 0`.
/// `reference` is an existing load case and factor. Its linear solution is the
/// geometric reference; λ multiplies that `Kg`. No default factor is invented.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BucklingOptions {
    pub mode_count: usize,
    pub reference: Object<CaseFactor>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub member_parts: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PDelta {
    pub gravity: Object<CaseFactor>,
    pub lateral: Object<CaseFactor>,
    pub tolerance: f64,
    pub max_iterations: usize,
    pub displacement_scale: f64,
    pub rotation_scale: f64,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub member_parts: Option<usize>,
}
/// Second order of every combination of the model, with the axial forces of each one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PDeltaCombinations {
    pub tolerance: f64,
    pub max_iterations: usize,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub member_parts: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MassSource {
    pub method: String,
    pub case: String,
    pub factor: f64,
    pub direction: [f64; 3],
    pub gravity: f64,
    /// Cases that add to `case`, each one with its own factor.
    #[serde(default)]
    pub additional_cases: Vec<Object<CaseFactor>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Modal {
    pub mode_count: usize,
    pub mass_kind: String,
    pub directions: Vec<[f64; 3]>,
    #[serde(default, deserialize_with = "mass_source")]
    pub mass_source: Option<Object<MassSource>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Spectrum {
    pub mode_count: usize,
    pub mass_kind: String,
    pub directions: Vec<Object<SpectrumDirection>>,
    pub modal_combination: String,
    pub directional_combination: String,
    pub directional_factors: Vec<f64>,
    /// Share of the other directions; only with `percentage`, which needs it.
    #[serde(default)]
    pub secondary_factor: Option<f64>,
    #[serde(default)]
    pub combinations: Vec<Object<SpectrumCombination>>,
    #[serde(default, deserialize_with = "mass_source")]
    pub mass_source: Option<Object<MassSource>>,
}
/// Static loads together with the earthquake of all the directions, in both senses.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpectrumCombination {
    pub id: String,
    pub static_loads: Vec<Object<CaseFactor>>,
    pub spectrum_factor: f64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpectrumDirection {
    pub direction: [f64; 3],
    pub spectra: Vec<Object<Table>>,
    /// Acceleration of the mass outside the modes, m/s².
    #[serde(default)]
    pub residual_acceleration: f64,
    /// Least base shear along the direction, N.
    #[serde(default)]
    pub minimum_base_shear: f64,
    /// Accidental eccentricity over the width of each story, on both sides.
    #[serde(default)]
    pub eccentricity: f64,
    #[serde(default, deserialize_with = "crate::run::seismic::amplification")]
    pub torsion_amplification: Option<Object<crate::run::seismic::Amplification>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Table {
    pub pairs: Vec<[f64; 2]>,
    pub units: String,
    pub damping: f64,
    pub interpolation: String,
    pub extrapolation: String,
}
/// Ground accelerations at equal steps from rest, together with `static_loads`, such as
/// gravity. `history_nodes` and `history_members` get their history written. The rest is in
/// [`crate::vibration::time_history`].
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TimeHistory {
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub mode_count: Option<usize>,
    pub mass_kind: String,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub damping: Option<f64>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub mode_damping: Option<Vec<f64>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub rayleigh: Option<Object<crate::vibration::RayleighInput>>,
    pub time_step: f64,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub steps: Option<usize>,
    #[serde(default)]
    pub motions: Vec<Object<GroundMotion>>,
    #[serde(default)]
    pub functions: Vec<Object<crate::vibration::time_history::Function>>,
    #[serde(default)]
    pub forces: Vec<Object<crate::vibration::time_history::TimeForce>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub initial: Option<Object<crate::vibration::time_history::Initial>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub direct: Option<Object<crate::vibration::time_history::Direct>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub nonlinear: Option<Object<crate::vibration::time_history::Nonlinear>>,
    pub history_nodes: Vec<u32>,
    #[serde(default)]
    pub history_members: Vec<u32>,
    #[serde(default)]
    pub static_loads: Vec<Object<CaseFactor>>,
    #[serde(default, deserialize_with = "mass_source")]
    pub mass_source: Option<Object<MassSource>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GroundMotion {
    pub direction: [f64; 3],
    pub accelerations: Vec<f64>,
}

pub(crate) fn mass_source<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<Object<MassSource>>, D::Error> {
    Object::<MassSource>::deserialize(d).map(Some)
}
