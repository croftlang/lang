//! `croft compile`, `croft run` and `croft size` on a program whose stack
//! is over its target's `stack`, or over the 1 MiB a target gets when it
//! sets none. They fail before any C compiler runs, so none is needed.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

/// A program whose `work` keeps a copy of a list of up to `LENGTH` strings
/// on the stack, so its stack grows with `LENGTH`.
const SOURCE: &str = "\
context Probe {
  fn work(items: List<String> where Length(0, LENGTH)): Int = items.reverse().length()

  service Start {
    fn run(): Unit {
      calls { Arguments, Console }
    } = {
      Console.print(work(Arguments.all()).to_string())
    }
  }
}
";

/// A target whose `stack` is too small for the program, one with plenty,
/// and one that sets none.
const MANIFEST: &str = "\
[package]
name = \"lists\"

[target.small]
main = \"Start.run\"
stack = 4000

[target.roomy]
main = \"Start.run\"
stack = 100000

[target.desktop]
main = \"Start.run\"
";

/// Writes the program, its lists up to `length` long, and `croft.toml` to a
/// fresh folder.
fn project(name: &str, length: u32) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("croft_cli_stack_{name}_{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(&folder).unwrap();

    let source = SOURCE.replace("LENGTH", &length.to_string());
    fs::write(folder.join("main.croft"), source).unwrap();
    fs::write(folder.join("croft.toml"), MANIFEST).unwrap();

    folder
}

/// Runs a `croft` command on a folder for one target.
fn croft(command: &str, folder: &PathBuf, target: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_croft"))
        .arg(command)
        .arg(folder)
        .args(["--target", target])
        .env("CC", "false")
        .output()
        .expect("croft runs")
}

/// The number in the report's row called `name`, if it has one.
fn row(printed: &str, name: &str) -> Option<i64> {
    printed.lines().find_map(|line| {
        let (label, number) = line.rsplit_once(' ')?;

        (label.trim_end() == name).then(|| number.parse().ok())?
    })
}

/// What a command printed on stderr.
fn errors(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Over the target's `stack`, `croft compile` and `croft run` fail, naming
/// the chain of calls and its largest frame; `run` never reaches the C
/// compiler (`CC` is `false`, which would fail differently).
#[test]
fn compile_and_run_stop_over_the_targets_stack() {
    let folder = project("small", 100);

    for command in ["compile", "run"] {
        let output = croft(command, &folder, "small");
        let errors = errors(&output);

        assert_eq!(output.status.code(), Some(1), "{errors}");
        assert!(
            errors.starts_with("error: the deepest stack on `small` takes at least "),
            "{errors}"
        );
        assert!(
            errors
                .contains("more than its stack of 4000: `main` > `Probe_Start_run` > `Probe_work`"),
            "{errors}"
        );
        assert!(
            errors.contains(", where `Probe_Start_run` alone takes "),
            "{errors}"
        );
        assert!(
            errors.contains("or raise `stack` under `[target.small]` in croft.toml\n"),
            "{errors}"
        );
    }

    let output = croft("compile", &folder, "roomy");
    assert!(output.status.success(), "{}", errors(&output));

    fs::remove_dir_all(&folder).ok();
}

/// A target that sets no `stack` gets 1 MiB: a list of 60000 strings
/// takes megabytes of stack, which crashes the program on start, so it's
/// stopped at compile instead.
#[test]
fn a_target_without_stack_gets_one_mebibyte() {
    let folder = project("default", 60000);

    let output = croft("compile", &folder, "desktop");
    let errors = errors(&output);

    assert_eq!(output.status.code(), Some(1), "{errors}");
    assert!(
        errors.contains("more than the default stack of 1048576: "),
        "{errors}"
    );
    assert!(
        errors.contains(
            "or set a larger `stack` under `[target.desktop]` in croft.toml if the target has room"
        ),
        "{errors}"
    );

    let small = project("default_small", 100);
    let output = croft("compile", &small, "desktop");
    assert!(output.status.success(), "{}", self::errors(&output));

    fs::remove_dir_all(&folder).ok();
    fs::remove_dir_all(&small).ok();
}

/// `croft size` prints the whole report, with the target's stack and how
/// far over it the program is, then fails for a CI job to catch.
#[test]
fn size_reports_the_stack_and_fails_over_it() {
    let folder = project("size", 100);

    let output = croft("size", &folder, "small");
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();
    let errors = errors(&output);

    assert_eq!(output.status.code(), Some(1), "{errors}");
    assert_eq!(row(&printed, "Stack"), Some(4000), "{printed}");
    assert!(
        row(&printed, "Stack over by").is_some_and(|over| over > 0),
        "{printed}"
    );
    assert!(errors.contains("more than its stack of 4000: "), "{errors}");

    let output = croft("size", &folder, "roomy");
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();

    assert!(output.status.success(), "{}", self::errors(&output));
    assert_eq!(row(&printed, "Stack"), Some(100000), "{printed}");
    assert!(
        row(&printed, "Stack free").is_some_and(|free| free > 0),
        "{printed}"
    );

    fs::remove_dir_all(&folder).ok();
}
