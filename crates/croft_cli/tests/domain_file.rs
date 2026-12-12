//! Which files a project reads: with `domain` in `croft.toml`, the file it
//! names and the files declaring the contexts its domain lists; without it,
//! every file in the folder. `node_modules` is never read.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The domain, listing only `Greeter`.
const SITE: &str = "\
domain Application {
  contexts { Greeter }
  import { greet } from Greeter
  calls { Console }
} = {
  Console.print(greet())
}
";

/// The context the domain lists.
const GREETER: &str = "\
context Greeter {
  export { greet }

  fn greet(): String where Length(0, 12) = \"Hello, World\"
}
";

/// A second program, kept as text the site shows: checked together with
/// the site, its domain is one too many.
const SAMPLE: &str = "\
context Sample {
  fn one(): Int = 1
}

domain Showcase {
  contexts { Sample }
} = {
}
";

/// A context laid out as `croft fmt` wouldn't.
const UNFORMATTED: &str = "context   Greeter {\n    fn one(): Int = 1\n}\n";

/// Writes `files`, each a path from the project folder and its text, to a
/// fresh folder named after `name`.
fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("croft_cli_domain_{name}_{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();

    for (path, text) in files {
        let path = folder.join(path);
        fs::create_dir_all(path.parent().expect("a folder")).unwrap();
        fs::write(path, text).unwrap();
    }

    folder
}

/// A `croft.toml` whose `[package]` has `domain` written as given.
fn manifest(domain: &str) -> String {
    format!("[package]\nname = \"site\"\ndomain = {domain}\n\n[target.desktop]\n")
}

/// Runs a `croft` command on `path` with the given arguments.
fn croft(command: &str, path: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_croft"))
        .arg(command)
        .arg(path)
        .args(arguments)
        .env_remove("CC")
        .output()
        .expect("croft runs")
}

/// What a command wrote to standard error.
fn errors(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn reads_the_domain_file_and_the_contexts_it_lists() {
    let manifest = manifest("\"site.croft\"");
    let folder = project(
        "listed",
        &[
            ("croft.toml", &manifest),
            ("site.croft", SITE),
            ("app/greeter.croft", GREETER),
            ("samples/showcase.croft", SAMPLE),
            ("node_modules/package/showcase.croft", SAMPLE),
        ],
    );

    let checked = croft("check", &folder, &[]);

    assert!(checked.status.success(), "{}", errors(&checked));
    assert!(String::from_utf8_lossy(&checked.stdout).contains("Checked 3 files"));
    fs::remove_dir_all(folder).ok();
}

#[test]
fn reads_a_listed_context_that_doesnt_parse_and_shows_its_error() {
    let manifest = manifest("\"site.croft\"");
    let broken = GREETER.replace("= \"Hello, World\"", "= ");
    let folder = project(
        "broken",
        &[
            ("croft.toml", &manifest),
            ("site.croft", SITE),
            ("app/greeter.croft", &broken),
        ],
    );

    let checked = croft("check", &folder, &[]);

    assert!(!checked.status.success());
    assert!(
        errors(&checked).contains("greeter.croft"),
        "{}",
        errors(&checked)
    );
    fs::remove_dir_all(folder).ok();
}

#[test]
fn reads_the_whole_folder_without_a_domain_file_but_never_node_modules() {
    let folder = project(
        "whole",
        &[
            (
                "croft.toml",
                "[package]\nname = \"site\"\n\n[target.desktop]\n",
            ),
            ("site.croft", SITE),
            ("app/greeter.croft", GREETER),
            ("node_modules/package/showcase.croft", SAMPLE),
        ],
    );

    let checked = croft("check", &folder, &[]);
    assert!(checked.status.success(), "{}", errors(&checked));

    fs::write(folder.join("app/showcase.croft"), SAMPLE).unwrap();
    let checked = croft("check", &folder, &[]);

    assert!(!checked.status.success());
    assert!(
        errors(&checked).contains("a program has one domain"),
        "{}",
        errors(&checked)
    );
    fs::remove_dir_all(folder).ok();
}

#[test]
fn says_when_the_domain_file_is_missing_or_has_no_domain() {
    let manifest = manifest("\"site.croft\"");
    let folder = project(
        "missing",
        &[("croft.toml", &manifest), ("app/greeter.croft", GREETER)],
    );

    let checked = croft("check", &folder, &[]);

    assert!(!checked.status.success());
    assert!(
        errors(&checked).contains(
            "croft.toml names `site.croft` as its `domain`, but there's no `site.croft` in"
        ),
        "{}",
        errors(&checked)
    );

    fs::write(
        folder.join("site.croft"),
        GREETER.replace("Greeter", "Other"),
    )
    .unwrap();
    let checked = croft("check", &folder, &[]);

    assert!(!checked.status.success());
    assert!(
        errors(&checked).contains(
            "`site.croft`, which croft.toml names as its `domain`, doesn't declare a `domain`"
        ),
        "{}",
        errors(&checked)
    );
    fs::remove_dir_all(folder).ok();
}

#[test]
fn keeps_the_domain_file_inside_the_project() {
    for (name, written) in [
        ("parent", "../site.croft"),
        ("absolute", "/site.croft"),
        ("empty", ""),
    ] {
        let manifest = manifest(&format!("\"{written}\""));
        let folder = project(
            name,
            &[
                ("croft.toml", &manifest),
                ("site.croft", SITE),
                ("app/greeter.croft", GREETER),
            ],
        );

        let checked = croft("check", &folder, &[]);

        assert!(!checked.status.success(), "{name}");
        assert!(
            errors(&checked).contains(&format!(
                "`domain` names `{written}`, which isn't a file inside the project: name one such as `site.croft`"
            )),
            "{name}: {}",
            errors(&checked)
        );
        fs::remove_dir_all(folder).ok();
    }
}

#[test]
fn formats_only_the_domains_program() {
    let manifest = manifest("\"site.croft\"");
    let folder = project(
        "formatting",
        &[
            ("croft.toml", &manifest),
            ("site.croft", SITE),
            ("app/greeter.croft", UNFORMATTED),
            (
                "samples/showcase.croft",
                UNFORMATTED.replace("Greeter", "Sample").as_str(),
            ),
        ],
    );

    let formatted = croft("fmt", &folder, &[]);

    assert!(formatted.status.success(), "{}", errors(&formatted));
    assert_ne!(
        fs::read_to_string(folder.join("app/greeter.croft")).unwrap(),
        UNFORMATTED
    );
    assert_eq!(
        fs::read_to_string(folder.join("samples/showcase.croft")).unwrap(),
        UNFORMATTED.replace("Greeter", "Sample")
    );
    fs::remove_dir_all(folder).ok();
}
