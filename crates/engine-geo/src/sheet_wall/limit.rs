//! Depth and forces of a wall at the limit of the ground, without the stiffness of either.
use super::ground::{combine, Conditions, Side, WallGround, WallLayer};
use super::{invalid, not_negative};
use crate::earth_pressure::{Cut, Distribution, PointForce, Segment, Thrust};
use engine_core::math;
use engine_core::{EResult, Real};

/// Depths tried for the toe before the one that balances is refined.
const TRIALS: usize = 400;
const HALVINGS: usize = 100;

/// Wall with the least depth that balances it, per metre of wall.
#[derive(Clone, Debug, PartialEq)]
pub struct LimitWall {
    /// Depth of the toe, m, from the top of the retained ground.
    pub toe: Real,
    /// Force of the support on the wall, N/m, toward the retained ground, at its depth.
    pub support: Option<PointForce>,
    /// Force at the toe that stands for the ground under it, N/m, positive toward the
    /// excavation; zero in the methods without it.
    pub toe_force: Real,
    /// Net pressure on the wall, Pa, positive toward the excavation.
    pub pressure: Distribution,
}

/// Forces in a section of the wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallSection {
    /// Its depth, m.
    pub depth: Real,
    /// Shear force, N/m: sum of the forces above, positive toward the excavation.
    pub shear: Real,
    /// Bending moment, N·m/m, of the forces above; positive with tension on the retained side.
    pub moment: Real,
}

impl LimitWall {
    /// Forces at a depth, m; those just below a support at that depth.
    ///
    /// # Errors
    /// `ENG-E-0010` for a depth that is not in the wall.
    pub fn section(&self, depth: Real) -> EResult<WallSection> {
        let mut cut = self.pressure.above(depth)?;
        if let Some(support) = self.support {
            let s = support.above(depth)?;
            cut.force -= s.force;
            cut.moment -= s.moment;
        }
        Ok(WallSection {
            depth,
            shear: cut.force,
            moment: cut.moment,
        })
    }

    /// Section with the largest bending moment, of either sign. It is exact: the moment is
    /// largest where the shear is zero, or at the support.
    ///
    /// # Errors
    /// `ENG-E-0008` if the forces overflow.
    pub fn largest_moment(&self) -> EResult<WallSection> {
        let mut best = self.section(0.0)?;
        for (top, bottom, at_top, slope) in self.pieces() {
            let start = self.section(top)?;
            // Zeros of V + p·t + p'·t²/2.
            let zeros = quadratic(slope / 2.0, at_top, start.shear);
            for t in [Some(bottom - top), zeros[0], zeros[1]]
                .into_iter()
                .flatten()
            {
                if t > 0.0 && top + t <= bottom {
                    let section = self.section(top + t)?;
                    if section.moment.abs() > best.moment.abs() {
                        best = section;
                    }
                }
            }
        }
        Ok(best)
    }

    /// Section with the largest shear force, of either sign.
    ///
    /// # Errors
    /// `ENG-E-0008` if the forces overflow.
    pub fn largest_shear(&self) -> EResult<WallSection> {
        let mut best = self.section(0.0)?;
        for (top, bottom, at_top, slope) in self.pieces() {
            // Just above the support, where `section` gives the shear below it.
            let mut above = self.section(bottom)?;
            above.shear += self
                .support
                .filter(|s| s.depth == bottom)
                .map_or(0.0, |s| s.force);
            let zero = Some(top - at_top / slope).filter(|z| *z > top && *z < bottom);
            let sections = [Some(self.section(top)?), Some(above), {
                zero.map(|z| self.section(z)).transpose()?
            }];
            for section in sections.into_iter().flatten() {
                if section.shear.abs() > best.shear.abs() {
                    best = section;
                }
            }
        }
        Ok(best)
    }

    /// Top, bottom, pressure at the top and its slope, cut at the support.
    fn pieces(&self) -> Vec<(Real, Real, Real, Real)> {
        let mut pieces = Vec::new();
        for s in self.pressure.segments() {
            let slope = (s.at_bottom - s.at_top) / (s.bottom - s.top);
            let cut = self.support.map(|p| p.depth);
            let cut = cut.filter(|z| *z > s.top && *z < s.bottom);
            let mut top = s.top;
            for bottom in [cut, Some(s.bottom)].into_iter().flatten() {
                pieces.push((top, bottom, s.at_top + slope * (top - s.top), slope));
                top = bottom;
            }
        }
        pieces
    }
}

/// Real roots of `a·t² + b·t + c`, without cancellation.
fn quadratic(a: Real, b: Real, c: Real) -> [Option<Real>; 2] {
    let root = b * b - 4.0 * a * c;
    if root < 0.0 {
        return [None, None];
    }
    let q = -0.5 * (b + math::sqrt(root).copysign(b));
    [q / a, c / q].map(|t| Some(t).filter(|t| t.is_finite()))
}

/// Net pressure of the active state behind and the passive one in front.
fn driving(ground: &WallGround, toe: Real) -> EResult<Distribution> {
    net(ground, toe, [|l| l.active, |l| l.passive])
}

fn net(
    ground: &WallGround,
    toe: Real,
    [behind, front]: [fn(&WallLayer) -> crate::earth_pressure::Lateral; 2],
) -> EResult<Distribution> {
    let behind = ground.soil(Side::Behind, toe, behind)?;
    let front = ground.soil(Side::Front, toe, front)?;
    let others = Distribution::new(ground.others(toe)?)?;
    let parts = [
        (1.0, Some(&behind)),
        (-1.0, Some(&front)),
        (1.0, Some(&others)),
    ];
    Distribution::new(combine(&parts, toe))
}

/// Shallowest toe where `lack` goes from positive to zero or less. `None` from it is a toe that
/// is too shallow. Errors count as such, and the last one is returned if no toe serves.
fn balance(
    ground: &WallGround,
    from: Real,
    lack: impl Fn(Real) -> EResult<Option<Real>>,
) -> EResult<Real> {
    let depth = ground.depth();
    let mut error = None;
    let mut enough = |toe: Real| match lack(toe) {
        Ok(value) => value.is_some_and(|v| v <= 0.0),
        Err(e) => {
            error = Some(e);
            false
        }
    };
    // The first trials are the closest ones, for a wall that needs little depth.
    let at = |i: usize| {
        let t = i as Real / TRIALS as Real;
        from + (depth - from) * t * t
    };
    let Some(i) = (1..=TRIALS).find(|i| enough(at(*i))) else {
        return Err(error.unwrap_or_else(|| {
            invalid(format!(
                "the wall does not balance with its toe within the {depth} m of ground given; \
                 extend the lowest layer, or the wall needs a support or a stronger soil."
            ))
        }));
    };
    let (mut short, mut long) = (at(i - 1), at(i));
    for _ in 0..HALVINGS {
        let middle = (short + long) / 2.0;
        if middle <= short || middle >= long {
            break;
        }
        if enough(middle) {
            long = middle;
        } else {
            short = middle;
        }
    }
    Ok(long)
}

/// Cantilever wall that turns about a point near its toe, with the complete balance of forces
/// and moments: active pressure behind and passive in front down to a point, and from there a
/// straight line to the passive pressure behind and active in front at the toe.
///
/// The depth has no margin: reduce the passive pressures, or add depth, to have one. The
/// deflections of a cantilever may be large before it fails; see [`StagedWall`](super::StagedWall).
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data out of range, `ENG-E-0010` when no depth within the
/// layers balances the wall, or when the water flowing up lifts the bottom of the excavation.
pub fn cantilever(layers: &[WallLayer], conditions: &Conditions) -> EResult<LimitWall> {
    let ground = WallGround::new(layers, conditions)?;
    let toe = balance(&ground, conditions.excavation, |toe| {
        Ok(turning(&ground, toe)?.map(|t| t.moment))
    })?;
    let turn = turning(&ground, toe)?
        .ok_or_else(|| invalid("the forces of the cantilever wall do not balance."))?;
    let mut segments: Vec<Segment> = Vec::new();
    for s in driving(&ground, toe)?.segments() {
        if s.top < turn.depth {
            let bottom = s.bottom.min(turn.depth);
            let slope = (s.at_bottom - s.at_top) / (s.bottom - s.top);
            segments.push(Segment {
                bottom,
                at_bottom: s.at_top + slope * (bottom - s.top),
                ..*s
            });
        }
    }
    segments.push(Segment {
        top: turn.depth,
        bottom: toe,
        at_top: turn.pressure,
        at_bottom: turn.at_toe,
    });
    Ok(LimitWall {
        toe,
        support: None,
        toe_force: 0.0,
        pressure: Distribution::new(segments)?,
    })
}

/// Lower part of a cantilever whose forces balance.
struct Turning {
    /// Depth where the pressure starts to turn, m, and its value there.
    depth: Real,
    pressure: Real,
    at_toe: Real,
    /// Moment left over at the toe; positive if the wall is too short.
    moment: Real,
}

fn turning(ground: &WallGround, toe: Real) -> EResult<Option<Turning>> {
    let pressure = driving(ground, toe)?;
    let last = |d: &Distribution| d.segments().last().map_or(0.0, |s| s.at_bottom);
    let at_toe = last(&net(ground, toe, [|l| l.passive, |l| l.active])?);
    if pressure.resultant()?.force > 0.0 {
        return Ok(None); // not even with the whole passive pressure in front
    }
    // The pressure at the turn that balances the forces falls below the real one as it goes up.
    let needed = |depth: Real, cut: &Cut| -2.0 * cut.force / (toe - depth) - at_toe;
    let (mut high, mut low) = (0.0, toe);
    for _ in 0..HALVINGS {
        let middle = (high + low) / 2.0;
        if middle <= high || middle >= low {
            break;
        }
        let cut = pressure.above(middle)?;
        let real = super::ground::ends(&pressure, middle, middle)[0];
        if cut.force + (real + at_toe) / 2.0 * (toe - middle) > 0.0 {
            high = middle;
        } else {
            low = middle;
        }
    }
    let height = toe - high;
    if height <= 1e-12 * toe {
        return Ok(None);
    }
    let cut = pressure.above(high)?;
    let turn = needed(high, &cut);
    Ok(Some(Turning {
        depth: high,
        pressure: turn,
        at_toe,
        moment: cut.moment + cut.force * height + (2.0 * turn + at_toe) / 6.0 * height * height,
    }))
}

/// Cantilever wall by the simplified method of Blum: the ground below the point where the wall
/// turns is a single force there.
///
/// `toe` is the depth of that point and `toe_force` the force. The real toe is deeper; the usual
/// addition, a fifth of the depth under the excavation, is for the caller to make.
///
/// # Errors
/// Those of [`cantilever`].
pub fn cantilever_blum(layers: &[WallLayer], conditions: &Conditions) -> EResult<LimitWall> {
    let ground = WallGround::new(layers, conditions)?;
    let toe = balance(&ground, conditions.excavation, |toe| {
        Ok(Some(driving(&ground, toe)?.resultant()?.moment))
    })?;
    let pressure = driving(&ground, toe)?;
    Ok(LimitWall {
        toe,
        support: None,
        toe_force: -pressure.resultant()?.force,
        pressure,
    })
}

/// Wall with one support by the method of the free earth support: the toe moves forward with
/// all its passive pressure in front and does not hold the wall upright.
///
/// It gives the least depth and the largest moment. The support is at `support`, m deep. The
/// depth has no margin. Tilting an anchor changes its force: this is the horizontal one.
///
/// # Errors
/// Those of [`cantilever`], and `ENG-E-0010` for a support that is not above the bottom of the
/// excavation, or so low that the wall turns over it.
pub fn free_earth(
    layers: &[WallLayer],
    conditions: &Conditions,
    support: Real,
) -> EResult<LimitWall> {
    let ground = supported(layers, conditions, support)?;
    let toe = balance(&ground, conditions.excavation, |toe| {
        let all = driving(&ground, toe)?.resultant()?;
        Ok(Some(all.force * (toe - support) - all.moment))
    })?;
    let pressure = driving(&ground, toe)?;
    Ok(LimitWall {
        toe,
        support: Some(PointForce {
            force: pressure.resultant()?.force,
            depth: support,
        }),
        toe_force: 0.0,
        pressure,
    })
}

/// Wall with one support by the method of the fixed earth support, of Blum: it is so deep that
/// its toe does not turn, and the ground there is a single force.
///
/// The toe is the depth where the elastic line of the wall, of constant section, passes through
/// the support with neither deflection, slope nor moment at the toe. As in [`cantilever_blum`],
/// the real toe is deeper than `toe`. It gives a smaller moment and support force than
/// [`free_earth`], which are only real if the wall is flexible and the ground dense.
///
/// # Errors
/// Those of [`free_earth`].
pub fn fixed_earth(
    layers: &[WallLayer],
    conditions: &Conditions,
    support: Real,
) -> EResult<LimitWall> {
    let ground = supported(layers, conditions, support)?;
    let wall = |toe: Real| -> EResult<LimitWall> {
        let pressure = driving(&ground, toe)?;
        let all = pressure.resultant()?;
        let force = all.moment / (toe - support);
        Ok(LimitWall {
            toe,
            support: Some(PointForce {
                force,
                depth: support,
            }),
            toe_force: force - all.force,
            pressure,
        })
    };
    let toe = balance(&ground, conditions.excavation, |toe| {
        // Deflection at the support, with the toe fixed: ∫M·(z − s)·dz. Degree 4 by pieces.
        let wall = wall(toe)?;
        let mut deflection = 0.0;
        for (top, bottom, ..) in wall.pieces() {
            if top < support {
                continue;
            }
            for (x, w) in super::GAUSS {
                let z = (top + bottom + x * (bottom - top)) / 2.0;
                deflection += w * (bottom - top) / 2.0 * wall.section(z)?.moment * (z - support);
            }
        }
        Ok(Some(-deflection))
    })?;
    wall(toe)
}

fn supported<'a>(
    layers: &'a [WallLayer],
    conditions: &'a Conditions,
    support: Real,
) -> EResult<WallGround<'a>> {
    let ground = WallGround::new(layers, conditions)?;
    if not_negative(support, "depth of the support (m)")? >= conditions.excavation {
        return Err(invalid(
            "the support must be above the bottom of the excavation.",
        ));
    }
    let start = driving(&ground, conditions.excavation)?.resultant()?;
    if start.force * (conditions.excavation - support) <= start.moment {
        return Err(invalid(
            "the support is so low that the pressures above it turn the wall over it; raise it, \
             or use a wall on springs.",
        ));
    }
    Ok(ground)
}
