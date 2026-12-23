//! Equivalent lateral force of an earthquake: a base shear shared among the stories by
//! their weight and height, with an accidental torsion.
//!
//! `F_i = V W_i h_i^k / Σ W_j h_j^k`, with heights above the base. Each story passes its
//! force to its nodes by their weight, as a horizontal acceleration would. The torsion
//! `T_i = F_i e b_i` turns the story about its center of weight in the same way, with no
//! resultant force, so it needs no diaphragm. The shear, the exponent, and the eccentricity
//! come from the user: there is no code here. Derivation in `provenance/ENG-LOAD-006.md`.

use crate::area::TOLERANCE;
use crate::{error, finite};
use engine_core::math;
use engine_core::{Dim, EResult, EngineError, EntityRef, NodeId, Real};
use std::collections::BTreeMap;

/// Base shear to share.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BaseShear {
    /// Its value, N.
    Total(Real),
    /// Its ratio to the weight above the base.
    Coefficient(Real),
}

/// Equivalent lateral force along one direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LateralForce {
    /// Horizontal global direction, normalized here.
    pub direction: [Real; 3],
    /// Total force.
    pub shear: BaseShear,
    /// Exponent `k` of the height: 1 is an inverted triangle.
    pub exponent: Real,
    /// Distance of the force from the center of weight over the width of the story across
    /// the direction. Positive turns the story about +Z.
    pub eccentricity: Real,
    /// Height of the base; none is the lowest story level. The weight at the base or below
    /// it goes to the ground without a force.
    pub base: Option<Real>,
}

/// Rule that increases an accidental torsion where the building already twists:
/// `(ratio / limit)²`, from 1 to `maximum`. The numbers are those of a code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TorsionAmplification {
    /// Ratio of the greatest displacement of a floor to the mean of both edges from which
    /// the torsion grows, at least 1.
    pub limit: Real,
    /// Greatest factor, at least 1.
    pub maximum: Real,
}

impl TorsionAmplification {
    /// ENG-E-0008 for nonfinite values; ENG-E-0010 for values below 1.
    pub fn validate(&self) -> EResult<()> {
        finite(&[self.limit, self.maximum])?;
        if self.limit < 1.0 || self.maximum < 1.0 {
            return Err(invalid(
                "The limit and the maximum of torsion_amplification must be at least 1.".into(),
            ));
        }
        Ok(())
    }

    /// Factor of the torsion of a floor, from its ratio of displacements.
    pub fn factor(&self, ratio: Real) -> Real {
        let relative = ratio / self.limit;
        (relative * relative).clamp(1.0, self.maximum)
    }
}

/// Force on a story.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StoryForce {
    /// Weight above its lower level and up to the upper one, and above the base, N.
    pub weight: Real,
    /// Force along the direction, N.
    pub force: Real,
    /// Moment about Z, N·m.
    pub torsion: Real,
    /// What multiplied the torsion, already in it; 1 without amplification.
    pub amplification: Real,
    /// `[x, y]` of the weight, where the force acts, m; none without weight or in D2.
    pub center: Option<[Real; 2]>,
}

/// Forces of every story and node.
#[derive(Clone, Debug, PartialEq)]
pub struct LateralForces {
    /// Unit direction.
    pub direction: [Real; 3],
    /// Weight above the base, N.
    pub weight: Real,
    /// Sum of the forces, N.
    pub base_shear: Real,
    /// In the order of the levels.
    pub stories: Vec<StoryForce>,
    /// Global `[Fx, Fy, Fz, Mx, My, Mz]` on each node with weight.
    pub nodes: BTreeMap<NodeId, [Real; 6]>,
}

fn invalid(message: String) -> EngineError {
    error("ENG-E-0010", &message)
}

fn positive(value: Real, name: &str) -> EResult<()> {
    finite(&[value])?;
    if value <= 0.0 {
        return Err(invalid(format!("{name} must be positive.")));
    }
    Ok(())
}

/// Shares the base shear among the stories, `[lower, upper]` heights, and their nodes.
///
/// `weights` is the weight that each node holds, N. Heights are along Z in D3 and Y in D2.
/// ENG-E-0008 for nonfinite values; ENG-E-0010 for a direction that is not horizontal,
/// options out of range, stories that overlap, a negative weight, a weight above the base
/// that no story has, or no weight there.
///
/// `amplification` multiplies the torsion of each story, in the order of the levels; the
/// stories that it does not reach keep theirs.
pub fn lateral_forces(
    points: &BTreeMap<NodeId, [Real; 3]>,
    weights: &BTreeMap<NodeId, Real>,
    dim: Dim,
    levels: &[[Real; 2]],
    load: &LateralForce,
    amplification: &[Real],
) -> EResult<LateralForces> {
    let up = if dim == Dim::D2 { 1 } else { 2 };
    let direction = horizontal(load.direction, up)?;
    finite(&[load.exponent, load.eccentricity])?;
    if load.exponent < 0.0 {
        return Err(invalid("The exponent must be nonnegative.".into()));
    }
    if load.eccentricity.abs() > 0.5 {
        return Err(invalid(
            "The eccentricity is a share of the width of the story, such as 0.05; beyond 0.5 the force is outside of it.".into(),
        ));
    }
    if up == 1 && load.eccentricity != 0.0 {
        return Err(invalid("There is no torsion in D2.".into()));
    }
    match load.shear {
        BaseShear::Total(value) => positive(value, "The base shear")?,
        BaseShear::Coefficient(value) => positive(value, "The seismic coefficient")?,
    }
    let mut order: Vec<_> = (0..levels.len()).collect();
    order.sort_by(|&a, &b| levels[a][0].total_cmp(&levels[b][0]));
    if order
        .windows(2)
        .any(|w| levels[w[1]][0] < levels[w[0]][1] - TOLERANCE)
    {
        return Err(invalid(
            "The stories overlap, so their weight has no single story.".into(),
        ));
    }
    let lowest = order.first().map(|&i| levels[i][0]);
    let base = load
        .base
        .or(lowest)
        .ok_or_else(|| invalid("Stories are required.".into()))?;
    finite(&[base])?;

    let total: Real = weights.values().map(|w| w.abs()).sum();
    finite(&[total])?;
    let mut found = vec![Vec::new(); levels.len()];
    for (&node, &weight) in weights {
        let fail = |message: &str| {
            let mut e = invalid(message.into());
            e.entities.push(EntityRef::Node(node));
            e
        };
        // What rounding leaves of a balanced load is neither weight nor uplift.
        if weight.abs() <= 1e-12 * total {
            continue;
        }
        let point = *points
            .get(&node)
            .ok_or_else(|| fail("A node with weight has no position."))?;
        let height = point[up];
        if height <= base + TOLERANCE {
            continue;
        }
        if weight < 0.0 {
            return Err(fail(
                "The cases of the weight pull this node upward, so it has a negative weight.",
            ));
        }
        let story = levels
            .iter()
            .position(|[low, high]| height > low + TOLERANCE && height <= high + TOLERANCE)
            .ok_or_else(|| fail("This node has weight above the base and is in no story."))?;
        found[story].push((node, point, weight));
    }

    let mut stories = vec![StoryForce::default(); levels.len()];
    for (i, (story, nodes)) in stories.iter_mut().zip(&found).enumerate() {
        story.amplification = amplification.get(i).copied().unwrap_or(1.0);
        story.weight = nodes.iter().map(|(_, _, w)| w).sum();
        if story.weight > 0.0 {
            let mean = |axis: usize| nodes.iter().map(|(_, p, w)| w * p[axis]).sum::<Real>();
            story.center = Some([0, 1].map(|axis| mean(axis) / story.weight));
        }
    }
    let weight: Real = stories.iter().map(|s| s.weight).sum();
    if weight <= 0.0 {
        return Err(invalid("There is no weight above the base.".into()));
    }
    let base_shear = match load.shear {
        BaseShear::Total(value) => value,
        BaseShear::Coefficient(value) => value * weight,
    };
    // Relative heights: a power of a height in m could overflow.
    let highest = levels.iter().map(|l| l[1] - base).fold(0.0, Real::max);
    let shares: Vec<_> = stories
        .iter()
        .zip(levels)
        .map(|(story, [_, top])| match story.weight > 0.0 {
            true => story.weight * math::powf((top - base) / highest, load.exponent),
            false => 0.0,
        })
        .collect();
    let sum: Real = shares.iter().sum();
    finite(&[base_shear, sum])?;
    if sum <= 0.0 {
        return Err(invalid(
            "The exponent leaves every story without force.".into(),
        ));
    }

    let mut forces = BTreeMap::new();
    for (i, ((story, share), nodes)) in stories.iter_mut().zip(shares).zip(&found).enumerate() {
        if story.center.is_none() {
            continue;
        }
        story.force = base_shear * (share / sum);
        if load.eccentricity != 0.0 {
            let width = width(points.values(), levels[i][1], direction);
            story.torsion = story.force * load.eccentricity * width * story.amplification;
        }
        let held: Vec<_> = nodes.iter().map(|(_, p, w)| ([p[0], p[1]], *w)).collect();
        let turns = twist(&held, story.torsion);
        for ((node, _, weight), turn) in nodes.iter().zip(turns) {
            let part = weight / story.weight;
            let mut force = turn;
            for (value, d) in force.iter_mut().zip(direction) {
                *value += story.force * part * d;
            }
            finite(&force)?;
            forces.insert(*node, force);
        }
    }
    if up == 1 {
        stories.iter_mut().for_each(|s| s.center = None);
    }
    Ok(LateralForces {
        direction,
        weight,
        base_shear,
        stories,
        nodes: forces,
    })
}

fn horizontal(direction: [Real; 3], up: usize) -> EResult<[Real; 3]> {
    finite(&direction)?;
    let scale = direction.iter().fold(0.0, |s: Real, v| s.max(v.abs()));
    let vertical = up == 2 && direction[2] != 0.0;
    let outside = up == 1 && (direction[1] != 0.0 || direction[2] != 0.0);
    if scale == 0.0 || vertical || outside {
        return Err(invalid(
            "The direction must be horizontal and nonzero.".into(),
        ));
    }
    let d = direction.map(|v| v / scale);
    let norm = math::hypot(d[0], d[1]);
    Ok(d.map(|v| v / norm))
}

/// Global forces `[Fx, Fy, Fz, Mx, My, Mz]` that turn a floor about the center of its weights
/// with a moment about Z and no resultant, as an angular acceleration would.
///
/// `nodes` are positions `[x, y]` and weights. With all of the weight on one vertical, as in
/// the master of a diaphragm, they are moments. Zero without weight.
pub fn twist(nodes: &[([Real; 2], Real)], torsion: Real) -> Vec<[Real; 6]> {
    let total: Real = nodes.iter().map(|(_, w)| w).sum();
    if torsion == 0.0 || total <= 0.0 {
        return vec![[0.0; 6]; nodes.len()];
    }
    let mean = |axis: usize| nodes.iter().map(|(p, w)| w * p[axis]).sum::<Real>() / total;
    let center = [mean(0), mean(1)];
    let arm = |p: &[Real; 2]| [p[0] - center[0], p[1] - center[1]];
    // Σ w r² about the center: the inertia that resists the turn.
    let inertia: Real = nodes
        .iter()
        .map(|(p, w)| {
            let [rx, ry] = arm(p);
            w * (rx * rx + ry * ry)
        })
        .sum();
    let spread = inertia > total * TOLERANCE * TOLERANCE;
    nodes
        .iter()
        .map(|(p, w)| {
            if spread {
                let [rx, ry] = arm(p);
                let turn = torsion * w / inertia;
                [-turn * ry, turn * rx, 0.0, 0.0, 0.0, 0.0]
            } else {
                [0.0, 0.0, 0.0, 0.0, 0.0, torsion * (w / total)]
            }
        })
        .collect()
}

/// Extent of the points at a height across a horizontal direction.
pub fn width<'a>(
    points: impl IntoIterator<Item = &'a [Real; 3]>,
    height: Real,
    direction: [Real; 3],
) -> Real {
    let across = points
        .into_iter()
        .filter(|p| (p[2] - height).abs() <= TOLERANCE)
        .map(|p| p[1] * direction[0] - p[0] * direction[1]);
    let (low, high) = across.fold((Real::MAX, Real::MIN), |(low, high), v| {
        (low.min(v), high.max(v))
    });
    (high - low).max(0.0)
}
