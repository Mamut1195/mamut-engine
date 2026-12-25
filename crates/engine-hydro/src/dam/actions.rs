//! What acts on the dam above a section, each action apart.
use super::hydrodynamic::ReservoirWave;
use super::section::{Face, Section};
use super::uplift::Uplift;
use crate::numeric::{tanh_sinh_points, GAUSS_2};
use crate::{finite, invalid, not_negative, positive};
use engine_core::{EResult, Real};
use engine_geo::footing::Point;

/// Loads on the dam besides its weight. Start from [`Loading::new`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loading {
    /// Unit weight of the water, N/m³.
    pub water_unit_weight: Real,
    /// Level of the reservoir, m. Above the crest it only makes the pressure on the face larger:
    /// the water that pours over the dam is not here.
    pub headwater: Option<Real>,
    /// Level of the water downstream, m.
    pub tailwater: Option<Real>,
    /// Sediment against the upstream face.
    pub silt: Option<Silt>,
    /// Ice of the reservoir.
    pub ice: Option<Ice>,
    /// Water pressure in the section.
    pub uplift: Option<Uplift>,
    /// Horizontal earthquake as forces at rest. For a vertical one, factor the weight and the
    /// water.
    pub earthquake: Option<Earthquake>,
}

impl Loading {
    /// Only the weight of the dam, and the unit weight of the water for what is added, N/m³.
    pub const fn new(water_unit_weight: Real) -> Self {
        Self {
            water_unit_weight,
            headwater: None,
            tailwater: None,
            silt: None,
            ice: None,
            uplift: None,
            earthquake: None,
        }
    }
}

/// Sediment that pushes as a heavy fluid, besides the water of the reservoir.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Silt {
    /// Its level, m.
    pub level: Real,
    /// Horizontal pressure per metre of depth, N/m³: submerged unit weight times the
    /// coefficient of lateral pressure.
    pub horizontal: Real,
    /// Vertical pressure per metre of depth on a sloping face, N/m³: the submerged unit weight.
    pub vertical: Real,
}

/// Push of the ice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ice {
    /// Force downstream, N/m.
    pub force: Real,
    /// Level where it acts, m.
    pub level: Real,
}

/// Earthquake that pushes downstream, or upstream with negative coefficients.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Earthquake {
    /// Acceleration of the concrete over that of gravity.
    pub concrete: Real,
    /// Added pressure of the reservoir.
    pub reservoir: Option<ReservoirWave>,
}

/// Where an [`Action`] comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// Weight of the concrete.
    Weight,
    /// Water of the reservoir.
    Headwater,
    /// Water downstream.
    Tailwater,
    /// Sediment.
    Silt,
    /// Ice.
    Ice,
    /// Water pressure in the section.
    Uplift,
    /// Horizontal inertia of the concrete.
    Inertia,
    /// Pressure that the earthquake adds to the reservoir.
    Hydrodynamic,
}

/// One action on the dam above a section, per metre, with its moments about the downstream end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Action {
    /// Which one.
    pub cause: Cause,
    /// Force, N/m, positive downstream.
    pub horizontal: Real,
    /// Force, N/m, positive downward.
    pub vertical: Real,
    /// Moment of the vertical force, N·m/m, positive when it holds the dam down.
    pub restoring: Real,
    /// Moment of the horizontal force, N·m/m, positive when it tips the dam downstream.
    pub overturning: Real,
}

/// Sum of factored actions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Total {
    /// Force, N/m, positive downstream.
    pub horizontal: Real,
    /// Force, N/m, positive downward.
    pub vertical: Real,
    /// Moment about the downstream end, N·m/m, positive when it holds the dam down.
    pub moment: Real,
}

/// Adds the actions, each times the factor that the caller gives it.
///
/// # Errors
/// `ENG-E-0008` for a factor or a sum that is not finite.
pub fn combine(actions: &[Action], factor: impl Fn(Cause) -> Real) -> EResult<Total> {
    let mut total = Total {
        horizontal: 0.0,
        vertical: 0.0,
        moment: 0.0,
    };
    for a in actions {
        let f = finite(factor(a.cause), "factor of an action")?;
        total.horizontal += f * a.horizontal;
        total.vertical += f * a.vertical;
        total.moment += f * (a.restoring - a.overturning);
    }
    finite(total.horizontal, "horizontal force (N/m)")?;
    finite(total.vertical, "vertical force (N/m)")?;
    finite(total.moment, "moment on the section (N·m/m)")?;
    Ok(total)
}

/// Adds up forces at points.
pub(super) struct Gather {
    pivot: Point,
    action: Action,
}

impl Gather {
    pub fn new(section: &Section, cause: Cause) -> Self {
        Self {
            pivot: section.downstream,
            action: Action {
                cause,
                horizontal: 0.0,
                vertical: 0.0,
                restoring: 0.0,
                overturning: 0.0,
            },
        }
    }

    pub fn force(&mut self, at: Point, horizontal: Real, vertical: Real) {
        self.action.horizontal += horizontal;
        self.action.vertical += vertical;
        self.action.restoring += vertical * (self.pivot[0] - at[0]);
        self.action.overturning += horizontal * (at[1] - self.pivot[1]);
    }

    pub fn finish(self) -> EResult<Action> {
        let a = self.action;
        for v in [a.horizontal, a.vertical, a.restoring, a.overturning] {
            finite(v, "action on the dam")?;
        }
        Ok(a)
    }
}

/// Pressure on a face as forces per metre of height and per metre of run: `[horizontal,
/// vertical]` of the fluid at a depth.
type Fluid<'a> = &'a dyn Fn(Real) -> [Real; 2];

/// How the pressure changes with the depth.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// In a straight line: two points are exact.
    Linear,
    /// Any other, with a root or a logarithm at the surface.
    Curved,
}

/// Forces of a fluid with its surface at `level` on a face given from the section up. `side` is
/// 1 upstream and −1 downstream. It stops where the face first comes out of the fluid.
fn push(gather: &mut Gather, face: &[Point], side: Real, level: Real, fluid: Fluid, shape: Shape) {
    for pair in face.windows(2) {
        let (a, mut b) = (pair[0], pair[1]);
        if a[1] >= level {
            return;
        }
        let out = b[1] > level;
        if out {
            let t = (level - a[1]) / (b[1] - a[1]);
            b = [a[0] + t * (b[0] - a[0]), level];
        }
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let mut add = |t: Real, weight: Real| {
            let at = [a[0] + t * dx, a[1] + t * dy];
            let [ph, pv] = fluid(level - at[1]);
            gather.force(at, side * ph * dy * weight, side * pv * dx * weight);
        };
        match shape {
            Shape::Linear => GAUSS_2.iter().for_each(|&(t, w)| add(t, w)),
            Shape::Curved => tanh_sinh_points(1.0, |t, _, w| add(t, w)),
        }
        if out {
            return;
        }
    }
}

impl Section {
    /// Whether the loading fits the section, without the forces: the errors of [`Self::actions`].
    ///
    /// # Errors
    /// Those of [`Self::actions`].
    pub fn check(&self, loading: &Loading) -> EResult<()> {
        positive(loading.water_unit_weight, "unit weight of the water (N/m³)")?;
        for level in [loading.headwater, loading.tailwater].into_iter().flatten() {
            finite(level, "level of the water (m)")?;
        }
        if let Some(silt) = &loading.silt {
            silt.check()?;
        }
        if let Some(ice) = &loading.ice {
            finite(ice.force, "force of the ice (N/m)")?;
            let crest = self.upstream_face.last().map_or(0.0, |p| p[1]);
            if finite(ice.level, "level of the ice (m)")? > crest {
                return Err(invalid(
                    "Dam: the ice acts above the crest; lower its level.",
                ));
            }
        }
        if let Some(earthquake) = &loading.earthquake {
            finite(earthquake.concrete, "seismic coefficient of the concrete")?;
            if let Some(wave) = &earthquake.reservoir {
                wave.check(loading.headwater.ok_or_else(|| {
                    invalid(
                        "Dam: give the level of the reservoir for its pressure in an earthquake.",
                    )
                })?)?;
            }
        }
        self.drain_place(loading)?;
        Ok(())
    }

    /// Each action on the dam above the section: the weight, and then those present among
    /// headwater, tailwater, silt, ice, uplift without a crack, inertia and added pressure of the
    /// reservoir. What acts below the section is not counted.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for unit weights that are not
    /// positive, ice above the crest, or uplift or reservoir data outside their range.
    pub fn actions(&self, loading: &Loading) -> EResult<Vec<Action>> {
        self.check(loading)?;
        let gamma = loading.water_unit_weight;
        let mut weight = Gather::new(self, Cause::Weight);
        weight.force(self.centroid, 0.0, self.weight);
        let mut actions = vec![weight.finish()?];
        let water = |depth: Real| [gamma * depth, gamma * depth];
        if let Some(level) = loading.headwater {
            let mut g = Gather::new(self, Cause::Headwater);
            push(
                &mut g,
                &self.upstream_face,
                1.0,
                level,
                &water,
                Shape::Linear,
            );
            actions.push(g.finish()?);
        }
        if let Some(level) = loading.tailwater {
            let mut g = Gather::new(self, Cause::Tailwater);
            push(
                &mut g,
                &self.downstream_face,
                -1.0,
                level,
                &water,
                Shape::Linear,
            );
            actions.push(g.finish()?);
        }
        if let Some(silt) = &loading.silt {
            let mut g = Gather::new(self, Cause::Silt);
            let solid = |depth: Real| [silt.horizontal * depth, silt.vertical * depth];
            push(
                &mut g,
                &self.upstream_face,
                1.0,
                silt.level,
                &solid,
                Shape::Linear,
            );
            actions.push(g.finish()?);
        }
        if let Some(ice) = &loading.ice {
            let mut g = Gather::new(self, Cause::Ice);
            if ice.level >= self.upstream[1] {
                g.force([self.upstream[0], ice.level], ice.force, 0.0);
            }
            actions.push(g.finish()?);
        }
        if let Some(uplift) = self.uplift(loading, 0.0, Face::Upstream)? {
            actions.push(uplift);
        }
        if let Some(earthquake) = &loading.earthquake {
            let mut g = Gather::new(self, Cause::Inertia);
            g.force(self.centroid, earthquake.concrete * self.weight, 0.0);
            actions.push(g.finish()?);
            if let (Some(wave), Some(level)) = (&earthquake.reservoir, loading.headwater) {
                let mut g = Gather::new(self, Cause::Hydrodynamic);
                let added = |depth: Real| [wave.pressure(gamma, level, depth); 2];
                push(
                    &mut g,
                    &self.upstream_face,
                    1.0,
                    level,
                    &added,
                    Shape::Curved,
                );
                actions.push(g.finish()?);
            }
        }
        Ok(actions)
    }

    /// What pushes on each face at the ends of the section, factored: `[horizontal, vertical]`
    /// per metre of height and per metre of run, without the uplift.
    pub(super) fn end_pressures(
        &self,
        loading: &Loading,
        factor: &impl Fn(Cause) -> Real,
    ) -> EResult<[[Real; 2]; 2]> {
        let gamma = loading.water_unit_weight;
        let (mut up, mut down) = ([0.0; 2], [0.0; 2]);
        let add = |end: &mut [Real; 2], cause: Cause, h: Real, v: Real| -> EResult<()> {
            let f = finite(factor(cause), "factor of an action")?;
            end[0] += f * h;
            end[1] += f * v;
            Ok(())
        };
        let under = |level: Real, end: Point| (level - end[1]).max(0.0);
        if let Some(level) = loading.headwater {
            let depth = under(level, self.upstream);
            add(&mut up, Cause::Headwater, gamma * depth, gamma * depth)?;
            if let Some(wave) = loading
                .earthquake
                .as_ref()
                .and_then(|e| e.reservoir.as_ref())
            {
                let p = wave.pressure(gamma, level, depth);
                add(&mut up, Cause::Hydrodynamic, p, p)?;
            }
        }
        if let Some(silt) = &loading.silt {
            let depth = under(silt.level, self.upstream);
            add(
                &mut up,
                Cause::Silt,
                silt.horizontal * depth,
                silt.vertical * depth,
            )?;
        }
        if let Some(level) = loading.tailwater {
            let p = gamma * under(level, self.downstream);
            add(&mut down, Cause::Tailwater, p, p)?;
        }
        Ok([up, down])
    }
}

impl Silt {
    fn check(&self) -> EResult<()> {
        finite(self.level, "level of the silt (m)")?;
        not_negative(self.horizontal, "horizontal unit weight of the silt (N/m³)")?;
        not_negative(self.vertical, "vertical unit weight of the silt (N/m³)")?;
        Ok(())
    }
}
