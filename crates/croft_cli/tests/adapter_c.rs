//! The C an adapter names in its decorator, `@adapter(port, native: [...],
//! libraries: [...])`: a target builds and links it only when it takes
//! that adapter, copies every header beside it, and copies a package's C
//! with the package's name in front. The package's library is built by
//! the test, in its `vendor` folder. Skipped where there's no C compiler
//! or `ar`.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The package `greetings`, in the folder `greeter`: a port function, an
/// adapter calling the library, and one that calls nothing. Its own target
/// takes the native one, so it runs by itself too. The adapter's C includes
/// its header as `greetings_offset.h`, which already has the package's name
/// in front, so it's copied by that name both ways.
const GREETER: [(&str, &str); 7] = [
    (
        "croft.toml",
        "[package]\nname = \"greetings\"\nversion = \"0.1.0\"\n\n\
         [target.desktop]\nmain = \"tests.run\"\ninclude_folders = [\"vendor/include\"]\nlibrary_folders = [\"vendor/lib\"]\n\n\
         [target.desktop.adapters]\ngreeting.number = \"native_greeter.number\"\n",
    ),
    (
        "greeting.croft",
        "module greeting\n\n@export\n@port\nfn number(): Int\n",
    ),
    (
        "adapters/native_greeter.croft",
        "module native_greeter\n\n@adapter(greeting.number, native: \"../c/greet.c\", libraries: \"greet\")\nfn number(): Int { native read_greeting() }\n",
    ),
    (
        "adapters/plain_greeter.croft",
        "module plain_greeter\n\n@adapter(greeting.number)\nfn number(): Int { 7 }\n",
    ),
    (
        "tests.croft",
        "module tests\n\nimport { print } from std.console\nimport { number } from greeting\n\n\
         @io\nfn run() {\n  let given = number()\n\n  print(\"package {given}\")\n}\n",
    ),
    (
        "c/greet.c",
        "#include <greet.h>\n#include \"greetings_offset.h\"\n\nlong read_greeting(void)\n{\n    return greet_number() + GREETING_OFFSET;\n}\n",
    ),
    ("c/greetings_offset.h", "#define GREETING_OFFSET 0\n\nlong read_greeting(void);\n"),
];

/// A program that prints the number the greeter it takes gives.
const SHOP: &str = "\
module till

import { print } from std.console
import { number } from greetings.greeting

fn run() {
  let given = number()

  print(\"{given}\")
}
";

/// The program's croft.toml: `desktop` takes the native greeter, `plain`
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

    write_files(&greeter, &GREETER);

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

/// Writes each file, a path inside `folder` and its text.
fn write_files(folder: &Path, files: &[(&str, &str)]) {
    for (file, text) in files {
        let path = folder.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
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

/// The C files and headers Croft copied for `target` in `folder`, leaving
/// out the ones it writes itself.
fn copied_files(folder: &Path, target: &str) -> Vec<String> {
    let written = ["croft.h", "program.h", "program.c"];

    let mut files: Vec<String> = fs::read_dir(folder.join("target/croft").join(target))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|file| file.ends_with(".c") || file.ends_with(".h"))
        .filter(|file| !written.contains(&file.as_str()) && !file.starts_with("croft_"))
        .collect();

    files.sort();
    files
}

/// A target that takes the package's native adapter builds its C, copied
/// with the package's name in front, and links its library. One that
/// takes the other adapter builds neither.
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
    assert_eq!(
        copied_files(&shop, "desktop"),
        ["greetings_greet.c", "greetings_offset.h"]
    );

    let ran = croft_run(&shop, "plain");
    let (out, errors) = printed(&ran);

    assert!(ran.status.success(), "{errors}");
    assert_eq!(out, "7\n");
    assert_eq!(copied_files(&shop, "plain"), Vec::<String>::new());

    fs::remove_dir_all(root).ok();
}

/// A package's own targets build its adapters' C too, so it runs by itself
/// with nothing listed in its croft.toml. There it's the program, so its
/// files keep their own names.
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
    assert_eq!(
        copied_files(&greeter, "desktop"),
        ["greet.c", "greetings_offset.h"]
    );

    fs::remove_dir_all(root).ok();
}

/// The package `freight`: C for each machine sits on an adapter of its
/// own, and both adapters share `c/board.c`, whose header sits beside it.
/// Each machine's file gives a different number. Its own target takes the
/// terminal's adapter. `c/unused.c` isn't C, so building it would fail.
const FREIGHT: [(&str, &str); 8] = [
    (
        "croft.toml",
        "[package]\nname = \"freight\"\nversion = \"0.1.0\"\n\n\
         [target.own]\nmain = \"dispatch.run\"\n\n\
         [target.own.adapters]\ndispatch.bay = \"terminal_display.bay\"\n",
    ),
    (
        "dispatch.croft",
        "module dispatch\n\nimport { print } from std.console\n\n@export\n@port\nfn bay(): Int\n\n\
         @io\nfn run() {\n  let given = bay()\n\n  print(\"bay {given}\")\n}\n",
    ),
    (
        "desktop_display.croft",
        "module desktop_display\n\n@adapter(dispatch.bay, native: [\"c/board.c\", \"c/desktop.c\"])\nfn bay(): Int { native board_bay() }\n",
    ),
    (
        "terminal_display.croft",
        "module terminal_display\n\n@adapter(dispatch.bay, native: [\"c/board.c\", \"c/terminal.c\"])\nfn bay(): Int { native board_bay() }\n",
    ),
    ("c/freight_board.h", "long machine_bay(void);\nlong board_bay(void);\n"),
    (
        "c/board.c",
        "#include \"freight_board.h\"\n\nlong board_bay(void)\n{\n    return machine_bay();\n}\n",
    ),
    (
        "c/desktop.c",
        "#include \"freight_board.h\"\n\nlong machine_bay(void)\n{\n    return 1;\n}\n",
    ),
    (
        "c/terminal.c",
        "#include \"freight_board.h\"\n\nlong machine_bay(void)\n{\n    return 2;\n}\n",
    ),
];

/// A program with two targets, each taking `freight`'s adapter for its
/// machine.
const YARD_MANIFEST: &str = "\
[package]
name = \"yard\"

[dependencies]
freight = { path = \"../freight\" }

[target.desktop]
main = \"gate.run\"

[target.desktop.adapters]
freight.dispatch.bay = \"freight.desktop_display.bay\"

[target.terminal]
main = \"gate.run\"

[target.terminal.adapters]
freight.dispatch.bay = \"freight.terminal_display.bay\"
";

/// A program that prints the bay the display it takes gives.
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
    write_files(&freight, &FREIGHT);
    fs::write(
        freight.join("c/unused.c"),
        "This file isn't C, so building it would fail.\n",
    )
    .unwrap();

    let yard = root.join("yard");
    fs::create_dir_all(&yard).unwrap();
    fs::write(yard.join("yard.croft"), YARD).unwrap();
    fs::write(yard.join("croft.toml"), YARD_MANIFEST).unwrap();

    root
}

/// Two targets taking an adapter each for their machine build the C both
/// share once, and only their own machine's file.
#[test]
fn each_target_builds_the_c_of_the_adapter_it_takes() {
    let root = machines_workspace("machines");
    let yard = root.join("yard");

    for (target, bay) in [("desktop", "1\n"), ("terminal", "2\n")] {
        let ran = croft_run(&yard, target);
        let (out, errors) = printed(&ran);

        assert!(ran.status.success(), "{target}: {errors}");
        assert_eq!(out, bay, "{target}");

        assert_eq!(
            copied_files(&yard, target),
            [
                "freight_board.c".to_string(),
                "freight_board.h".to_string(),
                format!("freight_{target}.c"),
            ]
        );
    }

    let ran = croft_run(&root.join("freight"), "own");
    let (out, errors) = printed(&ran);

    assert!(ran.status.success(), "{errors}");
    assert_eq!(out, "bay 2\n");
    assert_eq!(
        copied_files(&root.join("freight"), "own"),
        ["board.c", "freight_board.h", "terminal.c"]
    );

    fs::remove_dir_all(root).ok();
}

/// A program with a lamp port and two adapters for it, each naming its own
/// C file in a folder of its own, and its own library. The dim lamp's
/// header sits beside its C.
const LAMPS: [(&str, &str); 8] = [
    (
        "croft.toml",
        "[package]\nname = \"lamps\"\n\n\
         [target.bright]\nmain = \"lamp.main\"\n\n[target.bright.adapters]\nlamp.glow = \"bright_lamp.glow\"\n\n\
         [target.dim]\nmain = \"lamp.main\"\n\n[target.dim.adapters]\nlamp.glow = \"dim_lamp.glow\"\n",
    ),
    (
        "lamp/lamp.croft",
        "module lamp\n\nimport { print } from std.console\n\n@export\n@port\nfn glow(): Int\n\n\
         @io\nfn main() {\n  let level = glow()\n\n  print(\"{level}\")\n}\n",
    ),
    (
        "lamp/bright_lamp.croft",
        "module bright_lamp\n\n@adapter(lamp.glow, native: \"../c/bright/bright.c\", libraries: [\"m\"])\nfn glow(): Int { native bright_glow() }\n",
    ),
    (
        "lamp/dim_lamp.croft",
        "module dim_lamp\n\n@adapter(lamp.glow, libraries: \"c\", native: [\"../c/dim/dim.c\"])\nfn glow(): Int { native dim_glow() }\n",
    ),
    (
        "c/bright/bright.c",
        "#include \"bright.h\"\n\nlong bright_glow(void)\n{\n    return 9;\n}\n",
    ),
    ("c/bright/bright.h", "long bright_glow(void);\n"),
    (
        "c/dim/dim.c",
        "#include \"dim.h\"\n\nlong dim_glow(void)\n{\n    return DIM_LEVEL;\n}\n",
    ),
    ("c/dim/dim.h", "#define DIM_LEVEL 2\n\nlong dim_glow(void);\n"),
];

/// Two targets taking two adapters with different C and libraries each
/// copy only their own adapter's C, with the header beside it, and link
/// only its library. The program's own files keep their names.
#[test]
fn a_target_builds_and_links_only_the_c_of_adapters_it_takes() {
    let folder = std::env::temp_dir().join(format!("croft_cli_lamps_{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    write_files(&folder, &LAMPS);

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

    for (target, level, copied, library, left_out) in [
        ("bright", "9\n", vec!["bright.c", "bright.h"], "-lm", "-lc"),
        ("dim", "2\n", vec!["dim.c", "dim.h"], "-lc", "-lm"),
    ] {
        fs::remove_file(&log).ok();

        let ran = Command::new(env!("CARGO_BIN_EXE_croft"))
            .arg("run")
            .arg(&folder)
            .args(["--target", target])
            .env("CC", &cc)
            .env("PKG_CONFIG", folder.join("no-pkg-config"))
            .output()
            .expect("croft runs");
        let (out, errors) = printed(&ran);

        assert!(ran.status.success(), "{target}: {out}{errors}");
        assert_eq!(out, level, "{target}");
        assert_eq!(copied_files(&folder, target), copied, "{target}");

        let called = fs::read_to_string(&log).unwrap();
        let words: Vec<&str> = called.split_whitespace().collect();

        assert!(words.contains(&library), "{target}: {called}");
        assert!(!words.contains(&left_out), "{target}: {called}");
    }

    fs::remove_dir_all(folder).ok();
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
