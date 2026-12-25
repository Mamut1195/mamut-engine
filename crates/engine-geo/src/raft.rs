//! Slab on continuous ground: the pressures and the modulus of subgrade reaction, zone by
//! zone, that make the slab and the ground settle the same.
//!
//! Springs do not know of each other: with one modulus everywhere, an even load gives no
//! bending and the edges settle as the center does. Real ground carries load sideways, so the
//! edges of a stiff slab take more pressure and the center of a flexible one settles more. The
//! usual remedy is to choose a modulus per zone by hand. Here it comes out of the settlements
//! that [`Ground`] computes, layers and consolidation included.
//!
//! The base of the slab is divided in cells, rectangles with an even pressure. The slab gives
//! how its cells settle under forces when it rests on some reference springs
//! ([`SlabResponse`]), whatever the elements it is made of and whatever stands on it;
//! [`Raft::couple`] finds the pressures. With the moduli of the result in place of the reference
//! ones, or with the forces [`Coupled::corrections`] on the reference springs, the slab is in
//! equilibrium with the ground.
//!
//! Forces, pressures, and settlements are positive downward, in N, Pa, and m. Derivation in
//! `provenance/ENG-ELM-015.md`.
//!
//! ```
//! use engine_geo::raft::{Contact, Raft, SlabResponse};
//! use engine_geo::settlement::{Elastic, Footing, Ground, SoilLayer};
//! use engine_geo::{Layer, Parameter, Provenance, StratifiedProfile};
//! let measured = |value| Parameter::new(value, Provenance::Measured);
//! let profile = StratifiedProfile::new(
//!     vec![Layer::new(20.0, Some(measured(18.0)), None)],
//!     Some(measured(20.0)),
//!     Some(measured(9.81)),
//! ).unwrap();
//! let elastic = Elastic { modulus: 30e6, poisson: 0.3 };
//! let layer = SoilLayer { thickness: 15.0, elastic, compressibility: None };
//! let ground = Ground::new(vec![layer], &profile, 1.0)?;
//! // A rigid strip of three cells of 1×1 m with 300 kN at its center. On springs of 10 MN/m
//! // per cell it settles 10 mm; a force on a cell moves every cell the same, plus a turn.
//! let cell = |x| Footing { x, y: 0.0, width_x: 1.0, width_y: 1.0, pressure: 0.0 };
//! let cells = [cell(-1.0), cell(0.0), cell(1.0)];
//! let k = 10e6;
//! let flexibility = |forces: &[f64]| {
//!     let total: f64 = forces.iter().sum();
//!     let moment: f64 = forces.iter().zip(&cells).map(|(f, c)| f * c.x).sum();
//!     let settled = cells.iter().map(|c| total / (3.0 * k) + moment * c.x / (2.0 * k));
//!     Ok(settled.collect())
//! };
//! let slab = SlabResponse {
//!     moduli: &[k; 3],
//!     settlements: &[0.01; 3],
//!     flexibility: &flexibility,
//! };
//! let coupled = Raft::new(&ground, &cells)?.couple(&slab, Contact::NoTension)?;
//! assert!((coupled.pressures.iter().sum::<f64>() - 300e3).abs() < 1e-3);
//! assert!(coupled.moduli[0] > 1.1 * coupled.moduli[1]);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::settlement::{Footing, Ground};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

/// Whether the ground can pull the slab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contact {
    /// It pushes and pulls. Ground that consolidates cannot be pulled and gives an error.
    Bonded,
    /// It only pushes: cells may lift off.
    NoTension,
}

/// How a slab settles on reference springs, one per cell.
///
/// The springs only make the slab stable while it is solved: any positive moduli lead to the
/// same result. Those of the order of the ground lose fewer digits.
#[derive(Clone, Copy)]
pub struct SlabResponse<'a> {
    /// Modulus of the spring of each cell, Pa/m: it pushes with modulus × area × settlement of
    /// the cell.
    pub moduli: &'a [Real],
    /// Settlement of each cell under the loads of the slab, m.
    pub settlements: &'a [Real],
    /// Settlement of each cell, m, under forces on the cells alone, N downward. It must be
    /// linear.
    pub flexibility: &'a Flexibility<'a>,
}

/// Settlements for some forces, both cell by cell.
pub type Flexibility<'a> = dyn Fn(&[Real]) -> EResult<Vec<Real>> + 'a;

/// Slab and ground in equilibrium.
#[derive(Clone, Debug, PartialEq)]
pub struct Coupled {
    /// Pressure of each cell on the ground, Pa.
    pub pressures: Vec<Real>,
    /// Settlement of the slab at each cell, m.
    pub settlements: Vec<Real>,
    /// Settlement of the ground at each cell, m: greater than that of the slab where the slab
    /// lifts, equal elsewhere.
    pub ground: Vec<Real>,
    /// Modulus of subgrade reaction of each cell, pressure over settlement, Pa/m; zero where
    /// the slab lifts. A slab on these springs has these pressures and settlements.
    ///
    /// A cell can press on ground that does not settle under it, or that rises; then the
    /// modulus is huge or negative and only [`Self::corrections`] serve.
    pub moduli: Vec<Real>,
    /// Forces, N downward, to add to the cells of the slab on its reference springs so that it
    /// settles like this.
    pub corrections: Vec<Real>,
    /// Steps of Newton's method; ground that only responds elastically needs one.
    pub iterations: usize,
}

impl Coupled {
    /// One modulus per zone, Pa/m, for the zone number of each cell, counted from zero: the
    /// force of its cells over the volume that they displace. Zero for a zone that lifts
    /// whole or has no cells.
    ///
    /// # Errors
    /// `ENG-E-0010` unless there is one zone per cell; `ENG-E-0008` for a result that is not
    /// finite.
    pub fn zone_moduli(&self, cells: &[Footing], zones: &[usize]) -> EResult<Vec<Real>> {
        if cells.len() != self.pressures.len() || zones.len() != cells.len() {
            return Err(invalid(format!(
                "{} cells and {} zones for a result of {} cells; give one per cell.",
                cells.len(),
                zones.len(),
                self.pressures.len()
            )));
        }
        let mut numbers = zones.to_vec();
        numbers.sort_unstable();
        numbers.dedup();
        if numbers.last().is_some_and(|last| *last >= zones.len()) {
            return Err(invalid(
                "number the zones from zero without gaps larger than the cells.".into(),
            ));
        }
        let mut totals = vec![[0.0; 2]; numbers.last().map_or(0, |last| last + 1)];
        for (i, cell) in cells.iter().enumerate() {
            if self.pressures[i] != 0.0 {
                totals[zones[i]][0] += self.pressures[i] * cell.area();
                totals[zones[i]][1] += self.settlements[i] * cell.area();
            }
        }
        let modulus = |[force, volume]: [Real; 2]| if force == 0.0 { 0.0 } else { force / volume };
        let moduli: Vec<Real> = totals.into_iter().map(modulus).collect();
        finite(&moduli, "modulus of a zone")?;
        Ok(moduli)
    }
}

const MOST_ITERATIONS: usize = 50;
/// Largest difference between both settlements, over the largest settlement.
const TOLERANCE: Real = 1e-9;

fn invalid(message: String) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Raft: {message}"))
}

fn finite(values: &[Real], what: &str) -> EResult<()> {
    if values.iter().any(|v| !v.is_finite()) {
        return Err(EngineError::new(
            "ENG-E-0008",
            format!("Raft: a {what} is not finite; check the data."),
        ));
    }
    Ok(())
}

fn largest(values: &[Real]) -> Real {
    values.iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// Ground under the cells of a slab, ready for several load cases.
pub struct Raft<'a> {
    ground: &'a Ground<'a>,
    cells: &'a [Footing],
    /// Flexibility of ground that does not depend on the pressures.
    constant: Option<Columns>,
}

impl<'a> Raft<'a> {
    /// The pressures of `cells` are not used. The settlement of the ground under a cell is its
    /// mean by four Gauss points. The pressure of a stiff slab grows without limit at its
    /// sides, so a rigid square of `n` by `n` equal cells settles about `0.22/n` of itself too
    /// much; narrower cells at the sides halve that.
    ///
    /// # Errors
    /// `ENG-E-0010` without cells or for the data of the ground.
    pub fn new(ground: &'a Ground<'a>, cells: &'a [Footing]) -> EResult<Self> {
        if cells.is_empty() {
            return Err(invalid("give at least one cell.".into()));
        }
        let mut raft = Self {
            ground,
            cells,
            constant: None,
        };
        if ground.is_linear() {
            raft.constant = Some(raft.tangent(&vec![0.0; cells.len()])?);
        }
        Ok(raft)
    }

    fn tangent(&self, forces: &[Real]) -> EResult<Columns> {
        let rows = self
            .ground
            .mean_flexibility(&with_forces(self.cells, forces))?;
        Ok(Columns::new(&rows))
    }

    fn settled(&self, forces: &[Real]) -> EResult<Vec<Real>> {
        self.ground
            .mean_settlements(&with_forces(self.cells, forces))
    }

    /// Finds the pressures with which the slab and the ground settle the same.
    ///
    /// With `K₀` the reference springs, `C` the flexibility and `w₀` the settlements of the
    /// slab on them, `P` the forces on the ground, `s(P)` its settlement and `g ≥ 0` the gap,
    /// `w = s − g` and `w = w₀ + C (K₀ w − P)`. Newton's method uses the tangent flexibility of
    /// the ground, and each step finds which cells lift.
    ///
    /// # Errors
    /// `ENG-E-0010` for sizes that do not match, reference moduli that are not positive, or
    /// the data of the ground. `ENG-E-0008` for values that are not finite. `ENG-E-0006` when
    /// no pressures hold the slab. `ENG-E-0007` when the steps do not converge.
    pub fn couple(&self, slab: &SlabResponse<'_>, contact: Contact) -> EResult<Coupled> {
        let cells = self.cells;
        let n = cells.len();
        let SlabResponse {
            moduli,
            settlements,
            flexibility,
        } = *slab;
        if [moduli.len(), settlements.len()] != [n; 2] {
            return Err(invalid(format!(
                "{n} cells, {} reference moduli, and {} settlements; give the same number of \
                 each.",
                moduli.len(),
                settlements.len(),
            )));
        }
        finite(moduli, "reference modulus")?;
        finite(settlements, "settlement of the slab")?;
        if moduli.iter().any(|k| *k <= 0.0) {
            return Err(invalid("the reference moduli must be positive.".into()));
        }
        let springs: Vec<Real> = cells
            .iter()
            .zip(moduli)
            .map(|(c, k)| c.area() * k)
            .collect();
        let system = System {
            flexibility,
            springs: &springs,
            loaded: settlements,
        };
        // The reaction of the reference springs already balances the loads.
        let start = springs.iter().zip(settlements).map(|(k, w)| k * w);
        let mut forces: Vec<Real> = match contact {
            Contact::Bonded => start.collect(),
            Contact::NoTension => start.map(|p| p.max(0.0)).collect(),
        };
        let mut settled = match self.constant {
            Some(_) => vec![],
            None => self.settled(&forces)?,
        };
        for iteration in 1..=MOST_ITERATIONS {
            let current;
            // Settlement for no force along the tangent: the ground follows `offset + F P`.
            let (tangent, offset) = match &self.constant {
                Some(constant) => (constant, vec![0.0; n]),
                None => {
                    current = self.tangent(&forces)?;
                    let along = current.times(&forces);
                    let offset = settled.iter().zip(along).map(|(s, f)| s - f).collect();
                    (&current, offset)
                }
            };
            let (next, gaps) = system.solve(tangent, &offset, contact, &forces)?;
            let along = tangent.times(&next);
            let predicted: Vec<Real> = offset.iter().zip(along).map(|(o, f)| o + f).collect();
            forces = next;
            if self.constant.is_some() {
                return finish(cells, &springs, &forces, predicted, &gaps, iteration);
            }
            settled = self.settled(&forces)?;
            let error = predicted
                .iter()
                .zip(&settled)
                .fold(0.0, |m: Real, (a, b)| m.max((a - b).abs()));
            if error <= TOLERANCE * largest(&settled) {
                return finish(cells, &springs, &forces, settled, &gaps, iteration);
            }
        }
        Err(EngineError::new(
            "ENG-E-0007",
            format!(
                "Raft: the slab and the ground did not agree after {MOST_ITERATIONS} steps; check \
                 the loads and the preconsolidation of the ground."
            ),
        ))
    }
}

fn finish(
    cells: &[Footing],
    springs: &[Real],
    forces: &[Real],
    ground: Vec<Real>,
    gaps: &[Real],
    iterations: usize,
) -> EResult<Coupled> {
    let settlements: Vec<Real> = ground.iter().zip(gaps).map(|(s, g)| s - g).collect();
    let pressures: Vec<Real> = forces
        .iter()
        .zip(cells)
        .map(|(p, c)| p / c.area())
        .collect();
    let moduli: Vec<Real> = pressures
        .iter()
        .zip(&settlements)
        .map(|(p, w)| if *p == 0.0 { 0.0 } else { p / w })
        .collect();
    let corrections: Vec<Real> = (0..cells.len())
        .map(|i| springs[i] * settlements[i] - forces[i])
        .collect();
    finite(&moduli, "modulus of a cell")?;
    finite(&corrections, "correction")?;
    Ok(Coupled {
        pressures,
        settlements,
        ground,
        moduli,
        corrections,
        iterations,
    })
}

/// Square matrix by columns, so that a product adds whole columns.
struct Columns {
    n: usize,
    values: Vec<Real>,
}

impl Columns {
    fn new(rows: &[Vec<Real>]) -> Self {
        let n = rows.len();
        let mut values = vec![0.0; n * n];
        for (i, row) in rows.iter().enumerate() {
            for (j, value) in row.iter().enumerate() {
                values[n * j + i] = *value;
            }
        }
        Self { n, values }
    }

    fn diagonal(&self, i: usize) -> Real {
        self.values[(self.n + 1) * i]
    }

    fn times(&self, x: &[Real]) -> Vec<Real> {
        let mut out = vec![0.0; self.n];
        for (column, x) in self.values.chunks_exact(self.n).zip(x) {
            if *x != 0.0 {
                add(&mut out, *x, column);
            }
        }
        out
    }
}

/// `sum += factor · values`.
fn add(sum: &mut [Real], factor: Real, values: &[Real]) {
    for (sum, value) in sum.iter_mut().zip(values) {
        *sum += factor * value;
    }
}

fn dot(a: &[Real], b: &[Real]) -> Real {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn with_forces(cells: &[Footing], forces: &[Real]) -> Vec<Footing> {
    let pressed = |(cell, force): (&Footing, &Real)| Footing {
        pressure: force / cell.area(),
        ..*cell
    };
    cells.iter().zip(forces).map(pressed).collect()
}

/// The slab on its reference springs.
struct System<'a> {
    flexibility: &'a Flexibility<'a>,
    springs: &'a [Real],
    loaded: &'a [Real],
}

impl System<'_> {
    /// `w − C (K₀ w − P)`.
    fn unsprung(&self, settlements: &[Real], forces: Option<&[Real]>) -> EResult<Vec<Real>> {
        let springs = self.springs.iter().zip(settlements);
        let mut held: Vec<Real> = springs.map(|(k, w)| k * w).collect();
        if let Some(forces) = forces {
            add(&mut held, -1.0, forces);
        }
        let mut out = (self.flexibility)(&held)?;
        if out.len() != held.len() {
            return Err(invalid(format!(
                "the flexibility of the slab gave {} settlements for {} cells.",
                out.len(),
                held.len()
            )));
        }
        finite(&out, "settlement of the slab")?;
        for (out, w) in out.iter_mut().zip(settlements) {
            *out = w - *out;
        }
        Ok(out)
    }

    /// Forces and gaps for ground that settles `offset + F P`, from some near forces.
    ///
    /// Each cell has one unknown: its force while it presses, its gap once it lifts. A cell
    /// changes side when its unknown comes out negative.
    fn solve(
        &self,
        tangent: &Columns,
        offset: &[Real],
        contact: Contact,
        near: &[Real],
    ) -> EResult<(Vec<Real>, Vec<Real>)> {
        let n = offset.len();
        let mut right = self.unsprung(offset, None)?;
        for (right, w) in right.iter_mut().zip(self.loaded) {
            *right = w - *right;
        }
        let mut lifted = vec![false; n];
        let mut values = near.to_vec();
        // Which cells lift comes out before the last digits do.
        let mut wanted = match contact {
            Contact::Bonded => WANTED,
            Contact::NoTension => ROUGH,
        };
        for _ in 0..=2 * n {
            // The gaps are measured in the force that would settle the cell as much.
            let split = |x: &[Real]| {
                let mut out = (x.to_vec(), vec![0.0; n]);
                for i in (0..n).filter(|i| lifted[*i]) {
                    out.0[i] = 0.0;
                    out.1[i] = x[i] * tangent.diagonal(i);
                }
                out
            };
            let apply = |x: &[Real]| {
                let (forces, gaps) = split(x);
                let mut settlements = tangent.times(&forces);
                add(&mut settlements, -1.0, &gaps);
                self.unsprung(&settlements, Some(&forces))
            };
            let error;
            (values, error) = gmres(&apply, &right, values, wanted)?;
            // Beyond the error of the solution.
            let rounding = -(1e3 * wanted).max(10.0 * error) * largest(&values);
            let mut changed = false;
            if contact == Contact::NoTension {
                for (side, value) in lifted.iter_mut().zip(&mut values) {
                    if *value < rounding {
                        *side = !*side;
                        *value = 0.0;
                        changed = true;
                    }
                }
            }
            if !changed && wanted > WANTED {
                wanted = WANTED;
            } else if !changed {
                let mut out = (vec![0.0; n], vec![0.0; n]);
                for (i, value) in values.iter().enumerate() {
                    if lifted[i] {
                        out.1[i] = value.max(0.0) * tangent.diagonal(i);
                    } else {
                        out.0[i] = match contact {
                            Contact::Bonded => *value,
                            Contact::NoTension => value.max(0.0),
                        };
                    }
                }
                return Ok(out);
            }
            if lifted.iter().all(|l| *l) {
                break;
            }
        }
        Err(EngineError::new(
            "ENG-E-0007",
            "Raft: the part of the slab that lifts does not settle; check that the loads press \
             the slab down inside its base.",
        ))
    }
}

/// Directions before a restart, which bounds the memory.
const DIRECTIONS: usize = 200;
/// Residual that the iteration looks for over the right-hand side, and while some cells may
/// still lift.
const WANTED: Real = 1e-13;
const ROUGH: Real = 1e-7;
/// Largest residual that is a solution when it no longer falls: the settlements of an almost
/// rigid slab lose digits.
const ACCEPTED: Real = 1e-8;

/// Solves `A x = b` by the generalized minimal residual method, from `x`. The ground spreads
/// the forces smoothly and the slab only holds those of long waves, so few directions are
/// enough whatever the number of cells. It also gives the residual over that of zero.
fn gmres(
    apply: &dyn Fn(&[Real]) -> EResult<Vec<Real>>,
    b: &[Real],
    mut x: Vec<Real>,
    wanted: Real,
) -> EResult<(Vec<Real>, Real)> {
    let norm = |v: &[Real]| math::sqrt(dot(v, v));
    let scale = norm(b);
    if scale == 0.0 {
        return Ok((vec![0.0; b.len()], 0.0));
    }
    let mut last = Real::INFINITY;
    loop {
        let mut residual = apply(&x)?;
        for (r, b) in residual.iter_mut().zip(b) {
            *r = b - *r;
        }
        let size = norm(&residual);
        if size <= wanted * scale || (size <= ACCEPTED * scale && size > 0.1 * last) {
            return Ok((x, size / scale));
        }
        if !size.is_finite() || size > 0.5 * last {
            return Err(EngineError::new(
                "ENG-E-0006",
                "Raft: no pressures of the ground hold the slab; check that its loads press it \
                 down inside its base.",
            ));
        }
        last = size;
        let mut basis = vec![residual.iter().map(|r| r / size).collect::<Vec<Real>>()];
        // Triangular factor by columns, the turns that make it, and the turned residual.
        let mut triangle: Vec<Vec<Real>> = Vec::new();
        let mut turns: Vec<[Real; 2]> = Vec::new();
        let mut turned = vec![size];
        while turns.len() < DIRECTIONS.min(b.len()) {
            let k = turns.len();
            let mut next = apply(&basis[k])?;
            let before = norm(&next);
            let mut column = vec![0.0; k + 1];
            // Twice: once loses digits when the direction is almost among the others.
            for _ in 0..2 {
                for (h, v) in column.iter_mut().zip(&basis) {
                    let part = dot(v, &next);
                    *h += part;
                    add(&mut next, -part, v);
                }
            }
            let rest = norm(&next);
            for (i, [c, s]) in turns.iter().enumerate() {
                let (a, b) = (column[i], column[i + 1]);
                column[i] = c * a + s * b;
                column[i + 1] = c * b - s * a;
            }
            let pivot = math::hypot(column[k], rest);
            if pivot <= 1e-15 * before || pivot == 0.0 {
                // A direction that the matrix erases: the restart finds out.
                break;
            }
            let [c, s] = [column[k] / pivot, rest / pivot];
            column[k] = pivot;
            triangle.push(column);
            turns.push([c, s]);
            let own = turned[k];
            turned[k] = c * own;
            turned.push(-s * own);
            if (s * own).abs() <= 0.5 * wanted * scale || rest <= 1e-15 * before {
                break;
            }
            basis.push(next.iter().map(|v| v / rest).collect());
        }
        let mut factors = vec![0.0; triangle.len()];
        for i in (0..triangle.len()).rev() {
            let known: Real = (i + 1..triangle.len())
                .map(|j| triangle[j][i] * factors[j])
                .sum();
            factors[i] = (turned[i] - known) / triangle[i][i];
        }
        for (factor, v) in factors.iter().zip(&basis) {
            add(&mut x, *factor, v);
        }
    }
}
