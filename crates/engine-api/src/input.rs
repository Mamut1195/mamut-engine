//! Private DTOs: no serde dependency crosses engine-model.
use crate::ApiError;
use engine_contracts::MemberLoad;
use engine_core::{Dim, Dof, MemberId, NodeId};
use engine_model as domain;
use serde::de::{
    self, value::MapAccessDeserializer, DeserializeOwned, MapAccess, SeqAccess, Visitor,
};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;

// Serde accepts positional structs as arrays; the contract requires JSON objects.
pub(crate) struct Object<T>(pub T);

impl<'de, T: DeserializeOwned> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(d)?;
        if !value.is_object() {
            return Err(serde::de::Error::custom("A JSON object is required"));
        }
        serde_json::from_value(value)
            .map(Self)
            .map_err(serde::de::Error::custom)
    }
}

/// Reads an [`Object`] where it is, without copying it first: for the long lists of the model.
/// Not inside an enum with a tag, where serde would also take the number of a variant.
fn direct<'de, T: DeserializeOwned, D: Deserializer<'de>>(d: D) -> Result<Object<T>, D::Error> {
    d.deserialize_any(ObjectVisitor(PhantomData)).map(Object)
}

/// [`direct`] for each object of a list.
fn direct_list<'de, T: DeserializeOwned, D: Deserializer<'de>>(
    d: D,
) -> Result<Vec<Object<T>>, D::Error> {
    struct Item<T>(Object<T>);
    impl<'de, T: DeserializeOwned> Deserialize<'de> for Item<T> {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            direct(d).map(Self)
        }
    }
    let items = Vec::<Item<T>>::deserialize(d)?;
    Ok(items.into_iter().map(|Item(object)| object).collect())
}

struct ObjectVisitor<T>(PhantomData<T>);

impl<T> ObjectVisitor<T> {
    fn refuse<E: de::Error>() -> Result<T, E> {
        Err(E::custom("A JSON object is required"))
    }
}

impl<'de, T: DeserializeOwned> Visitor<'de> for ObjectVisitor<T> {
    type Value = T;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON object")
    }
    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
        T::deserialize(MapAccessDeserializer::new(map))
    }
    fn visit_bool<E: de::Error>(self, _: bool) -> Result<T, E> {
        Self::refuse()
    }
    fn visit_i64<E: de::Error>(self, _: i64) -> Result<T, E> {
        Self::refuse()
    }
    fn visit_u64<E: de::Error>(self, _: u64) -> Result<T, E> {
        Self::refuse()
    }
    fn visit_f64<E: de::Error>(self, _: f64) -> Result<T, E> {
        Self::refuse()
    }
    fn visit_str<E: de::Error>(self, _: &str) -> Result<T, E> {
        Self::refuse()
    }
    fn visit_unit<E: de::Error>(self) -> Result<T, E> {
        Self::refuse()
    }
    fn visit_seq<A: SeqAccess<'de>>(self, _: A) -> Result<T, A::Error> {
        Self::refuse()
    }
}

// Tags are strings only; the external form {"D2": null} is rejected.
macro_rules! string_enum {
    ($name:ident { $($variant:ident => $label:literal),+ $(,)? }) => {
        #[derive(Clone, Copy)]
        pub(crate) enum $name { $($variant),+ }
        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                match <String as serde::Deserialize>::deserialize(d)?.as_str() {
                    $($label => Ok(Self::$variant),)+
                    _ => Err(serde::de::Error::custom(concat!("Invalid tag: ", stringify!($name)))),
                }
            }
        }
    };
}
pub(crate) use string_enum;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    #[serde(rename = "schema")]
    _schema: String,
    #[serde(rename = "units")]
    _units: Units,
    #[serde(deserialize_with = "direct")]
    model: Object<Model>,
    #[serde(deserialize_with = "direct_list")]
    cases: Vec<Object<Case>>,
    combinations: Vec<Object<Combination>>,
    analyses: Vec<Object<Analysis>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    concrete_design: Option<Object<crate::concrete_sections::Options>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    steel_design: Option<Object<crate::steel_design::Options>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    foundations: Option<Object<crate::foundations::Options>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    connection_design: Option<Object<crate::connection_design::Options>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    masonry_design: Option<Object<crate::masonry_design::Options>>,
    #[serde(default)]
    load_envelopes: Vec<Object<crate::load_envelopes::Envelope>>,
    options: Object<Options>,
}

string_enum!(Units { SI => "SI" });
string_enum!(Axes { ZUp => "Z-up" });
string_enum!(Dimension { D2 => "D2", D3 => "D3" });
string_enum!(Component { Ux => "Ux", Uy => "Uy", Uz => "Uz", Rx => "Rx", Ry => "Ry", Rz => "Rz" });

impl Component {
    pub(crate) fn dof(self) -> Dof {
        match self {
            Self::Ux => Dof::Ux,
            Self::Uy => Dof::Uy,
            Self::Uz => Dof::Uz,
            Self::Rx => Dof::Rx,
            Self::Ry => Dof::Ry,
            Self::Rz => Dof::Rz,
        }
    }
}

use crate::analysis_input::Analysis;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    #[serde(default)]
    allow_experimental: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    #[serde(rename = "axes")]
    _axes: Axes,
    #[serde(deserialize_with = "direct_list")]
    nodes: Vec<Object<Node>>,
    #[serde(deserialize_with = "direct_list")]
    members: Vec<Object<Member>>,
    sections: Vec<Object<Section>>,
    laws: Vec<Object<Law>>,
    supports: Vec<Object<Support>>,
    masses: Vec<Object<Mass>>,
    #[serde(default)]
    prescribed: Vec<Object<Prescribed>>,
    #[serde(default)]
    diaphragms: Vec<Object<Diaphragm>>,
    #[serde(default)]
    rigid_links: Vec<Object<RigidLink>>,
    #[serde(default)]
    edge_moments: Vec<Object<EdgePanel>>,
    #[serde(default)]
    springs: Vec<Object<crate::extensions::Spring>>,
    #[serde(default)]
    base_springs: Vec<Object<crate::soil_structure::BaseSprings>>,
    #[serde(default)]
    shells: Vec<Object<crate::shells::Input>>,
    #[serde(default)]
    shell_beds: Vec<Object<crate::shell_beds::Bed>>,
    #[serde(default)]
    member_beds: Vec<Object<crate::member_beds::Bed>>,
    #[serde(default)]
    shell_materials: Vec<Object<crate::shell_sections::Material>>,
    #[serde(default)]
    shell_sections: Vec<Object<crate::shell_sections::Section>>,
    #[serde(default)]
    hinges: Vec<Object<crate::hinges::Input>>,
    #[serde(default)]
    isolators: Vec<Object<crate::isolators::Input>>,
    #[serde(default)]
    stories: Vec<Object<crate::stories::Story>>,
    #[serde(default)]
    groups: Vec<Object<crate::stories::Group>>,
    #[serde(default)]
    strips: Vec<Object<crate::strips::Strip>>,
    #[serde(default)]
    struts: Vec<Object<crate::struts::Strut>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    id: u32,
    dim: Dimension,
    coordinates: [f64; 3],
    dofs: Vec<Component>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Member {
    id: u32,
    nodes: [u32; 2],
    section: String,
    law: String,
    #[serde(default)]
    element: String,
    #[serde(default, deserialize_with = "orientation")]
    orientation: Option<[f64; 3]>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    release_i: Option<crate::extensions::Release>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    release_j: Option<crate::extensions::Release>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    winkler: Option<Object<crate::extensions::Winkler>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    spring_i: Option<Object<crate::extensions::EndSprings>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    spring_j: Option<Object<crate::extensions::EndSprings>>,
    #[serde(default)]
    offset_i: [f64; 3],
    #[serde(default)]
    offset_j: [f64; 3],
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    hinge_i: Option<String>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    hinge_j: Option<String>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    load_point: Option<[f64; 2]>,
}

// Absence is allowed; explicit null is outside the vector schema.
fn orientation<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[f64; 3]>, D::Error> {
    <[f64; 3]>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Parameter {
    name: String,
    value: f64,
}

impl Parameter {
    fn domain(self) -> domain::Parameter {
        domain::Parameter {
            name: self.name,
            value: self.value,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Section {
    id: String,
    properties: Vec<Object<Parameter>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    fibers: Option<Object<crate::fibers::Input>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    profile: Option<Object<crate::steel::ShapeInput>>,
}

impl Section {
    /// Adds the values of its profile that `properties` does not have.
    fn expand(&mut self) -> Result<(), ApiError> {
        let Some(Object(shape)) = self.profile.take() else {
            return Ok(());
        };
        let wrong = |why: &str| ApiError::InvalidInput(format!("Section {}: {why}", self.id));
        if self.fibers.is_some() {
            return Err(wrong("it has fibers and a profile: leave one."));
        }
        let values = shape.section_values().map_err(|e| wrong(&e.message))?;
        for (name, value) in values {
            if self.properties.iter().all(|Object(p)| p.name != name) {
                let name = name.into();
                self.properties.push(Object(Parameter { name, value }));
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Law {
    name: String,
    parameters: Vec<Object<Parameter>>,
    #[serde(default, deserialize_with = "crate::extensions::nonempty")]
    kind: String,
    #[serde(default)]
    points: Vec<[f64; 2]>,
    #[serde(default, deserialize_with = "crate::extensions::nonempty")]
    mode: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Support {
    id: String,
    node: u32,
    restrained: Vec<Component>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DofValue {
    dof: Component,
    value: f64,
}

impl DofValue {
    fn domain(self) -> domain::DofValue {
        domain::DofValue {
            dof: self.dof.dof(),
            value: self.value,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Load {
    node: u32,
    #[serde(deserialize_with = "direct_list")]
    values: Vec<Object<DofValue>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    #[serde(deserialize_with = "direct_list")]
    loads: Vec<Object<Load>>,
    #[serde(default, deserialize_with = "direct_list")]
    member_loads: Vec<Object<UniformLoad>>,
    #[serde(default)]
    member_trapezoidal_loads: Vec<Object<TrapezoidalLoad>>,
    #[serde(default)]
    member_point_loads: Vec<Object<PointLoad>>,
    #[serde(default)]
    temperature_loads: Vec<Object<UniformTemperature>>,
    #[serde(default)]
    surface_loads: Vec<Object<crate::shells::SurfaceLoad>>,
    #[serde(default)]
    pressure_loads: Vec<Object<crate::shells::PressureLoad>>,
    #[serde(default)]
    shell_temperatures: Vec<Object<crate::shell_loads::Temperature>>,
    #[serde(default)]
    varying_loads: Vec<Object<crate::shell_loads::Varying>>,
    #[serde(default)]
    edge_loads: Vec<Object<crate::shell_loads::Edge>>,
    #[serde(default)]
    area_loads: Vec<Object<crate::areas::AreaLoad>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    self_weight: Option<[f64; 3]>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    seismic_load: Option<Object<crate::run::seismic::Input>>,
    #[serde(default)]
    prescribed: Vec<Object<Prescribed>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Term {
    case: String,
    factor: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Combination {
    id: String,
    terms: Vec<Object<Term>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mass {
    id: String,
    node: u32,
    #[serde(deserialize_with = "direct_list")]
    values: Vec<Object<DofValue>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UniformLoad {
    member: u32,
    force_per_length: [f64; 3],
    moment_per_length: [f64; 3],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrapezoidalLoad {
    member: u32,
    start: f64,
    end: f64,
    force_per_length_start: [f64; 3],
    force_per_length_end: [f64; 3],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PointLoad {
    member: u32,
    position: f64,
    force: [f64; 3],
    moment: [f64; 3],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UniformTemperature {
    member: u32,
    alpha_per_kelvin: f64,
    delta_t_kelvin: f64,
    #[serde(default)]
    gradient_y_kelvin_per_m: f64,
    #[serde(default)]
    gradient_z_kelvin_per_m: f64,
}

/// One temperature change on a member, constant along its length.
pub(crate) struct TemperatureLoad {
    pub member: MemberId,
    pub alpha_per_kelvin: f64,
    pub delta_t_kelvin: f64,
    /// Change per meter along local y and z.
    pub gradient_kelvin_per_m: [f64; 2],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prescribed {
    node: u32,
    dof: Component,
    value: f64,
}
impl Prescribed {
    fn domain(&self) -> engine_assembly::PrescribedDof {
        engine_assembly::PrescribedDof {
            node: NodeId(self.node),
            dof: self.dof.dof(),
            value: self.value,
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Diaphragm {
    master: u32,
    slaves: Vec<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RigidLink {
    master: u32,
    slaves: Vec<u32>,
    /// Without it, every one that each slave has.
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    dofs: Option<Vec<Component>>,
}

pub(crate) struct Execution {
    pub model: domain::Model,
    pub allow_experimental: bool,
    pub methods: Vec<&'static str>,
    pub analyses: Vec<Analysis>,
    pub elements: Vec<crate::extensions::Beam>,
    pub springs: Vec<crate::extensions::Spring>,
    pub shells: Vec<crate::shells::Input>,
    pub shell_beds: Vec<crate::shell_beds::Bed>,
    pub member_beds: Vec<Object<crate::member_beds::Bed>>,
    pub shell_materials: Vec<crate::shell_sections::Material>,
    pub shell_sections: Vec<crate::shell_sections::Section>,
    pub hinges: Vec<crate::hinges::Input>,
    pub isolators: Vec<crate::isolators::Input>,
    pub stories: crate::stories::Input,
    pub strips: Vec<crate::strips::Strip>,
    /// Pairs of diagonals that work as one.
    pub struts: Vec<crate::struts::Strut>,
    pub surface_loads: Vec<Vec<crate::shells::SurfaceLoad>>,
    pub pressure_loads: Vec<Vec<crate::shells::PressureLoad>>,
    pub shell_loads: Vec<crate::shell_loads::Case>,
    /// By case; [`crate::areas::expand`] already put them in `loads` and in the nodes.
    pub has_area_loads: Vec<bool>,
    pub laws: Vec<crate::extensions::Law>,
    /// By section id.
    pub fibers: BTreeMap<String, crate::fibers::Input>,
    pub loads: Vec<Vec<(engine_core::MemberId, MemberLoad)>>,
    pub temperature: Vec<Vec<TemperatureLoad>>,
    /// Per case, acceleration in m/s² that weighs every member and shell.
    pub self_weight: Vec<Option<[f64; 3]>>,
    /// Per case; [`crate::run::seismic`] turns them into nodal loads.
    pub seismic: Vec<Option<crate::run::seismic::Input>>,
    pub prescribed: Vec<engine_assembly::PrescribedDof>,
    /// Per case, the ones that only it has.
    pub settlements: Vec<Vec<engine_assembly::PrescribedDof>>,
    pub diaphragms: Vec<engine_assembly::RigidDiaphragm>,
    pub rigid_links: Vec<engine_assembly::RigidLink>,
    /// Shells of each panel.
    pub edge_moments: Vec<Vec<u32>>,
    /// Sections and members compared with the results of the analysis.
    pub concrete_design: Option<crate::concrete_sections::Options>,
    pub steel_design: Option<crate::steel_design::Options>,
    /// Footings under the supports, compared with the ground.
    pub foundations: Option<crate::foundations::Options>,
    /// Connections compared with the forces at their nodes.
    pub connection_design: Option<crate::connection_design::Options>,
    /// Masonry compared with the forces of the members, strips, and groups that model it.
    pub masonry_design: Option<crate::masonry_design::Options>,
    /// Envelopes read from the results.
    pub load_envelopes: Vec<Object<crate::load_envelopes::Envelope>>,
}

impl Execution {
    /// Whether the analysis lets the elements yield, crack, or slide.
    pub fn nonlinear(&self) -> bool {
        let analysis = self.analyses.first();
        analysis.is_some_and(crate::analysis_input::Analysis::nonlinear)
    }

    /// Whether the model has any part, case, or combination; some methods need none.
    pub fn has_structure(&self) -> bool {
        let m = &self.model;
        !(m.nodes.is_empty()
            && m.members.is_empty()
            && m.sections.is_empty()
            && m.laws.is_empty()
            && m.supports.is_empty()
            && m.masses.is_empty()
            && m.cases.is_empty()
            && m.combinations.is_empty()
            && self.prescribed.is_empty()
            && self.diaphragms.is_empty()
            && self.rigid_links.is_empty()
            && self.edge_moments.is_empty()
            && self.springs.is_empty()
            && self.shells.is_empty()
            && self.shell_beds.is_empty()
            && self.member_beds.is_empty()
            && self.shell_materials.is_empty()
            && self.shell_sections.is_empty()
            && self.hinges.is_empty()
            && self.isolators.is_empty())
    }

    /// Error of a method that needs no structure when there is one.
    pub fn without_structure(&self, method: &str) -> engine_core::EResult<()> {
        if self.has_structure() {
            return Err(engine_core::EngineError::new(
                "ENG-E-0010",
                format!("{method} requires an empty structural model, cases, and combinations."),
            ));
        }
        Ok(())
    }

    /// Parts of every frame member in the system that the analysis solves.
    pub fn member_parts(&self) -> usize {
        self.analyses.first().map_or(1, Analysis::member_parts)
    }
}

/// Shells that continue one another, whose moments at the corners follow equilibrium.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EdgePanel {
    shells: Vec<u32>,
}

/// One link per slave, with every component that it has unless the input chooses some.
fn rigid_links(
    nodes: &[Object<Node>],
    links: Vec<Object<RigidLink>>,
) -> Vec<engine_assembly::RigidLink> {
    let mut all = Vec::new();
    for Object(link) in links {
        for slave in link.slaves {
            let chosen = || nodes.iter().find(|n| n.0.id == slave).map(|n| &n.0.dofs);
            let dofs = link.dofs.as_ref().or_else(chosen);
            all.push(engine_assembly::RigidLink {
                master: NodeId(link.master),
                slaves: vec![NodeId(slave)],
                dofs: dofs.into_iter().flatten().map(|d| d.dof()).collect(),
            });
        }
    }
    all
}

pub(crate) fn decode(value: Value) -> Result<Execution, ApiError> {
    if let Some(label) = value.get("units").and_then(Value::as_str) {
        if label != "SI" {
            return Err(ApiError::UnknownUnit(
                "Unknown unit system; only \"SI\" is accepted".into(),
            ));
        }
    }
    let Object(mut input): Object<Input> =
        direct(value).map_err(|e: serde_json::Error| ApiError::InvalidInput(e.to_string()))?;
    let Object(mut source) = input.model;
    let mut fibers = BTreeMap::new();
    for Object(section) in &mut source.sections {
        section.expand()?;
        if let Some(Object(found)) = section.fibers.take() {
            fibers.insert(section.id.clone(), found);
        }
    }
    for Object(member) in &mut source.members {
        let found = fibers.get(&member.section);
        let fiber = crate::fibers::is(&member.element);
        if fiber != found.is_some() || (fiber && !member.law.is_empty()) {
            return Err(ApiError::InvalidInput(format!(
                "Member {}: {} and {} need a section with fibers and an empty law, and no other element accepts such a section",
                member.id,
                crate::fibers::PLANE,
                crate::fibers::SPACE
            )));
        }
        // The domain model wants one law per member; the section has them all.
        if let Some(law) = found.and_then(|f| f.laws().first().map(|l| l.to_string())) {
            member.law = law;
        }
    }
    let analyses: Vec<_> = input.analyses.into_iter().map(|Object(a)| a).collect();
    let methods = analyses.iter().map(Analysis::method).collect();
    let elements: Vec<_> = source
        .members
        .iter()
        .map(|Object(m)| crate::extensions::Beam {
            kind: m.element.clone(),
            orientation: m.orientation,
            release_i: m.release_i.clone(),
            release_j: m.release_j.clone(),
            winkler: m.winkler.as_ref().map(|Object(w)| w.clone()),
            springs: [&m.spring_i, &m.spring_j].map(|s| {
                let own = s.as_ref().map(|Object(s)| *s);
                own.unwrap_or_default()
            }),
            offsets: [m.offset_i, m.offset_j],
            hinges: [m.hinge_i.clone(), m.hinge_j.clone()],
            load_point: m.load_point,
        })
        .collect();
    let mut loads: Vec<Vec<_>> = input
        .cases
        .iter()
        .map(|Object(c)| {
            let uniform = c.member_loads.iter().map(|Object(l)| {
                let load = MemberLoad::Uniform {
                    force_per_length: l.force_per_length,
                    moment_per_length: l.moment_per_length,
                };
                (MemberId(l.member), load)
            });
            let trapezoidal = c.member_trapezoidal_loads.iter().map(|Object(l)| {
                let load = MemberLoad::Trapezoidal {
                    start: l.start,
                    end: l.end,
                    force_per_length_start: l.force_per_length_start,
                    force_per_length_end: l.force_per_length_end,
                };
                (MemberId(l.member), load)
            });
            let point = c.member_point_loads.iter().map(|Object(l)| {
                let load = MemberLoad::Point {
                    position: l.position,
                    force: l.force,
                    moment: l.moment,
                };
                (MemberId(l.member), load)
            });
            uniform.chain(trapezoidal).chain(point).collect()
        })
        .collect();
    let temperature: Vec<Vec<_>> = input
        .cases
        .iter()
        .map(|Object(c)| {
            c.temperature_loads
                .iter()
                .map(|Object(t)| TemperatureLoad {
                    member: MemberId(t.member),
                    alpha_per_kelvin: t.alpha_per_kelvin,
                    delta_t_kelvin: t.delta_t_kelvin,
                    gradient_kelvin_per_m: [t.gradient_y_kelvin_per_m, t.gradient_z_kelvin_per_m],
                })
                .collect()
        })
        .collect();
    let self_weight = input.cases.iter().map(|Object(c)| c.self_weight).collect();
    let seismic = input
        .cases
        .iter_mut()
        .map(|Object(c)| c.seismic_load.take().map(|Object(load)| load))
        .collect();
    // A spectrum gives the change that the ground motion causes: supports do not settle.
    // With static loads they would, and the method rejects it.
    let still = matches!(analyses.first(), Some(Analysis::Spectrum { options })
        if options.0.combinations.is_empty() && input.combinations.is_empty());
    let prescribed = source
        .prescribed
        .into_iter()
        .map(|Object(p)| engine_assembly::PrescribedDof {
            value: if still { 0.0 } else { p.value },
            ..p.domain()
        })
        .collect();
    let settlements = input
        .cases
        .iter()
        .map(|Object(c)| c.prescribed.iter().map(|Object(p)| p.domain()).collect())
        .collect();
    let diaphragms = source
        .diaphragms
        .into_iter()
        .map(|Object(d)| engine_assembly::RigidDiaphragm {
            master: NodeId(d.master),
            slaves: d.slaves.into_iter().map(NodeId).collect(),
        })
        .collect();
    let rigid_links = rigid_links(&source.nodes, source.rigid_links);
    let edge_moments = source
        .edge_moments
        .into_iter()
        .map(|Object(p)| p.shells)
        .collect();
    let laws = source
        .laws
        .iter()
        .map(|Object(l)| crate::extensions::Law {
            name: l.name.clone(),
            kind: l.kind.clone(),
            parameters: l
                .parameters
                .iter()
                .map(|Object(p)| (p.name.clone(), p.value))
                .collect(),
            points: l.points.clone(),
            mode: l.mode.clone(),
        })
        .collect();
    let mut springs: Vec<_> = source.springs.into_iter().map(|Object(s)| s).collect();
    for Object(base) in &source.base_springs {
        let six = base.springs();
        springs.extend(six.map_err(|e| ApiError::InvalidInput(e.message))?);
    }
    let shells: Vec<_> = source.shells.into_iter().map(|Object(s)| s).collect();
    let shell_beds = source.shell_beds.into_iter().map(|Object(b)| b).collect();
    let materials = source.shell_materials.into_iter();
    let shell_materials = materials.map(|Object(m)| m).collect();
    let sections = source.shell_sections.into_iter();
    let shell_sections = sections.map(|Object(s)| s).collect();
    let hinges = source.hinges.into_iter().map(|Object(h)| h).collect();
    let isolators = source.isolators.into_iter().map(|Object(i)| i).collect();
    let stories = crate::stories::Input::new(source.stories, source.groups);
    let strips = source.strips.into_iter().map(|Object(s)| s).collect();
    let struts = source.struts.into_iter().map(|Object(s)| s).collect();
    let surface_loads: Vec<Vec<_>> = input
        .cases
        .iter()
        .map(|Object(c)| {
            c.surface_loads
                .iter()
                .map(|Object(load)| load.clone())
                .collect()
        })
        .collect();
    let shell_ids: std::collections::BTreeSet<_> = shells.iter().map(|s| s.id).collect();
    let pressure_loads: Vec<Vec<_>> = input
        .cases
        .iter()
        .map(|Object(c)| c.pressure_loads.iter().map(|Object(l)| l.clone()).collect())
        .collect();
    let area_loads: Vec<Vec<_>> = input
        .cases
        .iter()
        .map(|Object(c)| c.area_loads.iter().map(|Object(l)| l.clone()).collect())
        .collect();
    let shell_loads: Vec<_> = input
        .cases
        .iter()
        .map(|Object(c)| crate::shell_loads::Case {
            temperatures: c
                .shell_temperatures
                .iter()
                .map(|Object(l)| l.clone())
                .collect(),
            varying: c.varying_loads.iter().map(|Object(l)| l.clone()).collect(),
            edges: c.edge_loads.iter().map(|Object(l)| l.clone()).collect(),
        })
        .collect();
    let pressed = pressure_loads.iter().flatten().flat_map(|l| &l.shells);
    let pressed = pressed.chain(shell_loads.iter().flat_map(|c| c.shells()));
    if pressed.clone().count() > crate::limits::MAX_LOADS {
        return Err(crate::limits::exceeded(
            "MAX_LOADS",
            crate::limits::MAX_LOADS,
        ));
    }
    let loaded = surface_loads.iter().flatten().map(|l| &l.shell);
    if let Some(shell) = loaded.chain(pressed).find(|id| !shell_ids.contains(id)) {
        return Err(ApiError::InvalidInput(format!(
            "Load: missing shell {shell}"
        )));
    }
    let mut model = domain::Model::new();
    for Object(n) in source.nodes {
        let dim = match n.dim {
            Dimension::D2 => Dim::D2,
            Dimension::D3 => Dim::D3,
        };
        if dim == Dim::D2 && n.coordinates[2] != 0.0 {
            return Err(ApiError::InvalidInput(format!(
                "Node {}: D2 requires Z = 0",
                n.id
            )));
        }
        model.insert_node(domain::Node {
            id: NodeId(n.id),
            dim,
            coordinates: n.coordinates,
            dofs: n.dofs.into_iter().map(Component::dof).collect(),
        });
    }
    model.members = source
        .members
        .into_iter()
        .map(|Object(m)| domain::Member {
            id: MemberId(m.id),
            nodes: m.nodes.map(NodeId),
            section: m.section,
            law: m.law,
        })
        .collect();
    model.sections = source
        .sections
        .into_iter()
        .map(|Object(s)| domain::Section {
            id: s.id,
            properties: s
                .properties
                .into_iter()
                .map(|Object(p)| p.domain())
                .collect(),
        })
        .collect();
    model.laws = source
        .laws
        .into_iter()
        .map(|Object(l)| domain::Law {
            name: l.name,
            parameters: l
                .parameters
                .into_iter()
                .map(|Object(p)| p.domain())
                .collect(),
        })
        .collect();
    model.supports = source
        .supports
        .into_iter()
        .map(|Object(s)| domain::Support {
            id: s.id,
            node: NodeId(s.node),
            restrained: s.restrained.into_iter().map(Component::dof).collect(),
        })
        .collect();
    model.masses = source
        .masses
        .into_iter()
        .map(|Object(m)| domain::NodalMass {
            id: m.id,
            node: NodeId(m.node),
            values: m.values.into_iter().map(|Object(v)| v.domain()).collect(),
        })
        .collect();
    model.cases = input
        .cases
        .into_iter()
        .map(|Object(c)| domain::LoadCase {
            name: c.name,
            loads: c
                .loads
                .into_iter()
                .map(|Object(l)| domain::NodalLoad {
                    node: NodeId(l.node),
                    values: l.values.into_iter().map(|Object(v)| v.domain()).collect(),
                })
                .collect(),
        })
        .collect();
    model.combinations = input
        .combinations
        .into_iter()
        .map(|Object(c)| domain::Combination {
            id: c.id,
            terms: c
                .terms
                .into_iter()
                .map(|Object(t)| domain::CaseFactor {
                    case: t.case,
                    factor: t.factor,
                })
                .collect(),
        })
        .collect();
    for case_loads in &loads {
        for (id, _) in case_loads {
            if !model.members.iter().any(|m| m.id == *id) {
                return Err(ApiError::InvalidInput(format!(
                    "Load: missing member {}",
                    id.0
                )));
            }
        }
    }
    for case_loads in &temperature {
        for load in case_loads {
            if !model.members.iter().any(|m| m.id == load.member) {
                return Err(ApiError::InvalidInput(format!(
                    "Load: missing member {}",
                    load.member.0
                )));
            }
        }
    }
    crate::areas::expand(&area_loads, &mut model, &elements, &shells, &mut loads)?;
    let mut execution = Execution {
        allow_experimental: input.options.0.allow_experimental,
        model,
        methods,
        analyses,
        elements,
        springs,
        shells,
        shell_beds,
        member_beds: source.member_beds,
        shell_materials,
        shell_sections,
        hinges,
        isolators,
        stories,
        strips,
        struts,
        surface_loads,
        pressure_loads,
        shell_loads,
        has_area_loads: area_loads.iter().map(|l| !l.is_empty()).collect(),
        laws,
        fibers,
        loads,
        temperature,
        self_weight,
        seismic,
        prescribed,
        settlements,
        diaphragms,
        rigid_links,
        edge_moments,
        concrete_design: input.concrete_design.map(|Object(d)| d),
        steel_design: input.steel_design.map(|Object(d)| d),
        foundations: input.foundations.map(|Object(f)| f),
        connection_design: input.connection_design.map(|Object(c)| c),
        masonry_design: input.masonry_design.map(|Object(m)| m),
        load_envelopes: input.load_envelopes,
    };
    let cuts = crate::masonry_design::shared::cuts(&execution);
    execution.strips.extend(cuts);
    Ok(execution)
}
