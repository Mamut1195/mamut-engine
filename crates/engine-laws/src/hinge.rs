//! Plastic hinge that joins the axial force with both moments, `hinge.interaction`.
//!
//! The caller gives what a member resists: the moments for each axial force, and how they
//! change with the plastic rotation. The hinge does not turn until the moments reach the
//! interaction surface. Then it turns along the normal of the surface in the plane of the
//! moments, and the surface grows or shrinks with the curves. The axial force moves the
//! surface but there is no plastic elongation.
//! Own derivation in `provenance/ENG-ELM-017.md`.

use crate::finite;
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

/// Length of the history: plastic rotation about y and z, greatest rotation reached, and the
/// repeated part, rad.
pub const HINGE_STATE: usize = 4;
/// Least part of a capacity, so that a hinge without any still has a direction.
const LEAST: Real = 1e-9;

/// Moments resisted with one axial force, all as magnitudes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HingeCapacity {
    /// Axial force, N, positive in tension.
    pub axial: Real,
    /// `[negative, positive]` moment about local y, N·m.
    pub about_y: [Real; 2],
    /// The same about local z.
    pub about_z: [Real; 2],
}

/// What [`InteractionHinge`] needs.
#[derive(Clone, Debug, PartialEq)]
pub struct HingeParams {
    /// In increasing order of axial force. Straight between points; the first and the last
    /// ones hold beyond them.
    pub capacity: Vec<HingeCapacity>,
    /// `n` in `(|My|/cy)ⁿ + (|Mz|/cz)ⁿ = ratioⁿ`: 2 is an ellipse, and it must exceed 1.
    pub exponent: Real,
    /// `[plastic rotation, ratio]` about y: the part of the capacity left after it, from
    /// rotation zero. The last ratio holds beyond it.
    pub curve_y: Vec<[Real; 2]>,
    /// The same about z. Between both axes the ratio is weighed by the moments.
    pub curve_z: Vec<[Real; 2]>,
    /// Part of the rotation repeated inside the greatest one that also moves along the
    /// curve: 0 follows the envelope, and 1 counts every cycle in full.
    pub repeated: Real,
}

/// Validated hinge.
#[derive(Clone, Debug, PartialEq)]
pub struct InteractionHinge {
    params: HingeParams,
    greatest: [Real; 2],
}

/// Moments of a hinge and their derivatives.
#[derive(Clone, Debug, PartialEq)]
pub struct HingeResponse {
    /// `[My, Mz]`, N·m.
    pub moment: [Real; 2],
    /// Derivative with respect to the rotations.
    pub stiffness: [[Real; 2]; 2],
    /// Derivative with respect to the axial force.
    pub axial: [Real; 2],
    /// Trial history.
    pub trial_state: [Real; HINGE_STATE],
}

fn invalid(message: &str) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

impl InteractionHinge {
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for points out of order, a
    /// capacity that is always zero or is negative, an exponent of 1 or less, a curve that
    /// does not start at rotation 0 with some capacity, or a repeated part outside `[0, 1]`.
    pub fn new(params: HingeParams) -> EResult<Self> {
        let HingeParams {
            capacity,
            exponent,
            curve_y,
            curve_z,
            repeated,
        } = &params;
        let mut greatest: [Real; 2] = [0.0; 2];
        for point in capacity {
            finite(point.axial, "Axial force of the hinge (N)")?;
            for (most, sides) in greatest.iter_mut().zip([point.about_y, point.about_z]) {
                for value in sides {
                    finite(value, "Moment of the hinge (N·m)")?;
                    if value < 0.0 {
                        return Err(invalid(
                            "Hinge: moments of the capacity are magnitudes and must not be negative.",
                        ));
                    }
                    *most = most.max(value);
                }
            }
        }
        if capacity.windows(2).any(|p| p[1].axial <= p[0].axial) || greatest.contains(&0.0) {
            return Err(invalid(
                "Hinge: the capacity needs points in increasing order of axial force and some moment about each axis.",
            ));
        }
        finite(*exponent, "Exponent of the hinge")?;
        finite(*repeated, "Repeated part of the hinge")?;
        if *exponent <= 1.0 || !(0.0..=1.0).contains(repeated) {
            return Err(invalid(
                "Hinge: the exponent must exceed 1 and the repeated part goes from 0 to 1.",
            ));
        }
        for curve in [curve_y, curve_z] {
            for value in curve.as_flattened() {
                finite(*value, "Curve of the hinge")?;
            }
            let starts = curve.first().is_some_and(|p| p[0] == 0.0 && p[1] > 0.0);
            if !starts
                || curve.iter().any(|p| p[1] < 0.0)
                || curve.windows(2).any(|p| p[1][0] <= p[0][0])
            {
                return Err(invalid(
                    "Hinge: each curve starts at rotation 0 with some capacity, its rotations increase, and its ratios are not negative.",
                ));
            }
        }
        Ok(Self { params, greatest })
    }

    /// Data of the hinge.
    pub fn params(&self) -> &HingeParams {
        &self.params
    }

    /// Steepest loss of moment per radian about each axis, N·m. An elastic stiffness in
    /// series must exceed it for the hinge to have a single answer.
    pub fn steepest_loss(&self) -> [Real; 2] {
        let curves = [&self.params.curve_y, &self.params.curve_z];
        std::array::from_fn(|axis| {
            let slopes = curves[axis]
                .windows(2)
                .map(|p| (p[0][1] - p[1][1]) / (p[1][0] - p[0][0]));
            slopes.fold(0.0, Real::max) * self.greatest[axis]
        })
    }

    /// Capacity about each axis on the side of `sign`, and its slope along the axial force.
    fn capacity(&self, axial: Real, sign: [Real; 2]) -> [[Real; 2]; 2] {
        let points = &self.params.capacity;
        let value = |p: &HingeCapacity, axis: usize| {
            let sides = [p.about_y, p.about_z][axis];
            sides[usize::from(sign[axis] >= 0.0)]
        };
        let next = points.partition_point(|p| p.axial <= axial);
        std::array::from_fn(|axis| {
            let [mut capacity, mut slope] = if next == 0 {
                [value(&points[0], axis), 0.0]
            } else if next == points.len() {
                [value(&points[next - 1], axis), 0.0]
            } else {
                let (a, b) = (&points[next - 1], &points[next]);
                let slope = (value(b, axis) - value(a, axis)) / (b.axial - a.axial);
                [value(a, axis) + slope * (axial - a.axial), slope]
            };
            let least = LEAST * self.greatest[axis];
            if capacity < least {
                [capacity, slope] = [least, 0.0];
            }
            [capacity, slope]
        })
    }

    /// Part of the capacity left about each axis, and its slope along the rotation.
    fn left(&self, traveled: Real) -> [[Real; 2]; 2] {
        [
            along(&self.params.curve_y, traveled),
            along(&self.params.curve_z, traveled),
        ]
    }

    /// Relative length of the moments, 1 on the initial surface, and the part of the capacity
    /// left in their direction.
    fn measure(&self, m: [Real; 2], left: [[Real; 2]; 2]) -> [Real; 2] {
        let n = self.params.exponent;
        let most = m[0].max(m[1]);
        if most == 0.0 {
            return [0.0, 1.0];
        }
        let weight = m.map(|m| power(m / most, n));
        let total = weight[0] + weight[1];
        let ratio = (weight[0] * left[0][0] + weight[1] * left[1][0]) / total;
        [most * power(total, 1.0 / n), ratio.max(LEAST)]
    }

    /// Part of the current capacity that the moments take, for results: 1 while it turns.
    pub fn usage(&self, axial: Real, moment: [Real; 2], state: &[Real; HINGE_STATE]) -> Real {
        let capacity = self.capacity(axial, moment);
        let m = [0, 1].map(|a| moment[a].abs() / capacity[a][0]);
        let [length, ratio] = self.measure(m, self.left(state[2] + state[3]));
        length / ratio
    }

    /// Whether the moments stay on or inside the surface. The sum of both bounds their length
    /// from above and the greatest one from below, so most hinges need no power.
    fn holds(&self, m: [Real; 2], traveled: Real) -> bool {
        let left = self.left(traveled);
        let [y, z] = left.map(|[value, _]| value.max(LEAST));
        if m[0] + m[1] <= y.min(z) {
            return true;
        }
        if m[0].max(m[1]) > y.max(z) {
            return false;
        }
        let [length, ratio] = self.measure(m, left);
        length <= ratio
    }

    /// Moments for a total rotation in series with the elastic `stiffness` about each axis.
    ///
    /// The plastic rotation is `rotation − moment/stiffness`. Pure: it does not accept the
    /// history. ENG-E-0008 for values that are not finite.
    pub fn respond(
        &self,
        stiffness: [Real; 2],
        rotation: [Real; 2],
        axial: Real,
        committed: &[Real; HINGE_STATE],
    ) -> EResult<HingeResponse> {
        for value in committed.iter().chain(&rotation).chain([&axial]) {
            finite(*value, "Hinge")?;
        }
        let elastic = [0, 1].map(|a| stiffness[a] * (rotation[a] - committed[a]));
        let sign = elastic.map(|m| if m < 0.0 { -1.0 } else { 1.0 });
        let capacity = self.capacity(axial, elastic);
        let now = capacity.map(|[value, _]| value);
        let trial: [Real; 2] = [0, 1].map(|a| elastic[a].abs() / now[a]);
        if self.holds(trial, committed[2] + committed[3]) {
            return Ok(HingeResponse {
                moment: elastic,
                stiffness: [[stiffness[0], 0.0], [0.0, stiffness[1]]],
                axial: [0.0; 2],
                trial_state: *committed,
            });
        }
        let gain = [0, 1].map(|a| stiffness[a] / now[a] / now[a]);
        let turning = Turning {
            hinge: self,
            committed,
            sign,
            capacity: now,
            trial,
            gain,
        };
        let point = turning.solve()?;
        let (m, flow) = (point.m, point.flow);
        let flat = point.flat;
        let inverse = point.inverse;
        let along_flow = turning.along_flow(&point);
        let excess = |dm: [Real; 2], dflow: Real, dcapacity: [Real; 2]| {
            let [length, ratio] = turning.change(&point, dm, dflow, dcapacity);
            length - ratio
        };
        let per_flow = excess(along_flow, 1.0, [0.0; 2]);
        let derivative = |dtrial: [Real; 2], dgain: [Real; 2], dcapacity: [Real; 2]| {
            let direct = [0, 1].map(|a| inverse[a] * (dtrial[a] - flow * flat[a] * dgain[a]));
            let dflow = -excess(direct, 0.0, dcapacity) / per_flow;
            [0, 1].map(|a| {
                let dm = direct[a] + along_flow[a] * dflow;
                sign[a] * (now[a] * dm + m[a] * dcapacity[a])
            })
        };
        let columns = [0, 1].map(|axis| {
            let mut dtrial = [0.0; 2];
            dtrial[axis] = sign[axis] * stiffness[axis] / now[axis];
            derivative(dtrial, [0.0; 2], [0.0; 2])
        });
        let slope = [capacity[0][1], capacity[1][1]];
        let by_axial = if slope == [0.0; 2] {
            [0.0; 2]
        } else {
            derivative(
                [0, 1].map(|a| -trial[a] * slope[a] / now[a]),
                [0, 1].map(|a| -2.0 * gain[a] * slope[a] / now[a]),
                slope,
            )
        };
        let out = HingeResponse {
            moment: [0, 1].map(|a| sign[a] * m[a] * now[a]),
            stiffness: [0, 1].map(|i| [columns[0][i], columns[1][i]]),
            axial: by_axial,
            trial_state: point.state,
        };
        let numbers = out.moment.iter().chain(out.stiffness.as_flattened());
        for value in numbers.chain(&out.axial).chain(&out.trial_state) {
            finite(*value, "Hinge response")?;
        }
        Ok(out)
    }
}

/// A hinge beyond its surface. Flow `f` leaves the relative moments `m` that satisfy
/// `m + f·gain·mⁿ⁻¹ = trial`, and it is the one whose moments are on the surface.
struct Turning<'a> {
    hinge: &'a InteractionHinge,
    committed: &'a [Real; HINGE_STATE],
    sign: [Real; 2],
    capacity: [Real; 2],
    trial: [Real; 2],
    gain: [Real; 2],
}

/// What one amount of flow leaves.
struct Point {
    flow: Real,
    m: [Real; 2],
    /// `mⁿ⁻¹`, the normal of the surface, and its derivative.
    flat: [Real; 2],
    bend: [Real; 2],
    /// `∂m/∂trial`.
    inverse: [Real; 2],
    step: [Real; 2],
    state: [Real; HINGE_STATE],
    length: Real,
    ratio: Real,
    left: [[Real; 2]; 2],
}

impl Turning<'_> {
    fn at(&self, flow: Real, guess: [Real; 2]) -> Point {
        let n = self.hinge.params.exponent;
        let pull = self.gain.map(|gain| flow * gain);
        let found = [0, 1].map(|a| shrink(self.trial[a], pull[a], n, guess[a]));
        let (m, flat) = (found.map(|[m, _]| m), found.map(|[_, flat]| flat));
        let bend = [0, 1].map(|a| {
            if n == 2.0 {
                1.0
            } else if m[a] > 0.0 {
                (n - 1.0) * flat[a] / m[a]
            } else if n > 2.0 {
                0.0
            } else {
                Real::INFINITY
            }
        });
        let inverse = [0, 1].map(|a| {
            let lost = if pull[a] > 0.0 {
                pull[a] * bend[a]
            } else {
                0.0
            };
            1.0 / (1.0 + lost)
        });
        let committed = self.committed;
        let step = [0, 1].map(|a| self.sign[a] * flow * flat[a] / self.capacity[a]);
        let turned = [0, 1].map(|a| committed[a] + step[a]);
        let reached = size(turned).max(committed[2]);
        let repeated = size(step) - (reached - committed[2]);
        let repeated = committed[3] + self.hinge.params.repeated * repeated.max(0.0);
        let left = self.hinge.left(reached + repeated);
        // `m·mⁿ⁻¹` is the weight of each axis, so the length takes only one power more.
        let weight = [m[0] * flat[0], m[1] * flat[1]];
        let most = usize::from(m[1] > m[0]);
        let total = 1.0 + weight[1 - most] / weight[most];
        let mixed = left[most][0] + (left[1 - most][0] - left[most][0]) * (1.0 - 1.0 / total);
        Point {
            flow,
            m,
            flat,
            bend,
            inverse,
            step,
            state: [turned[0], turned[1], reached, repeated],
            length: m[most] * power(total, 1.0 / n),
            ratio: mixed.max(LEAST),
            left,
        }
    }

    /// Change of the moments for a unit of flow.
    fn along_flow(&self, p: &Point) -> [Real; 2] {
        [0, 1].map(|a| -p.inverse[a] * self.gain[a] * p.flat[a])
    }

    /// Changes of the length and of the ratio with the moments, the flow, and the capacity.
    fn change(&self, p: &Point, dm: [Real; 2], dflow: Real, dcapacity: [Real; 2]) -> [Real; 2] {
        let n = self.hinge.params.exponent;
        let total = p.m[0] * p.flat[0] + p.m[1] * p.flat[1];
        // An axis without moment does not change the length, nor the weights.
        let pushed = [0, 1].map(|a| if p.m[a] > 0.0 { p.flat[a] * dm[a] } else { 0.0 });
        let grown = (pushed[0] + pushed[1]) * p.length / total;
        if p.ratio <= LEAST {
            return [grown, 0.0];
        }
        let dstep = [0, 1].map(|a| {
            let dflat = if p.m[a] > 0.0 || n == 2.0 {
                p.bend[a] * dm[a]
            } else {
                0.0
            };
            let moved = self.sign[a] * (dflow * p.flat[a] + p.flow * dflat);
            (moved - p.step[a] * dcapacity[a]) / self.capacity[a]
        });
        let rate = |v: [Real; 2]| {
            let length = size(v);
            if length > 0.0 {
                (v[0] * dstep[0] + v[1] * dstep[1]) / length
            } else {
                0.0
            }
        };
        let [first, second, reached, repeated] = p.state;
        let further = reached > self.committed[2];
        let reach = if further { rate([first, second]) } else { 0.0 };
        let again = if repeated > self.committed[3] {
            self.hinge.params.repeated * (rate(p.step) - reach)
        } else {
            0.0
        };
        let left: Real = (0..2)
            .map(|a| {
                let [value, slope] = p.left[a];
                n * pushed[a] * (value - p.ratio) + p.m[a] * p.flat[a] * slope * (reach + again)
            })
            .sum();
        [grown, left / total]
    }

    /// Newton from the flow that returns both moments to nothing if the surface stays, kept
    /// between a flow too short and one too long. It looks for equal
    /// inverses of the length and the ratio: that of the length is almost straight, also far
    /// from the surface.
    fn solve(&self) -> EResult<Point> {
        // Flow and `length − ratio` of both ends.
        let (mut low, mut high) = (None, None);
        let most = [0, 1].map(|a| self.trial[a] / self.gain[a]);
        let mut point = self.at(most[0].max(most[1]), self.trial);
        let mut chord = false;
        for _ in 0..200 {
            let excess = point.length - point.ratio;
            if excess.abs() <= 1e-15 {
                break;
            }
            let flow = point.flow;
            if excess <= 0.0 {
                high = Some((flow, excess));
            } else {
                low = Some((flow, excess));
            }
            let along = self.along_flow(&point);
            let [length, ratio] = self.change(&point, along, 1.0, [0.0; 2]);
            let [dlength, dratio] = [length / point.length, ratio / point.ratio];
            let slope = dlength * point.ratio - dratio * point.length;
            let mut next = flow - excess / slope;
            let least = low.map_or(0.0, |(flow, _)| flow);
            let inside = |v: Real| v > least && high.is_none_or(|(flow, _)| v < flow);
            if inside(next) {
                chord = false;
            } else if let Some((far, below)) = high {
                // The chord, which finds a hinge that hardly turns, and half if it repeats.
                let (near, above) = *low.get_or_insert_with(|| {
                    let start = self.at(0.0, self.trial);
                    (0.0, start.length - start.ratio)
                });
                next = far - below * (far - near) / (below - above);
                if chord || !(next > near && next < far) {
                    next = 0.5 * (near + far);
                }
                chord = !chord;
            } else {
                next = finite(4.0 * flow, "Flow of the hinge")?;
            }
            if (next - flow).abs() <= 1e-16 * flow {
                break;
            }
            let guess = [0, 1].map(|a| point.m[a] + along[a] * (next - flow));
            point = self.at(next, guess);
        }
        Ok(point)
    }
}

fn size([y, z]: [Real; 2]) -> Real {
    math::sqrt(y * y + z * z)
}

/// Value and slope of straight segments, constant beyond the last point.
fn along(curve: &[[Real; 2]], at: Real) -> [Real; 2] {
    let next = curve.partition_point(|p| p[0] <= at);
    match (next.checked_sub(1).map(|i| curve[i]), curve.get(next)) {
        (Some(a), Some(b)) => {
            let (rise, run) = (b[1] - a[1], b[0] - a[0]);
            [a[1] + rise * (at - a[0]) / run, rise / run]
        }
        (Some(a), None) => [a[1], 0.0],
        (None, _) => [curve.first().map_or(1.0, |p| p[1]), 0.0],
    }
}

fn power(base: Real, exponent: Real) -> Real {
    if exponent == 1.0 {
        base
    } else if exponent == 2.0 {
        base * base
    } else {
        math::powf(base, exponent)
    }
}

/// Root m of `m + pull · mⁿ⁻¹ = trial` between 0 and `trial`, and its `mⁿ⁻¹`; the left side
/// only grows.
fn shrink(trial: Real, pull: Real, n: Real, guess: Real) -> [Real; 2] {
    if trial == 0.0 {
        return [0.0; 2];
    }
    if n == 2.0 {
        let m = trial / (1.0 + pull);
        return [m, m];
    }
    if pull == 0.0 {
        return [trial, power(trial, n - 1.0)];
    }
    let (mut low, mut high) = (0.0, trial);
    let mut m = if guess > 0.0 && guess < trial {
        guess
    } else {
        trial / (1.0 + pull)
    };
    let mut flat = power(m, n - 1.0);
    for _ in 0..200 {
        let error = m + pull * flat - trial;
        if error > 0.0 {
            high = m;
        } else {
            low = m;
        }
        let bend = (n - 1.0) * flat / m;
        let step = -error / (1.0 + pull * bend);
        // What the step leaves is of the order of its square.
        if step.abs() <= 1e-9 * m {
            return [m + step, flat + bend * step];
        }
        let mut next = m + step;
        if !(next > low && next < high) {
            next = 0.5 * (low + high);
        }
        if next == low || next == high {
            break;
        }
        m = next;
        flat = power(m, n - 1.0);
    }
    [m, flat]
}
