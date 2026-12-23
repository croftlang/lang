//! `croft run` on a project whose native C calls a C library: the target
//! lists it in `libraries`, and Croft finds it in the target's folders or
//! through pkg-config. The library is built by the test, so it's installed
//! nowhere the linker looks by itself. Skipped where there's no C compiler.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A program that prints the number a native adapter reads from the
/// library.
const SOURCE: &str = "\
module greeting

import { print } from std.console

@export
@port
fn number(): Int

@export
fn run() {
  let given = number()

  print(\"{given}\")
}
";

/// The adapter that reads the number from the library.
const ADAPTER: &str = "\
module native_greeter

@adapter(greeting.number)
fn number(): Int { native read_greeting() }
";

/// The native function, which includes the library's header from its
/// folder and calls it.
const NATIVE_C: &str = "\
#include <greet.h>
#include \"program.h\"

void read_greeting(croft_int *out)
{
    *out = greet_number();
}
";

/// Writes the project to a fresh folder, with the library built into
/// `vendor/include` and `vendor/lib`, and `settings` added to the desktop
/// target. Gives `None` where there's no C compiler or `ar`.
fn project(name: &str, settings: &str) -> Option<PathBuf> {
    let folder =
        std::env::temp_dir().join(format!("croft_cli_libraries_{name}_{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(folder.join("vendor/include")).unwrap();
    fs::create_dir_all(folder.join("vendor/lib")).unwrap();

    fs::write(folder.join("app.croft"), SOURCE).unwrap();
    fs::write(folder.join("native_greeter.croft"), ADAPTER).unwrap();
    fs::write(folder.join("greet.c"), NATIVE_C).unwrap();
    fs::write(
        folder.join("croft.toml"),
        format!(
            "[package]\nname = \"greetings\"\n\n[target.desktop]\nmain = \"greeting.run\"\nnative = [\"greet.c\"]\n{settings}\n\n[target.desktop.adapters]\ngreeting.number = \"native_greeter.number\"\n"
        ),
    )
    .unwrap();

    let vendor = folder.join("vendor");
    fs::write(vendor.join("include/greet.h"), "int greet_number(void);\n").unwrap();
    fs::write(
        vendor.join("greet_library.c"),
        "#include \"include/greet.h\"\nint greet_number(void) { return 42; }\n",
    )
    .unwrap();

    let built = Command::new("cc")
        .args(["-c", "greet_library.c", "-o", "greet_library.o"])
        .current_dir(&vendor)
        .status()
        .is_ok_and(|status| status.success());

    let archived = built
        && Command::new("ar")
            .args(["rcs", "lib/libgreet.a", "greet_library.o"])
            .current_dir(&vendor)
            .status()
            .is_ok_and(|status| status.success());

    if !archived {
        fs::remove_dir_all(&folder).ok();
        return None;
    }

    Some(folder)
}

/// Writes a pkg-config to `folder` that logs each question and describes
/// only `libgreet`, from the project's `vendor` folder.
fn fake_pkg_config(folder: &Path) -> PathBuf {
    let vendor = folder.join("vendor");
    let script = format!(
        "#!/bin/sh\n\
         echo \"$*\" >> '{log}'\n\
         [ \"$2\" = libgreet ] || exit 1\n\
         case \"$1\" in\n\
         --cflags) echo '-I{vendor}/include' ;;\n\
         --libs) echo '-L{vendor}/lib -lgreet' ;;\n\
         esac\n",
        log = folder.join("pkg-config.log").display(),
        vendor = vendor.display(),
    );

    let path = folder.join("pkg-config");
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();

    path
}

/// Runs `croft run` on the folder with `PKG_CONFIG` set to `pkg_config`
/// and `CC` unset.
fn croft_run(folder: &Path, pkg_config: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_croft"))
        .arg("run")
        .arg(folder)
        .env_remove("CC")
        .env("PKG_CONFIG", pkg_config)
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

/// The target's folders say where the header and the library are, and
/// pkg-config isn't asked.
#[test]
fn links_a_library_from_the_target_folders() {
    let settings = "libraries = [\"greet\"]\ninclude_folders = [\"vendor/include\"]\nlibrary_folders = [\"vendor/lib\"]";

    let Some(folder) = project("folders", settings) else {
        return;
    };

    let pkg_config = fake_pkg_config(&folder);
    let ran = croft_run(&folder, &pkg_config);
    let (out, errors) = printed(&ran);

    assert!(ran.status.success(), "{errors}");
    assert_eq!(out, "42\n");
    assert!(!folder.join("pkg-config.log").exists());
    fs::remove_dir_all(folder).ok();
}

/// pkg-config is asked about `greet`, which it doesn't know, then about
/// `libgreet`, and what it says builds and links the program.
#[test]
fn links_a_library_pkg_config_describes() {
    let Some(folder) = project("pkg_config", "libraries = [\"greet\"]") else {
        return;
    };

    let pkg_config = fake_pkg_config(&folder);
    let ran = croft_run(&folder, &pkg_config);
    let (out, errors) = printed(&ran);

    assert!(ran.status.success(), "{errors}");
    assert_eq!(out, "42\n");

    let asked = fs::read_to_string(folder.join("pkg-config.log")).unwrap();
    assert_eq!(
        asked.lines().collect::<Vec<_>>(),
        ["--libs greet", "--libs libgreet", "--cflags libgreet"]
    );

    fs::remove_dir_all(folder).ok();
}

/// A library nothing describes is linked by name alone. When the build
/// then fails, the error names it and the settings that say where it is.
#[test]
fn names_a_library_it_did_not_find_when_the_build_fails() {
    let Some(folder) = project("unfound", "libraries = [\"greet\"]") else {
        return;
    };

    let ran = croft_run(&folder, &folder.join("no-pkg-config"));
    let (_, errors) = printed(&ran);

    assert!(!ran.status.success());
    assert!(
        errors.contains("Croft didn't find where the C library `greet` is installed, so the linker looked in its usual folders. If it's somewhere else, set `include_folders` and `library_folders` on target `desktop` in croft.toml."),
        "{errors}"
    );

    fs::remove_dir_all(folder).ok();
}

/// A folder the target names that isn't there is reported before building.
#[test]
fn reports_a_folder_that_is_not_there() {
    let settings = "libraries = [\"greet\"]\ninclude_folders = [\"vendor/headers\"]";

    let Some(folder) = project("missing_folder", settings) else {
        return;
    };

    let ran = croft_run(&folder, &folder.join("no-pkg-config"));
    let (_, errors) = printed(&ran);
    let missing = folder.join("vendor/headers");

    assert!(!ran.status.success());
    assert!(
        errors.contains(&format!(
            "`{}` in `include_folders` for target `desktop` isn't a folder",
            missing.display()
        )),
        "{errors}"
    );

    fs::remove_dir_all(folder).ok();
}
