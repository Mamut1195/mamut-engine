#![forbid(unsafe_code)]
//! Python adapter for engine-api and, in `parts`, for the engine crates on their own.
//! Without a numerical implementation.
//!
//! The crate is empty on wasm32 and remains outside default-members.

#[cfg(not(target_arch = "wasm32"))]
mod unwind;

#[cfg(not(target_arch = "wasm32"))]
mod member;
#[cfg(not(target_arch = "wasm32"))]
mod parts;
#[cfg(not(target_arch = "wasm32"))]
mod sections;
#[cfg(not(target_arch = "wasm32"))]
mod shear;
#[cfg(not(target_arch = "wasm32"))]
mod slabs;
#[cfg(not(target_arch = "wasm32"))]
mod struts;
#[cfg(not(target_arch = "wasm32"))]
mod vibration;

#[cfg(not(target_arch = "wasm32"))]
mod python {
    use engine_api::{ApiError, Status};
    use pyo3::exceptions::{PyException, PyTypeError};
    use pyo3::prelude::*;
    use pyo3::types::{PyDict, PyList, PyString};
    use serde_json::{json, Value};
    use std::collections::BTreeMap;
    use std::sync::Arc;

    pyo3::create_exception!(mamut_engine._native, EngineError, PyException);
    pyo3::create_exception!(mamut_engine._native, InvalidInputError, EngineError);
    pyo3::create_exception!(mamut_engine._native, CancelledError, EngineError);
    pyo3::create_exception!(mamut_engine._native, AnalysisError, EngineError);
    pyo3::create_exception!(mamut_engine._native, InternalEngineError, EngineError);

    // Also covers result conversion and callback delivery. PyO3 retains
    // its unwind barrier for the generated module entry code as well.
    pub(super) fn guarded<T>(py: Python<'_>, f: impl FnOnce() -> PyResult<T>) -> PyResult<T> {
        match super::unwind::boundary(f) {
            Ok(result) => result,
            Err(_) => Err(engine_error(
                py,
                InternalEngineError::new_err("Fallo interno del motor"),
                "ENG-E-0012",
                &json!([]),
                "Fallo interno del motor (unwind interceptado)",
            )?),
        }
    }

    fn object(py: Python<'_>, value: &Value) -> PyResult<Py<PyAny>> {
        shared(py, value, &mut BTreeMap::new())
    }

    /// [`object`] with one Python string per distinct key, as `json.loads` does.
    fn shared<'v>(
        py: Python<'_>,
        value: &'v Value,
        keys: &mut BTreeMap<&'v str, Py<PyString>>,
    ) -> PyResult<Py<PyAny>> {
        Ok(match value {
            Value::Null => py.None(),
            Value::Bool(v) => v.into_pyobject(py)?.to_owned().into_any().unbind(),
            Value::String(v) => v.into_pyobject(py)?.into_any().unbind(),
            Value::Number(n) => {
                if let Some(v) = n.as_u64() {
                    v.into_pyobject(py)?.into_any().unbind()
                } else if let Some(v) = n.as_i64() {
                    v.into_pyobject(py)?.into_any().unbind()
                } else if let Some(v) = n.as_f64() {
                    v.into_pyobject(py)?.into_any().unbind()
                } else {
                    return Err(InternalEngineError::new_err("Número JSON no representable"));
                }
            }
            Value::Array(values) => {
                let items = values.iter().map(|v| shared(py, v, keys));
                PyList::new(py, items.collect::<PyResult<Vec<_>>>()?)?
                    .into_any()
                    .unbind()
            }
            Value::Object(values) => {
                let dict = PyDict::new(py);
                for (key, v) in values {
                    let v = shared(py, v, keys)?;
                    let key = keys
                        .entry(key)
                        .or_insert_with(|| PyString::new(py, key).unbind());
                    dict.set_item(&*key, v)?;
                }
                dict.into_any().unbind()
            }
        })
    }

    fn engine_error(
        py: Python<'_>,
        err: PyErr,
        code: &str,
        entities: &Value,
        cause: &str,
    ) -> PyResult<PyErr> {
        let value = err.value(py);
        value.setattr("code", code)?;
        value.setattr("entities", object(py, entities)?)?;
        value.setattr("cause", cause)?;
        Ok(err)
    }

    /// Error of an engine crate used without engine-api.
    pub(super) fn core_error(py: Python<'_>, err: &engine_core::EngineError) -> PyResult<PyErr> {
        let mut found = engine_core::Diagnostic::new(
            err.code,
            engine_core::Severity::Error,
            err.message.clone(),
        );
        found.entities.clone_from(&err.entities);
        let entities = Value::Array(engine_api::Diagnostic::from(found).entities);
        let error = match err.code {
            "ENG-E-0006" | "ENG-E-0007" => AnalysisError::new_err(err.message.clone()),
            _ => InvalidInputError::new_err(err.message.clone()),
        };
        engine_error(py, error, err.code, &entities, &err.message)
    }

    fn api_error(py: Python<'_>, err: ApiError) -> PyResult<PyErr> {
        let code = match &err {
            ApiError::UnsupportedSchema(_) => "ENG-E-0009",
            ApiError::UnknownUnit(_) => "ENG-E-0001",
            ApiError::Cancelled => "API-I-CANCELLED",
            _ => "API-E-INPUT",
        };
        let cause = err.to_string();
        let error = if matches!(err, ApiError::Cancelled) {
            CancelledError::new_err(cause.clone())
        } else {
            InvalidInputError::new_err(cause.clone())
        };
        engine_error(py, error, code, &json!([]), &cause)
    }

    fn parse_output(py: Python<'_>, document: &str) -> PyResult<Value> {
        serde_json::from_str(document)
            .map_err(|err| {
                // Only engine-api output is parsed, never user input.
                InternalEngineError::new_err(err.to_string())
            })
            .or_else(|err| {
                Err(engine_error(
                    py,
                    err,
                    "ENG-E-0012",
                    &json!([]),
                    "Salida JSON interna inválida",
                )?)
            })
    }

    /// Shared atomic token; cancel() can run from another Python thread.
    #[pyclass(frozen, module = "mamut_engine._native")]
    #[derive(Default)]
    struct CancelToken {
        inner: Arc<engine_api::CancelToken>,
    }

    #[pymethods]
    impl CancelToken {
        #[new]
        fn new() -> Self {
            Self::default()
        }

        fn cancel(&self) {
            self.inner.cancel();
        }

        #[getter]
        fn is_cancelled(&self) -> bool {
            self.inner.is_cancelled()
        }
    }

    #[pyfunction]
    fn version(py: Python<'_>) -> PyResult<Py<PyAny>> {
        guarded(py, || object(py, &engine_api::version()))
    }

    #[pyfunction]
    fn capabilities(py: Python<'_>) -> PyResult<Py<PyAny>> {
        guarded(py, || object(py, &engine_api::capabilities()))
    }

    #[pyfunction]
    fn schema(py: Python<'_>, name: &str) -> PyResult<Py<PyAny>> {
        guarded(py, || match engine_api::schema(name) {
            Ok(document) => object(py, &parse_output(py, document)?),
            Err(err) => Err(api_error(py, err)?),
        })
    }

    #[pyfunction]
    fn check_usage(
        py: Python<'_>,
        declaration: &str,
        documents: Vec<String>,
    ) -> PyResult<Py<PyAny>> {
        guarded(py, || {
            let documents: Vec<&str> = documents.iter().map(String::as_str).collect();
            match engine_api::check_usage(declaration, &documents) {
                Ok(report) => object(py, &json!(report)),
                Err(err) => Err(api_error(py, err)?),
            }
        })
    }

    fn language(py: Python<'_>, lang: Option<&str>) -> PyResult<engine_api::Lang> {
        lang.map_or(Ok(engine_api::Lang::En), engine_api::Lang::parse)
            .or_else(|err| Err(api_error(py, err)?))
    }

    #[pyfunction(signature = (code, lang=None))]
    fn explain(py: Python<'_>, code: &str, lang: Option<&str>) -> PyResult<&'static str> {
        guarded(py, || {
            match engine_api::explain_in(code, language(py, lang)?) {
                Ok(text) => Ok(text),
                Err(err) => Err(api_error(py, err)?),
            }
        })
    }

    #[pyfunction]
    fn canonical_json(py: Python<'_>, input_json: &str) -> PyResult<String> {
        guarded(py, || {
            match py.detach(|| engine_api::canonical_json(input_json)) {
                Ok(document) => Ok(document),
                Err(err) => Err(api_error(py, err)?),
            }
        })
    }

    /// mamut-toml/1 to engine-input/1.
    #[pyfunction]
    fn toml_to_json(py: Python<'_>, text: &str) -> PyResult<String> {
        guarded(py, || {
            let done = py.detach(|| engine_toml::toml_to_json(text));
            done.or_else(|failure| Err(toml_error(py, &failure)?))
        })
    }

    /// engine-input/1 to mamut-toml/1.
    #[pyfunction]
    fn json_to_toml(py: Python<'_>, input_json: &str) -> PyResult<String> {
        guarded(py, || {
            let done = py.detach(|| engine_toml::json_to_toml(input_json));
            done.or_else(|failure| Err(toml_error(py, &failure)?))
        })
    }

    fn toml_error(py: Python<'_>, failure: &engine_toml::Failure) -> PyResult<PyErr> {
        let places = [&failure.pointer, &failure.hint];
        let mut cause = failure.cause.to_owned();
        for place in places.into_iter().flatten().filter(|p| !p.is_empty()) {
            cause = format!("{cause} ({place})");
        }
        let error = InvalidInputError::new_err(cause.clone());
        engine_error(py, error, failure.code, &json!([]), &cause)
    }

    #[pyfunction]
    fn input_sha256(py: Python<'_>, input_json: &str) -> PyResult<String> {
        guarded(py, || {
            match py.detach(|| engine_api::input_sha256(input_json)) {
                Ok(digest) => Ok(digest),
                Err(err) => Err(api_error(py, err)?),
            }
        })
    }

    #[pyfunction(signature = (input_json, lang=None))]
    fn validate(py: Python<'_>, input_json: &str, lang: Option<&str>) -> PyResult<Py<PyAny>> {
        guarded(py, || {
            let lang = language(py, lang)?;
            match py.detach(|| engine_api::validate(input_json)) {
                Ok(diagnostics) => object(
                    py,
                    &json!({"diagnostics": engine_api::localize_diagnostics(diagnostics, lang)}),
                ),
                Err(err) => Err(api_error(py, err)?),
            }
        })
    }

    fn outcome(py: Python<'_>, result: engine_api::Outcome) -> PyResult<String> {
        if matches!(result.status, Status::Ok | Status::Warning) {
            return Ok(result.document);
        }
        let document = parse_output(py, &result.document)?;
        let diagnostic = document["diagnostics"]
            .as_array()
            .and_then(|items| items.iter().find(|d| d["severity"] == "error"))
            .cloned()
            .unwrap_or_else(
                || json!({"code": "ENG-E-0012", "entities": [], "cause": "Fallo sin diagnóstico"}),
            );
        let code = diagnostic["code"].as_str().unwrap_or("ENG-E-0012");
        let cause = diagnostic["cause"].as_str().unwrap_or("Fallo del motor");
        let err = match result.status {
            Status::Cancelled => CancelledError::new_err(cause.to_owned()),
            Status::Invalid => InvalidInputError::new_err(cause.to_owned()),
            Status::InternalError => InternalEngineError::new_err(cause.to_owned()),
            _ => AnalysisError::new_err(cause.to_owned()),
        };
        let err = engine_error(py, err, code, &diagnostic["entities"], cause)?;
        err.value(py).setattr("document", result.document)?;
        err.value(py)
            .setattr("diagnostics", object(py, &document["diagnostics"])?)?;
        Err(err)
    }

    /// Runs without the GIL; delivers accumulated progress after leaving the engine.
    /// `into` receives the members of the returned document, already as Python objects.
    #[pyfunction(signature = (input_json, progress=None, cancel=None, lang=None, into=None))]
    fn run(
        py: Python<'_>,
        input_json: &str,
        progress: Option<Py<PyAny>>,
        cancel: Option<PyRef<'_, CancelToken>>,
        lang: Option<&str>,
        into: Option<Bound<'_, PyDict>>,
    ) -> PyResult<String> {
        guarded(py, || {
            let lang = language(py, lang)?;
            if progress
                .as_ref()
                .is_some_and(|callback| !callback.bind(py).is_callable())
            {
                return Err(PyTypeError::new_err("progress debe ser callable o None"));
            }
            let token = cancel.map(|c| Arc::clone(&c.inner)).unwrap_or_default();
            let collect = progress.is_some();
            let ((result, mut value), events) = py.detach(|| {
                let mut events = Vec::new();
                let result = engine_api::run_parsed(input_json, &token, |event| {
                    if collect {
                        events.push(event);
                    }
                });
                (result, events)
            });
            // An engine error takes precedence over callback exceptions.
            let result = outcome(py, result.localized(lang));
            for event in events {
                if let Some(callback) = &progress {
                    if let Err(err) = callback.call1(py, (object(py, &json!(event))?,)) {
                        return match result {
                            Err(engine) => Err(engine),
                            Ok(_) => Err(err),
                        };
                    }
                }
            }
            let document = result?;
            if let Some(into) = into {
                if lang != engine_api::Lang::En {
                    value = parse_output(py, &document)?;
                }
                into.update(object(py, &value)?.bind(py).cast::<PyDict>()?.as_mapping())?;
            }
            Ok(document)
        })
    }

    /// The equations of a model as a matrices/1 dictionary, computed without the GIL.
    #[pyfunction(signature = (input_json, selection, cancel=None, lang=None))]
    fn matrices(
        py: Python<'_>,
        input_json: &str,
        selection: &str,
        cancel: Option<PyRef<'_, CancelToken>>,
        lang: Option<&str>,
    ) -> PyResult<Py<PyAny>> {
        guarded(py, || {
            let lang = language(py, lang)?;
            let token = cancel.map(|c| Arc::clone(&c.inner)).unwrap_or_default();
            let found = py.detach(|| engine_api::matrices(input_json, selection, &token));
            let document = outcome(py, found.localized(lang))?;
            object(py, &parse_output(py, &document)?)
        })
    }

    fn fault_error(py: Python<'_>, fault: engine_api::AnalysisFault) -> PyErr {
        let diagnostic = fault
            .diagnostics
            .iter()
            .find(|item| item.severity == "error")
            .or_else(|| fault.diagnostics.first());
        let code = diagnostic.map(|item| item.code).unwrap_or("ENG-E-0012");
        let cause = diagnostic
            .map(|item| item.cause.clone())
            .unwrap_or_else(|| "Fallo del motor".to_owned());
        let entities = diagnostic
            .map(|item| Value::Array(item.entities.clone()))
            .unwrap_or_else(|| json!([]));
        let err = match fault.status {
            Status::Cancelled => CancelledError::new_err(cause.clone()),
            Status::Invalid => InvalidInputError::new_err(cause.clone()),
            Status::InternalError => InternalEngineError::new_err(cause.clone()),
            _ => AnalysisError::new_err(cause.clone()),
        };
        engine_error(py, err, code, &entities, &cause).unwrap_or_else(|err| err)
    }

    /// Owns one factored linearStatic model. Not sendable: the factor stays on this thread.
    #[pyclass(unsendable, name = "PreparedLinear", module = "mamut_engine._native")]
    struct NativePrepared {
        inner: engine_api::PreparedLinear,
    }

    #[pymethods]
    impl NativePrepared {
        /// Solves again and returns `[{case, nodes: [{id, displacements}]}]`.
        fn displacements(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
            let cases = match self.inner.displacements() {
                Ok(cases) => cases,
                Err(fault) => return Err(fault_error(py, fault)),
            };
            let out = PyList::empty(py);
            for case in cases {
                let nodes = PyList::empty(py);
                for node in case.nodes {
                    let displacements = PyList::empty(py);
                    for value in node.displacements {
                        displacements.append(value)?;
                    }
                    let item = PyDict::new(py);
                    item.set_item("id", node.id)?;
                    item.set_item("displacements", displacements)?;
                    nodes.append(item)?;
                }
                let item = PyDict::new(py);
                item.set_item("case", &case.case)?;
                item.set_item("nodes", nodes)?;
                out.append(item)?;
            }
            Ok(out.into_any().unbind())
        }
    }

    /// Prepares one linearStatic model. Holds the GIL; the repeated solve is the hot path.
    #[pyfunction]
    fn prepare(py: Python<'_>, input_json: &str) -> PyResult<NativePrepared> {
        guarded(py, || {
            match engine_api::PreparedLinear::prepare(input_json, &engine_api::CancelToken::new()) {
                Ok(inner) => Ok(NativePrepared { inner }),
                Err(fault) => Err(fault_error(py, fault)),
            }
        })
    }

    #[pymodule]
    fn _native(module: &Bound<'_, PyModule>) -> PyResult<()> {
        let py = module.py();
        module.add("EngineError", py.get_type::<EngineError>())?;
        module.add("InvalidInputError", py.get_type::<InvalidInputError>())?;
        module.add("CancelledError", py.get_type::<CancelledError>())?;
        module.add("AnalysisError", py.get_type::<AnalysisError>())?;
        module.add("InternalEngineError", py.get_type::<InternalEngineError>())?;
        module.add_class::<CancelToken>()?;
        module.add_function(wrap_pyfunction!(version, module)?)?;
        module.add_function(wrap_pyfunction!(capabilities, module)?)?;
        module.add_function(wrap_pyfunction!(schema, module)?)?;
        module.add_function(wrap_pyfunction!(check_usage, module)?)?;
        module.add_function(wrap_pyfunction!(explain, module)?)?;
        module.add_function(wrap_pyfunction!(canonical_json, module)?)?;
        module.add_function(wrap_pyfunction!(input_sha256, module)?)?;
        module.add_function(wrap_pyfunction!(toml_to_json, module)?)?;
        module.add_function(wrap_pyfunction!(json_to_toml, module)?)?;
        module.add_function(wrap_pyfunction!(validate, module)?)?;
        module.add_function(wrap_pyfunction!(run, module)?)?;
        module.add_function(wrap_pyfunction!(matrices, module)?)?;
        module.add_function(wrap_pyfunction!(prepare, module)?)?;
        module.add_class::<NativePrepared>()?;
        super::parts::register(module)?;
        super::member::register(module)?;
        super::sections::register(module)?;
        super::shear::register(module)?;
        super::slabs::register(module)?;
        super::struts::register(module)?;
        super::vibration::register(module)?;
        Ok(())
    }
}
