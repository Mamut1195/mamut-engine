use engine_api::{localize_diagnostic, localize_diagnostics, localize_document, Lang};
use serde_json::{json, Value};

const INVALID: &str = include_str!("../fixtures/input/invalid/missing-reference.json");

#[test]
fn real_diagnostics_translate_their_text_and_preserve_all_data() {
    let english = engine_api::validate(INVALID).unwrap();
    assert!(!english.is_empty());
    assert_eq!(localize_diagnostics(english.clone(), Lang::En), english);
    for lang in [Lang::Es, Lang::Pt] {
        let translated = localize_diagnostics(english.clone(), lang);
        let mut changed = 0;
        for (base, localized) in english.iter().zip(&translated) {
            let key = format!("diagnostic.{}", base.code);
            if engine_api::message(Lang::En, &key) == Some(base.cause.as_str()) {
                assert_eq!(localized.cause, engine_api::message(lang, &key).unwrap());
                changed += 1;
            }
            let mut expected = base.clone();
            expected.cause.clone_from(&localized.cause);
            expected.hint.clone_from(&localized.hint);
            assert_eq!(localized, &expected);
            let mut unknown = base.clone();
            unknown.cause = "Some other text (entity 99)".into();
            let original = unknown.cause.clone();
            localize_diagnostic(&mut unknown, lang);
            assert_eq!(unknown.cause, original);
        }
        assert!(changed > 0);
        let outcome = engine_api::run(INVALID, &engine_api::CancelToken::new(), |_| {});
        let localized = outcome.clone().localized(lang);
        assert_eq!(localized.status, outcome.status);
        let mut expected: Value = serde_json::from_str(&outcome.document).unwrap();
        expected["diagnostics"] = json!(translated);
        assert_eq!(
            localized.document,
            engine_api::canonical_json(&expected.to_string()).unwrap()
        );
        assert_eq!(outcome.clone().localized(Lang::En), outcome);
        let report = json!({"schema":"validate-report/1","diagnostics":english});
        let mut expected = report.clone();
        expected["diagnostics"] = json!(localize_diagnostics(english.clone(), lang));
        assert_eq!(
            localize_document(&report.to_string(), lang).unwrap(),
            engine_api::canonical_json(&expected.to_string()).unwrap()
        );
    }
}

/// The Spanish text of a cause, and of a reason inside the results.
fn spanish(text: &str) -> String {
    let document = json!({
        "diagnostics": [{"code": "ENG-E-0010", "cause": text}],
        "stages": [{"id": text, "reason": text}],
        "pushover": {"stopped": text},
    });
    let localized = localize_document(&document.to_string(), Lang::Es).unwrap();
    let localized: Value = serde_json::from_str(&localized).unwrap();
    assert_eq!(localized["stages"][0]["id"], text);
    assert_eq!(
        localized["stages"][0]["reason"],
        localized["diagnostics"][0]["cause"]
    );
    assert_eq!(
        localized["pushover"]["stopped"],
        localized["stages"][0]["reason"]
    );
    localized["stages"][0]["reason"].as_str().unwrap().into()
}

#[test]
fn spanish_reaches_places_values_and_sentences_and_keeps_the_names_of_the_user() {
    for (english, expected) in [
        (
            "powerLines: line l: stringing from A to B: Span: the conductor weighs too much for that tension at its support; raise the tension or shorten the span.",
            "powerLines: línea l: tendido de A a B: Vano: el conductor pesa demasiado para esa tensión en su apoyo; sube la tensión o acorta el vano.",
        ),
        (
            "Section beam: Web z of `shear` is missing.",
            "Sección beam: Falta el alma z de `shear`.",
        ),
        (
            "Wall anchored: not compared: the ground under it, without `footing`; what holds it: its supports, and a slab at its foot; its sections, without `concrete`.",
            "Muro anchored: sin comprobar: el terreno bajo él, sin `footing`; lo que lo sujeta: sus apoyos y una losa en su pie; sus secciones, sin `concrete`.",
        ),
        (
            "The specified dimension is not valid for the operation. Ux of this node already follows another one.",
            "La dimensión indicada no es válida para la operación. Ux de este nudo ya sigue a otro.",
        ),
        (
            "InvalidInput: footings: invalid type: floating point `3e-6`, expected u32",
            "InvalidInput: footings: el número `3e-6` no vale aquí; se esperaba un entero no negativo",
        ),
        (
            "connection_design: check splice at 4: piece wall 2 is missing.",
            "connection_design: comprobación splice at 4: falta la pieza wall 2.",
        ),
        (
            "more than one case or combination is called no case.",
            "Más de un caso o combinación se llama no case.",
        ),
        ("A text that the engine does not write.", "A text that the engine does not write."),
    ] {
        assert_eq!(spanish(english), expected);
    }
}

#[test]
fn english_preserves_document_bytes_and_other_languages_reject_invalid_json() {
    let document = " { \"diagnostics\": [] } \n";
    assert_eq!(localize_document(document, Lang::En).unwrap(), document);
    for lang in [Lang::Es, Lang::Pt] {
        assert!(matches!(
            localize_document("not JSON", lang),
            Err(engine_api::ApiError::InvalidInput(_))
        ));
    }
}
