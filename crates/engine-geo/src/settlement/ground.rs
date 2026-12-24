//! Layered ground under several footings: settlement per layer and between footings.
use super::load::{stress_at, Elastic, Footing};
use super::soil::Compressibility;
use super::{finite, invalid, non_negative, positive};
use crate::StressProfile;
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

/// Fewest and most sublayers of a compressible layer; see [`Ground`].
const FEWEST_SUBLAYERS: usize = 32;
const MOST_SUBLAYERS: usize = 4096;
/// Sublayers per narrowest footing side.
const SUBLAYERS_PER_SIDE: Real = 8.0;

/// Horizontal layer under the loaded plane; layers are listed from the top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoilLayer {
    /// Thickness, m.
    pub thickness: Real,
    /// Elastic soil for the immediate settlement.
    pub elastic: Elastic,
    /// Compressibility for primary consolidation; `None` when the layer does not consolidate.
    pub compressibility: Option<Compressibility>,
}

/// Layers on a rigid base under the loaded plane, with the initial effective stress.
///
/// The loaded plane lies at `base_depth` below the top of the stress profile, so the
/// initial effective stress at depth `z` under it is that of the profile at
/// `base_depth + z`, converted from kPa to Pa. The bottom of the last layer is a rigid base.
///
/// Immediate settlement of a layer: `w(top) − w(bottom)`, with `w` the displacement of
/// [`Footing::displacement_at`] for a half space of that layer's E and ν. It is the exact
/// integral of the vertical strain of a homogeneous half space, Poisson's effect included.
/// The approximation is the stress field: it ignores how a stiffness contrast or the rigid
/// base redistributes the stress, and the base only cuts off the strain below it.
///
/// Primary consolidation of a layer: `∫ ε(σ'0(z), Δσ(z)) dz` with the strain of
/// [`Compressibility::strain`] and the stress increase of [`Footing::stress_at`], by the
/// midpoint rule on `n` equal sublayers. `n` is `8 h / b` rounded up to an even number,
/// with `b` the narrowest footing side, between 32 and 4096: the stress increase changes over
/// a length of the order of `b`, and eight points over that length keep the midpoint error
/// of a smooth integrand, `h² ε'' / 24` per unit depth, near 0.1 %. The reported error is
/// `|S(n) − S(n/2)|`: three times the true error for a smooth integrand, and about the true
/// error when σ'0 vanishes at the top of the layer, where the logarithm makes the rule first
/// order. Splitting a layer into thinner ones refines it.
///
/// Both use the stress of a homogeneous half space whatever the layers.
pub struct Ground<'a> {
    layers: Vec<SoilLayer>,
    profile: &'a dyn StressProfile,
    base_depth: Real,
}

/// Settlement of one layer at a point, m, positive downward.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerSettlement {
    /// Depth of the top below the loaded plane, m.
    pub top: Real,
    /// Depth of the bottom below the loaded plane, m.
    pub bottom: Real,
    /// Immediate elastic settlement.
    pub immediate: Real,
    /// Final primary consolidation settlement; zero without compressibility.
    pub consolidation: Real,
    /// Sublayers of the consolidation integral; zero without compressibility.
    pub sublayers: usize,
    /// Estimated error of `consolidation`, `|S(n) − S(n/2)|`.
    pub error: Real,
}

/// Settlement at a point of the loaded plane, m, positive downward.
#[derive(Clone, Debug, PartialEq)]
pub struct Settlement {
    /// Position, m.
    pub x: Real,
    /// Position, m.
    pub y: Real,
    /// Contribution of each layer, from the top.
    pub layers: Vec<LayerSettlement>,
    /// Immediate settlement, sum of the layers.
    pub immediate: Real,
    /// Primary consolidation settlement, sum of the layers.
    pub consolidation: Real,
    /// `immediate + consolidation`. The caller chooses parameters that do not count the
    /// same compression twice.
    pub total: Real,
    /// Sum of the estimated errors of the layers.
    pub error: Real,
}

/// Differential settlement between two points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Differential {
    /// Total settlement of the first minus that of the second, m.
    pub settlement: Real,
    /// Horizontal distance between them, m.
    pub distance: Real,
    /// `|settlement| / distance`, rad.
    pub angular_distortion: Real,
}

impl LayerSettlement {
    /// mv, 1/Pa, that gives this consolidation settlement under a uniform `increase`, Pa:
    /// `consolidation / (thickness · increase)`. Its value in 1/kPa, times 1000, is the mv
    /// of [`ConsolidationLayer`](crate::consolidation::ConsolidationLayer) that gives
    /// this final settlement under the same increase. Zero for a layer that does not consolidate.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for an increase that is not finite and positive.
    pub fn volume_compressibility(&self, increase: Real) -> EResult<Real> {
        positive(increase, "uniform stress increase (Pa)")?;
        finite(
            self.consolidation / ((self.bottom - self.top) * increase),
            "coefficient of volume compressibility (1/Pa)",
        )
    }
}

impl Settlement {
    /// Differential settlement and angular distortion from this point to `other`.
    ///
    /// # Errors
    /// `ENG-E-0010` when both points coincide; `ENG-E-0008` for values that are not finite.
    pub fn differential(&self, other: &Settlement) -> EResult<Differential> {
        let distance = finite(
            math::hypot(self.x - other.x, self.y - other.y),
            "distance (m)",
        )?;
        if distance == 0.0 {
            return Err(invalid(
                "the two points coincide; angular distortion needs two different points.".into(),
            ));
        }
        let settlement = finite(self.total - other.total, "differential settlement (m)")?;
        Ok(Differential {
            settlement,
            distance,
            angular_distortion: finite(settlement.abs() / distance, "angular distortion")?,
        })
    }
}

fn sublayers(thickness: Real, narrowest: Real) -> usize {
    let wanted = (SUBLAYERS_PER_SIDE * thickness / narrowest).ceil();
    let count = if wanted >= MOST_SUBLAYERS as Real {
        MOST_SUBLAYERS
    } else {
        (wanted as usize).max(FEWEST_SUBLAYERS)
    };
    count + count % 2
}

fn at_layer(index: usize, depth: Real) -> impl Fn(EngineError) -> EngineError {
    move |mut error| {
        error.message = format!("layer {index} at depth {depth} m: {}", error.message);
        error
    }
}

impl<'a> Ground<'a> {
    /// Validates the layers and that the profile reaches the rigid base.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for no layers, a
    /// thickness or modulus that is not positive, ν outside `[0, 0.5]`, a negative
    /// `base_depth`, or a profile that ends above the rigid base.
    pub fn new(
        layers: Vec<SoilLayer>,
        profile: &'a dyn StressProfile,
        base_depth: Real,
    ) -> EResult<Self> {
        non_negative(base_depth, "depth of the loaded plane (m)")?;
        if layers.is_empty() {
            return Err(invalid("give at least one layer.".into()));
        }
        let mut bottom = base_depth;
        for (index, layer) in layers.iter().enumerate() {
            positive(layer.thickness, &format!("layer {index} thickness (m)"))?;
            layer.elastic.check()?;
            bottom = finite(bottom + layer.thickness, "depth of the rigid base (m)")?;
        }
        let reach = profile.total_depth_m();
        if bottom > reach {
            return Err(invalid(format!(
                "the rigid base lies at {bottom} m in the stress profile, which ends at {reach} m; extend the profile."
            )));
        }
        Ok(Self {
            layers,
            profile,
            base_depth,
        })
    }

    /// Initial effective stress at depth `z` under the loaded plane, Pa. The one place
    /// where the kPa of the profile become Pa.
    fn effective_stress(&self, z: Real) -> EResult<Real> {
        let stresses = self.profile.stresses_at(self.base_depth + z).map_err(|d| {
            let hint = d.hint.unwrap_or_default();
            EngineError::new(d.code, format!("{} {hint}", d.message))
        })?;
        finite(
            stresses.effective_vertical_kpa * 1e3,
            "initial effective stress (Pa)",
        )
    }

    /// Settlement at `(x, y)` on the loaded plane under all the footings.
    ///
    /// # Errors
    /// `ENG-E-0010` for no footings; the errors of [`Footing::stress_at`],
    /// [`Footing::displacement_at`], and [`Compressibility::strain`], whose message
    /// names the layer and depth; and those of the stress profile.
    pub fn settlement_at(&self, footings: &[Footing], x: Real, y: Real) -> EResult<Settlement> {
        let narrowest = footings
            .iter()
            .map(|f| f.width_x.min(f.width_y))
            .reduce(Real::min)
            .ok_or_else(|| invalid("give at least one footing.".into()))?;
        let mut layers = Vec::with_capacity(self.layers.len());
        let mut top = 0.0;
        for (index, layer) in self.layers.iter().enumerate() {
            let bottom = top + layer.thickness;
            let mut immediate = 0.0;
            for footing in footings {
                immediate += footing.displacement_at(x, y, top, layer.elastic)?
                    - footing.displacement_at(x, y, bottom, layer.elastic)?;
            }
            let (consolidation, sublayers, error) = match &layer.compressibility {
                None => (0.0, 0, 0.0),
                Some(soil) => {
                    let n = sublayers(layer.thickness, narrowest);
                    let fine =
                        self.consolidate(soil, index, top, layer.thickness, n, footings, x, y)?;
                    let coarse =
                        self.consolidate(soil, index, top, layer.thickness, n / 2, footings, x, y)?;
                    (fine, n, (fine - coarse).abs())
                }
            };
            layers.push(LayerSettlement {
                top,
                bottom,
                immediate: finite(immediate, "immediate settlement (m)")?,
                consolidation,
                sublayers,
                error,
            });
            top = bottom;
        }
        let immediate = finite(
            layers.iter().map(|l| l.immediate).sum(),
            "immediate settlement (m)",
        )?;
        let consolidation = finite(
            layers.iter().map(|l| l.consolidation).sum(),
            "consolidation settlement (m)",
        )?;
        Ok(Settlement {
            x,
            y,
            immediate,
            consolidation,
            total: finite(immediate + consolidation, "settlement (m)")?,
            error: finite(layers.iter().map(|l| l.error).sum(), "settlement error (m)")?,
            layers,
        })
    }

    /// Settlement at the centre of each footing under all of them, in the same order.
    ///
    /// # Errors
    /// As [`Self::settlement_at`].
    pub fn under_footings(&self, footings: &[Footing]) -> EResult<Vec<Settlement>> {
        footings
            .iter()
            .map(|footing| self.settlement_at(footings, footing.x, footing.y))
            .collect()
    }

    /// Midpoint rule for the consolidation of one layer on `n` sublayers.
    #[allow(clippy::too_many_arguments)]
    fn consolidate(
        &self,
        soil: &Compressibility,
        index: usize,
        top: Real,
        thickness: Real,
        n: usize,
        footings: &[Footing],
        x: Real,
        y: Real,
    ) -> EResult<Real> {
        let step = thickness / n as Real;
        let mut total = 0.0;
        for i in 0..n {
            let z = top + (i as Real + 0.5) * step;
            let increase = stress_at(footings, x, y, z)?;
            let initial = self.effective_stress(z).map_err(at_layer(index, z))?;
            total += soil.strain(initial, increase).map_err(at_layer(index, z))? * step;
        }
        finite(total, "consolidation settlement (m)")
    }
}
