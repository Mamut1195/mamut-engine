//! Local, distortional, and global buckling of a whole profile by finite strips.
//!
//! The ends of the bar are simply supported and free to warp, so every wall buckles in the
//! same half-waves along it (Cheung). In its plane a wall is a sheet with displacements linear
//! across each strip; out of it, a plate with cubic ones. The work of the compression counts
//! the displacements across the bar, as in the theory of bars.
use super::midline::Plate;
use super::pencil::Pencil;
use super::plate::{bending, least};
use super::profile::Profile;
use super::properties::{gross, stresses, Elasticity};
use super::region::{between, minus, Point, Region};
use crate::{finite, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Strips in the widest wall, and least number in the others.
const STRIPS: [usize; 2] = [10, 4];

/// Buckling of a profile with one half-wavelength.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripBuckling {
    /// Length of each half-wave along the bar, m.
    pub half_wavelength: Real,
    /// Number that multiplies the forces.
    pub factor: Real,
    /// Largest movement of a fold or a free edge over the largest of all, from 0 to 1. Near
    /// zero the walls bend between folds that stay in place, which is local buckling;
    /// otherwise it is distortional or, with long waves, that of the whole bar.
    pub fold_motion: Real,
}

struct Strip {
    ends: [usize; 2],
    thickness: Real,
}

/// Profile cut in strips.
struct Mesh {
    nodes: Vec<Point>,
    strips: Vec<Strip>,
    /// Compression at each node, Pa.
    stress: Vec<Real>,
    /// Nodes where walls of different directions meet or end.
    folds: Vec<bool>,
}

/// Factors of the forces `[N, My, Mz]` that buckle the profile, for each half-wavelength.
/// `None` where they do not. Signs are those of the analysis: tension is positive.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range.
pub fn strip_buckling(
    profile: &Profile,
    material: Elasticity,
    forces: [Real; 3],
    half_wavelengths: &[Real],
) -> EResult<Vec<Option<StripBuckling>>> {
    let mesh = Mesh::new(profile, forces)?;
    let material = material.checked()?;
    half_wavelengths
        .iter()
        .map(|wave| mesh.solve(material, positive(*wave, "half-wavelength (m)")?))
        .collect()
}

/// Local minima of the factor between two half-wavelengths, from short to long: usually local
/// buckling first and distortional buckling after it. The end of the range counts when the
/// factor still falls there, as it does toward buckling of the whole bar.
///
/// # Errors
/// As [`strip_buckling`].
pub fn strip_minima(
    profile: &Profile,
    material: Elasticity,
    forces: [Real; 3],
    [from, to]: [Real; 2],
) -> EResult<Vec<StripBuckling>> {
    let mesh = Mesh::new(profile, forces)?;
    let material = material.checked()?;
    if positive(from, "half-wavelength (m)")? >= positive(to, "half-wavelength (m)")? {
        return Err(crate::invalid(
            "The half-wavelengths have to go from a short one to a longer one.",
        ));
    }
    let factor = |wave: Real| Ok(mesh.solve(material, wave)?.map(|found| found.factor));
    let mut found = Vec::new();
    for (_, wave) in least(factor, [from, to], 60)? {
        found.extend(mesh.solve(material, wave)?);
    }
    Ok(found)
}

impl Mesh {
    fn new(profile: &Profile, [axial, my, mz]: [Real; 3]) -> EResult<Self> {
        for value in [axial, my, mz] {
            finite(value, "force")?;
        }
        let line = &profile.line;
        let widest = line
            .walls
            .iter()
            .map(|w| line.length(w))
            .fold(0.0, Real::max);
        let mut nodes = line.nodes.clone();
        let mut strips = Vec::new();
        for wall in &line.walls {
            let share = line.length(wall) / widest;
            let parts = if wall.flat.is_some() {
                ((share * STRIPS[0] as Real).ceil() as usize).max(STRIPS[1])
            } else {
                1
            };
            let [a, b] = line.ends(wall);
            let mut from = wall.ends[0];
            for i in 1..=parts {
                let to = if i == parts {
                    wall.ends[1]
                } else {
                    nodes.push(between(a, b, i as Real / parts as Real));
                    nodes.len() - 1
                };
                strips.push(Strip {
                    ends: [from, to],
                    thickness: wall.thickness,
                });
                from = to;
            }
        }
        // Neighbors get near numbers, so that the band is narrow.
        let mut order: Vec<usize> = Vec::with_capacity(nodes.len());
        let first = (0..line.nodes.len()).find(|n| line.free(*n)).unwrap_or(0);
        order.push(first);
        let mut next = 0;
        while next < order.len() {
            let here = order[next];
            next += 1;
            for strip in &strips {
                let [a, b] = strip.ends;
                for (from, to) in [(a, b), (b, a)] {
                    if from == here && !order.contains(&to) {
                        order.push(to);
                    }
                }
            }
        }
        let mut rank = vec![0; nodes.len()];
        for (i, node) in order.iter().enumerate() {
            rank[*node] = i;
        }
        for strip in &mut strips {
            strip.ends = strip.ends.map(|n| rank[n]);
        }
        // The section of the strips, so that their stresses add up to the forces.
        let walls: Vec<_> = line
            .walls
            .iter()
            .map(|wall| {
                let [from, to] = line.ends(wall);
                let thickness = wall.thickness;
                Region::new(
                    Plate {
                        from,
                        to,
                        thickness,
                    }
                    .corners(),
                    0,
                )
            })
            .collect();
        let tension = stresses(&gross(&walls), [axial, my, mz]);
        let stress = order.iter().map(|n| -tension(nodes[*n]));
        // Chords of a bend are not folds: the bend starts and ends in a flat wall.
        let joined = |n: usize| {
            let mut walls = line.walls.iter().filter(|w| w.ends.contains(&n));
            walls.any(|w| w.flat.is_some())
        };
        Ok(Self {
            stress: stress.collect(),
            folds: order
                .iter()
                .map(|n| *n < line.nodes.len() && joined(*n))
                .collect(),
            nodes: order.iter().map(|n| nodes[*n]).collect(),
            strips,
        })
    }

    fn solve(&self, material: Elasticity, wave: Real) -> EResult<Option<StripBuckling>> {
        let k = PI / wave;
        let far = |s: &Strip| s.ends[0].abs_diff(s.ends[1]);
        let band = self.strips.iter().map(far).max().unwrap_or(0);
        // Unknowns of a node: y, z, along the bar, and turn.
        let mut pencil = Pencil::new(4 * self.nodes.len(), 4 * band + 3);
        for strip in &self.strips {
            let [a, b] = strip.ends.map(|n| self.nodes[n]);
            let width = math::hypot(b[0] - a[0], b[1] - a[1]);
            let [c, s] = minus(b, a).map(|v| v / width);
            let stress = strip.ends.map(|n| self.stress[n]);
            let (plate, plate_load) = bending(material, strip.thickness, width, k, stress);
            let (sheet, sheet_load) = sheet(material, strip.thickness, width, k, stress);
            // In-plane displacement is c·y + s·z and the one out of it, −s·y + c·z.
            let mut across = [[0.0; 8]; 4];
            let mut plane = [[0.0; 8]; 4];
            for end in 0..2 {
                plane[2 * end][4 * end] = c;
                plane[2 * end][4 * end + 1] = s;
                plane[2 * end + 1][4 * end + 2] = 1.0;
                across[2 * end][4 * end] = -s;
                across[2 * end][4 * end + 1] = c;
                across[2 * end + 1][4 * end + 3] = 1.0;
            }
            let place = |i: usize| 4 * strip.ends[i / 4] + i % 4;
            for i in 0..8 {
                for j in 0..8 {
                    let mut sum = [0.0; 2];
                    for m in 0..4 {
                        for n in 0..4 {
                            let (q, r) = (across[m][i] * across[n][j], plane[m][i] * plane[n][j]);
                            sum[0] += q * plate[m][n] + r * sheet[m][n];
                            sum[1] += q * plate_load[m][n] + r * sheet_load[m][n];
                        }
                    }
                    pencil.add_stiffness(place(i), place(j), sum[0]);
                    pencil.add_load(place(i), place(j), sum[1]);
                }
            }
        }
        let found = pencil.lowest("The strips are loose: the half-wavelength is too long.")?;
        Ok(found.map(|(factor, x)| {
            let motion = |n: usize| math::hypot(x[4 * n], x[4 * n + 1]);
            let all = 0..self.nodes.len();
            let largest = all.clone().map(motion).fold(0.0, Real::max);
            let folds = all.filter(|n| self.folds[*n]).map(motion);
            StripBuckling {
                half_wavelength: wave,
                factor,
                fold_motion: folds.fold(0.0, Real::max) / largest,
            }
        }))
    }
}

/// Stiffness of a strip in its plane and the work of its compression, on the scale of
/// [`bending`]. Unknowns: across and along, at each side.
fn sheet(
    material: Elasticity,
    thickness: Real,
    h: Real,
    k: Real,
    stress: [Real; 2],
) -> ([[Real; 4]; 4], [[Real; 4]; 4]) {
    let nu = material.poisson();
    let plane = material.e / (1.0 - nu * nu);
    let (mut stiffness, mut load) = ([[0.0; 4]; 4], [[0.0; 4]; 4]);
    for (place, weight) in super::plate::GAUSS {
        let (a, b) = (1.0 - place, place);
        // Strains: across, along, and shear. Along the bar the displacement is a cosine.
        let across = [-1.0 / h, 0.0, 1.0 / h, 0.0];
        let along = [0.0, -k * a, 0.0, -k * b];
        let shear = [k * a, -1.0 / h, k * b, 1.0 / h];
        let motion = [a, 0.0, b, 0.0];
        let compression = stress[0] + (stress[1] - stress[0]) * place;
        for i in 0..4 {
            for j in 0..4 {
                let normal = across[i] * across[j]
                    + along[i] * along[j]
                    + nu * (across[i] * along[j] + along[i] * across[j]);
                stiffness[i][j] +=
                    weight * h * thickness * (plane * normal + material.g * shear[i] * shear[j]);
                load[i][j] += weight * h * thickness * compression * k * k * motion[i] * motion[j];
            }
        }
    }
    (stiffness, load)
}
