//! `croft size` on a Commodore 64 target built with cc65's `cl65`, which
//! reads the code and static data from the map file `cl65 -m` writes.
//!
//! Opt in with a cc65 in `CC65_HOME`, as CI's cc65 job does; the tests are
//! skipped where it isn't set.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

/// A program that prints one line, as the C64 runs it.
const SPIKE: &str = "\
module spike

import { print } from std.console

fn main() {
  print(\"Leith\")
}
";

/// The cc65 to build with, from `CC65_HOME`, or nothing when it isn't set.
fn cc65_home() -> Option<PathBuf> {
    let Some(home) = std::env::var_os("CC65_HOME").map(PathBuf::from) else {
        eprintln!("skipping: CC65_HOME isn't set");
        return None;
    };

    assert!(
        home.join("bin/cl65").exists(),
        "CC65_HOME is {}, but it has no bin/cl65",
        home.display()
    );

    Some(home)
}

/// Writes the program and a `croft.toml` whose `c64` target builds with
/// `cl65 -t c64` and has `memory` bytes free, to a fresh folder.
fn project(name: &str, memory: u32) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("croft_cli_size_cc65_{name}_{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("spike.croft"), SPIKE).unwrap();
    fs::write(
        folder.join("croft.toml"),
        format!(
            "[package]\nname = \"spike\"\n\n[target.c64]\nmain = \"spike.main\"\n\
             cc = \"cl65 -t c64\"\nmemory = {memory}\nstack = 256\n"
        ),
    )
    .unwrap();

    folder
}

/// Runs `croft size` on a folder for the `c64` target, with cc65's
/// programs on the `PATH`.
fn croft_size(folder: &PathBuf, home: &PathBuf) -> Output {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut paths = vec![home.join("bin")];
    paths.extend(std::env::split_paths(&path));

    Command::new(env!("CARGO_BIN_EXE_croft"))
        .arg("size")
        .arg(folder)
        .args(["--target", "c64"])
        .env("CC65_HOME", home)
        .env("PATH", std::env::join_paths(paths).unwrap())
        .output()
        .expect("croft runs")
}

/// The number in the Program table's row called `name`.
fn row(printed: &str, name: &str) -> i64 {
    printed
        .lines()
        .find_map(|line| {
            let rest = line.strip_prefix(name)?;

            rest.trim().parse::<i64>().ok()
        })
        .unwrap_or_else(|| panic!("no `{name}` row in:\n{printed}"))
}

/// `croft size` builds with `cl65`, reads the code and static data from
/// its map, and sets them against the target's `memory`.
#[test]
fn measures_a_c64_program_built_with_cl65() {
    let Some(home) = cc65_home() else {
        return;
    };

    let folder = project("fits", 38000);
    let output = croft_size(&folder, &home);
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();

    assert!(
        output.status.success(),
        "{printed}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        printed.contains(
            "Code and static data are measured by building with `cl65 -t c64`, and include the C library."
        ),
        "{printed}"
    );

    let code = row(&printed, "Code");
    let data = row(&printed, "Static data");
    let total = row(&printed, "Total");

    // The C library alone takes over a kilobyte, and printing needs some
    // static data for its files.
    assert!(code > 1000, "{printed}");
    assert!(data > 0, "{printed}");
    assert_eq!(row(&printed, "Free"), 38000 - total, "{printed}");

    fs::remove_dir_all(&folder).ok();
}

/// A program bigger than the target's `memory` fails, saying by how much.
#[test]
fn fails_when_a_c64_program_is_over_its_memory() {
    let Some(home) = cc65_home() else {
        return;
    };

    let folder = project("over", 1000);
    let output = croft_size(&folder, &home);
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();

    assert_eq!(output.status.code(), Some(1), "{errors}");
    assert!(
        errors.contains("bytes on `c64`, ") && errors.contains(" more than its memory of 1000"),
        "{errors}"
    );

    fs::remove_dir_all(&folder).ok();
}
