//! Tests that requests get the same answers the `croft` command gives.

use serde_json::{json, Value};

use crate::handle_request;

/// The hello world program.
const HELLO: &str = r#"context Greeter {
  export { greet }

  fn greet(): String where Length(0, 12) = {
    "Hello, World"
  }
}

context Application {
  import { greet } from Greeter

  service Main {
    fn run(): Unit {
      calls { Console }
    } = {
      let output = greet()

      Console.print(output) // Hello, World
    }
  }
}
"#;

/// A `croft.toml` for `HELLO`, whose desktop target starts at `Main.run`.
const HELLO_MANIFEST: &str =
    "[package]\nname = \"hello\"\n\n[target.desktop]\nmain = \"Application.Main.run\"\n";

/// A program that gets a page through `Std.Http`, which `CurlHttp` serves.
const FETCH: &str = r#"context Fetch {
  import { Http, HttpError } from Std.Http
  import { to_text } from Std.Text

  service Talk {
    fn run(): Result<Unit, HttpError> {
      calls { Http, Console }
    } = {
      let page = Http.get("http://localhost/hello", [:])?
      Console.print(page.body.to_text())
    }
  }
}
"#;

/// A `croft.toml` for `FETCH`, whose test target binds `CurlHttp`.
const FETCH_MANIFEST: &str = "[package]\nname = \"fetch\"\n\n[target.test]\nmain = \"Fetch.Talk.run\"\n\n[target.test.adapters]\nHttp = \"CurlHttp\"\n";

/// A program that breaks a constraint at line 11.
const CLINIC: &str = r#"context Clinic {
  // Never more than can safely be given at once.
  constraint Overdose(mg: Int, max: Int) = mg <= max

  fn give(mg: Int where Overdose(4000)): Int = mg

  service Treatment {
    fn treat() = {
      // error: `give` is given `5000` for `mg`,
      // which breaks `Overdose(4000)`
      let given = give(5000)
    }
  }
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
    assert_eq!(response["contexts"], 2);
}

#[test]
fn a_broken_constraint_is_rendered_as_croft_check_prints_it() {
    let response = send(json!({
        "command": "check",
        "files": [{ "name": "main.croft", "text": CLINIC }],
    }));

    // What `croft check main.croft` prints for this program.
    let expected = "\
main.croft:11:24: error: `give` is given `5000` for `mg`, which breaks `Overdose(4000)`
   |
11 |       let given = give(5000)
   |                        ^";

    assert_eq!(response["ok"], false);
    assert_eq!(response["summary"], "1 error found");

    let diagnostics = response["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(diagnostics.len(), 1, "{response}");
    assert_eq!(diagnostics[0]["file"], "main.croft");
    assert_eq!(diagnostics[0]["line"], 11);
    assert_eq!(diagnostics[0]["column"], 24);
    assert_eq!(diagnostics[0]["rendered"], expected);
}

#[test]
fn a_diagnostic_about_the_default_croft_toml_has_no_file() {
    let source = "context App {\n import { FileError } from Std.Files\n service Main { fn run(): Unit {\n  calls { Files } from Std.Files\n } = {\n  let found = Files.exists(\"x\")\n} }\n}\n";

    let response = send(json!({
        "command": "check",
        "files": [{ "name": "main.croft", "text": source }],
    }));

    // What `croft check main.croft` prints for this program.
    let expected = "\
error: target `desktop` has no adapter for port `Files`
  note: there is no croft.toml, so the program has one `desktop` target with no adapters and no `main`; add a croft.toml to change that";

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
        "files": [{ "name": "main.croft", "text": "context A {\nfn f(): Int = 1\n}\n" }],
    }));

    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(response["text"], "context A {\n  fn f(): Int = 1\n}\n");
}

#[test]
fn format_reports_a_parse_error_in_the_named_file() {
    let response = send(json!({
        "command": "format",
        "files": [
            { "name": "main.croft", "text": HELLO },
            { "name": "broken.croft", "text": "context {" },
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
}

#[test]
fn several_targets_need_one_named() {
    let manifest = "[package]\nname = \"hello\"\n\n[target.desktop]\nmain = \"Application.Main.run\"\n\n[target.other]\nmain = \"Application.Main.run\"\n";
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
