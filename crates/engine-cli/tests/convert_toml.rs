// SPDX-License-Identifier: AGPL-3.0-only

//! `mamut-engine convert` for the mamut-toml/1 structural core.

#[path = "support/schema.rs"]
mod schema;

use std::io::{self, Cursor, Write};

use engine_cli::EngineCli;
use serde_json::Value;

const TOML: &str = "\
format = \"mamut-toml/1\"
units = \"SI\"

[[nodes]]
id = 1
x = 0
y = 0
z = 0
dim = \"D2\"
dofs = [\"Ux\"]

[analysis]
method = \"linearStatic\"
";

fn invoke(args: &[&str], stdin: &[u8]) -> (u8, Vec<u8>, Vec<u8>) {
    let args: Vec<String> = args.iter().copied().map(str::to_string).collect();
    let mut stdin = Cursor::new(stdin);
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = EngineCli::new(None).run(&args, &mut stdin, &mut stdout, &mut stderr);
    (code, stdout, stderr)
}

fn error_of(args: &[&str], stdin: &[u8]) -> (u8, Value, String, Vec<u8>) {
    let (code, stdout, stderr) = invoke(args, stdin);
    assert!(stdout.is_empty(), "stdout was not empty: {stdout:?}");
    let envelope = schema::assert_error_stream(&stderr, i32::from(code));
    let text = String::from_utf8(stderr.clone()).unwrap();
    (code, envelope, text, stderr)
}

#[test]
fn convert_round_trip_and_direction_flags() {
    let (code, json, stderr) = invoke(
        &["--timeout", "30", "convert", "--input", "-"],
        TOML.as_bytes(),
    );
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    assert_eq!(json.last(), Some(&b'\n'));
    let value: Value = serde_json::from_slice(&json[..json.len() - 1]).unwrap();
    assert_eq!(value["schema"], "engine-input/1");
    assert_eq!(value["model"]["nodes"][0]["id"], 1);
    assert!(value["model"]["masses"].as_array().unwrap().is_empty());
    assert!(value.get("prescribed").is_none());

    let (forced, forced_json, forced_err) = invoke(
        &["convert", "--to", "json", "--input", "-"],
        TOML.as_bytes(),
    );
    assert_eq!(forced, 0);
    assert!(forced_err.is_empty());
    assert_eq!(forced_json, json);

    let (toml_code, toml, toml_err) = invoke(&["convert", "--input", "-"], &json);
    assert_eq!(toml_code, 0);
    assert!(toml_err.is_empty());
    assert!(std::str::from_utf8(&toml)
        .unwrap()
        .starts_with("format = \"mamut-toml/1\"\n"));

    let (explicit, explicit_toml, explicit_err) =
        invoke(&["convert", "--to", "toml", "--input", "-"], &json);
    assert_eq!(explicit, 0);
    assert!(explicit_err.is_empty());
    assert_eq!(explicit_toml, toml);

    let (back, back_json, back_err) = invoke(&["convert", "--to", "json", "--input", "-"], &toml);
    assert_eq!(back, 0);
    assert!(back_err.is_empty());
    assert_eq!(
        engine_api::input_sha256(std::str::from_utf8(&json).unwrap().trim()).unwrap(),
        engine_api::input_sha256(std::str::from_utf8(&back_json).unwrap().trim()).unwrap()
    );
}

#[test]
fn convert_accepts_mass_load_spring_and_prescribed() {
    let source = format!(
        "{TOML}[[masses]]\nid = \"m\"\nnode = 1\nUx = 2\n[[springs]]\nid = 4\nnodes = [1]\nkind = \"spring.linear\"\ndof = \"Ux\"\nk = 5\n[[prescribed]]\nnode = 1\ndof = \"Ux\"\nvalue = 0\n[[diaphragms]]\nmaster = 1\nslaves = [1]\n[[cases]]\nname = \"D\"\n[[cases.loads]]\nnode = 1\nFx = 3\n[combinations.D]\nD = 1\n"
    );
    let (code, json, stderr) = invoke(&["convert", "--input", "-"], source.as_bytes());
    assert_eq!(code, 0, "{}", String::from_utf8_lossy(&stderr));
    assert!(stderr.is_empty());
    let value: Value = serde_json::from_slice(&json[..json.len() - 1]).unwrap();
    assert_eq!(value["model"]["masses"][0]["values"][0]["dof"], "Ux");
    assert_eq!(value["model"]["springs"][0]["kind"], "spring.linear");
    assert_eq!(value["model"]["prescribed"][0]["value"], 0);
    assert_eq!(value["model"]["diaphragms"][0]["master"], 1);
    assert_eq!(value["cases"][0]["loads"][0]["values"][0]["value"], 3);
    assert_eq!(value["combinations"][0]["id"], "D");

    let (toml_code, toml, toml_err) = invoke(&["convert", "--to", "toml", "--input", "-"], &json);
    assert_eq!(toml_code, 0, "{}", String::from_utf8_lossy(&toml_err));
    let (back, back_json, back_err) = invoke(&["convert", "--to", "json", "--input", "-"], &toml);
    assert_eq!(back, 0, "{}", String::from_utf8_lossy(&back_err));
    assert_eq!(
        engine_api::input_sha256(std::str::from_utf8(&json).unwrap().trim()).unwrap(),
        engine_api::input_sha256(std::str::from_utf8(&back_json).unwrap().trim()).unwrap()
    );
}

#[test]
fn usage_document_and_unsupported_keep_the_registered_contract() {
    let (code, envelope, _, _) = error_of(&["convert"], b"");
    assert_eq!(code, 2);
    assert_eq!(envelope["code"], "CLI-E-USAGE");
    assert_eq!(envelope["operation"], "cli");
    assert!(envelope.get("engineResults").is_none());

    for args in [
        ["convert", "--input=x"].as_slice(),
        ["convert", "--to", "yaml", "--input", "-"].as_slice(),
        ["convert", "--", "--input", "-"].as_slice(),
        ["convert", "--input", "-file"].as_slice(),
        ["convert", "--input", "-", "--input", "-"].as_slice(),
        ["convert", "--idmap=map.json", "--input", "-"].as_slice(),
        [
            "convert", "--to", "json", "--idmap", "map.json", "--input", "-",
        ]
        .as_slice(),
        ["convert", "--idmap", "-", "--to", "toml", "--input", "-"].as_slice(),
    ] {
        let (code, envelope, _, _) = error_of(args, b"");
        assert_eq!(code, 2);
        assert_eq!(envelope["code"], "CLI-E-USAGE");
        assert_eq!(envelope["operation"], "cli");
    }

    let missing = std::env::temp_dir().join("SENTINEL_MISSING_9f3a.toml");
    let _ = std::fs::remove_file(&missing);
    let (code, envelope, text, _) = error_of(
        &[
            "convert",
            "--input",
            missing.to_str().expect("temp path is unicode"),
        ],
        b"",
    );
    assert_eq!(code, 2);
    assert_eq!(envelope["code"], "CLI-E-DOCUMENT");
    assert_eq!(envelope["operation"], "cli");
    assert!(!text.contains("SENTINEL_MISSING_9f3a"));
    assert!(envelope.get("engineResults").is_none());

    let (code, envelope, text, _) = error_of(&["convert", "--input", "-"], &[0xff]);
    assert_eq!(code, 2);
    assert_eq!(envelope["code"], "CLI-E-DOCUMENT");
    assert_eq!(
        envelope["diagnostics"][0]["cause"],
        "The document is not valid UTF-8."
    );
    assert!(!text.contains("\\xff") && !text.contains("0xff"));

    let (code, envelope, text, _) = error_of(&["convert", "--input", "-"], b"=\n");
    assert_eq!(code, 2);
    assert_eq!(envelope["code"], "CLI-E-DOCUMENT");
    assert_eq!(envelope["diagnostics"][0]["code"], "CLI-E-DOCUMENT");
    assert_eq!(
        envelope["diagnostics"][0]["cause"],
        "The TOML document is invalid."
    );
    assert_eq!(envelope["hint"], "line 1, column 1");
    assert_eq!(envelope["diagnostics"][0]["hint"], "line 1, column 1");
    assert!(envelope["pointer"].is_null());
    assert!(!text.contains('='));

    let deep_key = format!("{} = 1\n", ["a"; 81].join("."));
    let (code, envelope, text, _) = error_of(&["convert", "--input", "-"], deep_key.as_bytes());
    assert_eq!(code, 2);
    assert_eq!(envelope["code"], "CLI-E-DOCUMENT");
    assert!(envelope["hint"].is_null());
    assert!(envelope["diagnostics"][0]["hint"].is_null());
    assert!(!text.contains("line "));

    let bad = "format = \"mamut-toml/2\"\nunits = \"SI\"\n[analysis]\nmethod = \"linearStatic\"\n";
    let (code, envelope, _, _) = error_of(&["convert", "--input", "-"], bad.as_bytes());
    assert_eq!(code, 3);
    assert_eq!(envelope["code"], "CLI-E-UNSUPPORTED");
    assert_eq!(envelope["outcome"], "unsupported");
    assert_eq!(envelope["operation"], "cli");
    assert!(envelope.get("engineResults").is_none());
}

#[test]
fn stderr_does_not_repeat_sentinels() {
    let bodies = [
        "SENTINEL_KEY_9f3a = 1\n",
        "[engine]\nraw = \"SENTINEL_ENGINE_9f3a\"\n",
        "[[nodes]]\nid = \"SENTINEL_TYPE_9f3a\"\nx = 0\ny = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n",
        "[[nodes]]\nid = 1\nx = 0\ny = 0\nz = 0\ndim = \"D2\"\ndofs = [\"Ux\"]\n[[supports]]\nnode = 1\ntype = \"SENTINEL_PIN_9f3a\"\n",
        "SENTINEL_DUPKEY_9f3a = 1\nSENTINEL_DUPKEY_9f3a = 2\n",
    ];
    for body in bodies {
        let source = format!(
            "format = \"mamut-toml/1\"\nunits = \"SI\"\n{body}\n[analysis]\nmethod = \"linearStatic\"\n"
        );
        let (code, envelope, text, _) = error_of(&["convert", "--input", "-"], source.as_bytes());
        assert_eq!(code, 2, "{text}");
        assert_eq!(envelope["operation"], "cli");
        assert!(envelope.get("engineResults").is_none());
        for sentinel in [
            "SENTINEL_KEY_9f3a",
            "SENTINEL_ENGINE_9f3a",
            "SENTINEL_TYPE_9f3a",
            "SENTINEL_PIN_9f3a",
            "SENTINEL_DUPKEY_9f3a",
        ] {
            if body.contains(sentinel) {
                assert!(!text.contains(sentinel), "{text}");
            }
        }
    }
}

#[test]
fn write_failure_is_internal_and_other_commands_stay_put() {
    struct BrokenWriter;
    impl Write for BrokenWriter {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let mut stderr = Vec::new();
    let code = EngineCli::new(None).run(
        &["convert".into(), "--input".into(), "-".into()],
        &mut Cursor::new(TOML.as_bytes()),
        &mut BrokenWriter,
        &mut stderr,
    );
    assert_eq!(code, 70);
    let envelope = schema::assert_error_stream(&stderr, 70);
    assert_eq!(envelope["code"], "CLI-E-INTERNAL");
    assert_eq!(envelope["operation"], "cli");
    assert_eq!(
        envelope["diagnostics"][0]["cause"],
        "The output could not be written."
    );

    let (code, stdout, stderr) = invoke(&["describe", "--json"], b"");
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    assert!(stdout.starts_with(b"{"));
    let description: Value = serde_json::from_slice(&stdout[..stdout.len() - 1]).unwrap();
    assert_eq!(description["engineId"], "mamut-engine");

    let (code, stdout, _) = invoke(&["validate", "--input", "-"], TOML.as_bytes());
    assert_ne!(code, 0);
    assert!(!String::from_utf8_lossy(&stdout).contains("\"schema\":\"engine-input/1\""));
}

#[test]
fn optional_names_round_trip_only_with_idmap() {
    let source = "\
format = \"mamut-toml/1\"
units = \"SI\"

[[nodes]]
id = 1
name = \"A\"
x = 0
y = 0
z = 0
dim = \"D2\"
dofs = [\"Ux\"]

[sections.S]
A = 1

[laws.L]
E = 1

[[members]]
id = 7
name = \"A\"
from = 1
to = 1
section = \"S\"
law = \"L\"

[[springs]]
id = 8
name = \"A\"
nodes = [1]
kind = \"spring.linear\"
dof = \"Ux\"
k = 1

[analysis]
method = \"linearStatic\"
";
    let (code, json, stderr) = invoke(
        &["convert", "--to", "json", "--input", "-"],
        source.as_bytes(),
    );
    assert_eq!(code, 0, "{}", String::from_utf8_lossy(&stderr));
    let value: Value = serde_json::from_slice(&json[..json.len() - 1]).unwrap();
    assert!(value["model"]["nodes"][0].get("name").is_none());
    assert!(value["model"]["members"][0].get("name").is_none());
    assert!(value["model"]["springs"][0].get("name").is_none());
    assert_eq!(value["model"]["nodes"][0]["id"], 1);
    assert_eq!(value["model"]["members"][0]["id"], 7);
    assert_eq!(value["model"]["springs"][0]["id"], 8);

    let (plain_code, plain, plain_err) =
        invoke(&["convert", "--to", "toml", "--input", "-"], &json);
    assert_eq!(plain_code, 0, "{}", String::from_utf8_lossy(&plain_err));
    let plain_text = String::from_utf8(plain).unwrap();
    assert!(!plain_text.contains("name ="));

    let idmap = "{\"format\":\"idmap/1\",\"nodes\":[{\"name\":\"A\",\"id\":1}],\"members\":[{\"name\":\"A\",\"id\":7}],\"springs\":[{\"name\":\"A\",\"id\":8}]}\n";
    let path = std::env::temp_dir().join(format!("mamut-idmap-06-{}.json", std::process::id()));
    std::fs::write(&path, idmap).unwrap();
    let (named_code, named, named_err) = invoke(
        &[
            "convert",
            "--to",
            "toml",
            "--idmap",
            path.to_str().expect("temp path is unicode"),
            "--input",
            "-",
        ],
        &json,
    );
    let _ = std::fs::remove_file(&path);
    assert_eq!(named_code, 0, "{}", String::from_utf8_lossy(&named_err));
    let named_text = String::from_utf8(named).unwrap();
    assert!(named_text.contains("  id = 1\n  name = \"A\"\n"));
    assert!(named_text.contains("  id = 7\n  name = \"A\"\n"));
    assert!(named_text.contains("  id = 8\n  name = \"A\"\n"));

    let missing =
        std::env::temp_dir().join(format!("SENTINEL_IDMAP_9f3a-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&missing);
    let (missing_code, envelope, text, _) = error_of(
        &[
            "convert",
            "--to",
            "toml",
            "--idmap",
            missing.to_str().expect("temp path is unicode"),
            "--input",
            "-",
        ],
        &json,
    );
    assert_eq!(missing_code, 2);
    assert_eq!(envelope["code"], "CLI-E-DOCUMENT");
    assert!(!text.contains("SENTINEL_IDMAP_9f3a"));
}

#[test]
fn run_and_validate_take_toml_and_give_the_same_result() {
    let (_, json, _) = invoke(&["convert", "--input", "-"], CANTILEVER.as_bytes());
    let from_json = invoke(&["run", "--input", "-"], &json);
    assert_eq!(from_json.0, 0, "{}", String::from_utf8_lossy(&from_json.2));
    assert_eq!(
        invoke(&["run", "--input", "-"], CANTILEVER.as_bytes()),
        from_json
    );
    // By its name, although it has no `format` yet: the message is about TOML.
    let path = std::env::temp_dir().join(format!("mamut-{}.toml", std::process::id()));
    std::fs::write(&path, CANTILEVER).unwrap();
    let source = path.to_str().unwrap();
    assert_eq!(invoke(&["run", "--input", source], b""), from_json);
    std::fs::write(&path, CANTILEVER.replacen("format", "formt", 1)).unwrap();
    let (code, envelope, ..) = error_of(&["run", "--input", source], b"");
    std::fs::remove_file(&path).unwrap();
    assert_eq!(code, 2);
    assert_eq!(envelope["code"], "CLI-E-VALIDATION");

    assert_eq!(
        invoke(&["validate", "--input", "-"], CANTILEVER.as_bytes()).0,
        0
    );
    let broken = CANTILEVER.replace("y = 0\n", "y = = 0\n");
    let (code, report, stderr) = invoke(&["validate", "--input", "-"], broken.as_bytes());
    assert_eq!((code, stderr.is_empty()), (2, true));
    let report: Value = serde_json::from_slice(&report).unwrap();
    assert_eq!(report["status"], "invalid");
    assert_eq!(report["diagnostics"][0]["code"], "CLI-E-DOCUMENT");
    assert!(report["diagnostics"][0]["hint"].is_string(), "{report}");
}

const CANTILEVER: &str = r#"format = "mamut-toml/1"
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

[sections.beam]
A = 0.01
I = 8e-5

[laws.steel]
E = 200e9
rho = 0

[[members]]
id = 1
from = 1
to = 2
section = "beam"
law = "steel"

[[supports]]
node = 1
restrained = ["Ux", "Uy", "Rz"]

[[cases]]
name = "Q"
[[cases.loads]]
node = 2
Fy = -12e3

[analysis]
method = "linearStatic"
"#;
