//! Beams that yield away from their columns, and columns stronger than beams.
use super::joints::Profile;
use super::sends::Send;
use super::{invalid, missing, named, Object, Options, Piece};
use crate::extensions::{nonempty, optional};
use engine_connections::net::Section;
use engine_connections::plastic_hinge::{ColumnEnd, HingeForces, HingedBeam};
use engine_connections::shares::EndForces;
use engine_core::EResult;
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BeamHinge {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub hinge: Object<HingeMoment>,
    /// At the other end of the beam; the same one without it.
    #[serde(default, deserialize_with = "optional")]
    other: Option<Object<HingeMoment>>,
    distance: f64,
    clear_span: f64,
    /// From the face to the axis of the column, m.
    column: f64,
    /// What the beam resists at the face, N·m, and in shear, N.
    #[serde(default, deserialize_with = "optional")]
    pub face_strength: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub shear_strength: Option<f64>,
    /// Forces at the face for other pieces.
    #[serde(default)]
    pub sends: Vec<Object<Send<BeamSide>>>,
    #[serde(default)]
    pub actions: Vec<Object<BeamLoad>>,
}

/// End of a beam where the gravity goes with the shear of the sway, or against it.
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BeamSide {
    WithGravity,
    AgainstGravity,
}

impl BeamSide {
    /// Forces at the face of the column. Against the gravity the sway lifts the beam and pulls
    /// its bottom flange.
    pub fn of(self, [with, against]: &[HingeForces; 2]) -> EndForces {
        let (at, sign) = match self {
            Self::WithGravity => (with, 1.0),
            Self::AgainstGravity => (against, -1.0),
        };
        EndForces {
            axial: 0.0,
            shear: sign * at.face_shear,
            moment: sign * at.face_moment,
        }
    }
}

/// Moment of a hinge: `factor · stress · Z`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HingeMoment {
    /// Without cuts nor holes, m³; that of the plates of `section` without it.
    #[serde(default, deserialize_with = "optional")]
    modulus: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    section: Option<Object<Profile>>,
    /// Depth cut at each side of both flanges, m.
    #[serde(default)]
    cut: f64,
    stress: f64,
    factor: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BeamLoad {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Along the beam, down, N/m.
    #[serde(default)]
    load: f64,
    /// Of other loads, at the hinge, N.
    #[serde(default)]
    shear: f64,
}

impl HingeMoment {
    /// Plastic modulus at the hinge, m³, and its moment, N·m.
    pub fn moment(&self) -> EResult<[f64; 2]> {
        if !(self.stress > 0.0 && self.factor > 0.0) {
            return Err(invalid(
                "the `stress` and `factor` of a hinge must be strictly positive.",
            ));
        }
        if self.cut < 0.0 {
            return Err(invalid("`cut` cannot be negative."));
        }
        let modulus = match (&self.section, self.modulus) {
            (None, Some(modulus)) if self.cut == 0.0 => modulus,
            (Some(Object(section)), modulus) => {
                let whole = Section::new(&section.slabs()?)?.plastic;
                let cut = section.cut(2.0 * self.cut)?;
                let left = Section::new(&cut.slabs()?)?.plastic;
                // The fillets, which the plates leave out, stay.
                modulus.unwrap_or(whole) - (whole - left)
            }
            _ => return Err(missing(
                "a hinge needs its `modulus`, its `section`, or both; a `cut` needs the `section`.",
            )),
        };
        if modulus <= 0.0 {
            return Err(invalid(
                "the `modulus` of a hinge must be strictly positive.",
            ));
        }
        Ok([modulus, self.factor * self.stress * modulus])
    }
}

impl BeamHinge {
    fn beam(&self) -> EResult<HingedBeam> {
        let own = self.hinge.0.moment()?[1];
        let other = self.other.as_ref().map(|Object(h)| h.moment());
        Ok(HingedBeam {
            moments: [own, other.transpose()?.map_or(own, |m| m[1])],
            distance: self.distance,
            clear_span: self.clear_span,
            column: self.column,
        })
    }

    pub fn forces(&self, load: &BeamLoad) -> EResult<[HingeForces; 2]> {
        self.beam()?.forces(load.load, load.shear)
    }
}

/// Columns above and below a joint against the beams at its sides.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ColumnBeam {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    columns: Vec<Object<ColumnInput>>,
    /// `beam_hinges` at the sides, whose moments at the axis add up.
    #[serde(default)]
    pub beams: Vec<String>,
    /// Least moment of the columns over that of the beams.
    pub ratio: f64,
    #[serde(default)]
    pub actions: Vec<Object<JointAxials>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ColumnInput {
    modulus: f64,
    area: f64,
    stress: f64,
    /// From the axis of the beam to its face and to the point without moment, m.
    #[serde(default, deserialize_with = "optional")]
    reach: Option<[f64; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct JointAxials {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Compression of each column, N.
    compressions: Vec<f64>,
    /// Of the beams at the axis, besides those of `beams`, N·m.
    #[serde(default)]
    pub moments: Vec<f64>,
}

/// Forces of a hinge of `beam_hinges` under its action with an `id`. The sway goes with gravity
/// at side 0 of a joint and against it at side 1.
pub(super) fn hinge_forces(
    options: &Options,
    beam: &str,
    side: usize,
    id: &str,
) -> EResult<HingeForces> {
    let found = options.beam_hinges.iter().find(|b| b.0.id == beam);
    let Object(found) = found.ok_or_else(|| missing(format!("beam hinge {beam} is missing.")))?;
    let load = found.actions.iter().find(|a| a.0.id == id);
    let Object(load) = load.ok_or_else(|| {
        missing(format!(
            "beam hinge {beam} has no action {id}: give it one with that `id`."
        ))
    })?;
    Ok(found.forces(load)?[side])
}

impl ColumnBeam {
    /// Moment of the columns under an action, N·m.
    pub fn strength(&self, action: &JointAxials) -> EResult<f64> {
        let columns = self.columns.iter().zip(&action.compressions);
        let moments = columns.map(|(Object(c), compression)| {
            let end = ColumnEnd {
                modulus: c.modulus,
                area: c.area,
                stress: c.stress,
                reach: c.reach,
            };
            end.moment(*compression)
        });
        moments.sum()
    }

    /// Moment of the beams under an action, N·m.
    pub fn demand(&self, options: &Options, action: &JointAxials) -> EResult<f64> {
        let mut sum: f64 = action.moments.iter().map(|m| m.abs()).sum();
        for (side, id) in self.beams.iter().enumerate() {
            sum += hinge_forces(options, id, side, &action.id)?.axis_moment;
        }
        Ok(sum)
    }
}

named!(BeamHinge, ColumnBeam);

impl Piece for BeamHinge {
    fn id(&self) -> &String {
        self.names().0
    }
    fn actions(&self) -> Vec<&String> {
        self.names().1
    }
    fn width(&self) -> usize {
        8
    }
    fn check(&self, options: &Options) -> EResult<()> {
        for Object(send) in &self.sends {
            send.check(options, true)?;
        }
        let given = self.face_strength.iter().chain(&self.shear_strength);
        if given.into_iter().any(|s| *s <= 0.0) {
            return Err(invalid(
                "`face_strength` and `shear_strength` must be strictly positive.",
            ));
        }
        self.beam()?.forces(0.0, 0.0)?;
        for Object(action) in &self.actions {
            self.forces(action)?;
        }
        Ok(())
    }
}

impl Piece for ColumnBeam {
    fn id(&self) -> &String {
        self.names().0
    }
    fn actions(&self) -> Vec<&String> {
        self.names().1
    }
    fn check(&self, options: &Options) -> EResult<()> {
        if !(1..=2).contains(&self.columns.len()) || self.beams.len() > 2 {
            return Err(invalid(
                "a joint has one or two `columns`, and up to two `beams`.",
            ));
        }
        if self.ratio <= 0.0 {
            return Err(invalid("`ratio` must be strictly positive."));
        }
        for Object(action) in &self.actions {
            if action.compressions.len() != self.columns.len() {
                return Err(invalid(format!(
                    "action {}: `compressions` has one value for each of the `columns`.",
                    action.id
                )));
            }
            if self.beams.is_empty() && action.moments.is_empty() {
                return Err(missing(format!(
                    "action {}: give the `moments` of the beams, or name their `beams`.",
                    action.id
                )));
            }
            if self.strength(action)? <= 0.0 {
                return Err(invalid(format!(
                    "action {}: the axial force leaves the columns without moment.",
                    action.id
                )));
            }
            self.demand(options, action)?;
        }
        Ok(())
    }
}
