//! A package whose adapter calls a C library: its `[adapter.<name>]` table
//! lists the C and the library, and a target builds and links them only
//! when it binds that adapter. The library is built by the test, in the
//! package's `vendor` folder. Skipped where there's no C compiler or `ar`.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The package `greetings`, in the folder `greeter`: a port, an adapter calling the library, and one
/// that calls nothing. Its own target binds the native one, so it runs by
/// itself too. The adapter's C includes its own header by the name it's
/// copied to, `greetings_offset.h`, which works both ways.
const GREETER: [(&str, &str); 5] = [
    (
        "croft.toml",
        "[package]\nname = \"greetings\"\nversion = \"0.1.0\"\n\n\
         [adapter.NativeGreeter]\nnative = [\"greet.c\", \"offset.h\"]\nlibraries = [\"greet\"]\n\n\
         [target.desktop]\nmain = \"Tests.run\"\ninclude_folders = [\"vendor/include\"]\nlibrary_folders = [\"vendor/lib\"]\n\n\
         [target.desktop.adapters]\nGreeter = \"NativeGreeter\"\n",
    ),
    (
        "greeting.croft",
        "context Greeting {\n  export { Greeter, NativeGreeter, PlainGreeter }\n\n  port Greeter {\n    fn number(): Int\n  }\n\n  adapter NativeGreeter for Greeter {\n    fn number() = native read_greeting()\n  }\n\n  adapter PlainGreeter for Greeter {\n    fn number() = 7\n  }\n}\n",
    ),
    (
        "tests.croft",
        "context Tests {\n  service Tests {\n    fn run() {\n      calls { Console }\n      calls { Greeter } from Greeting\n    } = {\n      let number = Greeter.number()\n\n      Console.print(\"package {number}\")\n    }\n  }\n}\n",
    ),
    (
        "greet.c",
        "#include <greet.h>\n#include \"program.h\"\n#include \"greetings_offset.h\"\n\nvoid read_greeting(croft_int *out)\n{\n    *out = greet_number() + GREETING_OFFSET;\n}\n",
    ),
    ("offset.h", "#define GREETING_OFFSET 0\n"),
];

/// A program that prints the number the bound greeter gives.
const SHOP: &str = "\
context Till {
  export { Report }

  service Report {
    export { run }

    fn run() {
      calls { Console }
      calls { Greeter } from Greetings.Greeting
    } = {
      let number = Greeter.number()

      Console.print(\"{number}\")
    }
  }
}

domain Shop {
  contexts {
    Till uses Greetings.Greeting
  }

  import { Report } from Till
} = {
  Report.run()
}
";

/// The program's croft.toml: `desktop` binds the native greeter, `plain`
/// the one that calls nothing. Only the program's own target settings say
/// where the library is.
const SHOP_MANIFEST: &str = "\
[package]
name = \"shop\"

[dependencies]
greetings = { path = \"../greeter\" }

[target.desktop]
include_folders = [\"../greeter/vendor/include\"]
library_folders = [\"../greeter/vendor/lib\"]

[target.desktop.adapters]
Greeter = \"NativeGreeter\"

[target.plain]

[target.plain.adapters]
Greeter = \"PlainGreeter\"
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

/// A target that binds the package's native adapter builds its C, copied
/// with the package's name in front, and links its library. One that
/// binds the other adapter builds neither.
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
const FREIGHT: [(&str, &str); 7] = [
    (
        "croft.toml",
        "[package]\nname = \"freight\"\nversion = \"0.1.0\"\n\n\
         [adapter.NativeDisplay]\nnative = [\"c/board.c\", \"c/board.h\"]\n\n\
         [adapter.NativeDisplay.desktop]\nnative = [\"c/desktop.c\"]\n\n\
         [adapter.NativeDisplay.terminal]\nnative = [\"c/terminal.c\"]\n\n\
         [target.own]\nmain = \"Board.run\"\nmachine = \"terminal\"\n\n\
         [target.own.adapters]\nDisplay = \"NativeDisplay\"\n",
    ),
    (
        "dispatch.croft",
        "context Dispatch {\n  export { Display, NativeDisplay, Board }\n\n  port Display {\n    fn bay(): Int\n  }\n\n  adapter NativeDisplay for Display {\n    fn bay() = native board_bay()\n  }\n\n  service Board {\n    fn run() {\n      calls { Console }\n      calls { Display }\n    } = {\n      let bay = Display.bay()\n\n      Console.print(\"bay {bay}\")\n    }\n  }\n}\n",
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

/// A program with two targets binding `freight`'s adapter, one for each
/// machine.
const YARD_MANIFEST: &str = "\
[package]
name = \"yard\"

[dependencies]
freight = { path = \"../freight\" }

[target.desktop]
machine = \"desktop\"

[target.desktop.adapters]
Display = \"NativeDisplay\"

[target.terminal]
machine = \"terminal\"

[target.terminal.adapters]
Display = \"NativeDisplay\"
";

/// A program that prints the bay the bound display gives.
const YARD: &str = "\
context Gate {
  export { Report }

  service Report {
    export { run }

    fn run() {
      calls { Console }
      calls { Display } from Freight.Dispatch
    } = {
      let bay = Display.bay()

      Console.print(\"{bay}\")
    }
  }
}

domain Yard {
  contexts {
    Gate uses Freight.Dispatch
  }

  import { Report } from Gate
} = {
  Report.run()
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

/// Two targets binding one adapter for two machines each build the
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

/// `croft check` stops a target that binds the adapter without saying
/// which machine it's for, at the binding. A machine whose name is in the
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
        errors.contains("croft.toml:16:12: error: `NativeDisplay` has C for the machines `desktop` and `terminal`, but target `terminal` doesn't say which machine it's for: add one under `[target.terminal]`, such as `machine = \"terminal\"`"),
        "{errors}"
    );

    fs::remove_dir_all(root).ok();
}
