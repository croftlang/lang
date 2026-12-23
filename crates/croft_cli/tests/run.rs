//! `croft run` on small projects written to a temporary folder: it builds the C
//! with the system's C compiler, runs the program, and passes on its exit code.
//! Skipped where there is no C compiler.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

/// A `croft.toml` with one target, `desktop`, which starts at the root
/// module's `main`.
const MANIFEST: &str = "\
[package]
name = \"greeting\"

[target.desktop]
";

/// A `croft.toml` with two targets.
const TWO_TARGETS: &str = "\
[package]
name = \"greeting\"

[target.desktop]

[target.spectrum]
";

/// A module with nothing to run.
const LIBRARY: &str = "\
module sums

fn add(a: Int, b: Int): Int { a + b }
";

/// A program that prints a greeting through `print`.
const HELLO: &str = "\
import { print } from std.console

fn greet(): String & Length(0, 12) {
  \"Hello, World\"
}

fn main() {
  print(greet())
}
";

/// A program with a check left to run time: `greet` gives back a name it's
/// given, which `croft check` doesn't work out.
const GREETING: &str = "\
import { print } from std.console

fn greet(name: String): String & Length(0, 12) {
  name
}

fn main() {
  print(greet(\"Hello, World\"))
}
";

/// A program whose `main` fails, so it exits with 1.
const FAILING: &str = "\
module shop

error Closed

fn run(): Result<Unit, Closed> { Err(Closed) }
";

/// A `croft.toml` whose one target starts at `shop.run`.
const SHOP_MANIFEST: &str = "\
[package]
name = \"greeting\"

[target.desktop]
main = \"shop.run\"
";

/// A program that prints a line on each turn and stops on a failed check on
/// the sixth, when `half` gives back 3.
const STOPPING: &str = "\
import { print } from std.console

fn half(n: Int): Int & Range(0, 2) { n / 2 }

fn main() {
  loop (let count: Int & Range(1, 10)) {
    print(\"line\")
    let halved = half(count)
  }
}
";

/// A `croft.toml` whose desktop target fills `pressed` with native C.
const NATIVE_MANIFEST: &str = "\
[package]
name = \"arcade\"

[target.desktop]

[target.desktop.adapters]
arcade.pressed = \"native_keyboard.pressed\"
";

/// A port function, and a line printed once the key is read.
const NATIVE_KEYBOARD: &str = "\
import { print } from std.console

@export
@port
fn pressed(): Int

fn main() {
  let key = pressed()

  print(\"Read a key\")
}
";

/// The adapter that fills `pressed` with a native function.
const NATIVE_ADAPTER: &str = "\
module native_keyboard

@adapter(arcade.pressed, native: \"keys.c\")
fn pressed(): Int { native read_key() }
";

/// The header declaring `native_keyboard`'s native function.
const KEYS_H: &str = "long read_key(void);\n";

/// The native function for `native_keyboard`, with an unused variable so that
/// `-Wall` warns about it.
const KEYS_C: &str = "\
#include \"keys.h\"

long read_key(void)
{
    int unused;
    return 7;
}
";

/// The native function for `native_keyboard`, stopping the program with
/// `SIGSEGV` once it has read the key.
const CRASHING_KEYS_C: &str = "\
#include <signal.h>
#include \"keys.h\"

long read_key(void)
{
    raise(SIGSEGV);
    return 7;
}
";

/// Whether a C compiler named `cc` is installed.
fn has_c_compiler() -> bool {
    Command::new("cc")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Writes a project with one source file and `croft.toml` to a fresh folder.
fn project(name: &str, source: &str) -> PathBuf {
    project_with(name, source, Some(MANIFEST))
}

/// Writes a project with one source file, `app.croft`, and `manifest` as its
/// `croft.toml` when given, to a fresh folder.
fn project_with(name: &str, source: &str, manifest: Option<&str>) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("croft_cli_run_{name}_{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("app.croft"), source).unwrap();

    if let Some(manifest) = manifest {
        fs::write(folder.join("croft.toml"), manifest).unwrap();
    }

    folder
}

/// Runs `croft run` on a folder with the given arguments, with `CC` unset.
fn croft_run(folder: &PathBuf, arguments: &[&str]) -> Output {
    croft("run", folder, arguments)
}

/// Runs a `croft` command on a path with the given arguments, with `CC` unset.
fn croft(command: &str, path: &PathBuf, arguments: &[&str]) -> Output {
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
fn builds_and_runs_the_program() {
    if !has_c_compiler() {
        return;
    }

    let folder = project("hello", HELLO);
    let ran = croft_run(&folder, &["--target", "desktop", "--", "ignored"]);

    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );

    assert_eq!(String::from_utf8_lossy(&ran.stdout), "Hello, World\n");

    let program = format!("greeting{}", std::env::consts::EXE_SUFFIX);
    assert!(folder.join("target/croft/desktop").join(program).is_file());
    fs::remove_dir_all(folder).ok();
}

#[test]
fn exits_with_the_program_exit_code() {
    if !has_c_compiler() {
        return;
    }

    let folder = project_with("failing", FAILING, Some(SHOP_MANIFEST));
    let ran = croft_run(&folder, &["--target=desktop"]);

    assert_eq!(
        ran.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );

    // The error's name goes to standard error, apart from what the program prints.
    assert!(errors(&ran).ends_with("shop.Closed\n"), "{}", errors(&ran));
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "");

    fs::remove_dir_all(folder).ok();
}

#[test]
fn keeps_what_was_printed_into_a_pipe_before_a_failed_check() {
    if !has_c_compiler() {
        return;
    }

    // `output` reads the program's output through pipes, where C writes it
    // in blocks, so the lines are still waiting to go out when the check
    // fails.
    let folder = project("stopping", STOPPING);
    let ran = croft_run(&folder, &[]);

    assert_eq!(ran.status.code(), Some(1), "{}", errors(&ran));
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "line\n".repeat(6));
    assert_eq!(errors(&ran), "half: the result must satisfy Range(0, 2)\n");

    fs::remove_dir_all(folder).ok();
}

#[test]
fn reports_a_c_compiler_that_fails() {
    let folder = project("no_compiler", HELLO);

    let ran = Command::new(env!("CARGO_BIN_EXE_croft"))
        .arg("run")
        .arg(&folder)
        .args(["--target", "desktop"])
        .env("CC", "false")
        .output()
        .expect("croft runs");

    assert!(!ran.status.success());

    let errors = String::from_utf8_lossy(&ran.stderr);

    assert!(
        errors.contains("the C compiler `false` couldn't build"),
        "{errors}"
    );

    fs::remove_dir_all(folder).ok();
}

#[test]
fn asks_for_a_target_when_there_are_several() {
    let folder = project_with("no_target", HELLO, Some(TWO_TARGETS));
    let ran = croft_run(&folder, &[]);
    assert!(!ran.status.success());

    let errors = String::from_utf8_lossy(&ran.stderr);

    assert!(
        errors.contains("choose a target with `--target`"),
        "{errors}"
    );

    fs::remove_dir_all(folder).ok();
}

#[test]
fn runs_the_only_target_without_being_told() {
    if !has_c_compiler() {
        return;
    }

    let folder = project("only_target", HELLO);
    let ran = croft_run(&folder, &[]);

    assert!(ran.status.success(), "{}", errors(&ran));
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "Hello, World\n");
    fs::remove_dir_all(folder).ok();
}

#[test]
fn runs_a_file_with_the_croft_toml_beside_it() {
    if !has_c_compiler() {
        return;
    }

    let folder = project("one_file", HELLO);
    let ran = croft_run(&folder.join("app.croft"), &[]);

    assert!(ran.status.success(), "{}", errors(&ran));

    // Named by the `croft.toml`.
    let program = format!("greeting{}", std::env::consts::EXE_SUFFIX);
    assert!(folder.join("target/croft/desktop").join(program).is_file());
    fs::remove_dir_all(folder).ok();
}

#[test]
fn checks_modules_with_nothing_to_run_but_does_not_run_them() {
    let folder = project_with("library", LIBRARY, None);

    let checked = croft("check", &folder, &[]);
    assert!(checked.status.success(), "{}", errors(&checked));

    // With no croft.toml, the program starts at the root module's `main`,
    // and this one has none.
    let ran = croft_run(&folder, &[]);
    assert!(!ran.status.success());
    assert!(errors(&ran).contains("`main`"), "{}", errors(&ran));

    fs::remove_dir_all(folder).ok();
}

#[cfg(unix)]
#[test]
fn builds_optimised_with_warnings_as_errors_except_in_native_c() {
    use std::os::unix::fs::PermissionsExt;

    if !has_c_compiler() {
        return;
    }

    let folder = project_with("native", NATIVE_KEYBOARD, Some(NATIVE_MANIFEST));
    fs::write(folder.join("native_keyboard.croft"), NATIVE_ADAPTER).unwrap();
    fs::write(folder.join("keys.c"), KEYS_C).unwrap();
    fs::write(folder.join("keys.h"), KEYS_H).unwrap();

    // A compiler that writes each command it is given to a log, then runs `cc`.
    let log = folder.join("commands.log");
    let compiler = folder.join("logging_cc");
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{}'\nexec cc \"$@\"\n",
        log.display()
    );
    fs::write(&compiler, script).unwrap();
    fs::set_permissions(&compiler, fs::Permissions::from_mode(0o755)).unwrap();

    let ran = Command::new(env!("CARGO_BIN_EXE_croft"))
        .arg("run")
        .arg(&folder)
        .env("CC", &compiler)
        .output()
        .expect("croft runs");

    assert!(ran.status.success(), "{}", errors(&ran));
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "Read a key\n");

    // The warning in the native C is shown but doesn't stop the build.
    assert!(errors(&ran).contains("unused"), "{}", errors(&ran));

    let commands = fs::read_to_string(&log).unwrap();
    let ours = commands
        .lines()
        .find(|line| line.contains("program.c"))
        .expect("program.c is compiled");
    let native = commands
        .lines()
        .find(|line| line.contains("keys.c"))
        .expect("keys.c is compiled");

    let flags = ["-std=c89", "-pedantic", "-Wall", "-Wextra", "-O2"];
    let has = |line: &str, flag: &str| line.split(' ').any(|word| word == flag);

    for flag in flags {
        assert!(has(ours, flag), "{flag}: {ours}");
        assert!(has(native, flag), "{flag}: {native}");
    }

    assert!(has(ours, "-Werror"), "{ours}");
    assert!(!has(native, "-Werror"), "{native}");
    fs::remove_dir_all(folder).ok();
}

/// A target that sets `optimise` is built for speed with `-O3` or for
/// size with `-Os` in place of `-O2`, and runs the same.
#[cfg(unix)]
#[test]
fn builds_for_speed_or_size_as_the_target_says() {
    use std::os::unix::fs::PermissionsExt;

    if !has_c_compiler() {
        return;
    }

    let manifest = "[package]\nname = \"greeting\"\n\n[target.fast]\noptimise = \"speed\"\n\n[target.small]\noptimise = \"size\"\n";
    let folder = project_with("optimise", HELLO, Some(manifest));

    // A compiler that writes each command it is given to a log, then runs `cc`.
    let log = folder.join("commands.log");
    let compiler = folder.join("logging_cc");
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{}'\nexec cc \"$@\"\n",
        log.display()
    );
    fs::write(&compiler, script).unwrap();
    fs::set_permissions(&compiler, fs::Permissions::from_mode(0o755)).unwrap();

    for (target, option) in [("fast", "-O3"), ("small", "-Os")] {
        fs::remove_file(&log).ok();

        let ran = Command::new(env!("CARGO_BIN_EXE_croft"))
            .args(["run", "--target", target])
            .arg(&folder)
            .env("CC", &compiler)
            .output()
            .expect("croft runs");

        assert!(ran.status.success(), "{target}: {}", errors(&ran));
        assert_eq!(String::from_utf8_lossy(&ran.stdout), "Hello, World\n");

        let commands = fs::read_to_string(&log).unwrap();
        let built = commands
            .lines()
            .find(|line| line.contains("program.c"))
            .expect("program.c is compiled");
        let words: Vec<&str> = built.split(' ').collect();

        assert!(words.contains(&option), "{target}: {built}");
        assert!(!words.contains(&"-O2"), "{target}: {built}");
    }

    fs::remove_dir_all(folder).ok();
}

#[cfg(unix)]
#[test]
fn says_which_signal_stopped_the_program() {
    if !has_c_compiler() {
        return;
    }

    let folder = project_with("signal", NATIVE_KEYBOARD, Some(NATIVE_MANIFEST));
    fs::write(folder.join("native_keyboard.croft"), NATIVE_ADAPTER).unwrap();
    fs::write(folder.join("keys.c"), CRASHING_KEYS_C).unwrap();
    fs::write(folder.join("keys.h"), KEYS_H).unwrap();

    let ran = croft_run(&folder, &[]);

    // As shells do: 128 plus the signal's number, 11 for `SIGSEGV`.
    assert_eq!(ran.status.code(), Some(139), "{}", errors(&ran));
    assert!(
        errors(&ran).ends_with("error: the program stopped with signal 11 (SIGSEGV)\n"),
        "{}",
        errors(&ran)
    );
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "");

    fs::remove_dir_all(folder).ok();
}

/// `croft compile` writes errors.txt beside the C for a target with
/// `error_short_codes = true`, and takes it away again once the target
/// turns it off, so an old list never sits beside C it doesn't match.
#[test]
fn writes_the_short_codes_only_while_the_target_asks_for_them() {
    let folder = project("short_codes", GREETING);
    let listing = folder.join("target/croft/desktop/errors.txt");

    fs::write(
        folder.join("croft.toml"),
        format!("{MANIFEST}error_short_codes = true\n"),
    )
    .unwrap();

    let compiled = croft("compile", &folder, &["--target", "desktop"]);
    assert!(compiled.status.success(), "{}", errors(&compiled));

    let listed = fs::read_to_string(&listing).expect("errors.txt");
    assert!(listed.starts_with("E1 "), "{listed}");

    fs::write(folder.join("croft.toml"), MANIFEST).unwrap();

    let compiled = croft("compile", &folder, &["--target", "desktop"]);
    assert!(compiled.status.success(), "{}", errors(&compiled));
    assert!(!listing.exists());

    fs::remove_dir_all(folder).ok();
}
