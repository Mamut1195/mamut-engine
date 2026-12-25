//! Methods that leave out part of the equilibrium: Fellenius, Bishop simplified and Janbu
//! simplified.
use super::body::{Body, Load, Slice};
use super::{invalid, root, Method, Point, Solution};
use engine_core::math;
use engine_core::{EResult, Real};

impl Body {
    /// Factor of safety by the ordinary method of slices of Fellenius (Swedish circle).
    ///
    /// The forces between slices are ignored, and the normal force comes from the loads across
    /// the base. It only balances moments about the axis. It is safe but poor: with friction it
    /// gives less than the other methods, and with high pore pressures much less, up to half. Use
    /// it to check others.
    ///
    /// # Errors
    /// `ENG-E-0010` for a polyline without axis, for a mass that the loads do not push downhill,
    /// or for a surface without strength.
    pub fn fellenius(&self) -> EResult<Solution> {
        let axis = self.required_axis()?;
        let forces = |s: &Slice, inverse: Real| {
            let load = s.load.plus(inverse, s.passive);
            let normal = load.vertical * s.cosine - load.downhill * s.sine;
            [normal, s.shear(normal, inverse)]
        };
        let inverse = self.moment_balance(axis, Real::INFINITY, forces)?;
        let forces: Vec<_> = self.slices.iter().map(|s| forces(s, inverse)).collect();
        Ok(self.solution(inverse, None, &forces, Vec::new(), false))
    }

    /// Factor of safety by the simplified method of Bishop.
    ///
    /// The forces between slices are horizontal. It balances the vertical forces of each slice
    /// and the moments about the axis, and leaves out the horizontal forces. In circles it stays
    /// close to the methods with full equilibrium. In other surfaces the result depends on the
    /// axis, and with large horizontal loads, such as anchors or an earthquake, check it with
    /// [`Self::spencer`].
    ///
    /// # Errors
    /// Those of [`Self::fellenius`].
    pub fn bishop(&self) -> EResult<Solution> {
        let axis = self.required_axis()?;
        let forces = |s: &Slice, inverse: Real| {
            let vertical = s.load.vertical + inverse * s.passive.vertical;
            let (normal, shear, _) = s.base_from_vertical(vertical, inverse);
            [normal, shear]
        };
        let inverse = self.moment_balance(axis, self.largest_inverse(), forces)?;
        let forces: Vec<_> = self.slices.iter().map(|s| forces(s, inverse)).collect();
        Ok(self.solution(inverse, None, &forces, Vec::new(), true))
    }

    /// Factor of safety by the simplified method of Janbu, before its correction.
    ///
    /// The forces between slices are horizontal. It balances vertical and horizontal forces, and
    /// leaves out the moments. It serves for any surface and needs no axis. Without correction it
    /// is usually safe, up to some 15 % below the methods with full equilibrium; Janbu multiplied
    /// it by [`Self::janbu_correction`].
    ///
    /// # Errors
    /// `ENG-E-0010` for a mass that the loads do not push downhill, or for a surface without
    /// strength.
    pub fn janbu(&self) -> EResult<Solution> {
        let sides = |_: usize| 0.0;
        let inverse = self
            .force_balance(&sides, 0.0, None)
            .ok_or_else(|| self.no_balance())?;
        let forces: Vec<_> = self
            .slices
            .iter()
            .map(|s| {
                let vertical = s.load.vertical + inverse * s.passive.vertical;
                let (normal, shear, _) = s.base_from_vertical(vertical, inverse);
                [normal, shear]
            })
            .collect();
        Ok(self.solution(inverse, None, &forces, Vec::new(), true))
    }

    /// Empirical correction `f₀` by which Janbu multiplied the factor of [`Self::janbu`]:
    /// `1 + b·[d/L − 1.4·(d/L)²]`, with `L` the chord of the slip surface and `d` its greatest
    /// distance to it. `b` is 0.69 without friction, 0.31 without cohesion and 0.5 with both.
    ///
    /// It was fitted to homogeneous slopes. With layers, anchors or an earthquake it has no basis.
    pub fn janbu_correction(&self) -> Real {
        let (p, q) = (self.surface()[0], self.surface()[self.slices.len()]);
        let chord = [q[0] - p[0], q[1] - p[1]];
        let length = math::hypot(chord[0], chord[1]);
        let depth = self
            .surface()
            .iter()
            .map(|r| (chord[0] * (r[1] - p[1]) - chord[1] * (r[0] - p[0])).abs() / length)
            .fold(0.0, Real::max);
        let friction = self.slices.iter().any(|s| s.friction > 0.0);
        let cohesion = self.slices.iter().any(|s| s.cohesion > 0.0);
        let b = match (friction, cohesion) {
            (false, _) => 0.69,
            (true, false) => 0.31,
            (true, true) => 0.5,
        };
        let ratio = depth / length;
        1.0 + b * (ratio - 1.4 * ratio * ratio)
    }

    /// Factor of safety by a method chosen at run time.
    ///
    /// # Errors
    /// Those of the method.
    pub fn factor(&self, method: &Method) -> EResult<Real> {
        self.solve(method).map(|s| s.factor)
    }

    /// Solution by a method chosen at run time.
    ///
    /// # Errors
    /// Those of the method.
    pub fn solve(&self, method: &Method) -> EResult<Solution> {
        match method {
            Method::Fellenius => self.fellenius(),
            Method::Bishop => self.bishop(),
            Method::Janbu => self.janbu(),
            Method::Spencer => self.spencer(),
            Method::MorgensternPrice(sides) => self.morgenstern_price(sides),
        }
    }

    fn required_axis(&self) -> EResult<Point> {
        self.axis.ok_or_else(|| {
            invalid(
                "this method balances moments about an axis and a polyline has none; give one \
                 with SlipSurface::with_axis, or use Janbu, Spencer or Morgenstern-Price.",
            )
        })
    }

    pub(super) fn no_balance(&self) -> engine_core::EngineError {
        invalid(
            "no factor of safety balances this mass: the loads do not push it downhill, its base \
             has no strength, or its toe is too steep for the method. Check the direction of the \
             anchors and loads, or use another slip surface.",
        )
    }

    /// 1/F that balances the moments about the axis. `forces` gives the normal and shear forces
    /// on a base for each 1/F, up to `limit`.
    fn moment_balance(
        &self,
        axis: Point,
        limit: Real,
        forces: impl Fn(&Slice, Real) -> [Real; 2],
    ) -> EResult<Real> {
        let scale = self.scale() * self.arm(axis);
        let mut resisting_minus_driving = |inverse: Real| {
            let sum: Real = self
                .slices
                .iter()
                .map(|s| {
                    let [x, y] = [s.middle[0] - axis[0], axis[1] - s.middle[1]];
                    let [normal, shear] = forces(s, inverse);
                    let load: Load = s.load.plus(inverse, s.passive);
                    let driving = load.vertical * x + load.downhill * y + load.moment;
                    shear * (x * s.sine + y * s.cosine) + normal * (x * s.cosine - y * s.sine)
                        - driving
                })
                .sum();
            Some(sum / scale)
        };
        root::first(&mut resisting_minus_driving, 1.0, limit)
            .filter(|q| resisting_minus_driving(*q).is_some_and(|r| r.abs() < 1e-9))
            .ok_or_else(|| self.no_balance())
    }

    /// Largest distance from the axis to a base.
    fn arm(&self, axis: Point) -> Real {
        self.slices
            .iter()
            .map(|s| math::hypot(s.middle[0] - axis[0], s.middle[1] - axis[1]))
            .fold(Real::MIN_POSITIVE, Real::max)
    }
}
