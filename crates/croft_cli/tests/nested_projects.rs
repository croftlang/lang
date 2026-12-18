//! A folder below a project that has its own `croft.toml` is a project of
//! its own: here a package keeps an example program in `examples/demo`,
//! which uses the package by `path = "../.."`. The package doesn't read the
//! example's files, and the example runs. Running is skipped where there's
//! no C compiler.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The package `money`, with an example program in `examples/demo`.
const FILES: [(&str, &str); 4] = [
    (
        "croft.toml",
        "[package]\nname = \"money\"\nversion = \"0.1.0\"\n",
    ),
    (
        "rates.croft",
        "context Rates {\n  export { rate }\n\n  fn rate(): Int = 5\n}\n",
    ),
    (
        "examples/demo/croft.toml",
        "[package]\nname = \"demo\"\n\n[dependencies]\nmoney = { path = \"../..\" }\n\n[target.desktop]\n",
    ),
    ("examples/demo/demo.croft", DEMO),
];

/// The example: it prices three things at the package's rate. Its layout
/// is one `croft fmt` would change, so formatting the package shows
/// whether the example was touched.
const DEMO: &str = "\
context Till {
  import { rate } from Money.Rates
  export {Checkout}

  service Checkout {
    export { run }

    fn run() {
      calls { Console }
    } = {
      Console.print(\"{rate() * 3}\")
    }
  }
}

domain Shop {
  contexts {
    Till uses Money.Rates
  }

  import { Checkout } from Till
} = {
  Checkout.run()
}
";

/// A fresh folder holding the package and its example.
fn package_with_an_example(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("croft_cli_nested_{name}_{}", std::process::id()));
    fs::remove_dir_all(&root).ok();

    for (file, text) in FILES {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    root
}

/// Runs `croft` with `arguments` in `folder`, with `CC` unset.
fn croft(arguments: &[&str], folder: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_croft"))
        .args(arguments)
        .current_dir(folder)
        .env_remove("CC")
        .output()
        .expect("croft runs")
}

/// What a command wrote to standard output and standard error.
fn printed(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// Whether a C compiler named `cc` is installed.
fn has_c_compiler() -> bool {
    Command::new("cc")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Checking the package reads its own file and none of the example's.
#[test]
fn a_package_leaves_out_an_example_with_its_own_croft_toml() {
    let root = package_with_an_example("check");

    let checked = croft(&["check", "."], &root);
    let (out, errors) = printed(&checked);

    assert!(checked.status.success(), "{out}{errors}");
    assert!(!out.contains("demo"), "{out}");
    assert!(!errors.contains("demo"), "{errors}");

    fs::remove_dir_all(root).ok();
}

/// The example finds its own files, though the package it uses holds
/// its folder, and runs with the package's contexts built in.
#[test]
fn an_example_inside_a_package_runs() {
    let root = package_with_an_example("run");
    let demo = root.join("examples/demo");

    let checked = croft(&["check", "."], &demo);
    let (out, errors) = printed(&checked);
    assert!(checked.status.success(), "{out}{errors}");

    if !has_c_compiler() {
        fs::remove_dir_all(root).ok();
        return;
    }

    let ran = croft(&["run", "."], &demo);
    let (out, errors) = printed(&ran);

    assert!(ran.status.success(), "{errors}");
    assert_eq!(out, "15\n");

    fs::remove_dir_all(root).ok();
}

/// `croft fmt` at the package's folder leaves the example alone, and
/// formats it when run in the example's own folder.
#[test]
fn formatting_a_package_leaves_its_example_alone() {
    let root = package_with_an_example("fmt");
    let demo = root.join("examples/demo/demo.croft");

    let formatted = croft(&["fmt", "."], &root);
    let (_, errors) = printed(&formatted);

    assert!(formatted.status.success(), "{errors}");
    assert_eq!(fs::read_to_string(&demo).unwrap(), DEMO);

    let formatted = croft(&["fmt", "."], &root.join("examples/demo"));
    let (_, errors) = printed(&formatted);

    assert!(formatted.status.success(), "{errors}");
    assert!(fs::read_to_string(&demo)
        .unwrap()
        .contains("export { Checkout }"));

    fs::remove_dir_all(root).ok();
}
