//! Connections of members: what reaches each of their pieces, and the groups that take it.
use super::forces::{single, LineWeld, Web};
use super::hinges::hinge_forces;
use super::members::{Checked, Distribution, Net, PanelInput, Resisted, Sized};
use super::sends::Send;
use super::{invalid, missing, named, one, Object, Options, Piece};
use crate::concrete_sections::within;
use crate::extensions::{nonempty, optional};
use engine_connections::bracing;
use engine_connections::components::{self, bar_stiffness, Law, Row, RowGroup, Side};
use engine_connections::net::{flanged, Slab};
use engine_connections::panel::{self, Corner, Doubled, Doubler};
use engine_connections::shares::{combined, AcrossWeb, EndForces, Flanged, Sharing};
use engine_connections::splice;
use engine_connections::tee::{ElasticTee, Tee};
use engine_connections::yield_line::plastic_moment;
use engine_core::EResult;
use serde::{Deserialize, Serialize};

/// Gusset plate of a brace, between a beam and a column.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Gusset {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Half depths of the beam and the column, m.
    beam: f64,
    column: f64,
    along_beam: f64,
    along_column: f64,
    /// Of the brace from the vertical, rad.
    pub angle: f64,
    /// That join the gusset to the beam and to the column.
    #[serde(default, deserialize_with = "optional")]
    pub beam_group: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    pub column_group: Option<String>,
    /// That joins the beam to the column.
    #[serde(default, deserialize_with = "optional")]
    pub end_group: Option<String>,
    /// Edges of the plate at both joints.
    #[serde(default, deserialize_with = "optional")]
    pub beam_face: Option<Object<Face>>,
    #[serde(default, deserialize_with = "optional")]
    pub column_face: Option<Object<Face>>,
    /// Webs that take the forces across both joints.
    #[serde(default, deserialize_with = "optional")]
    pub beam_web: Option<Object<Web>>,
    #[serde(default, deserialize_with = "optional")]
    pub column_web: Option<Object<Web>>,
    #[serde(default)]
    pub actions: Vec<Object<BraceForce>>,
}

/// Edge of a gusset along a joint, centered at it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Face {
    length: f64,
    thickness: f64,
    normal_stress: f64,
    shear_stress: f64,
    #[serde(default = "one")]
    interaction: f64,
    #[serde(default)]
    distribution: Distribution,
}

impl Face {
    /// The edge as a section, and what it resists.
    pub fn section(&self) -> EResult<(Sized, Resisted)> {
        let half = self.length / 2.0;
        let checked = Checked {
            slabs: vec![[-half, half, self.thickness]],
            web: self.thickness,
            gross: Some(Resisted {
                normal_stress: self.normal_stress,
                shear_stress: self.shear_stress,
                interaction: self.interaction,
                distribution: self.distribution,
            }),
            net: None,
            panel: None,
        };
        checked.check()?;
        let sized = checked.whole()?;
        let gross = checked
            .gross
            .ok_or_else(|| invalid("a face has no stress."))?;
        Ok((sized, gross))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BraceForce {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Tension positive.
    pub force: f64,
    /// Vertical force moved from the beam to the column, N.
    #[serde(default)]
    pub shift: f64,
    /// At the end of the beam, that pushes the column down, N.
    #[serde(default)]
    pub beam_shear: f64,
    /// Tension positive, N.
    #[serde(default)]
    pub beam_axial: f64,
}

/// Splice of a flanged member.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Splice {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    section: Object<Profile>,
    sharing: ShareRule,
    /// Whether the flanges also take the forces out of the plane of the web.
    #[serde(default)]
    pub lateral: bool,
    /// Of the plates of the top and the bottom flange, N.
    #[serde(default, deserialize_with = "optional")]
    pub flange_strengths: Option<[f64; 2]>,
    /// Bolts of the web at one side of the joint.
    #[serde(default, deserialize_with = "optional")]
    pub web_group: Option<String>,
    /// Areas of the plates of each flange, side by side, m².
    #[serde(default)]
    pub top_plates: Vec<f64>,
    #[serde(default)]
    pub bottom_plates: Vec<f64>,
    /// Ends of the member that touch.
    #[serde(default, deserialize_with = "optional")]
    pub contact: Option<Object<EndContact>>,
    /// Forces at the joint for other pieces.
    #[serde(default)]
    pub sends: Vec<Object<Send<SplicePart>>>,
    #[serde(default)]
    pub actions: Vec<Object<SpliceLoad>>,
}

/// Forces of the member at the joint; the last three, out of the plane of the web.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpliceLoad {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default)]
    axial: f64,
    #[serde(default)]
    shear: f64,
    #[serde(default)]
    moment: f64,
    #[serde(default)]
    lateral_shear: f64,
    #[serde(default)]
    lateral_moment: f64,
    #[serde(default)]
    torsion: f64,
}

/// What the plates of a splice take.
pub(crate) struct Spliced {
    /// In the plane of the web.
    pub plates: splice::Splice,
    /// Shear and moment in the plane of the top and of the bottom flange.
    pub across: [[f64; 2]; 2],
}

impl Spliced {
    /// Forces of a flange in its own plane, about its center.
    pub fn flange(&self, side: usize) -> EndForces {
        let [shear, moment] = self.across[side];
        EndForces {
            axial: [self.plates.top, self.plates.bottom][side],
            shear,
            moment,
        }
    }
}

/// Plates of a splice.
#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SplicePart {
    Top,
    Bottom,
    Web,
}

impl SplicePart {
    /// What crosses the joint by these plates.
    pub fn of(self, found: &Spliced) -> EndForces {
        match self {
            Self::Top => found.flange(0),
            Self::Bottom => found.flange(1),
            Self::Web => found.plates.web,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EndContact {
    /// Pressure that the ends resist, Pa.
    pub stress: f64,
    /// Part of a compression that the plates still take.
    pub share: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Profile {
    depth: f64,
    /// Top and bottom flanges, m.
    widths: [f64; 2],
    flanges: [f64; 2],
    pub web: f64,
}

impl Profile {
    /// Three slabs, with the middle of the depth at 0.
    pub fn slabs(&self) -> EResult<Vec<Slab>> {
        Flanged::plates(self.depth, self.widths, self.flanges, self.web)?;
        Ok(flanged(self.depth, self.widths, self.flanges, self.web).to_vec())
    }

    /// The same one with both flanges narrower, m.
    pub fn cut(&self, width: f64) -> EResult<Self> {
        if self.widths.iter().any(|w| w - width < self.web) {
            return Err(invalid("the `cut` reaches the web; make it less deep."));
        }
        Ok(Self {
            widths: self.widths.map(|w| w - width),
            ..*self
        })
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ShareRule {
    Elastic,
    Flanges,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MemberEnd {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default)]
    axial: f64,
    #[serde(default)]
    shear: f64,
    #[serde(default)]
    moment: f64,
}

/// Plate or angles that carry the shear of a beam and turn at a hinge.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShearPlate {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub hinge: [f64; 2],
    #[serde(default)]
    pub groups: Vec<String>,
    #[serde(default)]
    pub sections: Vec<Object<PlateSection>>,
    #[serde(default, deserialize_with = "optional")]
    pub through: Option<Object<Through>>,
    #[serde(default)]
    pub actions: Vec<Object<BeamForce>>,
}

/// Two faces of a tube that a plate crosses, by their x, and the groups that join it to them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Through {
    /// The near one and the far one, m.
    pub faces: [f64; 2],
    #[serde(default, deserialize_with = "optional")]
    pub groups: Option<[String; 2]>,
}

/// Section of the plate across x.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlateSection {
    /// Its center, m.
    pub at: [f64; 2],
    pub height: f64,
    pub thickness: f64,
    /// Normal and shear stress that it resists, Pa.
    #[serde(default, deserialize_with = "optional")]
    pub normal_stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub shear_stress: Option<f64>,
    #[serde(default = "one")]
    pub interaction: f64,
    /// Without its holes; heights go from the center.
    #[serde(default, deserialize_with = "optional")]
    pub net: Option<Object<Net>>,
    #[serde(default, deserialize_with = "optional")]
    pub buckling: Option<Object<PanelInput>>,
}

impl PlateSection {
    /// What the holes and the buckling need; `normal_stress` and `shear_stress` go apart.
    pub fn checked(&self) -> Checked<'_> {
        let half = self.height / 2.0;
        Checked {
            slabs: vec![[-half, half, self.thickness]],
            web: self.thickness,
            gross: None,
            net: self.net.as_ref().map(|Object(n)| n),
            panel: self.buckling.as_ref().map(|Object(b)| b),
        }
    }
}

/// Force of the beam on its connection.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BeamForce {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub force: [f64; 2],
}

/// Two equal angles between the web of a beam and its support.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DoubleAngle {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// At which the beam pulls, m.
    #[serde(default)]
    pub height: f64,
    /// Both angles to the web, from the face of the support.
    pub web_group: String,
    /// One leg to the support, from the web.
    pub support_group: String,
    #[serde(default)]
    pub actions: Vec<Object<BeamForce>>,
}

/// Web of a column between the flanges of its beams.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Panel {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    width: f64,
    height: f64,
    thickness: f64,
    shear_modulus: f64,
    yield_stress: f64,
    #[serde(default, deserialize_with = "optional")]
    corner: Option<Object<PanelCorner>>,
    /// Plates beside the web, whose thickness is then only its own.
    #[serde(default)]
    pub doublers: Vec<Object<DoublerPlate>>,
    /// `beam_hinges` at both sides, whose moments at the face add to `moments`.
    #[serde(default)]
    beams: Vec<String>,
    #[serde(default)]
    pub actions: Vec<Object<BeamMoments>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DoublerPlate {
    thickness: f64,
    yield_stress: f64,
    /// Those of the web without them.
    #[serde(default, deserialize_with = "optional")]
    width: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    shear_modulus: Option<f64>,
    /// One line of weld along each column flange, and one across them at the top and the bottom.
    #[serde(default, deserialize_with = "optional")]
    pub side_weld: Option<Object<LineWeld>>,
    #[serde(default, deserialize_with = "optional")]
    pub end_weld: Option<Object<LineWeld>>,
    /// Whether the welds resist the yield of the plate, and not only the shear of each action.
    #[serde(default)]
    pub develop: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PanelCorner {
    stiffness: f64,
    moment: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BeamMoments {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Of the beams at both sides, positive when they turn the joint the same way, N·m.
    pub moments: [f64; 2],
    #[serde(default)]
    pub column_shear: f64,
}

/// Rows of components between two rigid faces.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Joint {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    rows: Vec<Object<JointRow>>,
    #[serde(default)]
    row_groups: Vec<Object<JointGroup>>,
    /// At which each action gives the moment, rad.
    #[serde(default)]
    pub rotations: Vec<f64>,
    /// Whether each action gives its moment over its rotation.
    #[serde(default)]
    pub secant: bool,
    #[serde(default)]
    pub actions: Vec<Object<JointLoad>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JointRow {
    height: f64,
    side: RowSide,
    /// One after the other.
    components: Vec<Object<Component>>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RowSide {
    Tension,
    Compression,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Component {
    #[serde(default, deserialize_with = "optional")]
    stiffness: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    strength: Option<f64>,
    #[serde(default)]
    points: Vec<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    capacity: Option<f64>,
    /// In place of `stiffness` and `strength`.
    #[serde(default, deserialize_with = "optional")]
    part: Option<Object<Part>>,
    /// Side by side, in place of the other fields.
    #[serde(default)]
    parallel: Vec<Object<Spring>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spring {
    #[serde(default, deserialize_with = "optional")]
    stiffness: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    strength: Option<f64>,
    #[serde(default)]
    points: Vec<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    capacity: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    part: Option<Object<Part>>,
}

/// Component by its geometry.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Part {
    Bar {
        #[serde(default = "single")]
        count: usize,
        area: f64,
        length: f64,
        modulus: f64,
        stress: f64,
        share: f64,
    },
    Tee {
        #[serde(default = "single")]
        bolts: usize,
        arm: f64,
        overhang: f64,
        lengths: [f64; 2],
        thickness: f64,
        stress: f64,
        bolt: f64,
        modulus: f64,
        bolt_area: f64,
        bolt_length: f64,
    },
    Panel {
        width: f64,
        height: f64,
        thickness: f64,
        shear_modulus: f64,
        yield_stress: f64,
        shear_ratio: f64,
        #[serde(default, deserialize_with = "optional")]
        corner: Option<Object<PanelCorner>>,
    },
    Web {
        web: Box<Object<Web>>,
        push: bool,
        width: f64,
        height: f64,
        modulus: f64,
        share: f64,
    },
}

impl Part {
    /// Stiffness, N/m, and strength, N. A panel takes `ratio` in place of its own, if given.
    fn spring(&self, ratio: Option<f64>) -> EResult<[f64; 2]> {
        match self {
            Self::Bar {
                count,
                area,
                length,
                modulus,
                stress,
                share,
            } => Ok([
                bar_stiffness(*count, *modulus, [*area, *length], *share)?,
                *count as f64 * area * stress,
            ]),
            Self::Tee {
                bolts,
                arm,
                overhang,
                lengths,
                thickness,
                stress,
                bolt,
                modulus,
                bolt_area,
                bolt_length,
            } => {
                let moment = plastic_moment(*thickness, *stress)?;
                let flange = Tee {
                    arm: *arm,
                    overhang: *overhang,
                    stem: moment * lengths[0],
                    bolt_line: moment * lengths[1],
                    bolt: *bolt,
                };
                let shank = bar_stiffness(1, *modulus, [*bolt_area, *bolt_length], 1.0)?;
                let sizes = [lengths[0], *thickness];
                let elastic = ElasticTee::flange([*arm, *overhang], sizes, *modulus, shank)?;
                let count = *bolts as f64;
                Ok([
                    count * elastic.stiffness()?,
                    count * flange.strength()?.total,
                ])
            }
            Self::Panel {
                width,
                height,
                thickness,
                shear_modulus,
                yield_stress,
                shear_ratio,
                corner,
            } => {
                let panel = panel::Panel {
                    width: *width,
                    height: *height,
                    thickness: *thickness,
                    shear_modulus: *shear_modulus,
                    yield_stress: *yield_stress,
                    corners: corner.as_ref().map(|Object(c)| Corner {
                        stiffness: c.stiffness,
                        moment: c.moment,
                    }),
                };
                let shear_ratio = ratio.unwrap_or(*shear_ratio);
                if shear_ratio <= 0.0 {
                    return Err(invalid("`shear_ratio` must be strictly positive."));
                }
                // The row moves the strain of the panel times its height.
                Ok([
                    panel.stiffness()? / (shear_ratio * height),
                    panel.strength()? / shear_ratio,
                ])
            }
            Self::Web {
                web,
                push,
                width,
                height,
                modulus,
                share,
            } => {
                let Object(web) = web.as_ref();
                web.check()?;
                if web.stiffeners.is_some() {
                    return Err(invalid(
                        "a component of web takes no `stiffeners`: give them as a `bar` in `parallel`.",
                    ));
                }
                let strengths = web.strengths()?;
                let least = strengths.against(*push).map(|(_, s)| s).reduce(f64::min);
                let strength = least.ok_or_else(|| {
                    missing("the `web` of a component has no strength for this sense of the force.")
                })?;
                let area = web.thickness * width;
                let stiffness = bar_stiffness(web.count, *modulus, [area, *height], *share)?;
                Ok([stiffness, strength])
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JointGroup {
    rows: Vec<usize>,
    strength: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct JointLoad {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default)]
    pub moment: f64,
    #[serde(default)]
    pub axial: f64,
    /// Shear of the panel over the force of its row, in place of that of the component. It is
    /// 1 − M₂/M₁ with a beam at each side: below zero, the other one turns the panel back.
    #[serde(default, deserialize_with = "optional")]
    pub shear_ratio: Option<f64>,
}

named!(Gusset, Splice, ShearPlate, DoubleAngle, Panel, Joint);

macro_rules! piece {
    ($type:ty, $width:expr, |$own:ident, $options:ident| $check:block) => {
        impl Piece for $type {
            fn id(&self) -> &String {
                self.names().0
            }
            fn actions(&self) -> Vec<&String> {
                self.names().1
            }
            fn width(&self) -> usize {
                let width: fn(&Self) -> usize = $width;
                width(self)
            }
            fn check(&self, $options: &Options) -> EResult<()> {
                let $own = self;
                $check
            }
        }
    };
}

impl Gusset {
    pub fn plate(&self) -> bracing::Gusset {
        bracing::Gusset {
            beam: self.beam,
            column: self.column,
            along_beam: self.along_beam,
            along_column: self.along_column,
        }
    }
}

piece!(Gusset, |_| 24, |own, options| {
    own.plate().uniform_length(own.angle)?;
    let groups = own.beam_group.iter().chain(&own.column_group);
    for id in groups.chain(&own.end_group) {
        options.group(id)?;
    }
    for (name, face) in [
        ("beam_face", &own.beam_face),
        ("column_face", &own.column_face),
    ] {
        if let Some(Object(face)) = face {
            face.section().map_err(within(name.into()))?;
        }
    }
    for (name, web) in [("beam_web", &own.beam_web), ("column_web", &own.column_web)] {
        if let Some(Object(web)) = web {
            web.check().map_err(within(name.into()))?;
            if web.bearing <= 0.0 {
                return Err(missing(format!(
                    "`{name}` needs a `bearing` length: that of the joint."
                )));
            }
        }
    }
    Ok(())
});

impl Splice {
    pub fn section(&self) -> EResult<Flanged> {
        let Object(p) = &self.section;
        Flanged::plates(p.depth, p.widths, p.flanges, p.web)
    }
    /// Inertia of each flange about the web, m⁴.
    pub fn inertias(&self) -> [f64; 2] {
        let Object(p) = &self.section;
        [0, 1].map(|i| p.flanges[i] * p.widths[i] * p.widths[i] * p.widths[i] / 12.0)
    }

    pub fn half_width(&self, flange: usize) -> f64 {
        self.section.0.widths[flange] / 2.0
    }

    /// Forces of an action that cross the joint in the plane of the web, and those of the
    /// plates, which are less if the ends touch.
    pub fn forces(&self, action: &SpliceLoad) -> EResult<(splice::Splice, Spliced)> {
        let load = AcrossWeb {
            shear: action.lateral_shear,
            moment: action.lateral_moment,
            torsion: action.torsion,
        };
        if load != AcrossWeb::default() && !self.lateral {
            return Err(missing(
                "`lateral_shear`, `lateral_moment`, and `torsion` need `lateral`: true, so that the flanges take them.",
            ));
        }
        let section = self.section()?;
        let across = section.share_across(self.inertias(), &load)?;
        let end = EndForces {
            axial: action.axial,
            shear: action.shear,
            moment: action.moment,
        };
        let rule = match self.sharing {
            ShareRule::Elastic => Sharing::Elastic,
            ShareRule::Flanges => Sharing::Flanges,
        };
        // The group has its own place, so the action stays at the joint.
        let whole = splice::splice(&section, &end, rule, 0.0)?;
        let plates = match &self.contact {
            Some(Object(contact)) => whole.in_contact(contact.share)?,
            None => whole,
        };
        Ok((whole, Spliced { plates, across }))
    }
}

impl MemberEnd {
    pub fn forces(&self) -> EndForces {
        EndForces {
            axial: self.axial,
            shear: self.shear,
            moment: self.moment,
        }
    }
}

piece!(Splice, |_| 8, |own, options| {
    own.section()?;
    if own.flange_strengths.iter().flatten().any(|s| *s <= 0.0) {
        return Err(invalid("`flange_strengths` must be strictly positive."));
    }
    if let Some(id) = &own.web_group {
        options.group(id)?;
    }
    for Object(send) in &own.sends {
        send.check(options, false)?;
    }
    for Object(action) in &own.actions {
        own.forces(action)
            .map_err(within(format!("action {}", action.id)))?;
    }
    let sent = |part| own.sends.iter().any(|s| s.0.part == part);
    let both = sent(SplicePart::Top) && sent(SplicePart::Bottom);
    if own.lateral && own.flange_strengths.is_some() && !both {
        return Err(missing(
            "`flange_strengths` only has the axial force of the flanges: with `lateral`, also send `top` and `bottom` to a section or a group, or leave it out.",
        ));
    }
    if own
        .top_plates
        .iter()
        .chain(&own.bottom_plates)
        .any(|a| *a <= 0.0)
    {
        return Err(invalid(
            "the areas of `top_plates` and `bottom_plates` must be strictly positive.",
        ));
    }
    if let Some(Object(contact)) = &own.contact {
        if contact.stress <= 0.0 || !(0.0..=1.0).contains(&contact.share) {
            return Err(invalid(
                "`contact` needs a positive `stress` and a `share` from 0 to 1.",
            ));
        }
    }
    Ok(())
});

piece!(ShearPlate, |p| 8 * p.sections.len(), |own, options| {
    if own.groups.is_empty() && own.sections.is_empty() && own.through.is_none() {
        return Err(invalid("it needs `groups`, `sections`, or both."));
    }
    if let Some(Object(through)) = &own.through {
        let [near, far] = through.faces;
        if !(far < near && near <= own.hinge[0]) {
            return Err(invalid(
                "the `faces` of `through` go from the near one to the far one, both before the `hinge`.",
            ));
        }
        for id in through.groups.iter().flatten() {
            options.group(id)?;
        }
    }
    for id in &own.groups {
        options.group(id)?;
    }
    for (i, Object(section)) in own.sections.iter().enumerate() {
        let sizes = [
            Some(section.height),
            Some(section.thickness),
            section.normal_stress,
            section.shear_stress,
        ];
        if sizes.iter().flatten().any(|v| *v <= 0.0) {
            return Err(invalid(format!(
                "sections {i}: `height`, `thickness`, `normal_stress`, and `shear_stress` must be strictly positive."
            )));
        }
        if section.normal_stress.is_some() != section.shear_stress.is_some() {
            return Err(missing(format!(
                "sections {i}: `normal_stress` and `shear_stress` go together, because the section has both."
            )));
        }
        combined(&[0.0], section.interaction)?;
        section
            .checked()
            .check()
            .map_err(within(format!("sections {i}")))?;
    }
    Ok(())
});

piece!(DoubleAngle, |_| 16, |own, options| {
    options.group(&own.web_group)?;
    options.group(&own.support_group)?;
    Ok(())
});

impl Panel {
    pub fn panel(&self) -> Doubled {
        let panel = panel::Panel {
            width: self.width,
            height: self.height,
            thickness: self.thickness,
            shear_modulus: self.shear_modulus,
            yield_stress: self.yield_stress,
            corners: self.corner.as_ref().map(|Object(c)| Corner {
                stiffness: c.stiffness,
                moment: c.moment,
            }),
        };
        let doublers = self.doublers.iter().map(|Object(d)| Doubler {
            width: d.width.unwrap_or(self.width),
            thickness: d.thickness,
            shear_modulus: d.shear_modulus.unwrap_or(self.shear_modulus),
            yield_stress: d.yield_stress,
        });
        Doubled {
            panel,
            doublers: doublers.collect(),
        }
    }
}

impl Panel {
    /// Moments of an action with those of `beams`, N·m.
    pub fn moments(&self, options: &Options, action: &BeamMoments) -> EResult<[f64; 2]> {
        let mut moments = action.moments;
        for (side, id) in self.beams.iter().enumerate() {
            moments[side] += hinge_forces(options, id, side, &action.id)?.face_moment;
        }
        Ok(moments)
    }
}

piece!(Panel, |p| 8 * p.doublers.len(), |own, options| {
    if own.beams.len() > 2 {
        return Err(invalid("a panel has up to two `beams`."));
    }
    for Object(action) in &own.actions {
        own.moments(options, action)?;
    }
    for (i, Object(doubler)) in own.doublers.iter().enumerate() {
        for Object(weld) in doubler.side_weld.iter().chain(&doubler.end_weld) {
            weld.flow().map_err(within(format!("doublers {i}")))?;
        }
    }
    own.panel().strength().map(|_| ())
});

fn law(
    [stiffness, strength]: [Option<f64>; 2],
    points: &[[f64; 2]],
    capacity: Option<f64>,
    part: Option<&Object<Part>>,
) -> EResult<Law> {
    if let Some(Object(part)) = part {
        if stiffness.is_some() || strength.is_some() || !points.is_empty() {
            return Err(invalid(
                "a component with `part` takes no `stiffness`, `strength`, or `points`.",
            ));
        }
        let [stiffness, strength] = part.spring(None)?;
        return Law::elastic_plastic(stiffness, strength, capacity);
    }
    match (stiffness, strength, points.is_empty()) {
        (Some(stiffness), Some(strength), true) => {
            Law::elastic_plastic(stiffness, strength, capacity)
        }
        (None, None, false) => Law::points(points, capacity),
        _ => Err(invalid(
            "a component needs `stiffness` and `strength`, or only `points`, or a `part`.",
        )),
    }
}

impl Component {
    fn law(&self) -> EResult<Law> {
        if self.parallel.is_empty() {
            let own = [self.stiffness, self.strength];
            return law(own, &self.points, self.capacity, self.part.as_ref());
        }
        let own = [self.stiffness, self.strength, self.capacity];
        if own.iter().any(Option::is_some) || !self.points.is_empty() || self.part.is_some() {
            return Err(invalid(
                "a component with `parallel` takes no other field: they go in its springs.",
            ));
        }
        let springs = self.parallel.iter();
        let laws = springs.map(|Object(s)| {
            let own = [s.stiffness, s.strength];
            law(own, &s.points, s.capacity, s.part.as_ref())
        });
        Law::parallel(&laws.collect::<EResult<Vec<_>>>()?)
    }

    /// The panel of the column, if it is this one.
    fn panel(&self) -> Option<&Part> {
        let part = self.part.as_ref().map(|Object(p)| p);
        part.filter(|p| matches!(p, Part::Panel { .. }))
    }
}

/// A joint toward one sense, whose panel can also have a beam at the other side.
#[derive(Clone)]
pub(crate) struct Sheared {
    /// The rows; without the panel, if the other beam is the one that turns it.
    pub rows: components::Joint,
    /// What the other beam takes from the rotation of the rows, rad per N·m of this one.
    pub back: f64,
}

impl Sheared {
    /// Rotation of the joint when its rows have turned `rows`, rad.
    pub fn seen(&self, rows: f64, axial: f64) -> EResult<f64> {
        if self.back == 0.0 {
            return Ok(rows);
        }
        Ok(rows - self.back * self.rows.at(rows, axial)?.moment)
    }
}

impl Joint {
    /// Stiffness and strength of the components of each row, if some come from their geometry.
    pub fn components(&self) -> EResult<Option<Vec<Vec<[f64; 2]>>>> {
        let from_part = |c: &Object<Component>| {
            c.0.part.is_some() || c.0.parallel.iter().any(|s| s.0.part.is_some())
        };
        if !self
            .rows
            .iter()
            .any(|r| r.0.components.iter().any(from_part))
        {
            return Ok(None);
        }
        let one = |c: &Object<Component>| c.0.law().map(|l| [l.stiffness(), l.strength()]);
        let rows = self.rows.iter();
        let rows = rows.map(|Object(row)| row.components.iter().map(one).collect());
        rows.collect::<EResult<_>>().map(Some)
    }

    /// The joint for moments that pull the rows above, or below if it is `turned`.
    pub fn joint(&self, turned: bool) -> EResult<components::Joint> {
        self.with_ratio(turned, None)
    }

    /// The same one under `ratio` in place of the `shear_ratio` of its panel. What the other beam
    /// takes back is in proportion to what the whole panel adds to the flexibility at the start,
    /// which is exact with one row in tension.
    pub fn sheared(&self, turned: bool, ratio: Option<f64>) -> EResult<Sheared> {
        let rows = self.with_ratio(turned, ratio)?;
        let mut back = 0.0;
        if let Some(ratio) = ratio.filter(|r| *r < 0.0) {
            let whole = self.with_ratio(turned, Some(1.0))?.initial_stiffness();
            // Without rows for this sense there is nothing to turn.
            if let (Ok(whole), Ok(rest)) = (whole, rows.initial_stiffness()) {
                back = -ratio * (1.0 / whole - 1.0 / rest);
            }
        }
        Ok(Sheared { rows, back })
    }

    /// Whether `shear_ratio` can change with the moments of the beams.
    pub fn takes_ratio(&self) -> EResult<()> {
        let rows = self.rows.iter().map(|Object(r)| &r.components);
        let with = rows.filter(|c| c.iter().any(|c| c.0.panel().is_some()));
        let with: Vec<_> = with.collect();
        let alone = |c: &&Vec<Object<Component>>| c.iter().all(|c| c.0.panel().is_some());
        if with.is_empty() || with.iter().any(alone) {
            return Err(invalid(
                "the joint needs its `panel` as one of the `components` of a row, with another one beside it and outside `parallel`.",
            ));
        }
        Ok(())
    }

    fn with_ratio(&self, turned: bool, ratio: Option<f64>) -> EResult<components::Joint> {
        let rows = self.rows.iter().enumerate().map(|(i, Object(row))| {
            let law = || -> EResult<Law> {
                let mut laws = Vec::with_capacity(row.components.len());
                let mut limit = f64::INFINITY;
                for Object(component) in &row.components {
                    let (Some(ratio), Some(panel)) = (ratio, component.panel()) else {
                        laws.push(component.law()?);
                        continue;
                    };
                    if ratio == 0.0 {
                        continue;
                    }
                    let [stiffness, strength] = panel.spring(Some(ratio.abs()))?;
                    if ratio > 0.0 {
                        let capacity = component.capacity;
                        laws.push(Law::elastic_plastic(stiffness, strength, capacity)?);
                    } else {
                        limit = limit.min(strength);
                    }
                }
                Ok(Law::series(&laws)?.capped(limit))
            };
            let law = law().map_err(within(format!("rows {i}")))?;
            Ok(Row {
                height: if turned { -row.height } else { row.height },
                side: match row.side {
                    RowSide::Tension => Side::Tension,
                    RowSide::Compression => Side::Compression,
                },
                law,
            })
        });
        let groups = self.row_groups.iter().map(|Object(g)| RowGroup {
            rows: g.rows.clone(),
            strength: g.strength,
        });
        let groups: Vec<_> = groups.collect();
        components::Joint::with_groups(rows.collect::<EResult<_>>()?, &groups)
    }
}

piece!(
    Joint,
    |j| j.rows.len() + j.rotations.len(),
    |own, _options| {
        if own.rotations.iter().any(|r| *r < 0.0) {
            return Err(invalid(
                "`rotations` cannot be negative: they follow the moment of each action.",
            ));
        }
        for Object(action) in &own.actions {
            if action.shear_ratio.is_some() {
                let place = format!("action {}: `shear_ratio`", action.id);
                own.takes_ratio().map_err(within(place))?;
            }
        }
        own.joint(false).map(|_| ())
    }
);
