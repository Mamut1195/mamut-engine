//! Pressures on both sides of a wall.
use super::{finite, invalid, not_negative, positive};
use crate::earth_pressure::{self, Crack, Distribution, Lateral, Segment};
use engine_core::{EResult, Real};

/// Whether the soil drains while the wall moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drainage {
    /// Effective stresses, with the pressure of the water apart.
    Drained,
    /// Total stresses, water included, as for a clay with φ = 0: its pressures are
    /// `σv ∓ 2·su`, [`Lateral::rankine_active`] and [`Lateral::rankine_passive`] with φ = 0 and
    /// `su` as cohesion, and [`Lateral::with_gradient`] if it changes with the depth.
    Undrained,
}

/// Layer of soil, the same on both sides of the wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallLayer {
    /// Vertical thickness, m.
    pub thickness: Real,
    /// Total unit weight above the water table, N/m³.
    pub unit_weight: Real,
    /// Total unit weight below the water table, N/m³, water included.
    pub saturated_unit_weight: Real,
    /// Pressure when the wall moves away from the soil.
    pub active: Lateral,
    /// Pressure when the wall moves into the soil. Reduce it here to leave a margin.
    pub passive: Lateral,
    /// How the soil answers.
    pub drainage: Drainage,
}

/// What there is on both sides of a wall. Depths are from the top of the retained ground.
#[derive(Clone, Debug, PartialEq)]
pub struct Conditions {
    /// Depth of the bottom of the excavation, m.
    pub excavation: Real,
    /// Uniform load on the retained ground, Pa.
    pub surcharge: Real,
    /// Uniform load on the bottom of the excavation, Pa.
    pub excavation_surcharge: Real,
    /// Depth of the water behind the wall, m, not negative; `None` without water.
    pub water_behind: Option<Real>,
    /// Depth of the water in front of the wall, m; above the bottom of the excavation it is open
    /// water. `None` without water.
    pub water_front: Option<Real>,
    /// Unit weight of the water, N/m³.
    pub water_unit_weight: Real,
    /// The water flows around the toe and loses its head evenly along the wall, instead of being
    /// still on both sides. The flow makes the soil lighter in front and heavier behind.
    pub seepage: bool,
    /// Any other pressure toward the excavation, such as that of a strip load or of the water in
    /// a crack. It may end above the toe.
    pub extra: Option<Distribution>,
}

impl Conditions {
    /// Dry ground without loads, excavated to a depth, m.
    pub const fn dry(excavation: Real) -> Self {
        Self {
            excavation,
            surcharge: 0.0,
            excavation_surcharge: 0.0,
            water_behind: None,
            water_front: None,
            water_unit_weight: 9.81e3,
            seepage: false,
            extra: None,
        }
    }

    /// Checks the layers and these data, as every method does before it starts.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for no layers, thicknesses
    /// or a weight of the water that are not positive, negative depths or loads, a flow without
    /// water on both sides, or an excavation deeper than the layers.
    pub fn check(&self, layers: &[WallLayer]) -> EResult<()> {
        WallGround::new(layers, self).map(|_| ())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    /// Retained ground.
    Behind,
    /// Ground under the excavation.
    Front,
}

/// Ground at a side, as [`earth_pressure`] takes it.
struct SideGround {
    /// Depth of its surface, m.
    surface: Real,
    surcharge: Real,
    /// Depth of the water under its surface, m, and unit weight with the flow in it, N/m³.
    water: Option<earth_pressure::Water>,
    /// Height of open water over it, m.
    open_water: Real,
}

pub(super) struct WallGround<'a> {
    layers: &'a [WallLayer],
    conditions: &'a Conditions,
    /// Depth of the lowest layer, m.
    depth: Real,
}

impl<'a> WallGround<'a> {
    pub(super) fn new(layers: &'a [WallLayer], conditions: &'a Conditions) -> EResult<Self> {
        if layers.is_empty() {
            return Err(invalid("give at least one layer."));
        }
        let c = conditions;
        let mut depth = 0.0;
        for layer in layers {
            depth += positive(layer.thickness, "thickness of a layer (m)")?;
        }
        finite(depth, "depth of the layers (m)")?;
        not_negative(c.excavation, "depth of the excavation (m)")?;
        not_negative(c.surcharge, "surcharge (Pa)")?;
        not_negative(c.excavation_surcharge, "surcharge in the excavation (Pa)")?;
        positive(c.water_unit_weight, "unit weight of the water (N/m³)")?;
        for depth in [c.water_behind, c.water_front].into_iter().flatten() {
            not_negative(depth, "depth of the water (m)")?;
        }
        if c.seepage && (c.water_behind.is_none() || c.water_front.is_none()) {
            return Err(invalid("a flow around the toe needs water on both sides."));
        }
        if c.excavation >= depth {
            return Err(invalid(
                "the excavation must end above the bottom of the layers; extend the lowest one.",
            ));
        }
        Ok(Self {
            layers,
            conditions,
            depth,
        })
    }

    /// Depth of the lowest layer, m.
    pub(super) fn depth(&self) -> Real {
        self.depth
    }

    /// Depth of the bottom of the excavation, m.
    pub(super) fn excavation(&self) -> Real {
        self.conditions.excavation
    }

    /// Head lost per metre along the wall, positive when the water goes down behind it.
    fn gradient(&self, toe: Real) -> Real {
        let c = self.conditions;
        let (Some(behind), Some(front), true) = (c.water_behind, c.water_front, c.seepage) else {
            return 0.0;
        };
        let (down, up) = (toe - behind, toe - front.max(c.excavation));
        if down <= 0.0 || up <= 0.0 {
            return 0.0; // the water of one side does not reach the toe
        }
        (front - behind) / (down + up)
    }

    fn side(&self, side: Side, toe: Real) -> EResult<SideGround> {
        let c = self.conditions;
        let gradient = self.gradient(toe);
        let (surface, surcharge, table, factor) = match side {
            Side::Behind => (0.0, c.surcharge, c.water_behind, 1.0 - gradient),
            Side::Front => (
                c.excavation,
                c.excavation_surcharge,
                c.water_front,
                1.0 + gradient,
            ),
        };
        if side == Side::Front && gradient > 0.0 {
            let water = c.water_unit_weight * factor;
            let mut top = 0.0;
            for layer in self.layers {
                let bottom = top + layer.thickness;
                let reached = bottom > surface.max(table.unwrap_or(0.0)) && top < toe;
                if reached && layer.saturated_unit_weight <= water {
                    return Err(invalid(format!(
                        "with the toe at {toe} m the water flowing up lifts the bottom of the \
                         excavation; take the wall deeper or lower the water behind it."
                    )));
                }
                top = bottom;
            }
        }
        Ok(SideGround {
            surface,
            surcharge,
            water: table.map(|t| earth_pressure::Water {
                depth: (t - surface).max(0.0),
                unit_weight: c.water_unit_weight * factor,
            }),
            open_water: table.map_or(0.0, |t| (surface - t).max(0.0)),
        })
    }

    /// Pressure of the soil on one side of a wall whose toe is at `toe`, with the lateral law
    /// `law` of each layer: effective where it drains and total where it does not.
    pub(super) fn soil(
        &self,
        side: Side,
        toe: Real,
        law: impl Fn(&WallLayer) -> Lateral,
    ) -> EResult<Distribution> {
        let at = self.side(side, toe)?;
        let (mut effective, mut total) = (Vec::new(), Vec::new());
        let table = at.water.map_or(Real::INFINITY, |w| at.surface + w.depth);
        let mut top = 0.0;
        for layer in self.layers {
            let bottom = top + layer.thickness;
            let start = Real::max(top, at.surface);
            let law = law(layer);
            let part = |from: Real, to: Real, unit_weight: Real| earth_pressure::Layer {
                thickness: to - from,
                unit_weight,
                saturated_unit_weight: layer.saturated_unit_weight,
                lateral: law.lowered(from - top),
            };
            if bottom > start {
                effective.push(part(start, bottom, layer.unit_weight));
                let middle = table.clamp(start, bottom);
                if middle > start {
                    total.push(part(start, middle, layer.unit_weight));
                }
                if bottom > middle {
                    total.push(part(middle, bottom, layer.saturated_unit_weight));
                }
            }
            top = bottom;
        }
        let pressure = |layers, water, surcharge| -> EResult<Vec<Segment>> {
            let ground = earth_pressure::Ground {
                layers,
                water,
                surcharge,
            };
            let pressure = ground.pressure(Crack::Dry)?;
            let add = |(a, b): (&Segment, &Segment)| Segment {
                top: at.surface + a.top,
                bottom: at.surface + a.bottom,
                at_top: a.at_top + b.at_top,
                at_bottom: a.at_bottom + b.at_bottom,
            };
            let (soil, added) = (&pressure.soil, &pressure.surcharge);
            Ok(soil
                .segments()
                .iter()
                .zip(added.segments())
                .map(add)
                .collect())
        };
        let open = at.open_water * self.conditions.water_unit_weight;
        let effective = pressure(effective, at.water, at.surcharge)?;
        let total = pressure(total, None, at.surcharge + open)?;
        let mut segments = Vec::with_capacity(effective.len() + total.len());
        for (from, drainage) in [(effective, Drainage::Drained), (total, Drainage::Undrained)] {
            let mine = |s: &Segment| self.layer_at((s.top + s.bottom) / 2.0).drainage == drainage;
            segments.extend(from.into_iter().filter(mine));
        }
        segments.sort_by(|a, b| a.top.total_cmp(&b.top));
        // The same depth reached by two sums may differ in its last bit.
        for i in 1..segments.len() {
            segments[i].top = segments[i - 1].bottom;
        }
        Distribution::new(segments)
    }

    /// Pressure of the water on one side; nothing in the layers that do not drain, whose
    /// pressures are total. `None` without water.
    pub(super) fn water(&self, side: Side, toe: Real) -> EResult<Option<Distribution>> {
        let at = self.side(side, toe)?;
        let Some(water) = at.water else {
            return Ok(None);
        };
        let still = self.conditions.water_unit_weight;
        let mut segments = Vec::new();
        if at.open_water > 0.0 {
            segments.push(Segment {
                top: at.surface - at.open_water,
                bottom: at.surface,
                at_top: 0.0,
                at_bottom: still * at.open_water,
            });
        }
        let table = at.surface + water.depth;
        let pressure = |z: Real| still * at.open_water + water.unit_weight * (z - table);
        let mut top = 0.0;
        for layer in self.layers {
            let bottom = top + layer.thickness;
            let start = table.max(top);
            if bottom > start && layer.drainage == Drainage::Drained {
                segments.push(Segment {
                    top: start,
                    bottom,
                    at_top: pressure(start),
                    at_bottom: pressure(bottom),
                });
            }
            top = bottom;
        }
        if segments.is_empty() {
            return Ok(None);
        }
        Distribution::new(segments).map(Some)
    }

    /// Water on the wall toward the excavation, and the extra pressure, down to the toe.
    pub(super) fn others(&self, toe: Real) -> EResult<Vec<Segment>> {
        let (behind, front) = (
            self.water(Side::Behind, toe)?,
            self.water(Side::Front, toe)?,
        );
        let parts = [
            (1.0, behind.as_ref()),
            (-1.0, front.as_ref()),
            (1.0, self.conditions.extra.as_ref()),
        ];
        Ok(combine(&parts, toe))
    }

    /// Layer at a depth; the lowest one below them all.
    pub(super) fn layer_at(&self, depth: Real) -> &WallLayer {
        &self.layers[self.index_at(depth)]
    }

    pub(super) fn index_at(&self, depth: Real) -> usize {
        let mut bottom = 0.0;
        let below = |layer: &WallLayer| {
            bottom += layer.thickness;
            depth < bottom
        };
        self.layers
            .iter()
            .position(below)
            .unwrap_or(self.layers.len() - 1)
    }
}

/// Values of a distribution at the ends of an interval inside one of its segments; zero in a gap.
pub(super) fn ends(distribution: &Distribution, top: Real, bottom: Real) -> [Real; 2] {
    let middle = (top + bottom) / 2.0;
    let segments = distribution.segments();
    let i = segments.partition_point(|s| s.bottom <= middle);
    match segments.get(i) {
        Some(s) if s.top <= middle => {
            let slope = (s.at_bottom - s.at_top) / (s.bottom - s.top);
            [top, bottom].map(|z| s.at_top + slope * (z - s.top))
        }
        _ => [0.0, 0.0],
    }
}

/// Sum of distributions with their signs from the surface to `toe`, without gaps.
pub(super) fn combine(parts: &[(Real, Option<&Distribution>)], toe: Real) -> Vec<Segment> {
    let mut depths = vec![0.0, toe];
    for distribution in parts.iter().filter_map(|p| p.1) {
        for s in distribution.segments() {
            depths.extend([s.top, s.bottom].into_iter().filter(|z| *z < toe));
        }
    }
    depths.sort_by(Real::total_cmp);
    // Depths that differ by rounding are the same.
    depths.dedup_by(|b, a| *b - *a <= 1e-12 * toe);
    let last = depths.len() - 1;
    depths[last] = toe;
    let sum = |pair: &[Real]| {
        let mut at = [0.0, 0.0];
        for (sign, distribution) in parts {
            if let Some(d) = distribution {
                let [a, b] = ends(d, pair[0], pair[1]);
                at = [at[0] + sign * a, at[1] + sign * b];
            }
        }
        Segment {
            top: pair[0],
            bottom: pair[1],
            at_top: at[0],
            at_bottom: at[1],
        }
    };
    depths.windows(2).map(sum).collect()
}
