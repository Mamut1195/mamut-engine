//! Published contract examples; preserves the codes and warnings of ENG-API-001.
use engine_api::{run, validate, ApiError, CancelToken, Status};
use serde::Deserialize;
use serde_json::Value;
use std::{fs, path::PathBuf};

fn fixtures(category: &str) -> Vec<PathBuf> {
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/input")
        .join(category);
    let mut paths = Vec::new();
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        match path.extension().and_then(|s| s.to_str()) {
            Some("json") => paths.push(path),
            Some("expect") if category == "invalid" => {
                assert!(path.with_extension("json").is_file(), "{path:?}: orphan");
            }
            _ => panic!("Unexpected fixture: {path:?}"),
        }
    }
    paths.sort();
    assert!(!paths.is_empty(), "{category}: missing fixtures");
    paths
}

#[test]
fn valid_fixtures_validate_and_run() {
    for path in fixtures("valid") {
        let input = fs::read_to_string(&path).unwrap();
        let diagnostics = validate(&input).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        // The methods with a geometric stiffness warn of diaphragms here too.
        let known = |code: &str| code == "API-W-DIAPHRAGM-RECOVERY";
        assert!(
            diagnostics.iter().all(|d| known(d.code)),
            "{path:?}: {diagnostics:?}"
        );
        let outcome = run(&input, &CancelToken::new(), |_| {});
        let document: Value = serde_json::from_str(&outcome.document).unwrap();
        let input: Value = serde_json::from_str(&input).unwrap();
        let combinations = input["combinations"].as_array().unwrap().len();
        let combined = combinations > 0;
        let mut expected = Vec::new();
        // #84: a model with diaphragms has its own warning first.
        if input["model"].get("diaphragms").is_some() {
            expected.push("API-W-DIAPHRAGM-RECOVERY");
        }
        // #86: so does a model whose mass comes from its loads.
        if input["analyses"][0]["options"].get("mass_source").is_some() {
            expected.push("API-W-MASS-PROJECTION");
        }
        // #85: supports are published as zero prescribed displacements. Each combination
        // is solved, but ENG-API-001 retains its warning and exit code 1.
        // pDeltaCombinations solves each one, without adding results.
        // A raft on the ground may have no supports.
        let supported = !input["model"]["supports"].as_array().unwrap().is_empty();
        if combined && supported && input["analyses"][0]["method"] == "linearStatic" {
            expected.extend(vec!["API-W-COMBINED-PRESCRIBED"; combinations]);
        }
        let (status, exit_code) = if expected.is_empty() {
            (Status::Ok, 0)
        } else {
            (Status::Warning, 1)
        };
        assert_eq!(outcome.status, status, "{path:?}: {document}");
        assert_eq!(outcome.exit_code(), exit_code, "{path:?}");
        let diagnostics = document["diagnostics"].as_array().unwrap();
        let codes: Vec<_> = diagnostics.iter().map(|d| &d["code"]).collect();
        assert_eq!(codes, expected, "{path:?}: {document}");
        if combined {
            assert_eq!(
                document["combinations"].as_array().unwrap().len(),
                combinations,
                "{path:?}: missing combined results"
            );
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Validation {
    InvalidInput,
    NonFiniteNumber,
    UnknownUnit,
    UnsupportedSchema,
    Diagnostics,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Expected {
    code: String,
    exit_code: i32,
    validation: Validation,
}

#[test]
fn invalid_fixtures_report_expected_code_and_exit() {
    for path in fixtures("invalid") {
        let input = fs::read_to_string(&path).unwrap();
        let expected: Expected =
            serde_json::from_str(&fs::read_to_string(path.with_extension("expect")).unwrap())
                .unwrap();
        match (validate(&input), &expected.validation) {
            (Err(ApiError::InvalidInput(_)), Validation::InvalidInput)
            | (Err(ApiError::NonFiniteNumber(_)), Validation::NonFiniteNumber)
            | (Err(ApiError::UnknownUnit(_)), Validation::UnknownUnit)
            | (Err(ApiError::UnsupportedSchema(_)), Validation::UnsupportedSchema) => {}
            (Ok(diagnostics), Validation::Diagnostics) => {
                assert!(
                    diagnostics
                        .iter()
                        .any(|d| d.code == expected.code && d.severity == "error"),
                    "{path:?}: {diagnostics:?}"
                );
            }
            (actual, kind) => panic!("{path:?}: validate {actual:?}; expected {kind:?}"),
        }
        let outcome = run(&input, &CancelToken::new(), |_| {});
        assert_eq!(outcome.status, Status::Invalid, "{path:?}");
        assert_eq!(outcome.exit_code(), expected.exit_code, "{path:?}");
        let document: Value = serde_json::from_str(&outcome.document).unwrap();
        assert!(
            document["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == expected.code && d["severity"] == "error"),
            "{path:?}: expected {}, received {document}",
            expected.code
        );
    }
}
