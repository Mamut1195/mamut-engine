//! Slab between two counterforts: held on both of them and along its foot, and free at its other
//! end. It is the stem, from the base up, or the heel, from the stem to its tip.
//!
//! The deflection is a sum of polynomials that already meet the conditions of the held edges, and
//! the one with the least energy (Ritz) is taken. The slab is thin, elastic and of one thickness.
//! The counterforts and the foot do not turn: next to an equal panel that is so on a counterfort
//! by symmetry, and an end panel with a free side needs another calculation.
use crate::earth_pressure::{finite, invalid, not_negative, positive, Cut};
use engine_core::math;
use engine_core::{EResult, Real};
use engine_linalg::{DMat, LinAlgBackend, ReferenceBackend, SymMatrix};

/// Even polynomials between the counterforts, and polynomials from the foot up. With 7 and 14, the
/// moment at the corner of a wide panel was 2 % short.
const ACROSS: usize = 12;
const UP: usize = 20;
/// Points of integration, exact for the products of those polynomials.
const POINTS: usize = 32;
/// Strips in which the load is taken, each at its resultant.
const STRIPS: usize = 200;
/// Places along each line where the moment is looked for.
const PLACES: usize = 200;
/// Part of the shorter side over which the moment on a counterfort is averaged.
const SMOOTH: Real = 0.1;

/// A slab between counterforts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    /// Between the counterforts, m.
    pub width: Real,
    /// From the foot to the free end, m.
    pub height: Real,
    /// Poisson's ratio, from 0 to less than ½.
    pub poisson: Real,
}

/// Largest moment along a line, with its sign.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Largest {
    /// N·m/m, positive when it stretches the face opposite to the load.
    pub moment: Real,
    /// From the free end, m.
    pub depth: Real,
}

/// Moments of a [`Panel`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moments {
    /// On a counterfort, across it: the largest mean over a tenth of the shorter side. In an
    /// elastic slab the moment grows without limit in the corner with the free end, over a length
    /// that tends to nothing.
    pub counterfort: Largest,
    /// Halfway between them, in the same direction and of the opposite sign; zero if there is none.
    pub middle: Largest,
    /// At the foot, halfway between them, along the height.
    pub foot: Largest,
    /// Halfway between them, along the height and of the sign opposite to that at the foot; zero
    /// if there is none.
    pub height: Largest,
}

/// Value and first two derivatives of the polynomials at a point.
type Shape = [Real; 3];

impl Panel {
    /// Moments under a load that does not change across the panel. `load` gives its force above a
    /// depth from the free end, m, and the moment of that force there, per metre of width, as
    /// [`Thrust::above`](crate::earth_pressure::Thrust::above).
    ///
    /// # Errors
    /// Those of the load, `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for sizes
    /// that are not positive, a Poisson's ratio outside `[0, ½)` or a panel more than twenty times
    /// longer in one direction than in the other.
    pub fn moments(&self, load: impl Fn(Real) -> EResult<Cut>) -> EResult<Moments> {
        let (width, height) = (
            positive(self.width, "distance between counterforts (m)")?,
            positive(self.height, "height of the panel (m)")?,
        );
        if not_negative(self.poisson, "Poisson's ratio")? >= 0.5 {
            return Err(invalid("Retaining wall: Poisson's ratio must be under ½."));
        }
        if !(0.05..=20.0).contains(&(width / height)) {
            return Err(invalid(
                "Retaining wall: a panel cannot be twenty times longer than wide.",
            ));
        }
        let (across, up) = (self.across(), self.up());
        // ∫ of the product of two derivatives, for each pair of polynomials.
        let pairs = |shapes: &[Vec<Shape>], weights: &[Real], count: usize, a: usize, b: usize| {
            let mut found = vec![0.0; count * count];
            for (shape, w) in shapes.iter().zip(weights) {
                for i in 0..count {
                    for j in 0..count {
                        found[i * count + j] += w * shape[i][a] * shape[j][b];
                    }
                }
            }
            found
        };
        let x = |a, b| pairs(&across.0, &across.1, ACROSS, a, b);
        let y = |a, b| pairs(&up.0, &up.1, UP, a, b);
        let (x00, x11, x22, x02) = (x(0, 0), x(1, 1), x(2, 2), x(0, 2));
        let (y00, y11, y22, y02) = (y(0, 0), y(1, 1), y(2, 2), y(0, 2));
        let size = ACROSS * UP;
        let nu = self.poisson;
        let mut stiffness = vec![0.0; size * size];
        for p in 0..size {
            for q in 0..=p {
                let (i, j) = (p / UP * ACROSS + q / UP, p % UP * UP + q % UP);
                let (it, jt) = (q / UP * ACROSS + p / UP, q % UP * UP + p % UP);
                let k = x22[i] * y00[j]
                    + x00[i] * y22[j]
                    + nu * (x02[i] * y02[jt] + x02[it] * y02[j])
                    + 2.0 * (1.0 - nu) * x11[i] * y11[j];
                stiffness[p * size + q] = k;
                stiffness[q * size + p] = k;
            }
        }
        // The load on each strip, at its resultant, spread along the whole width.
        let mut lift = [0.0; UP];
        let mut above = load(0.0)?;
        for (sum, shape) in lift.iter_mut().zip(&self.shapes_up(height)) {
            *sum += above.force * shape[0];
        }
        for k in 1..=STRIPS {
            let h = height / STRIPS as Real;
            let depth = height * (k as Real / STRIPS as Real);
            let below = load(depth)?;
            let force = below.force - above.force;
            let moment = below.moment - above.moment - above.force * h;
            // Value and slope at the bottom of the strip hold its force and its moment.
            let shapes = self.shapes_up(height - depth);
            for (sum, shape) in lift.iter_mut().zip(&shapes) {
                *sum += force * shape[0] + moment * shape[1];
            }
            above = below;
        }
        let mean: Vec<Real> = (0..ACROSS)
            .map(|i| {
                let all = across.0.iter().zip(&across.1);
                all.map(|(s, w)| w * s[i][0]).sum()
            })
            .collect();
        let rhs: Vec<Real> = (0..size).map(|p| mean[p / UP] * lift[p % UP]).collect();
        let matrix = SymMatrix::new(DMat::new(size, size, stiffness)?)?;
        let factor = ReferenceBackend.factorize(&matrix)?;
        let solved = factor.solve(&DMat::new(size, 1, rhs)?)?;
        let deflection = solved.values();

        // −(wxx + ν·wyy) and −(wyy + ν·wxx) along a line at x from the middle.
        let line = |x: Real| {
            let shape = self.shapes_across(x);
            let mut found = Vec::with_capacity(PLACES + 1);
            for k in 0..=PLACES {
                let up = height * (k as Real / PLACES as Real);
                let shapes = self.shapes_up(up);
                let (mut wxx, mut wyy) = (0.0, 0.0);
                for (p, c) in deflection.iter().enumerate() {
                    wxx += c * shape[p / UP][2] * shapes[p % UP][0];
                    wyy += c * shape[p / UP][0] * shapes[p % UP][2];
                }
                found.push((height - up, -(wxx + nu * wyy), -(wyy + nu * wxx)));
            }
            found
        };
        let largest = |values: &mut dyn Iterator<Item = (Real, Real)>, sign: Option<Real>| {
            let mut best = Largest {
                moment: 0.0,
                depth: height,
            };
            for (depth, moment) in values {
                let counts = sign.is_none_or(|s| moment * s > 0.0);
                if counts && moment.abs() > best.moment.abs() {
                    best = Largest { moment, depth };
                }
            }
            finite(best.moment, "moment of a panel (N·m/m)").map(|_| best)
        };
        let (held, middle) = (line(width / 2.0), line(0.0));
        let foot = Largest {
            moment: finite(middle[0].2, "moment of a panel (N·m/m)")?,
            depth: height,
        };
        // At the corner with the free end the moment has no limit: its mean over a short length.
        let length = width.min(height) * SMOOTH / (height / PLACES as Real);
        let span = ((length + 0.5) as usize).max(1);
        let mut means = held.windows(span + 1).map(|part| {
            let ends = (part[0].1 + part[span].1) / 2.0;
            let sum: Real = part[1..span].iter().map(|v| v.1).sum();
            (
                (part[0].0 + part[span].0) / 2.0,
                (ends + sum) / span as Real,
            )
        });
        let counterfort = largest(&mut means, None)?;
        let against = |moment: Real| Some(if moment > 0.0 { -1.0 } else { 1.0 });
        Ok(Moments {
            counterfort,
            middle: largest(
                &mut middle.iter().map(|v| (v.0, v.1)),
                against(counterfort.moment),
            )?,
            foot,
            height: largest(&mut middle.iter().map(|v| (v.0, v.2)), against(foot.moment))?,
        })
    }

    /// Polynomials at the points of integration, with their weights.
    fn across(&self) -> (Vec<Vec<Shape>>, Vec<Real>) {
        let half = self.width / 2.0;
        let nodes = gauss();
        let shapes = nodes.iter().map(|n| self.shapes_across(half * n[0]));
        (
            shapes.collect(),
            nodes.iter().map(|n| half * n[1]).collect(),
        )
    }

    fn up(&self) -> (Vec<Vec<Shape>>, Vec<Real>) {
        let half = self.height / 2.0;
        let nodes = gauss();
        let shapes = nodes.iter().map(|n| self.shapes_up(half * (1.0 + n[0])));
        (
            shapes.collect(),
            nodes.iter().map(|n| half * n[1]).collect(),
        )
    }

    /// `(1 − t²)²·P₂ᵢ(t)`, with `t` from −1 to 1 between the counterforts.
    fn shapes_across(&self, x: Real) -> Vec<Shape> {
        let half = self.width / 2.0;
        let t = x / half;
        let c = 1.0 - t * t;
        let bubble = [c * c, -4.0 * t * c, 12.0 * t * t - 4.0];
        let all = legendre(t, 2 * ACROSS - 1);
        let even = all.iter().step_by(2);
        even.map(|p| product(bubble, *p, half)).collect()
    }

    /// `s²·Pⱼ(2s − 1)`, with `s` from 0 at the foot to 1.
    fn shapes_up(&self, y: Real) -> Vec<Shape> {
        let half = self.height / 2.0;
        let t = y / half - 1.0;
        let s = (1.0 + t) / 2.0;
        let all = legendre(t, UP);
        let each = all.iter();
        each.map(|p| product([s * s, s, 0.5], *p, half)).collect()
    }
}

/// Product of two functions of `t`, with its derivatives by a length `half·t`.
fn product(a: Shape, b: Shape, half: Real) -> Shape {
    [
        a[0] * b[0],
        (a[1] * b[0] + a[0] * b[1]) / half,
        (a[2] * b[0] + 2.0 * a[1] * b[1] + a[0] * b[2]) / (half * half),
    ]
}

/// The first Legendre polynomials.
fn legendre(t: Real, count: usize) -> Vec<Shape> {
    let mut all: Vec<Shape> = vec![[1.0, 0.0, 0.0], [t, 1.0, 0.0]];
    for k in 2..count {
        let (n, p, q) = (k as Real, all[k - 1], all[k - 2]);
        let next = |own: Real, more: Real, old: Real| {
            ((2.0 * n - 1.0) * (t * own + more) - (n - 1.0) * old) / n
        };
        all.push([
            next(p[0], 0.0, q[0]),
            next(p[1], p[0], q[1]),
            next(p[2], 2.0 * p[1], q[2]),
        ]);
    }
    all.truncate(count);
    all
}

/// Nodes and weights of Gauss from −1 to 1.
fn gauss() -> Vec<[Real; 2]> {
    let node = |i: usize| {
        let angle = std::f64::consts::PI * (i as Real + 0.75) / (POINTS as Real + 0.5);
        let mut t = math::cos(angle);
        let mut slope = 1.0;
        for _ in 0..8 {
            let p = legendre(t, POINTS + 1)[POINTS];
            slope = p[1];
            t -= p[0] / slope;
        }
        [t, 2.0 / ((1.0 - t * t) * slope * slope)]
    };
    (0..POINTS).map(node).collect()
}
