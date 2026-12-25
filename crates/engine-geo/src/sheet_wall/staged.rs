//! Elastic wall on springs that yield, excavated by stages.
use super::ground::{ends, Conditions, Side, WallGround, WallLayer};
use super::{finite, invalid, not_negative, positive, GAUSS};
use crate::earth_pressure::{Distribution, Lateral};
use engine_core::{EResult, Real};
use engine_linalg::{DMat, LinAlgBackend, ReferenceBackend, SparseMatrix, SymMatrix, Triplet};

const ITERATIONS: usize = 200;
const LARGEST_MESH: usize = 2000;
/// Stiffness left to a spring that yields, over its own, only to find the next step.
const YIELDED: Real = 1e-5;
/// Nodes closer than this, over the size of the mesh, are one.
const CLOSEST: Real = 0.01;
/// Unbalanced force that is taken as zero, over that of the pressures.
const TOLERANCE: Real = 1e-11;
/// The same for a wall so stiff that the rounding of its bending is larger.
const ROUGHEST: Real = 1e-6;

/// Layer of soil for a [`StagedWall`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringLayer {
    /// Weights and limits.
    pub soil: WallLayer,
    /// Coefficient of the pressure before the wall moves, over the vertical stress: effective if
    /// the layer drains, total if not. It also gives how the pressure changes when the vertical
    /// stress does, as in front of the wall when the ground above is taken away.
    pub at_rest: Real,
    /// Modulus of subgrade reaction, Pa per metre of movement, at each side.
    pub subgrade: Real,
}

/// Strut or anchor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Support {
    /// Depth, m.
    pub depth: Real,
    /// Horizontal stiffness, N/m per metre of wall.
    pub stiffness: Real,
    /// Horizontal force it is placed with, N/m, not negative.
    pub preload: Real,
    /// Horizontal force at which it yields, N/m; infinite if it does not.
    pub strength: Real,
}

/// Stage of the work. The supports placed in it only have their preload during it: they hold
/// what comes later.
#[derive(Clone, Debug, PartialEq)]
pub struct Stage {
    /// Excavation, water and loads at the end of the stage.
    pub conditions: Conditions,
    /// Supports placed after the excavation of this stage.
    pub place: Vec<Support>,
    /// Supports taken away, by their order among all the ones placed in previous stages.
    pub remove: Vec<usize>,
}

/// Elastic wall on independent springs, one at each side of every point of the wall, that start
/// with the pressure at rest and yield at the active and passive pressures.
///
/// The springs do not know each other, so there is no arching: with stiff supports the real
/// pressure is larger near them and smaller between them. The settlement of the ground behind
/// does not come out of it. The modulus of subgrade reaction is not a property of the soil, and
/// the deflections go with it; the moments much less.
#[derive(Clone, Debug, PartialEq)]
pub struct StagedWall {
    /// Layers from the top of the wall, reaching at least its toe.
    pub layers: Vec<SpringLayer>,
    /// Length of the wall, m.
    pub length: Real,
    /// Bending stiffness `E·I`, N·m² per metre of wall.
    pub stiffness: Real,
    /// Depth of the water before the works, m, or `None`.
    pub initial_water: Option<Real>,
    /// Longest piece in which the wall is divided, m.
    pub mesh: Real,
}

/// State of the wall at a depth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallPoint {
    /// Depth, m.
    pub depth: Real,
    /// Movement toward the excavation, m, from before the works.
    pub deflection: Real,
    /// Shear force just below, N/m: sum of the forces above.
    pub shear: Real,
    /// The same just above, which differs at a support.
    pub shear_above: Real,
    /// Bending moment, N·m/m.
    pub moment: Real,
}

/// Pressures of the soil at a depth, effective where it drains.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoilPoint {
    /// Depth, m.
    pub depth: Real,
    /// Pressure behind the wall, Pa.
    pub behind: Real,
    /// Pressure in front, Pa; zero above the bottom of the excavation.
    pub front: Real,
}

/// State at the end of a stage.
#[derive(Clone, Debug, PartialEq)]
pub struct StageResult {
    /// The wall, from its top to its toe.
    pub wall: Vec<WallPoint>,
    /// Force of each support placed so far, N/m, in their order; zero for the removed ones.
    pub supports: Vec<Real>,
    /// Pressures of the soil, by increasing depth.
    pub soil: Vec<SoilPoint>,
    /// Force of the soil in front over its passive limit. A wall without margin is near 1.
    pub passive_used: Real,
}

/// Point of the wall with its two springs.
#[derive(Clone, Copy)]
struct Gauss {
    depth: Real,
    /// Length that it stands for.
    weight: Real,
    /// Layer of its soil.
    layer: usize,
    shape: [Real; 4],
    /// Vertical stress and pressure at the end of the last stage, behind and in front.
    stress: [Real; 2],
    pressure: [Real; 2],
}

/// Spring that starts from `start` and yields at `low` and `high`.
#[derive(Clone, Copy)]
struct Spring {
    start: Real,
    stiffness: Real,
    low: Real,
    high: Real,
}

impl Spring {
    /// Force after a movement into it, and stiffness there.
    fn at(&self, movement: Real) -> (Real, Real) {
        let force = self.start + self.stiffness * movement;
        if force <= self.low {
            (self.low, YIELDED * self.stiffness)
        } else if force >= self.high {
            (self.high, YIELDED * self.stiffness)
        } else {
            (force, self.stiffness)
        }
    }
}

struct Placed {
    support: Support,
    node: usize,
    force: Real,
    active: bool,
}

/// Loads and springs of a stage.
struct Work {
    /// For each Gauss point, water and extra pressure, and the springs behind and in front.
    points: Vec<(Real, [Spring; 2])>,
    /// Node and spring of each support that holds, and forces that do not change.
    supports: Vec<(usize, Spring)>,
    forces: Vec<(usize, Real)>,
}

impl StagedWall {
    /// State of the wall after each stage.
    ///
    /// Each spring starts from the force of the previous stage, so what yielded is not
    /// recovered. The equilibrium of a stage has one solution, the least of a convex energy, and
    /// it is found by Newton steps that never raise it.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for data out of range,
    /// layers that end above the toe, an active limit above the passive one, a support to remove
    /// that is not there, or a stage in which the ground and the supports cannot hold the wall.
    pub fn run(&self, stages: &[Stage]) -> EResult<Vec<StageResult>> {
        self.check(stages)?;
        let depths = self.mesh(stages)?;
        let layers: Vec<WallLayer> = self.layers.iter().map(|l| l.soil).collect();
        let Some(first) = stages.first() else {
            return Ok(Vec::new());
        };
        let before = Conditions {
            water_behind: self.initial_water,
            water_front: self.initial_water,
            water_unit_weight: first.conditions.water_unit_weight,
            ..Conditions::dry(0.0)
        };
        let mut points = self.start(&depths, &WallGround::new(&layers, &before)?)?;
        let mut placed: Vec<Placed> = Vec::new();
        let mut moved = vec![0.0; 2 * depths.len()];
        let mut results = Vec::with_capacity(stages.len());
        for (i, stage) in stages.iter().enumerate() {
            let named = |e: engine_core::EngineError| {
                engine_core::EngineError::new(e.code, format!("Stage {}: {}", i + 1, e.message))
            };
            for index in &stage.remove {
                match placed.get_mut(*index).filter(|p| p.active) {
                    Some(p) => (p.active, p.force) = (false, 0.0),
                    None => {
                        return Err(named(invalid(format!(
                            "there is no support {index} to remove."
                        ))))
                    }
                }
            }
            let ground = WallGround::new(&layers, &stage.conditions).map_err(named)?;
            let mut work = self.work(&ground, &mut points).map_err(named)?;
            for p in placed.iter().filter(|p| p.active) {
                let spring = Spring {
                    start: p.force,
                    stiffness: p.support.stiffness,
                    low: 0.0,
                    high: p.support.strength,
                };
                work.supports.push((p.node, spring));
            }
            for support in &stage.place {
                work.forces
                    .push((nearest(&depths, support.depth), support.preload));
            }
            let next = self
                .balance(&depths, &points, &work, &moved)
                .map_err(named)?;
            for (j, (point, (_, springs))) in points.iter_mut().zip(&work.points).enumerate() {
                let i = j / GAUSS.len();
                let y = deflection(point, i, &next) - deflection(point, i, &moved);
                point.pressure = [springs[0].at(-y).0, springs[1].at(y).0];
            }
            let holding = placed.iter_mut().filter(|p| p.active);
            for (p, (node, spring)) in holding.zip(&work.supports) {
                p.force = spring.at(next[2 * node] - moved[2 * node]).0;
            }
            for (support, (node, force)) in stage.place.iter().zip(&work.forces) {
                placed.push(Placed {
                    support: *support,
                    node: *node,
                    force: *force,
                    active: true,
                });
            }
            moved = next;
            results.push(Self::result(&depths, &points, &work, &placed, &moved));
        }
        Ok(results)
    }

    /// Checks the data of the wall and its stages, as [`Self::run`] does. A wall that passes may
    /// still have a stage that the ground cannot hold.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for data out of range,
    /// layers that end above the toe, or a mesh too fine.
    pub fn check(&self, stages: &[Stage]) -> EResult<()> {
        positive(self.length, "length (m)")?;
        positive(self.stiffness, "bending stiffness (N·m²/m)")?;
        positive(self.mesh, "size of the mesh (m)")?;
        let mut bottom = 0.0;
        for layer in &self.layers {
            positive(layer.subgrade, "modulus of subgrade reaction (Pa/m)")?;
            not_negative(layer.at_rest, "coefficient at rest")?;
            bottom += positive(layer.soil.thickness, "thickness of a layer (m)")?;
        }
        if bottom < self.length * (1.0 - 1e-9) {
            return Err(invalid(
                "the layers end above the toe of the wall; extend the lowest one.",
            ));
        }
        let layers: Vec<WallLayer> = self.layers.iter().map(|l| l.soil).collect();
        for stage in stages {
            stage.conditions.check(&layers)?;
            if stage.conditions.excavation >= self.length {
                return Err(invalid(
                    "the excavation must end above the toe of the wall.",
                ));
            }
            for s in &stage.place {
                if not_negative(s.depth, "depth of a support (m)")? > self.length {
                    return Err(invalid("a support is below the toe of the wall."));
                }
                positive(s.stiffness, "stiffness of a support (N/m per m)")?;
                not_negative(s.preload, "preload of a support (N/m)")?;
                if s.strength.is_nan() || s.strength < s.preload || s.strength <= 0.0 {
                    return Err(invalid(
                        "the strength of a support must be positive and not under its preload.",
                    ));
                }
            }
        }
        self.mesh(stages).map(|_| ())
    }

    /// Depths of the nodes: every change of soil, load or stage, and points between them.
    fn mesh(&self, stages: &[Stage]) -> EResult<Vec<Real>> {
        let mut fixed = vec![0.0, self.length];
        let mut bottom = 0.0;
        for layer in &self.layers {
            bottom += layer.soil.thickness;
            fixed.push(bottom);
        }
        fixed.extend(self.initial_water);
        for stage in stages {
            let c = &stage.conditions;
            fixed.push(c.excavation);
            fixed.extend(c.water_behind);
            fixed.extend(c.water_front);
            fixed.extend(stage.place.iter().map(|s| s.depth));
            for s in c.extra.iter().flat_map(Distribution::segments) {
                fixed.extend([s.top, s.bottom]);
            }
        }
        for z in &fixed {
            finite(*z, "depth (m)")?;
        }
        fixed.retain(|z| *z >= 0.0 && *z <= self.length);
        fixed.sort_by(Real::total_cmp);
        // A piece much shorter than the others spoils the equations. The pressures are taken at
        // their own depth, so a change of soil may be a hair away from its node.
        fixed.dedup_by(|b, a| *b - *a <= CLOSEST * self.mesh.min(self.length));
        let last = fixed.len() - 1;
        fixed[last] = self.length;
        let mut depths = vec![0.0];
        for pair in fixed.windows(2) {
            let pieces = ((pair[1] - pair[0]) / self.mesh).ceil().max(1.0);
            if depths.len() as Real + pieces > LARGEST_MESH as Real {
                return Err(invalid(format!(
                    "the mesh is too fine: the wall needs more than {LARGEST_MESH} pieces."
                )));
            }
            let h = (pair[1] - pair[0]) / pieces;
            depths.extend((1..pieces as usize).map(|i| pair[0] + h * i as Real));
            depths.push(pair[1]);
        }
        Ok(depths)
    }

    /// Springs before the works, at rest on both sides.
    fn start(&self, depths: &[Real], ground: &WallGround) -> EResult<Vec<Gauss>> {
        let vertical = ground.soil(Side::Behind, self.length, |_| Lateral::cohesionless(1.0))?;
        let mut points = Vec::with_capacity(4 * depths.len());
        for pair in depths.windows(2) {
            let h = pair[1] - pair[0];
            for (x, w) in GAUSS {
                let t = (1.0 + x) / 2.0;
                let depth = pair[0] + h * t;
                let layer = ground.index_at(depth);
                let stress = ends(&vertical, depth, depth)[0];
                let u = 1.0 - t;
                points.push(Gauss {
                    depth,
                    weight: w * h / 2.0,
                    layer,
                    shape: [
                        u * u * (1.0 + 2.0 * t),
                        h * t * u * u,
                        t * t * (3.0 - 2.0 * t),
                        -h * t * t * u,
                    ],
                    stress: [stress; 2],
                    pressure: [self.layers[layer].at_rest * stress; 2],
                });
            }
        }
        Ok(points)
    }

    /// Springs of a stage, that start from the last one with the change of vertical stress.
    fn work(&self, ground: &WallGround, points: &mut [Gauss]) -> EResult<Work> {
        let toe = self.length;
        let laws: [fn(&WallLayer) -> Lateral; 3] =
            [|_| Lateral::cohesionless(1.0), |l| l.active, |l| l.passive];
        let mut sides = Vec::with_capacity(2);
        for side in [Side::Behind, Side::Front] {
            let [a, b, c] = laws.map(|law| ground.soil(side, toe, law));
            sides.push([a?, b?, c?]);
        }
        let others = Distribution::new(ground.others(toe)?)?;
        let value = |d: &Distribution, z: Real| ends(d, z, z)[0];
        let mut springs = Vec::with_capacity(points.len());
        for point in points {
            let layer = &self.layers[point.layer];
            let mut pair = [Spring {
                start: 0.0,
                stiffness: 0.0,
                low: 0.0,
                high: 0.0,
            }; 2];
            for (i, [vertical, active, passive]) in sides.iter().enumerate() {
                let stress = value(vertical, point.depth);
                let change = layer.at_rest * (stress - point.stress[i]);
                point.stress[i] = stress;
                if i == 1 && point.depth < ground.excavation() {
                    continue; // no soil in front
                }
                let (low, high) = (value(active, point.depth), value(passive, point.depth));
                if low > high {
                    return Err(invalid(format!(
                        "at {} m the active pressure is above the passive one; check the \
                         coefficients of the layer.",
                        point.depth
                    )));
                }
                pair[i] = Spring {
                    start: point.pressure[i] + change,
                    stiffness: layer.subgrade,
                    low,
                    high,
                };
            }
            springs.push((value(&others, point.depth), pair));
        }
        Ok(Work {
            points: springs,
            supports: Vec::new(),
            forces: Vec::new(),
        })
    }

    /// Movements, deflection and slope at each node, that balance the wall; those of the last
    /// stage are `last`.
    fn balance(
        &self,
        depths: &[Real],
        points: &[Gauss],
        work: &Work,
        last: &[Real],
    ) -> EResult<Vec<Real>> {
        let size = last.len();
        let mut backend = ReferenceBackend;
        let mut moved = last.to_vec();
        for _ in 0..ITERATIONS {
            let state = self.unbalanced(depths, points, work, last, &moved);
            if state.balanced(self.length) {
                return Ok(moved);
            }
            let matrix = SparseMatrix::from_triplets(size, size, &state.stiffness)?;
            let factor = backend.factorize(&SymMatrix::from_lower(matrix)?)?;
            let right = state.force.iter().map(|f| -f).collect();
            let step = factor.solve(&DMat::new(size, 1, right)?)?;
            let step = step.values();
            // Slope of the energy along the step: negative at the start, and it never falls.
            let slope = |t: Real| {
                let next = ahead(&moved, step, t);
                let force = self.unbalanced(depths, points, work, last, &next).force;
                force.iter().zip(step).map(|(f, s)| f * s).sum::<Real>()
            };
            let mut length = 1.0;
            if slope(1.0) > 0.0 {
                let (mut low, mut high) = (0.0, 1.0);
                for _ in 0..30 {
                    let middle = (low + high) / 2.0;
                    if slope(middle) > 0.0 {
                        high = middle;
                    } else {
                        low = middle;
                    }
                }
                length = high;
            }
            moved = ahead(&moved, step, length);
        }
        Err(invalid(
            "the ground and the supports cannot hold the wall; make it longer, or place a support \
             before this excavation.",
        ))
    }

    /// Gradient of the energy of the wall, and its second derivative.
    fn unbalanced(
        &self,
        depths: &[Real],
        points: &[Gauss],
        work: &Work,
        last: &[Real],
        moved: &[Real],
    ) -> Unbalanced {
        let mut u = Unbalanced {
            force: vec![0.0; moved.len()],
            rounding: vec![0.0; moved.len()],
            stiffness: Vec::with_capacity(10 * depths.len()),
            scale: 0.0,
        };
        let gauss = points.chunks_exact(GAUSS.len());
        let springs = work.points.chunks_exact(GAUSS.len());
        for (i, (gauss, springs)) in gauss.zip(springs).enumerate() {
            let h = depths[i + 1] - depths[i];
            let mut matrix = bending(self.stiffness, h);
            let now: [Real; 4] = std::array::from_fn(|a| moved[2 * i + a]);
            for (a, row) in matrix.iter().enumerate() {
                for (k, y) in row.iter().zip(&now) {
                    u.force[2 * i + a] += k * y;
                    u.rounding[2 * i + a] += (k * y).abs();
                }
            }
            for (point, (others, pair)) in gauss.iter().zip(springs) {
                let y = deflection(point, i, moved) - deflection(point, i, last);
                let (behind, kb) = pair[0].at(-y);
                let (front, kf) = pair[1].at(y);
                let net = point.weight * (behind + others - front);
                u.scale += point.weight * (behind + others.abs() + front);
                for (a, (row, n)) in matrix.iter_mut().zip(&point.shape).enumerate() {
                    u.force[2 * i + a] -= net * n;
                    for (value, m) in row.iter_mut().zip(&point.shape) {
                        *value += point.weight * (kb + kf) * n * m;
                    }
                }
            }
            for (a, row) in matrix.iter().enumerate() {
                for (b, value) in row.iter().enumerate().take(a + 1) {
                    u.stiffness.push(Triplet {
                        row: 2 * i + a,
                        col: 2 * i + b,
                        value: *value,
                    });
                }
            }
        }
        for (node, spring) in &work.supports {
            let row = 2 * node;
            let (force, value) = spring.at(moved[row] - last[row]);
            u.force[row] += force;
            u.scale += force;
            u.stiffness.push(Triplet {
                row,
                col: row,
                value,
            });
        }
        for (node, force) in &work.forces {
            u.force[2 * node] += force;
            u.scale += force;
        }
        u
    }

    /// State of the wall from its pressures, by adding forces from the top.
    fn result(
        depths: &[Real],
        points: &[Gauss],
        work: &Work,
        placed: &[Placed],
        moved: &[Real],
    ) -> StageResult {
        let (mut shear, mut moment) = (0.0, 0.0);
        let (mut used, mut limit) = (0.0, 0.0);
        let mut wall = Vec::with_capacity(depths.len());
        let gauss = points.chunks_exact(GAUSS.len());
        let mut pieces = gauss.zip(work.points.chunks_exact(GAUSS.len()));
        for (i, depth) in depths.iter().enumerate() {
            let held = placed.iter().filter(|p| p.node == i);
            let shear_above = shear;
            shear -= held.map(|p| p.force).sum::<Real>();
            wall.push(WallPoint {
                depth: *depth,
                deflection: moved[2 * i],
                shear,
                shear_above,
                moment,
            });
            let Some((gauss, springs)) = pieces.next() else {
                break;
            };
            let bottom = depths[i + 1];
            moment += shear * (bottom - depth);
            for (point, (others, pair)) in gauss.iter().zip(springs) {
                let force = point.weight * (point.pressure[0] + others - point.pressure[1]);
                shear += force;
                moment += force * (bottom - point.depth);
                used += point.weight * point.pressure[1];
                limit += point.weight * pair[1].high;
            }
        }
        StageResult {
            wall,
            supports: placed.iter().map(|p| p.force).collect(),
            soil: points
                .iter()
                .map(|p| SoilPoint {
                    depth: p.depth,
                    behind: p.pressure[0],
                    front: p.pressure[1],
                })
                .collect(),
            passive_used: if limit > 0.0 { used / limit } else { 0.0 },
        }
    }
}

struct Unbalanced {
    /// Forces and moments left over at the nodes.
    force: Vec<Real>,
    /// Size of what was added to get them.
    rounding: Vec<Real>,
    stiffness: Vec<Triplet>,
    /// Sum of the forces on the wall.
    scale: Real,
}

impl Unbalanced {
    /// Whether what is left over is only rounding, and is small in any case.
    fn balanced(&self, length: Real) -> bool {
        [1.0, length].iter().enumerate().all(|(first, arm)| {
            let largest = |values: &[Real]| {
                let mine = values.iter().skip(first).step_by(2);
                mine.fold(0.0, |a: Real, b| a.max(b.abs()))
            };
            let scale = self.scale * arm;
            let rounding = (1e-14 * largest(&self.rounding)).min(ROUGHEST * scale);
            largest(&self.force) <= TOLERANCE * scale + rounding
        })
    }
}

/// Node closest to a depth.
fn nearest(depths: &[Real], depth: Real) -> usize {
    let below = depths
        .partition_point(|z| *z < depth)
        .clamp(1, depths.len() - 1);
    if depth - depths[below - 1] < depths[below] - depth {
        below - 1
    } else {
        below
    }
}

fn ahead(from: &[Real], step: &[Real], length: Real) -> Vec<Real> {
    from.iter().zip(step).map(|(u, s)| u + length * s).collect()
}

/// Deflection at a Gauss point of the piece `i` of the wall.
fn deflection(point: &Gauss, i: usize, moved: &[Real]) -> Real {
    let nodes = &moved[2 * i..2 * i + 4];
    point.shape.iter().zip(nodes).map(|(n, u)| n * u).sum()
}

/// Bending stiffness of a piece of wall, for the deflection and slope of its ends.
fn bending(stiffness: Real, h: Real) -> [[Real; 4]; 4] {
    let k = stiffness / (h * h * h);
    let (a, b, c, d) = (12.0 * k, 6.0 * k * h, 4.0 * k * h * h, 2.0 * k * h * h);
    [[a, b, -a, b], [b, c, -b, d], [-a, -b, a, -b], [b, d, -b, c]]
}
