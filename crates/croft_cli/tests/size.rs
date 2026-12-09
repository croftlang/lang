//! `croft size` on small projects written to a temporary folder: what it
//! prints about the whole program and when it fails, for a CI job to catch.
//! None of them set `cc`, so no C compiler is needed.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

/// A program whose `down` calls itself, so its stack has no limit.
const RECURSIVE: &str = "\
context Count {
  export { Start }

  fn down(n: Int): Int = {
    if n <= 0 {
      0
    }
    1 + down(n - 1)
  }

  service Start {
    fn run(): Int = down(10)
  }
}

domain Counter {
  contexts { Count }
  import { Start } from Count
} = {
  let left = Start.run()
}
";

/// A `croft.toml` with a target that has `memory`, and one that doesn't.
const MANIFEST: &str = "\
[package]
name = \"counter\"

[target.small]
memory = 32000

[target.desktop]
";

/// Writes a project with one source file, `app.croft`, and `croft.toml` to
/// a fresh folder.
fn project(name: &str, source: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("croft_cli_size_{name}_{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("app.croft"), source).unwrap();
    fs::write(folder.join("croft.toml"), MANIFEST).unwrap();

    folder
}

/// Runs `croft size` on a folder for one target.
fn croft_size(folder: &PathBuf, target: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_croft"))
        .arg("size")
        .arg(folder)
        .args(["--target", target])
        .env_remove("CC")
        .output()
        .expect("croft runs")
}

/// A target with `memory` can't fit a stack with no limit, so `croft size`
/// fails and names the functions that call round in a loop, in order.
#[test]
fn fails_when_a_target_with_memory_has_recursion() {
    let folder = project("recursion_memory", RECURSIVE);

    let output = croft_size(&folder, "small");
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();

    fs::remove_dir_all(&folder).ok();

    assert_eq!(output.status.code(), Some(1), "{errors}");
    assert_eq!(
        errors,
        "error: the program's stack on `small` has no limit, so it can't be checked against \
         its memory of 32000, since these calls go round in a loop: `Count_down` > \
         `Count_down`. Write it as a loop instead, so the stack has a size\n"
    );
}

/// With no `memory` there's nothing to fit, so a stack with no limit is
/// only a note in the report.
#[test]
fn reports_recursion_without_failing_when_there_is_no_memory() {
    let folder = project("recursion_no_memory", RECURSIVE);

    let output = croft_size(&folder, "desktop");
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();

    fs::remove_dir_all(&folder).ok();

    assert!(output.status.success(), "{printed}");
    assert!(printed.contains("these calls go round in a loop: Count_down > Count_down."));
}
