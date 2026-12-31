//! Linear member that bends more than its own stiffness says, as one with cracks.
//!
//! What it bends besides turns its ends with respect to their nodes, so the turns are taken
//! out of the matrix and the loads that the member already has, whatever its offsets,
//! releases, or end springs. Derivation in provenance/ENG-SEC-010.md.
use crate::{finite, invalid};
use engine_core::{EResult, EngineError, Real};
use engine_linalg::DMat;

/// Turns at both ends: about local y and z at the start, and the same at the end.
const TURNS: usize = 4;

/// Curvature that a member adds to its elastic one, integrated along it.
///
/// With `m` the moments on its ends, they turn `s = C m + s₀`, and the member sees `u − P s`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AddedCurvature {
    /// `C`, 1/(N·m).
    flexibility: [[Real; TURNS]; TURNS],
    /// `s₀`, rad.
    turns: [Real; TURNS],
}

impl AddedCurvature {
    /// How much a unit moment at each end bends a place at x/L.
    fn shares(place: Real) -> [Real; 2] {
        [place - 1.0, place]
    }

    /// Adds a stretch of `length`, m, around a place at x/L. There the member bends
    /// `secant · M + free` about local y and z besides its elastic curvature, and `loaded` is
    /// the part of `M` that its loads would give it between two hinges.
    pub fn add(
        &mut self,
        (place, length): (Real, Real),
        secant: [[Real; 2]; 2],
        free: [Real; 2],
        loaded: [Real; 2],
    ) {
        let shares = Self::shares(place).map(|share| share * length);
        for (i, row) in self.flexibility.iter_mut().enumerate() {
            let (share, own) = (shares[i / 2], secant[i % 2]);
            for (j, value) in row.iter_mut().enumerate() {
                *value += share * Self::shares(place)[j / 2] * own[j % 2];
            }
            self.turns[i] += share * (own[0] * loaded[0] + own[1] * loaded[1] + free[i % 2]);
        }
    }
}

/// Member whose ends turn as its [`AddedCurvature`] says.
#[derive(Clone, Debug)]
pub struct BentEnds {
    /// `K P`, one column per turn.
    coupling: [Vec<Real>; TURNS],
    /// `(I + C PᵀK P)⁻¹ C`.
    softening: [[Real; TURNS]; TURNS],
    /// `(I + C PᵀK P)⁻¹ s₀`.
    turns: [Real; TURNS],
    directions: [Vec<Real>; TURNS],
}

impl BentEnds {
    /// `stiffness` is that of a member with six displacements in each of its two nodes, `axes`
    /// its local y and z, and `arms` go from each node to its end.
    ///
    /// # Errors
    /// `ENG-E-0010` for another size, `ENG-E-0008` for values that are not finite, and
    /// `ENG-E-0006` if the member bends without limit.
    pub fn new(
        stiffness: &DMat,
        axes: [[Real; 3]; 2],
        arms: [[Real; 3]; 2],
        added: &AddedCurvature,
    ) -> EResult<Self> {
        if stiffness.rows() != 12 || stiffness.cols() != 12 {
            return Err(invalid(
                "Only a spatial member with two nodes bends its ends.",
            ));
        }
        let directions: [Vec<Real>; TURNS] = std::array::from_fn(|i| {
            // The end only turns, so the node also moves what the arm would move the end.
            let ([x, y, z], [a, b, c]) = (axes[i % 2], arms[i / 2]);
            let moved = [b * z - c * y, c * x - a * z, a * y - b * x];
            let mut own = vec![0.0; 12];
            own[6 * (i / 2)..][..3].copy_from_slice(&moved);
            own[6 * (i / 2) + 3..][..3].copy_from_slice(&[x, y, z]);
            own
        });
        let coupling = directions.each_ref().map(|direction| {
            let rows = stiffness.values().chunks_exact(12);
            rows.map(|row| dot(row, direction)).collect::<Vec<_>>()
        });
        let held: [[Real; TURNS]; TURNS] =
            std::array::from_fn(|i| std::array::from_fn(|j| dot(&directions[i], &coupling[j])));
        // Rows of `I + C PᵀK P`, with `C` and `s₀` beside them.
        let mut rows = [[0.0; 2 * TURNS + 1]; TURNS];
        for (i, row) in rows.iter_mut().enumerate() {
            for j in 0..TURNS {
                row[j] = (0..TURNS)
                    .map(|k| added.flexibility[i][k] * held[k][j])
                    .sum();
                row[TURNS + j] = added.flexibility[i][j];
            }
            row[i] += 1.0;
            row[2 * TURNS] = added.turns[i];
            for value in row {
                finite(*value, "Curvature of a cracked member")?;
            }
        }
        reduce(&mut rows)?;
        Ok(Self {
            coupling,
            softening: rows.map(|row| std::array::from_fn(|j| row[TURNS + j])),
            turns: rows.map(|row| row[2 * TURNS]),
            directions,
        })
    }

    /// Matrix of the member between its nodes, exactly symmetric.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn stiffness(&self, own: &DMat) -> EResult<DMat> {
        let mut out = own.values().to_vec();
        for r in 0..12 {
            for c in 0..=r {
                let mut taken = 0.0;
                for i in 0..TURNS {
                    for j in 0..TURNS {
                        let mean = 0.5 * (self.softening[i][j] + self.softening[j][i]);
                        taken += self.coupling[i][r] * mean * self.coupling[j][c];
                    }
                }
                let value = finite(out[12 * r + c] - taken, "Matrix of a cracked member")?;
                out[12 * r + c] = value;
                out[12 * c + r] = value;
            }
        }
        DMat::new(12, 12, out)
    }

    /// Loads of the nodes for some that the member had.
    pub fn load(&self, own: &[Real]) -> Vec<Real> {
        self.pushed(own, self.slips(own))
    }

    /// Loads of the nodes that bend the member as its free curvature does.
    pub fn free_load(&self) -> Vec<Real> {
        self.pushed(&[0.0; 12], self.turns.map(|turn| -turn))
    }

    fn pushed(&self, own: &[Real], slips: [Real; TURNS]) -> Vec<Real> {
        let mut out = own.to_vec();
        for (column, slip) in self.coupling.iter().zip(slips) {
            for (value, k) in out.iter_mut().zip(column) {
                *value -= k * slip;
            }
        }
        out
    }

    /// Turns that moments on the ends would give, for some forces on the nodes.
    fn slips(&self, forces: &[Real]) -> [Real; TURNS] {
        let moments = self.directions.each_ref().map(|d| dot(d, forces));
        self.softening.map(|row| dot(&row, &moments))
    }

    /// Displacements that the member sees with its own stiffness, for those of the nodes and
    /// its own `load`.
    pub fn seen(&self, moved: &[Real], load: &[Real]) -> Vec<Real> {
        let forces = self.coupling.each_ref().map(|column| dot(column, moved));
        let loaded = self.slips(load);
        let mut out = moved.to_vec();
        for (i, direction) in self.directions.iter().enumerate() {
            let slip = dot(&self.softening[i], &forces) - loaded[i] + self.turns[i];
            for (value, direction) in out.iter_mut().zip(direction) {
                *value -= slip * direction;
            }
        }
        out
    }
}

fn dot(a: &[Real], b: &[Real]) -> Real {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// Leaves the identity in the first columns.
fn reduce<const N: usize>(rows: &mut [[Real; N]; TURNS]) -> EResult<()> {
    for i in 0..TURNS {
        let size = |row: &[Real; N]| row[i].abs();
        let pivot = (i..TURNS).fold(i, |best, r| {
            if size(&rows[r]) > size(&rows[best]) {
                r
            } else {
                best
            }
        });
        rows.swap(i, pivot);
        let own = rows[i];
        if own[i].abs() < 1e-12 {
            let text = "A cracked member has no stiffness left.";
            return Err(EngineError::new("ENG-E-0006", text));
        }
        rows[i] = own.map(|value| value / own[i]);
        let own = rows[i];
        for (r, row) in rows.iter_mut().enumerate() {
            if r != i {
                let share = row[i];
                for (value, above) in row.iter_mut().zip(own) {
                    *value -= share * above;
                }
            }
        }
    }
    Ok(())
}
