//! Infills of `masonry_design` that push the members of `concrete_design` around their bay.
//!
//! The diagonals of the analysis go from node to node and bend nothing. The strut leans beside
//! the nodes: [`Push::solve`] finds on which members, where, and toward which side, and
//! [`crate::run`] adds what it does to them. See `provenance/ENG-MPO-003.md`.
use crate::analysis_input::Analysis;
use crate::concrete_capacity::free;
use crate::concrete_line::{axes, dot, ends, line, Place};
use crate::concrete_sections::{unique, within, Options};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use crate::struts::{along, nodes, place, Bay};
use engine_core::{EResult, EngineError};
use engine_design::masonry::infill::FixedMember;
use serde::Deserialize;

/// Parts of the length where the strut leans at which the forces are compared.
const PARTS: u32 = 8;
/// Places that a push adds to a member, for the limit on memory.
const PLACES: usize = 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct InfillPush {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// The one of `masonry_design`.
    infill: String,
    /// Diagonals of the model: one, or both halves.
    members: Vec<u32>,
    /// Columns and beams that it pushes.
    frame: Vec<Object<Beside>>,
    /// Pushes with its strength without factors times this, and not with its force.
    #[serde(default, deserialize_with = "optional")]
    overstrength: Option<f64>,
}

/// Members in a row along a side of the bay, from corner to corner.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Beside {
    members: Vec<u32>,
    /// Faces of the members that cross it, m from its first node; all the deformable part
    /// without this.
    #[serde(default, deserialize_with = "optional")]
    clear: Option<[f64; 2]>,
}

/// What an infill does to the members around it.
pub(crate) struct Push<'e> {
    pub id: &'e str,
    /// ID and position of the diagonals in the model.
    pub diagonals: Vec<(u32, usize)>,
    /// Compression of the strut, N, if it is that of its strength.
    pub strength: Option<f64>,
    rows: Vec<Row>,
}

struct Row {
    places: Vec<(Place, [f64; 2])>,
    /// From the first node to where the first member starts to bend, m.
    offset: f64,
    /// Start of the clear part, m from the first node.
    start: f64,
    clear: FixedMember,
    /// Length on which the strut leans, m.
    seat: f64,
    /// Part of the compression that bends it.
    share: f64,
    reached: [usize; 2],
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

impl<'e> Push<'e> {
    /// All those of a design, in order.
    pub fn solve(e: &'e Execution, options: &'e Options) -> EResult<Vec<Self>> {
        let all = options.infill_pushes.iter();
        all.map(|Object(push)| {
            let place = format!("concrete_design.infill_pushes {}", push.id);
            push.solve(e).map_err(within(place))
        })
        .collect()
    }

    fn row(&self, id: u32) -> Option<(&Row, &Place, [f64; 2])> {
        self.rows.iter().find_map(|row| {
            let found = row.places.iter().find(|(p, _)| p.id == id);
            found.map(|(place, toward)| (row, place, *toward))
        })
    }

    pub fn reaches(&self, id: u32) -> bool {
        self.row(id).is_some()
    }

    /// `[Vy, Vz]` and `[My, Mz]` that a compression of one diagonal causes at x/L of a member.
    pub fn at(
        &self,
        id: u32,
        position: f64,
        diagonal: usize,
        force: f64,
    ) -> EResult<Option<[[f64; 2]; 2]>> {
        let Some((row, place, [y, z])) = self.row(id) else {
            return Ok(None);
        };
        let at = row.offset + place.from + position * (place.to - place.from) - row.start;
        let [shear, moment] = row.forces(row.reached[diagonal], force * row.share, at)?;
        // The slope of the moment is Vz about y and −Vy about z.
        Ok(Some([[shear * y, shear * z], [moment * z, -moment * y]]))
    }
}

impl Row {
    /// Shear and moment, along the push, at a distance from the start of the clear part.
    fn forces(&self, end: usize, force: f64, at: f64) -> EResult<[f64; 2]> {
        let load = [0.0, self.seat];
        if end == 0 {
            return self.clear.inside(force, load, at);
        }
        let [shear, moment] = self.clear.inside(force, load, self.clear.length - at)?;
        Ok([-shear, moment])
    }

    /// Places where the push changes, x/L of each member.
    fn compared(&self, diagonals: usize) -> Vec<(u32, f64)> {
        let mut all = vec![0.0, self.clear.length];
        for &end in &self.reached[..diagonals] {
            for part in 1..=PARTS {
                let at = self.seat * f64::from(part) / f64::from(PARTS);
                all.push(if end == 0 { at } else { self.clear.length - at });
            }
        }
        let mut found = Vec::with_capacity(all.len());
        for (place, _) in &self.places {
            let inside = all.iter().filter_map(|at| {
                let at = (self.start + at - self.offset - place.from) / (place.to - place.from);
                (0.0..=1.0).contains(&at).then_some((place.id, at))
            });
            found.extend(inside);
        }
        found
    }
}

impl InfillPush {
    fn solve<'e>(&'e self, e: &'e Execution) -> EResult<Push<'e>> {
        let masonry = e.masonry_design.as_ref().ok_or_else(|| {
            EngineError::new(
                "ENG-E-0003",
                "it needs `masonry_design`, which has its infill.",
            )
        })?;
        let infill = masonry.masonry.infill(&self.infill)?;
        let solved = infill.solve(&masonry.masonry)?;
        if self.overstrength.is_some_and(|v| v <= 0.0) {
            return Err(invalid("`overstrength` must be strictly positive."));
        }
        let bay = Bay::new(e, &self.members)?;
        let mut diagonals = Vec::with_capacity(self.members.len());
        for &id in &self.members {
            diagonals.push((id, place(e, id)?));
        }
        let (seats, parts) = (
            solved.panel.seats(solved.width)?,
            solved.panel.components(1.0),
        );
        if self.frame.is_empty() {
            return Err(invalid("`frame` needs the members around the infill."));
        }
        let mut rows: Vec<Row> = Vec::with_capacity(self.frame.len());
        let mut outward = Vec::with_capacity(self.frame.len());
        for Object(beside) in &self.frame {
            let list = line(e, &beside.members)?;
            let (Some(first), Some(last)) = (list.places.first(), list.places.last()) else {
                return Err(invalid("`frame`: `members` needs at least one member."));
            };
            let named = match *beside.members.as_slice() {
                [only] => format!("member {only}"),
                _ => format!("the row of members {} to {}", first.id, last.id),
            };
            let (start, end) = (nodes(e, first.index)?.0[0], nodes(e, last.index)?.0[1]);
            let side = bay.side([start, end]).ok_or_else(|| {
                invalid(format!(
                    "{named} does not go along a side of its bay, from one corner to the next."
                ))
            })?;
            if outward.iter().any(|o| dot(*o, side.outward) > 0.5) {
                return Err(invalid(format!(
                    "{named} goes along the same side of its bay as another one."
                )));
            }
            outward.push(side.outward);
            if free(e, first.index, 0) || free(e, last.index, 1) {
                return Err(invalid(format!(
                    "{named} has a hinge at an end, and the push is that of a member with both ends held."
                )));
            }
            let [x, ..] = axes(e, first.index)?;
            let offset = along(start, ends(e, first.index)?[0], x);
            let whole = along(start, end, x);
            let [from, to] = beside.clear.unwrap_or([offset, offset + list.length]);
            if !(0.0 <= from && from < to && to <= whole * (1.0 + 1e-9)) {
                return Err(invalid(format!(
                    "`clear` of {named} goes from one face to the other, in m from its first node, and the row is {whole:.3} m long."
                )));
            }
            let (own, seat, share) = if side.column {
                (solved.panel.height, seats.column, parts[0])
            } else {
                (solved.panel.length, seats.beam, parts[1])
            };
            if own > (to - from) * (1.0 + 1e-6) {
                return Err(invalid(format!(
                    "the infill has {own:.3} m along {named}, and only {:.3} m of it are clear.",
                    to - from
                )));
            }
            let mut places = Vec::with_capacity(list.places.len());
            for place in list.places {
                let [_, y, z] = axes(e, place.index)?;
                places.push((place, [dot(y, side.outward), dot(z, side.outward)]));
            }
            let row = Row {
                places,
                offset,
                start: from,
                clear: FixedMember { length: to - from },
                seat,
                share,
                reached: side.reached,
            };
            row.forces(0, 1.0, 0.0)?;
            rows.push(row);
        }
        Ok(Push {
            id: &self.id,
            diagonals,
            strength: self.overstrength.map(|over| over * solved.plain),
            rows,
        })
    }
}

/// Places that the pushes add to their members, x/L, in no order.
pub(crate) fn places(e: &Execution) -> Vec<(u32, f64)> {
    let options = e.concrete_design.iter();
    // Validation tells why one is wrong.
    let pushes = options.flat_map(|o| Push::solve(e, o).unwrap_or_default());
    pushes
        .flat_map(|p| {
            let rows = p.rows.iter();
            let found = rows.flat_map(|r| r.compared(p.diagonals.len()));
            found.collect::<Vec<_>>()
        })
        .collect()
}

/// Rows that they add to each case, and to the places compared, for the limit on memory.
pub(crate) fn rows(e: &Execution) -> [usize; 2] {
    let Some(options) = e.concrete_design.as_ref() else {
        return [0; 2];
    };
    let rows = |push: &InfillPush| {
        let rows = push.frame.iter().map(|r| r.0.members.len());
        rows.fold(0, usize::saturating_add)
    };
    let members = options.infill_pushes.iter().map(|p| rows(&p.0));
    let members = members.fold(0, usize::saturating_add);
    let spectrum = matches!(e.analyses.first(), Some(Analysis::Spectrum { .. }));
    let mut compared = 0_usize;
    for Object(check) in options.members.iter().filter(|c| c.0.stations.is_some()) {
        for id in &check.members {
            let own = options.infill_pushes.iter().map(|p| &p.0);
            let own = own.filter(|p| p.frame.iter().any(|r| r.0.members.contains(id)));
            let (mut places, mut states) = (0_usize, 1_usize);
            for push in own {
                places = places.saturating_add(PLACES);
                if spectrum || push.overstrength.is_some() {
                    states = states.saturating_mul(3);
                }
            }
            let each = places.saturating_mul(states);
            compared = compared.saturating_add(each.saturating_mul(check.strength.len()));
        }
    }
    let size = crate::load_envelopes::STATIONS;
    [members.saturating_mul(PLACES) / size, compared / size]
}

pub(crate) fn validate(e: &Execution, options: &Options) -> EResult<()> {
    unique("push", options.infill_pushes.iter().map(|p| &p.0.id))?;
    Push::solve(e, options).map(|_| ())
}
