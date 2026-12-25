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

    /// Part of the capacity left for the direction of the relative moments `m`.
    fn ratio(&self, m: [Real; 2], traveled: Real) -> Real {
        let n = self.params.exponent;
        let weight = m.map(|m| math::powf(m, n));
        let total = weight[0] + weight[1];
        let curves = [&self.params.curve_y, &self.params.curve_z];
        let mut ratio = 0.0;
        for (weight, curve) in weight.iter().zip(curves) {
            if *weight > 0.0 {
                ratio += weight / total * along(curve, traveled);
            }
        }
        ratio.max(LEAST)
    }

    /// Relative length of the moments: 1 on the initial surface.
    fn length(&self, m: [Real; 2]) -> Real {
        let n = self.params.exponent;
        let most = m[0].max(m[1]);
        if most == 0.0 {
            return 0.0;
        }
        let sum: Real = m.iter().map(|m| math::powf(m / most, n)).sum();
        most * math::powf(sum, 1.0 / n)
    }

    /// Part of the current capacity that the moments take, for results: 1 while it turns.
    pub fn usage(&self, axial: Real, moment: [Real; 2], state: &[Real; HINGE_STATE]) -> Real {
        let capacity = self.capacity(axial, moment);
        let m = [0, 1].map(|a| moment[a].abs() / capacity[a][0]);
        if m == [0.0; 2] {
            return 0.0;
        }
        self.length(m) / self.ratio(m, state[2] + state[3])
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
        let n = self.params.exponent;
        let elastic = [0, 1].map(|a| stiffness[a] * (rotation[a] - committed[a]));
        let sign = elastic.map(|m| if m < 0.0 { -1.0 } else { 1.0 });
        let capacity = self.capacity(axial, elastic);
        let trial: [Real; 2] = [0, 1].map(|a| elastic[a].abs() / capacity[a][0]);
        let gain = [0, 1].map(|a| stiffness[a] / capacity[a][0] / capacity[a][0]);
        let old = committed[2] + committed[3];
        if self.length(trial) <= self.ratio(trial, old) || trial == [0.0; 2] {
            return Ok(HingeResponse {
                moment: elastic,
                stiffness: [[stiffness[0], 0.0], [0.0, stiffness[1]]],
                axial: [0.0; 2],
                trial_state: *committed,
            });
        }
        // Moments, plastic rotation, and history for one amount of flow.
        let relative = |flow: Real| [0, 1].map(|a| shrink(trial[a], flow * gain[a], n));
        let after = |m: [Real; 2], flow: Real, capacity: [Real; 2]| -> [Real; HINGE_STATE] {
            let step = [0, 1].map(|a| sign[a] * flow * power(m[a], n - 1.0) / capacity[a]);
            let turned = [0, 1].map(|a| committed[a] + step[a]);
            let reached = math::hypot(turned[0], turned[1]).max(committed[2]);
            let repeated = math::hypot(step[0], step[1]) - (reached - committed[2]);
            let repeated = committed[3] + self.params.repeated * repeated.max(0.0);
            [turned[0], turned[1], reached, repeated]
        };
        let left = |m: [Real; 2], flow: Real, capacity: [Real; 2]| {
            let state = after(m, flow, capacity);
            self.ratio(m, state[2] + state[3])
        };
        let now = [capacity[0][0], capacity[1][0]];
        let excess = |flow: Real| {
            let m = relative(flow);
            self.length(m) - left(m, flow, now)
        };
        // The flow that returns both moments to nothing bounds the answer.
        let mut high = [0, 1]
            .map(|a| trial[a] / gain[a])
            .iter()
            .fold(0.0, |m: Real, v| m.max(*v));
        let (mut low, mut above) = (0.0, excess(0.0));
        let mut below = excess(high);
        while below > 0.0 {
            (low, above) = (high, below);
            high *= 4.0;
            below = excess(high);
            finite(high, "Flow of the hinge")?;
        }
        // Regula falsi that halves the weight of an end that stays (Illinois).
        let mut flow = high;
        let mut side = 0;
        for _ in 0..200 {
            flow = high - below * (high - low) / (below - above);
            if !(low..=high).contains(&flow) {
                flow = 0.5 * (low + high);
            }
            let value = excess(flow);
            if value.abs() <= 1e-15 || high - low <= 1e-15 * high {
                break;
            }
            if value > 0.0 {
                (low, above) = (flow, value);
                if side == 1 {
                    below *= 0.5;
                }
                side = 1;
            } else {
                (high, below) = (flow, value);
                if side == -1 {
                    above *= 0.5;
                }
                side = -1;
            }
        }
        let m = relative(flow);
        let length = self.length(m);
        let state = after(m, flow, now);

        // Derivatives of `length(m) = ratio(m, flow)` with the moments that the flow leaves.
        let flat = m.map(|m| power(m, n - 1.0));
        let inverse = [0, 1].map(|a| {
            if m[a] > 0.0 {
                1.0 / (1.0 + flow * gain[a] * (n - 1.0) * power(m[a], n - 2.0))
            } else if n >= 2.0 {
                1.0
            } else {
                0.0
            }
        });
        let along_flow = [0, 1].map(|a| -inverse[a] * gain[a] * flat[a]);
        let change = |dm: [Real; 2], dflow: Real, dcapacity: [Real; 2]| {
            // The ratio is made of straight pieces, so a small difference is enough.
            let size = [
                dm[0].abs() / length,
                dm[1].abs() / length,
                dflow.abs() / flow.max(LEAST * high),
                dcapacity[0].abs() / now[0],
                dcapacity[1].abs() / now[1],
            ];
            let h = 1e-6 / size.into_iter().fold(0.0, Real::max).max(1e-300);
            let at = |h: Real| {
                left(
                    [0, 1].map(|a| (m[a] + h * dm[a]).max(0.0)),
                    (flow + h * dflow).max(0.0),
                    [0, 1].map(|a| now[a] + h * dcapacity[a]),
                )
            };
            let grown: Real = (0..2).map(|a| power(m[a] / length, n - 1.0) * dm[a]).sum();
            grown - (at(h) - at(-h)) / (2.0 * h)
        };
        let per_flow = change(along_flow, 1.0, [0.0; 2]);
        let derivative = |dtrial: [Real; 2], dgain: [Real; 2], dcapacity: [Real; 2]| {
            let direct = [0, 1].map(|a| inverse[a] * (dtrial[a] - flow * flat[a] * dgain[a]));
            let dflow = -change(direct, 0.0, dcapacity) / per_flow;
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
            trial_state: state,
        };
        let numbers = out.moment.iter().chain(out.stiffness.as_flattened());
        for value in numbers.chain(&out.axial).chain(&out.trial_state) {
            finite(*value, "Hinge response")?;
        }
        Ok(out)
    }
}

/// Value of straight segments, constant beyond the last point.
fn along(curve: &[[Real; 2]], at: Real) -> Real {
    let next = curve.partition_point(|p| p[0] <= at);
    match (next.checked_sub(1).map(|i| curve[i]), curve.get(next)) {
        (Some(a), Some(b)) => a[1] + (b[1] - a[1]) * (at - a[0]) / (b[0] - a[0]),
        (Some(a), None) => a[1],
        (None, _) => curve.first().map_or(1.0, |p| p[1]),
    }
}

fn power(base: Real, exponent: Real) -> Real {
    if exponent == 1.0 {
        base
    } else if exponent == 0.0 {
        1.0
    } else {
        math::powf(base, exponent)
    }
}

/// Root m of `m + pull · m^(n−1) = trial` between 0 and `trial`; the left side only grows.
fn shrink(trial: Real, pull: Real, n: Real) -> Real {
    if trial == 0.0 {
        return 0.0;
    }
    if n == 2.0 {
        return trial / (1.0 + pull);
    }
    let (mut low, mut high) = (0.0, trial);
    let mut m = trial / (1.0 + pull);
    for _ in 0..200 {
        let error = m + pull * math::powf(m, n - 1.0) - trial;
        if error > 0.0 {
            high = m;
        } else {
            low = m;
        }
        let slope = 1.0 + pull * (n - 1.0) * math::powf(m, n - 2.0);
        let mut next = m - error / slope;
        if !(next > low && next < high) {
            next = 0.5 * (low + high);
        }
        if (next - m).abs() <= 1e-16 * trial || next == low || next == high {
            return next;
        }
        m = next;
    }
    m
}
