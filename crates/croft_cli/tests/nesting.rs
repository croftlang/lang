//! `croft check` and `croft compile` on code nested as deep as the parser
//! allows, and deeper: every step must finish without running out of stack.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

/// A `croft.toml` with one target, `desktop`.
const MANIFEST: &str = "\
[package]
name = \"deep\"

[target.desktop]
";

/// A program whose functions nest `depth` brackets, chain `depth` operators
/// and nest `guards` guards.
fn program(depth: usize, guards: usize) -> String {
    let brackets = format!("{}x{}", "(".repeat(depth), ")".repeat(depth));
    let chain = vec!["x"; depth + 1].join(" + ");
    let opened = "    if x > 0 {\n".repeat(guards);
    let closed = "    }\n".repeat(guards);

    format!(
        "\
context Deep {{
  export {{ brackets, chain, guards }}

  fn brackets(x: Int): Int = {brackets}

  fn chain(x: Int): Int = {chain}

  fn guards(x: Int): Int = {{
{opened}    1
{closed}    2
  }}
}}

domain Application {{
  contexts {{ Deep }}
  import {{ brackets, chain, guards }} from Deep
  calls {{ Console }}
}} = {{
  Console.print((brackets(1) + chain(1) + guards(1)).to_string())
}}
"
    )
}

/// A fresh project folder holding `source`.
fn project(name: &str, source: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("croft_cli_nesting_{name}_{}", std::process::id()));

    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("croft.toml"), MANIFEST).unwrap();
    fs::write(folder.join("main.croft"), source).unwrap();

    folder
}

/// Runs `croft <command>` in `folder`.
fn croft(command: &str, folder: &PathBuf, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_croft"))
        .arg(command)
        .arg(".")
        .args(arguments)
        .current_dir(folder)
        .output()
        .expect("croft runs")
}

/// Everything `croft` printed.
fn printed(output: &Output) -> String {
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();

    text.push_str(&String::from_utf8_lossy(&output.stderr));
    text
}

#[test]
fn checks_and_compiles_code_nested_as_deep_as_allowed() {
    let folder = project("deepest", &program(256, 254));

    let checked = croft("check", &folder, &[]);
    assert!(checked.status.success(), "{}", printed(&checked));

    let compiled = croft("compile", &folder, &["--target", "desktop"]);
    assert!(compiled.status.success(), "{}", printed(&compiled));

    fs::remove_dir_all(&folder).ok();
}

/// A function whose parameter is a list type nested `depth` levels deep.
fn nested_types(depth: usize) -> String {
    let ty = format!("{}Int{}", "List<".repeat(depth), ">".repeat(depth));

    format!(
        "\\
context Deep {{
  export {{ first }}

  fn first(x: {ty}): Int = 1
}}

domain Application {{
  contexts {{ Deep }}
}} = {{
}}
"
    )
}

#[test]
fn sizes_types_nested_as_deep_as_allowed_without_slowing_down() {
    // Sizing a nested type once took twice as long for each level, so this
    // never finished.
    let folder = project("nested-types", &nested_types(256));
    let started = std::time::Instant::now();
    let compiled = croft("compile", &folder, &["--target", "desktop"]);

    assert!(started.elapsed().as_secs() < 20, "{}", printed(&compiled));
    assert!(
        !printed(&compiled).contains("panicked"),
        "{}",
        printed(&compiled)
    );
}

#[test]
fn reports_code_nested_too_deep_instead_of_running_out_of_stack() {
    for (name, depth, guards) in [("brackets", 3000, 1), ("guards", 1, 3000)] {
        let folder = project(name, &program(depth, guards));

        let checked = croft("check", &folder, &[]);

        assert_eq!(checked.status.code(), Some(1), "{}", printed(&checked));
        assert!(
            printed(&checked).contains("nested more than 256 levels deep"),
            "{}",
            printed(&checked)
        );

        fs::remove_dir_all(&folder).ok();
    }
}
