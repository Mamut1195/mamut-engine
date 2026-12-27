//! Rigid inclusions under a load transfer platform.
//!
//! In a cell, the inclusion and the soil are two bars that shorten side by side, and pass force to
//! each other with the friction `τ(yp − ys)`:
//!
//! `dQp/dz = −P·τ`, `dQs/dz = P·τ`, `dyp/dz = −Qp/(Ap·Ep)`, `dys/dz = −Qs/(As·Es)`
//!
//! with `z` down and both settlements measured down. `τ` and the stress under the toe follow
//! Frank and Zhao (1982): stiffness `m·EM/D` up to half of the limit, a fifth of it from there to
//! the limit. Over the inclusion the platform works in the same way, with a friction of at most
//! the vertical stress on the soil beside it. Under the toe the whole cell takes the load.
//!
//! Only the load and the weight of the platform count: the soil already rests under its own.
use super::{finite, friction, invalid, not_negative, positive};
use crate::bearing::prandtl_nq_minus_one;
use crate::pile::bending::factorize;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

const MOST_ELEMENTS: usize = 4096;
const MOST_STEPS: usize = 400;

/// Ground of a curve of Frank and Zhao.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    /// Silt and clay.
    Fine,
    /// Sand and gravel.
    Coarse,
    /// Chalk, marl and marly limestone.
    Chalk,
}

/// How the inclusions go in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Installation {
    /// With the soil taken out.
    Bored,
    /// Driven with a closed end.
    DrivenClosed,
    /// Driven with an open end.
    DrivenOpen,
}

impl Ground {
    /// `mτ` and `mq` of Frank and Zhao.
    pub fn factors(self, installation: Installation) -> [Real; 2] {
        match (self, installation) {
            (Self::Coarse, Installation::Bored) => [0.8, 4.8],
            (Self::Coarse, Installation::DrivenClosed) => [3.0, 14.0],
            (Self::Chalk, Installation::DrivenClosed) => [0.8, 4.8],
            _ => [2.0, 11.0],
        }
    }
}

/// Soil between the inclusions, from their heads down to the firm ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    /// m.
    pub thickness: Real,
    /// Constrained modulus, Pa.
    pub modulus: Real,
    /// Pressuremeter modulus `EM`, Pa, for the friction and the toe.
    pub pressuremeter_modulus: Real,
    /// Largest friction on the shaft, Pa.
    pub shaft: Real,
    /// Kind of ground, for the curves.
    pub ground: Ground,
}

/// Granular platform over the heads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Platform {
    /// m.
    pub thickness: Real,
    /// Constrained modulus, Pa.
    pub modulus: Real,
    /// Pressuremeter modulus `EM`, Pa.
    pub pressuremeter_modulus: Real,
    /// N/m³.
    pub unit_weight: Real,
    /// Friction angle at constant volume, rad.
    pub friction_angle: Real,
}

/// What is over the platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Top {
    /// A slab that settles evenly.
    Slab,
    /// A fill that loads evenly.
    Fill,
}

/// Cell of a wide grid of inclusions.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// Area of the cell, m².
    pub area: Real,
    /// Diameter of the inclusion, m.
    pub diameter: Real,
    /// Length of the inclusion, m.
    pub length: Real,
    /// Young's modulus of the inclusion, Pa.
    pub modulus: Real,
    /// Largest stress under the toe, Pa.
    pub toe: Real,
    /// How it goes in.
    pub installation: Installation,
    /// Over the heads.
    pub platform: Platform,
    /// Under the heads; they reach the toe or go on under it.
    pub layers: Vec<Layer>,
    /// Pressure on the platform, Pa.
    pub load: Real,
    /// What gives it.
    pub top: Top,
    /// Longest element, m.
    pub spacing: Real,
}

/// Cell at a depth from the heads, negative in the platform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Station {
    /// m.
    pub depth: Real,
    /// Settlement of the inclusion, or of the platform over it, m.
    pub inclusion: Real,
    /// Settlement of the soil, m.
    pub soil: Real,
    /// Force in the inclusion, or in the platform over it, N.
    pub force: Real,
    /// Vertical stress that the load adds to the soil, Pa.
    pub stress: Real,
}

/// Cell in equilibrium.
#[derive(Clone, Debug, PartialEq)]
pub struct Loaded {
    /// Settlement at the top of the platform, the mean one of the cell, m.
    pub settlement: Real,
    /// The same without inclusions, m.
    pub untreated: Real,
    /// Settlement of the head, m.
    pub head: Real,
    /// Settlement of the soil beside the head, m.
    pub soil: Real,
    /// Stress on the head, Pa.
    pub head_stress: Real,
    /// Largest stress on the head that the platform can give, by Prandtl, Pa.
    pub head_limit: Real,
    /// Part of the load on the head.
    pub efficacy: Real,
    /// Depth where the soil stops hanging from the inclusion, m; `None` if it never does.
    pub neutral_plane: Option<Real>,
    /// Largest force of the inclusion, N.
    pub largest_force: Real,
    /// Friction and toe under the neutral plane at their limits, N.
    pub resistance: Real,
    /// Stress under the toe, Pa.
    pub toe_stress: Real,
    /// From the top down.
    pub stations: Vec<Station>,
}

/// Force of a curve of Frank and Zhao at a movement, with its tangent.
fn mobilized(movement: Real, stiffness: Real, limit: Real) -> (Real, Real) {
    let (w, bend) = (movement.abs(), 0.5 * limit / stiffness);
    let (force, tangent) = if w <= bend {
        (stiffness * w, stiffness)
    } else if w < 6.0 * bend {
        (0.5 * limit + 0.2 * stiffness * (w - bend), 0.2 * stiffness)
    } else {
        (limit, 0.0)
    };
    (if movement < 0.0 { -force } else { force }, tangent)
}

fn no_equilibrium() -> engine_core::EngineError {
    invalid(
        "no equilibrium: the friction, the toe and the platform do not hold the load over the \
         inclusion; check their limits and the thickness of the platform.",
    )
}

/// Piece of the cell, from the toe up.
struct Slice {
    length: Real,
    /// Axial stiffness of the soil and of the inclusion, N/m.
    bars: [Real; 2],
    /// Friction: stiffness, N/m, and limit, N.
    friction: [Real; 2],
    /// Weight that it adds to the soil and to the inclusion, N.
    weight: [Real; 2],
    platform: bool,
}

impl Cell {
    fn check(&self) -> EResult<()> {
        positive(self.area, "area of the cell (m²)")?;
        positive(self.diameter, "diameter of the inclusions (m)")?;
        positive(self.length, "length of the inclusions (m)")?;
        positive(self.modulus, "modulus of the inclusions (Pa)")?;
        positive(self.toe, "largest stress under the toe (Pa)")?;
        positive(self.load, "load (Pa)")?;
        positive(self.spacing, "spacing of the stations (m)")?;
        if self.head_area() >= self.area {
            return Err(invalid(
                "the inclusions are wider than their cells; check spacing and diameter.",
            ));
        }
        let p = &self.platform;
        positive(p.thickness, "thickness of the platform (m)")?;
        positive(p.modulus, "constrained modulus of the platform (Pa)")?;
        positive(
            p.pressuremeter_modulus,
            "pressuremeter modulus of the platform (Pa)",
        )?;
        not_negative(p.unit_weight, "unit weight of the platform (N/m³)")?;
        friction(p.friction_angle, "friction angle of the platform (rad)")?;
        for layer in &self.layers {
            positive(layer.thickness, "thickness of a layer (m)")?;
            positive(layer.modulus, "constrained modulus of a layer (Pa)")?;
            positive(
                layer.pressuremeter_modulus,
                "pressuremeter modulus of a layer (Pa)",
            )?;
            positive(layer.shaft, "shaft friction of a layer (Pa)")?;
        }
        let depth: Real = self.layers.iter().map(|l| l.thickness).sum();
        if depth < self.length * (1.0 - 1e-9) {
            return Err(invalid(format!(
                "the layers end at {depth} m, over the toe at {} m; add those down to the firm ground.",
                self.length
            )));
        }
        Ok(())
    }

    fn head_area(&self) -> Real {
        0.25 * PI * self.diameter * self.diameter
    }

    /// Pieces beside the inclusion, from the toe up; those of the platform, the stiffness of the
    /// toe, and the settlement under it with the whole load.
    fn slices(&self) -> EResult<(Vec<Slice>, Real, Real)> {
        let head = self.head_area();
        let around = self.area - head;
        let side = PI * self.diameter;
        let weight = self.platform.unit_weight * self.platform.thickness;
        let total = self.load + weight;
        let mut spans = Vec::new();
        let (mut top, mut below, mut last_toe) = (0.0, 0.0, 0.0);
        let mut toe = None;
        for layer in &self.layers {
            let beside = layer.thickness.min((self.length - top).max(0.0));
            let [shaft, end] = layer.ground.factors(self.installation);
            let modulus = layer.pressuremeter_modulus / self.diameter;
            // Rounding at the toe does not make a piece.
            let least = 1e-9 * self.length;
            if beside > least {
                spans.push((
                    beside,
                    layer.modulus,
                    self.modulus,
                    shaft * modulus,
                    layer.shaft,
                    0.0,
                ));
            }
            // The toe bears on the first layer that goes on under it, or on the last one.
            if toe.is_none() && top + layer.thickness > self.length + least {
                toe = Some(end * modulus);
            }
            last_toe = end * modulus;
            below += total * (layer.thickness - beside) / layer.modulus;
            top += layer.thickness;
        }
        spans.reverse();
        let p = &self.platform;
        // ASIRI takes 2 for the platform, whatever it is.
        let shaft = 2.0 * p.pressuremeter_modulus / self.diameter;
        spans.push((p.thickness, p.modulus, p.modulus, shaft, 0.0, p.unit_weight));
        let last = spans.len() - 1;
        let mut slices = Vec::new();
        for (i, (length, soil, own, stiffness, limit, weight)) in spans.into_iter().enumerate() {
            let count = (length / self.spacing).ceil().max(4.0);
            if count > (MOST_ELEMENTS - slices.len()) as Real {
                return Err(invalid(format!(
                    "more than {MOST_ELEMENTS} pieces; use a longer spacing."
                )));
            }
            let h = length / count;
            for _ in 0..count as usize {
                slices.push(Slice {
                    length: h,
                    bars: [soil * around / h, own * head / h],
                    friction: [stiffness * side * h, limit * side * h],
                    weight: [weight * around * h, weight * head * h],
                    platform: i == last,
                });
            }
        }
        Ok((slices, toe.unwrap_or(last_toe) * head, below))
    }

    /// Finds the cell in equilibrium.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for values out of range, layers
    /// that do not reach the toe, more than 4096 pieces, or a cell without equilibrium.
    pub fn solve(&self) -> EResult<Loaded> {
        self.check()?;
        let (mut slices, toe, below) = self.slices()?;
        let head = self.head_area();
        let around = self.area - head;
        let side = PI * self.diameter;
        let mut u = vec![0.0; 2 * (slices.len() + 1)];
        let even = self.load + self.platform.unit_weight * self.platform.thickness;
        for slice in slices.iter_mut().filter(|s| s.platform) {
            slice.friction[1] = even * side * slice.length;
        }
        // The friction of the platform follows the stress on the soil, which follows it.
        let mut settled = false;
        for _ in 0..MOST_STEPS {
            self.equilibrium(&slices, toe, &mut u)?;
            let mut change: Real = 0.0;
            for (i, slice) in slices.iter_mut().enumerate().filter(|(_, s)| s.platform) {
                let stress = slice.bars[0] * (u[2 * i + 2] - u[2 * i]) / around;
                let limit = stress.max(1e-6 * even) * side * slice.length;
                change = change.max((limit - slice.friction[1]).abs() / slice.friction[1]);
                slice.friction[1] = 0.5 * (slice.friction[1] + limit);
            }
            if change < 1e-9 {
                settled = true;
                break;
            }
        }
        if !settled {
            return Err(invalid(
                "the friction of the platform does not settle; check its modulus and its thickness.",
            ));
        }
        self.recover(&slices, toe, below, &u)
    }

    /// Newton's method on the energy, with the secant stiffness where the tangent one holds
    /// nothing. The unknowns of each node, from the toe up, are the settlements of the soil and of the
    /// inclusion over that of the soil at the toe.
    fn equilibrium(&self, slices: &[Slice], toe: Real, u: &mut Vec<Real>) -> EResult<()> {
        let size = u.len();
        let head = self.head_area();
        let slab = self.top == Top::Slab;
        let mut load = vec![0.0; size];
        load[size - 2] = self.load * (self.area - head);
        load[size - 1] = self.load * head;
        for (i, slice) in slices.iter().enumerate() {
            for part in 0..2 {
                load[2 * i + part] += 0.5 * slice.weight[part];
                load[2 * i + 2 + part] += 0.5 * slice.weight[part];
            }
        }
        let limit = self.toe * head;
        // What is missing in each unknown; a slab shares its load as it needs.
        let missing = |u: &[Real]| {
            let mut r = load.clone();
            for (i, slice) in slices.iter().enumerate() {
                for part in 0..2 {
                    let force = slice.bars[part] * (u[2 * i + 2 + part] - u[2 * i + part]);
                    r[2 * i + part] += force;
                    r[2 * i + 2 + part] -= force;
                }
                for node in [2 * i, 2 * i + 2] {
                    let [k, most] = slice.friction.map(|v| 0.5 * v);
                    let force = mobilized(u[node + 1] - u[node], k, most).0;
                    r[node] += force;
                    r[node + 1] -= force;
                }
            }
            r[1] -= mobilized(u[1], toe, limit).0;
            r[0] = 0.0;
            if slab {
                let both = 0.5 * (r[size - 2] + r[size - 1]);
                (r[size - 2], r[size - 1]) = (both, both);
            }
            r
        };
        let size_of = |r: &[Real]| r.iter().fold(0.0, |most: Real, v| most.max(v.abs()));
        let step = |u: &[Real], r: &[Real], secant: bool| -> Option<Vec<Real>> {
            let slope = |w: Real, k: Real, most: Real| {
                let (force, tangent) = mobilized(w, k, most);
                if secant && w != 0.0 {
                    force / w
                } else {
                    tangent
                }
            };
            let pieces: Vec<[[Real; 4]; 4]> = slices
                .iter()
                .enumerate()
                .map(|(i, slice)| {
                    let mut m = [[0.0; 4]; 4];
                    for (part, k) in slice.bars.into_iter().enumerate() {
                        m[part][part] += k;
                        m[part + 2][part + 2] += k;
                        m[part][part + 2] -= k;
                        m[part + 2][part] -= k;
                    }
                    for node in [0, 2] {
                        let w = u[2 * i + node + 1] - u[2 * i + node];
                        let [k, most] = slice.friction.map(|v| 0.5 * v);
                        let k = slope(w, k, most);
                        m[node][node] += k;
                        m[node + 1][node + 1] += k;
                        m[node][node + 1] -= k;
                        m[node + 1][node] -= k;
                    }
                    m
                })
                .collect();
            let factor = factorize(&pieces, size, &[true, false], slope(u[1], toe, limit))?;
            let mut du = factor.solve(r)?;
            if slab {
                // Both settle the same at the top: the force between them that does it.
                let mut pair = vec![0.0; size];
                (pair[size - 2], pair[size - 1]) = (-1.0, 1.0);
                let push = factor.solve(&pair)?;
                let apart = |v: &[Real]| v[size - 1] - v[size - 2];
                let force = (apart(&du) + apart(u)) / apart(&push);
                for (du, push) in du.iter_mut().zip(&push) {
                    *du -= force * push;
                }
            }
            du.iter().all(|v| v.is_finite()).then_some(du)
        };
        let stiffest = slices
            .iter()
            .fold(0.0, |most: Real, s| most.max(s.bars[0]).max(s.bars[1]));
        // Stiff pieces leave the rounding of their settlement in the forces.
        let small = |u: &[Real]| {
            let most = u.iter().fold(0.0, |most: Real, v| most.max(v.abs()));
            let whole = self.load * self.area;
            1e-10 * whole + (4.0 * Real::EPSILON * stiffest * most).min(1e-7 * whole)
        };
        let mut r = missing(u);
        let mut error = size_of(&r);
        for _ in 0..MOST_STEPS {
            if error <= small(u) {
                return Ok(());
            }
            let work =
                |du: &[Real], r: &[Real]| -> Real { du.iter().zip(r).map(|(a, b)| a * b).sum() };
            let ahead = |du: &Vec<Real>| work(du, &r) > 0.0;
            let du = step(u, &r, false)
                .filter(ahead)
                .or_else(|| step(u, &r, true).filter(ahead))
                .ok_or_else(no_equilibrium)?;
            // The energy is convex: along the step, its slope is the work of what is missing.
            let first = work(&du, &r);
            let (mut low, mut high, mut part) = (0.0, 1.0, 1.0);
            let (trial, left) = loop {
                let trial: Vec<Real> = u.iter().zip(&du).map(|(u, du)| u + part * du).collect();
                let left = missing(&trial);
                let slope = work(&du, &left);
                // Close to the end the slope is only rounding, and what is missing decides.
                let good = slope.abs() <= 0.1 * first || size_of(&left) <= 0.1 * error;
                if good || (slope > 0.0 && part == 1.0) || high - low < 1e-9 {
                    break (trial, left);
                }
                if slope > 0.0 {
                    low = part;
                } else {
                    high = part;
                }
                part = 0.5 * (low + high);
            };
            *u = trial;
            r = left;
            error = size_of(&r);
        }
        Err(no_equilibrium())
    }

    fn recover(&self, slices: &[Slice], toe: Real, below: Real, u: &[Real]) -> EResult<Loaded> {
        let head = self.head_area();
        let around = self.area - head;
        let nodes = slices.len() + 1;
        let toe_force = mobilized(u[1], toe, self.toe * head).0;
        // Forces at the nodes, from the balance of each half piece, so that they add up.
        let mut stations = Vec::with_capacity(nodes);
        let mut depth = self.length;
        let mut force = toe_force;
        let total = self.load + self.platform.unit_weight * self.platform.thickness;
        let mut hung = 0.0;
        let mut plane = None;
        let mut resistance = self.toe * head;
        let mut head_node = 0;
        for i in 0..nodes {
            let w = u[2 * i + 1] - u[2 * i];
            if i > 0 {
                let slice = &slices[i - 1];
                let [k, most] = slice.friction.map(|v| 0.5 * v);
                let before = u[2 * i - 1] - u[2 * i - 2];
                force += mobilized(before, k, most).0 + mobilized(w, k, most).0;
                force -= slice.weight[1];
                hung += slice.weight[0] + slice.weight[1];
                depth -= slice.length;
                if !slice.platform {
                    head_node = i;
                    if plane.is_none() {
                        if before > 0.0 && w <= 0.0 {
                            let part = before / (before - w);
                            resistance += part * slice.friction[1];
                            plane = Some(depth + (1.0 - part) * slice.length);
                        } else {
                            resistance += slice.friction[1];
                        }
                    }
                }
            }
            stations.push(Station {
                depth,
                inclusion: below + u[2 * i + 1],
                soil: below + u[2 * i],
                force,
                stress: ((total * self.area - hung) - force) / around,
            });
        }
        // The heads are at zero, without the rounding of the way up.
        stations[head_node].depth = 0.0;
        let mut from_heads = 0.0;
        for i in head_node + 1..nodes {
            from_heads -= slices[i - 1].length;
            stations[i].depth = from_heads;
        }
        let at_head = stations[head_node];
        let top = stations[nodes - 1];
        let ratio = head / self.area;
        let factor = 1.0 + prandtl_nq_minus_one(self.platform.friction_angle);
        let p = &self.platform;
        let untreated = total
            * self
                .layers
                .iter()
                .map(|l| l.thickness / l.modulus)
                .sum::<Real>()
            + (self.load + 0.5 * p.unit_weight * p.thickness) * p.thickness / p.modulus;
        let largest = stations[..=head_node]
            .iter()
            .fold(0.0, |most: Real, s| most.max(s.force));
        stations.reverse();
        Ok(Loaded {
            settlement: finite(
                ratio * top.inclusion + (1.0 - ratio) * top.soil,
                "settlement (m)",
            )?,
            untreated,
            head: at_head.inclusion,
            soil: at_head.soil,
            head_stress: at_head.force / head,
            head_limit: factor / (ratio * (factor - 1.0) + 1.0) * total,
            efficacy: at_head.force / (total * self.area),
            neutral_plane: plane,
            largest_force: largest,
            resistance,
            toe_stress: toe_force / head,
            stations,
        })
    }
}
