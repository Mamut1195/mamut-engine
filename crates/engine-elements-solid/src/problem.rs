//! A body made of solid elements: loads, equilibrium, and results.
use crate::element::{Fields, PointState, SolidElement};
use crate::krylov::norm;
use crate::law::SolidMaterial;
use crate::load::FaceLoad;
use crate::mesh::Mesh;
use crate::recovery::{self, SmoothStress};
use crate::system::{self, Unknowns, AXES};
use crate::voigt::Voigt;
use crate::{finite, invalid, size};
use engine_contracts::{DMat, MassKind};
use engine_core::{EResult, EngineError, Real};
use engine_linalg::{guyan_condense, LinAlgBackend, ModeCount, ReferenceBackend, SymFactorization};

/// Displacement given at a node along a global axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Support {
    /// Index of the node.
    pub node: usize,
    /// 0 for X, 1 for Y, 2 for Z.
    pub axis: usize,
    /// Displacement when the loads are complete, m; zero for a fixed support.
    pub displacement: Real,
}

/// Everything that acts on the body at the end of a stage. Fields have one value per node of
/// the mesh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SolidLoads {
    /// Acceleration that gives weight to the materials, m/s²; `[0, -9.81, 0]` in two
    /// dimensions.
    pub acceleration: [Real; 3],
    /// Force on a node, N; of the whole ring if axisymmetric.
    pub nodal: Vec<(usize, [Real; 3])>,
    /// Loads on faces: element, face, and load.
    pub faces: Vec<(usize, usize, FaceLoad)>,
    /// Change of temperature, K.
    pub temperature: Option<Vec<Real>>,
    /// Pore pressure, Pa. With it, the density must be that of the wet ground, and water
    /// outside the body pushes on its surface as a face load.
    pub pore_pressure: Option<Vec<Real>>,
    /// Effective stress present without displacements, Pa. It is not checked for
    /// equilibrium: what the loads do not balance deforms the body.
    pub initial_stress: Option<Vec<Voigt>>,
}

/// How the equilibrium is searched. Elastic bodies take one iteration in one step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NewtonSettings {
    /// Equal steps in which the change of loads is applied at first.
    pub steps: usize,
    /// Iterations allowed in a step before halving it.
    pub max_iterations: usize,
    /// Largest unbalanced force, relative to the applied forces and reactions.
    pub tolerance: Real,
    /// Fraction of the change of loads below which the search stops.
    pub smallest_step: Real,
}

impl Default for NewtonSettings {
    fn default() -> Self {
        Self {
            steps: 1,
            max_iterations: 25,
            tolerance: 1e-8,
            smallest_step: 1e-3,
        }
    }
}

/// Loads in force: external forces, given displacements, and fields.
#[derive(Clone, Debug, PartialEq)]
struct Level {
    external: Vec<Real>,
    given: Vec<Real>,
    temperature: Vec<Real>,
    pore_pressure: Vec<Real>,
    initial_stress: Vec<Voigt>,
}

impl Level {
    /// Point of the straight path between two levels.
    fn between(&self, end: &Self, t: Real) -> Self {
        let mix = |a: &[Real], b: &[Real]| -> Vec<Real> {
            a.iter().zip(b).map(|(a, b)| a + t * (b - a)).collect()
        };
        Self {
            external: mix(&self.external, &end.external),
            given: mix(&self.given, &end.given),
            temperature: mix(&self.temperature, &end.temperature),
            pore_pressure: mix(&self.pore_pressure, &end.pore_pressure),
            initial_stress: self
                .initial_stress
                .iter()
                .zip(&end.initial_stress)
                .map(|(a, b)| std::array::from_fn(|c| a[c] + t * (b[c] - a[c])))
                .collect(),
        }
    }
}

/// Accepted equilibrium of the body.
#[derive(Clone, Debug, PartialEq)]
pub struct SolidState {
    /// Displacements, m: node, then axis.
    pub displacements: Vec<Real>,
    /// Forces that the supports apply on the body, N, in the same order; zero where free.
    pub reactions: Vec<Real>,
    /// Strain and effective stress of each element at its integration points.
    pub points: Vec<Vec<PointState>>,
    histories: Vec<Vec<Real>>,
    level: Level,
}

/// Outcome of applying a stage of loads.
#[derive(Clone, Debug, PartialEq)]
pub struct Advance {
    /// Last equilibrium found.
    pub state: SolidState,
    /// Fraction of the change of loads reached: 1 if complete. Less means that no
    /// equilibrium was found beyond it, usually because the body collapses.
    pub reached: Real,
    /// Iterations made, failed attempts included.
    pub iterations: usize,
}

impl Advance {
    /// True if all the loads were applied.
    pub fn is_complete(&self) -> bool {
        self.reached == 1.0
    }
}

/// Vibration modes of the elastic body.
#[derive(Clone, Debug, PartialEq)]
pub struct SolidModes {
    /// Natural frequencies, Hz, ascending.
    pub frequencies: Vec<Real>,
    /// Shape of each mode, normalized to unit modal mass, in the order of the displacements.
    pub shapes: Vec<Vec<Real>>,
}

/// Mesh with materials and supports, ready to solve.
///
/// The elastic stiffness is factorized once and serves every load and iteration.
pub struct SolidProblem {
    mesh: Mesh,
    elements: Vec<SolidElement>,
    unknowns: Unknowns,
    /// Final value of each given displacement; zero elsewhere.
    given: Vec<Real>,
    factor: Box<dyn SymFactorization>,
}

/// Forces and tangents of all the elements for a trial.
struct Assembled {
    internal: Vec<Real>,
    /// What `internal` would be if its terms did not cancel: a scale for its rounding.
    magnitude: Vec<Real>,
    tangents: Vec<DMat>,
    histories: Vec<Vec<Real>>,
    points: Vec<Vec<PointState>>,
}

impl SolidProblem {
    /// `materials` are those that the elements of the mesh refer to by index.
    /// ENG-E-0006 if the supports leave a motion free.
    pub fn new(mesh: Mesh, materials: &[SolidMaterial], supports: &[Support]) -> EResult<Self> {
        let dim = mesh.domain().dim();
        let elements = build_elements(&mesh, materials)?;
        let count = mesh.nodes().len() * dim;
        let mut given = vec![0.0; count];
        let mut is_given = vec![false; count];
        for s in supports {
            finite(&[s.displacement], "Support displacement")?;
            if s.node >= mesh.nodes().len() || s.axis >= dim {
                return Err(invalid(format!(
                    "Support at node {}, axis {}: the mesh has {} nodes and {dim} axes.",
                    s.node,
                    s.axis,
                    mesh.nodes().len()
                )));
            }
            let i = s.node * dim + s.axis;
            if is_given[i] && given[i] != s.displacement {
                return Err(invalid(format!(
                    "Node {} has two different displacements along axis {}.",
                    s.node, s.axis
                )));
            }
            is_given[i] = true;
            given[i] = s.displacement;
        }
        let location = mesh
            .cells()
            .iter()
            .map(|c| {
                c.nodes
                    .iter()
                    .flat_map(|&n| (0..dim).map(move |a| n * dim + a))
                    .collect()
            })
            .collect();
        let unknowns = Unknowns::new(count, &is_given, location)?;
        let stiffness: Vec<DMat> = elements
            .iter()
            .map(SolidElement::stiffness)
            .collect::<EResult<_>>()?;
        let factor = system::factorize(&unknowns.assemble(&stiffness)?).map_err(|e| {
            match system::singular_equation(&e.entities).and_then(|q| unknowns.free.get(q)) {
                Some(i) => EngineError::new(
                    e.code,
                    format!(
                        "The body can move without deforming, for instance node {} along {}: add supports.",
                        i / dim,
                        AXES[i % dim]
                    ),
                ),
                None => e,
            }
        })?;
        Ok(Self {
            mesh,
            elements,
            unknowns,
            given,
            factor,
        })
    }
    /// The mesh.
    pub fn mesh(&self) -> &Mesh {
        &self.mesh
    }
    /// The elements, in the order of the mesh.
    pub fn elements(&self) -> &[SolidElement] {
        &self.elements
    }

    /// Body without loads, displacements, or stresses.
    pub fn initial_state(&self) -> SolidState {
        let count = self.unknowns.count();
        let nodes = self.mesh.nodes().len();
        SolidState {
            displacements: vec![0.0; count],
            reactions: vec![0.0; count],
            points: self
                .elements
                .iter()
                .map(|e| {
                    let zero = PointState {
                        strain: [0.0; 6],
                        stress: [0.0; 6],
                    };
                    vec![zero; e.samples().len()]
                })
                .collect(),
            histories: self
                .elements
                .iter()
                .map(SolidElement::initial_state)
                .collect(),
            level: Level {
                external: vec![0.0; count],
                given: vec![0.0; count],
                temperature: vec![0.0; nodes],
                pore_pressure: vec![0.0; nodes],
                initial_stress: vec![[0.0; 6]; nodes],
            },
        }
    }

    /// Nodal forces of the loads that act from outside, N.
    fn external(&self, loads: &SolidLoads) -> EResult<Vec<Real>> {
        let dim = self.mesh.domain().dim();
        finite(&loads.acceleration, "Acceleration")?;
        let mut f = vec![0.0; self.unknowns.count()];
        if loads.acceleration != [0.0; 3] {
            for (i, e) in self.elements.iter().enumerate() {
                self.unknowns
                    .scatter(i, &e.self_weight(loads.acceleration)?, &mut f);
            }
        }
        for &(node, force) in &loads.nodal {
            finite(&force, "Nodal force")?;
            if node >= self.mesh.nodes().len() {
                return Err(invalid(format!("Nodal force: node {node} does not exist.")));
            }
            if force[dim..].iter().any(|&v| v != 0.0) {
                return Err(invalid(
                    "Nodal force: a two-dimensional body takes no force along Z.",
                ));
            }
            for axis in 0..dim {
                f[node * dim + axis] += force[axis];
            }
        }
        for (cell, face, load) in &loads.faces {
            // Names the element if it does not exist.
            self.mesh.face_nodes(*cell, *face)?;
            self.unknowns
                .scatter(*cell, &self.elements[*cell].face_load(*face, load)?, &mut f);
        }
        finite(&f, "Loads")?;
        Ok(f)
    }
    fn level(&self, loads: &SolidLoads) -> EResult<Level> {
        let nodes = self.mesh.nodes().len();
        let field = |values: &Option<Vec<Real>>, name: &str| -> EResult<Vec<Real>> {
            let Some(values) = values else {
                return Ok(vec![0.0; nodes]);
            };
            size(values.len(), nodes, name)?;
            finite(values, name)?;
            Ok(values.clone())
        };
        let initial_stress = match &loads.initial_stress {
            Some(values) => {
                size(values.len(), nodes, "Initial stress")?;
                finite(values.as_flattened(), "Initial stress")?;
                values.clone()
            }
            None => vec![[0.0; 6]; nodes],
        };
        Ok(Level {
            external: self.external(loads)?,
            given: self.given.clone(),
            temperature: field(&loads.temperature, "Temperature")?,
            pore_pressure: field(&loads.pore_pressure, "Pore pressure")?,
            initial_stress,
        })
    }

    /// Takes the body from an equilibrium to `loads`, in the given displacements of the
    /// supports too. The loads replace those of `from`; they do not add to them. Plastic
    /// strain accumulates along the path, which is a straight line between both.
    ///
    /// The step is halved when it does not converge. Not reaching the end is an answer, not
    /// an error: see [`Advance::reached`].
    pub fn advance(
        &self,
        from: &SolidState,
        loads: &SolidLoads,
        settings: &NewtonSettings,
    ) -> EResult<Advance> {
        finite(&[settings.tolerance, settings.smallest_step], "Settings")?;
        let valid = |v: Real| v > 0.0 && v <= 1.0;
        if settings.steps == 0
            || settings.max_iterations == 0
            || !valid(settings.tolerance)
            || !valid(settings.smallest_step)
        {
            return Err(invalid(
                "Newton: requires steps and iterations of at least 1, and tolerance and smallest step above 0 and up to 1.",
            ));
        }
        size(from.displacements.len(), self.unknowns.count(), "State")?;
        size(from.histories.len(), self.elements.len(), "State")?;
        let target = self.level(loads)?;
        let mut outcome = Advance {
            state: from.clone(),
            reached: 0.0,
            iterations: 0,
        };
        let mut step = 1.0 / settings.steps as Real;
        while outcome.reached < 1.0 {
            // The last step ends exactly at the target.
            let left = 1.0 - outcome.reached;
            let t = if left <= step * (1.0 + 1e-9) {
                1.0
            } else {
                outcome.reached + step
            };
            let level = from.level.between(&target, t);
            let (found, iterations) = self.equilibrium(&outcome.state, level, settings)?;
            outcome.iterations += iterations;
            match found {
                Some(state) => {
                    outcome.state = state;
                    outcome.reached = t;
                }
                None => {
                    step *= 0.5;
                    if step < settings.smallest_step {
                        break;
                    }
                }
            }
        }
        Ok(outcome)
    }

    /// Newton iteration at one level. None if it does not converge.
    fn equilibrium(
        &self,
        from: &SolidState,
        level: Level,
        settings: &NewtonSettings,
    ) -> EResult<(Option<SolidState>, usize)> {
        let unknowns = &self.unknowns;
        let mut u = from.displacements.clone();
        // The first correction already carries the given displacements: K_fg Δg.
        let change: Vec<Real> = level
            .given
            .iter()
            .zip(&from.level.given)
            .map(|(a, b)| a - b)
            .collect();
        let Some(mut now) = self.respond(&u, from, &level)? else {
            return Ok((None, 0));
        };
        let mut residual = unknowns.reduce(&difference(&level.external, &now.internal));
        if change.iter().any(|&c| c != 0.0) {
            let mut force = vec![0.0; unknowns.count()];
            for (i, k) in now.tangents.iter().enumerate() {
                let moved = unknowns.gather(i, &change);
                let f: Vec<Real> = k
                    .values()
                    .chunks_exact(k.cols())
                    .map(|row| row.iter().zip(&moved).map(|(k, x)| k * x).sum())
                    .collect();
                unknowns.scatter(i, &f, &mut force);
            }
            for (r, f) in residual.iter_mut().zip(unknowns.reduce(&force)) {
                *r -= f;
            }
            for (u, c) in u.iter_mut().zip(&change) {
                *u += c;
            }
        } else if self.balanced(&residual, &now, &level, settings.tolerance) {
            return Ok((Some(self.accept(u, now, level)), 0));
        }
        let mut size = norm(&residual);
        for iteration in 1..=settings.max_iterations {
            let correction =
                unknowns.solve(&now.tangents, self.factor.as_ref(), &residual, 1e-6)?;
            let mut best: Option<(Real, Vec<Real>, Assembled, Vec<Real>)> = None;
            let mut fraction = 1.0;
            for _ in 0..4 {
                let mut next = u.clone();
                for (&i, c) in unknowns.free.iter().zip(&correction) {
                    next[i] += fraction * c;
                }
                if let Some(state) = self.respond(&next, from, &level)? {
                    let r = unknowns.reduce(&difference(&level.external, &state.internal));
                    let r_size = norm(&r);
                    let improves = r_size < size;
                    if best.as_ref().is_none_or(|b| r_size < b.0) {
                        best = Some((r_size, next, state, r));
                    }
                    if improves {
                        break;
                    }
                }
                fraction *= 0.5;
            }
            let Some((r_size, next, state, r)) = best else {
                return Ok((None, iteration));
            };
            (size, u, now, residual) = (r_size, next, state, r);
            if self.balanced(&residual, &now, &level, settings.tolerance) {
                return Ok((Some(self.accept(u, now, level)), iteration));
            }
        }
        Ok((None, settings.max_iterations))
    }

    fn balanced(&self, residual: &[Real], now: &Assembled, level: &Level, tolerance: Real) -> bool {
        // At the given displacements the internal force is the load plus the reaction.
        let size = norm(residual);
        size <= tolerance * norm(&level.external).max(norm(&now.internal))
            || size <= 1e-12 * norm(&now.magnitude)
    }
    fn accept(&self, u: Vec<Real>, now: Assembled, level: Level) -> SolidState {
        let mut reactions = difference(&now.internal, &level.external);
        self.unknowns.free.iter().for_each(|&i| reactions[i] = 0.0);
        SolidState {
            displacements: u,
            reactions,
            points: now.points,
            histories: now.histories,
            level,
        }
    }

    /// Evaluates every element. None if one of them finds no internal equilibrium.
    fn respond(&self, u: &[Real], from: &SolidState, level: &Level) -> EResult<Option<Assembled>> {
        let count = self.unknowns.count();
        let mut out = Assembled {
            internal: vec![0.0; count],
            magnitude: vec![0.0; count],
            tangents: Vec::with_capacity(self.elements.len()),
            histories: Vec::with_capacity(self.elements.len()),
            points: Vec::with_capacity(self.elements.len()),
        };
        for (i, element) in self.elements.iter().enumerate() {
            let temperature = self.mesh.gather(i, &level.temperature);
            let pore_pressure = self.mesh.gather(i, &level.pore_pressure);
            let initial_stress = self.mesh.gather(i, &level.initial_stress);
            let fields = Fields {
                temperature: Some(&temperature),
                pore_pressure: Some(&pore_pressure),
                initial_stress: Some(&initial_stress),
            };
            let local = self.unknowns.gather(i, u);
            let response = match element.respond(&local, &from.histories[i], &fields) {
                Err(e) if e.code == "ENG-E-0007" => return Ok(None),
                other => other?,
            };
            let force = &response.internal_force;
            self.unknowns.scatter(i, force, &mut out.internal);
            self.unknowns.scatter(
                i,
                &element.uncancelled(&response.points),
                &mut out.magnitude,
            );
            out.tangents.push(response.tangent);
            out.histories.push(response.trial_state);
            out.points.push(response.points);
        }
        Ok(Some(out))
    }

    /// Smooth effective stresses at the nodes and the estimated error of the mesh.
    pub fn smooth(&self, state: &SolidState) -> SmoothStress {
        let stress: Vec<Vec<Voigt>> = state
            .points
            .iter()
            .map(|p| p.iter().map(|s| s.stress).collect())
            .collect();
        recovery::smooth(&self.mesh, &self.elements, &stress)
    }

    /// Lowest vibration modes of the elastic body with the supports fixed.
    /// ENG-E-0010 if every density is zero.
    pub fn modes(&self, kind: MassKind, count: usize) -> EResult<SolidModes> {
        let stiffness: Vec<DMat> = self
            .elements
            .iter()
            .map(SolidElement::stiffness)
            .collect::<EResult<_>>()?;
        let mass: Vec<DMat> = self
            .elements
            .iter()
            .map(|e| e.mass(kind))
            .collect::<EResult<_>>()?;
        if mass.iter().all(|m| m.values().iter().all(|&v| v == 0.0)) {
            return Err(invalid("Modes: every material has zero density."));
        }
        let k = self.unknowns.assemble(&stiffness)?;
        let m = self.unknowns.assemble(&mass)?;
        let count = ModeCount::Exactly(count);
        let mut go_on = || Ok(());
        let mut backend = ReferenceBackend;
        let found = match backend.sparse_lowest_modes_with_check(&k, &m, count, &mut go_on)? {
            Some(found) => found,
            // Elements without mass follow the others.
            None => match guyan_condense(&mut backend, &k, &m)? {
                Some(reduced) => {
                    let mut found = backend.lowest_modes_with_check(
                        &reduced.stiffness,
                        &reduced.mass,
                        count,
                        &mut go_on,
                    )?;
                    found.vectors = reduced.recover(&found.vectors)?;
                    found
                }
                None => backend.lowest_modes_with_check(&k, &m, count, &mut go_on)?,
            },
        };
        let cols = found.vectors.cols();
        Ok(SolidModes {
            frequencies: found
                .eigenvalues
                .iter()
                .map(|&w2| engine_core::math::sqrt(w2.max(0.0)) / (2.0 * std::f64::consts::PI))
                .collect(),
            shapes: (0..cols)
                .map(|c| {
                    let mut shape = vec![0.0; self.unknowns.count()];
                    for (row, &i) in self.unknowns.free.iter().enumerate() {
                        shape[i] = found.vectors.values()[row * cols + c];
                    }
                    shape
                })
                .collect(),
        })
    }
}

fn build_elements(mesh: &Mesh, materials: &[SolidMaterial]) -> EResult<Vec<SolidElement>> {
    mesh.cells()
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let material = materials.get(c.material).ok_or_else(|| {
                invalid(format!(
                    "Element {i}: material {} does not exist; there are {}.",
                    c.material,
                    materials.len()
                ))
            })?;
            SolidElement::new(c.cell, mesh.domain(), &mesh.coords(i), material).map_err(|mut e| {
                e.message = format!("Element {i}: {}", e.message);
                e
            })
        })
        .collect()
}

fn difference(a: &[Real], b: &[Real]) -> Vec<Real> {
    a.iter().zip(b).map(|(a, b)| a - b).collect()
}
