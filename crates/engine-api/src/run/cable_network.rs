//! Runs `cableNetwork`: finds the shape of each net, follows each case, and keeps the greatest
//! forces of each member.
use super::*;
use crate::analysis_input::Analysis;
use crate::cable_network::{Case, Control, Form, Index, Member, Net, Shape};
use crate::concrete_sections::within;
use crate::input::Object;
use engine_core::EResult;
use engine_elements_cable::equilibrium::{
    follow_arc, follow_displacement, follow_loads, passes_critical, ArcLength, Critical,
    CriticalKind, DisplacementTargets, Newton, Path, Point, Start,
};
use engine_elements_cable::force_density::{ForceDensityNet, Joint};
use engine_elements_cable::network::{MemberForces, Network, Part};
use engine_elements_cable::relaxation::Relaxation;

/// Of the forces imposed in a shape.
const CONDITION: f64 = 1e-10;
const CONDITION_ITERATIONS: u32 = 100;

pub(crate) fn budget(_: &input::Execution) -> usize {
    4
}

pub(crate) fn execute(
    e: &input::Execution,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
    document: &mut Value,
    total: usize,
) -> Result<(), Failure> {
    let Some(Analysis::CableNetwork {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent net dispatch.").into());
    };
    let mut found = Vec::with_capacity(options.networks.len());
    let mut rows = 0;
    for Object(net) in &options.networks {
        let place = within(format!("In network {}", net.id));
        let index = net.index();
        let ends = net.ends(&index).map_err(&place)?;
        let mut record = json!({"network": net.id});
        let shape = match &net.form {
            None => net.shape(&ends, net.positions(), None),
            Some(Object(form)) => {
                cancel.check()?;
                find(net, form, &index, &ends, &mut record).map_err(within("form".into()))
            }
        };
        let mut greatest = vec![Extremes::default(); net.members.len()];
        let mut cases = Vec::with_capacity(net.cases.len());
        if !net.cases.is_empty() {
            let shape = shape.map_err(&place)?;
            for Object(case) in &net.cases {
                cancel.check()?;
                let within_case = within(format!("case {}", case.id));
                let mut run = Run {
                    net,
                    case,
                    network: net
                        .loaded(&index, &ends, &shape, case)
                        .map_err(&within_case)
                        .map_err(&place)?,
                    index: &index,
                    rows: &mut rows,
                    greatest: &mut greatest,
                };
                let result = run.solve().map_err(within_case).map_err(&place)?;
                if let Some(why) = result.get("stopped").and_then(Value::as_str) {
                    let text = format!("Network {}, case {}: {why}", net.id, case.id);
                    push_warning(document, "API-W-PATH-STOPPED", text);
                }
                cases.push(result);
            }
            record["cases"] = json!(cases);
            let members = net.members.iter().zip(&greatest);
            let members: Vec<_> = members.map(|(Object(m), e)| e.record(m)).collect();
            record["members"] = json!(members);
        } else {
            shape.map_err(&place)?;
        }
        found.push(record);
    }
    step(cancel, progress, "cableNetwork", total - 1, total)?;
    document["cable_networks"] = json!(found);
    Ok(())
}

/// Finds the shape, writes it, and cuts the members for it.
fn find(
    net: &Net,
    form: &Form,
    index: &Index<'_>,
    ends: &[[usize; 2]],
    record: &mut Value,
) -> EResult<Shape> {
    let [loads, _] = net.sum(index, form.loads())?;
    let mut out = json!({});
    let (positions, forces, lengths) = match form {
        Form::ForceDensity { conditions, .. } => {
            let joints = net.nodes.iter().zip(&loads).map(|(Object(node), load)| {
                if node.held()[0] {
                    Joint::Fixed(node.position)
                } else {
                    Joint::Free(*load)
                }
            });
            let sought = ForceDensityNet::new(joints.collect(), ends.to_vec())?;
            let densities = net.members.iter().map(|m| m.0.force_density.unwrap_or(0.0));
            let densities: Vec<_> = densities.collect();
            let backend = &mut Backend;
            let found = if conditions.is_empty() {
                sought.form(backend, &densities)?
            } else {
                let targets = conditions.iter().map(|c| c.0.target(net, index));
                let targets = targets.collect::<EResult<Vec<_>>>()?;
                sought.form_with(
                    backend,
                    &densities,
                    &targets,
                    CONDITION,
                    CONDITION_ITERATIONS,
                )?
            };
            (found.positions, found.forces, found.lengths)
        }
        Form::Relaxation { .. } => {
            let moving = net.relaxing(ends, &loads)?;
            let start = vec![0.0; free(net)];
            let relaxed = Relaxation::default().run(&moving, &start, 0.0)?;
            out["steps"] = json!(relaxed.steps);
            let moved = moving.displacements(&relaxed.displacements)?;
            let positions = net.positions().into_iter().zip(moved);
            let positions: Vec<[f64; 3]> = positions
                .map(|(p, u)| std::array::from_fn(|i| p[i] + u[i]))
                .collect();
            let forces = moving.forces(&relaxed.displacements, 0.0)?;
            let forces = forces.iter().map(|f| f.axial[0]).collect();
            let lengths = ends
                .iter()
                .map(|[a, b]| distance(positions[*a], positions[*b]));
            let lengths = lengths.collect();
            (positions, forces, lengths)
        }
    };
    let elastic = net.members.iter().all(|m| m.0.is_cut());
    let shape = if elastic {
        Some(net.shape(ends, positions.clone(), Some(&forces))?)
    } else {
        None
    };
    let nodes = net.nodes.iter().zip(&positions);
    let nodes = nodes.map(|(Object(n), p)| json!({"node": n.id, "position": p}));
    out["nodes"] = json!(nodes.collect::<Vec<_>>());
    let mut members = Vec::with_capacity(net.members.len());
    for (i, Object(member)) in net.members.iter().enumerate() {
        let mut one = json!({"member": member.id, "length": lengths[i], "force": forces[i]});
        if lengths[i] > 0.0 {
            one["force_density"] = json!(forces[i] / lengths[i]);
        }
        match shape.as_ref().map(|s| s.parts[i]) {
            Some(Part::Cable(cable)) => one["unstressed_length"] = json!(cable.unstressed_length()),
            Some(Part::Bar(bar)) => one["unstressed_length"] = json!(bar.unstressed_length()),
            _ => {}
        }
        members.push(one);
    }
    out["members"] = json!(members);
    record["form"] = out;
    Ok(shape.unwrap_or(Shape {
        positions,
        parts: Vec::new(),
    }))
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).fold(0.0, |sum, i| engine_core::math::hypot(sum, b[i] - a[i]))
}

fn free(net: &Net) -> usize {
    net.nodes
        .iter()
        .flat_map(|n| n.0.held())
        .filter(|f| !f)
        .count()
}

/// Greatest tension and compression of a member over all the points of all the cases.
#[derive(Clone, Default)]
struct Extremes {
    tension: Option<(f64, Value)>,
    compression: Option<(f64, Value)>,
}

impl Extremes {
    fn add(&mut self, axial: [f64; 2], from: &str, load_factor: f64) {
        for force in axial {
            let side = if force > 0.0 {
                &mut self.tension
            } else if force < 0.0 {
                &mut self.compression
            } else {
                continue;
            };
            if side.as_ref().is_none_or(|(most, _)| force.abs() > *most) {
                let record = json!({"force": force, "from": from, "load_factor": load_factor});
                *side = Some((force.abs(), record));
            }
        }
    }

    fn record(&self, member: &Member) -> Value {
        let mut out = json!({"member": member.id});
        for (name, side, resistance) in [
            ("tension", &self.tension, member.tension_resistance),
            (
                "compression",
                &self.compression,
                member.compression_resistance,
            ),
        ] {
            if let Some((force, record)) = side {
                out[name] = record.clone();
                if let Some(resistance) = resistance {
                    out[name]["utilization"] = json!(force / resistance);
                }
            }
        }
        out
    }
}

/// A case of a net.
struct Run<'a> {
    net: &'a Net,
    case: &'a Case,
    network: Network,
    index: &'a Index<'a>,
    /// Of the results so far, in all the nets.
    rows: &'a mut usize,
    greatest: &'a mut [Extremes],
}

impl Run<'_> {
    fn solve(&mut self) -> EResult<Value> {
        let start = vec![0.0; free(self.net)];
        let newton = Newton::default();
        let only = Control::Load {
            factors: vec![1.0],
            find_critical: false,
        };
        let control = self.case.control.as_ref().map_or(&only, |c| &c.0);
        let mut out = json!({"case": self.case.id});
        if start.is_empty() {
            let Control::Load { factors, .. } = control else {
                return Err(EngineError::new(
                    "ENG-E-0010",
                    "no node is free to move, so only the control by load is possible.",
                ));
            };
            let points = factors.iter().map(|factor| Point {
                load_factor: *factor,
                displacements: Vec::new(),
                residuals: vec![0.0],
                negative: 0,
                zero: 0,
            });
            out["points"] = self.points(&points.collect::<Vec<_>>(), (&[], true))?;
            return Ok(out);
        }
        let shown = control.shown();
        let backend = &mut Backend;
        let path = match control {
            Control::Load {
                factors,
                find_critical,
            } => {
                let path = follow_loads(&self.network, backend, &start, factors, &newton)?;
                out["points"] = self.points(&path.points, shown)?;
                if *find_critical {
                    let passed = self.passed(&start, &path.points)?;
                    for (point, passed) in passed.into_iter().enumerate() {
                        if let Some(passed) = passed {
                            out["points"][point]["passed_critical"] = json!(passed);
                        }
                    }
                }
                if let Some(error) = path.stopped {
                    out["stopped"] = json!(error.message);
                }
                return Ok(out);
            }
            Control::Displacement {
                node,
                axis,
                targets,
                start_factor,
                ..
            } => {
                let unknown = self.index.node(node)?;
                let unknown = self.network.unknown(unknown, Control::axis(axis)?);
                let targets = DisplacementTargets {
                    unknown: unknown.ok_or_else(|| {
                        EngineError::new("ENG-E-0012", "Validation missed a held direction.")
                    })?,
                    targets: targets.clone(),
                };
                let start = (start.as_slice(), *start_factor);
                follow_displacement(&self.network, backend, start, &targets, &newton)?
            }
            Control::ArcLength {
                step,
                max_step,
                steps,
                start_factor,
                unloading,
                load_range,
                branch_steps,
                ..
            } => {
                let mut arc = ArcLength {
                    start: if *unloading {
                        Start::Unloading
                    } else {
                        Start::Loading
                    },
                    step: *step,
                    max_step: max_step.unwrap_or(*step),
                    steps: *steps,
                    load_range: load_range.unwrap_or([f64::NEG_INFINITY, f64::INFINITY]),
                };
                let start = (start.as_slice(), *start_factor);
                let path = follow_arc(&self.network, backend, start, &arc, &newton)?;
                let mut crossings = path.critical.iter();
                let first = crossings.find(|c| c.kind == CriticalKind::Bifurcation);
                if let (Some(critical), true) = (first, *branch_steps > 0) {
                    arc.steps = *branch_steps;
                    out["branches"] = self.branches(critical, arc, shown, &newton)?;
                }
                path
            }
        };
        self.path(&mut out, path, shown)?;
        Ok(out)
    }

    /// The path that crosses at a bifurcation, to both sides of it.
    fn branches(
        &mut self,
        critical: &Critical,
        arc: ArcLength,
        shown: (&[String], bool),
        newton: &Newton,
    ) -> EResult<Value> {
        let at = &critical.point;
        let mut found = Vec::new();
        for side in [1, -1] {
            let along = critical.mode.iter().map(|m| f64::from(side) * m).collect();
            let arc = ArcLength {
                start: Start::Along(along),
                ..arc.clone()
            };
            let start = (at.displacements.as_slice(), at.load_factor);
            let mut out = json!({"side": side});
            match follow_arc(&self.network, &mut Backend, start, &arc, newton) {
                Ok(path) => self.path(&mut out, path, shown)?,
                Err(error) => {
                    out["points"] = json!([]);
                    out["stopped"] = json!(error.message);
                }
            }
            found.push(out);
        }
        Ok(json!(found))
    }

    fn path(&mut self, out: &mut Value, path: Path, shown: (&[String], bool)) -> EResult<()> {
        out["points"] = self.points(&path.points, shown)?;
        if !path.critical.is_empty() {
            let critical = path.critical.iter().map(|c| self.critical(c));
            out["critical"] = json!(critical.collect::<EResult<Vec<_>>>()?);
        }
        if let Some(error) = path.stopped {
            out["stopped"] = json!(error.message);
        }
        Ok(())
    }

    /// Whether each point is past a critical one that the last point had ahead.
    fn passed(&self, start: &[f64], points: &[Point]) -> EResult<Vec<Option<bool>>> {
        let (backend, newton) = (&mut Backend, Newton::default());
        // The net may not stand without its variable loads.
        let rest = follow_loads(&self.network, backend, start, &[0.0], &newton);
        let mut before = rest.ok().map(|mut path| path.points.remove(0));
        let mut found = Vec::with_capacity(points.len());
        for point in points {
            found.push(match &before {
                Some(b) => passes_critical(&self.network, backend, b, point, &newton)?,
                None => None,
            });
            before = Some(point.clone());
        }
        Ok(found)
    }

    fn count(&mut self, rows: usize) -> EResult<()> {
        *self.rows += rows;
        if *self.rows > crate::MAX_RESULT_ROWS {
            return Err(crate::extensions::invalid(&format!(
                "Limit MAX_RESULT_ROWS exceeded (maximum {}): ask for fewer cases or steps, or without `every_state`.",
                crate::MAX_RESULT_ROWS
            )));
        }
        Ok(())
    }

    fn critical(&mut self, critical: &Critical) -> EResult<Value> {
        self.count(self.net.nodes.len())?;
        let at = &critical.point;
        let moved = self.network.displacements(&at.displacements)?;
        let nodes = self.net.nodes.iter().enumerate().map(|(i, Object(node))| {
            let mode: [f64; 3] = std::array::from_fn(|axis| {
                let unknown = self.network.unknown(i, axis);
                unknown.map_or(0.0, |u| critical.mode[u])
            });
            json!({"node": node.id, "displacement": moved[i], "mode": mode})
        });
        let kind = match critical.kind {
            CriticalKind::Limit => "limit",
            CriticalKind::Bifurcation => "bifurcation",
        };
        Ok(json!({"kind": kind, "load_factor": at.load_factor,
            "multiplicity": critical.multiplicity, "nodes": nodes.collect::<Vec<_>>()}))
    }

    /// Every point, complete if asked, and the last one always.
    fn points(&mut self, points: &[Point], (nodes, every): (&[String], bool)) -> EResult<Value> {
        let shown = nodes.iter().map(|id| self.index.node(id));
        let shown = shown.collect::<EResult<Vec<_>>>()?;
        let mut out = Vec::with_capacity(points.len());
        for (i, point) in points.iter().enumerate() {
            let forces = self
                .network
                .forces(&point.displacements, point.load_factor)?;
            for (extremes, force) in self.greatest.iter_mut().zip(&forces) {
                extremes.add(force.axial, &self.case.id, point.load_factor);
            }
            let mut record = json!({"load_factor": point.load_factor,
                "iterations": point.residuals.len() - 1, "negative": point.negative,
                "zero": point.zero});
            let moved = self.network.displacements(&point.displacements)?;
            if every || i + 1 == points.len() {
                self.count(self.net.nodes.len() + self.net.members.len())?;
                record["nodes"] = self.nodes(point, &moved)?;
                record["members"] = self.members(&forces);
            } else {
                self.count(1 + shown.len())?;
                let nodes = shown
                    .iter()
                    .map(|i| json!({"node": self.net.nodes[*i].0.id, "displacement": moved[*i]}));
                record["nodes"] = json!(nodes.collect::<Vec<_>>());
            }
            out.push(record);
        }
        Ok(json!(out))
    }

    fn nodes(&self, point: &Point, moved: &[[f64; 3]]) -> EResult<Value> {
        let reactions = self
            .network
            .reactions(&point.displacements, point.load_factor)?;
        let nodes = self.net.nodes.iter().zip(moved).zip(reactions);
        let nodes = nodes.map(|((Object(node), moved), reaction)| {
            let mut out = json!({"node": node.id, "displacement": moved});
            let fixed = node.held();
            if fixed.contains(&true) {
                // What is left in a free direction is the residual.
                let held: [f64; 3] =
                    std::array::from_fn(|i| if fixed[i] { reaction[i] } else { 0.0 });
                out["reaction"] = json!(held);
            }
            out
        });
        Ok(json!(nodes.collect::<Vec<_>>()))
    }

    fn members(&self, forces: &[MemberForces]) -> Value {
        let members = self.net.members.iter().zip(forces);
        let members = members.map(|(Object(member), force)| {
            let mut out = json!({"member": member.id, "forces": force.axial});
            if let Some(sag) = force.curve.and_then(|c| c.sag()) {
                out["sag"] = json!(sag.depth);
            }
            out
        });
        json!(members.collect::<Vec<_>>())
    }
}
