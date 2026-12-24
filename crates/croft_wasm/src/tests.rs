//! Tests that requests get the same answers the `croft` command gives.

use serde_json::{json, Value};

use crate::handle_request;

/// The hello world program.
const HELLO: &str = r#"import { print } from std.console

fn greet(): String & Length(0, 12) {
  "Hello, World"
}

@io
fn run(): Unit {
  let output = greet()

  print(output) // Hello, World
}
"#;

/// A `croft.toml` for `HELLO`, whose desktop target starts at `Main.run`.
const HELLO_MANIFEST: &str =
    "[package]\nname = \"hello\"\n\n[target.desktop]\nmain = \"hello.run\"\n";

/// A program that gets a page through `std.http`, which `CurlHttp` serves.
const FETCH: &str = r#"module fetch

import { print } from std.console
  import { HttpError, get } from std.http
  import { to_text } from std.text

  fn run(): Result<Unit, HttpError> {
    let page = get("http://localhost/hello", [:])?
    print(page.body.to_text())
  }
"#;

/// A `croft.toml` for `FETCH`, whose test target fills `std.http`'s client
/// ports with `std.curl_http` by default.
const FETCH_MANIFEST: &str = "[package]\nname = \"fetch\"\n\n[target.test]\nmain = \"fetch.run\"\n";

/// A program that breaks a constraint at line 11.
const CLINIC: &str = r#"module clinic
// Never more than can safely be given at once.
@constraint
fn Overdose(mg: Int, max: Int): Bool { mg <= max }

fn give(mg: Int & Overdose(4000)): Int { mg }

fn treat() {
  // error: `give` is given `5000` for `mg`,
  // which breaks `Overdose(4000)`
  let given = give(5000)
}
"#;

/// Sends `request` and reads the response.
fn send(request: Value) -> Value {
    serde_json::from_str(&handle_request(&request.to_string())).expect("the response is JSON")
}

/// The names of the files in a `compile` response.
fn file_names(response: &Value) -> Vec<&str> {
    (response["files"].as_array().expect("files"))
        .iter()
        .map(|file| file["name"].as_str().expect("a name"))
        .collect()
}

#[test]
fn hello_world_compiles_for_desktop() {
    let response = send(json!({
        "command": "compile",
        "files": [
            { "name": "main.croft", "text": HELLO },
            { "name": "croft.toml", "text": HELLO_MANIFEST },
        ],
        "target": null,
    }));

    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(response["target"], "desktop");
    assert_eq!(response["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(response["diagnostics"], json!([]));
    assert_eq!(response["summary"], Value::Null);
    assert_eq!(response["error"], Value::Null);
    assert_eq!(response["links"], json!([]));

    let names = file_names(&response);
    assert!(names.contains(&"program.c"), "{names:?}");
    assert!(names.contains(&"croft.h"), "{names:?}");

    let program = (response["files"].as_array().unwrap().iter())
        .find(|file| file["name"] == "program.c")
        .unwrap();
    assert!(program["contents"]
        .as_str()
        .unwrap()
        .contains("Hello, World"));
}

#[test]
fn hello_world_checks_without_croft_toml() {
    let response = send(json!({
        "command": "check",
        "files": [{ "name": "main.croft", "text": HELLO }],
    }));

    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(response["modules"], 1);
    assert!(response.get("contexts").is_none(), "{response}");
}

#[test]
fn a_broken_constraint_is_rendered_as_croft_check_prints_it() {
    let response = send(json!({
        "command": "check",
        "files": [{ "name": "main.croft", "text": CLINIC }],
    }));

    // What `croft check main.croft` prints for this program.
    let expected = "\
main.croft:11:20: error: `give` is given `5000` for `mg`, which breaks `Overdose(4000)`
   |
11 |   let given = give(5000)
   |                    ^";

    assert_eq!(response["ok"], false);
    assert_eq!(response["summary"], "1 error found");

    let diagnostics = response["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(diagnostics.len(), 1, "{response}");
    assert_eq!(diagnostics[0]["file"], "main.croft");
    assert_eq!(diagnostics[0]["line"], 11);
    assert_eq!(diagnostics[0]["column"], 20);
    assert_eq!(diagnostics[0]["rendered"], expected);
}

#[test]
fn a_diagnostic_about_the_default_croft_toml_has_no_file() {
    let source = "module app\n@port\nfn talk()\n@io\nfn main(): Unit {\n  talk()\n}\n";

    let response = send(json!({
        "command": "check",
        "files": [{ "name": "main.croft", "text": source }],
    }));

    // What `croft check main.croft` prints for this program.
    let expected = "\
error: target `desktop` doesn't say what fills port `app.talk`: add a line such as `app.talk = \"<module>.<adapter>\"` under `[target.desktop.adapters]`
  note: there's no croft.toml, so the program has one `desktop` target that starts at `main` and fills standard ports with the standard adapters; add a croft.toml to change that";

    assert_eq!(response["ok"], false);
    assert_eq!(response["diagnostics"][0]["file"], Value::Null);
    assert_eq!(response["diagnostics"][0]["rendered"], expected);
}

#[test]
fn compiling_a_broken_program_gives_diagnostics_and_no_files() {
    let response = send(json!({
        "command": "compile",
        "files": [{ "name": "main.croft", "text": CLINIC }],
    }));

    assert_eq!(response["ok"], false);
    assert_eq!(response["diagnostics"].as_array().unwrap().len(), 1);
    assert_eq!(response["files"], json!([]));
}

#[test]
fn format_lays_out_the_first_file() {
    let response = send(json!({
        "command": "format",
        "files": [{ "name": "main.croft", "text": "module a\n  fn f(): Int { 1 }\n" }],
    }));

    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(response["text"], "module a\nfn f(): Int { 1 }\n");
}

#[test]
fn format_reports_a_parse_error_in_the_named_file() {
    let response = send(json!({
        "command": "format",
        "files": [
            { "name": "main.croft", "text": HELLO },
            { "name": "broken.croft", "text": "fn {" },
        ],
        "file": "broken.croft",
    }));

    assert_eq!(response["ok"], false);
    assert_eq!(response["diagnostics"][0]["file"], "broken.croft");
    assert!(response["diagnostics"][0]["rendered"]
        .as_str()
        .unwrap()
        .starts_with("broken.croft:1:"));
}

#[test]
fn malformed_json_fails_without_panicking() {
    let response: Value = serde_json::from_str(&handle_request("{ not json")).unwrap();

    assert_eq!(response["ok"], false);
    assert!(response["error"].as_str().unwrap().contains("isn't valid"));
}

#[test]
fn an_unknown_command_fails() {
    let response = send(json!({ "command": "launch", "files": [] }));

    assert_eq!(response["ok"], false);
    assert!(response["error"].as_str().unwrap().contains("`launch`"));
}

#[test]
fn version_gives_the_compiler_version() {
    let response = send(json!({ "command": "version" }));

    assert_eq!(response["ok"], true);
    assert_eq!(response["version"], env!("CARGO_PKG_VERSION"));
}

#[test]
fn a_program_using_curl_http_must_link_libcurl() {
    let response = send(json!({
        "command": "compile",
        "files": [
            { "name": "fetch.croft", "text": FETCH },
            { "name": "croft.toml", "text": FETCH_MANIFEST },
        ],
    }));

    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(response["links"], json!(["-lcurl"]));
    assert!(file_names(&response).contains(&"croft_http.c"));
    assert!(file_names(&response).contains(&"croft_http.h"));
}

#[test]
fn several_targets_need_one_named() {
    let manifest = "[package]\nname = \"hello\"\n\n[target.desktop]\nmain = \"hello.run\"\n\n[target.other]\nmain = \"hello.run\"\n";
    let files = json!([
        { "name": "main.croft", "text": HELLO },
        { "name": "croft.toml", "text": manifest },
    ]);

    let unnamed = send(json!({ "command": "compile", "files": files }));
    let named = send(json!({ "command": "compile", "files": files, "target": "other" }));

    assert_eq!(unnamed["ok"], false);
    assert_eq!(
        unnamed["error"],
        "choose a target with `--target`; croft.toml has: desktop, other"
    );
    assert_eq!(named["ok"], true, "{named}");
    assert_eq!(named["target"], "other");
}
