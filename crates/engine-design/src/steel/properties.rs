//! Properties of a profile about its principal axes.
use super::midline::Torsion;
use super::region::{dot, integral, minus, positive_part, Point, Region};
use crate::positive;
use crate::section;
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Moduli of the material, Pa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Elasticity {
    /// Young's modulus.
    pub e: Real,
    /// Shear modulus.
    pub g: Real,
}

impl Elasticity {
    /// Poisson's ratio that both moduli imply.
    pub fn poisson(&self) -> Real {
        self.e / (2.0 * self.g) - 1.0
    }

    /// Critical stress of a wall with a buckling coefficient of 1, Pa, for its thickness over
    /// its width.
    pub(crate) fn plate_stress(self, slender: Real) -> Real {
        let nu = self.poisson();
        PI * PI * self.e / (12.0 * (1.0 - nu * nu)) * slender * slender
    }

    pub(crate) fn checked(self) -> EResult<Self> {
        positive(self.e, "Young's modulus (Pa)")?;
        positive(self.g, "shear modulus (Pa)")?;
        if !(0.0..0.5).contains(&self.poisson()) {
            return Err(crate::invalid(
                "The moduli imply a Poisson's ratio outside 0 to 0.5: check E and G.",
            ));
        }
        Ok(self)
    }
}

/// Properties of a profile.
///
/// The principal axes go through the centroid: `u` along the weak axis, at `gross.angle` from
/// y toward z, and `v` along the strong one, a quarter turn ahead. In an upright I, `u` is y
/// and `v` is z. Bending about the strong axis changes the stress along `u`.
///
/// Every field can be replaced by that of a table before it goes to a buckling function.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Properties {
    /// Area, centroid, and second moments of area.
    pub gross: section::Properties,
    /// Shear center `[y, z]`, m.
    pub shear_center: [Real; 2],
    /// Saint-Venant torsion constant, m⁴. In profiles given as separate or bent plates it
    /// leaves out what the joints add.
    pub torsion: Real,
    /// Vlasov warping constant, m⁶, about the shear center.
    pub warping: Real,
    /// `∫u(u² + v²)dA/∫u²dA − 2u₀` and `∫v(u² + v²)dA/∫v²dA − 2v₀`, m, with `[u₀, v₀]` the
    /// shear center: how the stress of each bending changes the torsional stiffness. They
    /// are zero in a profile symmetric about the axis of bending.
    pub monosymmetry: [Real; 2],
    /// Elastic moduli, m³, about the strong and the weak axis, each for the fiber farthest
    /// toward the positive side and toward the negative one.
    pub elastic: [[Real; 2]; 2],
    /// Plastic moduli, m³, about the strong and the weak axis.
    pub plastic: [Real; 2],
}

impl Properties {
    pub(super) fn of(regions: &[Region], torsion: &Torsion) -> EResult<Self> {
        let gross = gross(regions);
        positive(gross.principal[1], "second moment of area (m⁴)")?;
        let turned = turned(regions, &gross);
        let mut cubic = [0.0; 2];
        for points in &turned {
            let part = integral(points, 3, |[u, v]| {
                let square = u * u + v * v;
                [u * square, v * square]
            });
            cubic = [cubic[0] + part[0], cubic[1] + part[1]];
        }
        let center = gross_axes(&gross, torsion.shear_center);
        let axis = |k: usize| {
            let farthest = |sign: Real| {
                let reach = turned.iter().flatten().map(|p| sign * p[k]);
                gross.principal[k] / reach.fold(0.0, Real::max)
            };
            [farthest(1.0), farthest(-1.0)]
        };
        Ok(Self {
            gross,
            shear_center: torsion.shear_center,
            torsion: torsion.constant,
            warping: torsion.warping,
            monosymmetry: [0, 1].map(|k| cubic[k] / gross.principal[k] - 2.0 * center[k]),
            elastic: [axis(0), axis(1)],
            plastic: [plastic(&turned, 0), plastic(&turned, 1)],
        })
    }

    /// Position of a point `[y, z]` along the principal axes, m.
    pub fn principal_position(&self, point: [Real; 2]) -> [Real; 2] {
        gross_axes(&self.gross, point)
    }

    /// Mean square distance of the area to the shear center, m².
    pub fn polar_radius_squared(&self) -> Real {
        let [u, v] = self.principal_position(self.shear_center);
        let [major, minor] = self.gross.principal;
        (major + minor) / self.gross.area + u * u + v * v
    }

    /// Moments `[My, Mz]` of the analysis for those about the strong and the weak axis, which
    /// are `∫uσ dA` and `∫vσ dA`: positive ones stretch the side of positive u or v.
    pub fn moments_of(&self, [strong, weak]: [Real; 2]) -> [Real; 2] {
        let (s, c) = (math::sin(self.gross.angle), math::cos(self.gross.angle));
        [s * strong + c * weak, s * weak - c * strong]
    }

    /// Moments about the strong and the weak axis for `[My, Mz]`; see [`Self::moments_of`].
    pub fn turned_moments(&self, [my, mz]: [Real; 2]) -> [Real; 2] {
        let (s, c) = (math::sin(self.gross.angle), math::cos(self.gross.angle));
        [s * my - c * mz, c * my + s * mz]
    }

    pub(super) fn checked(&self) -> EResult<&Self> {
        positive(self.gross.area, "area (m²)")?;
        positive(self.gross.principal[0], "second moment of area (m⁴)")?;
        positive(self.gross.principal[1], "second moment of area (m⁴)")?;
        positive(self.torsion, "torsion constant (m⁴)")?;
        if crate::finite(self.warping, "warping constant (m⁶)")? < 0.0 {
            return Err(crate::invalid("The warping constant cannot be negative."));
        }
        for value in self.shear_center.into_iter().chain(self.monosymmetry) {
            crate::finite(value, "shear center or monosymmetry (m)")?;
        }
        Ok(self)
    }
}

fn gross_axes(gross: &section::Properties, point: Point) -> Point {
    let [y, z] = minus(point, gross.centroid);
    let (s, c) = (math::sin(gross.angle), math::cos(gross.angle));
    [y * c + z * s, z * c - y * s]
}

fn turned(regions: &[Region], gross: &section::Properties) -> Vec<Vec<Point>> {
    let turn = |region: &Region| {
        region
            .points
            .iter()
            .map(|p| gross_axes(gross, *p))
            .collect()
    };
    regions.iter().map(turn).collect()
}

/// Area and second moments; regions with their points clockwise are taken away.
pub(super) fn gross(regions: &[Region]) -> section::Properties {
    let mut first = [0.0; 3];
    for region in regions {
        let area = integral(&region.points, 0, |_| [1.0])[0];
        let [y, z] = integral(&region.points, 1, |p| p);
        first = [first[0] + area, first[1] + y, first[2] + z];
    }
    let [area, y, z] = first;
    let centroid = [y / area, z / area];
    let mut second = [0.0; 3];
    for region in regions {
        let points: Vec<_> = region.points.iter().map(|p| minus(*p, centroid)).collect();
        let part = integral(&points, 2, |[y, z]| [z * z, y * y, y * z]);
        second = [0, 1, 2].map(|k| second[k] + part[k]);
    }
    let [iy, iz, mut iyz] = second;
    let mut half = (iz - iy) / 2.0;
    let mean = (iy + iz) / 2.0;
    // Rounding must not turn the axes of a symmetric profile.
    if iyz.abs() < 1e-12 * mean {
        iyz = 0.0;
    }
    if half.abs() < 1e-12 * mean {
        half = 0.0;
    }
    let radius = math::hypot(half, iyz);
    section::Properties {
        area,
        centroid,
        iy,
        iz,
        iyz,
        principal: [mean + radius, mean - radius],
        angle: math::atan2(iyz, half) / 2.0,
    }
}

/// Stress of some forces about the centroid of a section.
pub(super) fn stresses(
    p: &section::Properties,
    [axial, my, mz]: [Real; 3],
) -> impl Fn(Point) -> Real {
    let det = p.iy * p.iz - p.iyz * p.iyz;
    let slope = [
        -(mz * p.iy + my * p.iyz) / det,
        (my * p.iz + mz * p.iyz) / det,
    ];
    let (mean, center) = (axial / p.area, p.centroid);
    move |q| mean + dot(slope, minus(q, center))
}

/// Least `∫|x − c|dA` over c, for the coordinate `k`: both sides of c have the same area.
fn plastic(turned: &[Vec<Point>], k: usize) -> Real {
    let along = |sign: Real| {
        let mut b = [0.0; 2];
        b[k] = sign;
        b
    };
    let reach = |start: Real, pick: fn(Real, Real) -> Real| {
        turned.iter().flatten().map(|p| p[k]).fold(start, pick)
    };
    let mut low = reach(Real::INFINITY, Real::min);
    let mut high = reach(Real::NEG_INFINITY, Real::max);
    // Area beyond c, and first moment about it.
    let beyond = |c: Real, sign: Real| {
        turned.iter().fold([0.0; 2], |sum, points| {
            let mut part = Vec::new();
            positive_part(points, -sign * c, along(sign), &mut part);
            let area = integral(&part, 0, |_| [1.0])[0];
            let moment = integral(&part, 1, |p| [sign * p[k]])[0];
            [sum[0] + area, sum[1] + moment - sign * c * area]
        })
    };
    for _ in 0..60 {
        let middle = low + (high - low) / 2.0;
        if beyond(middle, 1.0)[0] > beyond(middle, -1.0)[0] {
            low = middle;
        } else {
            high = middle;
        }
    }
    beyond(low, 1.0)[1] + beyond(low, -1.0)[1]
}
