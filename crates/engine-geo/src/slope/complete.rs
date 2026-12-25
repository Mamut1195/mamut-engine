//! Methods with full equilibrium: Spencer, and Morgenstern and Price.
use super::body::Body;
use super::{finite, invalid, root, SideForces, Solution};
use engine_core::math;
use engine_core::{EResult, Real};

/// Values of `λ` tried on each side of zero until the moments change sign.
const LAMBDAS: [Real; 9] = [0.1, 0.2, 0.3, 0.45, 0.6, 0.8, 1.0, 1.4, 2.0];

/// Distribution `f` of the inclination of the side forces along the mass: `X = λ·f·E`.
#[derive(Clone, Debug, PartialEq)]
pub enum SideForce {
    /// The same everywhere: the method of Spencer.
    Constant,
    /// Half a sine: zero at the ends of the mass and one in the middle.
    HalfSine,
    /// Points `[t, f]` joined by straight lines, with `t` from 0 at the upper end to 1 at the
    /// toe, along the horizontal.
    Points(Vec<[Real; 2]>),
}

impl SideForce {
    /// Checks the points of the function.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for negative ones, or a `t`
    /// that does not increase from 0 to 1.
    pub fn check(&self) -> EResult<()> {
        let Self::Points(points) = self else {
            return Ok(());
        };
        for p in points {
            finite(p[0], "position of a side force")?;
            if finite(p[1], "value of a side force")? < 0.0 {
                return Err(invalid("the function of side forces must not be negative."));
            }
        }
        let whole = points.first().is_some_and(|p| p[0] == 0.0)
            && points.last().is_some_and(|p| p[0] == 1.0);
        if !whole || points.windows(2).any(|p| p[1][0] <= p[0][0]) {
            return Err(invalid(
                "give the function of side forces with increasing t, from 0 to 1.",
            ));
        }
        Ok(())
    }

    fn at(&self, t: Real) -> Real {
        match self {
            Self::Constant => 1.0,
            Self::HalfSine => math::sin(std::f64::consts::PI * t.clamp(0.0, 1.0)),
            Self::Points(points) => {
                let i = points
                    .partition_point(|p| p[0] <= t)
                    .clamp(1, points.len() - 1);
                let (p, q) = (points[i - 1], points[i]);
                p[1] + (q[1] - p[1]) * ((t - p[0]) / (q[0] - p[0]))
            }
        }
    }
}

/// March of the forces from slice to slice.
struct March {
    /// Force left over at the toe.
    force: Real,
    /// Moment left over at the toe, about the end of the slip surface.
    moment: Real,
}

/// Closest pair of `[λ, moment, 1/F]` to `λ = 0` between which the moment changes sign, the one
/// nearer to zero first: the solution with the least inclined forces.
fn bracket(residual: &impl Fn(Real, Option<Real>) -> Option<[Real; 3]>) -> Option<[[Real; 3]; 2]> {
    let zero = residual(0.0, None);
    let mut last = [zero, zero];
    for size in LAMBDAS {
        for (side, sign) in [1.0, -1.0].into_iter().enumerate() {
            let before = last[side];
            let next = residual(sign * size, before.map(|b| b[2]));
            if let (Some(a), Some(b)) = (before, next) {
                if (a[1] < 0.0) != (b[1] < 0.0) {
                    return Some([a, b]);
                }
            }
            last[side] = next;
        }
    }
    None
}

impl Body {
    /// Factor of safety by the method of Spencer: all the forces between slices have the same
    /// inclination, which is found with the factor so that forces and moments balance.
    ///
    /// It serves for any surface. It is [`Self::morgenstern_price`] with [`SideForce::Constant`].
    ///
    /// # Errors
    /// Those of [`Self::morgenstern_price`].
    pub fn spencer(&self) -> EResult<Solution> {
        self.morgenstern_price(&SideForce::Constant)
    }

    /// Factor of safety by the method of Morgenstern and Price: `X = λ·f(x)·E` between slices,
    /// with `λ` and the factor such that every slice, and the whole mass, balances forces and
    /// moments.
    ///
    /// The factor changes little with `f` in circles, and may change several per cent in surfaces
    /// with a sharp corner. The solution can still be impossible for the ground: read its
    /// [`warnings`](Solution::warnings). A cohesive slope usually needs a
    /// [`Crack`](super::Crack).
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a function out of range, and `ENG-E-0010` when no pair of
    /// factor and `λ` between −2 and 2 balances the mass. That happens in some surfaces, mostly
    /// shallow arcs through soils of very different strength.
    pub fn morgenstern_price(&self, sides: &SideForce) -> EResult<Solution> {
        sides.check()?;
        let top = self.slices[0].edges[0].uphill;
        let width = top - self.slices[self.slices.len() - 1].edges[1].uphill;
        let values: Vec<Real> = self
            .slices
            .iter()
            .map(|s| sides.at((top - s.edges[1].uphill) / width))
            .collect();
        let sides = |i: usize| values[i];
        // Moment left over once the forces balance, for each λ, and the 1/F that balances them.
        let residual = |lambda: Real, guess: Option<Real>| {
            let inverse = self.force_balance(&sides, lambda, guess)?;
            let march = self.march(&sides, lambda, inverse, |_, _, _| {})?;
            march
                .moment
                .is_finite()
                .then_some([lambda, march.moment, inverse])
        };
        let solved = bracket(&residual).and_then(|[a, b]| {
            if a[1] == 0.0 {
                return Some([a[0], a[2]]);
            }
            // From `a`, the residual made negative there, over the distance to `b`.
            let sign = -a[1].signum();
            let at = |t: Real| a[0] + (b[0] - a[0]) * t;
            let mut guess = a[2];
            let mut f = |t: Real| {
                let [_, moment, inverse] = residual(at(t), Some(guess))?;
                guess = inverse;
                Some(sign * moment)
            };
            let t = root::first(&mut f, 1.0, 2.0)?;
            let scale = self.scale() * width;
            f(t).filter(|r| r.abs() < 1e-7 * scale)?;
            Some([at(t), self.force_balance(&sides, at(t), Some(guess))?])
        });
        let Some([lambda, inverse]) = solved else {
            return Err(invalid(
                "no factor of safety balances forces and moments with this function of side \
                 forces. Add a crack if the upper end is in cohesive soil, make the toe less \
                 steep, or try another function.",
            ));
        };
        let mut forces = Vec::with_capacity(self.slices.len());
        let mut between = Vec::with_capacity(self.slices.len() - 1);
        self.march(&sides, lambda, inverse, |i, base, side| {
            forces.push(base);
            if i + 1 < self.slices.len() {
                between.push(side);
            }
        });
        Ok(self.solution(inverse, Some(lambda), &forces, between, true))
    }

    /// 1/F that balances the horizontal forces for a `λ`; `None` if there is none. `guess` is
    /// that of a `λ` nearby.
    pub(super) fn force_balance(
        &self,
        sides: &impl Fn(usize) -> Real,
        lambda: Real,
        guess: Option<Real>,
    ) -> Option<Real> {
        let scale = self.scale();
        let mut f = |inverse: Real| {
            self.march(sides, lambda, inverse, |_, _, _| {})
                .map(|m| -m.force / scale)
        };
        let limit = self.largest_inverse();
        match guess {
            Some(guess) => root::near(&mut f, guess, limit),
            None => root::first(&mut f, 1.0, limit),
        }
        .filter(|q| f(*q).is_some_and(|r| r.abs() < 1e-9))
    }

    /// Goes from the upper end to the toe, solving in each slice the normal force and the force
    /// it passes on. `None` when the forces blow up in a slice. `visit` gets the index, the
    /// normal and shear forces on the base, and the forces on the downhill side.
    fn march(
        &self,
        sides: &impl Fn(usize) -> Real,
        lambda: Real,
        inverse: Real,
        mut visit: impl FnMut(usize, [Real; 2], SideForces),
    ) -> Option<March> {
        // Horizontal force, shear, and moment of the former about the level zero.
        let (mut e, mut x, mut m) = (0.0, 0.0, 0.0);
        for (i, s) in self.slices.iter().enumerate() {
            let load = s.load.plus(inverse, s.passive);
            let ratio = lambda * sides(i);
            let fixed = (s.cohesion - s.pore * s.friction) * inverse;
            let m_alpha = s.m_alpha(inverse);
            // Horizontal push of the base per unit of vertical load.
            let push = (s.sine - s.friction * inverse * s.cosine) / m_alpha;
            // e' = e + H − fixed·cos α + push·(V + x − ratio·e' − fixed·sin α).
            let keep = 1.0 + push * ratio;
            if keep <= 1e-6 || m_alpha <= 0.0 {
                return None;
            }
            let next = (e + load.downhill - fixed * s.cosine
                + push * (load.vertical + x - fixed * s.sine))
                / keep;
            let shear_next = ratio * next;
            let (normal, shear, _) = s.base_from_vertical(load.vertical + x - shear_next, inverse);
            let [up, down] = s.edges;
            // Moments about the middle of the base.
            let above = m
                - e * s.middle[1]
                - x * (up.uphill - s.middle[0])
                - shear_next * (s.middle[0] - down.uphill)
                - load.moment;
            m = above + next * s.middle[1];
            (e, x) = (next, shear_next);
            visit(
                i,
                [normal, shear],
                SideForces {
                    x: self.uphill * down.uphill,
                    normal: e,
                    shear: x,
                    thrust: (e != 0.0).then(|| m / e),
                },
            );
        }
        let toe = self.slices[self.slices.len() - 1].edges[1].base;
        Some(March {
            force: e,
            moment: m - e * toe,
        })
    }
}
