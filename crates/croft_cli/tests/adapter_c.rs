//! A package whose adapter calls a C library: its `[adapter.<module>]`
//! table lists the C and the library, and a target builds and links them
//! only when it lists that module of adapters. The library is built by the
//! test, in the package's `vendor` folder. Skipped where there's no C compiler or `ar`.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The package `greetings`, in the folder `greeter`: a port function, an
/// adapter calling the library, and one that calls nothing. Its own target
/// lists the native one, so it runs by itself too. The adapter's C includes
/// its own header by the name it's copied to, `greetings_offset.h`, which
/// works both ways.
const GREETER: [(&str, &str); 7] = [
    (
        "croft.toml",
        "[package]\nname = \"greetings\"\nversion = \"0.1.0\"\n\n\
         [adapter.native_greeter]\nnative = [\"greet.c\", \"offset.h\"]\nlibraries = [\"greet\"]\n\n\
         [target.desktop]\nmain = \"tests.run\"\ninclude_folders = [\"vendor/include\"]\nlibrary_folders = [\"vendor/lib\"]\n\n\
         [target.desktop.adapters]\ngreeting.number = \"native_greeter.number\"\n",
    ),
    (
        "greeting.croft",
        "module greeting\n\n@export\n@port\nfn number(): Int\n",
    ),
    (
        "native_greeter.croft",
        "module native_greeter\n\n@adapter(greeting.number)\nfn number(): Int { native read_greeting() }\n",
    ),
    (
        "plain_greeter.croft",
        "module plain_greeter\n\n@adapter(greeting.number)\nfn number(): Int { 7 }\n",
    ),
    (
        "tests.croft",
        "module tests\n\nimport { print } from std.console\nimport { number } from greeting\n\n\
         @io\nfn run() {\n  let given = number()\n\n  print(\"package {given}\")\n}\n",
    ),
    (
        "greet.c",
        "#include <greet.h>\n#include \"program.h\"\n#include \"greetings_offset.h\"\n\nvoid read_greeting(croft_int *out)\n{\n    *out = greet_number() + GREETING_OFFSET;\n}\n",
    ),
    ("offset.h", "#define GREETING_OFFSET 0\n"),
];

/// A program that prints the number the listed greeter gives.
const SHOP: &str = "\
module till

import { print } from std.console
import { number } from greetings.greeting

fn run() {
  let given = number()

  print(\"{given}\")
}
";

/// The program's croft.toml: `desktop` lists the native greeter, `plain`
/// the one that calls nothing. Only the program's own target settings say
/// where the library is.
const SHOP_MANIFEST: &str = "\
[package]
name = \"shop\"

[dependencies]
greetings = { path = \"../greeter\" }

[target.desktop]
main = \"till.run\"
include_folders = [\"../greeter/vendor/include\"]
library_folders = [\"../greeter/vendor/lib\"]

[target.desktop.adapters]
greetings.greeting.number = \"greetings.native_greeter.number\"

[target.plain]
main = \"till.run\"

[target.plain.adapters]
greetings.greeting.number = \"greetings.plain_greeter.number\"
";

/// A fresh folder with `shop` and `greeter` beside it, the library built
/// into the package's `vendor` folder. `None` where there's no C compiler
/// or `ar`.
fn workspace(name: &str) -> Option<PathBuf> {
    let root =
        std::env::temp_dir().join(format!("croft_cli_adapter_c_{name}_{}", std::process::id()));
    fs::remove_dir_all(&root).ok();

    let greeter = root.join("greeter");
    let vendor = greeter.join("vendor");
    fs::create_dir_all(vendor.join("include")).unwrap();
    fs::create_dir_all(vendor.join("lib")).unwrap();

    for (file, text) in GREETER {
        fs::write(greeter.join(file), text).unwrap();
    }

    fs::write(vendor.join("include/greet.h"), "int greet_number(void);\n").unwrap();
    fs::write(
        vendor.join("greet_library.c"),
        "#include \"include/greet.h\"\nint greet_number(void) { return 42; }\n",
    )
    .unwrap();

    let shop = root.join("shop");
    fs::create_dir_all(&shop).unwrap();
    fs::write(shop.join("shop.croft"), SHOP).unwrap();
    fs::write(shop.join("croft.toml"), SHOP_MANIFEST).unwrap();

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
        fs::remove_dir_all(&root).ok();
        return None;
    }

    Some(root)
}

/// Runs `croft run` on `folder` for `target`, with `CC` unset and no
/// pkg-config.
fn croft_run(folder: &Path, target: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_croft"))
        .args(["run"])
        .arg(folder)
        .args(["--target", target])
        .env_remove("CC")
        .env("PKG_CONFIG", folder.join("no-pkg-config"))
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

/// A target that lists the package's native adapter builds its C, copied
/// with the package's name in front, and links its library. One that
/// lists the other adapter builds neither.
#[test]
fn builds_a_package_adapter_c_only_where_it_is_bound() {
    let Some(root) = workspace("bound") else {
        return;
    };

    let shop = root.join("shop");

    let ran = croft_run(&shop, "desktop");
    let (out, errors) = printed(&ran);

    assert!(ran.status.success(), "{errors}");
    assert_eq!(out, "42\n");
    assert!(shop
        .join("target/croft/desktop/greetings_greet.c")
        .is_file());

    let ran = croft_run(&shop, "plain");
    let (out, errors) = printed(&ran);

    assert!(ran.status.success(), "{errors}");
    assert_eq!(out, "7\n");

    let plain: Vec<String> = fs::read_dir(shop.join("target/croft/plain"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();

    assert!(
        !plain.iter().any(|file| file.starts_with("greetings_")),
        "{plain:?}"
    );

    fs::remove_dir_all(root).ok();
}

/// A package's own targets use its `[adapter]` tables too, so it runs by
/// itself without listing its C again. Its C is copied with the package's
/// name in front there as well, so it includes its header by one name.
#[test]
fn a_package_runs_by_itself_with_its_adapter_c() {
    let Some(root) = workspace("alone") else {
        return;
    };

    let greeter = root.join("greeter");

    let ran = croft_run(&greeter, "desktop");
    let (out, errors) = printed(&ran);

    assert!(ran.status.success(), "{errors}");
    assert_eq!(out, "package 42\n");

    let built = greeter.join("target/croft/desktop");

    assert!(built.join("greetings_greet.c").is_file());
    assert!(built.join("greetings_offset.h").is_file());
    assert!(!built.join("greet.c").exists());

    fs::remove_dir_all(root).ok();
}

/// The package `freight`: one adapter whose C is shared by every machine,
/// `c/board.c` with its header, plus a file of its own for `desktop` and
/// for `terminal`. Each machine's file gives a different number. Its own
/// target is for `terminal`.
const FREIGHT: [(&str, &str); 8] = [
    (
        "croft.toml",
        "[package]\nname = \"freight\"\nversion = \"0.1.0\"\n\n\
         [adapter.native_display]\nnative = [\"c/board.c\", \"c/board.h\"]\n\n\
         [adapter.native_display.desktop]\nnative = [\"c/desktop.c\"]\n\n\
         [adapter.native_display.terminal]\nnative = [\"c/terminal.c\"]\n\n\
         [target.own]\nmain = \"dispatch.run\"\nmachine = \"terminal\"\n\n\
         [target.own.adapters]\ndispatch.bay = \"native_display.bay\"\n",
    ),
    (
        "dispatch.croft",
        "module dispatch\n\nimport { print } from std.console\n\n@export\n@port\nfn bay(): Int\n\n\
         @io\nfn run() {\n  let given = bay()\n\n  print(\"bay {given}\")\n}\n",
    ),
    (
        "native_display.croft",
        "module native_display\n\n@adapter(dispatch.bay)\nfn bay(): Int { native board_bay() }\n",
    ),
    (
        "c/board.h",
        "long machine_bay(void);\n",
    ),
    (
        "c/board.c",
        "#include \"program.h\"\n#include \"freight_board.h\"\n\nvoid board_bay(croft_int *out)\n{\n    *out = (croft_int) machine_bay();\n}\n",
    ),
    (
        "c/desktop.c",
        "#include \"freight_board.h\"\n\nlong machine_bay(void)\n{\n    return 1;\n}\n",
    ),
    (
        "c/terminal.c",
        "#include \"freight_board.h\"\n\nlong machine_bay(void)\n{\n    return 2;\n}\n",
    ),
    (
        "c/unused.c",
        "This file isn't C, so building it would fail.\n",
    ),
];

/// A program with two targets listing `freight`'s adapters, one for each
/// machine.
const YARD_MANIFEST: &str = "\
[package]
name = \"yard\"

[dependencies]
freight = { path = \"../freight\" }

[target.desktop]
main = \"gate.run\"
machine = \"desktop\"

[target.desktop.adapters]
freight.dispatch.bay = \"freight.native_display.bay\"

[target.terminal]
main = \"gate.run\"
machine = \"terminal\"

[target.terminal.adapters]
freight.dispatch.bay = \"freight.native_display.bay\"
";

/// A program that prints the bay the bound display gives.
const YARD: &str = "\
module gate

import { print } from std.console
import { bay } from freight.dispatch

fn run() {
  let given = bay()

  print(\"{given}\")
}
";

/// A fresh folder with `yard` and `freight` beside it.
fn machines_workspace(name: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("croft_cli_adapter_c_{name}_{}", std::process::id()));
    fs::remove_dir_all(&root).ok();

    let freight = root.join("freight");
    fs::create_dir_all(freight.join("c")).unwrap();

    for (file, text) in FREIGHT {
        fs::write(freight.join(file), text).unwrap();
    }

    let yard = root.join("yard");
    fs::create_dir_all(&yard).unwrap();
    fs::write(yard.join("yard.croft"), YARD).unwrap();
    fs::write(yard.join("croft.toml"), YARD_MANIFEST).unwrap();

    root
}

/// The files Croft wrote for `target` in `folder`.
fn built_files(folder: &Path, target: &str) -> Vec<String> {
    let mut files: Vec<String> = fs::read_dir(folder.join("target/croft").join(target))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|file| file.starts_with("freight_") && !file.ends_with(".o"))
        .collect();

    files.sort();
    files
}

/// Two targets listing one adapter for two machines each build the
/// adapter's own C and only their own machine's.
#[test]
fn each_target_builds_the_c_for_its_machine() {
    let root = machines_workspace("machines");
    let yard = root.join("yard");

    for (target, bay) in [("desktop", "1\n"), ("terminal", "2\n")] {
        let ran = croft_run(&yard, target);
        let (out, errors) = printed(&ran);

        assert!(ran.status.success(), "{target}: {errors}");
        assert_eq!(out, bay, "{target}");

        assert_eq!(
            built_files(&yard, target),
            [
                "freight_board.c".to_string(),
                "freight_board.h".to_string(),
                format!("freight_{target}.c"),
            ]
        );
    }

    fs::remove_dir_all(root).ok();
}

/// A package's own target says which machine it's for too.
#[test]
fn a_package_target_builds_the_c_for_its_machine() {
    let root = machines_workspace("own_machine");
    let freight = root.join("freight");

    let ran = croft_run(&freight, "own");
    let (out, errors) = printed(&ran);

    assert!(ran.status.success(), "{errors}");
    assert_eq!(out, "bay 2\n");
    assert_eq!(
        built_files(&freight, "own"),
        ["freight_board.c", "freight_board.h", "freight_terminal.c"]
    );

    fs::remove_dir_all(root).ok();
}

/// `croft check` stops a target that takes the adapter without saying
/// which machine it's for, at the line that names it. A machine whose name is in the
/// target's is the one it suggests.
#[test]
fn reports_a_target_without_a_machine_at_its_binding() {
    let root = machines_workspace("no_machine");
    let yard = root.join("yard");

    let manifest = YARD_MANIFEST.replace("machine = \"terminal\"\n", "");
    fs::write(yard.join("croft.toml"), manifest).unwrap();

    let checked = Command::new(env!("CARGO_BIN_EXE_croft"))
        .args(["check"])
        .arg(&yard)
        .output()
        .expect("croft runs");
    let (out, errors) = printed(&checked);

    assert!(!checked.status.success(), "{out}");
    assert!(
        errors.contains("croft.toml:18:25: error: `freight.native_display` has C for the machines `desktop` and `terminal`, but target `terminal` doesn't say which machine it's for: add one under `[target.terminal]`, such as `machine = \"terminal\"`"),
        "{errors}"
    );

    fs::remove_dir_all(root).ok();
}

/// A program that reads the clock and calls nothing else of the standard
/// library, with no adapters table.
const CLOCK_ONLY: &str = "\
import { print } from std.console
import { now } from std.time

@io
fn main() {
  let at = now()

  if at.hour < 24 {
    print(\"ticked\")
  }
}
";

/// A target fills a standard port by default only when it reaches it, so
/// a program that only reads the clock builds the clock's C and nothing of
/// the files' or of libcurl, and isn't linked with `-lcurl`.
#[test]
fn builds_only_the_standard_adapters_a_target_reaches() {
    let folder = std::env::temp_dir().join(format!("croft_cli_clock_only_{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("main.croft"), CLOCK_ONLY).unwrap();

    // A C compiler that writes down how it was called, then builds.
    let log = folder.join("cc.log");
    let cc = folder.join("logging-cc");
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{}'\nexec cc \"$@\"\n",
        log.display()
    );
    fs::write(&cc, script).unwrap();

    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&cc, fs::Permissions::from_mode(0o755)).unwrap();

    let ran = Command::new(env!("CARGO_BIN_EXE_croft"))
        .arg("run")
        .arg(&folder)
        .env("CC", &cc)
        .env("PKG_CONFIG", folder.join("no-pkg-config"))
        .output()
        .expect("croft runs");
    let (out, errors) = printed(&ran);

    assert!(ran.status.success(), "{out}{errors}");
    assert_eq!(out, "ticked\n");

    let called = fs::read_to_string(&log).unwrap();

    assert!(called.contains("croft_time.c"), "{called}");

    for left_out in ["croft_files.c", "croft_http.c", "croft_server.c", "-lcurl"] {
        assert!(!called.contains(left_out), "{left_out}: {called}");
    }

    let written: Vec<String> = fs::read_dir(folder.join("target/croft/desktop"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|file| file.ends_with(".c"))
        .collect();

    let mut written = written;
    written.sort();

    assert_eq!(written, ["croft_runtime.c", "croft_time.c", "program.c"]);

    fs::remove_dir_all(folder).ok();
}
