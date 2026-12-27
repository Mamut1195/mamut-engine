//! Ground along Winkler members (`model.member_beds`): input, readings, and results.
use crate::analysis_input::Analysis;
use crate::concrete_line::{axes, ends};
use crate::input::{Execution, Object};
use engine_analysis::ground::{Bed as Readings, BedResult, Line, LineMember, LineStation, Reading};
use engine_contracts::{Element, JsonValue, ModelView};
use engine_core::{Dim, EResult, EngineError, NodeId};
use engine_geo::winkler;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Members whose ground is wanted, as one foundation beam.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Bed {
    pub id: String,
    pub members: Vec<u32>,
    /// Of the contact, for the pressure, m.
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    width: Option<f64>,
    /// Global direction from the members to the ground.
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    toward: Option<[f64; 3]>,
    /// Even places along each member, both ends included.
    #[serde(default = "five")]
    stations: usize,
    /// The ground does not pull, and the members come off it.
    #[serde(default)]
    compression_only: bool,
}

fn five() -> usize {
    5
}

/// Largest number of `stations`.
const MAX_STATIONS: usize = 101;

/// Interior nodes of a divided member, with their coordinates.
type Joints<'a> = dyn Fn(u32) -> Vec<(NodeId, [f64; 3])> + 'a;

fn invalid(text: String) -> EngineError {
    EngineError::new("ENG-E-0010", text)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Factors of the displacements of each node.
#[derive(Default)]
struct Sum(BTreeMap<u32, [f64; 6]>);

impl Sum {
    fn add(&mut self, node: NodeId, row: [f64; 6]) {
        let target = self.0.entry(node.0).or_default();
        for (target, value) in target.iter_mut().zip(row) {
            *target += value;
        }
    }

    fn reading(self) -> Reading {
        let rows = self.0.into_iter();
        let rows = rows.filter(|(_, row)| row.iter().any(|v| *v != 0.0));
        rows.map(|(node, row)| (NodeId(node), row)).collect()
    }
}

/// An end of a part of a member: its node, the rigid arm from it, and where it is.
#[derive(Clone, Copy)]
struct End {
    node: NodeId,
    arm: [f64; 3],
    at: [f64; 3],
}

/// Part of a member between two nodes, whose deflection is the cubic of its ends.
struct Part {
    ends: [End; 2],
    length: f64,
    /// From the start of the member, m.
    from: f64,
}

/// Local direction with ground: its axis, the one of the rotation that is the slope of the
/// deflection along it, and the stiffness, N/m².
#[derive(Clone, Copy)]
struct Way {
    axis: [f64; 3],
    turn: [f64; 3],
    stiffness: f64,
}

impl Part {
    /// Adds `factor` times a sum of the deflections and slopes at both ends,
    /// `[v_i, v′_i, v_j, v′_j]`.
    fn add(&self, sum: &mut Sum, way: &Way, terms: [f64; 4], factor: f64) {
        for (end, own) in self.ends.iter().zip(terms.chunks_exact(2)) {
            // The end moves with its node and with what the node turns the arm.
            let swing = cross(end.arm, way.axis);
            let mut row = [0.0; 6];
            for i in 0..3 {
                row[i] = factor * own[0] * way.axis[i];
                row[3 + i] = factor * (own[0] * swing[i] + own[1] * way.turn[i]);
            }
            sum.add(end.node, row);
        }
    }

    /// Deflection at `t` from 0 to 1.
    fn deflection(&self, t: f64) -> [f64; 4] {
        let (l, square, cube) = (self.length, t * t, t * t * t);
        [
            1.0 - 3.0 * square + 2.0 * cube,
            l * (t - 2.0 * square + cube),
            3.0 * square - 2.0 * cube,
            l * (cube - square),
        ]
    }

    /// Integral of the deflection, and of its product with the distance from the start.
    fn integrals(&self) -> [[f64; 4]; 2] {
        let l = self.length;
        let [square, cube] = [l * l, l * l * l];
        [
            [l / 2.0, square / 12.0, l / 2.0, -square / 12.0],
            [
                3.0 * square / 20.0,
                cube / 30.0,
                7.0 * square / 20.0,
                -cube / 20.0,
            ],
        ]
    }
}

/// A member of a bed.
struct Along {
    id: engine_core::MemberId,
    dim: Dim,
    parts: Vec<Part>,
    length: f64,
    ways: [Way; 2],
}

impl Along {
    fn new(e: &Execution, id: u32, joints: &Joints<'_>) -> EResult<Self> {
        let index = e.model.members.iter().position(|m| m.id.0 == id);
        let index = index
            .ok_or_else(|| EngineError::new("ENG-E-0003", format!("member {id} is missing.")))?;
        let (member, beam) = (&e.model.members[index], &e.elements[index]);
        let dim = match beam.kind.as_str() {
            "frame2d.winkler" => Dim::D2,
            "frame3d.winkler" => Dim::D3,
            _ => {
                return Err(invalid(format!(
                    "member {id} does not rest on the ground: give it `winkler` and the element frame2d.winkler or frame3d.winkler."
                )))
            }
        };
        // The factory also takes them from the section or the law.
        let own = beam.winkler.as_ref();
        let section = e.model.sections.iter().find(|s| s.id == member.section);
        let law = e.model.laws.iter().find(|l| l.name == member.law);
        let stiffness = |name: &str, given: Option<f64>| {
            let section = section.iter().flat_map(|s| &s.properties);
            let mut all = section.chain(law.iter().flat_map(|l| &l.parameters));
            given.or_else(|| all.find(|p| p.name == name).map(|p| p.value))
        };
        let [along_y, along_z] = match dim {
            Dim::D2 => [stiffness("k", own.and_then(|w| w.k)), None],
            Dim::D3 => [
                stiffness("ky", own.and_then(|w| w.ky)),
                stiffness("kz", own.and_then(|w| w.kz)),
            ],
        };
        let [_, y, z] = axes(e, index)?;
        let ways = [
            Way {
                axis: y,
                turn: z,
                stiffness: along_y.unwrap_or(0.0),
            },
            Way {
                axis: z,
                turn: y.map(|v| 0.0 - v),
                stiffness: along_z.unwrap_or(0.0),
            },
        ];
        let [start, finish] = ends(e, index)?;
        let end = |k: usize, at| End {
            node: member.nodes[k],
            arm: beam.offsets[k],
            at,
        };
        let mut points = vec![end(0, start)];
        points.extend(joints(id).into_iter().map(|(node, at)| End {
            node,
            arm: [0.0; 3],
            at,
        }));
        points.push(end(1, finish));
        let mut length = 0.0;
        let mut parts = Vec::with_capacity(points.len() - 1);
        for pair in points.windows(2) {
            let ends = [pair[0], pair[1]];
            let step = [0, 1, 2].map(|i| ends[1].at[i] - ends[0].at[i]);
            let own = engine_core::math::sqrt(dot(step, step));
            parts.push(Part {
                ends,
                length: own,
                from: length,
            });
            length += own;
        }
        if !(length.is_finite() && length > 0.0) {
            return Err(invalid(format!("member {id} has no length.")));
        }
        Ok(Self {
            id: member.id,
            dim,
            parts,
            length,
            ways,
        })
    }

    /// Which local axis goes to the ground, and 1 or −1 as the ground pushes along it or against
    /// it.
    fn facing(&self, toward: Option<[f64; 3]>) -> EResult<(usize, f64)> {
        let toward = toward.unwrap_or(match self.dim {
            Dim::D2 => [0.0, -1.0, 0.0],
            Dim::D3 => [0.0, 0.0, -1.0],
        });
        let size = engine_core::math::sqrt(dot(toward, toward));
        let [y, z] = self.ways.map(|way| dot(way.axis, toward));
        let which = usize::from(z.abs() > y.abs());
        let most = [y, z][which];
        // Less than about 6 degrees out of its axis.
        if !size.is_finite() || most.abs() <= 0.1 * size {
            return Err(invalid(format!(
                "`toward` does not point from member {} to its side; give the global direction that goes from it to the ground.",
                self.id.0
            )));
        }
        if self.ways[which].stiffness == 0.0 {
            return Err(invalid(format!(
                "the ground of member {} does not act along {}, which is where `toward` points, so it has no pressure: turn its `orientation`, or change `toward`.",
                self.id.0,
                ["local y", "local z"][which]
            )));
        }
        Ok((which, if most > 0.0 { -1.0 } else { 1.0 }))
    }

    fn read(&self, bed: &Bed, about: [f64; 3]) -> EResult<LineMember> {
        let mut force: [Sum; 3] = Default::default();
        let mut moment: [Sum; 3] = Default::default();
        for part in &self.parts {
            let [whole, first] = part.integrals();
            let start = part.ends[0].at;
            let arm = [0, 1, 2].map(|i| start[i] - about[i]);
            let along = [0, 1, 2].map(|i| (part.ends[1].at[i] - start[i]) / part.length);
            for way in self.ways.iter().filter(|w| w.stiffness != 0.0) {
                let (still, moving) = (cross(arm, way.axis), cross(along, way.axis));
                for i in 0..3 {
                    let factor = |v: f64| 0.0 - way.stiffness * v;
                    part.add(&mut force[i], way, whole, factor(way.axis[i]));
                    part.add(&mut moment[i], way, whole, factor(still[i]));
                    part.add(&mut moment[i], way, first, factor(moving[i]));
                }
            }
        }
        let pressed = match bed.width {
            Some(width) => Some((width, self.facing(bed.toward)?)),
            None => None,
        };
        let last = (bed.stations - 1) as f64;
        let station = |n: usize| {
            let position = n as f64 / last;
            let at = position * self.length;
            let mut parts = self.parts.iter().rev();
            let part = parts.find(|p| p.from <= at).unwrap_or(&self.parts[0]);
            let terms = part.deflection(((at - part.from) / part.length).min(1.0));
            let load = |way: &Way, factor: f64| {
                let mut sum = Sum::default();
                part.add(&mut sum, way, terms, 0.0 - way.stiffness * factor);
                sum.reading()
            };
            let [y, z] = &self.ways;
            LineStation {
                position,
                load: [load(y, 1.0), load(z, 1.0)],
                pressure: pressed
                    .map(|(width, (which, sign))| load(&self.ways[which], sign / width)),
            }
        };
        Ok(LineMember {
            id: self.id,
            force: force.map(Sum::reading),
            moment: moment.map(Sum::reading),
            stations: (0..bed.stations).map(station).collect(),
        })
    }
}

impl Bed {
    /// What ground that does not pull needs.
    fn check_loose(&self, e: &Execution) -> EResult<()> {
        if !matches!(e.analyses.first(), Some(Analysis::Nonlinear { .. })) {
            return Err(EngineError::new(
                "ENG-E-0013",
                "`compression_only` needs nonlinearStatic, because where the members come off depends on all the loads together; put them in one case.",
            ));
        }
        for id in &self.members {
            let index = e.model.members.iter().position(|m| m.id.0 == *id);
            let sprung = |i: usize| {
                let ends = e.elements[i]
                    .springs
                    .map(crate::extensions::EndSprings::all);
                ends.iter().flatten().any(Option::is_some)
            };
            if index.is_some_and(sprung) {
                return Err(invalid(format!(
                    "member {id} has springs at its ends, which do not go with `compression_only`: put them between two nodes."
                )));
            }
        }
        Ok(())
    }

    fn read(&self, e: &Execution, joints: &Joints<'_>) -> EResult<Readings> {
        if self.members.is_empty() {
            return Err(invalid("list its `members`.".into()));
        }
        let mut seen = BTreeSet::new();
        if let Some(id) = self.members.iter().find(|id| !seen.insert(**id)) {
            return Err(EngineError::new(
                "ENG-E-0002",
                format!("member {id} is there twice."),
            ));
        }
        if self.width.is_some_and(|w| !(w.is_finite() && w > 0.0)) {
            return Err(invalid("`width` must be positive, in m.".into()));
        }
        if self.toward.is_some() && self.width.is_none() && !self.compression_only {
            return Err(invalid(
                "`toward` is for the pressure, which needs `width`, or for `compression_only`."
                    .into(),
            ));
        }
        if self.compression_only {
            self.check_loose(e)?;
        }
        if !(2..=MAX_STATIONS).contains(&self.stations) {
            return Err(invalid(format!(
                "`stations` must be between 2 and {MAX_STATIONS}."
            )));
        }
        let members = self.members.iter().map(|id| Along::new(e, *id, joints));
        let members = members.collect::<EResult<Vec<_>>>()?;
        // The middle of all of them, by their length.
        let whole: f64 = members.iter().map(|m| m.length).sum();
        let mut about = [0.0; 3];
        for part in members.iter().flat_map(|m| &m.parts) {
            let [a, b] = part.ends.map(|end| end.at);
            for (i, sum) in about.iter_mut().enumerate() {
                *sum += (a[i] + b[i]) / 2.0 * (part.length / whole);
            }
        }
        let members = members.iter().map(|m| m.read(self, about));
        Ok(Readings {
            id: self.id.clone(),
            pressures: vec![],
            force: Default::default(),
            line: Some(Line {
                about,
                members: members.collect::<EResult<_>>()?,
            }),
        })
    }
}

/// Whether some ground does not pull.
pub(crate) fn lifts(e: &Execution) -> bool {
    e.member_beds.iter().any(|b| b.0.compression_only)
}

/// Members whose ground does not pull: the local axis where it acts, 1 for y and 2 for z, and 1
/// or −1 as it is along that axis or against it.
pub(crate) fn loose(e: &Execution) -> EResult<BTreeMap<u32, (usize, f64)>> {
    let mut found = BTreeMap::new();
    for Object(bed) in e.member_beds.iter().filter(|b| b.0.compression_only) {
        for id in &bed.members {
            let (axis, push) = Along::new(e, *id, &|_| vec![])?.facing(bed.toward)?;
            let own = (axis + 1, 0.0 - push);
            if found.insert(*id, own).is_some_and(|other| other != own) {
                return Err(invalid(format!(
                    "member {id} is in two `member_beds` with `compression_only` that push it in different directions."
                )));
            }
        }
    }
    for Object(bed) in e.member_beds.iter().filter(|b| !b.0.compression_only) {
        if let Some(id) = bed.members.iter().find(|id| found.contains_key(id)) {
            return Err(invalid(format!(
                "member_beds {}: another bed gives `compression_only` to member {id}; give it here too.",
                bed.id
            )));
        }
    }
    Ok(found)
}

/// Winkler beam whose ground does not pull, with the properties of its factory.
pub(crate) fn pushing(
    mut fields: BTreeMap<String, JsonValue>,
    view: &ModelView<'_>,
    side: Option<(usize, f64)>,
) -> EResult<Box<dyn Element>> {
    let Some((axis, toward)) = side else {
        return Err(EngineError::new("ENG-E-0012", "Winkler: there is no side."));
    };
    let mut stiffness = |name: &str| match fields.remove(name) {
        Some(JsonValue::Number(value)) => Ok(value),
        _ => Err(invalid(format!("Winkler: `{name}` is missing."))),
    };
    if view.dim == Dim::D2 {
        let k = stiffness("k")?;
        let beam = engine_elements_frame::build_frame(&JsonValue::Object(fields), view)?;
        let beam = engine_elements_frame::WinklerFrame2D::new(beam, k)?;
        return Ok(Box::new(beam.only_pushing(toward)?));
    }
    let [ky, kz] = [stiffness("ky")?, stiffness("kz")?];
    let beam = engine_elements_frame3d::build_frame(&JsonValue::Object(fields), view)?;
    let beam = engine_elements_frame3d::WinklerFrame3D::new(beam, ky, kz)?;
    Ok(Box::new(beam.only_pushing(axis, toward)?))
}

/// Takes from the results of the beds the pull that their ground does not give, and returns the
/// part of the length of each of those beds that presses it.
pub(crate) fn press(
    e: &Execution,
    beds: &mut [BedResult],
    displacement: impl Fn(NodeId) -> [f64; 6],
) -> EResult<Vec<(String, f64)>> {
    let mut contacts = Vec::new();
    for Object(bed) in e.member_beds.iter().filter(|b| b.0.compression_only) {
        let found = beds.iter_mut().find(|b| b.id == bed.id && b.line.is_some());
        let Some(BedResult {
            force,
            line: Some(line),
            ..
        }) = found
        else {
            return Err(EngineError::new("ENG-E-0012", "A bed has no results."));
        };
        let (mut touching, mut whole) = (0.0, 0.0);
        for id in &bed.members {
            let member = Along::new(e, *id, &|_| vec![])?;
            let (which, push) = member.facing(bed.toward)?;
            let way = &member.ways[which];
            for part in &member.parts {
                let (l, start) = (part.length, part.ends[0].at);
                let moves = part.ends.map(|end| {
                    let [ux, uy, uz, rx, ry, rz] = displacement(end.node);
                    let (moved, turned) = ([ux, uy, uz], [rx, ry, rz]);
                    let swing = cross(end.arm, way.axis);
                    [
                        dot(way.axis, moved) + dot(swing, turned),
                        dot(way.turn, turned),
                    ]
                });
                let v = [moves[0][0], moves[0][1], moves[1][0], moves[1][1]];
                // It pulls where the member goes away from the ground.
                let pulled = winkler::pressed(l, v.map(|v| push * v))?;
                let pressed = winkler::pressed(l, v.map(|v| 0.0 - push * v))?;
                let length = |parts: &[[f64; 2]]| parts.iter().map(|p| p[1] - p[0]).sum::<f64>();
                touching += l * length(&pressed);
                whole += l;
                if length(&pressed) >= 1.0 {
                    continue;
                }
                let [sum, last] = winkler::partial_integrals(way.stiffness, l, v, &pulled, 1.0)?;
                let first = l * sum - last;
                let along = [0, 1, 2].map(|i| (part.ends[1].at[i] - start[i]) / l);
                let arm = [0, 1, 2].map(|i| start[i] - line.about[i]);
                let (still, moving) = (cross(arm, way.axis), cross(along, way.axis));
                for i in 0..3 {
                    force[i] += way.axis[i] * sum;
                    line.moment[i] += still[i] * sum + moving[i] * first;
                }
            }
            for station in line.stations.iter_mut().filter(|s| s.member.0 == *id) {
                if push * station.load[which] <= 0.0 {
                    station.load[which] = 0.0;
                    station.pressure = station.pressure.map(|_| 0.0);
                }
            }
        }
        contacts.push((bed.id.clone(), (touching / whole).min(1.0)));
    }
    Ok(contacts)
}

/// Adds `contact` to the `member_ground` of a case.
pub(crate) fn add_contacts(case: &mut Value, contacts: &[(String, f64)]) {
    // An index would write a null in a case without beds.
    let beds = case.get_mut("member_ground").and_then(Value::as_array_mut);
    for bed in beds.into_iter().flatten() {
        if let Some((_, contact)) = contacts.iter().find(|(id, _)| bed["id"] == *id) {
            bed["contact"] = json!(contact);
        }
    }
}

/// What every case reads, in the order of the input.
pub(crate) fn readings(e: &Execution, joints: &Joints<'_>) -> EResult<Vec<Readings>> {
    let mut names = BTreeSet::new();
    let read = |Object(bed): &Object<Bed>| {
        let named = |mut error: EngineError| {
            error.message = format!("member_beds {}: {}", bed.id, error.message);
            error
        };
        if !names.insert(bed.id.clone()) {
            let text = "another one has that id.";
            return Err(named(EngineError::new("ENG-E-0002", text)));
        }
        bed.read(e, joints).map_err(named)
    };
    e.member_beds.iter().map(read).collect()
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    readings(e, &|_| vec![]).map(|_| ())
}

/// Stations in the results of each case.
pub(crate) fn rows(e: &Execution) -> usize {
    let beds = e.member_beds.iter();
    beds.fold(0, |sum, Object(bed)| {
        sum.saturating_add(bed.members.len().saturating_mul(bed.stations))
    })
}

/// Adds `member_ground` to a case, if its beds have it.
pub(crate) fn add(case: &mut Value, beds: &[BedResult]) {
    let found: Vec<Value> = beds.iter().filter_map(result).collect();
    if !found.is_empty() {
        case["member_ground"] = json!(found);
    }
}

fn result(bed: &BedResult) -> Option<Value> {
    let line = bed.line.as_ref()?;
    let mut found = json!({"id": bed.id, "force": bed.force, "moment": line.moment,
        "about": line.about});
    for (key, sign) in [("max", 1.0), ("min", -1.0)] {
        let mut best: Option<(f64, Value)> = None;
        for s in &line.stations {
            let Some(pressure) = s.pressure else { continue };
            if best
                .as_ref()
                .is_none_or(|(v, _)| sign * pressure > sign * v)
            {
                let at = json!({"member": s.member.0, "position": s.position,
                    "pressure": pressure});
                best = Some((pressure, at));
            }
        }
        if let Some((_, at)) = best {
            found[key] = at;
        }
    }
    let members = line.stations.chunk_by(|a, b| a.member == b.member);
    let members = members.map(|own| {
        let stations = own.iter().map(|s| {
            let mut station = json!({"position": s.position, "load": s.load});
            if let Some(pressure) = s.pressure {
                station["pressure"] = json!(pressure);
            }
            station
        });
        json!({"id": own[0].member.0, "stations": stations.collect::<Vec<_>>()})
    });
    found["members"] = json!(members.collect::<Vec<_>>());
    Some(found)
}

/// One warning per bed whose ground pulls where its loads act together.
pub(crate) fn tension(e: &Execution, document: &Value) -> Vec<String> {
    if e.member_beds.is_empty() {
        return vec![];
    }
    let states = crate::shell_beds::together(e, document);
    let mut warnings = vec![];
    for (place, Object(bed)) in e.member_beds.iter().enumerate() {
        let grounds = states
            .iter()
            .map(|(name, case)| (name, &case["member_ground"][place]));
        let Some((name, worst, count)) = crate::shell_beds::pulls(grounds) else {
            continue;
        };
        let others = match count {
            1 => String::new(),
            _ => format!(" It pulls in {count} of them."),
        };
        warnings.push(format!(
            "The ground of member_beds {} would have to pull {:.1} Pa at {} of member {} in {name}, the worst.{others} Ground only pushes: the beam comes off it there, and the rest takes more pressure than these results say. Make the beam wider, longer, or heavier, or give the ground as springs that only push at its nodes in nonlinearStatic.",
            bed.id,
            -worst["pressure"].as_f64().unwrap_or(0.0),
            worst["position"],
            worst["member"],
        ));
    }
    warnings
}
