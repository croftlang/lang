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
