//! Forces that a piece gives to others of the same document.
//!
//! Each one becomes an action of the piece that takes it, after its own ones, so that everything
//! else handles both alike. [`crate::run`] then writes where it came from. Hinges give first,
//! because a splice divides what it takes and gives it on; nothing else gives, so no force
//! comes back.
use super::{invalid, missing, one, within, Object, Options};
use engine_connections::shares::EndForces;
use engine_core::EResult;
use serde::Deserialize;
use serde_json::{json, Value};

/// One of the forces of a piece, for other pieces.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Send<P> {
    /// Which one.
    pub part: P,
    /// Pieces that take it.
    pub to: Vec<String>,
    /// That multiplies it; −1 turns it round.
    #[serde(default = "one")]
    factor: f64,
}

/// A force on its way.
struct Letter {
    list: &'static str,
    from: String,
    row: usize,
    action: String,
    part: Value,
    to: String,
    load: EndForces,
}

/// Where a force went.
pub(crate) struct Receipt {
    /// The list, the piece, the place of the action, and the force that it gave.
    pub list: &'static str,
    pub from: String,
    pub row: usize,
    pub part: Value,
    /// The list, the piece, and the place of the action that it made.
    pub to_list: &'static str,
    pub to: String,
    pub to_row: usize,
    /// What that piece does not take.
    pub left_out: Option<EndForces>,
}

/// What the sending finds out when the options are read.
#[derive(Default)]
pub(crate) struct Sent {
    pub receipts: Vec<Receipt>,
    error: Option<engine_core::EngineError>,
}

impl Sent {
    /// # Errors
    /// The first one that stopped the sending.
    pub fn check(&self) -> EResult<()> {
        self.error.clone().map_or(Ok(()), Err)
    }

    /// Actions that a piece takes from others.
    pub fn count(&self, id: &str) -> usize {
        self.receipts.iter().filter(|r| r.to == id).count()
    }
}

impl<P> Send<P> {
    /// Checks one that comes from a hinge or not.
    pub fn check(&self, options: &Options, hinge: bool) -> EResult<()> {
        if self.to.is_empty() {
            return Err(invalid(
                "`sends` needs the pieces that take the force, `to`.",
            ));
        }
        if !self.factor.is_finite() || self.factor == 0.0 {
            return Err(invalid("the `factor` of `sends` is a number other than 0."));
        }
        for id in &self.to {
            match options.taker(id) {
                Some("splices") if !hinge => {
                    return Err(invalid(format!(
                        "a splice cannot send to another one, {id}: send to what its plates join."
                    )))
                }
                Some(_) => {}
                None if options.pieces().iter().any(|(_, p)| p.id() == id) => {
                    return Err(invalid(format!(
                        "piece {id} takes no force of `sends`: it needs several at once, or gives them.",
                    )))
                }
                None => return Err(missing(format!("piece {id} is missing."))),
            }
        }
        Ok(())
    }
}

macro_rules! takers {
    ($($list:ident)+) => {
        impl Options {
            /// The list of a piece that can take a force in its plane.
            fn taker(&self, id: &str) -> Option<&'static str> {
                $(if self.$list.iter().any(|p| p.0.id == id) {
                    return Some(stringify!($list));
                })+
                None
            }

            /// Adds an action to a piece, and says its place.
            fn give(&mut self, id: &str, action: Value) -> Option<usize> {
                $(if let Some(Object(piece)) = self.$list.iter_mut().find(|p| p.0.id == id) {
                    piece.actions.push(serde_json::from_value(action).ok()?);
                    return Some(piece.actions.len() - 1);
                })+
                None
            }
        }
    };
}

takers!(groups splices sections joints end_plates column_flanges shear_plates double_angles ties
    block_shears whitmore_sections tees held_bolts yield_lines web_forces tube_faces);

impl Options {
    /// Gives the forces of `sends` to the pieces that take them.
    pub(super) fn deliver(&mut self) {
        self.sent.error = self.hinges().and_then(|()| self.splices()).err();
    }

    fn hinges(&mut self) -> EResult<()> {
        let mut letters = Vec::new();
        for Object(own) in self.beam_hinges.iter().filter(|h| !h.0.sends.is_empty()) {
            for (row, Object(action)) in own.actions.iter().enumerate() {
                let forces = own.forces(action);
                let forces = forces.map_err(within(format!("beam hinge {}", own.id)))?;
                for Object(send) in &own.sends {
                    let load = send.part.of(&forces);
                    write(
                        &mut letters,
                        "beam_hinges",
                        (&own.id, row, &action.id),
                        send,
                        load,
                    );
                }
            }
        }
        self.post(letters)
    }

    fn splices(&mut self) -> EResult<()> {
        let mut letters = Vec::new();
        for Object(own) in self.splices.iter().filter(|s| !s.0.sends.is_empty()) {
            for (row, Object(action)) in own.actions.iter().enumerate() {
                let place = within(format!("splice {}: action {}", own.id, action.id));
                let (_, forces) = own.forces(action).map_err(place)?;
                for Object(send) in &own.sends {
                    let load = send.part.of(&forces);
                    write(
                        &mut letters,
                        "splices",
                        (&own.id, row, &action.id),
                        send,
                        load,
                    );
                }
            }
        }
        self.post(letters)
    }

    fn post(&mut self, letters: Vec<Letter>) -> EResult<()> {
        for letter in letters {
            let Letter {
                list,
                from,
                row,
                action: id,
                part,
                to,
                load,
            } = letter;
            let lost = || missing(format!("piece {to} is missing, or cannot take a force."));
            let to_list = self.taker(&to).ok_or_else(lost)?;
            let across = crate::connection_design::ACROSS.contains(&to_list);
            let pair = if across {
                Pair {
                    force: [0.0, 0.0, load.axial],
                    moment: [0.0; 3],
                }
            } else {
                Pair {
                    force: [load.axial, -load.shear, 0.0],
                    moment: [0.0, 0.0, -load.moment],
                }
            };
            // The force goes along the pull of the block or of the section.
            let mut sections = self.whitmore_sections.iter();
            let buckles = sections.any(|w| w.0.id == to && w.0.buckles());
            let mut piece = json!({"direction": [1.0, 0.0]});
            if buckles {
                piece["buckling"] = json!({});
            }
            let plates = self.end_plates.iter().map(|p| (&p.0.id, p.0.axis));
            let flanges = self.column_flanges.iter();
            let mut turned = plates.chain(flanges.map(|p| (&p.0.id, p.0.axis)));
            if let Some((_, axis)) = turned.find(|(id, _)| **id == to) {
                piece["axis"] = json!(axis);
            }
            let (mut action, taken) = action(to_list, &piece, &pair);
            action["id"] = json!(id);
            let own = |taken: bool, value: f64| if taken { 0.0 } else { value };
            let left_out = EndForces {
                axial: own(taken[0][if across { 2 } else { 0 }], load.axial),
                shear: own(!across && taken[0][1], load.shear),
                moment: own(!across && taken[1][2], load.moment),
            };
            let left = [left_out.axial, left_out.shear, left_out.moment];
            let to_row = self.give(&to, action).ok_or_else(|| {
                let place = format!("{from} to {to}");
                engine_core::EngineError::new(
                    "ENG-E-0008",
                    format!("the force of {place} is not finite."),
                )
            })?;
            self.sent.receipts.push(Receipt {
                list,
                from,
                row,
                part,
                to_list,
                to,
                to_row,
                left_out: left.iter().any(|v| *v != 0.0).then_some(left_out),
            });
        }
        Ok(())
    }
}

fn write<P: serde::Serialize>(
    letters: &mut Vec<Letter>,
    list: &'static str,
    (from, row, action): (&str, usize, &str),
    send: &Send<P>,
    load: EndForces,
) {
    for to in &send.to {
        letters.push(Letter {
            list,
            from: from.into(),
            row,
            action: action.into(),
            part: json!(send.part),
            to: to.clone(),
            load: EndForces {
                axial: send.factor * load.axial,
                shear: send.factor * load.shear,
                moment: send.factor * load.moment,
            },
        });
    }
}

/// Force and moment that act at the same time.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Pair {
    pub force: [f64; 3],
    pub moment: [f64; 3],
}

/// Direction in its plane in which a plate is pulled.
fn direction(piece: &Value) -> [f64; 2] {
    let [x, y] = [0, 1].map(|i| piece["direction"][i].as_f64().unwrap_or(0.0));
    let size = engine_core::math::hypot(x, y);
    [x / size, y / size]
}

/// The action of a list for some forces of the member on the piece, and which of `[force,
/// moment]` it takes.
pub(crate) fn action(list: &str, piece: &Value, pair: &Pair) -> (Value, [[bool; 3]; 2]) {
    let ([fx, fy, fz], [mx, my, mz]) = (pair.force, pair.moment);
    let (yes, no) = (true, false);
    let none = [no; 3];
    match list {
        "groups" => (
            json!({"force": pair.force, "moment": pair.moment}),
            [[yes; 3]; 2],
        ),
        "base_plates" => {
            // As in `connections`: only what the plate has takes shear and torsion.
            let sets = piece["anchors"].as_array().into_iter().flatten();
            let turns = sets.into_iter().any(|set| !set["shear"].is_null());
            let lugs = piece["lugs"].as_array().is_some_and(|l| !l.is_empty());
            let slides = turns || lugs || !piece["friction"].is_null();
            let own = |taken: bool, value: f64| if taken { value } else { 0.0 };
            (
                json!({"force": [own(slides, fx), own(slides, fy), fz],
                    "moment": [mx, my, own(turns, mz)]}),
                [[slides, slides, yes], [yes, yes, turns]],
            )
        }
        // The height of the member goes along y, and the flange under the force across it.
        "web_forces" => (json!({"force": fz}), [[no, no, yes], none]),
        "tube_faces" => (
            json!({"force": fz, "moments": [mx, my]}),
            [[no, no, yes], [yes, yes, no]],
        ),
        // The flanges take what goes out of the plane of the web, if the splice says so.
        "splices" if piece["lateral"] == true => (
            json!({"axial": fx, "shear": -fy, "moment": -mz, "lateral_shear": fz,
                "lateral_moment": -my, "torsion": mx}),
            [[yes; 3]; 2],
        ),
        // Tension of the member, shear down, and a moment that pulls the top.
        "splices" | "sections" => (
            json!({"axial": fx, "shear": -fy, "moment": -mz}),
            [[yes, yes, no], [no, no, yes]],
        ),
        "joints" => (
            json!({"axial": fx, "moment": -mz}),
            [[yes, no, no], [no, no, yes]],
        ),
        // With the height of the axis, they also take the axial force.
        "end_plates" | "column_flanges" if !piece["axis"].is_null() && fx != 0.0 => (
            json!({"moment": -mz, "axial": fx}),
            [[yes, no, no], [no, no, yes]],
        ),
        "end_plates" | "column_flanges" => {
            (json!({"moment": (-mz).max(0.0)}), [none, [no, no, yes]])
        }
        "shear_plates" | "double_angles" => (json!({"force": [fx, fy]}), [[yes, yes, no], none]),
        "gussets" | "ties" => (json!({"force": fx}), [[yes, no, no], none]),
        "block_shears" | "whitmore_sections" => {
            let pull = direction(piece);
            let along = fx * pull[0] + fy * pull[1];
            // A force across the pull stays out.
            let taken = [pull[1] == 0.0, pull[0] == 0.0, no];
            // Only a section with its buckling takes a push.
            let pushed = list == "whitmore_sections" && !piece["buckling"].is_null();
            let force = if pushed { along } else { along.max(0.0) };
            (json!({"force": force}), [taken, none])
        }
        // Tees, held bolts, and yield lines: what separates the parts.
        _ => (json!({"force": fz.max(0.0)}), [[no, no, yes], none]),
    }
}
