//! Connections of members: what reaches each of their pieces, and the groups that take it.
use super::forces::Web;
use super::members::{Checked, Distribution, Net, PanelInput, Resisted, Sized};
use super::{invalid, missing, named, one, Object, Options, Piece};
use crate::concrete_sections::within;
use crate::extensions::{nonempty, optional};
use engine_connections::bracing;
use engine_connections::components::{self, Law, Row, RowGroup, Side};
use engine_connections::net::{flanged, Slab};
use engine_connections::panel::{self, Corner};
use engine_connections::shares::{combined, EndForces, Flanged, Sharing};
use engine_core::EResult;
use serde::Deserialize;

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
    #[serde(default)]
    pub actions: Vec<Object<MemberEnd>>,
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
    #[serde(default)]
    pub actions: Vec<Object<BeamMoments>>,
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
    pub fn rule(&self) -> Sharing {
        match self.sharing {
            ShareRule::Elastic => Sharing::Elastic,
            ShareRule::Flanges => Sharing::Flanges,
        }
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
    pub fn panel(&self) -> panel::Panel {
        panel::Panel {
            width: self.width,
            height: self.height,
            thickness: self.thickness,
            shear_modulus: self.shear_modulus,
            yield_stress: self.yield_stress,
            corners: self.corner.as_ref().map(|Object(c)| Corner {
                stiffness: c.stiffness,
                moment: c.moment,
            }),
        }
    }
}

piece!(Panel, |_| 0, |own, _options| {
    own.panel().strength().map(|_| ())
});

fn law(
    [stiffness, strength]: [Option<f64>; 2],
    points: &[[f64; 2]],
    capacity: Option<f64>,
) -> EResult<Law> {
    match (stiffness, strength, points.is_empty()) {
        (Some(stiffness), Some(strength), true) => {
            Law::elastic_plastic(stiffness, strength, capacity)
        }
        (None, None, false) => Law::points(points, capacity),
        _ => Err(invalid(
            "a component needs `stiffness` and `strength`, or only `points`.",
        )),
    }
}

impl Component {
    fn law(&self) -> EResult<Law> {
        if self.parallel.is_empty() {
            return law([self.stiffness, self.strength], &self.points, self.capacity);
        }
        let own = [self.stiffness, self.strength, self.capacity];
        if own.iter().any(Option::is_some) || !self.points.is_empty() {
            return Err(invalid(
                "a component with `parallel` takes no other field: they go in its springs.",
            ));
        }
        let springs = self.parallel.iter();
        let laws = springs.map(|Object(s)| law([s.stiffness, s.strength], &s.points, s.capacity));
        Law::parallel(&laws.collect::<EResult<Vec<_>>>()?)
    }
}

impl Joint {
    /// The joint for moments that pull the rows above, or below if it is `turned`.
    pub fn joint(&self, turned: bool) -> EResult<components::Joint> {
        let rows = self.rows.iter().enumerate().map(|(i, Object(row))| {
            let laws = row.components.iter().map(|c| c.0.law());
            let law = laws
                .collect::<EResult<Vec<_>>>()
                .and_then(|laws| Law::series(&laws))
                .map_err(within(format!("rows {i}")))?;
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
        own.joint(false).map(|_| ())
    }
);
