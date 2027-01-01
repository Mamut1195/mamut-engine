// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn minimal(body: &str) -> String {
    format!(
            "format = \"mamut-toml/1\"\nunits = \"SI\"\n{body}\n[analysis]\nmethod = \"linearStatic\"\n"
        )
}

fn convert(body: &str) -> Json {
    let text = toml_to_json(&minimal(body)).unwrap();
    serde_json::from_str(text.trim()).unwrap()
}

fn failure_of(body: &str) -> Failure {
    toml_to_json(&minimal(body)).unwrap_err()
}

fn hidden(failure: &Failure, sentinel: &str) {
    assert!(!failure.cause.contains(sentinel));
    assert!(!failure.pointer.as_deref().unwrap_or("").contains(sentinel));
    assert!(!failure.hint.as_deref().unwrap_or("").contains(sentinel));
}

#[test]
fn structural_round_trip_keeps_bytes_and_hash() {
    let source = minimal(
        r#"
            [defaults]
            dim = "D2"
            dofs = ["Rz", "Ux", "Uy"]

            [[nodes]]
            id = 10
            x = 1
            y = 0

            [[nodes]]
            id = 2
            x = 0
            y = 0

            [sections.S10]
            A = 2
            I = 3

            [sections.S2]
            A = 4

            [sections.S01]
            A = 5

            [laws.elastic]
            E = 200
            kind = "elastic"

            [[members]]
            id = 4
            from = 2
            to = 10
            section = "S2"
            law = "elastic"
            winkler = { k = 1.5 }
            release_i = false

            [[supports]]
            node = 2
            restrained = ["Uy", "Ux"]
            "#,
    );
    let json = toml_to_json(&source).unwrap();
    let value: Json = serde_json::from_str(json.trim()).unwrap();
    assert_eq!(value["schema"], "engine-input/1");
    assert_eq!(value["model"]["axes"], "Z-up");
    assert_eq!(value["model"]["nodes"][0]["id"], 2);
    assert_eq!(value["model"]["nodes"][1]["id"], 10);
    assert_eq!(value["model"]["nodes"][0]["dim"], "D2");
    assert_eq!(value["model"]["nodes"][0]["coordinates"][2], 0);
    assert_eq!(
        value["model"]["nodes"][0]["dofs"],
        json!(["Ux", "Uy", "Rz"])
    );
    assert_eq!(value["model"]["members"][0]["release_i"], false);
    assert_eq!(value["model"]["sections"][0]["id"], "S01");
    assert_eq!(value["model"]["sections"][1]["id"], "S10");
    assert_eq!(value["model"]["sections"][2]["id"], "S2");
    assert_eq!(value["model"]["supports"][0]["id"], "N2");
    assert_eq!(value["model"]["supports"][0]["restrained"][0], "Ux");
    assert_eq!(value["model"]["members"][0]["winkler"]["k"], 1.5);
    assert!(value["model"]["masses"].as_array().unwrap().is_empty());
    assert!(value.get("prescribed").is_none());
    let toml_a = json_to_toml(&json).unwrap();
    let toml_b = json_to_toml(&json).unwrap();
    assert_eq!(toml_a, toml_b);
    assert!(!toml_a.contains("[defaults]"));
    assert!(toml_a.starts_with("format = \"mamut-toml/1\"\nunits = \"SI\"\n"));
    let id2 = toml_a.find("id = 2\n").unwrap();
    let id10 = toml_a.find("id = 10\n").unwrap();
    assert!(id2 < id10);
    let s01 = toml_a.find("[sections.S01]").unwrap();
    let s10 = toml_a.find("[sections.S10]").unwrap();
    let s2 = toml_a.find("[sections.S2]").unwrap();
    assert!(s01 < s10 && s10 < s2);
    let json_again = toml_to_json(&toml_a).unwrap();
    assert_eq!(
        engine_api::input_sha256(json.trim()).unwrap(),
        engine_api::input_sha256(json_again.trim()).unwrap()
    );
}

#[test]
fn float_spellings_share_a_hash_inside_each_u3_class() {
    let hash = |literal: &str| {
        let json = toml_to_json(&minimal(&format!(
            "[[nodes]]\nid = 1\nx = {literal}\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n"
        )))
        .unwrap();
        engine_api::input_sha256(json.trim()).unwrap()
    };
    assert_eq!(hash("4"), hash("4.0"));
    assert_eq!(hash("4.0"), hash("4e0"));
    assert_eq!(hash("0"), hash("0.0"));
    assert_eq!(hash("0.0"), hash("-0.0"));
    assert_ne!(hash("4"), hash("0"));
}

#[test]
fn large_float_stays_a_float_on_export() {
    let json = r#"{"schema":"engine-input/1","units":"SI","options":{},"model":{"axes":"Z-up","nodes":[{"id":1,"dim":"D2","coordinates":[1e20,0,0],"dofs":["Ux"]}],"members":[],"sections":[],"laws":[],"supports":[],"masses":[]},"cases":[],"combinations":[],"analyses":[{"method":"linearStatic"}]}"#;
    let toml = json_to_toml(json).unwrap();
    assert!(toml.contains("x = ") && !toml.contains("x = 1\n"));
    let back = toml_to_json(&toml).unwrap();
    let value: Json = serde_json::from_str(back.trim()).unwrap();
    assert_eq!(value["model"]["nodes"][0]["coordinates"][0], 1e20);
}

#[test]
fn sentinels_do_not_appear_in_diagnostics() {
    let cases = [
            (
                "SENTINEL_KEY_9f3a = 1\n",
                "CLI-E-VALIDATION",
                "SENTINEL_KEY_9f3a",
            ),
            (
                "[engine]\nraw = \"SENTINEL_ENGINE_9f3a\"\n",
                "CLI-E-VALIDATION",
                "SENTINEL_ENGINE_9f3a",
            ),
            (
                "[[nodes]]\nid = \"SENTINEL_TYPE_9f3a\"\nx = 0\ny = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n",
                "CLI-E-VALIDATION",
                "SENTINEL_TYPE_9f3a",
            ),
            (
                "[[supports]]\nnode = 1\ntype = \"SENTINEL_PIN_9f3a\"\n[[nodes]]\nid = 1\nx = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n",
                "CLI-E-VALIDATION",
                "SENTINEL_PIN_9f3a",
            ),
        ];
    for (body, code, sentinel) in cases {
        let failure = failure_of(body);
        assert_eq!(failure.code, code);
        hidden(&failure, sentinel);
    }
    let long = format!(
        "[sections.\"{}SENTINEL_LONG_9f3a\"]\nA = 1\n",
        "a".repeat(250)
    );
    let failure = failure_of(&long);
    assert_eq!(failure.cause, "An identifier exceeds the length limit.");
    hidden(&failure, "SENTINEL_LONG_9f3a");
    let collision = minimal(
        r#"
            [[nodes]]
            id = 1
            x = 0
            y = 0
            z = 0
            dim = "D2"
            dofs = ["Ux"]
            [sections.s]
            SENTINEL_INTERSECT_9f3a = 1
            [laws.L]
            SENTINEL_INTERSECT_9f3a = 2
            [[members]]
            id = 1
            from = 1
            to = 1
            section = "s"
            law = "L"
            "#,
    );
    let failure = toml_to_json(&collision).unwrap_err();
    assert_eq!(
        failure.cause,
        "A section property collides with a law parameter."
    );
    hidden(&failure, "SENTINEL_INTERSECT_9f3a");
}

#[test]
fn kind_metadata_is_not_a_parameter() {
    let value = convert(
        r#"
            [[nodes]]
            id = 1
            x = 0
            y = 0
            dim = "D2"
            dofs = ["Ux"]
            [sections.s]
            kind = 1
            [laws.L]
            kind = "elastic"
            E = 2
            [[members]]
            id = 1
            from = 1
            to = 1
            section = "s"
            law = "L"
            "#,
    );
    assert_eq!(value["model"]["members"][0]["section"], "s");
}

#[test]
fn closed_rejections_use_the_registered_codes() {
    assert_eq!(
        toml_to_json(
            "format = \"mamut-toml/2\"\nunits = \"SI\"\n[analysis]\nmethod = \"linearStatic\"\n"
        )
        .unwrap_err()
        .code,
        "CLI-E-UNSUPPORTED"
    );
    assert_eq!(
        toml_to_json(
            "format = \"mamut-toml/1\"\nunits = \"kip\"\n[analysis]\nmethod = \"linearStatic\"\n"
        )
        .unwrap_err()
        .code,
        "CLI-E-VALIDATION"
    );
    assert_eq!(
        toml_to_json("format = \"mamut-toml/1\"\nunits = \"SI\"\nx = 1979-05-27T07:32:00Z\n")
            .unwrap_err()
            .cause,
        "The document contains a datetime."
    );
    assert_eq!(failure_of("nan_value = nan\n").code, "ENG-E-0008");
    assert_eq!(failure_of("nan_value = inf\n").code, "ENG-E-0008");
    assert_eq!(failure_of("nan_value = -inf\n").code, "ENG-E-0008");
    let accepted = convert("[[cases]]\nname = \"DL\"\n");
    assert_eq!(accepted["cases"][0]["name"], "DL");
    assert_eq!(accepted["cases"][0]["loads"], json!([]));
    assert_eq!(
        toml_to_json(
            "format = \"mamut-toml/1\"\nunits = \"SI\"\n[analysis]\nmethod = \"buckling\"\n"
        )
        .unwrap_err()
        .cause,
        "This analysis method is outside the implemented subset."
    );
    assert_eq!(
        toml_to_json(
            "format = \"mamut-toml/1\"\nunits = \"SI\"\n[analysis]\nmethod = \"pDelta\"\n"
        )
        .unwrap_err()
        .cause,
        "A required field is missing."
    );
    assert!(toml_to_json(&minimal("cases = []\n")).is_ok());
    let deep = format!(
        "[{}]\nx = 1\n",
        (0..70).map(|_| "a").collect::<Vec<_>>().join(".")
    );
    assert_eq!(
        toml_to_json(&deep).unwrap_err().cause,
        "The nesting exceeds the depth limit."
    );
    let duplicate = "SENTINEL_DUPKEY_9f3a = 1\nSENTINEL_DUPKEY_9f3a = 2\n";
    let failure = toml_to_json(duplicate).unwrap_err();
    assert_eq!(failure.code, "CLI-E-DOCUMENT");
    assert_eq!(failure.cause, "The TOML document is invalid.");
    // The second key starts at the first column of line 2.
    assert_eq!(failure.hint.as_deref(), Some("line 2, column 1"));
    hidden(&failure, "SENTINEL_DUPKEY_9f3a");
}

#[test]
fn document_error_position_starts_at_one_and_counts_scalars() {
    let first = toml_to_json("=\n").unwrap_err();
    assert_eq!(first.code, "CLI-E-DOCUMENT");
    assert_eq!(first.cause, "The TOML document is invalid.");
    assert_eq!(first.hint.as_deref(), Some("line 1, column 1"));
    assert!(first.pointer.is_none());

    let second = toml_to_json("\n=\n").unwrap_err();
    assert_eq!(second.code, "CLI-E-DOCUMENT");
    assert_eq!(second.hint.as_deref(), Some("line 2, column 1"));

    // U+00F1 is two UTF-8 bytes and one scalar. A byte index inside it is not a column.
    assert_eq!("ñ".len(), 2);
    assert_eq!(document_position("ñ=\n", Some(2..3)), Some((1, 2)));
    assert_eq!(document_position("ñ=\n", Some(1..1)), None);
    assert_eq!(document_position("ñ=\n", None), None);
    assert_eq!(document_position("\r\n=", Some(2..2)), Some((2, 1)));
    assert_eq!(document_position("ab", Some(4..4)), None);

    // The second '=' follows a string whose value is one scalar and two bytes.
    // Eight scalars precede it, so the column is 9. Its byte index is 9,
    // so a 1-based byte column would be 10.
    let multibyte = "a = \"ñ\" =\n";
    let equals = multibyte.rfind('=').unwrap();
    assert_eq!(equals, 9);
    assert_eq!(multibyte[..equals].chars().count() + 1, 9);
    assert_eq!(equals + 1, 10);
    let Err(parsed) = toml::from_str::<toml::Table>(multibyte) else {
        panic!("the multibyte document is invalid");
    };
    let _message = parsed.message();
    let span = parsed.span();
    assert_eq!(span.as_ref().map(|span| span.start), Some(equals));
    let reported = toml_to_json(multibyte).unwrap_err();
    assert_eq!(reported.code, "CLI-E-DOCUMENT");
    assert_eq!(reported.cause, "The TOML document is invalid.");
    assert_eq!(reported.hint.as_deref(), Some("line 1, column 9"));
    assert_eq!(
        reported.hint.as_deref(),
        position_hint(multibyte, span).as_deref()
    );
}

#[test]
fn document_error_without_a_span_does_not_invent_a_line() {
    // The parser's own key limit reports "recursion limit" with no span.
    // 81 segments make the dotted path reach that limit before our depth check.
    let key = (0..81).map(|_| "a").collect::<Vec<_>>().join(".");
    let source = format!("{key} = 1\n");
    let failure = toml_to_json(&source).unwrap_err();
    assert_eq!(failure.code, "CLI-E-DOCUMENT");
    assert_eq!(failure.cause, "The TOML document is invalid.");
    assert!(failure.hint.is_none());
    assert!(failure.pointer.is_none());
}

#[test]
fn nesting_limit_still_counts_the_root_as_level_one() {
    // Header of N names, then one integer: depth = 1 (root) + N + 1 (scalar).
    let inside = format!(
        "[{}]\nx = 1\n",
        (0..62).map(|_| "a").collect::<Vec<_>>().join(".")
    );
    assert_ne!(
        toml_to_json(&inside).unwrap_err().cause,
        "The nesting exceeds the depth limit."
    );
    let outside = format!(
        "[{}]\nx = 1\n",
        (0..63).map(|_| "a").collect::<Vec<_>>().join(".")
    );
    let failure = toml_to_json(&outside).unwrap_err();
    assert_eq!(failure.code, "CLI-E-VALIDATION");
    assert_eq!(failure.cause, "The nesting exceeds the depth limit.");
    assert!(failure.hint.is_none());
}

#[test]
fn text_ids_of_256_bytes_are_accepted() {
    let name = "é".repeat(128);
    assert_eq!(name.len(), 256);
    let value = convert(&format!("[sections.\"{name}\"]\nA = 1\n"));
    assert_eq!(value["model"]["sections"][0]["id"], name);
    let longer = format!("[sections.\"{}\"]\nA = 1\n", "é".repeat(129));
    assert_eq!(
        failure_of(&longer).cause,
        "An identifier exceeds the length limit."
    );
}

#[test]
fn missing_mass_node_does_not_echo_its_identifier() {
    let json = r#"{"schema":"engine-input/1","units":"SI","options":{},"model":{"axes":"Z-up","nodes":[],"members":[],"sections":[],"laws":[],"supports":[],"masses":[{"id":"SENTINEL_MASS_9f3a","node":1,"values":[]}]},"cases":[],"combinations":[],"analyses":[{"method":"linearStatic"}]}"#;
    let failure = json_to_toml(json).unwrap_err();
    assert_eq!(failure.cause, "A reference does not exist.");
    hidden(&failure, "SENTINEL_MASS_9f3a");
}

#[test]
fn export_uses_natural_order_for_members_and_supports() {
    let json = r#"{"schema":"engine-input/1","units":"SI","options":{},"model":{"axes":"Z-up","nodes":[{"id":1,"dim":"D2","coordinates":[0,0,0],"dofs":["Ux"]}],"members":[{"id":10,"nodes":[1,1],"section":"S","law":"L"},{"id":2,"nodes":[1,1],"section":"S","law":"L"}],"sections":[{"id":"S","properties":[]}],"laws":[{"name":"L","parameters":[]}],"supports":[{"id":"S10","node":1,"restrained":["Rz"]},{"id":"S2","node":1,"restrained":["Ux"]},{"id":"S01","node":1,"restrained":["Uy"]},{"id":"","node":1,"restrained":["Ux"]},{"id":"A","node":1,"restrained":["Ux"]}],"masses":[]},"cases":[],"combinations":[],"analyses":[{"method":"linearStatic"}]}"#;
    let toml = json_to_toml(json).unwrap();
    let members = toml.find("[[members]]").unwrap();
    let id2 = toml[members..].find("id = 2\n").unwrap();
    let id10 = toml[members..].find("id = 10\n").unwrap();
    assert!(id2 < id10);
    let s01 = toml.find("id = \"S01\"").unwrap();
    let s2 = toml.find("id = \"S2\"").unwrap();
    let s10 = toml.find("id = \"S10\"").unwrap();
    let empty = toml.find("id = \"\"\n").unwrap();
    let letter = toml.find("id = \"A\"").unwrap();
    assert!(s01 < s2 && s2 < s10 && s10 < empty && empty < letter);
    assert_eq!(json_to_toml(json).unwrap(), toml);
}

#[test]
fn support_identifier_collisions_do_not_echo() {
    let written = failure_of(
        r#"
            [[nodes]]
            id = 7
            x = 0
            y = 0
            z = 0
            dim = "D2"
            dofs = ["Ux"]
            [[supports]]
            id = "SENTINEL_SUP_9f3a"
            node = 7
            restrained = ["Ux"]
            [[supports]]
            id = "SENTINEL_SUP_9f3a"
            node = 7
            restrained = ["Uy"]
            "#,
    );
    assert_eq!(written.cause, "An identifier is duplicated.");
    assert_eq!(written.pointer.as_deref(), Some("/supports/0"));
    hidden(&written, "SENTINEL_SUP_9f3a");

    let auto_after = failure_of(
        r#"
            [[nodes]]
            id = 7
            x = 0
            y = 0
            z = 0
            dim = "D2"
            dofs = ["Ux"]
            [[supports]]
            node = 7
            restrained = ["Ux"]
            [[supports]]
            id = "N7"
            node = 7
            restrained = ["Uy"]
            "#,
    );
    assert_eq!(auto_after.cause, "Support identifiers collide.");
    assert_eq!(auto_after.pointer.as_deref(), Some("/supports/1"));

    let auto_before = failure_of(
        r#"
            [[nodes]]
            id = 7
            x = 0
            y = 0
            z = 0
            dim = "D2"
            dofs = ["Ux"]
            [[supports]]
            id = "N7"
            node = 7
            restrained = ["Ux"]
            [[supports]]
            node = 7
            restrained = ["Uy"]
            "#,
    );
    assert_eq!(auto_before.cause, "Support identifiers collide.");
    assert_eq!(auto_before.pointer.as_deref(), Some("/supports/0"));
}

#[test]
fn dotted_section_names_stay_literal() {
    let value = convert("[sections.\"a.b\"]\nA = 1\n");
    assert_eq!(value["model"]["sections"][0]["id"], "a.b");
    let toml = json_to_toml(&serde_json::to_string(&value).unwrap()).unwrap();
    assert!(toml.contains("[sections.\"a.b\"]"));
    assert!(!toml.contains("[sections.a.b]"));
}

#[test]
fn safe_integer_boundary_and_u32_ids() {
    let value = convert(
            "[[nodes]]\nid = 1\nx = 9007199254740991\ny = -9007199254740991\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n",
        );
    assert_eq!(
        value["model"]["nodes"][0]["coordinates"][0],
        json!(9_007_199_254_740_991_i64)
    );
    assert_eq!(
        failure_of("x = 9007199254740992\n").cause,
        "An integer is outside the safe range."
    );
    assert_eq!(
        failure_of(
            "[[nodes]]\nid = 4294967296\nx = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n"
        )
        .cause,
        "An identifier is outside the integer range."
    );
    assert_eq!(
        failure_of("[[nodes]]\nid = 1.0\nx = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n")
            .cause,
        "An identifier must be an integer."
    );
}

#[test]
fn reserved_law_parameter_names_are_rejected_on_export() {
    let json = r#"{"schema":"engine-input/1","units":"SI","options":{},"model":{"axes":"Z-up","nodes":[],"members":[],"sections":[],"laws":[{"name":"L","kind":"elastic","parameters":[{"name":"kind","value":1},{"name":"SENTINEL_P1_9f3a","value":2}]}],"supports":[],"masses":[]},"cases":[],"combinations":[],"analyses":[{"method":"linearStatic"}]}"#;
    let failure = json_to_toml(json).unwrap_err();
    assert_eq!(failure.cause, "A law field is not an allowed value.");
    assert_eq!(failure.pointer.as_deref(), Some("/model/laws/0"));
    hidden(&failure, "SENTINEL_P1_9f3a");
}

#[test]
fn json_null_and_nonfinite_use_fixed_causes() {
    let null = json_to_toml(r#"{"schema":"engine-input/1","units":null}"#).unwrap_err();
    assert_eq!(null.cause, "The document contains a null value.");
    let nonfinite =
        json_to_toml(r#"{"schema":"engine-input/1","units":"SI","x":NaN}"#).unwrap_err();
    assert_eq!(nonfinite.code, "ENG-E-0008");
    hidden(&nonfinite, "NaN");
}

#[test]
fn other_datetime_forms_are_validation_errors() {
    for literal in ["1979-05-27", "07:32:00", "1979-05-27T07:32:00"] {
        let failure = toml_to_json(&format!(
            "format = \"mamut-toml/1\"\nunits = \"SI\"\nx = {literal}\n"
        ))
        .unwrap_err();
        assert_eq!(failure.cause, "The document contains a datetime.");
        assert_eq!(failure.code, "CLI-E-VALIDATION");
    }
}

#[test]
fn empty_combinations_are_accepted_and_missing_cases_are_not() {
    assert!(toml_to_json(&minimal("[combinations]\n")).is_ok());
    let failure = failure_of("[combinations.SENTINEL_COMB_9f3a]\nDL = 1\n");
    assert_eq!(failure.cause, "A reference does not exist.");
    hidden(&failure, "SENTINEL_COMB_9f3a");
}

#[test]
fn application_collections_round_trip() {
    let source = minimal(
        r#"
            [[nodes]]
            id = 2
            x = 1
            y = 0
            z = 0
            dim = "D2"
            dofs = ["Ux", "Uy", "Rz"]

            [[nodes]]
            id = 1
            x = 0
            y = 0
            z = 0
            dim = "D2"
            dofs = ["Ux", "Uy", "Rz"]

            [sections.S]
            A = 1

            [laws.L]
            E = 1

            [[members]]
            id = 7
            from = 1
            to = 2
            section = "S"
            law = "L"

            [[masses]]
            id = "10"
            node = 2
            Rz = 3
            Ux = 4

            [[masses]]
            id = "2"
            node = 1

            [[springs]]
            id = 10
            nodes = [2]
            kind = "spring.linear"
            dof = "Uy"
            k = 5
            direction = [0, 1, 0]

            [[springs]]
            id = 2
            nodes = [1, 2]
            kind = "spring.linear"
            dof = "Ux"
            k = 8

            [[prescribed]]
            node = 2
            dof = "Uy"
            value = 0.25

            [[prescribed]]
            node = 1
            dof = "Ux"
            value = 0

            [[diaphragms]]
            master = 2
            slaves = [1, 2]

            [[cases]]
            name = "L"

            [[cases.loads]]
            node = 2
            My = 1.5
            Fx = 9

            [[cases]]
            name = "D"

            [[cases.member_loads]]
            member = 7
            force_per_length = [0, -6, 0]

            [combinations.10]
            L = 1
            D = 2

            [combinations.2]
            D = 0.5
            "#,
    );
    let json = toml_to_json(&source).unwrap();
    let value: Json = serde_json::from_str(json.trim()).unwrap();
    assert_eq!(value["model"]["masses"][0]["id"], "2");
    assert_eq!(value["model"]["masses"][1]["id"], "10");
    assert_eq!(value["model"]["masses"][0]["values"], json!([]));
    assert_eq!(value["model"]["masses"][1]["values"][0]["dof"], "Ux");
    assert_eq!(
        value["model"]["masses"][1]["values"][1],
        json!({"dof": "Rz", "value": 3})
    );
    assert_eq!(value["model"]["springs"][0]["id"], 2);
    assert_eq!(value["model"]["springs"][0]["nodes"], json!([1, 2]));
    assert_eq!(value["model"]["springs"][1]["direction"], json!([0, 1, 0]));
    assert_eq!(value["model"]["prescribed"][0]["node"], 2);
    assert_eq!(value["model"]["prescribed"][1]["value"], 0);
    assert_eq!(value["model"]["diaphragms"][0]["slaves"], json!([1, 2]));
    assert_eq!(value["cases"][0]["name"], "L");
    assert_eq!(
        value["cases"][0]["loads"][0]["values"][0],
        json!({"dof": "Ux", "value": 9})
    );
    assert_eq!(value["cases"][0]["loads"][0]["values"][1]["dof"], "Ry");
    assert!(value["cases"][0].get("member_loads").is_none());
    assert_eq!(value["cases"][1]["name"], "D");
    assert_eq!(
        value["cases"][1]["member_loads"][0]["moment_per_length"],
        json!([0, 0, 0])
    );
    assert_eq!(value["combinations"][0]["id"], "2");
    assert_eq!(value["combinations"][1]["id"], "10");
    assert_eq!(value["combinations"][1]["terms"][0]["case"], "D");
    assert_eq!(value["combinations"][1]["terms"][1]["case"], "L");

    let toml_text = json_to_toml(&json).unwrap();
    assert_eq!(toml_text, json_to_toml(&json).unwrap());
    assert!(!toml_text.contains("moment_per_length"));
    assert!(toml_text.contains("force_per_length = [0, -6, 0]"));
    let masses_at = toml_text.find("[[masses]]").unwrap();
    let mass_2 = toml_text[masses_at..].find("id = \"2\"").unwrap();
    let mass_10 = toml_text[masses_at..].find("id = \"10\"").unwrap();
    assert!(mass_2 < mass_10);
    let springs_at = toml_text.find("[[springs]]").unwrap();
    let spring_2 = toml_text[springs_at..].find("id = 2\n").unwrap();
    let spring_10 = toml_text[springs_at..].find("id = 10\n").unwrap();
    assert!(spring_2 < spring_10);
    assert!(toml_text.find("name = \"L\"").unwrap() < toml_text.find("name = \"D\"").unwrap());
    assert!(
        toml_text.find("[combinations.2]").unwrap() < toml_text.find("[combinations.10]").unwrap()
    );
    let again = toml_to_json(&toml_text).unwrap();
    assert_eq!(
        engine_api::input_sha256(json.trim()).unwrap(),
        engine_api::input_sha256(again.trim()).unwrap()
    );
}

#[test]
fn application_collection_boundaries_stay_closed() {
    let node = "[[nodes]]\nid = 1\nx = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n";
    let text_spring = failure_of(&format!(
            "{node}[[springs]]\nid = \"S1\"\nnodes = [1]\nkind = \"spring.linear\"\ndof = \"Ux\"\nk = 1\n"
        ));
    assert_eq!(text_spring.cause, "An identifier must be an integer.");

    let long_id = "9".repeat(4096);
    let long = failure_of(&format!("{node}[[masses]]\nid = \"{long_id}\"\nnode = 1\n"));
    assert_eq!(long.cause, "An identifier exceeds the length limit.");
    assert_eq!(long.pointer.as_deref(), Some("/masses/0"));
    assert!(toml_to_json(&minimal(&format!(
        "{node}[[masses]]\nid = {long_id}\nnode = 1\n"
    )))
    .is_err());

    let nonlinear = failure_of(&format!(
            "{node}[[springs]]\nid = 3\nnodes = [1]\nkind = \"spring.nonlinear\"\ndof = \"Ux\"\nlaw = \"L\"\n"
        ));
    assert_eq!(
        nonlinear.cause,
        "A nonlinear spring requires nonlinearStatic."
    );

    let collision = failure_of(&format!(
            "{node}[sections.S]\nA = 1\n[laws.L]\nE = 1\n[[members]]\nid = 4\nfrom = 1\nto = 1\nsection = \"S\"\nlaw = \"L\"\n[[springs]]\nid = 4\nnodes = [1]\nkind = \"spring.linear\"\ndof = \"Ux\"\nk = 1\n"
        ));
    assert_eq!(collision.cause, "An identifier is duplicated.");

    let both_axes = failure_of(&format!(
            "{node}[[springs]]\nid = 3\nnodes = [1]\nkind = \"spring.linear\"\ndof = \"Ux\"\nk = 1\ndirection = [1, 0, 0]\nrotation = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]\n"
        ));
    assert_eq!(
        both_axes.cause,
        "Direction and rotation are mutually exclusive."
    );

    let with_law = failure_of(&format!(
            "{node}[[springs]]\nid = 3\nnodes = [1]\nkind = \"spring.linear\"\ndof = \"Ux\"\nk = 1\nlaw = \"L\"\n"
        ));
    assert_eq!(with_law.cause, "A linear spring forbids a law.");

    let unknown = failure_of(&format!(
        "{node}[[masses]]\nid = \"M\"\nnode = 1\nSENTINEL_MASSKEY_9f3a = 1\n"
    ));
    assert_eq!(unknown.cause, "The document contains an unknown key.");
    hidden(&unknown, "SENTINEL_MASSKEY_9f3a");

    let repeated = r#"{"schema":"engine-input/1","units":"SI","options":{},"model":{"axes":"Z-up","nodes":[{"id":1,"dim":"D2","coordinates":[0,0,0],"dofs":["Ux"]}],"members":[],"sections":[],"laws":[],"supports":[],"masses":[]},"cases":[{"name":"D","loads":[]}],"combinations":[{"id":"C","terms":[{"case":"D","factor":1},{"case":"D","factor":2}]}],"analyses":[{"method":"linearStatic"}]}"#;
    assert_eq!(
        json_to_toml(repeated).unwrap_err().cause,
        "A term is repeated."
    );

    let support = failure_of(&format!("{node}[[supports]]\nnode = 1\ntype = \"pin\"\n"));
    assert_eq!(support.cause, "Support type expansion is not decided.");

    let same = failure_of(&format!(
            "{node}[[springs]]\nid = 3\nnodes = [1, 1]\nkind = \"spring.linear\"\ndof = \"Ux\"\nk = 1\n"
        ));
    assert_eq!(same.cause, "A spring needs one or two distinct nodes.");

    let negative = failure_of(&format!(
        "{node}[[springs]]\nid = 3\nnodes = [1]\nkind = \"spring.linear\"\ndof = \"Ux\"\nk = -1\n"
    ));
    assert_eq!(negative.cause, "A value is outside the allowed range.");

    let name = "m".repeat(256);
    let accepted = convert(&format!(
        "{node}[[masses]]\nid = \"{name}\"\nnode = 1\nUx = 1\n"
    ));
    assert_eq!(accepted["model"]["masses"][0]["id"], name);
    assert_eq!(
        accepted["model"]["masses"][0]["values"],
        json!([{"dof": "Ux", "value": 1}])
    );

    let rotation = convert(&format!(
            "{node}[[springs]]\nid = 3\nnodes = [1]\nkind = \"spring.linear\"\ndof = \"Ux\"\nk = 2\nrotation = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]\n"
        ));
    assert_eq!(
        rotation["model"]["springs"][0]["rotation"],
        json!([[1, 0, 0], [0, 1, 0], [0, 0, 1]])
    );
    let exported = json_to_toml(&serde_json::to_string(&rotation).unwrap()).unwrap();
    assert!(exported.contains("rotation = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]"));
    assert!(!exported.contains("direction"));
}

fn round_trip(source: &str) -> (Json, String) {
    let json = toml_to_json(source).unwrap_or_else(|error| panic!("{}", error.cause));
    let toml = json_to_toml(&json).unwrap_or_else(|error| panic!("{}", error.cause));
    assert_eq!(json_to_toml(&json).unwrap(), toml);
    let again = toml_to_json(&toml).unwrap();
    assert_eq!(
        engine_api::input_sha256(json.trim()).unwrap(),
        engine_api::input_sha256(again.trim()).unwrap()
    );
    (serde_json::from_str(json.trim()).unwrap(), toml)
}

#[test]
fn analysis_branches_round_trip_without_invented_values() {
    let (p_delta, p_delta_toml) = round_trip(
        r#"
            format = "mamut-toml/1"
            units = "SI"
            [[nodes]]
            id = 1
            x = 0
            y = 0
            z = 0
            dim = "D2"
            dofs = ["Ux"]
            [[cases]]
            name = "G"
            [[cases]]
            name = "H"
            [analysis]
            method = "pDelta"
            tolerance = 1e-10
            max_iterations = 100
            displacement_scale = 1
            rotation_scale = 2
            [analysis.gravity]
            case = "G"
            factor = 1
            [analysis.lateral]
            case = "H"
            factor = -0.5
            "#,
    );
    assert_eq!(p_delta["analyses"][0]["method"], "pDelta");
    assert_eq!(p_delta["analyses"][0]["options"]["tolerance"], 1e-10);
    assert_eq!(p_delta["analyses"][0]["options"]["lateral"]["factor"], -0.5);
    assert!(p_delta_toml.contains("[analysis.gravity]"));
    assert!(!p_delta_toml.contains("mass_source"));

    let combined = r#"
            format = "mamut-toml/1"
            units = "SI"
            [[nodes]]
            id = 1
            x = 0
            y = 0
            z = 0
            dim = "D2"
            dofs = ["Ux"]
            [[cases]]
            name = "G"
            [combinations.U]
            G = 1.2
            [analysis]
            method = "pDeltaCombinations"
            tolerance = 1e-8
            max_iterations = 50
            [options]
            allow_experimental = true
            "#;
    let (combined, _) = round_trip(combined);
    assert_eq!(
        combined["analyses"][0],
        json!({"method": "pDeltaCombinations",
                "options": {"tolerance": 1e-8, "max_iterations": 50}})
    );
    assert_eq!(combined["combinations"][0]["id"], "U");

    let (modal, modal_toml) = round_trip(
        r#"
            format = "mamut-toml/1"
            units = "SI"
            [[cases]]
            name = "D"
            [analysis]
            method = "modal"
            mode_count = 2
            mass_kind = "consistent"
            directions = [[1, 0, 0], [0, 1, 0]]
            [analysis.mass_source]
            method = "masses_from_case"
            case = "D"
            factor = 1
            direction = [0, 0, -1]
            gravity = 9.80665
            "#,
    );
    assert_eq!(modal["analyses"][0]["options"]["directions"][1][1], 1);
    assert_eq!(
        modal["analyses"][0]["options"]["mass_source"]["gravity"],
        9.80665
    );
    assert!(modal_toml.find("directions").unwrap() < modal_toml.find("mass_source").unwrap());
    let (bare_modal, bare_modal_toml) = round_trip(
        r#"
            format = "mamut-toml/1"
            units = "SI"
            [analysis]
            method = "modal"
            mode_count = 1
            mass_kind = "lumped"
            directions = [[1, 0, 0]]
            "#,
    );
    assert!(bare_modal["analyses"][0]["options"]
        .get("mass_source")
        .is_none());
    assert!(!bare_modal_toml.contains("mass_source"));

    let (spectrum, spectrum_toml) = round_trip(
        r#"
            format = "mamut-toml/1"
            units = "SI"
            [[cases]]
            name = "D"
            [[cases]]
            name = "L"
            [analysis]
            method = "responseSpectrum"
            mode_count = 1
            mass_kind = "lumped"
            modal_combination = "cqc"
            directional_combination = "percentage"
            directional_factors = [1, 0]
            secondary_factor = 0.3
            [[analysis.directions]]
            direction = [0, 1, 0]
            residual_acceleration = 1.5
            minimum_base_shear = 2500
            eccentricity = 0.05
            torsion_amplification = { limit = 1.25, maximum = 3 }
            [[analysis.directions.spectra]]
            pairs = [[0, 3], [10, 3]]
            units = "periodSecondsAccelerationMetersPerSecondSquared"
            damping = 0.05
            interpolation = "logLog"
            extrapolation = "plateau"
            [[analysis.directions]]
            direction = [1, 0, 0]
            [[analysis.directions.spectra]]
            pairs = [[1, 2], [2, 1]]
            units = "frequencyHertzAccelerationMetersPerSecondSquared"
            damping = 0
            interpolation = "linear"
            extrapolation = "error"
            [[analysis.combinations]]
            id = "D+L+E"
            spectrum_factor = 1.5
            [[analysis.combinations.static_loads]]
            case = "D"
            factor = 1.2
            [[analysis.combinations.static_loads]]
            case = "L"
            factor = -1
            [[analysis.combinations]]
            id = "D+E"
            spectrum_factor = 0
            [[analysis.combinations.static_loads]]
            case = "D"
            factor = 1
            "#,
    );
    let combinations = &spectrum["analyses"][0]["options"]["combinations"];
    assert_eq!(
        combinations[0],
        json!({"id": "D+L+E", "spectrum_factor": 1.5, "static_loads": [
                {"case": "D", "factor": 1.2}, {"case": "L", "factor": -1}]})
    );
    assert_eq!(combinations[1]["static_loads"][0]["case"], "D");
    for (from, to) in [
        ("spectrum_factor = 1.5", "spectrum_factor = -1.5"),
        ("case = \"L\"", "case = \"X\""),
    ] {
        assert!(spectrum_toml.contains(from), "{spectrum_toml}");
        assert!(toml_to_json(&spectrum_toml.replace(from, to)).is_err());
    }
    assert_eq!(
        spectrum["analyses"][0]["options"]["directions"][0]["direction"][1],
        1
    );
    assert_eq!(
        spectrum["analyses"][0]["options"]["directions"][1]["spectra"][0]["units"],
        "frequencyHertzAccelerationMetersPerSecondSquared"
    );
    assert!(spectrum_toml.contains("secondary_factor = 0.3"));
    assert_eq!(
        spectrum["analyses"][0]["options"]["directions"][0]["residual_acceleration"],
        1.5
    );
    assert!(spectrum_toml.contains("minimum_base_shear = 2500"));
    assert!(spectrum_toml.contains("eccentricity = 0.05"));
    let rule = "{ limit = 1.25, maximum = 3 }";
    assert!(spectrum_toml.contains(rule));
    let first = spectrum_toml.find("direction = [0, 1, 0]").unwrap();
    let second = spectrum_toml.find("direction = [1, 0, 0]").unwrap();
    assert!(first < second);

    let (newton, newton_toml) = round_trip(
        r#"
            format = "mamut-toml/1"
            units = "SI"
            [options]
            allow_experimental = true
            [[nodes]]
            id = 1
            x = 0
            y = 0
            z = 0
            dim = "D2"
            dofs = ["Ux"]
            [laws.L]
            kind = "elastic"
            E = 1
            [[cases]]
            name = "P"
            [[springs]]
            id = 3
            nodes = [1]
            kind = "spring.nonlinear"
            dof = "Ux"
            law = "L"
            [analysis]
            method = "nonlinearStatic"
            case = "P"
            load_factors = [1, -0.5, 1]
            tolerance = 1e-8
            max_iterations = 30
            force_scale = 16
            displacement_scale = 2
            displacement_tolerance = 1e-6
            second_order = true
            "#,
    );
    assert_eq!(newton["analyses"][0]["options"]["second_order"], true);
    assert_eq!(newton["model"]["springs"][0]["kind"], "spring.nonlinear");
    assert_eq!(newton["model"]["springs"][0]["law"], "L");
    assert!(newton["model"]["springs"][0].get("k").is_none());
    assert_eq!(
        newton["analyses"][0]["options"]["load_factors"],
        json!([1, -0.5, 1])
    );
    assert!(newton["analyses"][0]["options"]
        .get("energy_scale")
        .is_none());
    assert!(newton_toml.contains("law = \"L\""));
    assert!(!newton_toml.contains("\nk = "));

    let (soil, soil_toml) = round_trip(
        r#"
            format = "mamut-toml/1"
            units = "SI"
            [options]
            allow_experimental = true
            [analysis]
            method = "soilProfile"
            depths_m = [0, 1]
            [[analysis.layers]]
            thickness_m = 2
            "#,
    );
    assert!(soil["analyses"][0]["options"]["layers"][0]
        .get("gamma_kn_m3")
        .is_none());
    assert!(soil["analyses"][0]["options"]
        .get("groundwater_depth_m")
        .is_none());
    assert!(!soil_toml.contains("gamma_"));
    let (soil_full, _) = round_trip(
        r#"
            format = "mamut-toml/1"
            units = "SI"
            [options]
            allow_experimental = true
            [analysis]
            method = "soilProfile"
            depths_m = [0, 5]
            groundwater_depth_m = { value = 1, provenance = "measured" }
            water_unit_weight_kn_m3 = { value = 10, provenance = "assumed" }
            [[analysis.layers]]
            thickness_m = 2
            gamma_kn_m3 = { value = 18, provenance = "measured" }
            gamma_sat_kn_m3 = { value = 20, provenance = "measured" }
            [[analysis.layers]]
            thickness_m = 3
            gamma_kn_m3 = { value = 19, provenance = "assumed" }
            "#,
    );
    assert_eq!(
        soil_full["analyses"][0]["options"]["layers"][1]["thickness_m"],
        3
    );
    assert_eq!(
        soil_full["analyses"][0]["options"]["layers"][1]["gamma_kn_m3"]["provenance"],
        "assumed"
    );

    let (consolidation, _) = round_trip(
        r#"
            format = "mamut-toml/1"
            units = "SI"
            [options]
            allow_experimental = true
            [analysis]
            method = "consolidation1d"
            drainage = "double"
            output_times_s = [0, 10]
            theta = 1
            max_step_s = 0.05
            [[analysis.layers]]
            thickness_m = { value = 0.5, provenance = "measured" }
            elements = 4
            [[analysis.history]]
            time_s = 0
            [[analysis.history]]
            time_s = 10
            delta_stress_kpa = { value = 20, provenance = "assumed" }
            "#,
    );
    let layer = &consolidation["analyses"][0]["options"]["layers"][0];
    assert!(layer.get("cv_m2_s").is_none());
    assert!(consolidation["analyses"][0]["options"]
        .get("water_unit_weight_kn_m3")
        .is_none());
    assert!(consolidation["analyses"][0]["options"]["history"][0]
        .get("delta_stress_kpa")
        .is_none());
    assert_eq!(
        consolidation["analyses"][0]["options"]["history"][1]["time_s"],
        10
    );
}

#[test]
fn analysis_branch_rules_stay_closed() {
    let base = "format = \"mamut-toml/1\"\nunits = \"SI\"\n";
    let cause = |body: &str| toml_to_json(&format!("{base}{body}")).unwrap_err().cause;
    assert_eq!(
        cause("[analysis]\nmethod = \"SENTINEL_METHOD_9f3a\"\n"),
        "This analysis method is outside the implemented subset."
    );
    let sentinel = toml_to_json(&format!(
        "{base}[analysis]\nmethod = \"SENTINEL_METHOD_9f3a\"\n"
    ))
    .unwrap_err();
    hidden(&sentinel, "SENTINEL_METHOD_9f3a");
    assert_eq!(
        cause("[analysis]\nmethod = \"linearStatic\"\ntolerance = 1e-6\n"),
        "The document contains an unknown key."
    );
    assert_eq!(
        cause("[analysis]\nmethod = \"pDelta\"\noptions = { tolerance = 1e-6 }\n"),
        "The document contains an unknown key."
    );
    assert_eq!(
            cause("[analysis]\nmethod = \"modal\"\nmode_count = 1\nmass_kind = \"lumped\"\ndirections = [[1, 0, 0]]\nmodal_combination = \"srss\"\n"),
            "The document contains an unknown key."
        );
    assert_eq!(
            cause("[options]\nallow_experimental = false\n[analysis]\nmethod = \"soilProfile\"\ndepths_m = [0]\n[[analysis.layers]]\nthickness_m = 1\n"),
            "An experimental method requires allow_experimental."
        );
    assert_eq!(
            cause("[options]\nallow_experimental = true\n[[nodes]]\nid = 1\nx = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n[analysis]\nmethod = \"soilProfile\"\ndepths_m = [0]\n[[analysis.layers]]\nthickness_m = 1\n"),
            "A geotechnical analysis requires an empty structural model."
        );
    assert_eq!(
            cause("[options]\nallow_experimental = true\n[[cases]]\nname = \"P\"\n[combinations.C]\nP = 1\n[analysis]\nmethod = \"nonlinearStatic\"\ncase = \"P\"\nload_factors = [1]\ntolerance = 1e-8\nmax_iterations = 2\nforce_scale = 1\n"),
            "A nonlinear analysis does not allow combinations."
        );
    assert_eq!(
            cause("[options]\nallow_experimental = true\n[[nodes]]\nid = 1\nx = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n[[cases]]\nname = \"P\"\n[[springs]]\nid = 3\nnodes = [1]\nkind = \"spring.nonlinear\"\ndof = \"Ux\"\nk = 1\nlaw = \"L\"\n[analysis]\nmethod = \"nonlinearStatic\"\ncase = \"P\"\nload_factors = [1]\ntolerance = 1e-8\nmax_iterations = 2\nforce_scale = 1\n"),
            "A nonlinear spring forbids a stiffness."
        );
    assert_eq!(
            cause("[analysis]\nmethod = \"pDelta\"\ngravity = { case = \"G\", factor = 1 }\nlateral = { case = \"G\", factor = 1 }\ntolerance = 1e-6\nmax_iterations = 1\ndisplacement_scale = 1\nrotation_scale = 1\n"),
            "A reference does not exist."
        );
    assert_eq!(
            cause("[[cases]]\nname = \"G\"\n[analysis]\nmethod = \"pDelta\"\ngravity = { case = \"G\" }\nlateral = { case = \"G\", factor = 1 }\ntolerance = 1e-6\nmax_iterations = 1\ndisplacement_scale = 1\nrotation_scale = 1\n"),
            "A required field is missing."
        );
    assert_eq!(
            cause("[options]\nallow_experimental = true\n[analysis]\nmethod = \"consolidation1d\"\ndrainage = \"top\"\noutput_times_s = [0]\ntheta = 1\nmax_step_s = 1\n[[analysis.layers]]\nthickness_m = { value = 1, provenance = \"measured\" }\nelements = 1\n[[analysis.history]]\ntime_s = 1\n[[analysis.history]]\ntime_s = 2\n"),
            "A value is outside the allowed range."
        );
    assert_eq!(
            cause("[options]\nallow_experimental = true\n[analysis]\nmethod = \"soilProfile\"\ndepths_m = [0]\n[[analysis.layers]]\nthickness_m = 1\ngamma_kn_m3 = 18\n"),
            "A value must be a table."
        );
    let wall = |more: &str| {
        cause(&format!(
            "[options]\nallow_experimental = true\n{more}[analysis]\nmethod = \"retainingWalls\"\nwalls = []\ncases = []\n"
        ))
    };
    assert_eq!(
        wall("[[nodes]]\nid = 1\nx = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n"),
        "An analysis of retaining walls requires an empty structural model."
    );
    assert_eq!(
        cause("[options]\nallow_experimental = true\n[analysis]\nmethod = \"retainingWalls\"\nwalls = [{ id = \"W\", heigth = 4 }]\ncases = []\n"),
        "The document contains an unknown key."
    );
    assert_eq!(
        cause("[options]\nallow_experimental = true\n[analysis]\nmethod = \"retainingWalls\"\nwalls = []\n"),
        "A required field is missing."
    );
    assert_eq!(
        cause("[options]\nallow_experimental = true\n[[nodes]]\nid = 1\nx = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n[analysis]\nmethod = \"connections\"\n"),
        "An analysis of connections requires an empty structural model."
    );
    for (method, fields) in [
        ("slopes", ""),
        ("liquefaction", "earthquakes = []\nprofiles = []\n"),
        ("sheetWalls", ""),
        ("siteResponse", "columns = []\nrecords = []\n"),
        (
            "recordSpectrum",
            "records = []\ndamping = []\nperiods = []\n",
        ),
        ("soilTests", ""),
        ("groundImprovement", ""),
        ("soilStructure", "foundations = []\n"),
    ] {
        let ground = |more: &str, own: &str| {
            cause(&format!(
                "[options]\nallow_experimental = true\n{more}[analysis]\nmethod = \"{method}\"\n{fields}{own}"
            ))
        };
        assert_eq!(
            ground(
                "[[nodes]]\nid = 1\nx = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n",
                ""
            ),
            "A geotechnical analysis requires an empty structural model."
        );
        assert_eq!(
            ground("", "walks = []\n"),
            "The document contains an unknown key."
        );
    }
    assert_eq!(
        cause("[options]\nallow_experimental = true\n[[nodes]]\nid = 1\nx = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n[analysis]\nmethod = \"piles\"\n"),
        "An analysis of piles requires an empty structural model."
    );
    assert_eq!(
        cause("[options]\nallow_experimental = true\n[analysis]\nmethod = \"piles\"\ngroups = [{ id = \"G\", columns = [], heads = [] }]\n"),
        "A required field is missing."
    );
    assert_eq!(
        cause("[options]\nallow_experimental = true\n[analysis]\nmethod = \"solids\"\nmesh = { domain = \"solid\", cells = [{ shape = \"hex8\", material = \"rock\", nodes = [[0, 1.5]] }] }\n"),
        "A value has the wrong type."
    );
    let two = r#"{"schema":"engine-input/1","units":"SI","options":{},"model":{"axes":"Z-up","nodes":[],"members":[],"sections":[],"laws":[],"supports":[],"masses":[]},"cases":[],"combinations":[],"analyses":[{"method":"linearStatic"},{"method":"linearStatic"}]}"#;
    assert_eq!(
        json_to_toml(two).unwrap_err().cause,
        "A required field is missing."
    );
    let other = r#"{"schema":"engine-input/1","units":"SI","options":{},"model":{"axes":"Z-up","nodes":[],"members":[],"sections":[],"laws":[],"supports":[],"masses":[]},"cases":[{"name":"G","loads":[]}],"combinations":[],"analyses":[{"method":"pDelta","options":{"gravity":{"case":"G","factor":1},"lateral":{"case":"G","factor":1},"tolerance":1e-6,"max_iterations":1,"displacement_scale":1,"rotation_scale":1,"mode_count":1}}]}"#;
    assert_eq!(
        json_to_toml(other).unwrap_err().cause,
        "The document contains an unknown key."
    );
}

/// TOML writes 1.0 as 1.
fn with_floats(value: &Json) -> Json {
    match value {
        Json::Number(number) => json!(number.as_f64()),
        Json::Array(items) => items.iter().map(with_floats).collect(),
        Json::Object(fields) => {
            let fields = fields.iter().map(|(k, v)| (k.clone(), with_floats(v)));
            Json::Object(fields.collect())
        }
        other => other.clone(),
    }
}

#[test]
fn published_analysis_fixtures_keep_their_branch() {
    for name in [
        "p-delta.json",
        "case-settlements.json",
        "concrete-stations.json",
        "profile-properties.json",
        "rigid-links.json",
        "record-spectrum.json",
        "soil-tests.json",
        "ground-improvement.json",
        "soil-structure.json",
        "base-springs.json",
        "pile-buckling.json",
        "pushover-angle.json",
        "pushover-law-strains.json",
        "edge-moments.json",
        "staged-ties.json",
        "one-document.json",
        "sheet-walls-clay.json",
        "soil-data-origins.json",
        "typed-passive.json",
        "anchored-bars.json",
        "chosen-cuts.json",
        "modal-single-dof.json",
        "response-spectrum.json",
        "sfc010-soil.json",
        "sfc010-consolidation.json",
        "vertical-drains.json",
        "concrete-sections.json",
        "concrete-capacity.json",
        "concrete-walls.json",
        "strips.json",
        "concrete-trusses.json",
        "concrete-slabs.json",
        "foundations.json",
        "combined-foundations.json",
        "strap-corner.json",
        "pile-foundations.json",
        "member-beds.json",
        "footings.json",
        "tower-foundations.json",
        "retaining-walls.json",
        "gravity-walls.json",
        "connections.json",
        "base-plate-anchorage.json",
        "steel-connections.json",
        "steel-connection-paths.json",
        "steel-connection-details.json",
        "cable-network.json",
        "power-lines.json",
        "tanks.json",
        "silos.json",
        "gravity-dams.json",
        "masonry.json",
        "steel-members.json",
        "steel-design.json",
        "load-envelopes.json",
        "connection-design.json",
        "semi-rigid.json",
        "semi-rigid-node.json",
        "masonry-design.json",
        "masonry-confinement.json",
        "masonry-shared-ties.json",
        "masonry-shared-spectrum.json",
        "masonry-infill-push.json",
        "slopes.json",
        "reinforced-slopes.json",
        "earth-dam.json",
        "liquefaction.json",
        "sheet-walls.json",
        "site-response.json",
        "piles.json",
        "solids.json",
        "time-forces.json",
        "harmonic.json",
        "random-vibration.json",
        "moving-loads.json",
        "footfall.json",
        "shell-triangles.json",
        "shell-raft.json",
        "shell-sections.json",
        "raft.json",
        "slab-uplift.json",
        "staged-construction.json",
        "staged-second-order.json",
        "composite-sections.json",
        "slender-steel-sections.json",
        "composite-beams.json",
        "prestressed-design.json",
        "sfc010-cubic.json",
        "sfc010-spring3d.json",
    ] {
        let path = format!(
            "{}/../engine-api/fixtures/input/valid/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let original =
            std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{name}: {error}"));
        let toml =
            json_to_toml(&original).unwrap_or_else(|error| panic!("{name}: {}", error.cause));
        let json =
            toml_to_json(&toml).unwrap_or_else(|error| panic!("{name} back: {}", error.cause));
        assert_eq!(json_to_toml(&json).unwrap(), toml, "{name}");
        let source: Json = serde_json::from_str(&original).unwrap();
        let back: Json = serde_json::from_str(json.trim()).unwrap();
        assert_eq!(back["analyses"], source["analyses"], "{name}");
        assert_eq!(back["options"], source["options"], "{name}");
        for list in [
            "shells",
            "shell_beds",
            "member_beds",
            "shell_materials",
            "shell_sections",
        ] {
            let [back, source] = [&back, &source].map(|d| with_floats(&d["model"][list]));
            assert_eq!(back, source, "{name}");
        }
        for (index, case) in source["cases"].as_array().into_iter().flatten().enumerate() {
            for list in ["shell_temperatures", "varying_loads", "edge_loads"] {
                assert_eq!(back["cases"][index][list], case[list], "{name}");
            }
        }
        assert_eq!(
            back["model"]["rigid_links"], source["model"]["rigid_links"],
            "{name}"
        );
        assert_eq!(
            with_floats(&back["model"]["base_springs"]),
            with_floats(&source["model"]["base_springs"]),
            "{name}"
        );
        assert_eq!(
            back["model"]["edge_moments"], source["model"]["edge_moments"],
            "{name}"
        );
        assert_eq!(back["foundations"], source["foundations"], "{name}");
        assert_eq!(back["model"]["struts"], source["model"]["struts"], "{name}");
        assert_eq!(
            with_floats(&back["concrete_design"]),
            with_floats(&source["concrete_design"]),
            "{name}"
        );
        assert_eq!(back["steel_design"], source["steel_design"], "{name}");
        assert_eq!(
            with_floats(&back["connection_design"]),
            with_floats(&source["connection_design"]),
            "{name}"
        );
        assert_eq!(
            with_floats(&back["masonry_design"]),
            with_floats(&source["masonry_design"]),
            "{name}"
        );
        assert_eq!(back["load_envelopes"], source["load_envelopes"], "{name}");
    }
}

fn alias_body(name_lines: bool) -> String {
    let name = if name_lines { "name = \"A\"\n" } else { "" };
    minimal(&format!(
            "[[nodes]]\nid = 1\n{name}x = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n\
             [sections.S]\nA = 1\n[laws.L]\nE = 1\n\
             [[members]]\nid = 7\n{name}from = 1\nto = 1\nsection = \"S\"\nlaw = \"L\"\n\
             [[springs]]\nid = 8\n{name}nodes = [1]\nkind = \"spring.linear\"\ndof = \"Ux\"\nk = 1\n"
        ))
}

#[test]
fn ids_without_names_convert_as_before() {
    let json = toml_to_json(&alias_body(false)).unwrap();
    let value: Json = serde_json::from_str(json.trim()).unwrap();
    assert_eq!(value["model"]["nodes"][0]["id"], 1);
    assert!(value["model"]["nodes"][0].get("name").is_none());
    assert!(value["model"]["members"][0].get("name").is_none());
    assert!(value["model"]["springs"][0].get("name").is_none());
    let exported = json_to_toml(&json).unwrap();
    assert!(!exported.contains("name ="));
    assert_eq!(toml_to_json(&exported).unwrap(), json);
}

#[test]
fn repeated_names_across_kinds_stay_out_of_engine_json() {
    let named = toml_to_json(&alias_body(true)).unwrap();
    let plain = toml_to_json(&alias_body(false)).unwrap();
    assert_eq!(named, plain);
    let value: Json = serde_json::from_str(named.trim()).unwrap();
    assert!(value["model"]["nodes"][0].get("name").is_none());
    assert!(value["model"]["members"][0].get("name").is_none());
    assert!(value["model"]["springs"][0].get("name").is_none());
    assert!(!json_to_toml(&named).unwrap().contains("name ="));
}

#[test]
fn export_restores_written_names_only_with_idmap() {
    let json = toml_to_json(&alias_body(true)).unwrap();
    let idmap = r#"{"format":"idmap/1","nodes":[{"name":"A","id":1}],"members":[{"name":"A","id":7}],"springs":[{"name":"A","id":8}]}"#;
    let restored = json_to_toml_with_idmap(&json, Some(idmap)).unwrap();
    assert!(restored.contains("  id = 1\n  name = \"A\"\n"));
    assert!(restored.contains("  id = 7\n  name = \"A\"\n"));
    assert!(restored.contains("  id = 8\n  name = \"A\"\n"));
    assert_eq!(toml_to_json(&restored).unwrap(), json);
    let empty = r#"{"format":"idmap/1","nodes":[],"members":[],"springs":[]}"#;
    assert_eq!(
        json_to_toml_with_idmap(&json, Some(empty)).unwrap(),
        json_to_toml(&json).unwrap()
    );
}

#[test]
fn missing_integer_id_is_not_invented() {
    for body in [
            "[[nodes]]\nname = \"SENTINEL_MISSING_9f3a\"\nx = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n",
            "[[nodes]]\nid = 1\nx = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n[sections.S]\nA = 1\n[laws.L]\nE = 1\n[[members]]\nname = \"SENTINEL_MISSING_9f3a\"\nfrom = 1\nto = 1\nsection = \"S\"\nlaw = \"L\"\n",
            "[[nodes]]\nid = 1\nx = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n[[springs]]\nname = \"SENTINEL_MISSING_9f3a\"\nnodes = [1]\nkind = \"spring.linear\"\ndof = \"Ux\"\nk = 1\n",
        ] {
            let failure = failure_of(body);
            assert_eq!(failure.code, "CLI-E-VALIDATION");
            assert_eq!(failure.cause, "A required field is missing.");
            hidden(&failure, "SENTINEL_MISSING_9f3a");
        }
}

#[test]
fn the_same_name_cannot_repeat_inside_one_collection() {
    let failure = failure_of(
            "[[nodes]]\nid = 1\nname = \"SENTINEL_ALIAS_9f3a\"\nx = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n[[nodes]]\nid = 2\nname = \"SENTINEL_ALIAS_9f3a\"\nx = 1\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n",
        );
    assert_eq!(failure.code, "CLI-E-VALIDATION");
    assert_eq!(failure.cause, "An identifier is duplicated.");
    hidden(&failure, "SENTINEL_ALIAS_9f3a");
}

#[test]
fn idmap_does_not_restore_an_unknown_id_or_echo_the_name() {
    let json = toml_to_json(&alias_body(false)).unwrap();
    let idmap = r#"{"format":"idmap/1","nodes":[{"name":"SENTINEL_ALIAS_9f3a","id":99}],"members":[],"springs":[]}"#;
    let failure = json_to_toml_with_idmap(&json, Some(idmap)).unwrap_err();
    assert_eq!(failure.code, "CLI-E-VALIDATION");
    assert_eq!(failure.cause, "A reference does not exist.");
    hidden(&failure, "SENTINEL_ALIAS_9f3a");
}

fn canonical_layout(text: &str) {
    let bytes = text.as_bytes();
    assert_eq!(std::str::from_utf8(bytes).unwrap(), text);
    assert!(bytes.ends_with(b"\n"));
    assert!(!bytes.ends_with(b"\n\n"));
    assert!(!bytes.contains(&b'\r'));
    assert!(!text.contains('\t'));
    for line in text.lines() {
        if line.is_empty() || line.starts_with('[') {
            assert_eq!(line.trim_start(), line, "{line}");
            continue;
        }
        if line.starts_with("format = ") || line.starts_with("units = ") {
            assert_eq!(line.trim_start(), line, "{line}");
            continue;
        }
        assert!(line.starts_with("  ") && !line.starts_with("   "), "{line}");
    }
}

fn position(text: &str, needle: &str) -> usize {
    text.find(needle)
        .unwrap_or_else(|| panic!("missing {needle}"))
}

/// U9: two exports of one model are the same bytes, and a written value stays.
#[test]
fn canonical_export_repeats_bytes_and_keeps_written_values() {
    let source = r#"
            format = "mamut-toml/1"
            units = "SI"

            [options]
            allow_experimental = false

            [defaults]
            dim = "D2"
            dofs = ["Ux"]

            [[nodes]]
            id = 2
            x = 3.5
            y = 1

            [[nodes]]
            id = 1
            x = 0
            y = 0
            z = 0
            dim = "D2"
            dofs = ["Uy", "Ux"]

            [sections.S10]
            A = 4

            [sections.S2]
            A = 5

            [laws.b]
            E = 1

            [laws.a]
            kind = "elastic"
            mode = "both"
            points = [[0, 0], [1, 1]]
            E = 200

            [[members]]
            id = 4
            from = 1
            to = 2
            section = "S2"
            law = "a"
            element = "frame2d.euler_elastic"
            orientation = [0, 0, 1]
            release_i = false
            release_j = true
            winkler = { k = 1.5 }

            [[supports]]
            id = "written-support"
            node = 1
            restrained = ["Uy", "Ux"]

            [[supports]]
            node = 2
            restrained = ["Ux"]

            [[masses]]
            id = "M"
            node = 1
            Rz = 3
            Ux = 4

            [[springs]]
            id = 10
            nodes = [2]
            kind = "spring.linear"
            dof = "Ux"
            k = 5

            [[springs]]
            id = 2
            nodes = [1, 2]
            kind = "spring.linear"
            dof = "Ux"
            k = 8

            [[prescribed]]
            node = 1
            dof = "Ux"
            value = 0

            [[prescribed]]
            node = 2
            dof = "Uy"
            value = 0.25

            [[diaphragms]]
            master = 1
            slaves = [2]

            [[cases]]
            name = "L"

            [[cases.loads]]
            node = 1
            Fy = 2
            Fx = 9

            [[cases]]
            name = "D"

            [[cases.member_loads]]
            member = 4
            force_per_length = [0, -6, 0]
            moment_per_length = [0, 0, 0]

            [combinations.10]
            L = 1
            D = 2

            [combinations.2]
            D = 0.5

            [analysis]
            method = "linearStatic"
        "#;
    let json = toml_to_json(source).unwrap_or_else(|error| panic!("{}", error.cause));
    let value: Json = serde_json::from_str(json.trim()).unwrap();
    assert_eq!(value["options"]["allow_experimental"], false);
    assert_eq!(value["model"]["nodes"][0]["dofs"], json!(["Ux", "Uy"]));
    assert_eq!(value["model"]["members"][0]["release_i"], false);
    assert_eq!(
        value["model"]["members"][0]["element"],
        "frame2d.euler_elastic"
    );

    let first = json_to_toml(&json).unwrap();
    let second = json_to_toml(&json).unwrap();
    assert_eq!(first.as_bytes(), second.as_bytes());
    canonical_layout(&first);
    assert!(first.starts_with("format = \"mamut-toml/1\"\nunits = \"SI\"\n\n[[nodes]]\n"));
    assert!(!first.contains("[defaults]"));
    assert!(first.contains("allow_experimental = false"));
    assert!(first.contains("release_i = false"));
    assert!(first.contains("release_j = true"));
    assert!(first.contains("element = \"frame2d.euler_elastic\""));
    assert!(first.contains("winkler = { k = 1.5 }"));
    assert!(first.contains("x = 3.5"));
    assert!(first.contains("dofs = [\"Ux\", \"Uy\"]"));
    assert!(first.contains("id = \"written-support\""));
    assert!(first.contains("value = 0\n"));
    assert!(first.contains("force_per_length = [0, -6, 0]"));
    assert!(!first.contains("moment_per_length"));

    let markers = [
        "format = ",
        "units = ",
        "[[nodes]]",
        "[sections.S10]",
        "[sections.S2]",
        "[laws.a]",
        "[laws.b]",
        "[[members]]",
        "[[supports]]",
        "[[masses]]",
        "[[springs]]",
        "[[prescribed]]",
        "[[diaphragms]]",
        "[[cases]]",
        "[combinations.2]",
        "[combinations.10]",
        "[analysis]",
        "[options]",
    ];
    let mut last = 0;
    for marker in markers {
        let at = position(&first, marker);
        assert!(at >= last, "{marker}");
        last = at;
    }
    let nodes = between(&first, "[[nodes]]", "[sections.S10]");
    assert!(position(nodes, "id = 1\n") < position(nodes, "id = 2\n"));
    let written = between(nodes, "id = 1\n", "id = 2\n");
    let node_keys = ["id = ", "x = ", "y = ", "z = ", "dim = ", "dofs = "];
    let mut node_at = 0;
    for key in node_keys {
        let at = position(written, key);
        assert!(at >= node_at, "{key}");
        node_at = at;
    }
    let member = between(&first, "[[members]]", "[[supports]]");
    let member_keys = [
        "id = ",
        "from = ",
        "to = ",
        "section = ",
        "law = ",
        "element = ",
        "orientation = ",
        "release_i = ",
        "release_j = ",
        "winkler = ",
    ];
    let mut member_at = 0;
    for key in member_keys {
        let at = position(member, key);
        assert!(at >= member_at, "{key}");
        member_at = at;
    }
    let mass = between(&first, "[[masses]]", "[[springs]]");
    assert!(position(mass, "Ux = ") < position(mass, "Rz = "));
    let springs = between(&first, "[[springs]]", "[[prescribed]]");
    assert!(position(springs, "id = 2\n") < position(springs, "id = 10\n"));
    let load = between(&first, "[[cases.loads]]", "[[cases]]");
    assert!(position(load, "Fx = ") < position(load, "Fy = "));
    assert!(position(&first, "name = \"L\"") < position(&first, "name = \"D\""));
    let combo = between(&first, "[combinations.10]", "[analysis]");
    assert!(position(combo, "D = ") < position(combo, "L = "));

    let again = json_to_toml(&toml_to_json(&first).unwrap()).unwrap();
    assert_eq!(again.as_bytes(), first.as_bytes());
}

#[test]
fn span_loads_and_gradients_survive_the_round_trip() {
    let source = r#"
format = "mamut-toml/1"
units = "SI"
[[nodes]]
id = 1
x = 0
y = 0
z = 0
dim = "D2"
dofs = ["Ux", "Uy", "Rz"]
[[nodes]]
id = 2
x = 4
y = 0
z = 0
dim = "D2"
dofs = ["Ux", "Uy", "Rz"]
[[members]]
id = 1
from = 1
to = 2
section = "s"
law = "elastic"
offset_i = [0.25, 0, 0]
[sections.s]
A = 2
I = 3
[laws.elastic]
E = 200
rho = 0
[[supports]]
id = "a"
node = 1
restrained = ["Ux", "Uy", "Rz"]
[[cases]]
name = "N"
[[cases.member_trapezoidal_loads]]
member = 1
start = 0.25
end = 1
force_per_length_end = [0, -3, 0]
[[cases.member_point_loads]]
member = 1
position = 0.5
force = [1, -2, 0]
[[cases.temperature_loads]]
member = 1
alpha_per_kelvin = 0.5
delta_t_kelvin = 0
gradient_y_kelvin_per_m = 2.5
[analysis]
method = "linearStatic"
"#;
    let json = toml_to_json(source).unwrap();
    let value: Json = serde_json::from_str(json.trim()).unwrap();
    let case = &value["cases"][0];
    assert_eq!(
        case["member_trapezoidal_loads"],
        json!([{"member": 1, "start": 0.25, "end": 1,
                "force_per_length_start": [0, 0, 0], "force_per_length_end": [0, -3, 0]}])
    );
    assert_eq!(
        case["member_point_loads"],
        json!([{"member": 1, "position": 0.5, "force": [1, -2, 0], "moment": [0, 0, 0]}])
    );
    assert_eq!(case["temperature_loads"][0]["gradient_y_kelvin_per_m"], 2.5);
    let toml = json_to_toml(&json).unwrap();
    assert_eq!(toml_to_json(&toml).unwrap(), json);
    assert_eq!(
        value["model"]["members"][0]["offset_i"],
        json!([0.25, 0, 0])
    );
    assert!(!toml.contains("force_per_length_start"));
    for (from, to) in [("position = 0.5\n", ""), ("start = 0.25", "begin = 0.25")] {
        assert!(toml_to_json(&source.replace(from, to)).is_err());
    }
}

#[test]
fn shells_round_trip_with_their_loads() {
    let node = |id: u32, x: u32, y: u32| format!("[[nodes]]\nid = {id}\nx = {x}\ny = {y}\n");
    let source = format!(
        r#"
format = "mamut-toml/1"
units = "SI"
[defaults]
dim = "D3"
dofs = ["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"]
{}{}{}{}
[laws.concrete]
E = 25e9
G = 10e9
[[springs]]
id = 1
nodes = [1]
kind = "spring.linear"
dof = "Uz"
k = 5
[[shells]]
id = 7
nodes = [1, 2, 3, 4]
thickness = 0.25
law = "concrete"
axis = [0, 1, 0]
[[stories]]
id = "P2"
bottom = -1.5
top = 0
[[stories]]
id = "P1"
bottom = 0
top = 3.25
[[groups]]
id = "wall"
members = [1]
shells = [7]
[[groups]]
id = "bed"
members = [1]
[[cases]]
name = "Q"
self_weight = [0, 0, -9.8]
[[cases.surface_loads]]
shell = 7
force_per_area = [0, 0, -5000]
[[cases.pressure_loads]]
shells = [7]
level = 2.5
unit_weight = 9806.65
[[cases.area_loads]]
nodes = [1, 2, 3]
force_per_area = [0, 0, -300]
span = [0, 1, 0]
[[cases]]
name = "EX"
[cases.seismic_load]
direction = [1, 0, 0]
coefficient = 0.125
exponent = 1.5
eccentricity = -0.05
base = 0
torsion_amplification = {{ limit = 1.2, maximum = 2 }}
[[cases.seismic_load.weight]]
case = "Q"
factor = 1
[[cases.seismic_load.weight]]
case = "L"
factor = 0.5
[[cases]]
name = "L"
[analysis]
method = "modal"
mode_count = 1
mass_kind = "lumped"
directions = [[1, 0, 0]]
[analysis.mass_source]
method = "system_case"
case = "Q"
factor = 1
direction = [0, 0, -1]
gravity = 9.8
[[analysis.mass_source.additional_cases]]
case = "L"
factor = 0.25
"#,
        node(1, 0, 0),
        node(2, 2, 0),
        node(3, 2, 1),
        node(4, 0, 1)
    );
    let json = toml_to_json(&source).unwrap();
    let value: Json = serde_json::from_str(json.trim()).unwrap();
    assert_eq!(
        value["model"]["shells"],
        json!([{"id": 7, "nodes": [1, 2, 3, 4], "thickness": 0.25, "law": "concrete",
                "axis": [0, 1, 0]}])
    );
    assert_eq!(
        value["cases"][0]["surface_loads"],
        json!([{"shell": 7, "force_per_area": [0, 0, -5000]}])
    );
    assert_eq!(
        value["cases"][0]["pressure_loads"],
        json!([{"shells": [7], "level": 2.5, "unit_weight": 9806.65}])
    );
    assert_eq!(
        value["cases"][0]["area_loads"],
        json!([{"nodes": [1, 2, 3], "force_per_area": [0, 0, -300], "span": [0, 1, 0]}])
    );
    assert_eq!(value["cases"][0]["self_weight"], json!([0, 0, -9.8]));
    assert_eq!(
        value["cases"][1]["seismic_load"],
        json!({"direction": [1, 0, 0], "coefficient": 0.125, "exponent": 1.5,
                "eccentricity": -0.05, "base": 0,
                "torsion_amplification": {"limit": 1.2, "maximum": 2},
                "weight": [{"case": "Q", "factor": 1}, {"case": "L", "factor": 0.5}]})
    );
    assert_eq!(
        value["analyses"][0]["options"]["mass_source"]["additional_cases"],
        json!([{"case": "L", "factor": 0.25}])
    );
    assert_eq!(
        [&value["model"]["stories"], &value["model"]["groups"]],
        [
            &json!([{"id": "P2", "bottom": -1.5, "top": 0},
                    {"id": "P1", "bottom": 0, "top": 3.25}]),
            &json!([{"id": "wall", "members": [1], "shells": [7]},
                    {"id": "bed", "members": [1]}])
        ]
    );
    assert_eq!(toml_to_json(&json_to_toml(&json).unwrap()).unwrap(), json);
    for (from, to) in [
        ("id = \"P2\"", "id = \"P1\""),
        ("id = \"bed\"", "id = \"wall\""),
        ("shells = [7]", "shells = [1]"),
        ("top = 3.25", ""),
        ("id = 7", "id = 1"),
        ("nodes = [1, 2, 3, 4]", "nodes = [1, 2, 3, 3]"),
        ("nodes = [1, 2, 3, 4]", "nodes = [1, 2, 3, 9]"),
        ("thickness = 0.25", "thickness = 0"),
        ("law = \"concrete\"", "law = \"steel\""),
        ("shell = 7", "shell = 1"),
        ("force_per_area = [0, 0, -5000]", ""),
        ("shells = [7]", "shells = [1]"),
        ("level = 2.5", ""),
        ("nodes = [1, 2, 3]", "nodes = [1, 2, 99]"),
        ("force_per_area = [0, 0, -300]", ""),
        ("self_weight = [0, 0, -9.8]", "self_weight = -9.8"),
        ("case = \"L\"", "case = \"W\""),
        ("exponent = 1.5", ""),
        ("direction = [1, 0, 0]\ncoefficient", "coefficient"),
        ("eccentricity", "eccentric"),
        ("limit = 1.2, ", ""),
    ] {
        assert!(source.contains(from));
        assert!(toml_to_json(&source.replace(from, to)).is_err(), "{to}");
    }
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let from = position(text, start);
    let rest = &text[from..];
    match rest[start.len()..].find(end) {
        Some(to) => &rest[..start.len() + to],
        None => rest,
    }
}

#[test]
fn buckling_linear_round_trip_matches_the_one_element_factor() {
    let source = r#"
format = "mamut-toml/1"
units = "SI"
[options]
allow_experimental = true
[[nodes]]
id = 1
x = 0
y = 0
z = 0
dim = "D2"
dofs = ["Ux", "Uy", "Rz"]
[[nodes]]
id = 2
x = 4
y = 0
z = 0
dim = "D2"
dofs = ["Ux", "Uy", "Rz"]
[[members]]
id = 1
from = 1
to = 2
section = "s"
law = "elastic"
[sections.s]
A = 2
I = 3
[laws.elastic]
E = 200
rho = 0
[[supports]]
id = "a"
node = 1
restrained = ["Ux", "Uy"]
[[supports]]
id = "b"
node = 2
restrained = ["Uy"]
[[cases]]
name = "N"
[[cases.loads]]
node = 2
Fx = -1
[analysis]
method = "buckling.linear"
mode_count = 1
[analysis.reference]
case = "N"
factor = 1
"#;
    let json = toml_to_json(source).unwrap();
    let back = json_to_toml(json.trim()).unwrap();
    let again = toml_to_json(&back).unwrap();
    let first: Json = serde_json::from_str(json.trim()).unwrap();
    let second: Json = serde_json::from_str(again.trim()).unwrap();
    assert_eq!(first["analyses"], second["analyses"]);
    assert_eq!(first["options"]["allow_experimental"], true);
    let outcome = engine_api::run(json.trim(), &engine_api::CancelToken::new(), |_| {});
    assert_eq!(
        outcome.status,
        engine_api::Status::Ok,
        "{}",
        outcome.document
    );
    let document: Json = serde_json::from_str(&outcome.document).unwrap();
    let factor = document["buckling"]["modes"][0]["eigenvalue"]
        .as_f64()
        .unwrap();
    assert!((factor - 450.0).abs() <= 1e-8, "{factor}");
    assert_eq!(
        document["buckling"]["modes"][0]["normalization"],
        "negative_kg"
    );
    assert_eq!(document["modes"], json!([]));
    let missing = toml_to_json(
            "format = \"mamut-toml/1\"\nunits = \"SI\"\n[[cases]]\nname = \"N\"\n[analysis]\nmethod = \"buckling.linear\"\nmode_count = 1\n[analysis.reference]\ncase = \"N\"\nfactor = 1\n",
        )
        .unwrap_err();
    assert_eq!(
        missing.cause,
        "An experimental method requires allow_experimental."
    );
}
#[test]
fn time_history_round_trip_runs_with_the_same_options() {
    let source = r#"
format = "mamut-toml/1"
units = "SI"
[options]
allow_experimental = true
[defaults]
dim = "D2"
dofs = ["Ux", "Uy"]
[[nodes]]
id = 1
x = 0
y = 0
z = 0
[[nodes]]
id = 2
x = 4
y = 0
z = 0
[[members]]
id = 1
from = 1
to = 2
section = "s"
law = "elastic"
element = "truss2d.linear"
[sections.s]
A = 2
[laws.elastic]
E = 200
rho = 0
[[supports]]
id = "a"
node = 1
restrained = ["Ux", "Uy"]
[[supports]]
id = "b"
node = 2
restrained = ["Uy"]
[[cases]]
name = "W"
[[cases.loads]]
node = 2
Fy = -49.05
[analysis]
method = "timeHistory"
mode_count = 1
mass_kind = "lumped"
damping = 0.05
time_step = 0.1
history_nodes = [2]
history_members = [1]
[[analysis.static_loads]]
case = "W"
factor = 1.2
[analysis.mass_source]
method = "masses_from_case"
case = "W"
factor = 1
direction = [0, -1, 0]
gravity = 9.81
[[analysis.motions]]
direction = [1, 0, 0]
accelerations = [0, 1.5, -2]
[[analysis.motions]]
direction = [0, 1, 0]
accelerations = [0, 0, 1]
"#;
    let json = toml_to_json(source).unwrap();
    let again = toml_to_json(&json_to_toml(json.trim()).unwrap()).unwrap();
    let first: Json = serde_json::from_str(json.trim()).unwrap();
    let second: Json = serde_json::from_str(again.trim()).unwrap();
    assert_eq!(first["analyses"], second["analyses"]);
    let options = &first["analyses"][0]["options"];
    assert_eq!(options["motions"][0]["accelerations"][2], -2);
    assert_eq!(options["history_nodes"], json!([2]));
    assert_eq!(options["history_members"], json!([1]));
    assert_eq!(
        options["static_loads"],
        json!([{"case": "W", "factor": 1.2}])
    );
    let outcome = engine_api::run(json.trim(), &engine_api::CancelToken::new(), |_| {});
    let document: Json = serde_json::from_str(&outcome.document).unwrap();
    let history = &document["time_history"]["nodes"][0]["displacements"];
    assert_eq!(history.as_array().map(Vec::len), Some(3), "{document}");
    for (from, to) in [
        ("damping = 0.05", "damping = 1"),
        ("time_step = 0.1", "time_step = 0"),
        ("history_nodes = [2]", "history_nodes = [-2]"),
        ("history_members = [1]", "history_members = [1.5]"),
        ("factor = 1.2", "factor = \"1.2\""),
        ("case = \"W\"\nfactor = 1.2", "case = \"X\"\nfactor = 1.2"),
        ("allow_experimental = true", "allow_experimental = false"),
    ] {
        assert!(toml_to_json(&source.replace(from, to)).is_err(), "{to}");
    }
}
fn restrained_truss() -> String {
    minimal(
        r#"
            [defaults]
            dim = "D2"
            dofs = ["Ux", "Uy"]

            [[nodes]]
            id = 1
            x = 0
            y = 0

            [[nodes]]
            id = 2
            x = 2
            y = 0

            [[nodes]]
            id = 3
            x = 4
            y = 0

            [sections.s]
            A = 4

            [laws.elastic]
            E = 8
            rho = 0

            [[members]]
            id = 1
            from = 1
            to = 2
            section = "s"
            law = "elastic"
            element = "truss2d.linear"

            [[members]]
            id = 2
            from = 2
            to = 3
            section = "s"
            law = "elastic"
            element = "truss2d.linear"

            [[supports]]
            node = 1
            restrained = ["Ux", "Uy"]

            [[supports]]
            node = 2
            restrained = ["Ux", "Uy"]

            [[supports]]
            node = 3
            restrained = ["Uy"]

            [[cases]]
            name = "T"

            [[cases.temperature_loads]]
            member = 1
            alpha_per_kelvin = 0.5
            delta_t_kelvin = 3

            [[cases]]
            name = "D"
            "#,
    )
}

#[test]
fn pushover_of_fibers_round_trip_runs_with_the_same_curve() {
    let source = r#"
format = "mamut-toml/1"
units = "SI"
[options]
allow_experimental = true
[defaults]
dim = "D2"
dofs = ["Ux", "Uy", "Rz"]
[[nodes]]
id = 1
x = 0
y = 0
z = 0
[[nodes]]
id = 2
x = 0
y = 3
z = 0
[[members]]
id = 1
from = 1
to = 2
section = "s"
law = ""
element = "frame2d.fiber"
[sections.s]
[[sections.s.patches]]
law = "c"
y = [-0.2, 0.2]
z = [-0.15, 0.15]
strips = 10
[[sections.s.bars]]
law = "a"
area = 1e-3
y = -0.15
[[sections.s.bars]]
law = "a"
area = 2e-3
y = 0.15
[laws.c]
kind = "concrete.parabolic"
fc = 28e6
ec0 = 0.002
fcu = 5.6e6
ecu = 0.008
[laws.a]
kind = "steel.bilinear_kinematic"
E = 200e9
fy = 420e6
b = 0.01
[[supports]]
id = "a"
node = 1
restrained = ["Ux", "Uy", "Rz"]
[[cases]]
name = "G"
[[cases.loads]]
node = 2
Fy = -2e5
[[cases]]
name = "H"
[[cases.loads]]
node = 2
Fx = 1e3
[analysis]
method = "pushover"
lateral = "H"
control = { node = 2, dof = "Ux" }
targets = [0.02, -0.02]
step = 0.01
second_order = true
tolerance = 1e-8
max_iterations = 25
[[analysis.gravity]]
case = "G"
factor = 1.2
"#;
    let json = toml_to_json(source).unwrap();
    let again = toml_to_json(&json_to_toml(json.trim()).unwrap()).unwrap();
    let first: Json = serde_json::from_str(json.trim()).unwrap();
    let second: Json = serde_json::from_str(again.trim()).unwrap();
    assert_eq!(first["analyses"], second["analyses"]);
    assert_eq!(first["model"], second["model"]);
    let fibers = &first["model"]["sections"][0]["fibers"];
    assert_eq!(fibers["patches"][0]["z"], json!([-0.15, 0.15]));
    assert_eq!(fibers["bars"][1]["area"], json!(2e-3));
    let outcome = engine_api::run(json.trim(), &engine_api::CancelToken::new(), |_| {});
    let document: Json = serde_json::from_str(&outcome.document).unwrap();
    let steps = &document["pushover"]["steps"];
    assert_eq!(steps.as_array().map(Vec::len), Some(7), "{document}");
    // Unequal bars: the two directions do not resist the same.
    let resists = |i: usize| steps[i]["lateral_force"].as_f64().unwrap();
    assert!(resists(2) > 0.0 && resists(6) < 0.0);
    assert!((resists(2) + resists(6)).abs() > 1e3);
}
#[test]
fn fibers_of_any_shape_round_trip() {
    let source = include_str!("../../../engine-api/fixtures/input/valid/pushover-space.json");
    let toml = json_to_toml(source).unwrap();
    assert!(toml.contains("[[sections.L.polygons]]"), "{toml}");
    let first: Json = serde_json::from_str(source).unwrap();
    let second: Json = serde_json::from_str(toml_to_json(&toml).unwrap().trim()).unwrap();
    let fibers = |document: &Json| document["model"]["sections"][0]["fibers"].clone();
    for key in ["polygons", "circles", "crushing_length"] {
        assert_eq!(fibers(&first)[key], fibers(&second)[key], "{key}");
    }
    assert_eq!(fibers(&second)["bars"][1]["z"], json!(-0.15));
    assert_eq!(fibers(&second)["torsion"].as_f64(), Some(2e7));
    assert_eq!(second["model"]["members"][0]["element"], "frame3d.fiber");
}
#[test]
fn pushover_of_a_building_round_trips() {
    let source = include_str!("../../../engine-api/fixtures/input/valid/pushover-building.json");
    let toml = json_to_toml(source).unwrap();
    let second: Json = serde_json::from_str(toml_to_json(&toml).unwrap().trim()).unwrap();
    let options = &second["analyses"][0]["options"];
    assert_eq!(options["lateral_pattern"]["mode_count"], 4);
    assert_eq!(options["performance"]["fit"]["secant"], 0.6);
    assert_eq!(options["performance"]["spectrum"]["pairs"][1][0], 0.15);
    assert_eq!(options["states"], json!([0.05]));
    assert!(options.get("lateral").is_none());
}

#[test]
fn isolators_round_trip() {
    let source = include_str!("../../../engine-api/fixtures/input/valid/isolated-building.json");
    let first: Json = serde_json::from_str(source).unwrap();
    let toml = json_to_toml(source).unwrap();
    assert!(toml.contains("[[isolators]]"));
    let fast = source.replace(
        "\"max_iterations\": 25",
        "\"max_iterations\": 25, \"ritz_tolerance\": 0.02",
    );
    let fast = toml_to_json(&json_to_toml(&fast).unwrap()).unwrap();
    let fast: Json = serde_json::from_str(fast.trim()).unwrap();
    assert_eq!(
        fast["analyses"][0]["options"]["nonlinear"]["ritz_tolerance"],
        0.02
    );
    let second: Json = serde_json::from_str(toml_to_json(&toml).unwrap().trim()).unwrap();
    let [a, b] = [&first, &second].map(|d| d["model"]["isolators"].as_array().unwrap());
    assert_eq!(a.len(), b.len());
    for (a, b) in a.iter().zip(b) {
        assert_eq!((&a["kind"], &a["nodes"]), (&b["kind"], &b["nodes"]));
        for key in [
            "stiffness",
            "initial_stiffness",
            "strength",
            "radius",
            "friction",
        ] {
            assert_eq!(
                a.get(key).and_then(Json::as_f64),
                b.get(key).and_then(Json::as_f64)
            );
        }
    }
}

#[test]
fn nonlinear_history_round_trip() {
    let source = include_str!("../../../engine-api/fixtures/input/valid/nonlinear-history.json");
    let toml = json_to_toml(source).unwrap();
    let second: Json = serde_json::from_str(toml_to_json(&toml).unwrap().trim()).unwrap();
    let options = &second["analyses"][0]["options"];
    assert_eq!(options["nonlinear"]["max_iterations"], 25);
    assert_eq!(options["nonlinear"]["dampers"][0]["exponent"], 0.4);
    assert_eq!(options["direct"]["alpha"], -0.05);

    // The states, the groups, the limit, and the damping too.
    for source in [
        include_str!("../../../engine-api/fixtures/input/valid/nonlinear-history-states.json"),
        include_str!("../../../engine-api/fixtures/input/valid/nonlinear-history-damping.json"),
    ] {
        let first: Json = serde_json::from_str(source).unwrap();
        let toml = json_to_toml(source).unwrap();
        let second: Json = serde_json::from_str(toml_to_json(&toml).unwrap().trim()).unwrap();
        let own = |document: &Json| {
            let options = &document["analyses"][0]["options"];
            assert!(options["nonlinear"]["histories"]["hinges"].is_array());
            [&options["nonlinear"], &options["direct"]].map(with_floats)
        };
        assert_eq!(own(&second), own(&first));
    }
}

#[test]
fn reinforced_shells_round_trip() {
    let source = include_str!("../../../engine-api/fixtures/input/valid/pushover-wall.json");
    let toml = json_to_toml(source).unwrap();
    let second: Json = serde_json::from_str(toml_to_json(&toml).unwrap().trim()).unwrap();
    let wall = &second["model"]["shell_sections"][0]["reinforced"];
    assert_eq!(wall["concrete"]["fracture_energy"].as_f64(), Some(120.0));
    assert_eq!(wall["bars"][1]["z"], -0.07);
}

#[test]
fn hinges_round_trip_with_their_members() {
    let source = include_str!("../../../engine-api/fixtures/input/valid/pushover-hinges.json");
    let first: Json = serde_json::from_str(source).unwrap();
    let toml = json_to_toml(source).unwrap();
    let second: Json = serde_json::from_str(toml_to_json(&toml).unwrap().trim()).unwrap();
    let hinges = |document: &Json| document["model"]["hinges"].clone();
    assert_eq!(
        hinges(&second)[1]["capacity"][0]["about_y"],
        json!([320000, 260000])
    );
    assert_eq!(
        hinges(&first)[0]["curve_y"][2],
        hinges(&second)[0]["curve_y"][2]
    );
    assert_eq!(second["model"]["members"][2]["hinge_j"], "viga");
}
#[test]
fn uniform_temperature_round_trip_recovers_the_fixed_end_axial() {
    let json = toml_to_json(&restrained_truss()).unwrap();
    let value: Json = serde_json::from_str(json.trim()).unwrap();
    assert_eq!(value["cases"][0]["temperature_loads"][0]["member"], 1);
    assert_eq!(
        value["cases"][0]["temperature_loads"][0]["alpha_per_kelvin"],
        0.5
    );
    assert_eq!(
        value["cases"][0]["temperature_loads"][0]["delta_t_kelvin"],
        3
    );
    assert!(value["cases"][1].get("temperature_loads").is_none());
    let toml = json_to_toml(&json).unwrap();
    let again = toml_to_json(&toml).unwrap();
    assert_eq!(
        engine_api::input_sha256(json.trim()).unwrap(),
        engine_api::input_sha256(again.trim()).unwrap()
    );
    assert!(toml.find("[[cases.temperature_loads]]").unwrap() > toml.find("name = \"T\"").unwrap());
    let outcome = engine_api::run(json.trim(), &engine_api::CancelToken::new(), |_| {});
    assert_eq!(
        outcome.status,
        engine_api::Status::Ok,
        "{}",
        outcome.document
    );
    let document: Json = serde_json::from_str(&outcome.document).unwrap();
    // Hand product 8*4*0.5*3 = 48. Heating is compression. Provenance ENG-LOAD-TEMP-972.
    assert_eq!(
        document["cases"][0]["members"][0]["stations"][0]["forces_local"][0],
        -48.0
    );
    assert_eq!(document["cases"][0]["nodes"][0]["reactions"][0], 48.0);
    assert_eq!(document["cases"][0]["nodes"][1]["reactions"][0], -48.0);
    assert_eq!(document["cases"][0]["nodes"][2]["displacements"][0], 0.0);
    assert_eq!(
        document["cases"][1]["members"][0]["stations"][0]["forces_local"][0],
        0.0
    );
}

#[test]
fn uniform_temperature_rejects_unknown_keys_duplicates_and_nonfinite() {
    let broken = |extra: &str| {
        restrained_truss().replace(
            "alpha_per_kelvin = 0.5\n            delta_t_kelvin = 3\n",
            extra,
        )
    };
    assert_eq!(
        toml_to_json(&broken(
            "alpha_per_kelvin = 0.5\n            delta_t_kelvin = 3\n            gradient = 1\n"
        ))
        .unwrap_err()
        .cause,
        "The document contains an unknown key."
    );
    assert_eq!(
        toml_to_json(&broken("alpha_per_kelvin = 0.5\n"))
            .unwrap_err()
            .cause,
        "A required field is missing."
    );
    assert_eq!(
        toml_to_json(&restrained_truss().replace("member = 1\n", "member = 9\n"))
            .unwrap_err()
            .cause,
        "A reference does not exist."
    );
    let duplicated = restrained_truss().replace(
            "delta_t_kelvin = 3\n",
            "delta_t_kelvin = 3\n\n            [[cases.temperature_loads]]\n            member = 1\n            alpha_per_kelvin = 0.5\n            delta_t_kelvin = 1\n",
        );
    assert_eq!(
        toml_to_json(&duplicated).unwrap_err().cause,
        "An identifier is duplicated."
    );
    assert_eq!(
        toml_to_json(&broken(
            "alpha_per_kelvin = inf\n            delta_t_kelvin = 3\n"
        ))
        .unwrap_err()
        .code,
        "ENG-E-0008"
    );
}

#[test]
fn profiles_and_load_points_round_trip() {
    let source = r#"
format = "mamut-toml/1"
units = "SI"
[[nodes]]
id = 1
x = 0
y = 0
z = 0
dim = "D3"
dofs = ["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"]
[[nodes]]
id = 2
x = 6
y = 0
z = 0
dim = "D3"
dofs = ["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"]
[[members]]
id = 1
from = 1
to = 2
section = "beam"
law = "steel"
orientation = [0, -1, 0]
load_point = [0.15, 0]
[[members]]
id = 2
from = 1
to = 2
section = "tee"
law = "steel"
orientation = [0, -1, 0]
[sections.beam]
Iz = 7.2e-5
profile = { kind = "i_section", height = 0.3, flange_width = 0.15, flange_thickness = 0.0107, web_thickness = 0.0071 }
[sections.tee.profile]
kind = "plates"
plates = [
  { from = [-0.1, 0], to = [0.1, 0], thickness = 0.01 },
  { from = [0.105, -0.1], to = [0.105, 0.1], thickness = 0.01 },
]
[laws.steel]
E = 210e9
G = 81e9
rho = 7850
[[supports]]
id = "a"
node = 1
restrained = ["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"]
[[cases]]
name = "N"
[[cases.member_loads]]
member = 1
force_per_length = [0, 0, -2000]
moment_per_length = [0, 0, 0]
[analysis]
method = "linearStatic"
"#;
    let (json, _) = round_trip(source);
    let model = &json["model"];
    assert_eq!(model["members"][0]["load_point"], json!([0.15, 0]));
    assert_eq!(model["sections"][0]["profile"]["kind"], "i_section");
    assert_eq!(
        model["sections"][0]["properties"],
        json!([{"name": "Iz", "value": 7.2e-5}])
    );
    let plates = &model["sections"][1]["profile"]["plates"];
    assert_eq!(plates[1]["to"], json!([0.105, 0.1]));
    let outcome = engine_api::run(&json.to_string(), &engine_api::CancelToken::new(), |_| {});
    let document = &outcome.document;
    assert_eq!(outcome.status, engine_api::Status::Ok, "{document}");
    for (from, to) in [
        ("load_point = [0.15, 0]", "load_point = [0.15]"),
        ("height = 0.3,", "depth = 0.3,"),
    ] {
        assert!(toml_to_json(&source.replace(from, to)).is_err());
    }
}
