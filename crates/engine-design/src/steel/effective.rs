//! Effective section of a profile with slender walls.
use super::midline::{distance, Plate};
use super::plate::{Edge, PlateField, PlateStress};
use super::profile::{Flat, Profile};
use super::properties::{gross, stresses, Elasticity};
use super::region::{between, dot, minus, Point, Region};
use super::strength::Curve;
use crate::{finite, invalid, positive, section};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};
use std::f64::consts::PI;

/// How much of a slender wall works, and where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectiveWidth<'a> {
    /// Effective over whole compressed width, as a function of `√(stress/critical stress)`.
    pub curve: &'a Curve,
    /// The same for a wall held at one end only.
    pub outstand: &'a Curve,
    /// Share of the effective width of a wall held at both ends that stays next to its most
    /// compressed end, from 0 to 1. The rest stays at the end of the compressed part.
    pub near_share: Real,
}

/// Section without what its walls lose when they buckle.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectiveSection {
    /// Its area, centroid, and second moments.
    pub properties: section::Properties,
    /// Number that multiplies the forces so that the most stressed fiber yields.
    pub yield_factor: Real,
    /// What does not work, as flat plates.
    pub removed: Vec<Plate>,
}

/// Effective section when `[N, My, Mz]`, tension positive, yield its most stressed fiber.
///
/// The forces act at the centroid of the effective section; from that of the whole one, the
/// axial force adds the moment of the distance between both. `flats` are those of
/// [`Profile::flats`], or some of them. The critical stress of each is that of a long plate
/// simply supported where another wall holds it, under its own stresses, unless it brings a
/// coefficient. The result is found by repetition, since what is lost moves the neutral axis.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range or no force, and `ENG-E-0007` if it
/// does not settle.
pub fn effective_section(
    profile: &Profile,
    flats: &[Flat],
    material: Elasticity,
    yield_stress: Real,
    forces: [Real; 3],
    width: EffectiveWidth<'_>,
) -> EResult<EffectiveSection> {
    let material = material.checked()?;
    positive(yield_stress, "yield stress (Pa)")?;
    for force in forces {
        finite(force, "force")?;
    }
    if forces == [0.0; 3] {
        return Err(invalid("An effective section needs some force."));
    }
    if !(0.0..=1.0).contains(&width.near_share) {
        return Err(invalid("near_share goes from 0 to 1."));
    }
    for flat in flats {
        positive(flat.width(), "flat width (m)")?;
        positive(flat.thickness, "flat thickness (m)")?;
        if let Some(k) = flat.coefficient {
            positive(k, "buckling coefficient")?;
        }
    }
    let whole = &profile.regions;
    // Start and end of what is lost in each flat, from its first end.
    let mut lost = vec![[0.0; 2]; flats.len()];
    // The coefficient only depends on the ratio of the stresses at both ends.
    let mut known: Vec<Option<([Real; 2], Real)>> = vec![None; flats.len()];
    let (mut step, mut before): (Real, Vec<Point>) = (1.0, Vec::new());
    for _ in 0..300 {
        let removed: Vec<_> = flats
            .iter()
            .zip(&lost)
            .filter(|(_, [from, to])| to > from)
            .map(|(flat, [from, to])| {
                let length = flat.width();
                Plate {
                    from: between(flat.ends[0], flat.ends[1], from / length),
                    to: between(flat.ends[0], flat.ends[1], to / length),
                    thickness: flat.thickness,
                }
            })
            .collect();
        let mut regions = whole.clone();
        regions.extend(removed.iter().map(|plate| {
            let mut hole = Region::new(plate.corners(), 0);
            hole.points.reverse();
            hole
        }));
        let p = gross(&regions);
        if p.area <= 0.0 || p.principal[1] <= 0.0 {
            return Err(invalid(
                "The flats take away the whole section: check them.",
            ));
        }
        let stress = stresses(&p, forces);
        let largest = whole
            .iter()
            .flat_map(|r| &r.points)
            .fold(0.0, |m: Real, q| m.max(stress(*q).abs()));
        let factor = yield_stress / largest;
        let mut next = Vec::with_capacity(flats.len());
        let mut change: Real = 0.0;
        for ((flat, lost), known) in flats.iter().zip(&lost).zip(&mut known) {
            let ends = flat
                .ends
                .map(|q| pressing(-stress(q) * factor, yield_stress));
            let found = loss(flat, ends, material, width, known)?;
            for k in 0..2 {
                change = change.max((found[k] - lost[k]).abs() / flat.width());
            }
            next.push(found);
        }
        if change <= 1e-6 {
            return Ok(EffectiveSection {
                properties: p,
                yield_factor: factor,
                removed,
            });
        }
        // Shorter steps while it goes back and forth.
        let push: Vec<_> = next
            .iter()
            .zip(&lost)
            .map(|(next, lost)| minus(*next, *lost))
            .collect();
        let along: Real = push.iter().zip(&before).map(|(a, b)| dot(*a, *b)).sum();
        step = if along < 0.0 {
            (step / 2.0).max(1.0 / 64.0)
        } else {
            (1.5 * step).min(1.0)
        };
        for (lost, push) in lost.iter_mut().zip(&push) {
            *lost = between(*lost, [lost[0] + push[0], lost[1] + push[1]], step);
        }
        before = push;
    }
    Err(EngineError::new(
        "ENG-E-0007",
        "The effective section does not settle: a small change of the neutral axis changes which walls buckle.",
    ))
}

/// Compression of an end of a flat. What rounding leaves on the neutral axis is none.
pub(super) fn pressing(stress: Real, yield_stress: Real) -> Real {
    if stress.abs() <= 1e-9 * yield_stress {
        0.0
    } else {
        stress
    }
}

/// What a flat loses with some compression at both ends.
fn loss(
    flat: &Flat,
    ends: [Real; 2],
    material: Elasticity,
    width: EffectiveWidth<'_>,
    known: &mut Option<([Real; 2], Real)>,
) -> EResult<[Real; 2]> {
    let b = distance(flat.ends[0], flat.ends[1]);
    let largest = ends[0].max(ends[1]);
    if largest <= 0.0 || flat.held == [false; 2] {
        return Ok([0.0; 2]);
    }
    let shape = ends.map(|s| s / largest);
    let coefficient = match (flat.coefficient, *known) {
        (Some(k), _) => k,
        (None, Some((seen, k))) if (0..2).all(|i| (seen[i] - shape[i]).abs() < 1e-12) => k,
        _ => {
            let field = PlateField {
                width: b,
                thickness: flat.thickness,
                edges: flat
                    .held
                    .map(|held| if held { Edge::Simple } else { Edge::Free }),
            };
            let load = PlateStress {
                edges: shape,
                shear: 0.0,
            };
            // Without buckling nothing is lost.
            let found = field.buckling(material, load, None)?;
            found.map_or(Real::INFINITY, |found| found.coefficient)
        }
    };
    *known = Some((shape, coefficient));
    let nu = material.poisson();
    let slender = flat.thickness / b;
    let critical =
        coefficient * PI * PI * material.e / (12.0 * (1.0 - nu * nu)) * slender * slender;
    let curve = if flat.held == [true; 2] {
        width.curve
    } else {
        width.outstand
    };
    let share = curve.reduction(math::sqrt(largest / critical))?;
    Ok(idle(flat.held, ends, b, share, width.near_share))
}

/// Stretch of a wall of width `b` that does not work when only a `share` of its compressed
/// part does, from its first end. `ends` are the compressions there, one of them positive.
pub(crate) fn idle(
    held: [bool; 2],
    ends: [Real; 2],
    b: Real,
    share: Real,
    near_share: Real,
) -> [Real; 2] {
    let zero = b * ends[0] / (ends[0] - ends[1]);
    let from = if ends[0] < 0.0 { zero } else { 0.0 };
    let to = if ends[1] < 0.0 { zero } else { b };
    let works = share * (to - from);
    let first = match held {
        [true, true] if ends[0] >= ends[1] => near_share * works,
        [true, true] => (1.0 - near_share) * works,
        [true, false] => works,
        _ => 0.0,
    };
    let last = works - first;
    if share >= 1.0 {
        return [from + first; 2];
    }
    [from + first, to - last]
}
