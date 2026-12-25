//! Deflection of the beams of `concrete_design` from the curvature of their sections, and from
//! their shear if the input gives its stiffness.
use super::forces::{between, forces, jump, Forces};
use super::*;
use crate::concrete_deflections::{curves, Beam};
use crate::concrete_line::{changes, line, section_at};
use engine_core::math;
use engine_design::member::{deflections, Piece, Reference};
use engine_design::section::{Section, Stiffening};

/// Parts of the stretch between two stations, each with a parabola of curvature.
const PARTS: usize = 2;

/// Places in each of them to look for the largest deflection.
const PLACES: usize = 8;

/// Curvature of a beam along its line: second derivatives of its deflection along y and z.
struct Curvature {
    pieces: [Vec<Piece>; 2],
    /// Integrals of the shears along y and z from the start of the line, N·m.
    sheared: [Vec<Piece>; 2],
    /// Largest share of the cracked state.
    cracked: f64,
    /// Where the last piece ends, m.
    reached: f64,
}

impl Curvature {
    /// Adds the curvature at the start, the middle, and the end of a piece, and the integrals of
    /// its shears from its start to the same places.
    fn push(&mut self, to: f64, values: [[f64; 2]; 3], shears: [[f64; 2]; 3]) {
        let from = self.reached;
        for (axis, pieces) in self.pieces.iter_mut().enumerate() {
            pieces.push(Piece {
                from,
                to,
                values: values.map(|v| v[axis]),
            });
        }
        for (axis, pieces) in self.sheared.iter_mut().enumerate() {
            let before = pieces.last().map_or(0.0, |p| p.values[2]);
            pieces.push(Piece {
                from,
                to,
                values: shears.map(|v| before + v[axis]),
            });
        }
        self.reached = to;
    }
}

/// `built` has the section of each check, in order.
pub(super) fn execute(
    e: &input::Execution,
    options: &Options,
    built: &[Built],
    cancel: &CancelToken,
    document: &Value,
) -> Result<Vec<Value>, Failure> {
    let mut parts = Vec::with_capacity(built.len());
    for (Object(check), built) in options.members.iter().zip(built) {
        let input = options.sections.iter().find(|s| s.0.id == check.section);
        let service = input.and_then(|s| s.0.service.as_ref());
        parts.push(
            built
                .service
                .as_ref()
                .zip(service.and_then(|s| s.0.stiffening())),
        );
    }
    let mut found = Vec::new();
    for Object(beam) in &options.deflections {
        for name in &beam.service {
            cancel.check()?;
            found.push(deflection(e, options, &parts, beam, name, document)?);
        }
    }
    Ok(found)
}

fn deflection(
    e: &input::Execution,
    options: &Options,
    parts: &[Option<(&Section, Stiffening)>],
    beam: &Beam,
    name: &str,
    document: &Value,
) -> Result<Value, Failure> {
    let line = line(e, &beam.members)?;
    let mut curvature = Curvature {
        pieces: [vec![], vec![]],
        sheared: [vec![], vec![]],
        cracked: 0.0,
        reached: 0.0,
    };
    for place in &line.places {
        if place.from - curvature.reached > 1e-9 * line.length {
            // A rigid end does not bend.
            curvature.push(place.from, [[0.0; 2]; 3], [[0.0; 2]; 3]);
        }
        let stations = forces(document, name, Bar::Member(place.id, place.index))?;
        if stations.iter().any(|f| f.side.is_some()) {
            let message = format!("concrete_design: {name} has maxima that do not act together.");
            return Err(EngineError::new("ENG-E-0010", message).into());
        }
        let length = place.to - place.from;
        let changes = changes(options, place.id);
        for pair in stations.windows(2) {
            let [a, b] = pair else { continue };
            if jump(a, b) {
                continue;
            }
            let inside = |p: &&f64| **p - a.position > 1e-9 && b.position - **p > 1e-9;
            let mut cuts = vec![a.position];
            cuts.extend(changes.iter().filter(inside));
            cuts.push(b.position);
            for cut in cuts.windows(2) {
                let section = section_at(options, place.id, (cut[0] + cut[1]) / 2.0, curves)
                    .and_then(|i| parts[i].as_ref());
                let Some((section, stiffening)) = section else {
                    let message = format!("Member {} has no section to deflect.", place.id);
                    return Err(EngineError::new("ENG-E-0012", message).into());
                };
                let force = |position: f64| {
                    let share = (position - a.position) / (b.position - a.position);
                    between(a, b, share, (b.position - a.position) * length)
                };
                let bent = |position: f64| -> Result<([f64; 2], f64), Failure> {
                    let force = force(position);
                    let state = section
                        .mean_state(force, stiffening)
                        .map_err(within(at(place.id, a)))?;
                    Ok(([state.strains[2], -state.strains[1]], state.cracked))
                };
                let step = (cut[1] - cut[0]) / PARTS as f64;
                for i in 0..PARTS {
                    let from = cut[0] + step * i as f64;
                    let to = if i + 1 == PARTS { cut[1] } else { from + step };
                    for [from, to] in without_jumps([from, to], |p| Ok(bent(p)?.1 > 0.0))? {
                        let mut values = [[0.0; 2]; 3];
                        let mut shears = [[0.0; 2]; 3];
                        let [_, my, mz] = force(from);
                        for (i, share) in [0.0, 0.5, 1.0].into_iter().enumerate() {
                            let position = from + share * (to - from);
                            let (bend, cracked) = bent(position)?;
                            values[i] = bend;
                            // Vy = −Mz′ and Vz = My′.
                            let [_, y, z] = force(position);
                            shears[i] = [mz - z, y - my];
                            curvature.cracked = cracked.max(curvature.cracked);
                        }
                        curvature.push(place.from + to * length, values, shears);
                    }
                }
            }
        }
    }
    let reference = beam.reference.reference();
    let [y, z] = curvature.pieces.each_ref().map(|pieces| {
        let fine = pieces.iter().flat_map(|p| p.split(PLACES));
        fine.collect::<Vec<_>>()
    });
    let mut along = [deflections(&y, reference)?, deflections(&z, reference)?];
    if let Some(stiffness) = beam.shear_stiffness {
        for ((moved, sheared), stiffness) in along.iter_mut().zip(&curvature.sheared).zip(stiffness)
        {
            let places = sheared.iter().flat_map(|p| p.split(PLACES));
            let slid: Vec<_> = places.map(|p| (p.to, p.values[2] / stiffness)).collect();
            // A tangent at a fixed end is that of the section, which shear does not turn.
            let end = slid.last().map_or((1.0, 0.0), |last| *last);
            let (value, tilt) = match reference {
                Reference::Chord => (0.0, end.1 / end.0),
                Reference::Start => (0.0, 0.0),
                Reference::End => (end.1, 0.0),
            };
            moved[0] -= value;
            for (moved, (place, slid)) in moved[1..].iter_mut().zip(slid) {
                *moved += slid - value - tilt * place;
            }
        }
    }
    let [along_y, along_z] = along;
    let places = [0.0].into_iter().chain(y.iter().map(|p| p.to));
    let mut largest = (0.0, [0.0; 2]);
    for ((position, y), z) in places.zip(along_y).zip(along_z) {
        if math::hypot(y, z) > math::hypot(largest.1[0], largest.1[1]) {
            largest = (position, [y, z]);
        }
    }
    let (position, moved) = largest;
    Ok(
        json!({"id": beam.id, "from": name, "length": line.length, "position": position,
        "deflection": moved, "cracked": curvature.cracked}),
    )
}

/// The stretch, or its two sides where the concrete starts to crack: there the curvature
/// jumps, and a parabola across it would be wrong.
fn without_jumps(
    [from, to]: [f64; 2],
    cracked: impl Fn(f64) -> Result<bool, Failure>,
) -> Result<Vec<[f64; 2]>, Failure> {
    let start = cracked(from)?;
    if start == cracked(to)? {
        return Ok(vec![[from, to]]);
    }
    let (mut low, mut high) = (from, to);
    while high - low > 1e-6 * (to - from) {
        let middle = (low + high) / 2.0;
        if cracked(middle)? == start {
            low = middle;
        } else {
            high = middle;
        }
    }
    let sides = [[from, low], [high, to]];
    Ok(sides.into_iter().filter(|[a, b]| b > a).collect())
}

fn at(id: u32, f: &Forces<'_>) -> String {
    format!("Member {id}, {}, x/L {}", f.from, f.position)
}
