// SPDX-License-Identifier: AGPL-3.0-only

//! `matrices`: writes the equations of a model, whole or of one part.
use std::io::{Read, Write};

use engine_api::{Lang, Status};
use mamut_workflow_cli::{ExitCodes, FailureKind};
use serde_json::Value;

use crate::{error, timeout, toml, EngineCli, EventWriter};

impl EngineCli {
    /// Handles `matrices`. Returns `None` for every other command.
    pub(crate) fn matrices(
        &self,
        args: &[String],
        (timeout, lang): (Option<f64>, Lang),
        stdin: &mut impl Read,
        stdout: &mut impl Write,
        stderr: &mut impl Write,
    ) -> Option<u8> {
        let [name, args @ ..] = args else {
            return None;
        };
        if name != "matrices" {
            return None;
        }
        let mut fail = |kind, document: Option<&Value>| {
            error::report_failure_in(kind, "cli", document, lang, &mut EventWriter(&mut *stderr))
        };
        let (source, selection) = match parse(args) {
            Ok(parsed) => parsed,
            Err(kind) => return Some(fail(kind, None)),
        };
        let text = match crate::read_source(source, stdin) {
            Ok(text) => text,
            Err(kind) => return Some(fail(kind, None)),
        };
        let input = match toml::engine_input(source, text) {
            Ok(input) => input,
            Err(failure) => {
                return Some(toml::report(failure, "cli", lang, &mut EventWriter(stderr)))
            }
        };
        let found = self.guarded(timeout, || {
            let found = engine_api::matrices(&input, selection, &self.control.token);
            match crate::failure_kind(found.status) {
                None => Ok((found.status, found.localized(lang).document)),
                // The report localizes the document of a failure.
                Some(kind) => Err((kind, serde_json::from_str(&found.document).ok())),
            }
        });
        let codes = ExitCodes::engine_v1();
        Some(match found {
            Ok((status, document)) => match writeln!(stdout, "{document}") {
                Ok(()) if status == Status::Warning => codes.warning,
                Ok(()) => codes.ok,
                Err(_) => fail(FailureKind::Internal, None),
            },
            Err((kind, document)) => fail(kind, document.as_ref()),
        })
    }

    /// Runs with the signals, the marker file, and the deadline of this invocation.
    fn guarded<T>(
        &self,
        timeout: Option<f64>,
        run: impl FnOnce() -> Result<T, (FailureKind, Option<Value>)>,
    ) -> Result<T, (FailureKind, Option<Value>)> {
        let internal = |_| (FailureKind::Internal, None);
        #[cfg(unix)]
        let _signals = self
            .signals
            .then(|| crate::signals::Signals::start(self.control.token()))
            .transpose()
            .map_err(|_| (FailureKind::Internal, None))?;
        let timer = timeout
            .map(|seconds| timeout::Timer::start(seconds, self.control.clone()))
            .transpose()
            .map_err(internal)?;
        self.control.sync();
        run().map_err(|(kind, document)| {
            let expired = timer.as_ref().is_some_and(timeout::Timer::expired);
            match timeout::resolve::<()>(Err(kind), expired) {
                Err(FailureKind::Timeout) => (FailureKind::Timeout, None),
                _ => (kind, document),
            }
        })
    }
}

/// The path of the model, or `-`, and the selection, which is that of the whole stiffness.
fn parse(args: &[String]) -> Result<(&str, &str), FailureKind> {
    let (mut input, mut selection) = (None, None);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let place = match arg.as_str() {
            "--input" => &mut input,
            "--selection" => &mut selection,
            _ => return Err(FailureKind::Usage),
        };
        let value = rest
            .next()
            .map(String::as_str)
            .filter(|value| !value.is_empty() && (*value == "-" || !value.starts_with('-')));
        if place.replace(value.ok_or(FailureKind::Usage)?).is_some() {
            return Err(FailureKind::Usage);
        }
    }
    Ok((input.ok_or(FailureKind::Usage)?, selection.unwrap_or("{}")))
}
