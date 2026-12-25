#![forbid(unsafe_code)]
#![deny(missing_docs)]
//! Models written in TOML (`mamut-toml/1`), for every interface of the engine.
//!
//! [`toml_to_json`] gives the `engine-input/1` document that `engine_api::run` takes, and
//! [`json_to_toml`] writes one back. The CLI and the Python package use these same functions.
//! The format is in `docs/formats/mamut-toml-1.md`.
//!
//! ```
//! let model = r#"
//! format = "mamut-toml/1"
//! units = "SI"
//! [options]
//! allow_experimental = true
//! [analysis]
//! method = "soilProfile"
//! depths_m = [0, 5]
//! groundwater_depth_m = { value = 1, provenance = "measured" }
//! water_unit_weight_kn_m3 = { value = 10, provenance = "assumed" }
//! [[analysis.layers]]
//! thickness_m = 5
//! gamma_kn_m3 = { value = 18, provenance = "measured" }
//! gamma_sat_kn_m3 = { value = 20, provenance = "measured" }
//! "#;
//! let json = engine_toml::toml_to_json(model)?;
//! let result = engine_api::run(&json, &engine_api::CancelToken::new(), |_| {});
//! # assert_eq!(result.status, engine_api::Status::Ok, "{}", result.document);
//! # Ok::<(), engine_toml::Failure>(())
//! ```

mod convert;
mod order;

pub use convert::{json_to_toml, json_to_toml_with_idmap, toml_to_json};

/// What is wrong with a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// It cannot be read as TOML or JSON, or it is too long.
    Document,
    /// It breaks a rule of the format.
    Validation,
    /// It has another version of the format.
    Unsupported,
}

/// Whether a document is `mamut-toml/1` and not JSON: it is no JSON object and has a `format` key.
pub fn is_toml(text: &str) -> bool {
    !text.trim_start().starts_with('{')
        && text.lines().any(|line| {
            line.trim_start()
                .strip_prefix("format")
                .is_some_and(|rest| rest.trim_start().starts_with('='))
        })
}

/// Why a document was not converted. `cause` never repeats text of the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// Classification.
    pub kind: FailureKind,
    /// Registered code.
    pub code: &'static str,
    /// JSON pointer to the field, when it is known.
    pub pointer: Option<String>,
    /// What to correct.
    pub cause: &'static str,
    /// Line and column, from 1, when the reader knows them.
    pub hint: Option<String>,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.cause)?;
        for place in [&self.pointer, &self.hint].into_iter().flatten() {
            if !place.is_empty() {
                write!(f, " ({place})")?;
            }
        }
        Ok(())
    }
}

impl std::error::Error for Failure {}

impl Failure {
    /// Format or subset violation, `CLI-E-VALIDATION`.
    pub(crate) fn validation(pointer: Option<String>, cause: &'static str) -> Self {
        Self {
            kind: FailureKind::Validation,
            code: "CLI-E-VALIDATION",
            pointer,
            cause,
            hint: None,
        }
    }

    /// Unreadable or syntactically invalid document, `CLI-E-DOCUMENT`.
    pub fn document(cause: &'static str) -> Self {
        Self {
            kind: FailureKind::Document,
            code: "CLI-E-DOCUMENT",
            pointer: None,
            cause,
            hint: None,
        }
    }

    /// Attach a 1-based position. The diagnostic code stays unchanged.
    /// `None` leaves the hint empty instead of inventing a line.
    pub(crate) fn with_position(mut self, hint: Option<String>) -> Self {
        self.hint = hint;
        self
    }

    /// Unsupported format version, `CLI-E-UNSUPPORTED`.
    pub(crate) fn unsupported(cause: &'static str) -> Self {
        Self {
            kind: FailureKind::Unsupported,
            code: "CLI-E-UNSUPPORTED",
            pointer: Some(String::new()),
            cause,
            hint: None,
        }
    }

    /// Non-finite number on convert or export, `ENG-E-0008`.
    pub(crate) fn nonfinite() -> Self {
        Self {
            kind: FailureKind::Validation,
            code: "ENG-E-0008",
            pointer: None,
            cause: "A number is not finite.",
            hint: None,
        }
    }
}
