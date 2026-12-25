//! Layered ground under several footings: settlement per layer and between footings.
use super::influence::{aligned, Influence, Sides};
use super::load::{point, Elastic, Footing};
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
/// Pairs of footing and point worked out together: many when they repeat work, up to some
/// 50 MB; otherwise few, so that they stay in the cache of the processor.
const PAIRS_TO_SHARE: usize = 1 << 18;
const PAIRS_IN_CACHE: usize = 1 << 12;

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

/// Midpoints of `n` equal sublayers and the thickness of each one.
struct Sublayers {
    top: Real,
    step: Real,
    n: usize,
}

impl Sublayers {
    fn new(top: Real, thickness: Real, n: usize) -> Self {
        Self {
            top,
            step: thickness / n as Real,
            n,
        }
    }

    fn midpoints(&self) -> impl Iterator<Item = Real> + '_ {
        (0..self.n).map(|i| self.top + (i as Real + 0.5) * self.step)
    }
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
    /// Adds up the layers of a point.
    fn of([x, y]: [Real; 2], layers: Vec<LayerSettlement>) -> EResult<Self> {
        let immediate = finite(
            layers.iter().map(|l| l.immediate).sum(),
            "immediate settlement (m)",
        )?;
        let consolidation = finite(
            layers.iter().map(|l| l.consolidation).sum(),
            "consolidation settlement (m)",
        )?;
        Ok(Self {
            x,
            y,
            immediate,
            consolidation,
            total: finite(immediate + consolidation, "settlement (m)")?,
            error: finite(layers.iter().map(|l| l.error).sum(), "settlement error (m)")?,
            layers,
        })
    }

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

/// Runs `work`, which gets the narrowest side, the influence of the footings, and the centres
/// where it is wanted, over the centre of every footing, and joins its results in order.
fn at_centres<T>(
    footings: &[Footing],
    work: impl Fn(Real, &Influence, &[[Real; 2]]) -> EResult<Vec<T>>,
) -> EResult<Vec<T>> {
    let centres: Vec<[Real; 2]> = footings.iter().map(|f| [f.x, f.y]).collect();
    at_points(footings, &centres, Sides::Exact, work)
}

/// The same over any points.
fn at_points<T>(
    footings: &[Footing],
    centres: &[[Real; 2]],
    measured: Sides,
    work: impl Fn(Real, &Influence, &[[Real; 2]]) -> EResult<Vec<T>>,
) -> EResult<Vec<T>> {
    let mut results = Vec::with_capacity(centres.len());
    if footings.is_empty() {
        return Ok(results);
    }
    let narrowest = narrowest(footings)?;
    let pairs = if aligned(footings) {
        PAIRS_TO_SHARE
    } else {
        PAIRS_IN_CACHE
    };
    for points in centres.chunks((pairs / footings.len()).max(1)) {
        results.extend(work(
            narrowest,
            &Influence::new(footings, points, measured),
            points,
        )?);
    }
    Ok(results)
}

const MEAN_POINTS: usize = 4;

/// The four Gauss points of each footing, footing by footing.
fn mean_points(footings: &[Footing]) -> Vec<[Real; 2]> {
    /// 1/(2√3) of the side.
    const AWAY: Real = 0.288_675_134_594_812_9;
    let around = |f: &Footing| {
        [(-AWAY, -AWAY), (AWAY, -AWAY), (AWAY, AWAY), (-AWAY, AWAY)]
            .map(|(x, y)| [f.x + x * f.width_x, f.y + y * f.width_y])
    };
    footings.iter().flat_map(around).collect()
}

/// Checks the footings and gives their narrowest side, m.
fn narrowest(footings: &[Footing]) -> EResult<Real> {
    for footing in footings {
        footing.check()?;
    }
    footings
        .iter()
        .map(|f| f.width_x.min(f.width_y))
        .reduce(Real::min)
        .ok_or_else(|| invalid("give at least one footing.".into()))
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
        let narrowest = narrowest(footings)?;
        point(x, y, 0.0)?;
        let influence = Influence::new(footings, &[[x, y]], Sides::Exact);
        let mut settlements = self.settle(footings, narrowest, &influence, &[[x, y]])?;
        Ok(settlements.remove(0))
    }

    /// Settlement at the centre of each footing under all of them, in the same order.
    ///
    /// Much faster than asking point by point when the footings form a regular grid, with the
    /// same result bit for bit.
    ///
    /// # Errors
    /// As [`Self::settlement_at`].
    pub fn under_footings(&self, footings: &[Footing]) -> EResult<Vec<Settlement>> {
        at_centres(footings, |narrowest, influence, centres| {
            self.settle(footings, narrowest, influence, centres)
        })
    }

    /// Tangent flexibility, m/N: row `i`, column `j` is how much the total settlement at the
    /// centre of footing `i` grows per newton of vertical force added to footing `j`, spread
    /// over its area, around the state that the pressures of `footings` give.
    ///
    /// It is the derivative of what [`Self::under_footings`] computes. The elastic part does not
    /// depend on the state. The consolidation part does: with indices the soil stiffens as its
    /// stress grows, and softens where it passes σ'p. Where a sublayer lies exactly at σ'p, as
    /// normally consolidated soil without load does, the matrix is the one for more load; see
    /// [`Compressibility::tangent`].
    ///
    /// The matrix is not symmetric: it takes the settlement of a point under the load of an
    /// area, and the slope of the soil under that point.
    ///
    /// # Errors
    /// As [`Self::settlement_at`]. Without footings it is an empty matrix.
    pub fn flexibility(&self, footings: &[Footing]) -> EResult<Vec<Vec<Real>>> {
        at_centres(footings, |narrowest, influence, _| {
            self.flexibility_at(footings, narrowest, influence)
        })
    }

    /// Whether the settlements are proportional to the pressures.
    pub(crate) fn is_linear(&self) -> bool {
        self.layers.iter().all(|layer| {
            matches!(
                layer.compressibility,
                None | Some(Compressibility::Volume(_))
            )
        })
    }

    /// [`Self::flexibility`] with the mean over each footing instead of the value at its
    /// centre, by four Gauss points.
    pub(crate) fn mean_flexibility(&self, footings: &[Footing]) -> EResult<Vec<Vec<Real>>> {
        let points = mean_points(footings);
        let measured = Sides::Rounded;
        let rows = at_points(footings, &points, measured, |narrowest, influence, _| {
            self.flexibility_at(footings, narrowest, influence)
        })?;
        Ok(rows
            .chunks_exact(MEAN_POINTS)
            .map(|four| {
                let mean =
                    |j: usize| four.iter().map(|row| row[j]).sum::<Real>() / MEAN_POINTS as Real;
                (0..footings.len()).map(mean).collect()
            })
            .collect())
    }

    /// Total settlement of [`Self::under_footings`] with the same mean.
    pub(crate) fn mean_settlements(&self, footings: &[Footing]) -> EResult<Vec<Real>> {
        let points = mean_points(footings);
        let measured = Sides::Rounded;
        let settled = at_points(
            footings,
            &points,
            measured,
            |narrowest, influence, points| self.settle(footings, narrowest, influence, points),
        )?;
        Ok(settled
            .chunks_exact(MEAN_POINTS)
            .map(|four| four.iter().map(|s| s.total).sum::<Real>() / MEAN_POINTS as Real)
            .collect())
    }

    /// Settlement at each point under all the footings.
    fn settle(
        &self,
        footings: &[Footing],
        narrowest: Real,
        influence: &Influence,
        points: &[[Real; 2]],
    ) -> EResult<Vec<Settlement>> {
        let mut layers = vec![Vec::with_capacity(self.layers.len()); points.len()];
        let mut top = 0.0;
        let mut top_corners = influence.displaced_corners(top);
        for (index, layer) in self.layers.iter().enumerate() {
            let bottom = top + layer.thickness;
            let bottom_corners = influence.displaced_corners(bottom);
            let poisson = layer.elastic.poisson;
            let at_top = influence.displacement(&top_corners, poisson);
            let at_bottom = influence.displacement(&bottom_corners, poisson);
            let scales: Vec<Real> = footings
                .iter()
                .map(|f| f.displacement_scale(layer.elastic))
                .collect();
            let immediate = influence.sum(|f, r| scales[f] * at_top[r] - scales[f] * at_bottom[r]);
            let (fine, coarse, sublayers) = match &layer.compressibility {
                None => (vec![0.0; points.len()], vec![0.0; points.len()], 0),
                Some(soil) => {
                    let n = sublayers(layer.thickness, narrowest);
                    let rule = |n| {
                        let sublayers = Sublayers::new(top, layer.thickness, n);
                        self.consolidate(soil, index, &sublayers, footings, influence)
                    };
                    (rule(n)?, rule(n / 2)?, n)
                }
            };
            for (i, layers) in layers.iter_mut().enumerate() {
                layers.push(LayerSettlement {
                    top,
                    bottom,
                    immediate: finite(immediate[i], "immediate settlement (m)")?,
                    consolidation: fine[i],
                    sublayers,
                    error: (fine[i] - coarse[i]).abs(),
                });
            }
            top = bottom;
            top_corners = bottom_corners;
        }
        points
            .iter()
            .zip(layers)
            .map(|(&at, layers)| Settlement::of(at, layers))
            .collect()
    }

    /// Consolidation of one layer at each point of `influence`, by the midpoint rule.
    fn consolidate(
        &self,
        soil: &Compressibility,
        index: usize,
        sublayers: &Sublayers,
        footings: &[Footing],
        influence: &Influence,
    ) -> EResult<Vec<Real>> {
        let mut totals = vec![0.0; influence.points()];
        for z in sublayers.midpoints() {
            let factors = influence.stress(z);
            let increases = influence.sum(|f, r| footings[f].pressure * factors[r]);
            let initial = self.effective_stress(z).map_err(at_layer(index, z))?;
            for (total, increase) in totals.iter_mut().zip(increases) {
                let increase = finite(increase, "stress increase (Pa)")?;
                let strain = soil.strain(initial, increase);
                *total += strain.map_err(at_layer(index, z))? * sublayers.step;
            }
        }
        for &total in &totals {
            finite(total, "consolidation settlement (m)")?;
        }
        Ok(totals)
    }

    /// Rows of [`Self::flexibility`] for the points of `influence`.
    fn flexibility_at(
        &self,
        footings: &[Footing],
        narrowest: Real,
        influence: &Influence,
    ) -> EResult<Vec<Vec<Real>>> {
        let points = influence.points();
        // One newton on each footing.
        let units: Vec<Footing> = footings
            .iter()
            .map(|f| Footing {
                pressure: 1.0 / f.area(),
                ..*f
            })
            .collect();
        // Like the pairs of `influence`: all the points of the first footing first.
        let mut columns = vec![0.0; footings.len() * points];
        let mut top = 0.0;
        let mut top_corners = influence.displaced_corners(top);
        for (index, layer) in self.layers.iter().enumerate() {
            let bottom = top + layer.thickness;
            let bottom_corners = influence.displaced_corners(bottom);
            let poisson = layer.elastic.poisson;
            let at_top = influence.displacement(&top_corners, poisson);
            let at_bottom = influence.displacement(&bottom_corners, poisson);
            let shares = columns.chunks_exact_mut(points);
            for ((column, rectangles), unit) in shares.zip(influence.by_footing()).zip(&units) {
                let scale = unit.displacement_scale(layer.elastic);
                for (value, &r) in column.iter_mut().zip(rectangles) {
                    *value += scale * (at_top[r as usize] - at_bottom[r as usize]);
                }
            }
            if let Some(soil) = &layer.compressibility {
                let n = sublayers(layer.thickness, narrowest);
                let sublayers = Sublayers::new(top, layer.thickness, n);
                for z in sublayers.midpoints() {
                    let factors = influence.stress(z);
                    let increases = influence.sum(|f, r| footings[f].pressure * factors[r]);
                    let initial = self.effective_stress(z).map_err(at_layer(index, z))?;
                    let slopes = increases
                        .into_iter()
                        .map(|increase| {
                            let increase = finite(increase, "stress increase (Pa)")?;
                            let slope = soil.tangent(initial, increase);
                            Ok(slope.map_err(at_layer(index, z))? * sublayers.step)
                        })
                        .collect::<EResult<Vec<Real>>>()?;
                    let shares = columns.chunks_exact_mut(points);
                    for ((column, rectangles), unit) in
                        shares.zip(influence.by_footing()).zip(&units)
                    {
                        for ((value, &r), slope) in column.iter_mut().zip(rectangles).zip(&slopes) {
                            *value += slope * (unit.pressure * factors[r as usize]);
                        }
                    }
                }
            }
            top = bottom;
            top_corners = bottom_corners;
        }
        (0..points)
            .map(|i| {
                let row = columns.iter().skip(i).step_by(points);
                row.map(|&value| finite(value, "flexibility (m/N)"))
                    .collect()
            })
            .collect()
    }
}
