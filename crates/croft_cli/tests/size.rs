//! `croft size` on small projects written to a temporary folder: when it
//! fails, for a CI job to catch.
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

/// A function that calls itself is a `croft check` error, so `croft size`
/// stops there on every target, with or without `memory`, naming it.
#[test]
fn stops_at_a_function_that_calls_itself() {
    let folder = project("recursion", RECURSIVE);

    for target in ["small", "desktop"] {
        let output = croft_size(&folder, target);
        let errors = String::from_utf8_lossy(&output.stderr).into_owned();

        assert_eq!(output.status.code(), Some(1), "{errors}");
        assert!(output.stdout.is_empty(), "{errors}");
        assert!(
            errors.contains(
                "error: function `down` calls itself, so the stack it needs has no known size, \
                 and every program's stack needs one; use a loop instead"
            ),
            "{errors}"
        );
    }

    fs::remove_dir_all(&folder).ok();
}
