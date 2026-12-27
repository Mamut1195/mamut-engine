//! Bars that take the tension or the shear of the anchors in place of the concrete that would tear.
use super::area::SAME;
use super::{Check, Limit, Quantity};
use crate::model::Point;
use crate::{invalid, not_negative, positive, unit};
use engine_core::math;
use engine_core::{EResult, Real};

/// Bars that cross the cone of the anchors in tension.
#[derive(Clone, Debug, PartialEq)]
pub enum TensionBars {
    /// Each anchor has its own ones, which resist this force together, N.
    Own(Real),
    /// Equal bars. Each anchor divides its tension among those within reach, in equal parts.
    Shared {
        /// Their places.
        at: Vec<Point>,
        /// From an anchor to the farthest bar that it uses, m.
        reach: Real,
        /// Of one bar, N: the lesser of its yield and of what each side of the cone holds.
        strength: Real,
    },
}

/// Bars that pull the anchors back, against a shear in one direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShearBars {
    /// Of the shear that they take, toward the edge.
    pub direction: Point,
    /// Of one bar, or of those of one anchor without `count`, N.
    pub strength: Real,
    /// Bars that all the anchors share in equal parts. Without it, each anchor has its own.
    pub count: Option<usize>,
    /// From the shear to the axis of the bars, down, m.
    pub offset: Real,
    /// Between the bars and the compression that balances the couple of that offset, m.
    pub arm: Option<Real>,
}

/// All the bars around some anchors.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reinforcement {
    /// In place of the cone in tension.
    pub tension: Option<TensionBars>,
    /// In place of the edge, each one for its part of the shear. Their directions are square or
    /// opposite to one another.
    pub shear: Vec<ShearBars>,
}

/// What the bars take of some forces.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Taken {
    /// Force of each bar of [`TensionBars::Shared`], N.
    pub bars: Vec<Real>,
    /// From the resultant of the tensions to that of those bars, m. Something else has to take
    /// its couple.
    pub offset: Real,
    /// Largest force that each one of [`Reinforcement::shear`] compares with its strength, N.
    pub shear: Vec<Real>,
    /// Shear of each anchor that no bar takes, N.
    pub left: Vec<Point>,
}

impl ShearBars {
    /// Force in the bars over the shear that they take.
    fn lever(&self) -> Real {
        1.0 + self.arm.map_or(0.0, |arm| self.offset / arm)
    }
}

fn distance(a: Point, b: Point) -> Real {
    math::hypot(a[0] - b[0], a[1] - b[1])
}

impl Reinforcement {
    pub(super) fn check(&self, anchors: &[Point]) -> EResult<()> {
        match &self.tension {
            Some(TensionBars::Own(strength)) => {
                positive(*strength, "strength of the bars in tension (N)")?;
            }
            Some(TensionBars::Shared {
                at,
                reach,
                strength,
            }) => {
                positive(*strength, "strength of a bar in tension (N)")?;
                positive(*reach, "reach of the bars (m)")?;
                let alone = |p: &Point| at.iter().all(|b| distance(*p, *b) > *reach);
                if let Some(i) = anchors.iter().position(alone) {
                    return Err(invalid(format!(
                        "Anchor {i} has no bar within reach; add one, or enlarge the reach."
                    )));
                }
            }
            None => {}
        }
        let mut directions: Vec<Point> = Vec::new();
        for bars in &self.shear {
            let own = unit(bars.direction, "direction of the bars in shear")?;
            positive(bars.strength, "strength of the bars in shear (N)")?;
            if bars.count == Some(0) {
                return Err(invalid("The count of bars in shear is at least 1."));
            }
            let offset = not_negative(bars.offset, "offset of the bars in shear (m)")?;
            match bars.arm {
                Some(arm) => {
                    positive(arm, "arm of the bars in shear (m)")?;
                }
                None if offset > 0.0 => {
                    return Err(invalid(
                        "Bars away from the shear need the arm of the couple that this makes.",
                    ))
                }
                None => {}
            }
            let clear = directions.iter().all(|d| {
                let cosine = d[0] * own[0] + d[1] * own[1];
                cosine.abs() <= 1e-9 || cosine <= 1e-9 - 1.0
            });
            if !clear {
                return Err(invalid(
                    "The directions of the bars in shear are square or opposite to one another, one for each direction.",
                ));
            }
            directions.push(own);
        }
        Ok(())
    }

    /// Divides the tension and the shear of each anchor.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, an anchor without a bar within reach,
    /// or directions that are not square or opposite.
    pub fn take(&self, at: &[Point], tensions: &[Real], shears: &[Point]) -> EResult<Taken> {
        self.check(at)?;
        if tensions.len() != at.len() || shears.len() != at.len() {
            return Err(invalid("Give one tension and one shear for each anchor."));
        }
        let mut found = Taken {
            left: shears.to_vec(),
            ..Taken::default()
        };
        if let Some(TensionBars::Shared {
            at: bars, reach, ..
        }) = &self.tension
        {
            found.bars = vec![0.0; bars.len()];
            let mut couple = [0.0; 2];
            for (p, tension) in at.iter().zip(tensions) {
                let near = (0..bars.len()).filter(|b| distance(*p, bars[*b]) <= *reach);
                let near: Vec<usize> = near.collect();
                let each = tension / near.len() as Real;
                for b in near {
                    found.bars[b] += each;
                    couple = [0, 1].map(|k| couple[k] + each * (bars[b][k] - p[k]));
                }
            }
            let whole: Real = tensions.iter().sum();
            if whole > 0.0 {
                found.offset = math::hypot(couple[0], couple[1]) / whole;
            }
        }
        for bars in &self.shear {
            let [x, y] = unit(bars.direction, "direction of the bars in shear")?;
            let mut most: Real = 0.0;
            let mut sum = 0.0;
            for (own, left) in shears.iter().zip(&mut found.left) {
                let part = own[0] * x + own[1] * y;
                if part <= SAME * math::hypot(own[0], own[1]) {
                    continue;
                }
                *left = [left[0] - part * x, left[1] - part * y];
                most = most.max(part);
                sum += part;
            }
            let shared = bars.count.map(|count| sum / count as Real);
            found.shear.push(shared.unwrap_or(most) * bars.lever());
        }
        // What rounding leaves of a shear is nothing.
        for (own, left) in shears.iter().zip(&mut found.left) {
            let whole = math::hypot(own[0], own[1]);
            *left = left.map(|v| if v.abs() <= SAME * whole { 0.0 } else { v });
        }
        Ok(found)
    }

    /// Compares the bars with what they take.
    pub(super) fn checks(&self, tensions: &[Real], taken: &Taken) -> Vec<Check> {
        let mut found = Vec::new();
        let mut add = |limit, index, demand, strength| {
            if demand > 0.0 {
                found.push(Check::new(
                    limit,
                    index,
                    Quantity::Force,
                    [demand, strength],
                ));
            }
        };
        let (forces, strength) = match &self.tension {
            Some(TensionBars::Own(strength)) => (tensions, *strength),
            Some(TensionBars::Shared { strength, .. }) => (taken.bars.as_slice(), *strength),
            None => (&[][..], 1.0),
        };
        for (i, force) in forces.iter().enumerate() {
            add(Limit::ReinforcementTension, i, *force, strength);
        }
        for (i, (bars, force)) in self.shear.iter().zip(&taken.shear).enumerate() {
            add(Limit::ReinforcementShear, i, *force, bars.strength);
        }
        found
    }
}
