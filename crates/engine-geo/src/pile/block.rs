//! Pile group as a single block of piles and the ground between them.
//!
//! - Capacity of the block in clay, or over a weak layer: friction around its sides and bearing
//!   under it (Terzaghi and Peck; USACE EM 1110-2-2906, 4-3b; FHWA NHI-16-009, 7.2.2.3). The
//!   group holds the least of the block and the sum of its piles.
//! - Settlement: an equivalent footing at the depth where the piles leave their load
//!   (FHWA NHI-16-009, 7.3.5.3), with the stresses of [`settlement`](crate::settlement) or with a
//!   uniform pressure that spreads.
//!
//! For the uplift of a block see [`uplift`](super::uplift).
use super::capacity::{Friction, Shaft};
use super::check::{finite, invalid, non_negative, positive};
use crate::settlement::{Compressibility, Footing};
use engine_core::{EResult, Real};

/// Prism around the piles, measured to their outer faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    /// Shorter side, m.
    pub width: Real,
    /// Longer side, m.
    pub length: Real,
    /// Depth, m.
    pub depth: Real,
}

/// Nc of a rectangle in clay by Skempton (1951): `5·(1 + D/5B)·(1 + B/5L) ≤ 9`.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for sides that are not positive, a
/// width over the length, or a negative depth.
pub fn skempton(width: Real, length: Real, depth: Real) -> EResult<Real> {
    positive(width, "width (m)")?;
    positive(length, "length (m)")?;
    non_negative(depth, "depth (m)")?;
    if width > length {
        return Err(invalid("the width is the shorter side; swap the two."));
    }
    let nc = 5.0 * (1.0 + depth / (5.0 * width)) * (1.0 + width / (5.0 * length));
    Ok(nc.min(9.0))
}

/// Ultimate load of a group, N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroupCapacity {
    /// Efficiency of the caller times the sum of the piles.
    pub piles: Real,
    /// Block, friction and bearing.
    pub block: Real,
    /// The least of both.
    pub governing: Real,
}

impl Block {
    fn check(&self) -> EResult<()> {
        skempton(self.width, self.length, self.depth)?;
        positive(self.depth, "depth of the block (m)").map(|_| ())
    }

    /// Sides of the block, with the strength of the ground against itself, not against a pile.
    ///
    /// # Errors
    /// Those of [`Shaft::new`] and [`skempton`].
    pub fn sides(&self, strength: Vec<Friction>) -> EResult<Shaft> {
        self.check()?;
        let sides = Shaft::new(2.0 * (self.width + self.length), strength)?;
        if sides.bottom() > self.depth {
            return Err(invalid("the ground beside the block goes deeper than it."));
        }
        Ok(sides)
    }

    /// Capacity in compression.
    ///
    /// `sides` are those of [`Self::sides`]. `strength` is the undrained strength, Pa, in the first
    /// two widths under the block, with the Nc of [`skempton`]. `single` is the capacity of each
    /// pile, N, and `efficiency` the group factor of the caller.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for negative ones or no piles.
    pub fn capacity(
        &self,
        sides: &Shaft,
        strength: Real,
        single: Real,
        piles: usize,
        efficiency: Real,
    ) -> EResult<GroupCapacity> {
        self.check()?;
        non_negative(strength, "undrained strength under the block (Pa)")?;
        non_negative(single, "capacity of a pile (N)")?;
        positive(efficiency, "group efficiency")?;
        if piles == 0 {
            return Err(invalid("the group has no piles."));
        }
        let nc = skempton(self.width, self.length, self.depth)?;
        let block = sides.resistance() + self.width * self.length * strength * nc;
        let piles = efficiency * piles as Real * single;
        Ok(GroupCapacity {
            piles: finite(piles, "capacity of the piles (N)")?,
            block: finite(block, "capacity of the block (N)")?,
            governing: piles.min(block),
        })
    }

    /// Footing that stands for the group at a depth below its top, m, wider than the block by
    /// `spread` at each side for each metre down to there.
    ///
    /// By the usual rule the depth is that of the toes when they carry most of the load, and two
    /// thirds of it when the shafts do, with a spread of 1/4 or none.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for a negative spread or a depth
    /// that is not within the block.
    pub fn equivalent_footing(&self, depth: Real, spread: Real) -> EResult<EquivalentFooting> {
        self.check()?;
        non_negative(depth, "depth of the equivalent footing (m)")?;
        non_negative(spread, "spread of the load")?;
        if depth > self.depth {
            return Err(invalid(
                "the equivalent footing must be within the depth of the block.",
            ));
        }
        Ok(EquivalentFooting {
            depth,
            width: finite(self.width + 2.0 * spread * depth, "width (m)")?,
            length: finite(self.length + 2.0 * spread * depth, "length (m)")?,
        })
    }
}

/// Footing with the settlement of the group.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EquivalentFooting {
    /// Depth below the top of the block, m.
    pub depth: Real,
    /// Shorter side, m.
    pub width: Real,
    /// Longer side, m.
    pub length: Real,
}

/// Layer for [`EquivalentFooting::settlement`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpreadLayer {
    /// Thickness, m.
    pub thickness: Real,
    /// Effective vertical stress at its middle before the load, Pa.
    pub initial_stress: Real,
    /// Compressibility.
    pub compressibility: Compressibility,
}

impl EquivalentFooting {
    /// The footing for [`Ground`](crate::settlement::Ground), with its width along `x`. That gives
    /// Boussinesq's stresses, elastic settlement, and the effect of other groups. The depth of its
    /// `base_depth` is that of this footing in the stress profile.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn footing(&self, center: [Real; 2], load: Real) -> EResult<Footing> {
        Ok(Footing {
            x: finite(center[0], "centre (m)")?,
            y: finite(center[1], "centre (m)")?,
            width_x: self.width,
            width_y: self.length,
            pressure: finite(load / (self.width * self.length), "pressure (Pa)")?,
        })
    }

    /// Uniform pressure at a depth below the footing, Pa, when the load widens by `spread` at each
    /// side for each metre; 1/2 is the common value.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for negative ones.
    pub fn spread_pressure(&self, load: Real, below: Real, spread: Real) -> EResult<Real> {
        non_negative(load, "load of the group (N)")?;
        non_negative(below, "depth below the footing (m)")?;
        non_negative(spread, "spread of the load")?;
        let wider = 2.0 * spread * below;
        finite(
            load / ((self.width + wider) * (self.length + wider)),
            "pressure (Pa)",
        )
    }

    /// Consolidation of the layers below the footing, m each, by hand: the strain at the middle of
    /// each one, under [`Self::spread_pressure`], times its thickness. Divide a thick layer.
    ///
    /// # Errors
    /// Those of [`Compressibility::strain`] and [`Self::spread_pressure`], and `ENG-E-0010` for a
    /// thickness that is not positive.
    pub fn settlement(
        &self,
        load: Real,
        layers: &[SpreadLayer],
        spread: Real,
    ) -> EResult<Vec<Real>> {
        let mut top = 0.0;
        let mut settlements = Vec::with_capacity(layers.len());
        for layer in layers {
            positive(layer.thickness, "thickness of a layer (m)")?;
            let increase = self.spread_pressure(load, top + 0.5 * layer.thickness, spread)?;
            let strain = layer
                .compressibility
                .strain(layer.initial_stress, increase)?;
            settlements.push(strain * layer.thickness);
            top += layer.thickness;
        }
        Ok(settlements)
    }
}
