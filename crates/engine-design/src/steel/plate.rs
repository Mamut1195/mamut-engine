//! Elastic buckling of a flat rectangular plate.
//!
//! The loaded edges are simply supported, so the plate buckles in sine waves along its
//! length; across it, the shape is a cubic in each of several strips.
use super::bar::hermite;
use super::pencil::Pencil;
use super::properties::Elasticity;
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Strips across the plate.
pub(super) const STRIPS: usize = 16;
pub(super) const GAUSS: [(Real, Real); 5] = [
    (0.046_910_077_030_668, 0.118_463_442_528_094_54),
    (0.230_765_344_947_158_45, 0.239_314_335_249_683_24),
    (0.5, 0.284_444_444_444_444_44),
    (0.769_234_655_052_841_6, 0.239_314_335_249_683_24),
    (0.953_089_922_969_332, 0.118_463_442_528_094_54),
];

/// How an edge along the length is held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    /// Not held.
    Free,
    /// Held in its place, and free to turn.
    Simple,
    /// Held in its place and against turning.
    Clamped,
    /// Held in its place, with this stiffness against turning, N·m/rad per meter of edge.
    Elastic(Real),
}

/// Plate and its supports along the length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlateField {
    /// Width across the compression, m.
    pub width: Real,
    /// Thickness, m.
    pub thickness: Real,
    /// Both long edges.
    pub edges: [Edge; 2],
}

/// Stress along the length, Pa, compression positive and linear between both edges, and the
/// shear stress with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlateStress {
    /// At each long edge.
    pub edges: [Real; 2],
    /// Shear, the same in the whole plate.
    pub shear: Real,
}

/// Buckling of a plate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlateBuckling {
    /// Number that multiplies all the stresses.
    pub factor: Real,
    /// Critical stress over `π²E/(12(1 − ν²))·(t/b)²`: of the largest compression of an edge,
    /// or of the shear when no edge is compressed.
    pub coefficient: Real,
    /// Half-wavelength along the plate, m. With shear in a plate of finite length the shape
    /// has several, and this is that length.
    pub half_wavelength: Real,
}

impl PlateField {
    /// Critical stresses. Without a `length` the plate is long: it takes the half-wavelength
    /// that buckles first.
    ///
    /// `None` when the stresses do not buckle it.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, without any held edge, or a plate
    /// with shear longer than ten widths, which is to be taken as long.
    pub fn buckling(
        &self,
        material: Elasticity,
        stress: PlateStress,
        length: Option<Real>,
    ) -> EResult<Option<PlateBuckling>> {
        let material = self.checked(material, stress)?;
        let b = self.width;
        let found = match length {
            Some(length) => {
                let ratio = positive(length, "plate length (m)")? / b;
                if stress.shear == 0.0 {
                    let mut best: Option<(Real, Real)> = None;
                    // Waves shorter than a quarter of the width never come first.
                    for m in 1..=(4.0 * ratio).ceil() as usize + 1 {
                        let wave = length / m as Real;
                        if let Some(factor) = self.solve(material, stress, &[PI / wave], false)? {
                            if best.is_none_or(|(least, _)| factor < least) {
                                best = Some((factor, wave));
                            }
                        }
                    }
                    best
                } else if ratio > 10.0 {
                    return Err(invalid(
                        "A plate with shear longer than ten widths is long: leave out its length.",
                    ));
                } else {
                    let count = (4.0 * ratio).ceil().max(4.0) as usize + 4;
                    let waves: Vec<_> = (1..=count).map(|m| m as Real * PI / length).collect();
                    let factor = self.solve(material, stress, &waves, false)?;
                    factor.map(|factor| (factor, length))
                }
            }
            None => {
                let eval = |wave: Real| {
                    let waves = [PI / wave; 2];
                    let count = if stress.shear == 0.0 { 1 } else { 2 };
                    self.solve(material, stress, &waves[..count], true)
                };
                let (range, steps) = self.waves();
                least(eval, range, steps)?
                    .into_iter()
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            }
        };
        Ok(found.map(|found| self.record(material, stress, found)))
    }

    pub(super) fn checked(&self, material: Elasticity, stress: PlateStress) -> EResult<Elasticity> {
        let material = material.checked()?;
        positive(self.width, "plate width (m)")?;
        positive(self.thickness, "plate thickness (m)")?;
        for value in stress.edges.into_iter().chain([stress.shear]) {
            finite(value, "plate stress (Pa)")?;
        }
        for edge in self.edges {
            if let Edge::Elastic(stiffness) = edge {
                if finite(stiffness, "edge stiffness")? < 0.0 {
                    return Err(invalid("The stiffness of an edge cannot be negative."));
                }
            }
        }
        if self.edges == [Edge::Free; 2] {
            return Err(invalid("At least one long edge of a plate has to be held."));
        }
        Ok(material)
    }

    /// Half-wavelengths where a long plate can buckle first, m, and steps between them.
    pub(super) fn waves(&self) -> ([Real; 2], usize) {
        // With a free edge the wave can grow without end; two hundred widths is enough.
        let (longest, steps) = if self.edges.contains(&Edge::Free) {
            (200.0, 30)
        } else {
            (5.0, 12)
        };
        ([0.2 * self.width, longest * self.width], steps)
    }

    pub(super) fn record(
        &self,
        material: Elasticity,
        stress: PlateStress,
        (factor, half_wavelength): (Real, Real),
    ) -> PlateBuckling {
        let largest = stress.edges[0].max(stress.edges[1]);
        let reference = if largest > 0.0 {
            largest
        } else {
            stress.shear.abs()
        };
        PlateBuckling {
            factor,
            coefficient: factor * reference / material.plate_stress(self.thickness / self.width),
            half_wavelength,
        }
    }

    /// Lowest factor with some waves along the plate, as their numbers in rad/m: harmonics of
    /// its length, or, if `long`, a wave and the same a quarter ahead.
    fn solve(
        &self,
        material: Elasticity,
        stress: PlateStress,
        waves: &[Real],
        long: bool,
    ) -> EResult<Option<Real>> {
        let count = waves.len();
        let h = self.width / STRIPS as Real;
        let mut order = 0;
        let mut place = vec![None; (STRIPS + 1) * 2 * count];
        for (i, place) in place.iter_mut().enumerate() {
            let (node, slope) = (i / (2 * count), i / count % 2 == 1);
            let edge = match node {
                0 => Some(self.edges[0]),
                STRIPS => Some(self.edges[1]),
                _ => None,
            };
            let held = match edge {
                None | Some(Edge::Free) => false,
                Some(Edge::Clamped) => true,
                Some(Edge::Simple | Edge::Elastic(_)) => !slope,
            };
            if !held {
                *place = Some(order);
                order += 1;
            }
        }
        // Unknowns by node, then value and slope, then wave.
        let index = |strip: usize, i: usize, wave: usize| {
            place[((strip + i / 2) * 2 + i % 2) * count + wave]
        };
        let mut pencil = Pencil::new(order, 4 * count);
        for strip in 0..STRIPS {
            let at = |i: usize| {
                let share = i as Real / STRIPS as Real;
                stress.edges[0] + (stress.edges[1] - stress.edges[0]) * share
            };
            let ends = [at(strip), at(strip + 1)];
            for (m, k) in waves.iter().enumerate() {
                let (stiffness, load) = bending(material, self.thickness, h, *k, ends);
                for i in 0..4 {
                    for j in 0..4 {
                        if let (Some(a), Some(b)) = (index(strip, i, m), index(strip, j, m)) {
                            pencil.add_stiffness(a, b, stiffness[i][j]);
                            pencil.add_load(a, b, load[i][j]);
                        }
                    }
                }
            }
            if stress.shear == 0.0 {
                continue;
            }
            // Integrals of a cubic times the slope of another.
            let mut mixed = [[0.0; 4]; 4];
            for (place, weight) in GAUSS {
                let [value, slope, _] = hermite(place, h);
                for i in 0..4 {
                    for j in 0..4 {
                        mixed[i][j] += weight * h * value[i] * slope[j];
                    }
                }
            }
            for m in 0..count {
                for n in 0..count {
                    let force = stress.shear * self.thickness;
                    // Work of the shear with wave m along the plate and wave n across it.
                    let work = if long {
                        match (m, n) {
                            (0, 1) => 2.0 * force * waves[0],
                            (1, 0) => -2.0 * force * waves[0],
                            _ => 0.0,
                        }
                    } else if (m + n) % 2 == 1 {
                        let (a, b) = ((m + 1) as Real, (n + 1) as Real);
                        // The first wave is that of the whole length: its number is π/length.
                        8.0 * force * waves[0] / PI * a * b / (b * b - a * a)
                    } else {
                        0.0
                    };
                    for (i, row) in mixed.iter().enumerate() {
                        for (j, value) in row.iter().enumerate() {
                            if let (Some(a), Some(b)) = (index(strip, i, m), index(strip, j, n)) {
                                pencil.add_load(a, b, work * value / 2.0);
                                pencil.add_load(b, a, work * value / 2.0);
                            }
                        }
                    }
                }
            }
        }
        for (edge, node) in self.edges.iter().zip([0, STRIPS]) {
            if let Edge::Elastic(stiffness) = edge {
                for wave in 0..count {
                    if let Some(i) = place[(node * 2 + 1) * count + wave] {
                        pencil.add_stiffness(i, i, *stiffness);
                    }
                }
            }
        }
        let found = pencil.lowest("The plate is loose.")?;
        Ok(found.map(|(factor, _)| factor))
    }
}

/// Bending stiffness of a strip of width `h` with a wave number `k` along it, and the work of
/// its compression, which goes from one value to another. Both are four times the mean energy.
pub(super) fn bending(
    material: Elasticity,
    thickness: Real,
    h: Real,
    k: Real,
    stress: [Real; 2],
) -> ([[Real; 4]; 4], [[Real; 4]; 4]) {
    let nu = material.poisson();
    let rigidity = material.e * math::powi(thickness, 3) / (12.0 * (1.0 - nu * nu));
    let (mut stiffness, mut load) = ([[0.0; 4]; 4], [[0.0; 4]; 4]);
    let square = k * k;
    for (place, weight) in GAUSS {
        let [value, slope, bend] = hermite(place, h);
        let compression = stress[0] + (stress[1] - stress[0]) * place;
        for i in 0..4 {
            for j in 0..4 {
                let across = bend[i] - square * value[i];
                let other = bend[j] - square * value[j];
                let mixed = (value[i] * bend[j] + bend[i] * value[j]) / 2.0;
                let twist = 2.0 * (1.0 - nu) * square * (mixed + slope[i] * slope[j]);
                stiffness[i][j] += weight * h * rigidity * (across * other + twist);
                load[i][j] += weight * h * thickness * compression * square * value[i] * value[j];
            }
        }
    }
    (stiffness, load)
}

/// Local minima of a factor over the half-wavelength, as `(factor, half-wavelength)`, with the
/// ends of the range when the factor falls toward them.
pub(super) fn least(
    mut eval: impl FnMut(Real) -> EResult<Option<Real>>,
    [from, to]: [Real; 2],
    steps: usize,
) -> EResult<Vec<(Real, Real)>> {
    let ratio = math::ln(to / from);
    let wave = |x: Real| from * math::exp(ratio * x);
    let mut value = |x: Real| -> EResult<Real> { Ok(eval(wave(x))?.unwrap_or(Real::INFINITY)) };
    let mut samples = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let x = i as Real / steps as Real;
        samples.push((x, value(x)?));
    }
    let mut found = Vec::new();
    for i in 0..=steps {
        let (x, f) = samples[i];
        let before = i.checked_sub(1).map(|i| samples[i]);
        let after = samples.get(i + 1).copied();
        let lowest = f.is_finite()
            && before.is_none_or(|(_, other)| f < other)
            && after.is_none_or(|(_, other)| f <= other);
        if !lowest {
            continue;
        }
        let (Some((mut a, _)), Some((mut b, _))) = (before, after) else {
            found.push((f, wave(x)));
            continue;
        };
        // Golden section.
        let golden = (math::sqrt(5.0) - 1.0) / 2.0;
        let mut inner = [b - golden * (b - a), a + golden * (b - a)];
        let mut values = [value(inner[0])?, value(inner[1])?];
        while b - a > 1e-5 {
            if values[0] < values[1] {
                b = inner[1];
                inner = [b - golden * (b - a), inner[0]];
                values = [value(inner[0])?, values[0]];
            } else {
                a = inner[0];
                inner = [inner[1], a + golden * (b - a)];
                values = [values[1], value(inner[1])?];
            }
        }
        let best = usize::from(values[1] < values[0]);
        found.push((values[best], wave(inner[best])));
    }
    Ok(found)
}
