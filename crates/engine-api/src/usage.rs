//! Compares what an application says it takes from the engine with what the engine has.
//!
//! The list of what the engine has is its own registries of methods, elements, and laws and its
//! published schemas, so nothing here has to be kept up to date by hand.
use crate::{extensions, json, method_descriptors, run, schema, ApiError};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const DECLARATION: &str = "engine-usage/1";
const REPORT: &str = "usage-report/1";
/// Fields of engine-input/1 that every document has, whatever it calculates.
const COMMON: [&str; 4] = ["schema", "units", "analyses", "options"];

/// What an application takes from the engine, and what it calculates itself.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Declaration {
    schema: String,
    app: String,
    features: Vec<Feature>,
    #[serde(default)]
    not_used: Vec<NotUsed>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Feature {
    id: String,
    #[serde(default)]
    uses: Vec<String>,
    #[serde(default)]
    own: Vec<String>,
    #[serde(default)]
    missing: Vec<String>,
    #[serde(default)]
    why: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NotUsed {
    path: String,
    why: String,
}

/// Kind of disagreement between an application and the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageProblem {
    /// The application uses or leaves out a path that the engine does not have.
    UnknownPath,
    /// The application calculates by itself something that the engine now has.
    AlreadyAvailable,
    /// The engine has something that the application neither uses nor leaves out.
    UndecidedArea,
    /// A document of the application has something that no feature declares.
    UndeclaredUse,
    /// A path is both used and left out.
    Contradiction,
    /// A feature does not say what it uses or calculates, or why.
    IncompleteFeature,
    /// Two features have the same id.
    RepeatedFeature,
}

/// One disagreement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UsageFinding {
    /// Its kind.
    pub kind: UsageProblem,
    /// Id of the feature, if it is about one.
    pub feature: Option<String>,
    /// Path of the engine, if it is about one.
    pub path: Option<String>,
    /// What happens and what to change.
    pub cause: String,
}

/// usage-report/1: what [`check_usage`] found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UsageReport {
    /// Version of this document.
    pub schema: &'static str,
    /// Name of the application.
    pub app: String,
    /// Version of the engine it was compared with.
    pub engine_version: &'static str,
    /// Without findings.
    pub ok: bool,
    /// Methods and blocks of the engine that the application uses.
    pub used: Vec<String>,
    /// Those that it leaves out.
    pub not_used: Vec<String>,
    /// Disagreements, in the order of the declaration.
    pub findings: Vec<UsageFinding>,
}

/// Compares an engine-usage/1 declaration with this engine.
///
/// A path is `method:`, `element:`, or `law:` and a name of [`crate::capabilities`], which in a
/// method can go on with the fields of its options, such as `method:pushover.angle`, or `input:` or
/// `results:` and the names of the fields from the root of that contract, joined by dots, such as
/// `input:model.members.load_point`. Arrays have no name of their own, `*` is any key of a map,
/// and `=value` at the end asks for one of the values of a field.
///
/// `documents` are engine-input/1 documents that the application writes, such as those of its
/// tests: the blocks that they have must be declared.
///
/// # Errors
/// [`ApiError`] if the declaration or a document is not valid JSON, or if the declaration has
/// other fields or a path that starts with something else.
pub fn check_usage(declaration: &str, documents: &[&str]) -> Result<UsageReport, ApiError> {
    let declaration: Declaration = serde_json::from_value(json::parse(declaration)?)
        .map_err(|error| ApiError::InvalidInput(format!("{DECLARATION}: {error}")))?;
    if declaration.schema != DECLARATION {
        return Err(ApiError::UnsupportedSchema(declaration.schema));
    }
    let engine = Engine::new()?;
    let mut findings = Vec::new();
    let mut add = |kind, feature: Option<&str>, path: Option<&str>, cause: String| {
        findings.push(UsageFinding {
            kind,
            feature: feature.map(str::to_owned),
            path: path.map(str::to_owned),
            cause,
        });
    };

    let mut ids: Vec<&str> = Vec::new();
    for feature in &declaration.features {
        let id = feature.id.as_str();
        if ids.contains(&id) {
            let cause = format!("Two features are called {id}: join them.");
            add(UsageProblem::RepeatedFeature, Some(id), None, cause);
        }
        ids.push(id);
        if feature.uses.is_empty() && feature.own.is_empty() {
            let cause = format!("{id} needs `uses`, `own`, or both.");
            add(UsageProblem::IncompleteFeature, Some(id), None, cause);
        }
        if !feature.own.is_empty() && feature.why.trim().is_empty() && feature.missing.is_empty() {
            let cause = format!(
                "{id} calculates by itself: say `why`, or name in `missing` what the engine lacks."
            );
            add(UsageProblem::IncompleteFeature, Some(id), None, cause);
        }
        for path in &feature.uses {
            if !engine.has(path)? {
                let cause = format!("{id} uses {path}, and this engine does not have it.");
                add(UsageProblem::UnknownPath, Some(id), Some(path), cause);
            }
        }
        for path in &feature.missing {
            if engine.has(path)? {
                let cause = format!(
                    "The engine now has {path}: take it from there and delete what {id} calculates."
                );
                add(UsageProblem::AlreadyAvailable, Some(id), Some(path), cause);
            }
        }
    }

    let uses: Vec<&str> = declaration
        .features
        .iter()
        .flat_map(|feature| feature.uses.iter().map(String::as_str))
        .collect();
    for NotUsed { path, why } in &declaration.not_used {
        if why.trim().is_empty() {
            let cause = format!("Say `why` {path} is not used.");
            add(UsageProblem::IncompleteFeature, None, Some(path), cause);
        }
        if !engine.has(path)? {
            let cause = format!("{path} is left out, and this engine does not have it.");
            add(UsageProblem::UnknownPath, None, Some(path), cause);
        }
        if let Some(used) = uses.iter().find(|used| within(used, path)) {
            let cause = format!("{path} is left out, and {used} is used.");
            add(UsageProblem::Contradiction, None, Some(path), cause);
        }
    }

    let (mut used, mut not_used) = (Vec::new(), Vec::new());
    for area in &engine.areas {
        if uses.iter().any(|path| within(path, area)) {
            used.push(area.clone());
        } else if declaration.not_used.iter().any(|n| within(area, &n.path)) {
            not_used.push(area.clone());
        } else {
            let cause = format!(
                "The engine has {area}: use it in a feature, or leave it out in `not_used`."
            );
            add(UsageProblem::UndecidedArea, None, Some(area), cause);
        }
    }

    let mut undeclared: Vec<&str> = Vec::new();
    for document in documents {
        let document = json::parse(document)?;
        for area in &engine.areas {
            if used.contains(area) || undeclared.contains(&area.as_str()) {
                continue;
            }
            if written(&document, area) {
                undeclared.push(area);
                let cause = format!("A document has {area}, and no feature declares it.");
                add(UsageProblem::UndeclaredUse, None, Some(area), cause);
            }
        }
    }

    Ok(UsageReport {
        schema: REPORT,
        app: declaration.app,
        engine_version: env!("CARGO_PKG_VERSION"),
        ok: findings.is_empty(),
        used,
        not_used,
        findings,
    })
}

/// Whether a path is another one or part of it.
fn within(path: &str, whole: &str) -> bool {
    path.strip_prefix(whole)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '=']))
}

/// Whether an engine-input/1 document has an area.
fn written(document: &Value, area: &str) -> bool {
    if let Some(method) = area.strip_prefix("method:") {
        let mut analyses = document["analyses"].as_array().into_iter().flatten();
        return analyses.any(|analysis| analysis["method"] == method);
    }
    let Some(path) = area.strip_prefix("input:") else {
        return false;
    };
    let mut found = vec![document];
    for name in path.split('.') {
        found = found
            .into_iter()
            .flat_map(|value| match value {
                Value::Array(items) => items.iter().collect(),
                other => vec![other],
            })
            .filter_map(|value| value.get(name))
            .collect();
    }
    !found.is_empty()
}

/// What this engine has.
struct Engine {
    input: Value,
    results: Value,
    /// Its methods, elements, and laws, and the first two levels of engine-input/1.
    areas: Vec<String>,
}

impl Engine {
    fn new() -> Result<Self, ApiError> {
        let read = |kind| {
            serde_json::from_str::<Value>(schema(kind)?)
                .map_err(|error| ApiError::InvalidInput(format!("{kind}: {error}")))
        };
        let (input, results) = (read("engine-input/1")?, read("results/1")?);
        let mut areas: Vec<String> = method_descriptors()?
            .iter()
            .filter(|d| d.input_schema == "engine-input/1")
            .map(|d| format!("method:{}", d.workflow.method_id))
            .collect();
        areas.extend(run::element_kinds().iter().map(|e| format!("element:{e}")));
        areas.extend(extensions::law_kinds().iter().map(|l| format!("law:{l}")));
        for block in names(&input, &[&input]) {
            if COMMON.contains(&block) {
                continue;
            }
            let inside = names(&input, &step(&input, &[&input], block));
            if inside.is_empty() {
                areas.push(format!("input:{block}"));
            }
            areas.extend(inside.iter().map(|name| format!("input:{block}.{name}")));
        }
        Ok(Self {
            input,
            results,
            areas,
        })
    }

    fn has(&self, path: &str) -> Result<bool, ApiError> {
        let (root, start, rest) = match path.split_once(':') {
            Some(("element" | "law", _)) => return Ok(self.areas.iter().any(|area| area == path)),
            Some(("method", _)) => {
                // The names of some methods have dots.
                let Some(area) = self.areas.iter().find(|area| within(path, area)) else {
                    return Ok(false);
                };
                let Some(rest) = path[area.len()..].strip_prefix('.') else {
                    return Ok(path == area);
                };
                let analyses = step(&self.input, &[&self.input], "analyses");
                let own = alternatives(&self.input, &analyses)
                    .into_iter()
                    .filter(|a| a["properties"]["method"]["const"] == area["method:".len()..])
                    .collect::<Vec<_>>();
                (&self.input, step(&self.input, &own, "options"), rest)
            }
            // Any method would answer for the others.
            Some(("input", rest)) if within(rest, "analyses.options") => {
                return Err(ApiError::InvalidInput(format!(
                    "{DECLARATION}: {path:?} does not say of which method: write method:NAME and the field."
                )))
            }
            Some(("input", rest)) => (&self.input, vec![&self.input], rest),
            Some(("results", rest)) => (&self.results, vec![&self.results], rest),
            _ => {
                return Err(ApiError::InvalidInput(format!(
                    "{DECLARATION}: {path:?} must start with method:, element:, law:, input:, or results:."
                )))
            }
        };
        let (fields, value) = match rest.split_once('=') {
            Some((fields, value)) => (fields, Some(value)),
            None => (rest, None),
        };
        let mut found = start;
        for name in fields.split('.') {
            found = step(root, &found, name);
        }
        let Some(value) = value else {
            return Ok(!found.is_empty());
        };
        Ok(alternatives(root, &found).iter().any(|schema| {
            let options = schema["enum"].as_array().into_iter().flatten();
            options
                .chain(schema.get("const"))
                .any(|option| option == value)
        }))
    }
}

/// Every schema that some value of these can follow: references, alternatives, and items.
fn alternatives<'a>(root: &'a Value, schemas: &[&'a Value]) -> Vec<&'a Value> {
    let mut out: Vec<&Value> = Vec::new();
    let mut next: Vec<&Value> = schemas.iter().rev().copied().collect();
    while let Some(schema) = next.pop() {
        if !schema.is_object() || out.iter().any(|done| std::ptr::eq(*done, schema)) {
            continue;
        }
        out.push(schema);
        next.extend(
            schema["$ref"]
                .as_str()
                .and_then(|target| root.pointer(target.strip_prefix('#')?)),
        );
        for key in ["allOf", "oneOf", "anyOf", "prefixItems"] {
            next.extend(schema[key].as_array().into_iter().flatten());
        }
        next.extend(
            ["then", "else", "items"]
                .iter()
                .flat_map(|key| schema.get(key)),
        );
    }
    out
}

/// Schemas of a field of these, `*` for any key of a map.
fn step<'a>(root: &'a Value, schemas: &[&'a Value], name: &str) -> Vec<&'a Value> {
    alternatives(root, schemas)
        .into_iter()
        .filter_map(|schema| match name {
            "*" => schema.get("additionalProperties"),
            _ => schema["properties"].get(name),
        })
        .filter(|field| field.is_object())
        .collect()
}

/// Names of the fields of these, without repeating them.
fn names<'a>(root: &'a Value, schemas: &[&'a Value]) -> Vec<&'a str> {
    let mut out: Vec<&str> = Vec::new();
    for schema in alternatives(root, schemas) {
        for (name, field) in schema["properties"].as_object().into_iter().flatten() {
            if field.is_object() && !out.contains(&name.as_str()) {
                out.push(name);
            }
        }
    }
    out
}
