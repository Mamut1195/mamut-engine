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
//! [`couple`] finds the pressures. With the moduli of the result in place of the reference
//! ones, or with the forces [`Coupled::corrections`] on the reference springs, the slab is in
//! equilibrium with the ground.
//!
//! Forces, pressures, and settlements are positive downward, in N, Pa, and m. Derivation in
//! `provenance/ENG-ELM-015.md`.
//!
//! ```
//! use engine_geo::raft::{couple, Contact, SlabResponse};
//! use engine_geo::settlement::{Elastic, Footing, Ground, SoilLayer};
//! use engine_geo::{Layer, Parameter, Provenance, StratifiedProfile};
//! use engine_linalg::DMat;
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
//! let mut flexibility = Vec::new();
//! for a in &cells {
//!     for b in &cells {
//!         flexibility.push(1.0 / (3.0 * k) + a.x * b.x / (2.0 * k));
//!     }
//! }
//! let slab = SlabResponse {
//!     moduli: &[k; 3],
//!     settlements: &[0.01; 3],
//!     flexibility: &DMat::new(3, 3, flexibility)?,
//! };
//! let coupled = couple(&ground, &cells, &slab, Contact::NoTension)?;
//! assert!((coupled.pressures.iter().sum::<f64>() - 300e3).abs() < 1e-3);
//! assert!(coupled.moduli[0] > 1.1 * coupled.moduli[1]);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::settlement::{Footing, Ground};
use engine_core::{EResult, EngineError, Real};
use engine_linalg::{DMat, LinAlgBackend, ReferenceBackend};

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
#[derive(Clone, Copy, Debug)]
pub struct SlabResponse<'a> {
    /// Modulus of the spring of each cell, Pa/m: it pushes with modulus × area × settlement of
    /// the cell.
    pub moduli: &'a [Real],
    /// Settlement of each cell under the loads of the slab, m.
    pub settlements: &'a [Real],
    /// Settlement of the cell of each row for 1 N downward on the cell of each column, m/N.
    pub flexibility: &'a DMat,
}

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

/// Finds the pressures with which the slab and the ground settle the same.
///
/// With `K₀` the reference springs, `C` the flexibility and `w₀` the settlements of the slab on
/// them, `P` the forces on the ground, `s(P)` its settlement and `g ≥ 0` the gap,
/// `w = s − g` and `w = w₀ + C (K₀ w − P)`. Newton's method uses the tangent flexibility of the
/// ground, and each step finds which cells lift.
///
/// The pressures of `cells` are not used. The settlement of the ground under a cell is its
/// mean by four Gauss points. The pressure of a stiff slab grows without limit at its sides, so
/// a rigid square of `n` by `n` equal cells settles about `0.22/n` of itself too much; narrower
/// cells at the sides halve that.
///
/// # Errors
/// `ENG-E-0010` for sizes that do not match, reference moduli that are not positive, or the
/// data of the ground. `ENG-E-0008` for values that are not finite. `ENG-E-0006` when no
/// pressures hold the slab. `ENG-E-0007` when the steps do not converge.
pub fn couple(
    ground: &Ground<'_>,
    cells: &[Footing],
    slab: &SlabResponse<'_>,
    contact: Contact,
) -> EResult<Coupled> {
    let n = cells.len();
    let SlabResponse {
        moduli,
        settlements,
        flexibility,
    } = *slab;
    if n == 0
        || [
            moduli.len(),
            settlements.len(),
            flexibility.rows(),
            flexibility.cols(),
        ] != [n; 4]
    {
        return Err(invalid(format!(
            "{n} cells, {} reference moduli, {} settlements, and a flexibility of {}×{}; give at \
             least one cell and the same number of each.",
            moduli.len(),
            settlements.len(),
            flexibility.rows(),
            flexibility.cols()
        )));
    }
    finite(moduli, "reference modulus")?;
    finite(settlements, "settlement of the slab")?;
    finite(flexibility.values(), "flexibility of the slab")?;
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
    for iteration in 1..=MOST_ITERATIONS {
        let pressed = with_forces(cells, &forces);
        let tangent = ground.mean_flexibility(&pressed)?;
        // Settlement for no force along the tangent: the ground follows `offset + F P`.
        let offset: Vec<Real> = if ground.is_linear() {
            vec![0.0; n]
        } else {
            let settled = ground.mean_settlements(&pressed)?;
            (0..n)
                .map(|i| settled[i] - along(&tangent[i], &forces))
                .collect()
        };
        let (next, gaps) = system.solve(&tangent, &offset, contact)?;
        let predicted: Vec<Real> = (0..n)
            .map(|i| offset[i] + along(&tangent[i], &next))
            .collect();
        forces = next;
        if ground.is_linear() {
            return finish(cells, &springs, &forces, predicted, &gaps, iteration);
        }
        let reached = ground.mean_settlements(&with_forces(cells, &forces))?;
        let error = predicted
            .iter()
            .zip(&reached)
            .fold(0.0, |m: Real, (a, b)| m.max((a - b).abs()));
        if error <= TOLERANCE * largest(&reached) {
            return finish(cells, &springs, &forces, reached, &gaps, iteration);
        }
    }
    Err(EngineError::new(
        "ENG-E-0007",
        format!(
            "Raft: the slab and the ground did not agree after {MOST_ITERATIONS} steps; check the \
             loads and the preconsolidation of the ground."
        ),
    ))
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

fn along(row: &[Real], forces: &[Real]) -> Real {
    row.iter().zip(forces).map(|(f, p)| f * p).sum()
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
    flexibility: &'a DMat,
    springs: &'a [Real],
    loaded: &'a [Real],
}

impl System<'_> {
    /// Forces and gaps for ground that settles `offset + F P`.
    ///
    /// Each cell has one unknown: its force while it presses, its gap once it lifts. A cell
    /// changes side when its unknown comes out negative.
    fn solve(
        &self,
        tangent: &[Vec<Real>],
        offset: &[Real],
        contact: Contact,
    ) -> EResult<(Vec<Real>, Vec<Real>)> {
        let n = offset.len();
        let c = self.flexibility.values();
        // B = I − C K₀, by rows, and B F + C.
        let left: Vec<Real> = (0..n * n)
            .map(|at| Real::from(at / n == at % n) - c[at] * self.springs[at % n])
            .collect();
        let mut pressing = c.to_vec();
        for (row, own) in pressing.chunks_exact_mut(n).zip(left.chunks_exact(n)) {
            for (factor, ground) in own.iter().zip(tangent) {
                for (sum, f) in row.iter_mut().zip(ground) {
                    *sum += factor * f;
                }
            }
        }
        let right: Vec<Real> = (0..n)
            .map(|i| self.loaded[i] - along(&left[n * i..n * (i + 1)], offset))
            .collect();
        let right = DMat::new(n, 1, right)?;
        let mut lifted = vec![false; n];
        for _ in 0..=2 * n {
            // The gaps are measured in the force that would settle the cell as much.
            let matrix = (0..n * n).map(|at| {
                let column = at % n;
                if lifted[column] {
                    -left[at] * tangent[column][column]
                } else {
                    pressing[at]
                }
            });
            let matrix = DMat::new(n, n, matrix.collect())?;
            let solved = ReferenceBackend.solve_dense(&matrix, &right).map_err(|e| {
                EngineError::new(
                    e.code,
                    format!(
                        "Raft: no pressures of the ground hold the slab; check that its loads \
                         press it down inside its base. {}",
                        e.message
                    ),
                )
            })?;
            let values = solved.values();
            let rounding = -1e-12 * largest(values);
            let mut changed = false;
            if contact == Contact::NoTension {
                for (side, value) in lifted.iter_mut().zip(values) {
                    if *value < rounding {
                        *side = !*side;
                        changed = true;
                    }
                }
            }
            if !changed {
                let mut out = (vec![0.0; n], vec![0.0; n]);
                for (i, value) in values.iter().enumerate() {
                    if lifted[i] {
                        out.1[i] = value.max(0.0) * tangent[i][i];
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
