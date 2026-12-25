//! Slabs with ribs along one or both axes, with or without a steel deck, as one orthotropic
//! section.
use super::profile::{Profile, Sheet, Strip};
use super::{FreeStrain, Ply, Section};
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Family of equal parallel ribs of rectangular section. For ribs with sloped sides give the
/// mean width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rib {
    /// Width of each rib, m.
    pub width: Real,
    /// Depth from the face of the slab, m.
    pub depth: Real,
    /// Distance between centerlines, m.
    pub spacing: Real,
    /// Young's modulus, Pa.
    pub modulus: Real,
    /// Shear modulus, Pa. It gives the transverse shear and the torsion of the ribs.
    pub shear: Real,
    /// kg/m³.
    pub density: Real,
    /// Thermal expansion, 1/K.
    pub expansion: Real,
}

/// Profiled steel sheet that spans along local x together with the ribs of that direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deck {
    /// Section per unit width, m²/m.
    pub area: Real,
    /// Second moment about its own centroid per unit width, m⁴/m.
    pub inertia: Real,
    /// Distance from the face of the slab to its centroid, inside the depth of the ribs, m.
    pub depth: Real,
    /// Young's modulus, Pa.
    pub modulus: Real,
    /// kg/m³.
    pub density: Real,
    /// Thermal expansion, 1/K.
    pub expansion: Real,
}

/// Slab with ribs on one face: joist floors, waffle slabs, and composite decks.
///
/// The ribs are spread over their spacing, so the resultants are means per unit width: a rib
/// takes those of its spacing. It is right when the spacing is small against the span, and it
/// does not give the bending of the slab between ribs. The ribs bend together with the slab
/// without slip. Their torsion is that of free rectangular bars; in the plane, only the slab
/// takes shear.
///
/// A cracked or partly connected section goes in with the moduli and areas that whoever calls
/// decides.
///
/// ```
/// use engine_elements_shell::section::{Orthotropic, Ply, Rib, RibbedSlab};
/// let concrete = Orthotropic::isotropic(25e9, 0.2, 2400.0, 1e-5);
/// let rib = Rib {
///     width: 0.12, depth: 0.25, spacing: 0.7, modulus: 25e9, shear: 25e9 / 2.4,
///     density: 2400.0, expansion: 1e-5,
/// };
/// let floor = RibbedSlab {
///     slab: Ply { material: concrete, thickness: 0.05, angle: 0.0 },
///     ribs: [Some(rib), None],
///     deck: None,
///     middle: 0.0,
///     ribs_above: false,
/// };
/// let stiffness = floor.section()?.stiffness();
/// assert!(stiffness.bending[0][0] > 100.0 * stiffness.bending[1][1]);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RibbedSlab {
    /// The solid slab.
    pub slab: Ply,
    /// Ribs along local x and along local y.
    pub ribs: [Option<Rib>; 2],
    /// Steel deck; it needs ribs along local x.
    pub deck: Option<Deck>,
    /// Height of the middle of the solid slab over the plane of the nodes, m.
    pub middle: Real,
    /// Whether the ribs are on the +z face instead of the −z face.
    pub ribs_above: bool,
}

/// Torsion constant of a rectangle: the first terms of the series of Saint-Venant, m⁴.
fn torsion([a, b]: [Real; 2]) -> Real {
    let (long, short) = (a.max(b), a.min(b));
    let ratio = long / short;
    let sum: Real = (0..12)
        .map(|i| {
            let n = Real::from(2 * i + 1);
            math::tanh(n * PI * ratio / 2.0) / math::powi(n, 5)
        })
        .sum();
    long * short * short * short / 3.0 * (1.0 - 192.0 / (math::powi(PI, 5) * ratio) * sum)
}

impl RibbedSlab {
    fn profile(&self) -> EResult<(Profile, Section)> {
        finite(&[self.middle])?;
        let slab = self.slab.strip(self.middle - self.slab.thickness / 2.0)?;
        // From the face of the slab towards the end of the ribs.
        let face = if self.ribs_above { slab.to } else { slab.from };
        let place = |depth: Real| {
            if self.ribs_above {
                [face, face + depth]
            } else {
                [face - depth, face]
            }
        };
        let (mut strips, mut sheets, mut twist) = (vec![slab], vec![], 0.0);
        for (axis, rib) in self.ribs.iter().enumerate() {
            let Some(rib) = rib else { continue };
            finite(&[
                rib.width,
                rib.depth,
                rib.spacing,
                rib.modulus,
                rib.shear,
                rib.density,
                rib.expansion,
            ])?;
            if [rib.width, rib.depth, rib.modulus, rib.shear]
                .iter()
                .any(|v| *v <= 0.0)
                || rib.density < 0.0
                || rib.spacing < rib.width
            {
                return Err(invalid(
                    "Ribbed slab: ribs need a positive width, depth, and moduli, a density that \
                     is not negative, and a spacing not smaller than their width.",
                ));
            }
            let share = rib.width / rib.spacing;
            let [from, to] = place(rib.depth);
            let mut strip = Strip {
                from,
                to,
                plane: [[0.0; 3]; 3],
                shear: [[0.0; 2]; 2],
                thermal: [0.0; 3],
                density: rib.density * share,
            };
            strip.plane[axis][axis] = rib.modulus * share;
            strip.shear[axis][axis] = rib.shear * share;
            strip.thermal[axis] = rib.modulus * share * rib.expansion;
            strips.push(strip);
            twist += rib.shear * torsion([rib.width, rib.depth]) / rib.spacing / 4.0;
        }
        if let [Some(x), Some(y)] = &self.ribs {
            // The crossings belong to both families: their mass counts once.
            let [from, to] = place(x.depth.min(y.depth));
            strips.push(Strip {
                from,
                to,
                plane: [[0.0; 3]; 3],
                shear: [[0.0; 2]; 2],
                thermal: [0.0; 3],
                density: -y.density * x.width / x.spacing * y.width / y.spacing,
            });
        }
        if let Some(deck) = &self.deck {
            finite(&[
                deck.area,
                deck.inertia,
                deck.depth,
                deck.modulus,
                deck.density,
                deck.expansion,
            ])?;
            let depth = self.ribs[0].map_or(0.0, |rib| rib.depth);
            if deck.area <= 0.0
                || deck.inertia < 0.0
                || deck.modulus <= 0.0
                || deck.density < 0.0
                || !(0.0..=depth).contains(&deck.depth)
            {
                return Err(invalid(
                    "Ribbed slab: a deck needs a positive area and modulus, and its centroid \
                     inside the depth of the ribs along local x.",
                ));
            }
            let stiffness = deck.modulus * deck.area;
            let along = |v: Real| [[v, 0.0, 0.0], [0.0; 3], [0.0; 3]];
            sheets.push(Sheet {
                at: if self.ribs_above {
                    face + deck.depth
                } else {
                    face - deck.depth
                },
                membrane: along(stiffness),
                bending: along(deck.modulus * deck.inertia),
                thermal: [stiffness * deck.expansion, 0.0, 0.0],
                mass: deck.density * deck.area,
            });
        }
        Profile::new(strips, sheets, twist)
    }

    /// Section for the elements.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for dimensions or moduli out
    /// of range.
    pub fn section(&self) -> EResult<Section> {
        Ok(self.profile()?.1)
    }

    /// Free strains for the rise of temperature `slab` at the −z and the +z face of the solid
    /// slab and `ribs` at the end of the deepest ribs, K, linear between them.
    ///
    /// # Errors
    /// As [`Self::section`].
    pub fn free_strain(&self, slab: [Real; 2], ribs: Real) -> EResult<FreeStrain> {
        finite(&slab)?;
        finite(&[ribs])?;
        let (profile, _) = self.profile()?;
        let half = self.slab.thickness / 2.0;
        let deepest = self
            .ribs
            .iter()
            .flatten()
            .fold(0.0, |m: Real, r| m.max(r.depth));
        let free = profile.free_strain(|z| {
            // From the middle of the slab towards the ribs.
            let (z, [near, far]) = if self.ribs_above {
                (z - self.middle, [slab[1], slab[0]])
            } else {
                (self.middle - z, slab)
            };
            if z <= half {
                far + (near - far) * (z + half) / (2.0 * half)
            } else {
                near + (ribs - near) * (z - half) / deepest
            }
        });
        finite(&free.components())?;
        Ok(free)
    }
}
