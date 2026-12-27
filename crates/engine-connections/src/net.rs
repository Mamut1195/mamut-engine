//! Sections with holes: net area in tension, and stresses of a net section in bending and shear.
use crate::shares::EndForces;
use crate::{finite, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Hole of a plate in tension.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NetHole {
    /// Its center along the force and across it, from one side of the plate, m.
    pub at: [Real; 2],
    /// Its size across the force, with any allowance, m.
    pub size: Real,
}

/// Net width of a plate, m: the least of all the lines that cross it through any of its holes.
/// A slanted piece of a line adds `s²/4g`, by Cochrane.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for holes out of the plate or that leave nothing of it.
pub fn net_width(width: Real, holes: &[NetHole]) -> EResult<Real> {
    positive(width, "width of the plate (m)")?;
    let mut sorted = holes.to_vec();
    for hole in holes {
        finite(hole.at[0], "place of a hole (m)")?;
        let half = positive(hole.size, "size of a hole (m)")? / 2.0;
        let across = finite(hole.at[1], "place of a hole (m)")?;
        if across - half < 0.0 || across + half > width {
            return Err(invalid("A hole passes the side of its plate; move it."));
        }
    }
    sorted.sort_by(|a, b| a.at[1].total_cmp(&b.at[1]));
    // The most that a line takes away when its last hole is each one.
    let mut lost: Vec<Real> = Vec::with_capacity(sorted.len());
    for (i, hole) in sorted.iter().enumerate() {
        let before = sorted[..i].iter().zip(&lost).filter_map(|(other, lost)| {
            let gage = hole.at[1] - other.at[1];
            let stagger = hole.at[0] - other.at[0];
            (gage > 0.0).then(|| lost - stagger * stagger / (4.0 * gage))
        });
        lost.push(hole.size + before.fold(0.0, Real::max));
    }
    let most = lost.into_iter().fold(0.0, Real::max);
    positive(width - most, "net width of the plate (m)")
}

/// Part of a member that works in tension when only some of its section is joined: `1 − x/l`,
/// with the distance x from the joined plane to the centroid of what it carries, and the length
/// l of the joint, m (Chesson and Munse).
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range or a joint shorter than the
/// eccentricity.
pub fn shear_lag(eccentricity: Real, length: Real) -> EResult<Real> {
    let x = not_negative(eccentricity, "eccentricity of the joint (m)")?;
    let share = 1.0 - x / positive(length, "length of the joint (m)")?;
    positive(
        share,
        "part of the section that works; make the joint longer",
    )
}

/// Distance from the plate in the slot of a rectangular tube to the centroid of each half, m, for
/// its sizes along and across that plate, by the middle of its walls.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values that are not positive.
pub fn tube_eccentricity([along, across]: [Real; 2]) -> EResult<Real> {
    positive(along, "size of the tube along the plate (m)")?;
    positive(across, "size of the tube across the plate (m)")?;
    // One wall at half the width, and two halves of the other walls.
    Ok((along * across / 2.0 + across * across / 4.0) / (along + across))
}

/// Horizontal slab of a section: from a height to another one, m, and its width, m. A hole is a
/// slab of negative width.
pub type Slab = [Real; 3];

/// The same section as slabs that do not overlap, from the lowest one up.
fn pieces(slabs: &[Slab]) -> EResult<Vec<Slab>> {
    let mut cuts = Vec::with_capacity(2 * slabs.len());
    for [low, high, width] in slabs {
        finite(*width, "width of a slab (m)")?;
        if finite(*low, "height of a slab (m)")? >= finite(*high, "height of a slab (m)")? {
            return Err(invalid("A slab goes from a height up to a higher one."));
        }
        cuts.extend([*low, *high]);
    }
    if cuts.is_empty() {
        return Err(invalid("A section needs at least one slab."));
    }
    cuts.sort_by(Real::total_cmp);
    cuts.dedup();
    let mut own: Vec<Slab> = Vec::with_capacity(cuts.len());
    for pair in cuts.windows(2) {
        let middle = (pair[0] + pair[1]) / 2.0;
        let here = slabs.iter().filter(|s| s[0] < middle && middle < s[1]);
        let width: Real = here.map(|s| s[2]).sum();
        if width < -1e-12 {
            return Err(invalid("A hole is wider than its section."));
        }
        own.push([pair[0], pair[1], width.max(0.0)]);
    }
    Ok(own)
}

/// Area of a section that takes shear along its height, m²: at each height, up to the thickness
/// of the `web`.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for slabs out of order, a web without thickness, or holes that
/// leave nothing.
pub fn shear_area(slabs: &[Slab], web: Real) -> EResult<Real> {
    positive(web, "web thickness (m)")?;
    let own = pieces(slabs)?;
    let area = own.iter().map(|[a, b, w]| (b - a) * w.min(web)).sum();
    positive(area, "area that takes shear (m²)")
}

/// Section made of slabs, symmetric about the vertical.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    /// Area, m².
    pub area: Real,
    /// Height of the centroid, m.
    pub centroid: Real,
    /// Inertia about it, m⁴.
    pub inertia: Real,
    /// Plastic modulus, m³.
    pub plastic: Real,
    /// Lowest and highest heights, m.
    pub range: [Real; 2],
}

impl Section {
    /// Properties of some slabs.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for slabs out of order or a section that holes leave without
    /// material at some height.
    pub fn new(slabs: &[Slab]) -> EResult<Self> {
        let own = pieces(slabs)?;
        let area: Real = own.iter().map(|[a, b, w]| (b - a) * w).sum();
        positive(area, "net area (m²)")?;
        let first: Real = own.iter().map(|[a, b, w]| (b * b - a * a) / 2.0 * w).sum();
        let centroid = first / area;
        let cube = |v: Real| v * v * v;
        let inertia = own
            .iter()
            .map(|[a, b, w]| (cube(b - centroid) - cube(a - centroid)) / 3.0 * w)
            .sum();
        // The plastic axis has half the area below.
        let mut below = 0.0;
        let mut axis = centroid;
        for [a, b, w] in &own {
            let slab = (b - a) * w;
            if below + slab >= area / 2.0 && slab > 0.0 {
                axis = a + (area / 2.0 - below) / w;
                break;
            }
            below += slab;
        }
        let square = |v: Real| v * v.abs();
        let plastic = own
            .iter()
            .map(|[a, b, w]| {
                if *a < axis && axis < *b {
                    (square(b - axis) - square(a - axis)) / 2.0 * w
                } else {
                    ((b + a) / 2.0 - axis).abs() * (b - a) * w
                }
            })
            .sum();
        Ok(Self {
            area,
            centroid,
            inertia,
            plastic,
            range: [own[0][0], own[own.len() - 1][1]],
        })
    }

    /// Stresses at the top and the bottom, Pa, tension positive, for an axial force and a moment
    /// about a height, m. The moment pulls the top when it is positive.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn edges(&self, forces: &EndForces, about: Real) -> EResult<[Real; 2]> {
        forces.check()?;
        finite(about, "height of the forces (m)")?;
        // The axial force at that height also bends the section about its own centroid.
        let moment = forces.moment + forces.axial * (about - self.centroid);
        let at = |y: Real| forces.axial / self.area + moment * (y - self.centroid) / self.inertia;
        Ok([at(self.range[1]), at(self.range[0])])
    }

    /// Normal stress, Pa, of the same forces once the section is plastic: that of the axial force
    /// over the area and that of the moment over the plastic modulus, which add up on the safe
    /// side.
    ///
    /// # Errors
    /// As [`Self::edges`].
    pub fn plastic_stress(&self, forces: &EndForces, about: Real) -> EResult<Real> {
        forces.check()?;
        finite(about, "height of the forces (m)")?;
        let moment = forces.moment + forces.axial * (about - self.centroid);
        Ok(forces.axial.abs() / self.area + moment.abs() / self.plastic)
    }

    /// Elastic moduli of the top and the bottom, m³.
    pub fn elastic(&self) -> [Real; 2] {
        [
            self.inertia / (self.range[1] - self.centroid),
            self.inertia / (self.centroid - self.range[0]),
        ]
    }
}

/// Slabs of a section with flanges, of total `depth`, whose middle is at 0: `widths` and
/// thicknesses `flanges` of the top and the bottom one, m.
pub fn flanged(depth: Real, widths: [Real; 2], flanges: [Real; 2], web: Real) -> [Slab; 3] {
    let half = depth / 2.0;
    [
        [half - flanges[0], half, widths[0]],
        [flanges[1] - half, half - flanges[0], web],
        [-half, flanges[1] - half, widths[1]],
    ]
}

/// Size of a slotted hole along a direction at an angle to its length, m, from its whole length
/// and its width.
pub fn slot_size(length: Real, width: Real, angle: Real) -> Real {
    width + (length - width) * math::cos(angle).abs()
}
