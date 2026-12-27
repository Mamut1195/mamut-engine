// SPDX-License-Identifier: AGPL-3.0-only

//! `usage`: compares the declaration of an application with this engine.
use std::io::Write;
use std::path::Path;

use mamut_workflow_cli::{ExitCodes, FailureKind};

/// The exit code with the report on stdout: 0 without findings, 2 with them.
pub(crate) fn dispatch(
    args: &[String],
    stdout: &mut impl Write,
) -> Option<Result<u8, FailureKind>> {
    let [name, paths @ ..] = args else {
        return None;
    };
    (name == "usage").then(|| compare(paths, stdout))
}

fn compare(paths: &[String], stdout: &mut impl Write) -> Result<u8, FailureKind> {
    let [declaration, documents @ ..] = paths else {
        return Err(FailureKind::Usage);
    };
    if paths.iter().any(|path| path.starts_with('-')) {
        return Err(FailureKind::Usage);
    }
    let read = |path: &String| super::read_engine_path(Some(Path::new(path)));
    let declaration = read(declaration)?;
    let documents = documents.iter().map(read).collect::<Result<Vec<_>, _>>()?;
    let documents: Vec<&str> = documents.iter().map(String::as_str).collect();
    let report = engine_api::check_usage(&declaration, &documents).map_err(super::api_failure)?;
    let text = serde_json::to_string(&report).map_err(|_| FailureKind::Internal)?;
    writeln!(stdout, "{text}").map_err(|_| FailureKind::Internal)?;
    let codes = ExitCodes::engine_v1();
    Ok(if report.ok {
        codes.ok
    } else {
        codes.validation
    })
}
