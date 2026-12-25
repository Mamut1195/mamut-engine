//! Exact elastic cable hung from its two ends under a uniform load.
//!
//! # Equations
//! Let `s` measure the unstressed cable from its middle, `L` be the unstressed length, `w` the
//! load per unstressed length, and `M` the tension at the middle. Equilibrium gives the tension
//! `T(s) = M − w s`, and `dr/ds = T/|T| + T/EA` gives the chord between the ends:
//!
//! `d = M L/EA + ∫ T/|T| ds`.
//!
//! With `H` and `V` the parts of `M` across and along the load, and `S` the sum of the tensions
//! at both ends, the integral is, without any subtraction of nearly equal numbers,
//!
//! `across = H (2/w) atanh(w L/S)`, `along = 2 V L/S`.
//!
//! So a cable as straight as a bar and one that hangs almost folded use the same expressions.
//! `d(M)` is the gradient of a convex energy, so Newton's method with a bounded step finds the
//! only solution from any start. Its derivative is the flexibility, whose inverse is the exact
//! tangent. Derivation in `provenance/ENG-ELM-013.md`.
//!
//! # Limits
//! No bending stiffness, linear elasticity, and a load that is constant in size and direction
//! per unit of unstressed length. The difference with a load per stretched length, as of wind,
//! is the strain, usually below 0.3 %.
use crate::vector::{add, apply, cross, dot, finite_vector, in_axes, norm, scale, sub, Vector};
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

/// Greatest length over the chord of a cable cut for a force.
const SLACKEST: Real = 10.0;

/// Cable before it is hung: how long and stiff it is, and what it carries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cable {
    unstressed_length: Real,
    ea: Real,
    load: Vector,
}

impl Cable {
    /// Cable of `unstressed_length` m and axial stiffness `ea` N, with a load in N per meter of
    /// unstressed length, in global axes. Without load it is a straight string.
    pub fn new(unstressed_length: Real, ea: Real, load: [Real; 3]) -> EResult<Self> {
        positive(unstressed_length, "Unstressed length of the cable (m)")?;
        positive(ea, "Axial stiffness EA of the cable (N)")?;
        finite_vector(load, "Load of the cable (N/m)")?;
        Ok(Self {
            unstressed_length,
            ea,
            load,
        })
    }

    /// Cable that, hung between ends `chord` apart, has a tension whose component along the unit
    /// vector `direction` is `tension` N. `direction` must be across the load, so that this
    /// component is the same all along the cable, as the horizontal tension under own weight.
    ///
    /// `ENG-E-0010` without load, with a direction along the load, or if the chord does not
    /// advance in that direction.
    pub fn from_tension(
        chord: [Real; 3],
        ea: Real,
        load: [Real; 3],
        direction: [Real; 3],
        tension: Real,
    ) -> EResult<Self> {
        let cable = Self::new(1.0, ea, load)?;
        positive(tension, "Tension of the cable (N)")?;
        finite_vector(chord, "Chord (m)")?;
        finite_vector(direction, "Direction of the tension")?;
        let plane = Plane::new(chord, load);
        let part = dot(&plane.across, &direction);
        if plane.weight == 0.0
            || dot(&direction, &plane.along).abs() > 1e-9
            || (norm(direction) - 1.0).abs() > 1e-9
            || part <= 1e-9
            || plane.d_across <= 0.0
        {
            return Err(invalid(
                "Cable from its tension: it needs a load, a chord that is not parallel to it, and \
                 a unit direction across the load in which the chord advances.",
            ));
        }
        let target = tension / part;
        // Inextensible catenary with that tension, less its stretch.
        let half = plane.weight * plane.d_across / (2.0 * target);
        let along = 0.5 * plane.weight * plane.d_along / math::tanh(half);
        let level = plane.d_across * (math::sinh(half) / half);
        let length = math::hypot(plane.d_along, level) / (1.0 + math::hypot(target, along) / ea);
        finite(length, "Length of a cable with so small a tension (m)")?;
        cable.cut(chord, plane.across, target, length)
    }

    /// Cable that, hung between ends `chord` apart, has at its middle a tension whose component
    /// along the chord is `force` N. Unlike [`Self::from_tension`], it takes any chord and also a
    /// cable without load, of which `force` is the whole tension.
    ///
    /// `ENG-E-0010` for a chord without length, or a force so small that no length gives it or only
    /// one over ten times the chord.
    pub fn from_force(chord: [Real; 3], ea: Real, load: [Real; 3], force: Real) -> EResult<Self> {
        let cable = Self::new(1.0, ea, load)?;
        positive(force, "Force of the cable (N)")?;
        let distance = positive(norm(finite_vector(chord, "Chord (m)")?), "Chord (m)")?;
        let straight = distance / (1.0 + force / ea);
        if load == [0.0; 3] {
            return Self::new(straight, ea, load);
        }
        let axis = scale(chord, 1.0 / distance);
        // The sag only makes it longer, so the search starts at its left.
        let small = "Cable from its force: it is too small for its load; give a greater one, or \
                     its unstressed length.";
        let found = cable
            .cut(chord, axis, force, straight)
            .map_err(|_| invalid(small))?;
        let reached = dot(&found.hang(chord)?.middle, &axis);
        if (reached - force).abs() > 1e-6 * force || found.unstressed_length > SLACKEST * distance {
            return Err(invalid(small));
        }
        Ok(found)
    }

    /// The same cable with the length for which the component of the tension at its middle along
    /// the unit vector `axis` is `target`; the search starts at `length`.
    fn cut(self, chord: Vector, axis: Vector, target: Real, mut length: Real) -> EResult<Self> {
        let Self { ea, load, .. } = self;
        // The tension decreases with the length.
        let (mut low, mut high) = (0.0, Real::INFINITY);
        let mut last = Real::INFINITY;
        for _ in 0..100 {
            let hung = Self {
                unstressed_length: length,
                ..self
            }
            .hang(chord)?;
            let error = dot(&hung.middle, &axis) - target;
            if error > 0.0 {
                low = length;
            } else {
                high = length;
            }
            let slope = dot(&hung.length_rate(), &axis);
            let mut next = length - error / slope;
            let newton = next > low && next < high;
            if !newton {
                next = if high.is_finite() {
                    low + (high - low) / 2.0
                } else {
                    2.0 * length
                };
            }
            let step = (next - length).abs();
            length = next;
            if step <= 4.0 * Real::EPSILON * length || (newton && step >= last && step <= 1e-12) {
                break;
            }
            last = step;
        }
        Self::new(length, ea, load)
    }

    /// The same cable with another load, N per meter of unstressed length.
    pub fn with_load(self, load: [Real; 3]) -> EResult<Self> {
        Self::new(self.unstressed_length, self.ea, load)
    }

    /// The same cable after a strain that needs no force: `α ΔT`, or a permanent elongation.
    /// The total load does not change.
    pub fn elongated(self, strain: Real) -> EResult<Self> {
        let factor = positive(1.0 + strain, "One plus the free strain of the cable")?;
        Self::new(
            self.unstressed_length * factor,
            self.ea,
            scale(self.load, 1.0 / factor),
        )
    }

    /// Length without force, m.
    pub fn unstressed_length(&self) -> Real {
        self.unstressed_length
    }

    /// Axial stiffness, N.
    pub fn ea(&self) -> Real {
        self.ea
    }

    /// Load per unstressed length, N/m.
    pub fn load(&self) -> [Real; 3] {
        self.load
    }

    /// Equilibrium with the second end at `chord` m from the first.
    ///
    /// A cable without load and longer than its chord is slack: it has no force and no
    /// stiffness. `ENG-E-0007` if the iteration does not end, which no valid input should cause.
    pub fn hang(&self, chord: [Real; 3]) -> EResult<Catenary> {
        finite_vector(chord, "Chord of the cable (m)")?;
        let plane = Plane::new(chord, self.load);
        let length = self.unstressed_length;
        let middle = if plane.weight == 0.0 {
            let distance = norm(chord);
            if distance > length {
                scale(chord, self.ea * ((distance - length) / length) / distance)
            } else {
                [0.0; 3]
            }
        } else {
            let [h, v] = self.solve(&plane)?;
            add(scale(plane.across, h), scale(plane.along, v))
        };
        finite_vector(middle, "Tension of the cable (N)")?;
        Ok(Catenary {
            cable: *self,
            chord,
            middle,
        })
    }

    /// Parts across and along the load of the tension at the middle.
    fn solve(&self, plane: &Plane) -> EResult<[Real; 2]> {
        let (length, ea) = (self.unstressed_length, self.ea);
        let (d, e) = (plane.d_across, plane.d_along);
        let total = plane.weight * length;
        if d == 0.0 {
            // Parallel to the load: folded between its ends, or straight and stretched.
            let folded = e / (length / ea + 2.0 / plane.weight);
            let v = if 2.0 * folded.abs() <= total {
                folded
            } else {
                e.signum() * ea * ((e.abs() - length) / length)
            };
            return Ok([0.0, v]);
        }
        let [mut h, mut v] = self.guess(plane);
        let error = |h: Real, v: Real| {
            let [across, along] = Curve::new(h, v, total, length).chord(ea);
            [d - across, e - along]
        };
        let size = length + math::hypot(d, e);
        let mut r = error(h, v);
        let mut last = Real::INFINITY;
        for _ in 0..200 {
            let f = Curve::new(h, v, total, length).flexibility(ea);
            let det = f.across * f.along - f.mixed * f.mixed;
            let dh = (f.along * r[0] - f.mixed * r[1]) / det;
            let dv = (f.across * r[1] - f.mixed * r[0]) / det;
            // The part across the load stays positive.
            let mut part: Real = if h + dh > 0.0 { 1.0 } else { 0.9 * h / -dh };
            let start = dh * r[0] + dv * r[1];
            let mut next = error(h + part * dh, v + part * dv);
            // The energy is convex: the step is too long if its slope has changed sign.
            let settled = math::hypot(r[0], r[1]) <= 1e-12 * size;
            for _ in 0..60 {
                if settled {
                    break;
                }
                let slope = dh * next[0] + dv * next[1];
                if slope >= -0.5 * start || !start.is_finite() {
                    break;
                }
                part *= (start / (start - slope)).clamp(0.1, 0.9);
                next = error(h + part * dh, v + part * dv);
            }
            h += part * dh;
            v += part * dv;
            r = next;
            let step = (dh / h).abs().max(dv.abs() / math::hypot(h, v));
            if !step.is_finite() {
                break;
            }
            // Then only rounding moves it.
            if step <= 4.0 * Real::EPSILON || (settled && step >= 0.5 * last) {
                return Ok([h, v]);
            }
            last = step;
        }
        Err(EngineError::new(
            "ENG-E-0007",
            "Cable: no equilibrium was found; check that its length, chord, stiffness, and load \
             have the right units.",
        ))
    }

    /// Inextensible catenary if the cable is long, and the stretched parabola if it is tight.
    fn guess(&self, plane: &Plane) -> [Real; 2] {
        let (length, ea) = (self.unstressed_length, self.ea);
        let (d, e) = (plane.d_across, plane.d_along);
        let distance = math::hypot(d, e);
        let side = plane.weight * length * (d / distance);
        let pull =
            ea * ((distance - length) / length).max(0.0) + math::cbrt(ea * side * side / 24.0);
        let tight = [pull * d / distance, pull * e / distance];
        if length <= distance {
            return tight;
        }
        // sinh λ/λ of the inextensible cable.
        let ratio = math::sqrt((length - e) * (length + e)) / d;
        let mut half = math::sqrt(6.0 * (ratio - 1.0));
        if ratio > 1.5 {
            for _ in 0..8 {
                half = math::asinh(ratio * half);
            }
        }
        let loose = [
            plane.weight * d / (2.0 * half),
            0.5 * plane.weight * e / math::tanh(half),
        ];
        // Stretching always relieves the tension that either of the two supposes.
        if math::hypot(loose[0], loose[1]) < pull {
            loose
        } else {
            tight
        }
    }
}

/// Plane of the chord and the load, with the chord in it.
struct Plane {
    across: Vector,
    along: Vector,
    d_across: Real,
    d_along: Real,
    weight: Real,
}

impl Plane {
    fn new(chord: Vector, load: Vector) -> Self {
        let weight = norm(load);
        let along = if weight > 0.0 {
            load.map(|v| v / weight)
        } else {
            [0.0, 0.0, -1.0]
        };
        let d_along = dot(&chord, &along);
        let side = sub(chord, scale(along, d_along));
        let mut d_across = norm(side);
        // Rounding of the projection of a chord parallel to the load.
        if d_across <= 2.0 * Real::EPSILON * d_along.abs() {
            d_across = 0.0;
        }
        let across = if d_across > 0.0 {
            side.map(|v| v / d_across)
        } else {
            // Any direction across the load.
            let axis = if along[0].abs() < 0.6 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            let side = cross(along, axis);
            scale(side, 1.0 / norm(side))
        };
        Self {
            across,
            along,
            d_across,
            d_along,
            weight,
        }
    }
}

/// Eight-point Gauss rule on [−1, 1], one half of it.
const GAUSS: [(Real, Real); 4] = [
    (0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (0.796_666_477_413_626_7, 0.222_381_034_453_374_48),
    (0.960_289_856_497_536_3, 0.101_228_536_290_376_26),
];

/// Tension along a cable in the plane of its load: `(h, v − w s)`.
struct Curve {
    h: Real,
    v: Real,
    /// Load of the whole length.
    total: Real,
    length: Real,
    /// Parts along the load, opposite to it and with it, at the last and first ends.
    a: Real,
    b: Real,
    ta: Real,
    tb: Real,
}

/// Derivatives of the chord with respect to the tension at the middle.
struct Flexibility {
    across: Real,
    along: Real,
    mixed: Real,
    /// Out of the plane.
    normal: Real,
}

/// Derivatives of the chord with respect to the load, times −1.
struct LoadFlexibility {
    across: Real,
    along: Real,
    mixed: Real,
    normal: Real,
}

impl Curve {
    fn new(h: Real, v: Real, total: Real, length: Real) -> Self {
        let (a, b) = (v - total / 2.0, v + total / 2.0);
        Self {
            h,
            v,
            total,
            length,
            a,
            b,
            ta: math::hypot(h, a),
            tb: math::hypot(h, b),
        }
    }

    fn sum(&self) -> Real {
        self.ta + self.tb
    }

    /// `∫ ds/T`; infinite for a cable that folds.
    fn inverse(&self) -> Real {
        let sum = self.sum();
        let x = self.total / sum;
        if x == 0.0 {
            return 2.0 * self.length / sum;
        }
        let angle = if x < 0.5 {
            math::atanh(x)
        } else {
            // 1 − x without cancellation.
            let square = self.h * self.h;
            let end = if self.b > 0.0 {
                square / (self.tb + self.b)
            } else {
                self.tb - self.b
            };
            let start = if self.a < 0.0 {
                square / (self.ta - self.a)
            } else {
                self.ta + self.a
            };
            0.5 * math::ln((sum + self.total) / (end + start))
        };
        2.0 * self.length / sum * (angle / x)
    }

    fn chord(&self, ea: Real) -> [Real; 2] {
        let across = if self.h == 0.0 {
            0.0
        } else {
            self.h * (self.length / ea + self.inverse())
        };
        [
            across,
            self.v * (self.length / ea + 2.0 * self.length / self.sum()),
        ]
    }

    /// The tension changes little along the cable, so quadrature is good to about 1e-14 and
    /// the closed integrals of the derivatives would lose digits.
    fn gentle(&self) -> bool {
        let least = if self.a < 0.0 && self.b > 0.0 {
            self.h
        } else {
            self.ta.min(self.tb)
        };
        2.0 * self.total <= least
    }

    /// `∫ f(s, h/T, (v − w s)/T, T) ds`.
    fn integrate<const N: usize>(
        &self,
        f: impl Fn(Real, Real, Real, Real) -> [Real; N],
    ) -> [Real; N] {
        let mut out = [0.0; N];
        for (x, weight) in GAUSS {
            for x in [-x, x] {
                let u = self.v - self.total * x / 2.0;
                let t = math::hypot(self.h, u);
                let values = f(x * self.length / 2.0, self.h / t, u / t, t);
                for (out, value) in out.iter_mut().zip(values) {
                    *out += weight * self.length / 2.0 * value;
                }
            }
        }
        out
    }

    /// `∫ h²/T³ ds` and `∫ h (v − w s)/T³ ds`.
    fn cubes(&self) -> [Real; 2] {
        let product = self.ta * self.tb;
        let square = if self.a * self.b > 0.0 {
            self.h * self.h * self.length * (self.a + self.b)
                / (product * (self.b * self.ta + self.a * self.tb))
        } else {
            self.length * ((self.b * self.ta - self.a * self.tb) / (self.b - self.a)) / product
        };
        let mixed = self.h * 2.0 * self.v * self.length / (self.sum() * product);
        if product == 0.0 {
            // One end without tension in a cable parallel to its load.
            return [0.0, 0.0];
        }
        [square, mixed]
    }

    fn flexibility(&self, ea: Real) -> Flexibility {
        let elastic = self.length / ea;
        let normal = self.inverse();
        let [across, along, mixed] = if self.gentle() {
            self.integrate(|_, x, y, t| [y * y / t, x * x / t, -x * y / t])
        } else {
            let [square, mixed] = self.cubes();
            [normal - square, square, -mixed]
        };
        Flexibility {
            across: elastic + across,
            along: elastic + along,
            mixed,
            normal: elastic + normal,
        }
    }

    fn load_flexibility(&self) -> LoadFlexibility {
        let [across, along, mixed, normal] = if self.gentle() {
            self.integrate(|s, x, y, t| [s * y * y / t, s * x * x / t, -s * x * y / t, s / t])
        } else {
            // s = (v − u)/w turns each integral into those of the flexibility.
            let weight = self.total / self.length;
            let inverse = self.inverse();
            let [square, product] = self.cubes();
            let direction = 2.0 * self.v * self.length / self.sum();
            let normal = (self.v * inverse - direction) / weight;
            let along = (self.v * square - self.h * product) / weight;
            let mixed = (self.v * product - self.h * (inverse - square)) / weight;
            [normal - along, along, -mixed, normal]
        };
        LoadFlexibility {
            across,
            along,
            mixed,
            normal,
        }
    }

    /// `∫ T ds`.
    fn mean_times_length(&self) -> Real {
        let sum = self.sum();
        if sum == 0.0 {
            return 0.0;
        }
        let turned = if self.h == 0.0 {
            0.0
        } else {
            self.h * self.h * self.inverse()
        };
        0.5 * (self.length * (sum / 2.0 + 2.0 * self.v * self.v / sum) + turned)
    }
}

/// Point of a hung cable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CablePoint {
    /// Position from the first end, m.
    pub position: [Real; 3],
    /// Force that the cable beyond this point makes on the cable before it, N. Its direction is
    /// that of the cable.
    pub tension: [Real; 3],
}

/// Greatest distance from the chord to the cable, measured along the load.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sag {
    /// Distance along the load, m.
    pub depth: Real,
    /// Unstressed length up to the point over the total.
    pub fraction: Real,
    /// The point, where the cable is parallel to the chord.
    pub point: CablePoint,
}

/// A [`Cable`] in equilibrium between its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Catenary {
    cable: Cable,
    chord: Vector,
    middle: Vector,
}

impl Catenary {
    /// The cable that was hung.
    pub fn cable(&self) -> Cable {
        self.cable
    }

    /// From the first end to the second, m.
    pub fn chord(&self) -> [Real; 3] {
        self.chord
    }

    /// Tension at the middle of the unstressed length, N. Its part across the load is the same
    /// all along the cable.
    pub fn middle_tension(&self) -> [Real; 3] {
        self.middle
    }

    /// Tension at the first and second ends, N, both in the sense from the first to the second.
    /// The support holds the first end with minus the first and the second with the second.
    pub fn end_tensions(&self) -> [[Real; 3]; 2] {
        let half = scale(self.cable.load, self.cable.unstressed_length / 2.0);
        [add(self.middle, half), sub(self.middle, half)]
    }

    /// Whether it has no force because it has no load and is longer than its chord.
    pub fn is_slack(&self) -> bool {
        self.middle == [0.0; 3] && self.cable.load == [0.0; 3]
    }

    /// Length with its forces, m.
    pub fn stretched_length(&self) -> Real {
        let (_, curve) = self.curve();
        self.cable.unstressed_length + curve.mean_times_length() / self.cable.ea
    }

    /// Mean of the tension over the unstressed length, N.
    pub fn mean_tension(&self) -> Real {
        self.curve().1.mean_times_length() / self.cable.unstressed_length
    }

    /// Point at a `fraction` of the unstressed length, from 0 to 1.
    pub fn point(&self, fraction: Real) -> EResult<CablePoint> {
        finite(fraction, "Fraction of the cable")?;
        if !(0.0..=1.0).contains(&fraction) {
            return Err(invalid("Fraction of the cable: it goes from 0 to 1."));
        }
        Ok(self.at(fraction))
    }

    fn at(&self, fraction: Real) -> CablePoint {
        let Cable {
            unstressed_length,
            ea,
            load,
        } = self.cable;
        let [start, _] = self.end_tensions();
        let length = fraction * unstressed_length;
        // The part before the point is a cable whose middle tension is known.
        let middle = sub(start, scale(load, length / 2.0));
        let position = if self.is_slack() {
            scale(self.chord, fraction)
        } else {
            let plane = Plane::new(middle, load);
            let curve = Curve::new(plane.d_across, plane.d_along, plane.weight * length, length);
            let [across, along] = if length == 0.0 {
                [0.0; 2]
            } else {
                curve.chord(ea)
            };
            add(scale(plane.across, across), scale(plane.along, along))
        };
        CablePoint {
            position,
            tension: sub(start, scale(load, length)),
        }
    }

    /// Point farthest in the direction of the load, where the tension is least: the lowest one
    /// under own weight. It is an end if the cable does not turn between them. With no load, the
    /// middle.
    pub fn farthest(&self) -> CablePoint {
        let weight = norm(self.cable.load);
        if weight == 0.0 {
            return self.at(0.5);
        }
        let along = dot(&self.middle, &self.cable.load) / weight;
        self.at((0.5 + along / weight / self.cable.unstressed_length).clamp(0.0, 1.0))
    }

    /// Point of least `z`, the vertical, also with a load that is not vertical, as with wind.
    pub fn lowest(&self) -> CablePoint {
        let down = -self.cable.load[2];
        if down <= 0.0 {
            return self.at(if self.chord[2] < 0.0 { 1.0 } else { 0.0 });
        }
        let level = self.middle[2] / (down * self.cable.unstressed_length);
        self.at((0.5 - level).clamp(0.0, 1.0))
    }

    /// Sag from the chord along the load. `None` without load or if the chord is parallel to it.
    pub fn sag(&self) -> Option<Sag> {
        let plane = Plane::new(self.chord, self.cable.load);
        if plane.weight == 0.0 || plane.d_across == 0.0 {
            return None;
        }
        let slope = plane.d_along / plane.d_across;
        let h = dot(&self.middle, &plane.across);
        let v = dot(&self.middle, &plane.along);
        let s = (v - h * slope) / plane.weight;
        let fraction = (0.5 + s / self.cable.unstressed_length).clamp(0.0, 1.0);
        let point = self.at(fraction);
        let depth =
            dot(&point.position, &plane.along) - dot(&point.position, &plane.across) * slope;
        Some(Sag {
            depth,
            fraction,
            point,
        })
    }

    /// Derivative of the tension at the second end with respect to its position, N/m: the exact
    /// tangent, symmetric. The four blocks of the element are this one with signs `+ − − +`.
    pub fn stiffness(&self) -> [[Real; 3]; 3] {
        if self.is_slack() {
            return [[0.0; 3]; 3];
        }
        let (plane, curve) = self.curve();
        let f = curve.flexibility(self.cable.ea);
        let normal = cross(plane.across, plane.along);
        // Around a folded cable the flexibility across the load is infinite.
        let block = if f.across.is_finite() {
            let det = f.across * f.along - f.mixed * f.mixed;
            [f.along / det, f.across / det, -f.mixed / det]
        } else {
            [0.0, 1.0 / f.along, 0.0]
        };
        in_axes(
            [plane.across, plane.along, normal],
            [
                [block[0], block[2], 0.0],
                [block[2], block[1], 0.0],
                [0.0, 0.0, 1.0 / f.normal],
            ],
        )
    }

    /// Derivative of the tension at the middle when the load changes by `rate` per unit, with
    /// the ends held.
    pub fn load_rate(&self, rate: [Real; 3]) -> [Real; 3] {
        if self.is_slack() {
            return [0.0; 3];
        }
        let (plane, curve) = self.curve();
        let f = curve.load_flexibility();
        let normal = cross(plane.across, plane.along);
        if !f.normal.is_finite() || !f.across.is_finite() {
            return [0.0; 3];
        }
        let moved = in_axes(
            [plane.across, plane.along, normal],
            [
                [f.across, f.mixed, 0.0],
                [f.mixed, f.along, 0.0],
                [0.0, 0.0, f.normal],
            ],
        );
        apply(&self.stiffness(), apply(&moved, rate))
    }

    /// Derivative of the tension at the middle with respect to the unstressed length.
    fn length_rate(&self) -> Vector {
        let mut change = scale(self.middle, 1.0 / self.cable.ea);
        for end in self.end_tensions() {
            let size = norm(end);
            if size > 0.0 {
                change = add(change, scale(end, 0.5 / size));
            }
        }
        scale(apply(&self.stiffness(), change), -1.0)
    }

    fn curve(&self) -> (Plane, Curve) {
        let mut plane = Plane::new(self.middle, self.cable.load);
        // Keeps the plane of the chord when the tension is parallel to the load.
        if plane.d_across == 0.0 {
            plane.across = Plane::new(self.chord, self.cable.load).across;
        }
        let length = self.cable.unstressed_length;
        let curve = Curve::new(plane.d_across, plane.d_along, plane.weight * length, length);
        (plane, curve)
    }
}
