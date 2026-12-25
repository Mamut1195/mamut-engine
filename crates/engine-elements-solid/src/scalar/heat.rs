//! Temperature of a body: steady, or in time with the heat of hydration of the concrete.
//!
//! The time integration is a two-stage diagonally implicit scheme of second order that damps
//! what the step is too long to follow (SDIRK2, γ = 1 − 1/√2). Both stages share the matrix, so
//! equal steps cost one factorization in total.
use super::element::{add_face, add_face_exchange, elements, square, storage, ScalarElement};
use super::linear::{given_values, LinearField};
use super::{Conductivity, FlowPoint};
use crate::mesh::Mesh;
use crate::{finite, invalid, size};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

/// Thermal properties of a material.
#[derive(Clone, Debug, PartialEq)]
pub struct HeatMaterial {
    /// Conductivity, W/(m·K).
    pub conductivity: Conductivity,
    /// Heat per volume that raises the temperature one kelvin, J/(m³·K): density times
    /// specific heat.
    pub capacity: Real,
    /// Heat that the material gives off by itself.
    pub release: Option<HeatRelease>,
}

/// Heat of hydration as a function of the age of the concrete.
#[derive(Clone, Debug, PartialEq)]
pub struct HeatRelease {
    /// Age in s and heat given off until then in J/m³, both increasing, from `(0, 0)`.
    /// Straight between points and constant after the last one. In a test without heat loss
    /// it is the capacity times the rise of temperature.
    pub curve: Vec<(Real, Real)>,
    /// How the temperature hastens the reaction. Without it the age is the time.
    pub maturity: Option<Maturity>,
}

/// Arrhenius law: one second at temperature `T` ages the concrete as
/// `exp(activation · (1/reference − 1/T))` seconds at the reference one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Maturity {
    /// Activation energy divided by the gas constant, K.
    pub activation: Real,
    /// Temperature at which the curve was measured, in kelvin.
    pub reference: Real,
    /// What to add to the temperatures of the problem to have kelvin: 273.15 if they are in
    /// degrees Celsius, 0 if already in kelvin.
    pub zero: Real,
}

impl HeatRelease {
    /// ENG-E-0010 for a curve or a maturity that means nothing.
    pub fn check(&self) -> EResult<()> {
        let flat: Vec<Real> = self.curve.iter().flat_map(|&(t, q)| [t, q]).collect();
        finite(&flat, "Heat curve")?;
        let rises = self
            .curve
            .windows(2)
            .all(|w| w[1].0 > w[0].0 && w[1].1 >= w[0].1);
        if self.curve.first() != Some(&(0.0, 0.0)) || self.curve.len() < 2 || !rises {
            return Err(invalid(
                "Heat curve: start at (0, 0) and give increasing ages with heat that never falls.",
            ));
        }
        if let Some(m) = self.maturity {
            finite(&[m.activation, m.reference, m.zero], "Maturity")?;
            if m.activation < 0.0 || m.reference <= 0.0 {
                return Err(invalid(
                    "Maturity: the activation must be zero or greater and the reference temperature above 0 K.",
                ));
            }
        }
        Ok(())
    }
    fn heat(&self, age: Real) -> Real {
        let k = self.curve.partition_point(|p| p.0 <= age);
        match self.curve.get(k) {
            None => self.curve[self.curve.len() - 1].1,
            Some(&(t1, q1)) => {
                let (t0, q0) = self.curve[k - 1];
                q0 + (q1 - q0) * (age - t0) / (t1 - t0)
            }
        }
    }
    /// Seconds of age per second.
    fn rate(&self, temperature: Real) -> EResult<Real> {
        let Some(m) = self.maturity else {
            return Ok(1.0);
        };
        let kelvin = temperature + m.zero;
        if kelvin <= 0.0 {
            return Err(invalid(
                "Maturity: a temperature is below 0 K; check `zero`.",
            ));
        }
        Ok(math::exp(m.activation * (1.0 / m.reference - 1.0 / kelvin)))
    }
}

/// What a face exchanges with the outside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HeatFace {
    /// Heat that enters per area, W/m²: sunshine.
    Flux(Real),
    /// Convection to air or water: `coefficient · (outside − surface)` enters.
    Exchange {
        /// W/(m²·K).
        coefficient: Real,
        /// Temperature of the air or water.
        outside: Real,
    },
}

/// Conditions at one time. A face or node not mentioned loses no heat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeatConditions {
    /// Temperature given at a node.
    pub temperatures: Vec<(usize, Real)>,
    /// Exchange on a face: element, face, and kind.
    pub faces: Vec<(usize, usize, HeatFace)>,
    /// Heat generated per volume in each material, W/m³, besides hydration. Empty for none.
    pub generation: Vec<Real>,
}

/// Temperatures at one time.
#[derive(Clone, Debug, PartialEq)]
pub struct HeatState {
    /// Time since the start, s.
    pub time: Real,
    /// Temperature at each node. The difference with the one at which the concrete set is
    /// what [`crate::SolidLoads::temperature`] takes.
    pub temperatures: Vec<Real>,
    /// Age of the concrete at the integration points, s, at the reference temperature.
    ages: Vec<Vec<Real>>,
}

/// Mesh with thermal materials.
pub struct HeatProblem {
    mesh: Mesh,
    materials: Vec<HeatMaterial>,
    elements: Vec<ScalarElement>,
    conduction: Vec<Vec<Real>>,
    storage: Vec<Vec<Real>>,
    /// Last matrix factorized, with what it depends on.
    ready: Option<(Key, LinearField)>,
}

/// What the matrix of a step depends on.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    /// Factor of the conduction; the storage enters if it is not None.
    step: Option<Real>,
    given: Vec<bool>,
    exchanges: Vec<(usize, usize, Real)>,
}

/// Conditions turned into nodal vectors.
struct Boundary {
    given: Vec<Real>,
    source: Vec<Real>,
    key: Key,
}

const MAX_AGE_ITERATIONS: usize = 100;

impl HeatProblem {
    /// `materials` are those that the elements of the mesh refer to by index.
    pub fn new(mesh: Mesh, materials: Vec<HeatMaterial>) -> EResult<Self> {
        for m in &materials {
            finite(&[m.capacity], "Heat capacity")?;
            if m.capacity <= 0.0 {
                return Err(invalid("Heat capacity must be greater than zero."));
            }
            if let Some(release) = &m.release {
                release.check()?;
            }
        }
        let conductivities: Vec<_> = materials.iter().map(|m| m.conductivity).collect();
        let elements = elements(&mesh, &conductivities)?;
        let storage = elements
            .iter()
            .zip(mesh.cells())
            .map(|(e, c)| storage(&mesh, e, materials[c.material].capacity))
            .collect::<EResult<_>>()?;
        Ok(Self {
            conduction: elements.iter().map(|e| e.conduction()).collect(),
            storage,
            mesh,
            materials,
            elements,
            ready: None,
        })
    }
    /// The mesh.
    pub fn mesh(&self) -> &Mesh {
        &self.mesh
    }
    /// State at time zero with a temperature per node and concrete of age zero.
    pub fn initial_state(&self, temperatures: Vec<Real>) -> EResult<HeatState> {
        size(temperatures.len(), self.mesh.nodes().len(), "Temperatures")?;
        finite(&temperatures, "Temperatures")?;
        Ok(HeatState {
            time: 0.0,
            temperatures,
            ages: self
                .elements
                .iter()
                .map(|e| vec![0.0; e.points().len()])
                .collect(),
        })
    }

    fn boundary(&self, conditions: &HeatConditions, step: Option<Real>) -> EResult<Boundary> {
        let count = self.mesh.nodes().len();
        let (is_given, given) = given_values(count, &conditions.temperatures, "Temperature")?;
        let mut source = vec![0.0; count];
        let mut exchanges = Vec::new();
        for &(cell, face, kind) in &conditions.faces {
            match kind {
                HeatFace::Flux(q) => add_face(&self.mesh, (cell, face), &[q], &mut source)?,
                HeatFace::Exchange {
                    coefficient,
                    outside,
                } => {
                    finite(&[coefficient, outside], "Heat exchange")?;
                    if coefficient < 0.0 {
                        return Err(invalid(
                            "Heat exchange: the coefficient must not be negative.",
                        ));
                    }
                    let entering = coefficient * outside;
                    add_face(&self.mesh, (cell, face), &[entering], &mut source)?;
                    exchanges.push((cell, face, coefficient));
                }
            }
        }
        if !conditions.generation.is_empty() {
            size(
                conditions.generation.len(),
                self.materials.len(),
                "Heat generation",
            )?;
            finite(&conditions.generation, "Heat generation")?;
            for (element, cell) in self.elements.iter().zip(self.mesh.cells()) {
                let q = conditions.generation[cell.material];
                add(&mut source, &cell.nodes, &element.source(|_| q));
            }
        }
        Ok(Boundary {
            given,
            source,
            key: Key {
                step,
                given: is_given,
                exchanges,
            },
        })
    }

    /// Factorizes the matrix of a step unless it is the last one used.
    fn prepare(&mut self, key: &Key) -> EResult<()> {
        if self.ready.as_ref().is_some_and(|(k, _)| k == key) {
            return Ok(());
        }
        let factor = key.step.unwrap_or(1.0);
        let mut matrices: Vec<Vec<Real>> = self
            .conduction
            .iter()
            .map(|k| k.iter().map(|v| factor * v).collect())
            .collect();
        if key.step.is_some() {
            for (m, c) in matrices.iter_mut().zip(&self.storage) {
                m.iter_mut().zip(c).for_each(|(m, c)| *m += c);
            }
        }
        for &(cell, face, h) in &key.exchanges {
            add_face_exchange(&self.mesh, (cell, face), factor * h, &mut matrices[cell])?;
        }
        let matrices = matrices.into_iter().map(square).collect::<EResult<_>>()?;
        let field = LinearField::new(&self.mesh, &key.given, matrices)?;
        self.ready = Some((key.clone(), field));
        Ok(())
    }
    fn solve(&mut self, key: &Key, given: &[Real], source: &[Real]) -> EResult<Vec<Real>> {
        self.prepare(key)?;
        match &self.ready {
            Some((_, field)) => field.solve(given, source),
            None => Err(EngineError::new("ENG-E-0012", "Heat: no matrix.")),
        }
    }

    /// Temperatures that no longer change under constant conditions; hydration is over.
    /// ENG-E-0006 if nothing fixes the level of the temperature.
    pub fn steady(&mut self, conditions: &HeatConditions) -> EResult<Vec<Real>> {
        let b = self.boundary(conditions, None)?;
        self.solve(&b.key, &b.given, &b.source)
    }

    /// Advances one step in s. `conditions` gives those of any time in the step; it is called
    /// for two of them. A step shorter than `0.6 · capacity · size² / conductivity`, with the
    /// size of the elements, makes the temperature wave next to a sudden change.
    pub fn advance(
        &mut self,
        from: &HeatState,
        step: Real,
        conditions: &dyn Fn(Real) -> HeatConditions,
    ) -> EResult<HeatState> {
        finite(&[step], "Time step")?;
        if step <= 0.0 {
            return Err(invalid("Time step must be greater than zero."));
        }
        size(from.temperatures.len(), self.mesh.nodes().len(), "State")?;
        // y' = f(y) with stages y1 = y + γΔt f1 and y2 = y + Δt((1 − γ) f1 + γ f2), and
        // f1 = (y1 − y)/(γΔt). The heat released is integrated with the same formulas as the
        // heat stored, so none is lost between them.
        let gamma = 1.0 - math::sqrt(0.5);
        let ratio = (1.0 - gamma) / gamma;
        let first = self.stage(from, from, step, gamma, conditions, 0.0)?;
        let mut second = self.stage(from, &first, step, 1.0, conditions, ratio)?;
        second.time = from.time + step;
        Ok(second)
    }

    /// Solves `y = start + ratio (previous − start) + γΔt f(y)` at `start.time + at · step`.
    fn stage(
        &mut self,
        start: &HeatState,
        previous: &HeatState,
        step: Real,
        at: Real,
        conditions: &dyn Fn(Real) -> HeatConditions,
        ratio: Real,
    ) -> EResult<HeatState> {
        let time = start.time + at * step;
        let implicit = (1.0 - math::sqrt(0.5)) * step;
        let b = self.boundary(&conditions(time), Some(implicit))?;
        let along = |a: Real, b: Real| a + ratio * (b - a);
        let known: Vec<Real> = start
            .temperatures
            .iter()
            .zip(&previous.temperatures)
            .map(|(&a, &b)| along(a, b))
            .collect();
        let mut fixed: Vec<Real> = b.source.iter().map(|q| implicit * q).collect();
        for (c, cell) in self.storage.iter().zip(self.mesh.cells()) {
            let n = cell.nodes.len();
            let stored: Vec<Real> = c
                .chunks_exact(n)
                .map(|row| {
                    row.iter()
                        .zip(&cell.nodes)
                        .map(|(c, &i)| c * known[i])
                        .sum()
                })
                .collect();
            add(&mut fixed, &cell.nodes, &stored);
        }
        let mut now = HeatState {
            time,
            temperatures: previous.temperatures.clone(),
            ages: previous.ages.clone(),
        };
        let depends = self
            .materials
            .iter()
            .any(|m| m.release.as_ref().is_some_and(|r| r.maturity.is_some()));
        for _ in 0..MAX_AGE_ITERATIONS {
            let mut source = fixed.clone();
            for (e, (element, cell)) in self.elements.iter().zip(self.mesh.cells()).enumerate() {
                let Some(release) = &self.materials[cell.material].release else {
                    continue;
                };
                let local = self.mesh.gather(e, &now.temperatures);
                let mut heat = Vec::with_capacity(element.points().len());
                for (k, p) in element.points().iter().enumerate() {
                    let temperature: Real = local.iter().zip(&p.n).map(|(t, n)| t * n).sum();
                    let (a, b) = (start.ages[e][k], previous.ages[e][k]);
                    let age = along(a, b) + implicit * release.rate(temperature)?;
                    now.ages[e][k] = age;
                    heat.push(release.heat(age) - along(release.heat(a), release.heat(b)));
                }
                add(&mut source, &cell.nodes, &element.source(|k| heat[k]));
            }
            let found = self.solve(&b.key, &b.given, &source)?;
            finite(&found, "Temperature")?;
            let largest = found.iter().fold(0.0, |m: Real, t| m.max(t.abs()));
            let change = found
                .iter()
                .zip(&now.temperatures)
                .fold(0.0, |m: Real, (a, b)| m.max((a - b).abs()));
            now.temperatures = found;
            if !depends || change <= 1e-10 * largest {
                return Ok(now);
            }
        }
        Err(EngineError::new(
            "ENG-E-0007",
            "Heat: hydration runs away within the step; shorten it.",
        ))
    }

    /// Gradient in K/m and heat flux in W/m² of each element at its points.
    pub fn flows(&self, temperatures: &[Real]) -> EResult<Vec<Vec<FlowPoint>>> {
        size(temperatures.len(), self.mesh.nodes().len(), "Temperatures")?;
        finite(temperatures, "Temperatures")?;
        Ok(self
            .elements
            .iter()
            .enumerate()
            .map(|(e, element)| element.flows(&self.mesh.gather(e, temperatures), |_| [0.0; 3]))
            .collect())
    }
}

fn add(out: &mut [Real], nodes: &[usize], values: &[Real]) {
    for (&n, v) in nodes.iter().zip(values) {
        out[n] += v;
    }
}
