//! Loads that buckle a stretch of a member, in closed form or for its real supports.
use super::bar::{Diagrams, Support, ThinBar};
use super::column::{column_buckling, Lengths};
use super::design::Bar;
use super::lateral::LateralBuckling;
use super::properties::Properties;
use crate::member::Piece;
use engine_core::{EResult, Real};

/// How much stiffer a movement is made to leave it out of a buckling mode.
const STIFF: Real = 1e4;

/// Loads that buckle a stretch of a member; `None` where nothing buckles.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Critical {
    /// Compression, N: bending about the strong axis alone, about the weak one alone, and with
    /// twist.
    pub axial: [Option<Real>; 3],
    /// Largest moment about the strong axis, N·m: when it is positive and when it is negative.
    /// Positive stretches the side of positive `u`; see [`Properties`].
    pub moments: [Option<Real>; 2],
    /// Factor of the diagram that `moments` has in it.
    pub moment_factor: Real,
}

/// Data of [`LateralBuckling`] beyond the lengths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LateralFactors {
    /// Of the diagram of moments, over a uniform one.
    pub moment: Real,
    /// Of the height of the load.
    pub height: Real,
    /// Of the monosymmetry.
    pub monosymmetry: Real,
    /// From the shear center to the load, m, positive when it pushes toward it.
    pub load_height: Real,
}

impl Critical {
    /// Closed forms, for the effective lengths of a stretch.
    ///
    /// # Errors
    /// Those of [`column_buckling`] and [`LateralBuckling::critical_moment`].
    pub fn of_lengths(bar: &Bar<'_>, lengths: Lengths, factors: LateralFactors) -> EResult<Self> {
        let p = &bar.properties;
        let found = column_buckling(bar.material, p, lengths)?;
        let moment = |positive_side_compressed| {
            LateralBuckling {
                weak_length: lengths.weak,
                torsion_length: lengths.torsion,
                positive_side_compressed,
                moment_factor: factors.moment,
                height_factor: factors.height,
                monosymmetry_factor: factors.monosymmetry,
                load_height: factors.load_height,
            }
            .critical_moment(bar.material, p)
        };
        Ok(Self {
            axial: with_twist(found.strong, found.weak, found.torsion, found.critical),
            moments: [Some(moment(false)?), Some(moment(true)?)],
            moment_factor: factors.moment,
        })
    }

    /// Compressions that buckle a bar with some supports, uniform along it.
    ///
    /// # Errors
    /// Those of [`ThinBar::buckling`].
    pub fn compression(bar: &Bar<'_>, length: Real, supports: &[Support]) -> EResult<Self> {
        let p = bar.properties;
        let solve = |properties: Properties, centered: bool| -> EResult<Option<Real>> {
            let hold = |support: &Support| Support {
                point: support.point.filter(|_| !centered),
                ..*support
            };
            let thin = ThinBar {
                material: bar.material,
                properties,
                length,
                supports: supports.iter().map(hold).collect(),
            };
            let push = Diagrams {
                axial: vec![Piece {
                    from: 0.0,
                    to: length,
                    values: [-1.0; 3],
                }],
                ..Diagrams::default()
            };
            Ok(thin.buckling(&push)?.map(|found| found.factor))
        };
        // Alone about one axis: the rest is made too stiff to move, and nothing joins them.
        let bending = |axis: usize| {
            let mut alone = p;
            alone.shear_center = p.gross.centroid;
            alone.gross.principal[1 - axis] *= STIFF;
            alone.torsion *= STIFF;
            alone.warping *= STIFF;
            solve(alone, true)
        };
        let mut twist = p;
        // The area keeps the polar radius.
        twist.gross.area *= STIFF;
        twist.gross.principal = p.gross.principal.map(|i| i * STIFF);
        let [strong, weak, torsion, all] = [
            bending(0)?,
            bending(1)?,
            solve(twist, false)?,
            solve(p, false)?,
        ];
        let or = |v: Option<Real>| v.unwrap_or(Real::INFINITY);
        let axial = with_twist(or(strong), or(weak), or(torsion), or(all));
        Ok(Self {
            axial: axial.map(|v| v.filter(|v| v.is_finite())),
            moments: [None; 2],
            moment_factor: 1.0,
        })
    }

    /// Adds the moment that buckles the bar under a diagram of the one about its strong axis.
    ///
    /// # Errors
    /// Those of [`ThinBar::buckling`].
    pub fn with_moment(
        mut self,
        bar: &Bar<'_>,
        length: Real,
        supports: &[Support],
        strong: &[Piece],
        load_point: Option<[Real; 2]>,
    ) -> EResult<Self> {
        self.moments = [None; 2];
        let Some((thin, diagrams)) = bent(bar, length, supports, strong, load_point) else {
            return Ok(self);
        };
        let found = thin.buckling(&diagrams)?;
        self.moments = [found.map(|found| found.factor); 2];
        Ok(self)
    }

    /// Whether the bar does not buckle when the largest moment of the diagram is `trial`: then
    /// [`Self::with_moment`] would find a larger one.
    ///
    /// # Errors
    /// Those of [`ThinBar::buckling`].
    pub fn stands(
        bar: &Bar<'_>,
        length: Real,
        supports: &[Support],
        (strong, trial): (&[Piece], Real),
        load_point: Option<[Real; 2]>,
    ) -> EResult<bool> {
        match bent(bar, length, supports, strong, load_point) {
            Some((thin, diagrams)) => thin.stands(&diagrams, trial),
            None => Ok(true),
        }
    }
}

/// The bar with a diagram of 1 N·m at its largest; `None` if it has no moment.
fn bent(
    bar: &Bar<'_>,
    length: Real,
    supports: &[Support],
    strong: &[Piece],
    load_point: Option<[Real; 2]>,
) -> Option<(ThinBar, Diagrams)> {
    let values = strong.iter().flat_map(|p| p.values);
    let largest = values.fold(0.0, |m: Real, v| m.max(v.abs()));
    if largest == 0.0 {
        return None;
    }
    let [y, z] = bar.properties.moments_of([1.0, 0.0]);
    let part = |share: Real| {
        let scale = |p: &Piece| Piece {
            values: p.values.map(|v| v / largest * share),
            ..*p
        };
        strong.iter().map(scale).collect()
    };
    let thin = ThinBar {
        material: bar.material,
        properties: bar.properties,
        length,
        supports: supports.to_vec(),
    };
    let diagrams = Diagrams {
        axial: Vec::new(),
        my: part(y),
        mz: part(z),
        load_point,
    };
    Some((thin, diagrams))
}

/// The third mode is twist alone, or all together if that comes before any of them alone.
fn with_twist(strong: Real, weak: Real, torsion: Real, all: Real) -> [Option<Real>; 3] {
    let joined = all < strong.min(weak).min(torsion) * (1.0 - 1e-3);
    [
        Some(strong),
        Some(weak),
        Some(if joined { all } else { torsion }),
    ]
}
