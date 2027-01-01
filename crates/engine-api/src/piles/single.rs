//! One pile of `piles`, and the curves of the ground along it.
use super::soil::{layer_name, Estimate, EstimateFactors, Slice, Soil, Unit};
use super::{chosen, factor, invalid, missing, Options};
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::foundations::{not_negative, positive};
use crate::input::Object;
use engine_core::math;
use engine_core::EResult;
use engine_geo::pile::capacity::{effective_weight, Friction, Shaft, Water};
use engine_geo::pile::{axial, bending, broms, curves};
use engine_geo::py::PyCurve;
use engine_geo::tz::qz::{self, ApiQzParams, QzCurve};
use engine_geo::tz::{TzCurve, UserTraction};
use serde::Deserialize;

/// Most parts of a pile, as in its own modules.
const MOST_PARTS: f64 = 4096.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pile {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    soil: String,
    /// Below the ground surface, m; negative for a pile that stands out of it.
    #[serde(default)]
    pub head_depth: f64,
    pub length: f64,
    pub width: f64,
    pub perimeter: f64,
    toe_area: f64,
    /// Of the material, m².
    #[serde(default, deserialize_with = "optional")]
    area: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    modulus: Option<f64>,
    /// m⁴.
    #[serde(default, deserialize_with = "optional")]
    inertia: Option<f64>,
    /// N/m³; without it the weight does not count.
    #[serde(default, deserialize_with = "optional")]
    unit_weight: Option<f64>,
    /// Between the stations of its curves, m; half of the width unless given.
    #[serde(default, deserialize_with = "optional")]
    spacing: Option<f64>,
    #[serde(default)]
    pub loads: Vec<Object<PileLoad>>,
    #[serde(default)]
    pub capacities: Vec<Object<Estimate>>,
    #[serde(default, deserialize_with = "optional")]
    pub neutral_plane: Option<Object<NeutralPlane>>,
    #[serde(default, deserialize_with = "optional")]
    pub settlement: Option<Object<Settlement>>,
    #[serde(default, deserialize_with = "optional")]
    pub lateral: Option<Object<Lateral>>,
    #[serde(default, deserialize_with = "optional")]
    pub broms: Option<Object<Broms>>,
    #[serde(default, deserialize_with = "optional")]
    pub buckling: Option<Object<Buckling>>,
}

/// On the head of a pile, without its weight.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PileLoad {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Positive when it pushes down, N.
    #[serde(default)]
    pub axial: f64,
    #[serde(default)]
    pub lateral: f64,
    /// Positive as that of a lateral force above the head, N·m.
    #[serde(default)]
    pub moment: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NeutralPlane {
    /// ID of one of `capacities`.
    pub capacity: String,
    /// Friction of the ground that settles over that of the capacity.
    #[serde(default, deserialize_with = "optional")]
    pub negative_ratio: Option<f64>,
    /// Part of the toe resistance that the movement mobilises.
    #[serde(default, deserialize_with = "optional")]
    pub toe_ratio: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    loads: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Settlement {
    /// ID of the one of `capacities` that gives the largest friction and toe resistance.
    capacity: String,
    /// Movement, m, and part of the toe resistance; without it, the curve of API RP 2GEO.
    #[serde(default, deserialize_with = "optional")]
    toe_curve: Option<Vec<[f64; 2]>>,
    /// Depth and settlement of the ground, m.
    #[serde(default)]
    ground: Vec<[f64; 2]>,
    /// Settlements of the toe for the points of a curve, m.
    #[serde(default)]
    pub toe_settlements: Vec<f64>,
    #[serde(default)]
    pub profile: bool,
    #[serde(default, deserialize_with = "optional")]
    loads: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Lateral {
    /// `free`, `fixed`, or `spring`; free unless given.
    #[serde(default, deserialize_with = "optional")]
    head: Option<String>,
    /// N·m/rad.
    #[serde(default, deserialize_with = "optional")]
    spring: Option<f64>,
    #[serde(default)]
    pub profile: bool,
    #[serde(default, deserialize_with = "optional")]
    loads: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Broms {
    /// `clay` or `sand`.
    ground: String,
    /// Undrained, Pa.
    #[serde(default, deserialize_with = "optional")]
    strength: Option<f64>,
    /// Effective, N/m³.
    #[serde(default, deserialize_with = "optional")]
    unit_weight: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    passive: Option<f64>,
    yield_moment: f64,
    /// `free` or `fixed`.
    head: String,
    #[serde(default, deserialize_with = "optional")]
    resistance_factor: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    loads: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Buckling {
    /// As that of [`Lateral`].
    #[serde(default, deserialize_with = "optional")]
    head: Option<String>,
    /// N·m/rad.
    #[serde(default, deserialize_with = "optional")]
    spring: Option<f64>,
    /// Whether the head cannot move sideways.
    #[serde(default)]
    held: bool,
    /// Where the secant stiffness of the p-y curves is taken, m.
    ground_displacement: f64,
    /// Of the p-y curves, for the effect of the other piles.
    #[serde(default, deserialize_with = "optional")]
    p_multiplier: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    loads: Option<Vec<String>>,
}

/// Resistance of a pile by one of its capacities.
pub(crate) struct Capacity {
    pub unit: Unit,
    pub shaft: Shaft,
    /// `None` when a layer has no `tension_ratio`.
    pub tension: Option<Shaft>,
    /// N.
    pub toe: f64,
    pub weight: f64,
    factors: EstimateFactors,
}

impl Capacity {
    /// Largest loads that push and pull the head, with the resistance factors.
    pub fn factored(&self) -> EResult<(f64, Option<f64>)> {
        let shaft = factor(self.factors.shaft, "resistance_factors.shaft")?;
        let toe = factor(self.factors.toe, "resistance_factors.toe")?;
        let pull = factor(self.factors.tension, "resistance_factors.tension")?;
        let compression = shaft * self.shaft.resistance() + toe * self.toe - self.weight;
        let tension = self.tension.as_ref();
        Ok((
            compression,
            tension.map(|t| pull * t.resistance() + self.weight),
        ))
    }
}

/// p-y curves of a pile and the lengths between them.
pub(crate) struct LateralGround {
    curves: Vec<PyCurve>,
    /// Length, and the curves at its top and at its bottom.
    parts: Vec<(f64, Option<[usize; 2]>)>,
    stiffness: f64,
}

impl LateralGround {
    pub fn pile(&self, multiplier: f64) -> EResult<bending::Pile<'_>> {
        let span = |&(length, curves): &(f64, Option<[usize; 2]>)| bending::Span {
            length,
            elements: 1,
            stiffness: self.stiffness,
            ground: curves.map(|ends| ends.map(|i| &self.curves[i])),
        };
        bending::Pile::new(self.parts.iter().map(span).collect(), 0.0, multiplier)
    }
}

/// t-z curves of a pile and the lengths between them.
pub(crate) struct AxialGround {
    curves: Vec<TzCurve>,
    toe: QzCurve,
    parts: Vec<AxialPart>,
    perimeter: f64,
    stiffness: f64,
    spacing: f64,
}

struct AxialPart {
    length: f64,
    curves: Option<[usize; 2]>,
    /// N/m.
    weight: f64,
    ground: [f64; 2],
}

impl AxialGround {
    /// `bare` leaves out the weight and the settlement of the ground.
    pub fn pile(&self, bare: bool) -> EResult<axial::Pile<'_>> {
        let span = |part: &AxialPart| axial::Span {
            length: part.length,
            steps: (part.length / self.spacing).ceil().max(1.0) as usize,
            stiffness: self.stiffness,
            perimeter: self.perimeter,
            weight: if bare { 0.0 } else { part.weight },
            friction: part.curves.map(|ends| ends.map(|i| &self.curves[i])),
            ground_settlement: if bare { [0.0; 2] } else { part.ground },
        };
        axial::Pile::new(self.parts.iter().map(span).collect(), &self.toe)
    }
}

impl Pile {
    pub fn toe_depth(&self) -> f64 {
        self.head_depth + self.length
    }

    /// Where it is in the ground.
    fn buried(&self) -> [f64; 2] {
        [self.head_depth.max(0.0), self.toe_depth()]
    }

    fn spacing(&self) -> f64 {
        self.spacing.unwrap_or(0.5 * self.width)
    }

    pub fn soil<'o>(&self, options: &'o Options) -> EResult<&'o Soil> {
        options.soil(&self.soil)
    }

    pub fn estimate(&self, id: &str) -> EResult<&Estimate> {
        let found = self.capacities.iter().find(|c| c.0.id == id);
        let found =
            found.ok_or_else(|| missing(format!("capacity {id} is not in `capacities`.")))?;
        Ok(&found.0)
    }

    pub fn loads(&self, names: Option<&[String]>) -> EResult<Vec<&PileLoad>> {
        chosen(&self.loads, |l| &l.id, names)
    }

    /// Rows of its results: a load, and a station of a profile.
    pub fn rows(&self) -> usize {
        // A length or spacing out of range is rejected later.
        let stations = (self.length / self.spacing()).clamp(0.0, MOST_PARTS) as usize;
        let profiles = [
            self.settlement.as_ref().is_some_and(|s| s.0.profile),
            self.lateral.as_ref().is_some_and(|l| l.0.profile),
        ];
        let profiles = profiles.into_iter().filter(|p| *p).count();
        let each = 1usize.saturating_add(stations.saturating_mul(profiles));
        let curve = self
            .settlement
            .as_ref()
            .map_or(0, |s| s.0.toe_settlements.len());
        self.loads.len().saturating_mul(each).saturating_add(curve)
    }

    pub fn capacity(&self, options: &Options, estimate: &Estimate) -> EResult<Capacity> {
        let soil = self.soil(options)?;
        let unit = soil.unit(self.buried(), self.width, estimate)?;
        let shaft = Shaft::new(self.perimeter, unit.compression.clone())?;
        let tension = unit.tension.clone();
        let tension = tension.map(|t| Shaft::new(self.perimeter, t)).transpose()?;
        let weight = match self.unit_weight {
            Some(weight) => {
                let area = self.need(self.area, "area")?;
                let water = soil.water().map(|w| Water {
                    // From the head; over it the pile is whole in the water.
                    depth: (w.depth - self.head_depth).max(0.0),
                    ..w
                });
                effective_weight(area, self.length, weight, water)?
            }
            None => 0.0,
        };
        Ok(Capacity {
            toe: self.toe_area * unit.toe,
            unit,
            shaft,
            tension,
            weight,
            factors: estimate
                .resistance_factors
                .as_ref()
                .map_or_else(EstimateFactors::default, |f| f.0),
        })
    }

    fn need(&self, value: Option<f64>, name: &str) -> EResult<f64> {
        let value = value.ok_or_else(|| missing(format!("it needs `{name}`.")))?;
        if positive(value) {
            Ok(value)
        } else {
            Err(invalid(format!("`{name}` must be strictly positive.")))
        }
    }

    pub fn lateral_ground(&self, options: &Options) -> EResult<LateralGround> {
        let soil = self.soil(options)?;
        let modulus = self.need(self.modulus, "modulus")?;
        let stiffness = modulus * self.need(self.inertia, "inertia")?;
        let overburden = soil.overburden()?;
        let mut ground = LateralGround {
            curves: Vec::new(),
            parts: Vec::new(),
            stiffness,
        };
        let count = |length: f64| (length / self.spacing()).ceil().max(1.0) as usize;
        let free = -self.head_depth;
        if free > 0.0 {
            let n = count(free);
            let part = (free / n as f64, None);
            ground.parts.extend(std::iter::repeat_n(part, n));
        }
        for slice in soil.slices(self.buried()) {
            let [top, bottom] = slice.depths;
            let n = count(bottom - top);
            let place = within(layer_name(slice.index));
            for i in 0..=n {
                let depth = top + (bottom - top) * (i as f64 / n as f64);
                let curve = soil.lateral(&slice, depth, self.width, &overburden);
                ground.curves.push(curve.map_err(&place)?);
                if i > 0 {
                    let last = ground.curves.len() - 1;
                    let part = ((bottom - top) / n as f64, Some([last - 1, last]));
                    ground.parts.push(part);
                }
            }
        }
        Ok(ground)
    }

    /// The friction and the toe follow the capacity that `settlement` names.
    pub fn axial_ground(&self, options: &Options) -> EResult<AxialGround> {
        let Some(Object(settlement)) = &self.settlement else {
            return Err(missing("it needs `settlement`."));
        };
        let soil = self.soil(options)?;
        let capacity = self.capacity(options, self.estimate(&settlement.capacity)?)?;
        let area = self.need(self.area, "area")?;
        let mut ground = AxialGround {
            curves: Vec::new(),
            toe: self.toe_curve(settlement, capacity.toe)?,
            parts: Vec::new(),
            perimeter: self.perimeter,
            stiffness: self.need(self.modulus, "modulus")? * area,
            spacing: self.spacing(),
        };
        let water = soil.water();
        let weight = |depth: f64| {
            self.unit_weight.map_or(0.0, |own| {
                let push = water
                    .filter(|w| depth > w.depth)
                    .map_or(0.0, |w| w.unit_weight);
                area * (own - push)
            })
        };
        if self.head_depth < 0.0 {
            // A water table is never over the ground surface.
            ground.parts.push(AxialPart {
                length: -self.head_depth,
                curves: None,
                weight: weight(-1.0),
                ground: [0.0; 2],
            });
        }
        let settled = settling(&settlement.ground)?;
        for slice in soil.slices(self.buried()) {
            let place = within(layer_name(slice.index));
            let shape = slice.layer.shape();
            for [top, bottom] in self.cuts(&slice, &capacity.unit, &settlement.ground) {
                let middle = 0.5 * (top + bottom);
                let piece = friction_at(&capacity.unit.compression, middle);
                let curves = match piece {
                    Some(piece) => {
                        let shape = shape.as_ref().map_err(|e| place(e.clone()))?;
                        let pull = capacity.unit.tension.as_ref();
                        // `check` needs it where the pile pulls, or the ground hangs from it.
                        let pull = pull.and_then(|t| friction_at(t, middle));
                        for depth in [top, bottom] {
                            let push = value_at(piece, depth);
                            let pull = pull.map_or(0.0, |t| value_at(t, depth));
                            ground.curves.push(curves::friction(shape, push, pull)?);
                        }
                        let last = ground.curves.len() - 1;
                        Some([last - 1, last])
                    }
                    None => None,
                };
                ground.parts.push(AxialPart {
                    length: bottom - top,
                    curves,
                    weight: weight(middle),
                    ground: [settled(top), settled(bottom)],
                });
            }
        }
        Ok(ground)
    }

    /// Depths of a slice between which the friction and the settlement are straight lines.
    fn cuts(&self, slice: &Slice<'_>, unit: &Unit, settling: &[[f64; 2]]) -> Vec<[f64; 2]> {
        let [top, bottom] = slice.depths;
        let mut depths = vec![top, bottom];
        depths.extend(unit.compression.iter().flat_map(|p| p.depths));
        depths.extend(settling.iter().map(|s| s[0]));
        depths.retain(|z| (top..=bottom).contains(z));
        depths.sort_by(f64::total_cmp);
        depths.dedup();
        depths.windows(2).map(|d| [d[0], d[1]]).collect()
    }

    fn toe_curve(&self, settlement: &Settlement, resistance: f64) -> EResult<QzCurve> {
        let points = match &settlement.toe_curve {
            Some(points) => {
                let good = |p: &[f64; 2]| p[0] >= 0.0 && (0.0..=1.0).contains(&p[1]);
                if points.first() != Some(&[0.0; 2]) || points.len() < 2 || !points.iter().all(good)
                {
                    return Err(invalid(
                        "`toe_curve` starts at [0, 0] and has parts of the toe resistance, from 0 to 1.",
                    ));
                }
                let [end, part] = points[points.len() - 1];
                let mut table = vec![(-end, 0.0)];
                table.extend(points.iter().map(|p| (p[0], p[1] * resistance)));
                // Without it the curve would go on beyond the resistance.
                table.push((2.0 * end, part * resistance));
                table
            }
            None if resistance > 0.0 => {
                return qz::api(ApiQzParams {
                    qp_n: Some(resistance),
                    diameter_m: Some(self.width),
                    plateau_z_m: Some(0.2 * self.width),
                })
            }
            None => vec![
                (-0.2 * self.width, 0.0),
                (0.0, 0.0),
                (0.2 * self.width, 0.0),
            ],
        };
        qz::user(Some(points), UserTraction::Explicit)
    }

    pub fn check(&self, options: &Options) -> EResult<()> {
        for (name, value) in [
            ("length", self.length),
            ("width", self.width),
            ("perimeter", self.perimeter),
            ("toe_area", self.toe_area),
            ("spacing", self.spacing()),
        ] {
            if !positive(value) {
                return Err(invalid(format!("`{name}` must be strictly positive.")));
            }
        }
        if self.length / self.spacing() > 0.5 * MOST_PARTS {
            return Err(invalid("`spacing` is too short for the length."));
        }
        let soil = self.soil(options)?;
        if self.toe_depth() <= 0.0 {
            return Err(invalid("the toe is above the ground."));
        }
        if self.toe_depth() > soil.bottom() * (1.0 + 1e-12) {
            return Err(invalid(format!(
                "the toe, at {} m, is deeper than the layers of its soil, which end at {} m; add layers.",
                self.toe_depth(),
                soil.bottom()
            )));
        }
        unique("load", self.loads.iter().map(|l| &l.0.id))?;
        unique("capacity", self.capacities.iter().map(|c| &c.0.id))?;
        for Object(estimate) in &self.capacities {
            let place = within(format!("capacity {}", estimate.id));
            let capacity = self.capacity(options, estimate).map_err(&place)?;
            capacity.factored().map_err(&place)?;
            for load in self.loads(estimate.loads.as_deref()).map_err(&place)? {
                if load.axial < 0.0 && capacity.tension.is_none() {
                    return Err(place(missing(format!(
                        "load {} pulls: give `tension_ratio` in every layer.",
                        load.id
                    ))));
                }
            }
        }
        if let Some(Object(data)) = &self.neutral_plane {
            let place = within("neutral_plane".into());
            self.estimate(&data.capacity).map_err(&place)?;
            factor(data.negative_ratio, "negative_ratio").map_err(&place)?;
            if data.toe_ratio.is_some_and(|r| !(0.0..=1.0).contains(&r)) {
                return Err(place(invalid("`toe_ratio` goes from 0 to 1.")));
            }
            for load in data.loads(self).map_err(&place)? {
                if load.axial < 0.0 {
                    return Err(place(invalid(format!(
                        "load {} pulls; it takes permanent loads that push.",
                        load.id
                    ))));
                }
            }
        }
        if let Some(Object(data)) = &self.settlement {
            let place = within("settlement".into());
            self.axial_ground(options)
                .and_then(|g| g.pile(false).map(|_| ()))
                .map_err(&place)?;
            let pulls = data
                .loads(self)
                .map_err(&place)?
                .iter()
                .any(|l| l.axial < 0.0);
            let pulls = pulls || data.toe_settlements.iter().any(|s| *s < 0.0);
            let hangs = data.ground.iter().any(|s| s[1] != 0.0);
            if (pulls || hangs) && self.pulls(options, &data.capacity)?.is_none() {
                return Err(place(missing(if hangs {
                    "`ground` moves and hangs from the pile with the friction in tension: give `tension_ratio` in every layer, 1 if it is that in compression."
                } else {
                    "a load that pulls needs `tension_ratio` in every layer."
                })));
            }
        }
        if let Some(Object(data)) = &self.lateral {
            let place = within("lateral".into());
            data.turn(0.0).map_err(&place)?;
            for load in data.loads(self).map_err(&place)? {
                if data.spring.is_some() && load.moment != 0.0 {
                    return Err(place(invalid(format!(
                        "load {} has a moment, and a head with `spring` takes only a lateral force; use a free head.",
                        load.id
                    ))));
                }
            }
            self.lateral_ground(options)
                .and_then(|g| g.pile(1.0).map(|_| ()))
                .map_err(&place)?;
        }
        if let Some(Object(data)) = &self.buckling {
            let place = within("buckling".into());
            data.loads(self).map_err(&place)?;
            data.solve(self, options).map_err(&place)?;
        }
        if let Some(Object(data)) = &self.broms {
            let place = within("broms".into());
            for load in data.loads(self).map_err(&place)? {
                data.resistance(self, load)
                    .map_err(within(format!("load {}", load.id)))
                    .map_err(&place)?;
            }
        }
        Ok(())
    }

    /// Radius of gyration, m, if the pile has `area`.
    pub fn gyration(&self) -> EResult<Option<f64>> {
        if self.area.is_none() {
            return Ok(None);
        }
        let area = self.need(self.area, "area")?;
        Ok(Some(math::sqrt(self.need(self.inertia, "inertia")? / area)))
    }

    /// Whether a capacity has resistance in tension.
    pub fn pulls(&self, options: &Options, capacity: &str) -> EResult<Option<()>> {
        let found = self.capacity(options, self.estimate(capacity)?)?;
        Ok(found.tension.map(|_| ()))
    }
}

fn friction_at(pieces: &[Friction], depth: f64) -> Option<&Friction> {
    pieces
        .iter()
        .find(|p| (p.depths[0]..=p.depths[1]).contains(&depth))
}

fn value_at(piece: &Friction, depth: f64) -> f64 {
    let ([z0, z1], [r0, r1]) = (piece.depths, piece.resistance);
    r0 + (r1 - r0) * ((depth - z0) / (z1 - z0))
}

/// Settlement of the ground by depth, constant beyond the ends.
fn settling(rows: &[[f64; 2]]) -> EResult<impl Fn(f64) -> f64 + '_> {
    if rows.windows(2).any(|r| r[1][0] <= r[0][0]) {
        return Err(invalid("the depths of `ground` must increase."));
    }
    Ok(move |depth: f64| {
        let pair = rows
            .windows(2)
            .find(|r| depth >= r[0][0] && depth <= r[1][0]);
        match (pair, rows) {
            (Some(p), _) => {
                p[0][1] + (p[1][1] - p[0][1]) * ((depth - p[0][0]) / (p[1][0] - p[0][0]))
            }
            (None, [first, ..]) if depth < first[0] => first[1],
            (None, [.., last]) => last[1],
            (None, []) => 0.0,
        }
    })
}

impl NeutralPlane {
    pub fn loads<'a>(&self, pile: &'a Pile) -> EResult<Vec<&'a PileLoad>> {
        pile.loads(self.loads.as_deref())
    }
}

impl Settlement {
    pub fn capacity(&self) -> &str {
        &self.capacity
    }

    pub fn loads<'a>(&self, pile: &'a Pile) -> EResult<Vec<&'a PileLoad>> {
        pile.loads(self.loads.as_deref())
    }
}

impl Lateral {
    pub fn loads<'a>(&self, pile: &'a Pile) -> EResult<Vec<&'a PileLoad>> {
        pile.loads(self.loads.as_deref())
    }

    /// Condition of the head under a moment of the input.
    pub fn turn(&self, moment: f64) -> EResult<bending::Turn> {
        turn(self.head.as_deref(), self.spring, moment)
    }
}

fn turn(head: Option<&str>, spring: Option<f64>, moment: f64) -> EResult<bending::Turn> {
    match (head, spring) {
        (None | Some("free"), None) => Ok(bending::Turn::Moment(-moment)),
        (Some("fixed"), None) => Ok(bending::Turn::Slope(0.0)),
        (Some("spring"), Some(spring)) if not_negative(spring) => Ok(bending::Turn::Spring(spring)),
        _ => Err(invalid(
            "`head` must be free, fixed, or spring, and only the last one takes `spring`, which cannot be negative.",
        )),
    }
}

impl Buckling {
    pub fn loads<'a>(&self, pile: &'a Pile) -> EResult<Vec<&'a PileLoad>> {
        pile.loads(self.loads.as_deref())
    }

    pub fn solve(&self, pile: &Pile, options: &Options) -> EResult<bending::Buckling> {
        let turn = turn(self.head.as_deref(), self.spring, 0.0)?;
        let ground = pile.lateral_ground(options)?;
        let model = ground.pile(self.p_multiplier.unwrap_or(1.0))?;
        model.buckling(self.held, turn, self.ground_displacement)
    }
}

impl Broms {
    pub fn loads<'a>(&self, pile: &'a Pile) -> EResult<Vec<&'a PileLoad>> {
        pile.loads(self.loads.as_deref())
    }

    /// Ultimate state of the pile with the height of this load, and its factored resistance, N;
    /// `None` without lateral load.
    pub fn resistance(&self, pile: &Pile, load: &PileLoad) -> EResult<Option<(broms::Broms, f64)>> {
        let factor = factor(self.resistance_factor, "resistance_factor")?;
        let head = match self.head.as_str() {
            "free" => broms::Head::Free,
            "fixed" => broms::Head::Fixed,
            _ => return Err(invalid("`head` must be free or fixed.")),
        };
        let free = (-pile.head_depth).max(0.0);
        let arm = match head {
            broms::Head::Free if load.lateral != 0.0 => load.moment / load.lateral,
            _ => 0.0,
        };
        if arm < 0.0 {
            return Err(invalid(
                "its moment turns against its lateral force, and the method takes a force above the ground.",
            ));
        }
        let [top, bottom] = pile.buried();
        let case = broms::Case {
            width: pile.width,
            length: bottom - top,
            eccentricity: free + arm,
            yield_moment: self.yield_moment,
            head,
        };
        let found =
            match (
                self.ground.as_str(),
                self.strength,
                self.unit_weight,
                self.passive,
            ) {
                ("clay", Some(strength), None, None) => case.clay(strength)?,
                ("sand", None, Some(weight), Some(kp)) => case.sand(weight, kp)?,
                _ => return Err(invalid(
                    "`ground` is clay, with `strength`, or sand, with `unit_weight` and `passive`.",
                )),
            };
        if load.lateral == 0.0 {
            if load.moment != 0.0 && head == broms::Head::Free {
                return Err(invalid("the method needs a lateral force with the moment."));
            }
            return Ok(None);
        }
        Ok(Some((found, factor * found.load)))
    }
}
