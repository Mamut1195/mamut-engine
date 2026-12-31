//! Section of a slab whose strips bend more than its elastic concrete, as when it cracks.
//!
//! Derivation in `provenance/ENG-ELM-015.md`.
use super::{check_positive, solve, Section};
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};

type Six = [[Real; 6]; 6];

/// How two strips normal to each other bend, per unit width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Softening {
    /// Local direction of the first strip, a unit vector; the second one is normal to it.
    pub along: [Real; 2],
    /// Curvature of each strip for a unit moment, 1/(N·m).
    pub flexibility: [Real; 2],
    /// Twist that the cracks add for a unit torsion, 1/(N·m).
    pub torsion: Real,
    /// The same without cracks.
    pub whole: [Real; 2],
    /// Height over the nodes around which each strip bends, and the torsion turns.
    pub middle: [Real; 3],
}

impl Section {
    /// This section with the bending of two strips.
    ///
    /// Without cracks it keeps its Poisson's ratio and the proportions between its matrices,
    /// and only takes the size of `whole`. Cracks add curvature to the strip that they cross
    /// and to the torsion, and no strain at `middle`.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a direction that is
    /// not a unit vector or strips that bend less than nothing.
    pub fn softened(&self, softening: &Softening) -> EResult<Self> {
        let Softening {
            along: [c, s],
            flexibility,
            torsion,
            whole,
            middle,
        } = *softening;
        finite(&[c, s, torsion])?;
        finite(&flexibility)?;
        finite(&whole)?;
        finite(&middle)?;
        if (c * c + s * s - 1.0).abs() > 1e-9 {
            return Err(invalid("Softening: `along` must be a unit vector."));
        }
        if flexibility.iter().chain(&whole).any(|f| *f <= 0.0) || torsion < 0.0 {
            return Err(invalid(
                "Softening: the strips must bend with their moment.",
            ));
        }
        // Strains `[x, y, xy]` in the axes of the strips.
        let turn = [
            [c * c, s * s, c * s],
            [s * s, c * c, -c * s],
            [-2.0 * c * s, 2.0 * c * s, c * c - s * s],
        ];
        let turn: Six = std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                if i / 3 == j / 3 {
                    turn[i % 3][j % 3]
                } else {
                    0.0
                }
            })
        });
        let own: Six = std::array::from_fn(|i| std::array::from_fn(|j| self.moduli[i][j]));
        let mut soft = between(&turn, &inverse(own)?, false);
        let elastic = math::sqrt(soft[3][3] * soft[4][4]);
        let size = math::sqrt(whole[0] * whole[1]) / elastic;
        soft = soft.map(|row| row.map(|v| v * size));
        let twist = soft[5][5] + torsion;
        for (k, asked) in [flexibility[0], flexibility[1], twist]
            .into_iter()
            .enumerate()
        {
            let more = asked - soft[3 + k][3 + k];
            // Work of a moment about the height of the strip: M − z N.
            let arm = -middle[k];
            soft[3 + k][3 + k] += more;
            soft[3 + k][k] += arm * more;
            soft[k][3 + k] += arm * more;
            soft[k][k] += arm * arm * more;
        }
        let stiff = between(&turn, &inverse(soft)?, true);
        let mut d = self.moduli;
        for i in 0..6 {
            for j in 0..6 {
                d[i][j] = (stiff[i][j] + stiff[j][i]) / 2.0;
            }
        }
        for row in &mut d[6..8] {
            for v in &mut row[6..8] {
                *v /= size;
            }
        }
        d[8][8] = d[2][2];
        check_positive(&d)?;
        let block = |at: usize| std::array::from_fn(|i| std::array::from_fn(|j| d[i][at + j]));
        let follow = if self.follow.is_none() && middle == [0.0; 3] {
            None
        } else {
            let strains: [[Real; 3]; 3] = solve(block(0), block(3))?;
            Some(strains.map(|row| row.map(|v| -v)))
        };
        Ok(Self {
            moduli: d,
            poisson_squared: d[0][1] * d[0][1] / (d[0][0] * d[1][1]),
            follow,
            ..*self
        })
    }
}

/// `T M Tᵀ`, or `Tᵀ M T` with `back`.
fn between(turn: &Six, m: &Six, back: bool) -> Six {
    let t = |i: usize, j: usize| if back { turn[j][i] } else { turn[i][j] };
    let half: Six =
        std::array::from_fn(|i| std::array::from_fn(|j| (0..6).map(|k| t(i, k) * m[k][j]).sum()));
    std::array::from_fn(|i| std::array::from_fn(|j| (0..6).map(|k| half[i][k] * t(j, k)).sum()))
}

fn inverse(m: Six) -> EResult<Six> {
    let one = std::array::from_fn(|i| std::array::from_fn(|j| Real::from(u8::from(i == j))));
    solve(m, one)
}
