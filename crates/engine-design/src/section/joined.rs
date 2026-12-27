//! Parts of a section with a strain of their own: steel profiles, and concrete cast later.
//!
//! Each one strains with the plane of the section plus the `initial` plane that it had when
//! the section was not strained. With a connection that resists less than the part, it slips:
//! the part keeps the curvature and a uniform strain keeps its axial force at that limit.
use super::integral::{Forces, Turned};
use super::limits::{Plane, StrainLimits};
use super::local::{Local, Lost, WallCheck};
use super::material::{Concrete, Curve, Steel};
use super::parts::Section;
use super::root::{narrow, Sample};
use super::shape::Shape;
use engine_core::Real;

/// Strain of a steel profile that counts as no limit.
const UNLIMITED: Real = 1.0;

/// Steel profile, or concrete with an initial strain.
#[derive(Clone, Debug)]
pub(super) struct Joined {
    /// The part by itself, with its curve in compression.
    alone: Section,
    /// Whether it works in tension as in compression.
    pub steel: bool,
    /// Strain at the origin, κy, and κz when the plane of the section is zero.
    pub initial: [Real; 3],
    /// Largest axial force that its connection passes, N.
    pub connection: Option<Real>,
    /// Zone of the outline whose concrete it takes the place of.
    pub within: Option<usize>,
    /// Walls of a profile that can buckle.
    pub local: Option<Local>,
}

/// Strain of a plane at a point.
pub(super) fn strain([origin, ky, kz]: [Real; 3], [y, z]: [Real; 2]) -> Real {
    origin + ky * z - kz * y
}

fn plus(a: [Real; 3], b: [Real; 3]) -> [Real; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

impl Joined {
    pub fn profile(shape: Shape, steel: &Steel, initial: [Real; 3]) -> Self {
        Self::new(
            shape,
            Concrete(Curve::Points(steel.0.clone())),
            true,
            initial,
        )
    }

    pub fn concrete(shape: Shape, concrete: Concrete, initial: [Real; 3]) -> Self {
        Self::new(shape, concrete, false, initial)
    }

    fn new(shape: Shape, curve: Concrete, steel: bool, initial: [Real; 3]) -> Self {
        Self {
            alone: Section::new(shape, curve),
            steel,
            initial,
            connection: None,
            within: None,
            local: None,
        }
    }

    /// Strain that it has at a point when the section has none.
    pub fn own_strain(&self, point: [Real; 2]) -> Real {
        strain(self.initial, point)
    }

    pub fn shape(&self) -> &Shape {
        &self.alone.zones[0].0
    }

    /// Curve in compression.
    pub fn curve(&self) -> &Concrete {
        &self.alone.zones[0].1
    }

    /// Moves the part, with its initial strain, to other axes.
    pub fn shift(&mut self, by: [Real; 2]) {
        self.alone.zones[0].0.shift(by);
        self.initial[0] = strain(self.initial, [-by[0], -by[1]]);
        if let Some(local) = &mut self.local {
            local.shift(by);
        }
    }

    /// Stress at a strain of the part, tension positive.
    pub fn stress(&self, strain: Real) -> Real {
        let compressed = self.curve().stress(-strain, -strain);
        let stretched = if self.steel {
            self.curve().stress(strain, strain)
        } else {
            0.0
        };
        stretched - compressed
    }

    /// Least and greatest stress at its corners for a plane of the section.
    pub fn stresses(&self, plane: [Real; 3]) -> [Real; 2] {
        let own = plus(plane, self.initial);
        let at = self
            .shape()
            .edges()
            .map(|(p, _)| self.stress(strain(own, p)));
        at.fold([Real::INFINITY, Real::NEG_INFINITY], |[least, most], s| {
            [least.min(s), most.max(s)]
        })
    }

    /// Forces for its own strains; with `buckled`, without what its walls lose.
    fn whole(&self, own: [Real; 3], buckled: bool) -> Forces {
        let pushed = self.alone.forces_at(own);
        if !self.steel {
            return pushed;
        }
        let steel = |part: &Section| {
            let pulled = part.forces_at(own.map(|v| -v));
            move |pushed: Forces| [0, 1, 2].map(|i| pushed[i] - pulled[i])
        };
        let mut force = steel(&self.alone)(pushed);
        let checks = self.local.iter().filter(|_| buckled);
        for (_, lost) in checks.flat_map(|local| local.checks(own, self.curve())) {
            let less = match lost {
                Lost::Nothing => continue,
                Lost::Compression(share) => pushed.map(|f| share * f),
                Lost::Strip(plate) => {
                    // A strip without area takes nothing away.
                    let Ok(shape) = Shape::polygon(plate.corners()) else {
                        continue;
                    };
                    let strip = Section::new(shape, self.curve().clone());
                    steel(&strip)(strip.forces_at(own))
                }
            };
            force = [0, 1, 2].map(|i| force[i] - less[i]);
        }
        force
    }

    pub fn forces(&self, plane: [Real; 3], buckled: bool) -> Forces {
        self.balanced(plane, buckled).1
    }

    /// Its walls in compression for a plane of the section, as in [`Self::forces`].
    pub fn walls(&self, plane: [Real; 3], buckled: bool) -> Vec<WallCheck> {
        let Some(local) = &self.local else {
            return Vec::new();
        };
        let mut own = plus(plane, self.initial);
        own[0] += self.balanced(plane, buckled).0;
        let checks = local.checks(own, self.curve());
        checks.into_iter().map(|(check, _)| check).collect()
    }

    /// Slip of its connection, as a uniform strain, and its forces.
    fn balanced(&self, plane: [Real; 3], buckled: bool) -> (Real, Forces) {
        let own = plus(plane, self.initial);
        let force = self.whole(own, buckled);
        let Some(limit) = self.connection else {
            return (0.0, force);
        };
        if force[0].abs() <= limit {
            return (0.0, force);
        }
        let limit = if force[0] < 0.0 { -limit } else { limit };
        let slipped = |slip: Real| {
            let value = self.whole([own[0] + slip, own[1], own[2]], buckled);
            Sample {
                x: slip,
                f: value[0] - limit,
                value,
            }
        };
        let first = Sample {
            x: 0.0,
            f: force[0] - limit,
            value: force,
        };
        // The axial force grows with the uniform strain.
        let (mut step, mut last) = (if first.f < 0.0 { 1e-4 } else { -1e-4 }, first);
        for _ in 0..40 {
            let next = slipped(step);
            if (next.f > 0.0) != (first.f > 0.0) {
                let [a, b] = narrow(last, next, 1e-13 * limit.abs(), slipped);
                if a.f == b.f {
                    return (a.x, a.value);
                }
                let share = a.f / (a.f - b.f);
                let mix = |p: Real, q: Real| p + share * (q - p);
                let force = [0, 1, 2].map(|i| mix(a.value[i], b.value[i]));
                return (mix(a.x, b.x), force);
            }
            last = next;
            step *= 2.0;
        }
        (last.x, last.value)
    }

    /// Derivatives of the forces, without slip.
    pub fn stiffness(&self, plane: [Real; 3]) -> [[Real; 3]; 3] {
        let own = plus(plane, self.initial);
        let mut k = self.alone.stiffness_at(own);
        // Without any strain both sides have the same start.
        if self.steel && own != [0.0; 3] {
            let pulled = self.alone.stiffness_at(own.map(|v| -v));
            for (row, other) in k.iter_mut().zip(pulled) {
                for (value, more) in row.iter_mut().zip(other) {
                    *value += more;
                }
            }
        }
        k
    }
}

/// How far the joined parts reach, as depths from the most compressed face of the outline.
#[derive(Clone, Debug, Default)]
pub(super) struct Reach {
    /// Depth and initial strain of the corners of concrete cast later.
    corners: Vec<[Real; 2]>,
    /// Nearest and farthest depth of the profiles.
    pub steel: Option<[Real; 2]>,
}

impl Reach {
    /// `None` without joined parts: the outline and its bars are then all the section.
    pub fn new(joined: &[Joined], depth: impl Fn([Real; 2]) -> Real) -> Option<Self> {
        if joined.is_empty() {
            return None;
        }
        let mut reach = Self::default();
        for part in joined {
            for (point, _) in part.shape().edges() {
                let d = depth(point);
                if part.steel {
                    let [least, most] = reach.steel.unwrap_or([d, d]);
                    reach.steel = Some([least.min(d), most.max(d)]);
                } else {
                    reach.corners.push([d, strain(part.initial, point)]);
                }
            }
        }
        Some(reach)
    }
}

impl Turned<'_> {
    /// Limit plane at `t`, from pure tension to uniform compression as in
    /// [`StrainLimits::plane`], when parts reach beyond the outline or have their own strain.
    ///
    /// For each slope of the strains there is a range of strains at the face where nothing
    /// passes its limit: that of the farthest steel at one end, and that of some concrete at
    /// the other. The plane goes up along the first and comes back along the second.
    pub(super) fn joined_plane(&self, reach: &Reach, limits: &StrainLimits, t: Real) -> Plane {
        let crushing = limits.crushing;
        let tension = limits.steel.unwrap_or(UNLIMITED);
        let mut compressed = vec![[0.0, -crushing]];
        if let Some(uniform) = limits.uniform {
            compressed.push([self.height * (1.0 - uniform / crushing), -uniform]);
        }
        compressed.extend(reach.corners.iter().map(|[d, own]| [*d, -crushing - own]));
        compressed.extend(reach.steel.map(|[d, _]| [d, -UNLIMITED]));
        let far = self.bar_depth;
        let steepest = compressed
            .iter()
            .filter(|c| c[0] < far)
            .map(|[d, least]| (tension - least) / (far - d))
            .fold(Real::INFINITY, Real::min);
        let least = |slope: Real| {
            let each = compressed.iter().map(|[d, least]| least - slope * d);
            each.fold(Real::NEG_INFINITY, Real::max)
        };
        if t <= 1.0 {
            let slope = t.max(0.0) * steepest;
            return Plane {
                top: tension - slope * far,
                slope,
            };
        }
        let s = (t - 1.0) / (StrainLimits::END - 1.0);
        let slope = if s >= 1.0 {
            0.0
        } else {
            1.0 / (1.0 / steepest + s / (1.0 - s) * self.height / crushing)
        };
        Plane {
            top: least(slope),
            slope,
        }
    }
}
