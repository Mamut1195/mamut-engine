//! Elastic stresses of a section that is built, loaded, and prestressed by stages.
use crate::section::{Bar, Shape};
use crate::{finite, invalid, positive};
use engine_core::{EResult, EngineError, Real};

/// Forces per unit of `[ε0, κy, κz]` with a modulus of 1.
type Matrix = [[Real; 3]; 3];

/// Part of a section that appears at once, elastic in tension and compression.
#[derive(Clone, Debug)]
pub struct Piece {
    geometry: Matrix,
    /// Where its stresses are read.
    points: Vec<[Real; 2]>,
    modulus: Real,
    bonded: bool,
}

/// Piece that appears in a stage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Added {
    /// Position in the pieces of the section.
    pub piece: usize,
    /// Stress of a tendon when it is anchored, Pa; zero for the rest.
    pub stress: Real,
    /// Whether the tendon was stressed before the concrete was cast around it, so that the
    /// section takes some of its stress away when it receives the force.
    pub pretensioned: bool,
}

/// What time does to a piece between two stages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interval {
    /// Position in the pieces of the section.
    pub piece: usize,
    /// Creep strain that the stress at the start of the interval causes in it, over its
    /// elastic strain.
    pub creep: Real,
    /// Ageing coefficient, from 0 to 1, of the creep of the stress that changes meanwhile.
    pub ageing: Real,
    /// Strain without stress; negative when it shortens.
    pub shrinkage: Real,
    /// Stress that steel loses at constant strain, Pa; for a tendon without bond, all that it
    /// loses.
    pub relaxation: Real,
}

/// Instant of the construction. First passes the time since the stage before; then pieces
/// appear, tendons are anchored, and the force acts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stage {
    /// Pieces that age in the time before the stage; the rest only follow the strains.
    pub interval: Vec<Interval>,
    /// Pieces that appear, without strain or with that of their tendon.
    pub add: Vec<Added>,
    /// `[axial, My, Mz]` that the section receives, besides those of earlier stages, N and N·m.
    pub force: [Real; 3],
}

/// Stresses of a piece at the end of a stage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PieceState {
    /// Least and greatest stress at its corners or bars, Pa; tension is positive.
    pub stress: [Real; 2],
    /// Elastic strain at the origin, κy, and κz; `None` for a tendon without bond.
    pub elastic: Option<[Real; 3]>,
}

/// State of the section at the end of a stage.
#[derive(Clone, Debug, PartialEq)]
pub struct StageState {
    /// Strain at the origin, κy, and κz since the first stage, with creep and shrinkage.
    pub strains: [Real; 3],
    /// Each piece in its order; `None` before it appears.
    pub pieces: Vec<Option<PieceState>>,
}

/// Section that is built by stages.
#[derive(Clone, Debug)]
pub struct Construction {
    pieces: Vec<Piece>,
    size: Real,
}

fn times(m: &Matrix, v: [Real; 3]) -> [Real; 3] {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

fn add(to: &mut [Real; 3], factor: Real, v: [Real; 3]) {
    for (sum, value) in to.iter_mut().zip(v) {
        *sum += factor * value;
    }
}

fn matrix([a, y, z, yy, zz, yz]: [Real; 6]) -> Matrix {
    [[a, z, -y], [z, zz, -yz], [-y, -yz, yy]]
}

impl Piece {
    /// Concrete or steel of a shape with its modulus, Pa.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a modulus that is not finite and positive.
    pub fn new(shape: &Shape, modulus: Real) -> EResult<Self> {
        let p = shape.properties();
        let ([y, z], a) = (p.centroid, p.area);
        let second = [p.iz + a * y * y, p.iy + a * z * z, p.iyz + a * y * z];
        Ok(Self {
            geometry: matrix([a, a * y, a * z, second[0], second[1], second[2]]),
            points: shape.edges().map(|(p, _)| p).collect(),
            modulus: positive(modulus, "modulus (Pa)")?,
            bonded: true,
        })
    }

    /// Bars or tendons with bond.
    ///
    /// # Errors
    /// As [`Self::new`], or without bars.
    pub fn bars(bars: &[Bar], modulus: Real) -> EResult<Self> {
        let mut sum = [0.0; 6];
        for b in bars {
            let (a, y, z) = (positive(b.area, "bar area (m²)")?, b.y, b.z);
            let own = [a, a * y, a * z, a * y * y, a * z * z, a * y * z];
            for (total, value) in sum.iter_mut().zip(own) {
                *total += finite(value, "bar position (m)")?;
            }
        }
        if bars.is_empty() {
            return Err(invalid("A group of bars needs at least one."));
        }
        Ok(Self {
            geometry: matrix(sum),
            points: bars.iter().map(|b| [b.y, b.z]).collect(),
            modulus: positive(modulus, "modulus (Pa)")?,
            bonded: true,
        })
    }

    /// Tendons without bond: only their relaxation changes their stress.
    ///
    /// # Errors
    /// As [`Self::bars`].
    pub fn unbonded(bars: &[Bar]) -> EResult<Self> {
        let piece = Self::bars(bars, 1.0)?;
        Ok(Self {
            bonded: false,
            ..piece
        })
    }

    /// The same piece without the area that another one takes from it, such as its bars. It
    /// leaves it out from the start, also when the other appears later.
    #[must_use]
    pub fn without(mut self, other: &Self) -> Self {
        for (row, less) in self.geometry.iter_mut().zip(other.geometry) {
            for (value, less) in row.iter_mut().zip(less) {
                *value -= less;
            }
        }
        self
    }

    fn range(&self, [origin, ky, kz]: [Real; 3]) -> [Real; 2] {
        let at = self.points.iter().map(|[y, z]| origin + ky * z - kz * y);
        at.fold([Real::INFINITY, Real::NEG_INFINITY], |[least, most], s| {
            [least.min(s), most.max(s)]
        })
    }
}

impl Construction {
    /// Section with all the pieces that it will have. Each concrete goes without its bars.
    ///
    /// # Errors
    /// `ENG-E-0010` without pieces or with one without area.
    pub fn new(pieces: Vec<Piece>) -> EResult<Self> {
        if pieces.is_empty() || pieces.iter().any(|p| p.geometry[0][0] <= 0.0) {
            return Err(invalid("A section by stages needs pieces with some area."));
        }
        let far = pieces.iter().flat_map(|p| p.points.iter().flatten());
        let size = far.fold(0.0, |m: Real, v| m.max(v.abs()));
        Ok(Self {
            pieces,
            size: if size > 0.0 { size } else { 1.0 },
        })
    }

    /// Follows the section through its stages.
    ///
    /// The creep of each interval takes the stress at its start whole, and that of the stress
    /// that changes in it by the ageing coefficient: it is the age-adjusted effective modulus,
    /// exact for one interval with the right coefficient.
    ///
    /// # Errors
    /// `ENG-E-0010` for a piece that does not exist, appears twice, or ages before it appears,
    /// for values out of range, and for a first stage that cannot hold its force.
    pub fn run(&self, stages: &[Stage]) -> EResult<Vec<StageState>> {
        let mut stress: Vec<Option<[Real; 3]>> = vec![None; self.pieces.len()];
        let mut strains = [0.0; 3];
        let mut states = Vec::with_capacity(stages.len());
        for (index, stage) in stages.iter().enumerate() {
            self.wait(&stage.interval, &mut stress, &mut strains)
                .and_then(|()| self.act(stage, &mut stress, &mut strains))
                .map_err(|mut e| {
                    e.message = format!("Stage {} of the section: {}", index + 1, e.message);
                    e
                })?;
            let state = |(piece, stress): (&Piece, &Option<[Real; 3]>)| {
                stress.map(|s| PieceState {
                    stress: piece.range(s),
                    elastic: piece.bonded.then(|| s.map(|v| v / piece.modulus)),
                })
            };
            states.push(StageState {
                strains,
                pieces: self.pieces.iter().zip(&stress).map(state).collect(),
            });
        }
        Ok(states)
    }

    /// Time between two stages at constant force.
    fn wait(
        &self,
        interval: &[Interval],
        stress: &mut [Option<[Real; 3]>],
        strains: &mut [Real; 3],
    ) -> EResult<()> {
        if interval.is_empty() {
            return Ok(());
        }
        // Modulus and free strain of each piece, and the stress that it loses.
        let mut moduli: Vec<_> = self.pieces.iter().map(|p| p.modulus).collect();
        let mut free = vec![[0.0; 3]; self.pieces.len()];
        let mut lost = vec![0.0; self.pieces.len()];
        let mut seen = vec![false; self.pieces.len()];
        for i in interval {
            for value in [i.creep, i.ageing, i.shrinkage, i.relaxation] {
                finite(value, "creep, shrinkage, or relaxation")?;
            }
            if i.creep < 0.0 || !(0.0..=1.0).contains(&i.ageing) || i.relaxation < 0.0 {
                return Err(invalid(
                    "creep and relaxation cannot be negative, and the ageing coefficient goes from 0 to 1.",
                ));
            }
            let now = stress.get(i.piece).copied().flatten().ok_or_else(|| {
                invalid(
                    "a piece ages before it appears; time passes before the pieces of its stage.",
                )
            })?;
            if std::mem::replace(&mut seen[i.piece], true) {
                return Err(invalid("a piece ages twice in one interval."));
            }
            let modulus = self.pieces[i.piece].modulus;
            free[i.piece] = now.map(|s| i.creep * s / modulus);
            free[i.piece][0] += i.shrinkage;
            moduli[i.piece] = modulus / (1.0 + i.ageing * i.creep);
            lost[i.piece] = i.relaxation;
        }
        let mut k = [[0.0; 3]; 3];
        let mut force = [0.0; 3];
        for (j, piece) in self.pieces.iter().enumerate() {
            if stress[j].is_none() {
                continue;
            }
            add(&mut force, 1.0, times(&piece.geometry, [lost[j], 0.0, 0.0]));
            if piece.bonded {
                grow(&mut k, moduli[j], &piece.geometry);
                add(&mut force, moduli[j], times(&piece.geometry, free[j]));
            }
        }
        let change = self.solve(k, force)?;
        add(strains, 1.0, change);
        for (j, piece) in self.pieces.iter().enumerate() {
            if let Some(s) = &mut stress[j] {
                if piece.bonded {
                    add(s, moduli[j], [0, 1, 2].map(|i| change[i] - free[j][i]));
                }
                s[0] -= lost[j];
            }
        }
        Ok(())
    }

    /// Pieces, tendons, and forces of an instant.
    fn act(
        &self,
        stage: &Stage,
        stress: &mut [Option<[Real; 3]>],
        strains: &mut [Real; 3],
    ) -> EResult<()> {
        let mut force = stage.force;
        for value in force {
            finite(value, "force")?;
        }
        // Tendons that are anchored on the section do not strain with it yet.
        let mut anchored = Vec::new();
        for new in &stage.add {
            let piece = self.pieces.get(new.piece);
            let piece = piece.ok_or_else(|| invalid("a piece of `add` does not exist."))?;
            if stress[new.piece].is_some() {
                return Err(invalid("a piece appears twice."));
            }
            let own = [finite(new.stress, "tendon stress (Pa)")?, 0.0, 0.0];
            add(&mut force, -1.0, times(&piece.geometry, own));
            stress[new.piece] = Some(own);
            if new.stress != 0.0 && !new.pretensioned {
                anchored.push(new.piece);
            }
        }
        if force == [0.0; 3] {
            return Ok(());
        }
        let follows = |j: usize| self.pieces[j].bonded && !anchored.contains(&j);
        let mut k = [[0.0; 3]; 3];
        for (j, piece) in self.pieces.iter().enumerate() {
            if stress[j].is_some() && follows(j) {
                grow(&mut k, piece.modulus, &piece.geometry);
            }
        }
        let change = self.solve(k, force)?;
        add(strains, 1.0, change);
        for (j, piece) in self.pieces.iter().enumerate() {
            if let Some(s) = stress[j].as_mut().filter(|_| follows(j)) {
                add(s, piece.modulus, change);
            }
        }
        Ok(())
    }

    fn solve(&self, k: Matrix, force: [Real; 3]) -> EResult<[Real; 3]> {
        let scale = [1.0, 1.0 / self.size, 1.0 / self.size];
        let a = [0, 1, 2].map(|i| [0, 1, 2].map(|j| k[i][j] * scale[i] * scale[j]));
        let b = [0, 1, 2].map(|i| force[i] * scale[i]);
        let minor = |r: [usize; 2], c: [usize; 2]| {
            a[r[0]][c[0]] * a[r[1]][c[1]] - a[r[0]][c[1]] * a[r[1]][c[0]]
        };
        let rest = [[1, 2], [2, 0], [0, 1]];
        let adjoint = [0, 1, 2].map(|i| [0, 1, 2].map(|j| minor(rest[j], rest[i])));
        let det = a[0][0] * adjoint[0][0] + a[0][1] * adjoint[1][0] + a[0][2] * adjoint[2][0];
        let whole = a[0][0] * a[1][1] * a[2][2];
        if det <= 1e-12 * whole || !det.is_finite() {
            return Err(EngineError::new(
                "ENG-E-0010",
                "its pieces have no bending stiffness: add the concrete or the profile before the force or the tendons.",
            ));
        }
        Ok([0, 1, 2].map(|i| {
            let sum = adjoint[i][0] * b[0] + adjoint[i][1] * b[1] + adjoint[i][2] * b[2];
            sum / det * scale[i]
        }))
    }
}

fn grow(k: &mut Matrix, modulus: Real, geometry: &Matrix) {
    for (row, own) in k.iter_mut().zip(geometry) {
        for (value, more) in row.iter_mut().zip(own) {
            *value += modulus * more;
        }
    }
}
