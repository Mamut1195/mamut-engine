//! Strength of a steel member with the [`Rules`] of the caller.
//!
//! [`SectionStrength`] is what does not depend on the lengths, once per profile. With the
//! [`Critical`] loads of a stretch it gives its [`Strengths`].
use super::critical::Critical;
use super::effective::{effective_section, pressing, EffectiveWidth};
use super::lateral::LateralBuckling;
use super::plastic::PlasticSection;
use super::plate::{Edge, PlateField, PlateStress};
use super::profile::Profile;
use super::properties::{stresses, Elasticity, Properties};
use super::rules::{EffectiveRule, Lateral, Rules};
use super::strength::{member_strength, Compactness, MemberStrength};
use crate::{invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Shear stress below this part of the mean one is what rounding leaves.
const ROUNDING: Real = 1e-6;

/// Profile and steel of a member.
#[derive(Clone, Copy, Debug)]
pub struct Bar<'a> {
    /// Its shape.
    pub profile: &'a Profile,
    /// Those of the profile, or of a table.
    pub properties: Properties,
    /// Areas for the shear along y and z, m²; `None` takes the plastic ones of the shape.
    pub shear_areas: Option<[Real; 2]>,
    /// Width of each wall of [`Profile::flats`] for the limits, m; empty takes the flat ones.
    pub wall_widths: &'a [Real],
    /// Moduli.
    pub material: Elasticity,
    /// Yield stress, Pa.
    pub yield_stress: Real,
    /// Ultimate stress, Pa, for the net area.
    pub ultimate_stress: Option<Real>,
}

/// What the walls let a section reach in bending.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum WallState {
    /// Its plastic moment.
    Plastic,
    /// A moment between the plastic and the elastic one.
    Partial,
    /// The elastic moment, or the share of it that the rules leave.
    Elastic,
    /// That of its effective section.
    Effective,
    /// Nothing: a wall is slender and the rules give no effective width.
    Slender,
}

/// Strength of a section and of the member before it buckles.
#[derive(Clone, Debug)]
pub struct SectionStrength<'a> {
    pub(super) bar: Bar<'a>,
    pub(super) rules: &'a Rules,
    /// Moment of the section without factors: about each axis, positive and negative.
    pub(super) base: [[(Real, WallState); 2]; 2],
    /// Area that works in uniform compression at the yield stress, m², and what its centroid
    /// moves along the principal axes, m. `None` if a wall is slender without a rule for it.
    pub(super) pressed: Option<(Real, [Real; 2])>,
    /// Shears with their factors, along y and z, and torsion.
    pub(super) shear: [Option<MemberStrength>; 3],
    pub(super) surface: Option<Surface>,
}

/// Plastic surface for the check of a section.
#[derive(Clone, Debug)]
pub(super) struct Surface {
    pub(super) section: PlasticSection,
    /// Whether the walls also let it be plastic in uniform compression.
    pub(super) pressed: bool,
    /// Strengths to each force alone: axial, moments, shears, and torsion.
    pub(super) alone: [Real; 6],
}

/// Strengths of a stretch, with their factors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strengths {
    /// Tension, N.
    pub tension: Real,
    /// Least of the compressions, N; `None` if a wall is slender without a rule for it.
    pub compression: Option<MemberStrength>,
    /// Which of [`Critical::axial`] gives it.
    pub mode: usize,
    /// Moment about the strong axis, N·m, positive and negative; `None` as `compression`.
    pub strong: [Option<MemberStrength>; 2],
    /// Moment about the weak axis.
    pub weak: [Option<Real>; 2],
    /// Shear along y and z, N, and torsion, N·m; `None` where no wall carries it.
    pub shear: [Option<MemberStrength>; 3],
    /// The loads that buckle the stretch.
    pub critical: Critical,
}

/// Ratio of the stress of the less compressed end of a flat to that of the other. `None` without
/// compression.
fn compressed(ends: [Real; 2]) -> Option<Real> {
    let largest = ends[0].max(ends[1]);
    (largest > 0.0).then(|| ends[0].min(ends[1]) / largest)
}

impl EffectiveRule {
    fn width(&self) -> EffectiveWidth<'_> {
        EffectiveWidth {
            curve: &self.internal,
            outstand: &self.outstand,
            near_share: self.near_share,
        }
    }
}

impl<'a> SectionStrength<'a> {
    /// What the walls, the steel, and the rules let a section reach.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or a limit that the rules lack, and
    /// those of [`effective_section`].
    pub fn new(bar: Bar<'a>, rules: &'a Rules) -> EResult<Self> {
        rules.check()?;
        bar.properties.checked()?;
        let fy = positive(bar.yield_stress, "yield stress (Pa)")?;
        for value in bar.shear_areas.iter().flatten().chain(bar.wall_widths) {
            positive(*value, "shear area or wall width")?;
        }
        let flats = bar.profile.flats();
        if !bar.wall_widths.is_empty() && bar.wall_widths.len() != flats.len() {
            return Err(invalid(format!(
                "The profile has {} flat walls and wall_widths gives {}.",
                flats.len(),
                bar.wall_widths.len()
            )));
        }
        let mut found = Self {
            bar,
            rules,
            base: [[(0.0, WallState::Plastic); 2]; 2],
            pressed: None,
            shear: [None; 3],
            surface: None,
        };
        for axis in 0..2 {
            for side in 0..2 {
                found.base[axis][side] = found.bending(axis, side)?;
            }
        }
        found.pressed = found.compression_area(fy)?;
        found.shear = found.shears()?;
        found.surface = found.surface()?;
        Ok(found)
    }

    /// What the walls let the section reach about the strong and the weak axis, the worst of
    /// both signs.
    pub fn states(&self) -> [WallState; 2] {
        self.base.map(|[a, b]| a.1.max(b.1))
    }

    /// Whether the member resists no less with a larger moment to buckle it, as with any
    /// reasonable curve.
    pub fn resists_with_moment(&self) -> bool {
        match &self.rules.bending.lateral {
            Lateral::Curve(curve) => curve.falls(),
            Lateral::Line { .. } => true,
        }
    }

    /// Slenderness of each flat wall for the limits, or of a round tube.
    fn walls(&self) -> Vec<(Option<super::Flat>, Real)> {
        let strain = self.bar.yield_stress / self.bar.material.e;
        if let Some(ratio) = self.bar.profile.round {
            return vec![(None, ratio * strain)];
        }
        let slenderness = |(i, flat): (usize, super::Flat)| {
            let width = self.bar.wall_widths.get(i).copied();
            let width = width.unwrap_or_else(|| flat.width());
            (Some(flat), width / flat.thickness * math::sqrt(strain))
        };
        let flats = self.bar.profile.flats().into_iter().enumerate();
        flats.map(slenderness).collect()
    }

    fn bending(&self, axis: usize, side: usize) -> EResult<(Real, WallState)> {
        let (bar, rule) = (&self.bar, &self.rules.bending);
        let fy = bar.yield_stress;
        let [a, b] = bar.properties.elastic[axis];
        let elastic = positive(a.min(b), "elastic modulus (m³)")? * fy;
        let mut plastic = positive(bar.properties.plastic[axis], "plastic modulus (m³)")? * fy;
        plastic = plastic.max(elastic);
        if let Some(most) = rule.shape_factor {
            plastic = plastic.min(most * elastic);
        }
        let mut turned = [0.0; 2];
        turned[axis] = if side == 0 { 1.0 } else { -1.0 };
        let [my, mz] = bar.properties.moments_of(turned);
        let stress = stresses(&bar.properties.gross, [0.0, my, mz]);
        let (mut least, mut state) = (plastic, WallState::Plastic);
        for (flat, slenderness) in self.walls() {
            let ratio = match &flat {
                // A tube has its largest compression at one point.
                None => Some(-1.0),
                Some(flat) => compressed(flat.ends.map(|q| pressing(-stress(q) * elastic, fy))),
            };
            let Some(ratio) = ratio else { continue };
            let [first, last] = rule.limits.of(flat.as_ref(), ratio)?;
            let compact = Compactness {
                plastic: first,
                elastic: last,
                gradual: rule.gradual,
            };
            let reached = compact.moment(slenderness, plastic, rule.elastic_share * elastic)?;
            let Some(moment) = reached else {
                let Some(rule) = self.rules.effective.as_ref().filter(|_| flat.is_some()) else {
                    return Ok((0.0, WallState::Slender));
                };
                let found = effective_section(
                    bar.profile,
                    &bar.profile.flats(),
                    bar.material,
                    fy,
                    [0.0, my, mz],
                    rule.width(),
                )?;
                return Ok((found.yield_factor.min(elastic), WallState::Effective));
            };
            let own = if slenderness <= first {
                WallState::Plastic
            } else if rule.gradual {
                WallState::Partial
            } else {
                WallState::Elastic
            };
            (least, state) = (least.min(moment), state.max(own));
        }
        Ok((least, state))
    }

    /// Area that works in uniform compression at some stress, and what its centroid moves.
    fn compression_area(&self, stress: Real) -> EResult<Option<(Real, [Real; 2])>> {
        let (bar, p) = (&self.bar, &self.bar.properties);
        let limits = &self.rules.compression.limits;
        let mut whole = true;
        for (flat, slenderness) in self.walls() {
            whole &= slenderness <= limits.of(flat.as_ref())?;
        }
        if whole {
            return Ok(Some((p.gross.area, [0.0; 2])));
        }
        let rule = self.rules.effective.as_ref();
        let Some(rule) = rule.filter(|_| bar.profile.round.is_none()) else {
            return Ok(None);
        };
        let push = [-1.0, 0.0, 0.0];
        let flats = bar.profile.flats();
        let found = effective_section(
            bar.profile,
            &flats,
            bar.material,
            stress,
            push,
            rule.width(),
        )?;
        let own = bar.profile.properties();
        let moved = own.principal_position(found.properties.centroid);
        // A table can give another area than the shape.
        let area = found.properties.area * p.gross.area / own.gross.area;
        Ok(Some((area, moved)))
    }

    fn shears(&self) -> EResult<[Option<MemberStrength>; 3]> {
        let (bar, rule) = (&self.bar, &self.rules.shear);
        let plastic = PlasticSection::new(bar.profile, bar.yield_stress)?;
        let mut found = [None; 3];
        for (k, direction) in [[1.0, 0.0], [0.0, 1.0]].into_iter().enumerate() {
            let Some(stress) = plastic.shear_stresses(direction)? else {
                continue;
            };
            let yielding = match bar.shear_areas {
                Some(areas) => areas[k] * bar.yield_stress / math::sqrt(3.0),
                None => plastic.shear_strength(direction)?,
            };
            // Shear that buckles the first wall.
            let mut critical: Option<Real> = None;
            let line = &bar.profile.line;
            let plates = line.walls.iter().filter(|w| w.flat.is_some());
            let mut known: [Option<Real>; 2] = [None; 2];
            for (wall, flat) in plates.zip(bar.profile.flats()) {
                let stress = stress[wall.plate].abs();
                if stress <= ROUNDING / bar.properties.gross.area || flat.held == [false; 2] {
                    continue;
                }
                let kind = usize::from(flat.held == [true; 2]);
                let slender = flat.thickness / flat.width();
                // Of a wall as thick as wide, over which it goes with the square.
                let unit = match known[kind] {
                    Some(unit) => unit,
                    None => {
                        let field = PlateField {
                            width: flat.width(),
                            thickness: flat.thickness,
                            edges: flat.held.map(|h| if h { Edge::Simple } else { Edge::Free }),
                        };
                        let load = PlateStress {
                            edges: [0.0; 2],
                            shear: 1.0,
                        };
                        let factor = field.buckling(bar.material, load, None)?;
                        factor.map_or(Real::INFINITY, |f| f.factor) / (slender * slender)
                    }
                };
                known[kind] = Some(unit);
                let force = unit * slender * slender / stress;
                critical = Some(critical.map_or(force, |c| c.min(force)));
            }
            let critical = critical.filter(|v| v.is_finite());
            found[k] = Some(strength(yielding, critical, |critical| {
                member_strength(yielding, critical, &rule.curve, rule.safety)
            })?);
        }
        let torsion = plastic.torsion_strength();
        found[2] = Some(MemberStrength {
            slenderness: 0.0,
            reduction: 1.0,
            strength: torsion * rule.safety.yield_stress * rule.safety.strength,
        });
        Ok(found)
    }

    fn surface(&self) -> EResult<Option<Surface>> {
        let Some(factor) = self.rules.section else {
            return Ok(None);
        };
        if self.states() != [WallState::Plastic; 2] {
            return Ok(None);
        }
        let bar = &self.bar;
        let section = PlasticSection::new(bar.profile, factor * bar.yield_stress)?;
        let mut pressed = true;
        for (flat, slenderness) in self.walls() {
            pressed &= slenderness <= self.rules.bending.limits.of(flat.as_ref(), 1.0)?[0];
        }
        let moment = |turned: [Real; 2]| {
            let [my, mz] = bar.properties.moments_of(turned);
            section.load_factor([0.0, my, mz])
        };
        let shear = |direction| section.shear_strength(direction);
        let alone = [
            section.axial_strength(),
            moment([1.0, 0.0])?,
            moment([0.0, 1.0])?,
            shear([1.0, 0.0])?,
            shear([0.0, 1.0])?,
            section.torsion_strength(),
        ];
        Ok(Some(Surface {
            section,
            pressed,
            alone,
        }))
    }

    /// Strengths of a stretch with the loads that buckle it. `net_area`, m², is that left by
    /// the holes, for rupture; `None` if there are none.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn strengths(&self, critical: Critical, net_area: Option<Real>) -> EResult<Strengths> {
        let (bar, rules) = (&self.bar, self.rules);
        let (fy, area) = (bar.yield_stress, bar.properties.gross.area);
        let mut tension = rules.tension.yielding * fy * area;
        if let Some(net) = net_area {
            let ultimate = bar
                .ultimate_stress
                .ok_or_else(|| invalid("A net area needs the ultimate stress of its steel."))?;
            let ultimate = positive(ultimate, "ultimate stress (Pa)")?;
            if positive(net, "net area (m²)")? > area {
                return Err(invalid("The net area is larger than the whole one."));
            }
            tension = tension.min(rules.tension.rupture * ultimate * net);
        }
        let mut compression: Option<(MemberStrength, usize)> = None;
        if let Some((pressed, _)) = self.pressed {
            let rule = &rules.compression;
            let at_buckling = rules.effective.as_ref().is_some_and(|e| e.at_buckling);
            let yielding = fy * if at_buckling { area } else { pressed };
            for (mode, critical) in critical.axial.into_iter().enumerate() {
                let found = strength(yielding, critical, |critical| {
                    member_strength(yielding, critical, &rule.curves[mode], rule.safety)
                })?;
                if compression.is_none_or(|(least, _)| found.strength < least.strength) {
                    compression = Some((found, mode));
                }
            }
            if let Some((found, _)) = compression
                .as_mut()
                .filter(|_| at_buckling && pressed < area)
            {
                let works = self.compression_area(found.reduction * fy)?;
                found.strength *= works.map_or(0.0, |w| w.0) / area;
            }
        }
        let mut strong = [None; 2];
        for (side, found) in strong.iter_mut().enumerate() {
            if self.base[0][side].1 != WallState::Slender {
                *found = Some(self.lateral(side, critical)?);
            }
        }
        let weak = self.base[1].map(|(moment, state)| {
            let safety = rules.bending.safety;
            (state != WallState::Slender).then_some(moment * safety.yield_stress * safety.strength)
        });
        Ok(Strengths {
            tension,
            compression: compression.map(|c| c.0),
            mode: compression.map_or(0, |c| c.1),
            strong,
            weak,
            shear: self.shear,
            critical,
        })
    }

    /// Moment about the strong axis with lateral-torsional buckling.
    fn lateral(&self, side: usize, critical: Critical) -> EResult<MemberStrength> {
        let (bar, rule) = (&self.bar, &self.rules.bending);
        let base = self.base[0][side].0;
        let (load, safety) = (critical.moments[side], rule.safety);
        let (plastic_length, elastic_share) = match &rule.lateral {
            Lateral::Curve(curve) => {
                return strength(base, load, |load| {
                    member_strength(base, load, curve, safety)
                });
            }
            Lateral::Line {
                plastic_length,
                elastic_share,
            } => (*plastic_length, *elastic_share),
        };
        strength(base, load, |load| {
            let p = &bar.properties;
            let (fy, stiff) = (bar.yield_stress * safety.yield_stress, safety.stiffness);
            let full = base * safety.yield_stress;
            let [a, b] = p.elastic[0];
            let first = elastic_share * fy * a.min(b);
            let plastic = (fy * p.plastic[0]).max(first);
            let factor = positive(critical.moment_factor, "moment factor")?;
            let load = load * stiff;
            // Length whose uniform moment buckles the member.
            let length = |moment: Real| -> EResult<Real> {
                let (mut low, mut high) = (1e-6, 1e6);
                for _ in 0..100 {
                    let middle = math::sqrt(low * high);
                    let uniform = LateralBuckling::uniform(middle, side == 1);
                    if stiff * uniform.critical_moment(bar.material, p)? > moment {
                        low = middle;
                    } else {
                        high = middle;
                    }
                }
                Ok(high)
            };
            let radius = math::sqrt(p.gross.principal[1] / p.gross.area);
            let short = plastic_length * radius * math::sqrt(stiff * bar.material.e / fy);
            let (own, long) = (length(load / factor)?, length(first)?);
            let reached = if own <= short {
                full
            } else if own < long {
                let share = (own - short) / (long - short);
                full.min(factor * (plastic + share * (first - plastic)))
            } else {
                full.min(load)
            };
            Ok(MemberStrength {
                slenderness: math::sqrt(full / load),
                reduction: reached / full,
                strength: safety.strength * reached,
            })
        })
    }
}

/// Strength with some critical load, or that of the section if nothing buckles.
fn strength(
    yielding: Real,
    critical: Option<Real>,
    solve: impl Fn(Real) -> EResult<MemberStrength>,
) -> EResult<MemberStrength> {
    // So far from buckling that no curve reduces it.
    solve(critical.unwrap_or(1e12 * yielding))
}
