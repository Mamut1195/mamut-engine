// SPDX-License-Identifier: AGPL-3.0-only

//! Map mamut-toml/1 to engine-input/1 and back for the structural core,
//! the load collections, and the analysis branches.
//!
//! U5: `name` is optional on nodes, members and springs. The integer id is
//! required and is never invented. The same name may be reused across those
//! three collections. It does not enter engine JSON. Export writes it back
//! only when an idmap/1 document accompanies the model.
//! U7 stays open: an identifier longer than 256 bytes is rejected.
//! U9 is closed: two exports of one model are the same UTF-8 bytes, with LF,
//! one trailing newline, two-space indentation under each header, and keys in
//! the order of mamut-toml/1 section 6. A value the author wrote is kept.
//! `[defaults]` is not extracted by deleting that value. U10 stays open:
//! `type` is rejected instead of expanded into a DOF list.
//! U11: the root table is nesting level 1. A document error keeps its code
//! and reports a 1-based line and column when the parser span exists.
//! `spring.nonlinear` is accepted only with `nonlinearStatic`.

mod analysis;
mod areas;
mod cases;
mod idmap;
mod json;
mod members;
mod nodes;
mod properties;
mod read;
mod seismic;
mod shells;
mod springs;
mod stories;
mod strips;
#[cfg(test)]
mod tests;
mod write;

use std::collections::{BTreeMap, BTreeSet};

use engine_api::{
    ApiError, MAX_CASES, MAX_COMBINATIONS, MAX_INPUT_BYTES, MAX_LOADS, MAX_MEMBERS, MAX_NODES,
};
use serde_json::{json, Number, Value as Json};
use toml::Value as Toml;

use super::order;
use super::Failure;
use cases::{
    case_name_set, parse_cases, parse_combinations, write_cases, write_combinations, CombinationRec,
};
use idmap::{parse_idmap, take_alias, AliasKind, AliasMap};
use json::{
    as_object, ids_at, json_components, json_dim, json_dofs, json_f64, json_id_list, json_items,
    json_nonnegative, json_pair, json_text_field, json_u32, json_u32_field, json_u32_id, json_vec3,
    reject_json_keys, required_array, sorted_objects,
};
use members::{parse_members, write_members, MemberRec};
use nodes::{
    node_dims, node_id_set, parse_defaults, parse_diaphragms, parse_masses, parse_nodes,
    parse_prescribed, parse_supports, write_diaphragms, write_masses, write_nodes,
    write_prescribed, write_supports, MassRec, NodeRec, SupportRec,
};
use properties::{
    law_records, name_sets, parse_laws, parse_sections, write_laws, write_sections, Named,
};
use read::{
    array_at, as_table, check_text_len, expect_dim, expect_dofs, expect_points, expect_scalar,
    expect_text, expect_u32, expect_vec3, id_list, json_scalar, nonnegative, optional_array,
    optional_table, reject_toml_keys, required_dof, required_scalar, required_text, required_u32,
    scalar_f64, toml_components, Scalar,
};
use springs::{
    is_zero_vec, json_one_dof, optional_json_vec3, optional_vec3, parse_springs, write_springs,
    SpringRec,
};
use write::{
    format_f64, format_id_list, format_points, format_vec3_text, push_key, quoted, quoted_array,
    Out,
};

const MAX_SAFE: i64 = (1_i64 << 53) - 1;

const MAX_ID_BYTES: usize = 256;

const NEST_LIMIT: usize = 64;

const DOFS: [&str; 6] = ["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"];

const ROOT_KEYS: [&str; 36] = [
    "format",
    "units",
    "defaults",
    "nodes",
    "sections",
    "laws",
    "members",
    "supports",
    "masses",
    "springs",
    "shells",
    "shell_beds",
    "member_beds",
    "shell_materials",
    "shell_sections",
    "hinges",
    "isolators",
    "rigid_links",
    "base_springs",
    "edge_moments",
    "struts",
    "prescribed",
    "diaphragms",
    "stories",
    "groups",
    "strips",
    "cases",
    "combinations",
    "analysis",
    "foundations",
    "concrete_design",
    "steel_design",
    "connection_design",
    "masonry_design",
    "load_envelopes",
    "options",
];

/// Convert mamut-toml/1 text into engine-input/1 JSON, including a trailing newline.
pub fn toml_to_json(text: &str) -> Result<String, Failure> {
    ensure_len(text.len())?;
    let table = parse_table(text)?;
    let value = root_from_toml(&table)?;
    Ok(format!("{value}\n"))
}

/// Export an engine-input/1 JSON subset to mamut-toml/1, including a trailing newline.
/// Names are omitted. Pass idmap/1 to [`json_to_toml_with_idmap`] to restore them.
pub fn json_to_toml(text: &str) -> Result<String, Failure> {
    json_to_toml_with_idmap(text, None)
}

/// Export engine JSON to mamut-toml/1. `idmap` restores names when it is idmap/1.
pub fn json_to_toml_with_idmap(text: &str, idmap: Option<&str>) -> Result<String, Failure> {
    ensure_len(text.len())?;
    let value = parse_json(text)?;
    reject_null(&value)?;
    let aliases = match idmap {
        Some(document) => parse_idmap(document)?,
        None => AliasMap::default(),
    };
    export_root(&value, aliases)
}

fn ensure_len(len: usize) -> Result<(), Failure> {
    if len > MAX_INPUT_BYTES {
        Err(Failure::document("The document exceeds the size limit."))
    } else {
        Ok(())
    }
}

fn parse_table(text: &str) -> Result<toml::Table, Failure> {
    match toml::from_str::<toml::Table>(text) {
        Ok(table) => Ok(table),
        Err(error) => {
            // Parser text can quote source tokens. The code stays. The span,
            // when it exists, becomes the 1-based position and nothing else.
            let _message = error.message();
            Err(Failure::document("The TOML document is invalid.")
                .with_position(position_hint(text, error.span())))
        }
    }
}

/// U11. `span` is a byte range. Line and column count Unicode scalar values
/// and start at 1. A missing span, an index past the text, or an index that
/// would split a character does not invent a line.
fn document_position(text: &str, span: Option<std::ops::Range<usize>>) -> Option<(usize, usize)> {
    let start = span?.start;
    if start > text.len() || !text.is_char_boundary(start) {
        return None;
    }
    let prefix = &text[..start];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let after_newline = match prefix.rsplit_once('\n') {
        Some((_, rest)) => rest,
        None => prefix,
    };
    Some((line, after_newline.chars().count() + 1))
}

fn position_hint(text: &str, span: Option<std::ops::Range<usize>>) -> Option<String> {
    document_position(text, span).map(|(line, column)| format!("line {line}, column {column}"))
}

fn parse_json(text: &str) -> Result<Json, Failure> {
    let canonical = match engine_api::canonical_json(text) {
        Ok(canonical) => canonical,
        Err(error) => return Err(classify_json(error)),
    };
    serde_json::from_str(&canonical).map_err(|_| Failure::document("The JSON document is invalid."))
}

fn classify_json(error: ApiError) -> Failure {
    match error {
        ApiError::NonFiniteNumber(_) => Failure::nonfinite(),
        ApiError::InvalidInput(message) if message.contains("Duplicate key") => {
            Failure::validation(None, "An identifier is duplicated.")
        }
        ApiError::InvalidInput(message) if message.contains("safe range") => {
            Failure::validation(None, "An integer is outside the safe range.")
        }
        ApiError::InvalidInput(message) if message.contains("Limit ") => {
            Failure::validation(None, "A schema limit was exceeded.")
        }
        _ => Failure::document("The JSON document is invalid."),
    }
}

fn reject_null(value: &Json) -> Result<(), Failure> {
    match value {
        Json::Null => Err(Failure::validation(
            None,
            "The document contains a null value.",
        )),
        Json::Array(items) => items.iter().try_for_each(reject_null),
        Json::Object(map) => map.values().try_for_each(reject_null),
        Json::Number(number) => {
            if number.as_f64().is_some_and(|value| !value.is_finite()) {
                Err(Failure::nonfinite())
            } else {
                Ok(())
            }
        }
        Json::Bool(_) | Json::String(_) => Ok(()),
    }
}

/// U11: the root table is level 1. Each nested table or array adds one
/// level, and a scalar counts as one level. Depth 64 remains the limit.
fn nesting_table(table: &toml::Table) -> usize {
    1 + table.values().map(nesting_value).max().unwrap_or(0)
}

fn nesting_value(value: &Toml) -> usize {
    match value {
        Toml::Array(items) => 1 + items.iter().map(nesting_value).max().unwrap_or(0),
        Toml::Table(table) => nesting_table(table),
        _ => 1,
    }
}

fn screen(value: &Toml) -> Result<(), Failure> {
    match value {
        Toml::Datetime(_) => Err(Failure::validation(
            None,
            "The document contains a datetime.",
        )),
        Toml::Float(number) if !number.is_finite() => Err(Failure::nonfinite()),
        Toml::Integer(number) if !(-MAX_SAFE..=MAX_SAFE).contains(number) => Err(
            Failure::validation(None, "An integer is outside the safe range."),
        ),
        Toml::Array(items) => items.iter().try_for_each(screen),
        Toml::Table(table) => table.values().try_for_each(screen),
        _ => Ok(()),
    }
}

fn root_from_toml(table: &toml::Table) -> Result<Json, Failure> {
    if nesting_table(table) > NEST_LIMIT {
        return Err(Failure::validation(
            Some(String::new()),
            "The nesting exceeds the depth limit.",
        ));
    }
    screen_root(table)?;
    check_root_keys(table)?;
    require_format(table)?;
    require_units(table)?;
    let written_experimental = allow_experimental(table)?;
    let experimental = written_experimental.unwrap_or(false);
    let defaults = parse_defaults(table)?;
    let nodes = parse_nodes(optional_array(table, "nodes")?, &defaults)?;
    let sections = parse_sections(optional_table(table, "sections")?)?;
    let laws = parse_laws(optional_table(table, "laws")?)?;
    let members = parse_members(optional_array(table, "members")?, &nodes, &sections, &laws)?;
    let supports = parse_supports(optional_array(table, "supports")?, &nodes)?;
    let masses = parse_masses(optional_array(table, "masses")?, &nodes)?;
    // Springs are parsed later, with the law checks of the analysis.
    let mut used: BTreeSet<u64> = members.iter().map(|member| member.id).collect();
    let groups = optional_array(table, "groups")?;
    let strips = optional_array(table, "strips")?;
    if optional_array(table, "shells")?.is_some() || groups.is_some() || strips.is_some() {
        for key in ["springs", "isolators"] {
            let items = optional_array(table, key)?.into_iter().flatten();
            for (index, item) in items.enumerate() {
                let pointer = format!("/{key}/{index}");
                used.insert(required_u32(as_table(item, &pointer)?, "id", &pointer)?);
            }
        }
        let items = optional_array(table, "base_springs")?.into_iter().flatten();
        for (index, item) in items.enumerate() {
            let pointer = format!("/base_springs/{index}");
            let first = required_u32(as_table(item, &pointer)?, "id", &pointer)?;
            used.extend(first..first + 6);
        }
    }
    let shells = shells::parse(
        optional_array(table, "shells")?,
        &nodes,
        &laws,
        used.clone(),
    )?;
    let shell_beds = analysis::lists::SHELL_BEDS.parse(table, "")?;
    let member_beds = analysis::lists::MEMBER_BEDS.parse(table, "")?;
    let shell_materials = analysis::lists::SHELL_MATERIALS.parse(table, "")?;
    let shell_sections = analysis::lists::SHELL_SECTIONS.parse(table, "")?;
    let hinges = analysis::lists::HINGES.parse(table, "")?;
    let isolators = analysis::lists::ISOLATORS.parse(table, "")?;
    let rigid_links = analysis::lists::RIGID_LINKS.parse(table, "")?;
    let base_springs = analysis::lists::BASE_SPRINGS.parse(table, "")?;
    let edge_moments = analysis::lists::EDGE_MOMENTS.parse(table, "")?;
    let struts = analysis::lists::STRUTS.parse(table, "")?;
    let known = stories::Known {
        members: used,
        shells: shells.iter().map(|shell| shell.id).collect(),
    };
    let [stories, groups] = stories::parse(optional_array(table, "stories")?, groups, &known)?;
    let strips = strips::parse(strips, &known)?;
    let springs_empty = match optional_array(table, "springs")? {
        Some(items) => items.is_empty(),
        None => true,
    };
    let prescribed = parse_prescribed(optional_array(table, "prescribed")?, &nodes)?;
    let diaphragms = parse_diaphragms(optional_array(table, "diaphragms")?, &nodes)?;
    let cases = parse_cases(optional_array(table, "cases")?, &nodes, &members, &shells)?;
    let combinations = parse_combinations(optional_table(table, "combinations")?, &cases.names)?;
    let analysis = analysis::from_toml(
        table,
        &cases.names,
        &analysis::BranchContext {
            experimental,
            structural_empty: nodes.is_empty()
                && members.is_empty()
                && sections.is_empty()
                && laws.is_empty()
                && supports.is_empty()
                && masses.is_empty()
                && springs_empty
                && shells.is_empty()
                && shell_beds.is_empty()
                && member_beds.is_empty()
                && shell_materials.is_empty()
                && shell_sections.is_empty()
                && hinges.is_empty()
                && isolators.is_empty()
                && rigid_links.is_empty()
                && base_springs.is_empty()
                && edge_moments.is_empty()
                && struts.is_empty()
                && prescribed.is_empty()
                && diaphragms.is_empty()
                && stories.is_empty()
                && groups.is_empty()
                && strips.is_empty()
                && cases.bodies.is_empty()
                && combinations.is_empty(),
            combinations_empty: combinations.is_empty(),
        },
    )?;
    let law_names = laws.iter().map(|law| law.name.clone()).collect();
    let springs = parse_springs(
        optional_array(table, "springs")?,
        &nodes,
        &members,
        analysis.nonlinear,
        &law_names,
    )?;
    Ok(assemble(ModelParts {
        nodes,
        members,
        sections,
        laws,
        supports,
        masses,
        springs,
        shells,
        shell_beds,
        member_beds,
        shell_materials,
        shell_sections,
        hinges,
        isolators,
        rigid_links,
        base_springs,
        edge_moments,
        struts,
        prescribed,
        diaphragms,
        stories,
        groups,
        strips,
        cases: cases.bodies,
        combinations,
        experimental: written_experimental,
        analysis: analysis.body,
        foundations: match optional_table(table, "foundations")? {
            Some(foundations) => Some(analysis::foundations::from_toml(foundations)?),
            None => None,
        },
        concrete_design: match optional_table(table, "concrete_design")? {
            Some(design) => Some(analysis::concrete_sections::design_from_toml(design)?),
            None => None,
        },
        steel_design: match optional_table(table, "steel_design")? {
            Some(design) => Some(analysis::steel_design::from_toml(design)?),
            None => None,
        },
        connection_design: match optional_table(table, "connection_design")? {
            Some(design) => Some(analysis::steel_design::connections_from_toml(design)?),
            None => None,
        },
        masonry_design: match optional_table(table, "masonry_design")? {
            Some(design) => Some(analysis::steel_design::masonry_from_toml(design)?),
            None => None,
        },
        load_envelopes: analysis::lists::LOAD_ENVELOPES.parse(table, "")?,
    }))
}

fn screen_root(table: &toml::Table) -> Result<(), Failure> {
    table.values().try_for_each(screen)
}

fn check_root_keys(table: &toml::Table) -> Result<(), Failure> {
    for key in table.keys() {
        if !ROOT_KEYS.contains(&key.as_str()) {
            return Err(Failure::validation(
                Some(String::new()),
                "The document contains an unknown key.",
            ));
        }
    }
    Ok(())
}

fn require_format(table: &toml::Table) -> Result<(), Failure> {
    match table.get("format") {
        Some(Toml::String(value)) if value == "mamut-toml/1" => Ok(()),
        Some(Toml::String(_)) => Err(Failure::unsupported("The format version is not supported.")),
        Some(_) => Err(Failure::validation(
            Some(String::new()),
            "The format field has the wrong type.",
        )),
        None => Err(Failure::validation(
            Some(String::new()),
            "The format field is missing.",
        )),
    }
}

fn require_units(table: &toml::Table) -> Result<(), Failure> {
    match table.get("units") {
        Some(Toml::String(value)) if value == "SI" => Ok(()),
        Some(Toml::String(_)) => Err(Failure::validation(
            Some(String::new()),
            "The units field is not SI.",
        )),
        Some(_) => Err(Failure::validation(
            Some(String::new()),
            "The units field has the wrong type.",
        )),
        None => Err(Failure::validation(
            Some(String::new()),
            "The units field is missing.",
        )),
    }
}

/// `None` when the author omitted the key. `Some` keeps a written boolean,
/// including `false`.
fn allow_experimental(table: &toml::Table) -> Result<Option<bool>, Failure> {
    let Some(value) = table.get("options") else {
        return Ok(None);
    };
    let options = as_table(value, "/options")?;
    reject_toml_keys(options, &["allow_experimental"], "/options")?;
    match options.get("allow_experimental") {
        None => Ok(None),
        Some(Toml::Boolean(value)) => Ok(Some(*value)),
        Some(_) => Err(Failure::validation(
            Some("/options".to_string()),
            "A value has the wrong type.",
        )),
    }
}

struct ModelParts {
    nodes: Vec<NodeRec>,
    members: Vec<MemberRec>,
    sections: Vec<Named>,
    laws: Vec<Named>,
    supports: Vec<SupportRec>,
    masses: Vec<MassRec>,
    springs: Vec<SpringRec>,
    shells: Vec<shells::ShellRec>,
    shell_beds: Vec<Json>,
    member_beds: Vec<Json>,
    shell_materials: Vec<Json>,
    shell_sections: Vec<Json>,
    hinges: Vec<Json>,
    isolators: Vec<Json>,
    rigid_links: Vec<Json>,
    base_springs: Vec<Json>,
    edge_moments: Vec<Json>,
    struts: Vec<Json>,
    prescribed: Vec<Json>,
    diaphragms: Vec<Json>,
    stories: Vec<Json>,
    groups: Vec<Json>,
    strips: Vec<Json>,
    cases: Vec<Json>,
    combinations: Vec<CombinationRec>,
    /// Written `allow_experimental`, when the author set the key.
    experimental: Option<bool>,
    analysis: Json,
    foundations: Option<Json>,
    concrete_design: Option<Json>,
    steel_design: Option<Json>,
    connection_design: Option<Json>,
    masonry_design: Option<Json>,
    load_envelopes: Vec<Json>,
}

fn assemble(parts: ModelParts) -> Json {
    let ModelParts {
        nodes,
        members,
        sections,
        laws,
        supports,
        masses,
        springs,
        shells,
        shell_beds,
        member_beds,
        shell_materials,
        shell_sections,
        hinges,
        isolators,
        rigid_links,
        base_springs,
        edge_moments,
        struts,
        prescribed,
        diaphragms,
        stories,
        groups,
        strips,
        cases,
        combinations,
        experimental,
        analysis,
        foundations,
        concrete_design,
        steel_design,
        connection_design,
        masonry_design,
        load_envelopes,
    } = parts;
    let options = match experimental {
        Some(value) => json!({"allow_experimental": value}),
        None => json!({}),
    };
    let mut model = json!({
        "axes": "Z-up",
        "nodes": nodes.into_iter().map(|node| node.body).collect::<Vec<_>>(),
        "members": members.into_iter().map(|member| member.body).collect::<Vec<_>>(),
        "sections": sections.into_iter().map(|section| section.body).collect::<Vec<_>>(),
        "laws": laws.into_iter().map(|law| law.body).collect::<Vec<_>>(),
        "supports": supports.into_iter().map(|support| support.body).collect::<Vec<_>>(),
        "masses": masses.into_iter().map(|mass| mass.body).collect::<Vec<_>>(),
    });
    if !springs.is_empty() {
        model["springs"] = Json::Array(springs.into_iter().map(|spring| spring.body).collect());
    }
    if !shells.is_empty() {
        model["shells"] = Json::Array(shells.into_iter().map(|shell| shell.body).collect());
    }
    if !member_beds.is_empty() {
        model["member_beds"] = Json::Array(member_beds);
    }
    if !shell_beds.is_empty() {
        model["shell_beds"] = Json::Array(shell_beds);
    }
    if !shell_materials.is_empty() {
        model["shell_materials"] = Json::Array(shell_materials);
    }
    if !shell_sections.is_empty() {
        model["shell_sections"] = Json::Array(shell_sections);
    }
    if !hinges.is_empty() {
        model["hinges"] = Json::Array(hinges);
    }
    if !isolators.is_empty() {
        model["isolators"] = Json::Array(isolators);
    }
    if !base_springs.is_empty() {
        model["base_springs"] = Json::Array(base_springs);
    }
    if !rigid_links.is_empty() {
        model["rigid_links"] = Json::Array(rigid_links);
    }
    if !edge_moments.is_empty() {
        model["edge_moments"] = Json::Array(edge_moments);
    }
    if !struts.is_empty() {
        model["struts"] = Json::Array(struts);
    }
    if !prescribed.is_empty() {
        model["prescribed"] = Json::Array(prescribed);
    }
    if !diaphragms.is_empty() {
        model["diaphragms"] = Json::Array(diaphragms);
    }
    if !stories.is_empty() {
        model["stories"] = Json::Array(stories);
    }
    if !groups.is_empty() {
        model["groups"] = Json::Array(groups);
    }
    if !strips.is_empty() {
        model["strips"] = Json::Array(strips);
    }
    let mut document = json!({
        "schema": "engine-input/1",
        "units": "SI",
        "model": model,
        "cases": cases,
        "combinations": combinations.into_iter().map(|combination| combination.body).collect::<Vec<_>>(),
        "analyses": [analysis],
        "options": options,
    });
    if let Some(foundations) = foundations {
        document["foundations"] = foundations;
    }
    if let Some(design) = concrete_design {
        document["concrete_design"] = design;
    }
    if let Some(design) = steel_design {
        document["steel_design"] = design;
    }
    if let Some(design) = connection_design {
        document["connection_design"] = design;
    }
    if let Some(design) = masonry_design {
        document["masonry_design"] = design;
    }
    if !load_envelopes.is_empty() {
        document["load_envelopes"] = Json::Array(load_envelopes);
    }
    document
}

fn export_root(value: &Json, aliases: AliasMap) -> Result<String, Failure> {
    let root = as_object(value, "")?;
    reject_json_keys(
        root,
        &[
            "schema",
            "units",
            "model",
            "cases",
            "combinations",
            "analyses",
            "foundations",
            "concrete_design",
            "steel_design",
            "connection_design",
            "masonry_design",
            "load_envelopes",
            "options",
        ],
        "",
    )?;
    match root.get("schema").and_then(Json::as_str) {
        Some("engine-input/1") => {}
        Some(_) => return Err(Failure::unsupported("The format version is not supported.")),
        None => {
            return Err(Failure::validation(
                Some(String::new()),
                "The format field is missing.",
            ))
        }
    }
    match root.get("units").and_then(Json::as_str) {
        Some("SI") => {}
        Some(_) => {
            return Err(Failure::validation(
                Some(String::new()),
                "The units field is not SI.",
            ))
        }
        None => {
            return Err(Failure::validation(
                Some(String::new()),
                "The units field is missing.",
            ))
        }
    }
    let experimental = json_allow_experimental(root)?;
    let model = match root.get("model") {
        Some(model) => as_object(model, "/model")?,
        None => {
            return Err(Failure::validation(
                Some(String::new()),
                "A required field is missing.",
            ))
        }
    };
    reject_json_keys(
        model,
        &[
            "axes",
            "nodes",
            "members",
            "sections",
            "laws",
            "supports",
            "masses",
            "prescribed",
            "diaphragms",
            "springs",
            "shells",
            "shell_beds",
            "member_beds",
            "shell_materials",
            "shell_sections",
            "hinges",
            "isolators",
            "rigid_links",
            "base_springs",
            "edge_moments",
            "struts",
            "stories",
            "groups",
            "strips",
        ],
        "/model",
    )?;
    match model.get("axes").and_then(Json::as_str) {
        Some("Z-up") => {}
        Some(_) => {
            return Err(Failure::validation(
                Some("/model".to_string()),
                "The axes value is not supported.",
            ))
        }
        None => {
            return Err(Failure::validation(
                Some("/model".to_string()),
                "A required field is missing.",
            ))
        }
    }
    let nodes = required_array(model, "nodes", "/model/nodes")?;
    let members = required_array(model, "members", "/model/members")?;
    let sections = required_array(model, "sections", "/model/sections")?;
    let laws = required_array(model, "laws", "/model/laws")?;
    let supports = required_array(model, "supports", "/model/supports")?;
    let masses = json_items(model, "masses", "/model/masses")?;
    let springs = json_items(model, "springs", "/model/springs")?;
    let shells = json_items(model, "shells", "/model/shells")?;
    let shell_beds = json_items(model, "shell_beds", "/model/shell_beds")?;
    let member_beds = json_items(model, "member_beds", "/model/member_beds")?;
    let shell_materials = json_items(model, "shell_materials", "/model/shell_materials")?;
    let shell_sections = json_items(model, "shell_sections", "/model/shell_sections")?;
    let hinges = json_items(model, "hinges", "/model/hinges")?;
    let isolators = json_items(model, "isolators", "/model/isolators")?;
    let rigid_links = json_items(model, "rigid_links", "/model/rigid_links")?;
    let base_springs = json_items(model, "base_springs", "/model/base_springs")?;
    let edge_moments = json_items(model, "edge_moments", "/model/edge_moments")?;
    let struts = json_items(model, "struts", "/model/struts")?;
    let prescribed = json_items(model, "prescribed", "/model/prescribed")?;
    let diaphragms = json_items(model, "diaphragms", "/model/diaphragms")?;
    let stories = json_items(model, "stories", "/model/stories")?;
    let groups = json_items(model, "groups", "/model/groups")?;
    let strips = json_items(model, "strips", "/model/strips")?;
    let cases = json_items(root, "cases", "/cases")?;
    let combinations = json_items(root, "combinations", "/combinations")?;
    let case_names = case_name_set(cases)?;
    let analysis = analysis::from_json(
        root,
        &case_names,
        &analysis::BranchContext {
            experimental: experimental.unwrap_or(false),
            structural_empty: nodes.is_empty()
                && members.is_empty()
                && sections.is_empty()
                && laws.is_empty()
                && supports.is_empty()
                && masses.is_empty()
                && springs.is_empty()
                && shells.is_empty()
                && shell_beds.is_empty()
                && member_beds.is_empty()
                && shell_materials.is_empty()
                && shell_sections.is_empty()
                && hinges.is_empty()
                && isolators.is_empty()
                && rigid_links.is_empty()
                && base_springs.is_empty()
                && edge_moments.is_empty()
                && struts.is_empty()
                && prescribed.is_empty()
                && diaphragms.is_empty()
                && stories.is_empty()
                && groups.is_empty()
                && strips.is_empty()
                && cases.is_empty()
                && combinations.is_empty(),
            combinations_empty: combinations.is_empty(),
        },
    )?;
    let mut out = Out::new(aliases);
    out.entry("format", "\"mamut-toml/1\"");
    out.entry("units", "\"SI\"");
    write_nodes(&mut out, nodes)?;
    write_sections(&mut out, sections)?;
    write_laws(&mut out, laws)?;
    write_members(&mut out, members, nodes, sections, laws)?;
    write_supports(&mut out, supports, nodes)?;
    write_masses(&mut out, masses, nodes)?;
    write_springs(&mut out, springs, nodes, members, analysis.nonlinear, laws)?;
    let mut used = ids_at(members, "/model/members")?;
    used.extend(ids_at(springs, "/model/springs")?);
    used.extend(ids_at(isolators, "/model/isolators")?);
    let six = ids_at(base_springs, "/model/base_springs")?;
    used.extend(six.into_iter().flat_map(|first| first..first + 6));
    shells::write(&mut out, shells, nodes, laws, used.clone())?;
    analysis::lists::SHELL_BEDS.write(&mut out, shell_beds, "/model")?;
    analysis::lists::MEMBER_BEDS.write(&mut out, member_beds, "/model")?;
    analysis::lists::SHELL_MATERIALS.write(&mut out, shell_materials, "/model")?;
    analysis::lists::SHELL_SECTIONS.write(&mut out, shell_sections, "/model")?;
    analysis::lists::HINGES.write(&mut out, hinges, "/model")?;
    analysis::lists::ISOLATORS.write(&mut out, isolators, "/model")?;
    analysis::lists::RIGID_LINKS.write(&mut out, rigid_links, "/model")?;
    analysis::lists::BASE_SPRINGS.write(&mut out, base_springs, "/model")?;
    analysis::lists::EDGE_MOMENTS.write(&mut out, edge_moments, "/model")?;
    analysis::lists::STRUTS.write(&mut out, struts, "/model")?;
    write_prescribed(&mut out, prescribed, nodes)?;
    write_diaphragms(&mut out, diaphragms, nodes)?;
    let known = stories::Known {
        members: used,
        shells: ids_at(shells, "/model/shells")?,
    };
    stories::write(&mut out, stories, groups, &known)?;
    strips::write(&mut out, strips, &known)?;
    let case_names = write_cases(&mut out, cases, nodes, members, shells)?;
    write_combinations(&mut out, combinations, &case_names)?;
    analysis::write(&mut out, &analysis)?;
    if let Some(foundations) = root.get("foundations") {
        analysis::foundations::write(&mut out, foundations)?;
    }
    if let Some(design) = root.get("concrete_design") {
        analysis::concrete_sections::write_design(&mut out, design)?;
    }
    if let Some(design) = root.get("steel_design") {
        analysis::steel_design::write(&mut out, design)?;
    }
    if let Some(design) = root.get("connection_design") {
        analysis::steel_design::write_connections(&mut out, design)?;
    }
    if let Some(design) = root.get("masonry_design") {
        analysis::steel_design::write_masonry(&mut out, design)?;
    }
    let envelopes = json_items(root, "load_envelopes", "/load_envelopes")?;
    analysis::lists::LOAD_ENVELOPES.write(&mut out, envelopes, "")?;
    if let Some(value) = experimental {
        out.header("[options]");
        out.entry("allow_experimental", if value { "true" } else { "false" });
    }
    Ok(out.finish())
}

/// `None` when the key is absent. A written `false` stays `Some(false)`.
fn json_allow_experimental(root: &serde_json::Map<String, Json>) -> Result<Option<bool>, Failure> {
    let Some(value) = root.get("options") else {
        return Ok(None);
    };
    let options = as_object(value, "/options")?;
    reject_json_keys(options, &["allow_experimental"], "/options")?;
    match options.get("allow_experimental") {
        None => Ok(None),
        Some(Json::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(Failure::validation(
            Some("/options".to_string()),
            "A value has the wrong type.",
        )),
    }
}
