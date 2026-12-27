//! Retaining wall that stands by its weight, per metre: actions on its base, and forces in the
//! stem, the toe and the heel. Each action stays apart, unfactored.
//!
//! The stem is a trapezoid of concrete, or [`Course`]s of masonry, blocks or gabions. It can have
//! [`Counterforts`] and [`Tie`]s, and carry a [`TopLoad`]. [`joint`] checks a section that has no
//! bars, and [`panel`](mod@panel) gives the moments of a slab between counterforts.
//!
//! # Axes and signs
//!
//! SI per metre of wall: N/m and N·m/m. `x` goes from the tip of the toe to the heel, `y` up from
//! the underside of the base. The wall, the soil above its heel and the soil above its toe are
//! one body, cut at the tip of the heel by the vertical **virtual plane**.
//!
//! - Horizontal forces are positive toward the toe, vertical ones downward.
//! - Stem: a positive moment bends it toward the toe and stretches the face on the side of the
//!   heel; axial force is positive in compression; the moment is about the middle of the
//!   thickness.
//! - Toe and heel: [`CutLoad`] as in [`crate::footing`], positive when it pushes the slab up
//!   and bends it upward, which stretches the bottom.
//!
//! # Use
//!
//! 1. [`Wall::base_actions`] gives each action on the base. [`combine`] adds them with the
//!    factors of the caller.
//! 2. The result goes to [`crate::footing`]: [`Plan::contact`], [`Plan::overturning`] and
//!    [`sliding`](crate::footing::sliding), with [`Wall::plan`] as the base.
//! 3. [`Wall::stem_actions`] gives the forces at any height of the stem. For the slabs,
//!    [`Wall::slab_actions`] gives what loads them and [`Wall::slab_contact`] the ground pressure
//!    found in step 2.
//!
//! 4. [`Passive`] gives what the ground in front resists, for the sliding, and what bends the key.
//!
//! The lateral pressures come from the caller, one set for the virtual plane and another for the
//! back of the stem, so any method of [`crate::earth_pressure`] serves.
//!
//! ```
//! use engine_geo::earth_pressure::*;
//! use engine_geo::footing::Contact;
//! use engine_geo::retaining::*;
//! let sand = Layer {
//!     thickness: 4.5, unit_weight: 18e3, saturated_unit_weight: 20e3,
//!     lateral: Lateral::rankine_active(30_f64.to_radians(), 0.0)?,
//! };
//! let ground = Ground { layers: vec![sand], water: None, surcharge: 0.0 };
//! let soil = ground.pressure(Crack::Dry)?.soil;
//! let push = [Push { cause: Cause::Earth, thrust: &soil, inclination: 0.0 }];
//! let wall = Wall {
//!     toe: 0.7, heel: 1.9, base_thickness: 0.5, key: None, unit_weight: 24e3,
//!     courses: vec![], counterforts: None,
//!     stem: Stem { height: 4.0, top: 0.4, front_batter: 0.0, back_batter: 0.0 },
//! };
//! let loading = Loading {
//!     fill: Fill { ground: &ground, height: 4.0, slope: 0.0 },
//!     cover: None, plane: &push, stem: &push, uplift: None, inertia: 0.0,
//!     ties: &[], top: None,
//! };
//! let total = combine(&wall.base_actions(&loading)?, |_| 1.0)?;
//! assert!((total.load.n - (18e3 * 1.9 * 4.0 + 24e3 * (0.4 * 4.0 + 3.0 * 0.5))).abs() < 1e-6);
//! assert!((total.horizontal - 18e3 / 3.0 * 4.5 * 4.5 / 2.0).abs() < 1e-6);
//! let Contact::Pressed(pressure) = wall.plan()?.contact(total.load)? else { panic!() };
//! assert_eq!(pressure.max_point[0], 0.0); // the toe
//! let foot = wall.stem_actions(&loading, 4.0)?;
//! assert_eq!(foot[1].action, Action::Push(Cause::Earth));
//! assert!((foot[1].moment - 18e3 / 3.0 * 64.0 / 6.0).abs() < 1e-6);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::earth_pressure::{
    finite, invalid, not_negative, positive, Cut, Ground, Thrust, DEPTH_TOLERANCE,
};
use crate::footing::{CutLoad, Line, Load, Plan, Plane, Point};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::FRAC_PI_2;

mod courses;
mod joint;
pub mod panel;
pub mod propped;
pub mod reinforced;
mod shape;

pub use courses::Course;
pub use joint::{joint, Joint};
use shape::{clip, weigh, Area, Body};

/// Section of a wall.
#[derive(Clone, Debug, PartialEq)]
pub struct Wall {
    /// Length of the toe from its tip to the front face of the stem, m, not negative.
    pub toe: Real,
    /// Length of the heel from the back face of the stem to its tip, m, not negative.
    pub heel: Real,
    /// Thickness of the base, m; 0 if the stem and the soil on the heel stand on the ground, as
    /// those of [`reinforced`] soil.
    pub base_thickness: Real,
    /// The stem.
    pub stem: Stem,
    /// Key under the base, if any.
    pub key: Option<Key>,
    /// Unit weight of the concrete, N/m³.
    pub unit_weight: Real,
    /// What makes the stem, from the base up, if it is not a trapezoid: then `stem` has their
    /// height and no batter, and its `top` is not used.
    pub courses: Vec<Course>,
    /// Slabs across the back of the stem, if any.
    pub counterforts: Option<Counterforts>,
}

/// Slabs that join the stem to the heel, buried in the fill, one every `spacing` of wall. Here
/// they count with their weight, and with that of the soil whose place they take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Counterforts {
    /// From centre to centre, m.
    pub spacing: Real,
    /// Of each one, m, less than the spacing.
    pub thickness: Real,
    /// On the heel, from the back of the stem, m, up to its tip.
    pub length: Real,
    /// At the top of the stem, where they end, from its back, m, not negative.
    pub top: Real,
}

/// Anchor that holds the stem from the ground behind, with a force that the caller gives, such
/// as that of its lock-off. Its head bears on the front face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tie {
    /// Of its head above the base, m, up to the height of the stem.
    pub height: Real,
    /// Of the anchor below the horizontal, rad, in `(−π/2, π/2)`: positive, it presses the wall
    /// down.
    pub inclination: Real,
    /// Along the anchor, per metre of wall, N/m, not negative.
    pub force: Real,
}

/// Vertical load on the top of the stem.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TopLoad {
    /// N/m, positive downward.
    pub force: Real,
    /// From the middle of the top toward the toe, m, up to half its thickness.
    pub eccentricity: Real,
}

/// Stem, wider at its foot by the two batters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stem {
    /// Height above the base, m.
    pub height: Real,
    /// Thickness at the top, m.
    pub top: Real,
    /// What the front face (the side of the toe) adds to the thickness at the foot, m.
    pub front_batter: Real,
    /// What the back face adds to the thickness at the foot, m.
    pub back_batter: Real,
}

/// Rectangular key under the base. It adds weight, and [`Passive`] gives what the ground in front
/// of it resists.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    /// Distance from the tip of the toe to its near face, m.
    pub from_toe: Real,
    /// Width, m.
    pub width: Real,
    /// Depth below the underside of the base, m.
    pub depth: Real,
}

/// Soil above the heel.
#[derive(Clone, Copy, Debug)]
pub struct Fill<'a> {
    /// Layers, water and surcharge below the surface **at the virtual plane**. Only its weights
    /// count here. The layers are parallel to the surface, and the water table is level.
    pub ground: &'a Ground,
    /// Height of the surface at the back face of the stem, above the base, m, up to the height
    /// of the stem.
    pub height: Real,
    /// Slope of the surface, rad, in `[0, π/2)`, rising away from the wall.
    pub slope: Real,
}

/// Soil above the toe, level.
#[derive(Clone, Copy, Debug)]
pub struct Cover<'a> {
    /// Layers and water below its surface. Only its weights count, without the surcharge.
    pub ground: &'a Ground,
    /// Height above the base, m, up to the height of the stem.
    pub height: Real,
}

/// Where a lateral pressure comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// Weight of the soil.
    Earth,
    /// Load on the surface.
    Surcharge,
    /// Water.
    Water,
    /// Seismic increment of the soil or the water.
    Seismic,
}

/// Lateral pressure on the virtual plane or on the back of the stem.
#[derive(Clone, Copy)]
pub struct Push<'a> {
    /// Where it comes from.
    pub cause: Cause,
    /// The pressure. Its depth starts at the surface of the fill at that plane or face.
    pub thrust: &'a dyn Thrust,
    /// Angle of the force from the horizontal, rad, in `(−π/2, π/2)`, positive when it pushes
    /// down: the slope for Rankine, `δ + ω` for Coulomb.
    pub inclination: Real,
}

/// Everything that acts on the wall except the contact pressure.
#[derive(Clone, Copy)]
pub struct Loading<'a> {
    /// Soil above the heel, with the surcharge on it.
    pub fill: Fill<'a>,
    /// Soil above the toe, if it counts.
    pub cover: Option<Cover<'a>>,
    /// Pressures on the virtual plane, down to the underside of the base: see
    /// [`Wall::plane_height`].
    pub plane: &'a [Push<'a>],
    /// Pressures on the back of the stem.
    pub stem: &'a [Push<'a>],
    /// Water pressure under the base at the tip of the toe and at the tip of the heel, Pa,
    /// linear between them.
    pub uplift: Option<[Real; 2]>,
    /// Horizontal seismic coefficient of the concrete and of the soil above the heel, toward the
    /// toe; 0 without an earthquake. For a vertical one, factor the weights.
    pub inertia: Real,
    /// Anchors of the stem.
    pub ties: &'a [Tie],
    /// Load on the top of the stem, if any. It has no inertia.
    pub top: Option<TopLoad>,
}

/// Passive pressure of the ground in front of the base and of the key, on the vertical plane
/// through the tip of the toe and on the near face of the key.
///
/// Both get the pressure of the ground at their depth below the surface in front: what the base
/// adds to the stress of the ground under the toe is left out, which is on the safe side.
#[derive(Clone, Copy)]
pub struct Passive<'a> {
    /// The pressure. Its depth starts at the surface in front.
    pub thrust: &'a dyn Thrust,
    /// Depth of the underside of the base below that surface, m.
    pub depth: Real,
    /// Depth from the surface down to which the ground does not count, m, not negative.
    pub ignored: Real,
}

impl Passive<'_> {
    /// Force above the underside of the base, N/m.
    ///
    /// # Errors
    /// Those of the [`Thrust`], and `ENG-E-0010` for a negative depth.
    pub fn on_base(&self) -> EResult<Real> {
        Ok(self.between(0.0, self.depth)?.force)
    }

    /// Force on the part of a key below a section at `from_root`, m, from the underside of the
    /// base, and its moment there. It pushes the key toward the heel and stretches its face on
    /// the side of the toe.
    ///
    /// # Errors
    /// Those of [`Self::on_base`], and `ENG-E-0010` for a section outside the key.
    pub fn on_key(&self, key: &Key, from_root: Real) -> EResult<CutLoad> {
        if not_negative(from_root, "distance from the root of the key (m)")? > key.depth {
            return Err(invalid(
                "Retaining wall: the section is below the bottom of the key.",
            ));
        }
        self.between(self.depth + from_root, self.depth + key.depth)
    }

    /// Force between two depths and its moment about the upper one.
    fn between(&self, from: Real, to: Real) -> EResult<CutLoad> {
        not_negative(
            self.depth,
            "depth of the base below the surface in front (m)",
        )?;
        let start = from.max(not_negative(self.ignored, "depth that does not count (m)")?);
        if start >= to {
            return Ok(CutLoad {
                force: 0.0,
                moment: 0.0,
            });
        }
        let (above, below) = (self.thrust.above(start)?, self.thrust.above(to)?);
        let force = below.force - above.force;
        // About the lower depth, and from there to the upper one.
        let about_end = below.moment - above.moment - above.force * (to - start);
        Ok(CutLoad {
            force,
            moment: force * (to - from) - about_end,
        })
    }
}

/// An action, to give it its factor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Weight of the concrete.
    Concrete,
    /// Weight of the soil above the heel, and above the batter of the back face.
    HeelSoil,
    /// Weight of the soil above the toe.
    ToeSoil,
    /// Weight of the surcharge on the fill.
    SurchargeWeight,
    /// Water pressure under the base.
    Uplift,
    /// A [`Push`]; two pushes with the same cause are two entries, in the order given.
    Push(Cause),
    /// Horizontal inertia of the concrete.
    ConcreteInertia,
    /// Horizontal inertia of the soil above the heel. That of the toe and of the surcharge is
    /// not counted.
    SoilInertia,
    /// The [`TopLoad`].
    TopLoad,
    /// A [`Tie`]; two of them are two entries, in the order given.
    Tie,
}

/// One action on the base, with its moments about the tip of the toe at the underside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseAction {
    /// Which one.
    pub action: Action,
    /// Vertical force, N/m, positive downward.
    pub vertical: Real,
    /// Moment of the vertical force, N·m/m, positive when it holds the wall down on its toe.
    pub restoring: Real,
    /// Horizontal force, N/m, positive toward the toe.
    pub horizontal: Real,
    /// Moment of the horizontal force, N·m/m, positive when it tips the wall over its toe.
    pub overturning: Real,
}

impl BaseAction {
    /// The vertical force and its moment, for [`Wall::plan`].
    pub fn vertical_load(&self) -> Load {
        load(self.vertical, self.restoring)
    }

    /// The moment of the horizontal force, for [`Wall::plan`]. Apart from
    /// [`Self::vertical_load`], so that [`Plan::overturning`] sees both sides of an inclined
    /// push.
    pub fn horizontal_load(&self) -> Load {
        load(0.0, -self.overturning)
    }
}

/// Load on the base with a moment `my` about the tip of the toe.
fn load(n: Real, my: Real) -> Load {
    Load {
        n,
        mx: 0.0,
        my,
        about: [0.0, 0.0],
    }
}

/// Sum of factored actions on the base.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseTotal {
    /// Vertical force and moment about the tip of the toe, for [`Wall::plan`].
    pub load: Load,
    /// Horizontal force, N/m, positive toward the toe.
    pub horizontal: Real,
}

/// Adds the actions, each times the factor that the caller gives it.
///
/// # Errors
/// `ENG-E-0008` for a factor or a sum that is not finite.
pub fn combine(actions: &[BaseAction], factor: impl Fn(Action) -> Real) -> EResult<BaseTotal> {
    let (mut n, mut my, mut horizontal) = (0.0, 0.0, 0.0);
    for a in actions {
        let f = finite(factor(a.action), "factor of an action")?;
        n += f * a.vertical;
        my += f * (a.restoring - a.overturning);
        horizontal += f * a.horizontal;
    }
    Ok(BaseTotal {
        load: load(
            finite(n, "vertical force (N/m)")?,
            finite(my, "moment on the base (N·m/m)")?,
        ),
        horizontal: finite(horizontal, "horizontal force (N/m)")?,
    })
}

/// Forces of one action in a section of the stem. See the module doc for the signs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StemAction {
    /// Which one.
    pub action: Action,
    /// Compression, N/m.
    pub axial: Real,
    /// Shear, N/m, positive when what is above is pushed toward the toe.
    pub shear: Real,
    /// Moment about the middle of the thickness, N·m/m.
    pub moment: Real,
}

/// Cantilever part of the base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slab {
    /// In front of the stem.
    Toe,
    /// Behind the stem.
    Heel,
}

/// Force and moment of one action in a section of the toe or the heel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlabAction {
    /// Which one.
    pub action: Action,
    /// Upward force on the part beyond the section and its moment there, N/m and N·m/m.
    pub load: CutLoad,
}

impl Wall {
    /// Width of the base, m.
    pub fn width(&self) -> Real {
        self.back() + self.heel
    }

    /// `x` of the back face of the stem at its foot, m.
    fn back(&self) -> Real {
        if let Some(course) = self.courses.first() {
            return self.toe + course.width;
        }
        self.toe + self.stem.front_batter + self.stem.top + self.stem.back_batter
    }

    /// The base for [`crate::footing`]: `width × 1 m`, with the origin at the tip of the toe.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for sizes that are not
    /// positive, negative lengths of toe, heel or batters, or a key outside the base.
    pub fn plan(&self) -> EResult<Plan> {
        self.check()?;
        let b = self.width();
        Plan::rectangle(b, 1.0, [b / 2.0, 0.0], 0.0)
    }

    /// Height of the virtual plane from the underside of the base to the surface, m: the depth
    /// that the pressures on it must reach.
    ///
    /// # Errors
    /// Those of [`Self::plan`], and `ENG-E-0010` for a fill higher than the stem or a slope
    /// outside `[0, π/2)`.
    pub fn plane_height(&self, fill: &Fill) -> EResult<Real> {
        self.check()?;
        self.check_height(fill.height, "fill")?;
        if not_negative(fill.slope, "slope of the fill (rad)")? >= FRAC_PI_2 {
            return Err(invalid(
                "Retaining wall: the slope of the fill must be in [0, π/2); give it in radians.",
            ));
        }
        let run = self.width() - self.back_at(fill.height);
        finite(
            self.base_thickness + fill.height + run * math::tan(fill.slope),
            "height of the virtual plane (m)",
        )
    }

    /// Each action on the base: concrete, soil above the heel, and then those present among soil
    /// above the toe, surcharge, uplift, pushes on the virtual plane, inertias, load on the top,
    /// and ties.
    ///
    /// # Errors
    /// Those of [`Self::plane_height`], of the ground and of each [`Thrust`], and `ENG-E-0010`
    /// for layers that do not reach the base, a cover higher than the stem, negative water
    /// pressure or inertia, or an inclination outside `(−π/2, π/2)`.
    pub fn base_actions(&self, loading: &Loading) -> EResult<Vec<BaseAction>> {
        let depth = self.plane_height(&loading.fill)?;
        let weights = self.weights(loading)?;
        let mut actions: Vec<BaseAction> = weights
            .iter()
            .map(|(action, w)| weight_action(*action, w))
            .collect();
        if let Some(uplift) = self.uplift(loading, 0.0, self.width())? {
            actions.push(BaseAction {
                action: Action::Uplift,
                vertical: -uplift.force,
                restoring: -uplift.moment,
                horizontal: 0.0,
                overturning: 0.0,
            });
        }
        for push in loading.plane {
            let (cut, sin, cos) = push.at(depth)?;
            let vertical = cut.force * sin;
            actions.push(BaseAction {
                action: Action::Push(push.cause),
                vertical,
                restoring: vertical * self.width(),
                horizontal: cut.force * cos,
                overturning: cut.moment * cos,
            });
        }
        let kh = inertia(loading)?;
        if kh > 0.0 {
            for (action, w) in &weights {
                let action = match action {
                    Action::Concrete => Action::ConcreteInertia,
                    Action::HeelSoil => Action::SoilInertia,
                    _ => continue,
                };
                actions.push(BaseAction {
                    action,
                    vertical: 0.0,
                    restoring: 0.0,
                    horizontal: kh * w.size,
                    overturning: kh * w.y,
                });
            }
        }
        if let Some((force, x)) = self.top_load(loading)? {
            actions.push(BaseAction {
                action: Action::TopLoad,
                vertical: force,
                restoring: force * x,
                horizontal: 0.0,
                overturning: 0.0,
            });
        }
        for tie in loading.ties {
            let (down, along, x) = self.tie(tie)?;
            actions.push(BaseAction {
                action: Action::Tie,
                vertical: down,
                restoring: down * x,
                horizontal: -along,
                overturning: -along * (self.base_thickness + tie.height),
            });
        }
        for a in &actions {
            for v in [a.vertical, a.restoring, a.horizontal, a.overturning] {
                finite(v, "action on the base")?;
            }
        }
        Ok(actions)
    }

    /// Each action in the section of the stem at a depth below its top, m, up to its height:
    /// concrete, then the pushes on the stem in order, the inertia of the concrete, the load on
    /// the top, and the ties above the section.
    ///
    /// In a stem of courses the pushes act on the vertical plane through the back of the section,
    /// and the soil and the surcharge on the steps above it come after the concrete.
    ///
    /// # Errors
    /// Those of [`Self::base_actions`] that concern the stem, and `ENG-E-0010` for a depth
    /// outside the stem.
    pub fn stem_actions(&self, loading: &Loading, depth: Real) -> EResult<Vec<StemAction>> {
        self.check()?;
        self.check_height(loading.fill.height, "fill")?;
        let stem = &self.stem;
        if not_negative(depth, "depth of the section of the stem (m)")? > stem.height {
            return Err(invalid(
                "Retaining wall: the section is below the foot of the stem.",
            ));
        }
        let height = stem.height - depth;
        let cut_y = self.base_thickness + height;
        let [front, back] = self.section_at(height);
        let middle = (front + back) / 2.0;
        let above = weigh(&self.stem_bodies(), Some([-cut_y, 0.0, 1.0]));
        let weight = |action, w: &Area| StemAction {
            action,
            axial: w.size,
            shear: 0.0,
            moment: middle * w.size - w.x,
        };
        let mut actions = vec![weight(Action::Concrete, &above)];
        let mut soil = Area::default();
        if !self.courses.is_empty() {
            soil = weigh(&self.fill_bodies(&loading.fill)?, Some([back, -1.0, 0.0]));
            if soil.size > 0.0 {
                actions.push(weight(Action::HeelSoil, &soil));
            }
            let from = self.back_at(loading.fill.height);
            let force = loading.fill.ground.surcharge * (back - from);
            if force > 0.0 {
                let w = Area {
                    size: force,
                    x: force * (back + from) / 2.0,
                    y: 0.0,
                };
                actions.push(weight(Action::SurchargeWeight, &w));
            }
        }
        let buried = loading.fill.height - height;
        for push in loading.stem {
            let (mut cut, sin, cos) = push.at(buried.max(0.0))?;
            if buried < 0.0 {
                cut = Cut::ZERO;
            }
            // The vertical part acts on the back face, which recedes with the height.
            let arm = cut.force * (back - middle) - cut.moment * stem.back_batter / stem.height;
            actions.push(StemAction {
                action: Action::Push(push.cause),
                axial: cut.force * sin,
                shear: cut.force * cos,
                moment: cut.moment * cos - arm * sin,
            });
        }
        let kh = inertia(loading)?;
        if kh > 0.0 {
            actions.push(StemAction {
                action: Action::ConcreteInertia,
                axial: 0.0,
                shear: kh * above.size,
                moment: kh * (above.y - cut_y * above.size),
            });
            if soil.size > 0.0 {
                actions.push(StemAction {
                    action: Action::SoilInertia,
                    axial: 0.0,
                    shear: kh * soil.size,
                    moment: kh * (soil.y - cut_y * soil.size),
                });
            }
        }
        if let Some((force, x)) = self.top_load(loading)? {
            actions.push(StemAction {
                action: Action::TopLoad,
                axial: force,
                shear: 0.0,
                moment: (middle - x) * force,
            });
        }
        for tie in loading.ties {
            let (down, along, x) = self.tie(tie)?;
            if tie.height > height {
                actions.push(StemAction {
                    action: Action::Tie,
                    axial: down,
                    shear: -along,
                    moment: (middle - x) * down - along * (tie.height - height),
                });
            }
        }
        for a in &actions {
            for v in [a.axial, a.shear, a.moment] {
                finite(v, "force in the stem")?;
            }
        }
        Ok(actions)
    }

    /// Each action on the part of the toe or the heel beyond a section at `from_face`, m, from
    /// the face of the stem: 0 is the face. Weights push down, so they are negative.
    ///
    /// The vertical part of a push on the virtual plane acts at the tip of the heel. Horizontal
    /// forces on the slabs, and the moment they make through their thickness, are not counted.
    ///
    /// # Errors
    /// Those of [`Self::base_actions`], and `ENG-E-0010` for a section outside the slab.
    pub fn slab_actions(
        &self,
        loading: &Loading,
        slab: Slab,
        from_face: Real,
    ) -> EResult<Vec<SlabAction>> {
        let depth = self.plane_height(&loading.fill)?;
        let section = self.section(slab, from_face)?;
        let side = slab.side();
        // Upward force and first moment about x = 0, to the force and moment at the section.
        let about = |up: Real, first: Real| CutLoad {
            force: up,
            moment: side * (first - section * up),
        };
        let beyond = [-side * section, side, 0.0];
        let mut actions = Vec::new();
        for (action, bodies) in self.bodies(loading)? {
            let w = weigh(&bodies, Some(beyond));
            if action == Action::Concrete || w.size > 0.0 {
                actions.push(SlabAction {
                    action,
                    load: about(-w.size, -w.x),
                });
            }
        }
        let (from, to) = match slab {
            Slab::Toe => (0.0, section),
            Slab::Heel => (section, self.width()),
        };
        let q = loading.fill.ground.surcharge;
        if slab == Slab::Heel && q > 0.0 {
            let force = q * (to - from);
            actions.push(SlabAction {
                action: Action::SurchargeWeight,
                load: about(-force, -force * (from + to) / 2.0),
            });
        }
        if let Some(uplift) = self.uplift(loading, from, to)? {
            actions.push(SlabAction {
                action: Action::Uplift,
                load: about(uplift.force, uplift.moment),
            });
        }
        if slab == Slab::Heel {
            for push in loading.plane {
                let (cut, sin, _) = push.at(depth)?;
                let down = cut.force * sin;
                actions.push(SlabAction {
                    action: Action::Push(push.cause),
                    load: about(-down, -down * self.width()),
                });
            }
        }
        for a in &actions {
            finite(a.load.force, "force on the slab (N/m)")?;
            finite(a.load.moment, "moment on the slab (N·m/m)")?;
        }
        Ok(actions)
    }

    /// Moment in a section of the toe or the heel of a moment `from_key`, N·m/m, that
    /// [`Passive::on_key`] gives at the root of the key. A key counts whole in the part that has
    /// its middle.
    ///
    /// On the base, the same moment tips the wall over its toe.
    ///
    /// # Errors
    /// Those of [`Self::plan`], and `ENG-E-0010` for a section outside the slab.
    pub fn slab_key_moment(&self, slab: Slab, from_face: Real, from_key: Real) -> EResult<Real> {
        self.check()?;
        let section = self.section(slab, from_face)?;
        let side = slab.side();
        let beyond = self
            .key
            .is_some_and(|k| side * (k.from_toe + k.width / 2.0 - section) > 0.0);
        Ok(if beyond { side * from_key } else { 0.0 })
    }

    /// Thickness of the stem at a height above the base, m.
    pub fn stem_thickness(&self, height: Real) -> Real {
        let [front, back] = self.section_at(height);
        back - front
    }

    /// Distance from the front face of the stem to the back of a counterfort at a height above
    /// the base, m; that of the stem alone without them.
    pub fn counterfort_depth(&self, height: Real) -> Real {
        let behind = self.counterforts.map_or(0.0, |c| {
            c.length + (c.top - c.length) * (height / self.stem.height)
        });
        self.stem_thickness(height) + behind
    }

    /// Contact pressure on the same part, from the plane that [`Plan::contact`] gives for the
    /// factored actions. Its sum with the factored [`Self::slab_actions`] is the design force.
    ///
    /// # Errors
    /// Those of [`Self::plan`] and [`Plan::cut`], and `ENG-E-0010` for a section outside the
    /// slab.
    pub fn slab_contact(&self, plane: Plane, slab: Slab, from_face: Real) -> EResult<CutLoad> {
        let plan = self.plan()?;
        let section = self.section(slab, from_face)?;
        // The left of the direction is the part beyond the section.
        plan.cut(
            plane,
            Line {
                point: [section, 0.0],
                direction: [0.0, -slab.side()],
            },
        )
    }

    /// `x` of a section of a slab.
    fn section(&self, slab: Slab, from_face: Real) -> EResult<Real> {
        let (face, length) = match slab {
            Slab::Toe => (self.toe, self.toe),
            Slab::Heel => (self.back(), self.heel),
        };
        if not_negative(from_face, "distance from the face of the stem (m)")? > length {
            return Err(invalid(format!(
                "Retaining wall: the section is beyond the tip of the slab, {length} m long."
            )));
        }
        Ok(face + slab.side() * from_face)
    }

    fn check(&self) -> EResult<()> {
        let stem = &self.stem;
        not_negative(self.toe, "length of the toe (m)")?;
        not_negative(self.heel, "length of the heel (m)")?;
        not_negative(self.base_thickness, "thickness of the base (m)")?;
        positive(stem.height, "height of the stem (m)")?;
        positive(stem.top, "thickness of the top of the stem (m)")?;
        not_negative(stem.front_batter, "batter of the front face (m)")?;
        not_negative(stem.back_batter, "batter of the back face (m)")?;
        positive(self.unit_weight, "unit weight of the concrete (N/m³)")?;
        if let Some(key) = self.key {
            let near = not_negative(key.from_toe, "distance to the key (m)")?;
            let width = positive(key.width, "width of the key (m)")?;
            positive(key.depth, "depth of the key (m)")?;
            if near + width > self.width() * (1.0 + DEPTH_TOLERANCE) {
                return Err(invalid("Retaining wall: the key goes beyond the heel."));
            }
        }
        courses::check(self)?;
        if let Some(c) = self.counterforts {
            positive(c.spacing, "spacing of the counterforts (m)")?;
            positive(c.thickness, "thickness of a counterfort (m)")?;
            positive(c.length, "length of a counterfort (m)")?;
            not_negative(c.top, "length of the top of a counterfort (m)")?;
            if c.thickness >= c.spacing
                || c.length > self.heel * (1.0 + DEPTH_TOLERANCE)
                || c.top > c.length
            {
                return Err(invalid(
                    "Retaining wall: the counterforts must be thinner than their spacing, end on \
                     the heel, and narrow upward.",
                ));
            }
        }
        Ok(())
    }

    /// Force down of the load on the top and its `x`.
    fn top_load(&self, loading: &Loading) -> EResult<Option<(Real, Real)>> {
        let Some(top) = loading.top else {
            return Ok(None);
        };
        finite(top.force, "load on the top of the stem (N/m)")?;
        let half = self.stem_thickness(self.stem.height) / 2.0;
        if finite(top.eccentricity, "eccentricity of the load on the top (m)")?.abs() > half {
            return Err(invalid(
                "Retaining wall: the load on the top must be over the stem.",
            ));
        }
        let middle = self.back_at(self.stem.height) - half;
        Ok(Some((top.force, middle - top.eccentricity)))
    }

    /// Forces down and toward the heel of a tie, and the `x` of its head.
    fn tie(&self, tie: &Tie) -> EResult<(Real, Real, Real)> {
        self.check_height(tie.height, "head of a tie")?;
        not_negative(tie.force, "force of a tie (N/m)")?;
        if finite(tie.inclination, "inclination of a tie (rad)")?.abs() >= FRAC_PI_2 {
            return Err(invalid(
                "Retaining wall: the inclination of a tie must be in (−π/2, π/2); give it in \
                 radians.",
            ));
        }
        let (sin, cos) = math::sin_cos(tie.inclination);
        Ok((tie.force * sin, tie.force * cos, self.front_at(tie.height)))
    }

    fn check_height(&self, height: Real, name: &str) -> EResult<()> {
        if not_negative(height, "height of the soil above the base (m)")? > self.stem.height {
            return Err(invalid(format!(
                "Retaining wall: the {name} must not be higher than the stem."
            )));
        }
        Ok(())
    }

    /// `x` of the front face at a height above the base.
    fn front_at(&self, height: Real) -> Real {
        if let Some([front, _]) = self.course_under(height) {
            return front;
        }
        self.toe + self.stem.front_batter * (height / self.stem.height)
    }

    /// `x` of the back face at a height above the base.
    fn back_at(&self, height: Real) -> Real {
        if let Some([_, back]) = self.course_under(height) {
            return back;
        }
        self.back() - self.stem.back_batter * (height / self.stem.height)
    }

    fn concrete(&self, shape: Vec<Point>) -> Body {
        Body {
            shape,
            unit_weight: self.unit_weight,
        }
    }

    /// `x` of both faces of the section at a height above the base: in a joint between two
    /// courses, that of the upper one.
    fn section_at(&self, height: Real) -> [Real; 2] {
        self.course_over(height)
            .unwrap_or_else(|| [self.front_at(height), self.back_at(height)])
    }

    fn stem_bodies(&self) -> Vec<Body> {
        if !self.courses.is_empty() {
            return self.course_bodies();
        }
        let (h, y) = (self.stem.height, self.base_thickness);
        vec![self.concrete(vec![
            [self.front_at(0.0), y],
            [self.back_at(0.0), y],
            [self.back_at(h), y + h],
            [self.front_at(h), y + h],
        ])]
    }

    /// The bodies of each action that is their weight.
    fn bodies(&self, loading: &Loading) -> EResult<Vec<(Action, Vec<Body>)>> {
        let (b, t) = (self.width(), self.base_thickness);
        let mut concrete = vec![self.concrete(rectangle(0.0, b, 0.0, t))];
        concrete.extend(self.stem_bodies());
        if let Some((shape, share)) = self.counterfort_shape() {
            concrete.push(Body {
                shape,
                unit_weight: share * self.unit_weight,
            });
        }
        if let Some(k) = self.key {
            let shape = rectangle(k.from_toe, k.from_toe + k.width, -k.depth, 0.0);
            concrete.push(self.concrete(shape));
        }
        let mut bodies = vec![
            (Action::Concrete, concrete),
            (Action::HeelSoil, self.fill_bodies(&loading.fill)?),
        ];
        if let Some(cover) = loading.cover {
            self.check_height(cover.height, "soil above the toe")?;
            let surface = t + cover.height;
            let whole = [
                [0.0, t],
                [self.toe, t],
                [self.front_at(cover.height), surface],
                [0.0, surface],
            ];
            reaches(cover.ground, cover.height, "above the toe")?;
            let shapes = self
                .steps_in_front(cover.height)
                .unwrap_or_else(|| vec![whole.to_vec()]);
            let layers = shapes
                .iter()
                .flat_map(|shape| layered(shape, cover.ground, surface, surface, 0.0));
            bodies.push((Action::ToeSoil, layers.collect()));
        }
        Ok(bodies)
    }

    /// The fill above the heel and the back batter, cut by layers and by the water table.
    fn fill_bodies(&self, fill: &Fill) -> EResult<Vec<Body>> {
        let surface = self.plane_height(fill)?;
        let (b, t) = (self.width(), self.base_thickness);
        reaches(fill.ground, surface - t, "at the virtual plane")?;
        let whole = [
            [self.back(), t],
            [b, t],
            [b, surface],
            [self.back_at(fill.height), t + fill.height],
        ];
        let tan = math::tan(fill.slope);
        let origin = surface - tan * b;
        let shapes = self
            .steps_behind(surface)
            .unwrap_or_else(|| vec![whole.to_vec()]);
        let mut bodies: Vec<Body> = shapes
            .iter()
            .flat_map(|shape| layered(shape, fill.ground, surface, origin, tan))
            .collect();
        // The counterforts take the place of soil.
        if let Some((shape, share)) = self.counterfort_shape() {
            let taken = layered(&shape, fill.ground, surface, origin, tan);
            bodies.extend(taken.into_iter().map(|body| Body {
                unit_weight: -share * body.unit_weight,
                ..body
            }));
        }
        Ok(bodies)
    }

    /// Side of a counterfort, and the part of the length of the wall that they take.
    fn counterfort_shape(&self) -> Option<(Vec<Point>, Real)> {
        let c = self.counterforts?;
        let (h, y) = (self.stem.height, self.base_thickness);
        let (foot, head) = (self.back(), self.back_at(h));
        let shape = vec![
            [foot, y],
            [foot + c.length, y],
            [head + c.top, y + h],
            [head, y + h],
        ];
        Some((shape, c.thickness / c.spacing))
    }

    /// Weights with their first moments, the surcharge included.
    fn weights(&self, loading: &Loading) -> EResult<Vec<(Action, Area)>> {
        let mut weights = Vec::new();
        for (action, bodies) in self.bodies(loading)? {
            weights.push((action, weigh(&bodies, None)));
        }
        let q = loading.fill.ground.surcharge;
        if q > 0.0 {
            let (from, to) = (self.back_at(loading.fill.height), self.width());
            let size = q * (to - from);
            weights.push((
                Action::SurchargeWeight,
                Area {
                    size,
                    x: size * (from + to) / 2.0,
                    y: 0.0,
                },
            ));
        }
        Ok(weights)
    }

    /// Upward force of the water between two `x`, and its moment about the tip of the toe.
    fn uplift(&self, loading: &Loading, from: Real, to: Real) -> EResult<Option<Cut>> {
        let Some([toe, heel]) = loading.uplift else {
            return Ok(None);
        };
        not_negative(toe, "water pressure under the toe (Pa)")?;
        not_negative(heel, "water pressure under the heel (Pa)")?;
        let at = |x: Real| toe + (heel - toe) * (x / self.width());
        let (p, q, length) = (at(from), at(to), to - from);
        let force = (p + q) / 2.0 * length;
        Ok(Some(Cut {
            force,
            moment: force * from + (p + 2.0 * q) / 6.0 * length * length,
        }))
    }
}

impl Slab {
    /// Direction along x from the stem to the tip.
    fn side(self) -> Real {
        match self {
            Self::Toe => -1.0,
            Self::Heel => 1.0,
        }
    }
}

impl Push<'_> {
    /// What acts above a depth, with the sine and cosine of the inclination.
    fn at(&self, depth: Real) -> EResult<(Cut, Real, Real)> {
        if finite(self.inclination, "inclination of a push (rad)")?.abs() >= FRAC_PI_2 {
            return Err(invalid(
                "Retaining wall: the inclination of a push must be in (−π/2, π/2); give it in \
                 radians.",
            ));
        }
        let (sin, cos) = math::sin_cos(self.inclination);
        Ok((self.thrust.above(depth)?, sin, cos))
    }
}

/// Checks that the layers of a ground reach the base, `needed` below the surface.
fn reaches(ground: &Ground, needed: Real, place: &str) -> EResult<()> {
    let thickness = ground.check()?;
    if thickness < needed * (1.0 - DEPTH_TOLERANCE) {
        return Err(invalid(format!(
            "Retaining wall: the layers are {thickness} m thick and the soil {place} is {needed} m \
             high; extend them."
        )));
    }
    Ok(())
}

/// A convex shape of soil cut by the layers of a ground and by its water table, whose depth
/// starts at the level `surface`. The surface of the soil is `origin + tan·x`.
fn layered(whole: &[Point], ground: &Ground, surface: Real, origin: Real, tan: Real) -> Vec<Body> {
    // Without water, any level below the soil.
    let table = ground.water.map_or(-1.0, |w| surface - w.depth);
    let mut bodies = Vec::new();
    let mut top = 0.0;
    for layer in &ground.layers {
        let bottom = top + layer.thickness;
        let part = clip(whole, [origin - top, tan, -1.0]);
        let part = clip(&part, [bottom - origin, -tan, 1.0]);
        bodies.push(Body {
            shape: clip(&part, [-table, 0.0, 1.0]),
            unit_weight: layer.unit_weight,
        });
        bodies.push(Body {
            shape: clip(&part, [table, 0.0, -1.0]),
            unit_weight: layer.saturated_unit_weight,
        });
        top = bottom;
    }
    bodies
}

fn inertia(loading: &Loading) -> EResult<Real> {
    not_negative(loading.inertia, "seismic coefficient of the inertia")
}

fn weight_action(action: Action, w: &Area) -> BaseAction {
    BaseAction {
        action,
        vertical: w.size,
        restoring: w.x,
        horizontal: 0.0,
        overturning: 0.0,
    }
}

fn rectangle(x0: Real, x1: Real, y0: Real, y1: Real) -> Vec<Point> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}
