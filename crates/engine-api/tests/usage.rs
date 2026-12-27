//! `check_usage`: an application against the methods and schemas of the engine.
use engine_api::{check_usage, ApiError, UsageProblem, UsageReport};
use serde_json::{json, Value};

const BEAM: &str = include_str!("../fixtures/input/valid/beam-combination.json");

/// Leaves out every method and block that the features do not use.
fn closed(features: Value) -> Value {
    let mut out = json!({"schema": "engine-usage/1", "app": "a", "features": features});
    let left: Vec<Value> = check_usage(&out.to_string(), &[])
        .unwrap()
        .findings
        .iter()
        .filter(|f| f.kind == UsageProblem::UndecidedArea)
        .map(|f| json!({"path": f.path, "why": "not in this product"}))
        .collect();
    out["not_used"] = json!(left);
    out
}

fn problems(report: &UsageReport) -> Vec<(UsageProblem, &str, &str)> {
    let each = report.findings.iter();
    each.map(|f| {
        let feature = f.feature.as_deref().unwrap_or("");
        (f.kind, feature, f.path.as_deref().unwrap_or(""))
    })
    .collect()
}

fn check(declaration: &Value, documents: &[&str]) -> UsageReport {
    let report = check_usage(&declaration.to_string(), documents).unwrap();
    assert_eq!(report.ok, report.findings.is_empty());
    report
}

#[test]
fn an_application_that_says_everything_has_no_findings() {
    let declaration = closed(json!([
        {"id": "static", "uses": ["method:linearStatic", "results:cases.nodes", "element:frame3d.winkler"]},
        {"id": "warping", "uses": [
            "input:model.sections.profile.kind=i_section", "input:model.members.load_point"]},
        {"id": "mesh", "own": ["src/mesh.ts"], "why": "drawing"}
    ]));
    let report = check(&declaration, &[]);
    assert_eq!(problems(&report), []);
    assert_eq!(
        report.used,
        [
            "method:linearStatic",
            "element:frame3d.winkler",
            "input:model.members",
            "input:model.sections"
        ]
    );
    assert!(report.not_used.contains(&"method:silos".to_owned()));
}

#[test]
fn a_path_that_the_engine_lost_or_gained_is_found() {
    let mut declaration = closed(
        json!([{"id": "a", "uses": ["method:modal", "input:model.members",
            "method:connections", "method:buckling.linear", "method:retainingWalls"]}]),
    );
    declaration["features"] = json!([
        {"id": "a", "uses": ["method:modal", "method:Modal", "input:model.member",
            "input:model.members.element=I", "results:steel_profiles.no_such_field", "law:steel",
            "method:connections.base_plates.method=elastic", "method:buckling.linear.mode_count",
            "method:retainingWalls.base_plates", "method:modal=x"]},
        {"id": "b", "own": ["b.ts"], "missing": ["results:no_such_block", "method:pushover"]}
    ]);
    use UsageProblem::{AlreadyAvailable, UnknownPath};
    assert_eq!(
        problems(&check(&declaration, &[])),
        [
            (UnknownPath, "a", "method:Modal"),
            (UnknownPath, "a", "input:model.member"),
            (UnknownPath, "a", "input:model.members.element=I"),
            (UnknownPath, "a", "results:steel_profiles.no_such_field"),
            (UnknownPath, "a", "law:steel"),
            (UnknownPath, "a", "method:retainingWalls.base_plates"),
            (UnknownPath, "a", "method:modal=x"),
            (AlreadyAvailable, "b", "method:pushover"),
        ]
    );
    // `sections` of one method is not that of another.
    let vague = json!({"schema": "engine-usage/1", "app": "a", "features": [
        {"id": "a", "uses": ["input:analyses.options.sections"]}]});
    let error = check_usage(&vague.to_string(), &[]).unwrap_err();
    assert!(error.to_string().contains("which method"), "{error}");
}

#[test]
fn what_the_engine_adds_must_be_decided() {
    let mut declaration = closed(json!([{"id": "a", "uses": ["method:modal"]}]));
    let left = declaration["not_used"].as_array_mut().unwrap();
    // A whole block leaves out all that is inside; without it, each part is asked for.
    left.retain(|n| !n["path"].as_str().unwrap().starts_with("input:model."));
    assert!(check(&declaration, &[]).findings.len() > 10);
    declaration["not_used"]
        .as_array_mut()
        .unwrap()
        .push(json!({"path": "input:model", "why": "all of it"}));
    assert_eq!(problems(&check(&declaration, &[])), []);
}

#[test]
fn a_document_with_more_than_what_is_declared_is_found() {
    let mut features = vec![
        json!({"id": "a", "uses": ["method:linearStatic", "input:cases.loads",
        "input:cases.name", "input:combinations.id", "input:combinations.terms"]}),
    ];
    let declaration = closed(json!(features));
    let found = check(&declaration, &[BEAM, BEAM]);
    let found = problems(&found);
    assert!(found.iter().all(|f| f.0 == UsageProblem::UndeclaredUse));
    assert!(found.iter().any(|f| f.2 == "input:model.nodes"));
    let uses: Vec<_> = found.iter().map(|f| f.2).collect();
    features.push(json!({"id": "b", "uses": uses}));
    let declaration = closed(json!(features));
    assert_eq!(problems(&check(&declaration, &[BEAM, BEAM])), []);
}

#[test]
fn a_declaration_that_contradicts_itself_or_says_too_little() {
    let mut declaration = closed(json!([{"id": "a", "uses": ["method:modal"]}]));
    declaration["features"] = json!([
        {"id": "a", "uses": ["method:modal", "method:silos"]},
        {"id": "a", "own": ["a.ts"]},
        {"id": "c"}
    ]);
    use UsageProblem::{Contradiction, IncompleteFeature, RepeatedFeature};
    assert_eq!(
        problems(&check(&declaration, &[])),
        [
            (RepeatedFeature, "a", ""),
            (IncompleteFeature, "a", ""),
            (IncompleteFeature, "c", ""),
            (Contradiction, "", "method:silos"),
        ]
    );
    let wrong = |value: Value| check_usage(&value.to_string(), &[]).unwrap_err();
    let one = |uses: &str| json!({"schema": "engine-usage/1", "app": "a", "features": [{"id": "a", "uses": [uses]}]});
    assert!(matches!(wrong(one("modal")), ApiError::InvalidInput(_)));
    let mut other = one("method:modal");
    other["schema"] = json!("engine-usage/2");
    assert!(matches!(wrong(other), ApiError::UnsupportedSchema(_)));
    let mut other = one("method:modal");
    other["extra"] = json!(1);
    assert!(matches!(wrong(other), ApiError::InvalidInput(_)));
}
