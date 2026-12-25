//! Sections with their two faces, for temperatures given there and for what acts on them.
use super::{AreaMass, FreeStrain, Laminate, RibbedSlab, Section, Stiffness};
use crate::invalid;
use engine_core::{EResult, Real};

/// A [`Section`] and the heights of its faces over the plane of the nodes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Faced {
    section: Section,
    faces: [Real; 2],
    /// Free strains for 1 K at one face and none at the other, straight between them.
    warm: [FreeStrain; 2],
}

impl Faced {
    /// Plies, with their outer faces.
    ///
    /// # Errors
    /// Those of [`Laminate::free_strain`].
    pub fn laminate(laminate: &Laminate) -> EResult<Self> {
        let heights = laminate.faces();
        let faces = [heights[0], heights[heights.len() - 1]];
        let part = |z: &Real| (z - faces[0]) / (faces[1] - faces[0]);
        let rises: Vec<_> = heights.iter().map(part).collect();
        let other: Vec<_> = rises.iter().map(|t| 1.0 - t).collect();
        Ok(Self {
            section: *laminate.section(),
            faces,
            warm: [laminate.free_strain(&other)?, laminate.free_strain(&rises)?],
        })
    }

    /// A ribbed slab, from the end of its deepest rib to the free face of the slab.
    ///
    /// # Errors
    /// Those of [`RibbedSlab::section`].
    pub fn ribbed(slab: &RibbedSlab) -> EResult<Self> {
        let section = slab.section()?;
        let ribs = slab.ribs.iter().flatten().map(|r| r.depth);
        let ribs = ribs.fold(0.0, Real::max);
        let half = slab.slab.thickness / 2.0;
        let faces = if slab.ribs_above {
            [slab.middle - half, slab.middle + half + ribs]
        } else {
            [slab.middle - half - ribs, slab.middle + half]
        };
        // Temperature at the faces of the solid slab and at the end of the ribs.
        let warm = |at: [Real; 2]| {
            let height = |z: Real| {
                let part = (z - faces[0]) / (faces[1] - faces[0]);
                at[0] + part * (at[1] - at[0])
            };
            let solid = [height(slab.middle - half), height(slab.middle + half)];
            slab.free_strain(solid, if slab.ribs_above { at[1] } else { at[0] })
        };
        Ok(Self {
            section,
            faces,
            warm: [warm([1.0, 0.0])?, warm([0.0, 1.0])?],
        })
    }

    /// Known matrices, for a shell of that thickness centered on its nodes that expands as a
    /// homogeneous one with the coefficient `expansion`, 1/K.
    ///
    /// # Errors
    /// Those of [`Section::from_stiffness`] and [`FreeStrain::homogeneous`].
    pub fn given(
        stiffness: &Stiffness,
        mass: AreaMass,
        thickness: Real,
        expansion: Real,
    ) -> EResult<Self> {
        let warm = |at| FreeStrain::homogeneous(expansion, thickness, at);
        Ok(Self {
            section: Section::from_stiffness(stiffness, mass)?,
            faces: [-thickness / 2.0, thickness / 2.0],
            warm: [warm([1.0, 0.0])?, warm([0.0, 1.0])?],
        })
    }

    /// Section for the elements.
    pub fn section(&self) -> &Section {
        &self.section
    }

    /// Heights of the −z and the +z face over the plane of the nodes, m.
    pub fn faces(&self) -> [Real; 2] {
        self.faces
    }

    /// Distance between the faces, m.
    pub fn thickness(&self) -> Real {
        self.faces[1] - self.faces[0]
    }

    /// Free strains when the temperature rises by `mean` at the middle between the faces, K,
    /// and by `gradient` more per meter along local z.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn free_strain(&self, mean: Real, gradient: Real) -> EResult<FreeStrain> {
        let half = gradient * self.thickness() / 2.0;
        let [a, b] = self.warm.map(|w| w.components());
        let sum = std::array::from_fn(|i| (mean - half) * a[i] + (mean + half) * b[i]);
        crate::finite(&sum)?;
        Ok(FreeStrain::of(sum))
    }

    /// Distance from the plane of the nodes to a face, m: `up` is the +z one.
    ///
    /// # Errors
    /// `ENG-E-0010` when the section lies whole beyond the plane of the nodes.
    pub fn reach(&self, up: bool) -> EResult<Real> {
        let [low, high] = self.faces;
        let reach = if up { high } else { -low };
        if reach < 0.0 {
            return Err(invalid(
                "Section: the plane of the nodes must be inside it for what acts on its faces.",
            ));
        }
        Ok(reach)
    }
}
