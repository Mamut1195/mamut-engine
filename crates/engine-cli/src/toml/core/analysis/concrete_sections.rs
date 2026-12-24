// SPDX-License-Identifier: AGPL-3.0-only

//! `concreteSections` and `[concrete_design]`: their fields have the same names and nesting in
//! TOML and JSON.
//!
//! [`OPTIONS`] lists them once for reading, checking, and writing. Ranges, references, and the
//! fields of each `kind` are checked by the engine.

use super::*;

/// What a field holds.
enum Kind {
    Number,
    Integer,
    Flag,
    Text,
    Texts,
    Integers,
    Numbers,
    /// List of lists of numbers.
    Rows,
    /// List of `[a, b]`.
    Pairs,
    /// List of lists of `[a, b]`.
    PairLists,
    Table(&'static [Field]),
    Tables(&'static [Field]),
}
use Kind::{
    Flag, Integer, Integers, Number, Numbers, PairLists, Pairs, Rows, Table, Tables, Text, Texts,
};

struct Field {
    key: &'static str,
    kind: Kind,
    required: bool,
}

const fn need(key: &'static str, kind: Kind) -> Field {
    Field {
        key,
        kind,
        required: true,
    }
}

const fn may(key: &'static str, kind: Kind) -> Field {
    Field {
        key,
        kind,
        required: false,
    }
}

const OPTIONS: &[Field] = &[
    may("concretes", Tables(CONCRETE)),
    may("steels", Tables(STEEL)),
    may("sections", Tables(SECTION)),
    may("trusses", Tables(TRUSS)),
];
const DESIGN: &[Field] = &[
    may("concretes", Tables(CONCRETE)),
    may("steels", Tables(STEEL)),
    may("sections", Tables(SECTION)),
    may(
        "members",
        Tables(&[
            may("members", Integers),
            may("strips", Texts),
            need("section", Text),
            may("range", Numbers),
            may("strength", Texts),
            may("service", Texts),
            may("shear_tension", Flag),
            may("slenderness", Table(SLENDERNESS)),
        ]),
    ),
    may(
        "walls",
        Tables(&[
            need("group", Text),
            may("stories", Texts),
            need("section", Text),
            need("along", Numbers),
            may("origin", Numbers),
            may("strength", Texts),
            may("service", Texts),
            may("shear_tension", Flag),
            may("shear_factor", Number),
            may("slenderness", Table(SLENDERNESS)),
            may("sway", Rows),
        ]),
    ),
    may("trusses", Tables(TRUSS)),
    may(
        "slabs",
        Tables(&[
            need("id", Text),
            need("shells", Integers),
            need("along", Numbers),
            may("across", Numbers),
            may("up", Numbers),
            need("strength", Texts),
            may("sections", Texts),
            may("shear_tension", Flag),
            may("centers", Flag),
            may("service", Texts),
            may(
                "columns",
                Tables(&[
                    need("id", Text),
                    need("node", Integer),
                    may("size", Numbers),
                    may("diameter", Number),
                    may("bands", Numbers),
                    may(
                        "punching",
                        Table(&[
                            need("corners", Text),
                            need("moment_shares", Numbers),
                            may("overhang", Number),
                            may("opening_distance", Number),
                            need(
                                "perimeters",
                                Tables(&[
                                    need("distance", Number),
                                    need("depth", Number),
                                    need("strength", Number),
                                    may(
                                        "reinforcement",
                                        Table(&[
                                            need("area", Number),
                                            need("spacing", Number),
                                            need("strength", Number),
                                            need("strut_cot", Number),
                                        ]),
                                    ),
                                ]),
                            ),
                        ]),
                    ),
                ]),
            ),
        ]),
    ),
    may(
        "deflections",
        Tables(&[
            need("id", Text),
            need("members", Integers),
            need("service", Texts),
            may("reference", Text),
        ]),
    ),
    may(
        "capacity_shears",
        Tables(&[
            need("id", Text),
            need("members", Integers),
            need("axis", Text),
            need("strength", Texts),
        ]),
    ),
    may(
        "joints",
        Tables(&[
            need("node", Integer),
            need("strength", Texts),
            need(
                "directions",
                Tables(&[need("toward", Numbers), may("shear_strength", Number)]),
            ),
        ]),
    ),
];
const TRUSS: &[Field] = &[
    need("id", Text),
    may("strips", Texts),
    may("across", Text),
    may("supports", Texts),
    may("section", Text),
    may(
        "slenderness",
        Table(&[
            need("stiffness", Number),
            may("length_factor", Number),
            may("bow", Number),
        ]),
    ),
    may("strength", Texts),
    may(
        "grid",
        Table(&[
            may("planes", Numbers),
            may("columns", Integer),
            may("size", Numbers),
            may("steel_ratio", Number),
            need("edge", Text),
            need("floor", Text),
            may("web", Text),
        ]),
    ),
    may(
        "concrete",
        Table(&[
            need("thickness", Number),
            need("faces", Numbers),
            need("strut_stress", Number),
            need("node_stress", Number),
        ]),
    ),
    may(
        "ties",
        Tables(&[
            need("id", Text),
            need("stress", Number),
            need("areas", Numbers),
        ]),
    ),
    may(
        "nodes",
        Tables(&[
            need("id", Text),
            need("at", Numbers),
            may("size", Numbers),
            may("stress", Number),
        ]),
    ),
    may(
        "bars",
        Tables(&[
            need("id", Text),
            need("nodes", Texts),
            may("compression", Number),
            may("tension", Number),
            may("strut", Flag),
            may("tie", Text),
        ]),
    ),
    may(
        "loads",
        Tables(&[need("nodes", Texts), may("shear", Texts)]),
    ),
    may(
        "demands",
        Tables(&[
            need("id", Text),
            need(
                "forces",
                Tables(&[need("node", Text), need("force", Numbers)]),
            ),
        ]),
    ),
];
const SLENDERNESS: &[Field] = &[
    need("stiffness", Numbers),
    may("length_factors", Numbers),
    may("bow", Numbers),
];
const CONCRETE: &[Field] = &[
    need("id", Text),
    may("curve", Table(CONCRETE_CURVE)),
    may("hinge_curve", Table(CONCRETE_CURVE)),
    may("service_modulus", Number),
];
const CONCRETE_CURVE: &[Field] = &[
    need("kind", Text),
    may("stress", Number),
    may("depth_ratio", Number),
    may("strength", Number),
    may("peak_strain", Number),
    may("exponent", Number),
    may("points", Pairs),
    may("modulus", Number),
    may("last_strain", Number),
    may(
        "hoops",
        Table(&[
            need("core", Table(CORE)),
            need("spacing", Number),
            need("clear_spacing", Number),
            need("strength", Number),
            need("longitudinal_area", Number),
        ]),
    ),
];
const CORE: &[Field] = &[
    need("kind", Text),
    may("diameter", Number),
    may("area", Number),
    may("width", Number),
    may("height", Number),
    may("area_along_width", Number),
    may("area_along_height", Number),
    may("gaps", Numbers),
];
const LAYOUT: &[Field] = &[
    need("kind", Text),
    may("points", Pairs),
    may("width", Number),
    may("height", Number),
    may("cover", Number),
    may("along_width", Integer),
    may("along_height", Integer),
    may("radius", Number),
    may("count", Integer),
];
const STIRRUPS: &[Field] = &[
    need("area", Number),
    need("legs", Integer),
    need("spacing", Number),
    need("strength", Number),
];
const STEEL: &[Field] = &[
    need("id", Text),
    may("curve", Table(STEEL_CURVE)),
    may("hinge_curve", Table(STEEL_CURVE)),
    may("service_modulus", Number),
];
const STEEL_CURVE: &[Field] = &[
    need("kind", Text),
    may("modulus", Number),
    may("yield_stress", Number),
    may("points", Pairs),
];
const SHAPE: &[Field] = &[
    need("kind", Text),
    may("width", Number),
    may("height", Number),
    may("diameter", Number),
    may("points", Pairs),
    may("holes", PairLists),
];
const DEMAND: &[Field] = &[need("id", Text), need("force", Numbers)];
const SECTION: &[Field] = &[
    need("id", Text),
    need("concrete", Text),
    may("centered", Flag),
    need("shape", Table(SHAPE)),
    may(
        "regions",
        Tables(&[need("concrete", Text), need("shape", Table(SHAPE))]),
    ),
    may(
        "bars",
        Tables(&[
            need("steel", Text),
            may("area", Number),
            may("layout", Table(LAYOUT)),
            may(
                "options",
                Tables(&[need("area", Number), need("layout", Table(LAYOUT))]),
            ),
        ]),
    ),
    may(
        "strength",
        Table(&[
            need("crushing", Number),
            may("uniform", Number),
            may("steel_limit", Number),
            may("factors", Pairs),
            may("compression_cap", Number),
            may("demands", Tables(DEMAND)),
            may(
                "diagrams",
                Tables(&[need("angle", Number), need("points", Integer)]),
            ),
        ]),
    ),
    may(
        "hinge",
        Table(&[
            need("crushing", Number),
            may("uniform", Number),
            may("steel_limit", Number),
            may("factor", Number),
        ]),
    ),
    may(
        "service",
        Table(&[
            may(
                "cracks",
                Table(&[need("spacing", Number), need("stiffening", Number)]),
            ),
            may(
                "bond",
                Table(&[
                    need("depth", Number),
                    need("cover_factor", Number),
                    need("bond_factor", Number),
                    need("tensile_strength", Number),
                    need("modular_ratio", Number),
                    need("mean_tension", Number),
                    may("least_strain", Number),
                ]),
            ),
            may("widest_crack", Number),
            may(
                "curvature",
                Table(&[
                    need("tensile_strength", Number),
                    need("persistence", Number),
                    may("shrinkage", Number),
                ]),
            ),
            may("demands", Tables(DEMAND)),
        ]),
    ),
    may(
        "webs",
        Tables(&[
            need("id", Text),
            need("width", Number),
            need("lever_arm", Number),
            need("concrete", Number),
            need("strut_stress", Number),
            may("strut_cot", Number),
            may("strut_cot_range", Numbers),
            may("stirrups", Table(STIRRUPS)),
            may("stirrup_options", Tables(STIRRUPS)),
            may(
                "torsion",
                Table(&[
                    need("thickness", Number),
                    need("longitudinal_area", Number),
                    need("longitudinal_strength", Number),
                ]),
            ),
            may(
                "demands",
                Tables(&[
                    need("id", Text),
                    need("shear", Number),
                    may("torsion", Number),
                ]),
            ),
        ]),
    ),
    may(
        "shear",
        Table(&[
            may("y", Text),
            may("z", Text),
            may("exponent", Number),
            may(
                "plain",
                Table(&[may("y", Number), may("z", Number), may("torsion", Number)]),
            ),
            may(
                "demands",
                Tables(&[
                    need("id", Text),
                    need("shear", Numbers),
                    may("torsion", Number),
                ]),
            ),
        ]),
    ),
];

/// `[concrete_design]`, beside any analysis of a structure.
pub(in super::super) fn design_from_toml(table: &toml::Table) -> Result<Json, Failure> {
    let pointer = "/concrete_design";
    let design = plain(&Toml::Table(table.clone()), pointer)?;
    check_table(super::super::as_object(&design, pointer)?, DESIGN, pointer)?;
    Ok(design)
}

pub(in super::super) fn write_design(
    out: &mut super::super::Out,
    design: &Json,
) -> Result<(), Failure> {
    let pointer = "/concrete_design";
    let design = super::super::as_object(design, pointer)?;
    check_table(design, DESIGN, pointer)?;
    out.header("[concrete_design]");
    write_table(out, design, DESIGN, "concrete_design")
}

pub(super) fn parse(table: &toml::Table) -> Result<Json, Failure> {
    let mut options = Map::new();
    for (key, value) in table {
        if key != "method" {
            options.insert(key.clone(), plain(value, "/analysis")?);
        }
    }
    check_table(&options, OPTIONS, "/analysis")?;
    Ok(json!({"method": "concreteSections", "options": options}))
}

pub(super) fn check(analysis: &Map<String, Json>) -> Result<(), Failure> {
    super::super::reject_json_keys(analysis, &["method", "options"], "/analyses/0")?;
    let pointer = "/analyses/0/options";
    let options = require_json(analysis, "options", "/analyses/0")?;
    check_table(super::super::as_object(options, pointer)?, OPTIONS, pointer)
}

pub(super) fn write(
    out: &mut super::super::Out,
    analysis: &Map<String, Json>,
) -> Result<(), Failure> {
    let pointer = "/analyses/0/options";
    let options = require_json(analysis, "options", "/analyses/0")?;
    write_table(
        out,
        super::super::as_object(options, pointer)?,
        OPTIONS,
        "analysis",
    )
}

/// The same value in JSON.
fn plain(value: &Toml, pointer: &str) -> Result<Json, Failure> {
    Ok(match value {
        Toml::String(text) => json!(text),
        Toml::Boolean(flag) => json!(flag),
        Toml::Array(items) => {
            let items = items.iter().map(|item| plain(item, pointer));
            Json::Array(items.collect::<Result<_, _>>()?)
        }
        Toml::Table(table) => {
            let fields = table
                .iter()
                .map(|(key, value)| Ok((key.clone(), plain(value, pointer)?)));
            Json::Object(fields.collect::<Result<_, Failure>>()?)
        }
        _ => super::super::json_scalar(super::super::expect_scalar(value, pointer)?)?,
    })
}

fn check_table(table: &Map<String, Json>, fields: &[Field], pointer: &str) -> Result<(), Failure> {
    let keys: Vec<_> = fields.iter().map(|field| field.key).collect();
    super::super::reject_json_keys(table, &keys, pointer)?;
    for field in fields {
        match table.get(field.key) {
            Some(value) => check_value(value, &field.kind, &format!("{pointer}/{}", field.key))?,
            None if field.required => {
                return Err(invalid(pointer, "A required field is missing."));
            }
            None => {}
        }
    }
    Ok(())
}

fn check_value(value: &Json, kind: &Kind, pointer: &str) -> Result<(), Failure> {
    let wrong = || invalid(pointer, "A value has the wrong type.");
    let items = || {
        value
            .as_array()
            .ok_or_else(|| invalid(pointer, "A collection has the wrong shape."))
    };
    match kind {
        Number => super::super::json_f64(value).map(|_| ()),
        Integer => json_int(value, 0, i64::from(u32::MAX), pointer),
        Integers => items()?
            .iter()
            .try_for_each(|item| check_value(item, &Integer, pointer)),
        Texts => items()?
            .iter()
            .try_for_each(|item| check_value(item, &Text, pointer)),
        Flag => value.as_bool().map(|_| ()).ok_or_else(wrong),
        Text => {
            let text = value.as_str().ok_or_else(wrong)?;
            super::super::check_text_len(text, pointer)
        }
        Numbers => json_number_list(value, 0, None, |_| true, pointer),
        Rows => items()?
            .iter()
            .try_for_each(|row| check_value(row, &Numbers, pointer)),
        Pairs => items()?
            .iter()
            .try_for_each(|pair| super::super::json_pair(pair, pointer).map(|_| ())),
        PairLists => items()?
            .iter()
            .try_for_each(|list| check_value(list, &Pairs, pointer)),
        Table(fields) => check_table(super::super::as_object(value, pointer)?, fields, pointer),
        Tables(fields) => {
            for (index, item) in items()?.iter().enumerate() {
                let child = format!("{pointer}/{index}");
                check_table(super::super::as_object(item, &child)?, fields, &child)?;
            }
            Ok(())
        }
    }
}

/// Whether a table has lists of tables, which need a header of their own.
fn deep(fields: &[Field]) -> bool {
    let nested = |field: &Field| matches!(field.kind, Tables(_));
    fields.iter().any(nested)
}

/// Fields of one line first, because a header ends the table that is open.
fn write_table(
    out: &mut super::super::Out,
    table: &Map<String, Json>,
    fields: &[Field],
    path: &str,
) -> Result<(), Failure> {
    let present = || {
        fields
            .iter()
            .filter_map(|field| Some((field, table.get(field.key)?)))
    };
    for (field, value) in present() {
        if let Some(text) = inline(value, &field.kind)? {
            out.entry(field.key, &text);
        }
    }
    for (field, value) in present() {
        let path = format!("{path}.{}", field.key);
        match field.kind {
            Table(fields) if deep(fields) => {
                out.header(&format!("[{path}]"));
                write_table(out, super::super::as_object(value, &path)?, fields, &path)?;
            }
            Tables(fields) => {
                for item in json_items(table, field.key, &path)? {
                    out.header(&format!("[[{path}]]"));
                    write_table(out, super::super::as_object(item, &path)?, fields, &path)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Text of a value that fits in its own line; `None` for one that needs headers.
fn inline(value: &Json, kind: &Kind) -> Result<Option<String>, Failure> {
    Ok(Some(match kind {
        Number => super::super::format_f64(super::super::json_f64(value)?)?,
        Integer | Flag => value.to_string(),
        Text => super::super::quoted(value.as_str().unwrap_or_default()),
        Texts | Integers => {
            let kind = if matches!(kind, Texts) { Text } else { Integer };
            let items = value.as_array().into_iter().flatten();
            let items = items.map(|item| Ok(inline(item, &kind)?.unwrap_or_default()));
            format!(
                "[{}]",
                items.collect::<Result<Vec<_>, Failure>>()?.join(", ")
            )
        }
        Numbers => format_number_list(value)?,
        Rows => {
            let rows = value
                .as_array()
                .into_iter()
                .flatten()
                .map(format_number_list);
            format!("[{}]", rows.collect::<Result<Vec<_>, _>>()?.join(", "))
        }
        Pairs => format_pairs(value)?,
        PairLists => {
            let lists = value.as_array().into_iter().flatten().map(format_pairs);
            format!("[{}]", lists.collect::<Result<Vec<_>, _>>()?.join(", "))
        }
        Table(fields) if !deep(fields) => {
            let mut parts = Vec::new();
            for field in *fields {
                if let Some(value) = value.get(field.key) {
                    if let Some(text) = inline(value, &field.kind)? {
                        parts.push(format!("{} = {text}", field.key));
                    }
                }
            }
            format!("{{ {} }}", parts.join(", "))
        }
        // An empty list has no header to show it.
        Tables(_) if value.as_array().is_some_and(Vec::is_empty) => "[]".to_owned(),
        Table(_) | Tables(_) => return Ok(None),
    }))
}
