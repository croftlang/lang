//! An adapter with C for each machine: `[adapter.<name>.<machine>]` tables
//! in croft.toml, and the `machine` a target is for.

use croft_syntax::{parse, SourceId};

use crate::manifest::{Manifest, PackageAdapters};

/// A context with a `Display` port, an adapter calling native C and one
/// that doesn't, and a service the targets run.
const DISPATCH: &str = "context Dispatch {
  export { Display, NativeDisplay, PlainDisplay, Board }

  port Display {
    fn show(count: Int): Unit
  }

  adapter NativeDisplay for Display {
    fn show(count) = native show_count(count)
  }

  adapter PlainDisplay for Display {
    fn show(count) = Unit
  }

  service Board {
    fn run() {
      calls { Display }
    } = Display.show(3)
  }
}
";

/// The `[adapter.NativeDisplay]` tables: C on every machine, then more for
/// `spectrum` and `desktop`.
const TABLES: &str = "[adapter.NativeDisplay]
native = [\"c/board.c\", \"c/board.h\"]

[adapter.NativeDisplay.spectrum]
native = [\"c/spectrum.c\"]

[adapter.NativeDisplay.desktop]
native = [\"c/desktop.c\"]
libraries = [\"SDL2\"]
";

/// A croft.toml with `TABLES` and one target, `zx`, with `machine` as
/// given (a whole line, or empty for none) and `Display` bound to `bound`.
fn manifest(machine: &str, bound: &str) -> String {
    format!(
        "[package]\nname = \"dispatch\"\n\n{TABLES}\n[target.zx]\nmain = \"Board.run\"\n{machine}\n\n[target.zx.adapters]\nDisplay = \"{bound}\"\n"
    )
}

/// The errors checking `DISPATCH` with `toml` gives, each with its line.
fn errors(toml: &str) -> Vec<String> {
    let manifest = Manifest::parse(toml, SourceId(1)).unwrap_or_else(|e| panic!("{}", e.message));
    let file = parse(DISPATCH, SourceId(0)).expect("valid syntax");

    match crate::check(vec![file], Some(manifest)) {
        Ok(_) => Vec::new(),
        Err(errors) => (errors.into_iter())
            .map(|error| format!("{}: {}", error.span.line, error.message))
            .collect(),
    }
}

/// The message `Manifest::parse` gives for `toml`, with its line.
fn parse_error(toml: &str) -> String {
    let error = Manifest::parse(toml, SourceId(1)).unwrap_err();

    format!("{}: {}", error.span.line, error.message)
}

/// A machine's table takes `native` and `libraries`, like the adapter's
/// own, and a target says which machine it's for.
#[test]
fn reads_the_c_for_each_machine() {
    let manifest = Manifest::parse(
        &manifest("machine = \"spectrum\"", "NativeDisplay"),
        SourceId(1),
    )
    .unwrap();
    let table = &manifest.adapters[0];

    let native: Vec<&str> = table.native.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(native, ["c/board.c", "c/board.h"]);

    let machines: Vec<&str> = (table.machines.iter())
        .map(|machine| machine.name.name.as_str())
        .collect();
    assert_eq!(machines, ["desktop", "spectrum"]);

    let desktop = table.machine("desktop").unwrap();
    assert_eq!(desktop.native[0].name, "c/desktop.c");
    assert_eq!(desktop.libraries[0].name, "SDL2");
    assert_eq!(
        table.machine("spectrum").unwrap().native[0].name,
        "c/spectrum.c"
    );
    assert!(table.machine("c64").is_none());

    let machine = manifest.targets[0].machine.as_ref().unwrap();
    assert_eq!((machine.name.as_str(), machine.span.line), ("spectrum", 16));
}

/// A machine's name is plain, like a target's, and its table's files and
/// libraries are checked as the adapter's own are.
#[test]
fn reports_a_wrongly_written_machine_table() {
    let wrong = [
        (
            "[adapter.NativeDisplay.\"zx spectrum\"]\nnative = [\"c/spectrum.c\"]\n",
            "4: `zx spectrum` can't be a machine name: use only ASCII letters, digits, `_` and `-`, not starting with `-`, such as `machine = \"spectrum\"`",
        ),
        (
            "[adapter.NativeDisplay.spectrum]\nnative = [\"../shared/spectrum.c\"]\n",
            "5: native file `../shared/spectrum.c` isn't inside the project: an adapter's C files must be, so they go wherever the project does",
        ),
        (
            "[adapter.NativeDisplay.desktop]\nlibraries = [\"-lSDL2\"]\n",
            "5: library `-lSDL2` is written without `-l`: use `\"SDL2\"`",
        ),
        (
            "[adapter.NativeDisplay.spectrum]\nnative = [\"c/spectrum.c\"]\nnative_files = [\"c/more.c\"]\n",
            "6: unknown field `native_files`, expected `native` or `libraries`",
        ),
        (
            "[adapter.NativeDisplay]\nnattive = [\"c/board.c\"]\n",
            "5: invalid type: sequence, expected `native`, `libraries`, or a machine's table such as `[adapter.NativeScreen.spectrum]`",
        ),
    ];

    for (tables, message) in wrong {
        let toml = format!("[package]\nname = \"dispatch\"\n\n{tables}");

        assert_eq!(parse_error(&toml), message, "{toml}");
    }
}

/// A target's `machine` is a plain name, like a target's.
#[test]
fn reports_a_wrongly_written_machine() {
    let wrong = [
        (
            "machine = \"zx spectrum\"",
            "16: `zx spectrum` can't be a machine name: use only ASCII letters, digits, `_` and `-`, not starting with `-`, such as `machine = \"spectrum\"`",
        ),
        (
            "machine = \"\"",
            "16: the machine name is empty: use ASCII letters, digits, `_` and `-`, such as `machine = \"spectrum\"`",
        ),
    ];

    for (line, message) in wrong {
        assert_eq!(parse_error(&manifest(line, "NativeDisplay")), message);
    }
}

/// A target for a machine the adapter has a table for binds it.
#[test]
fn binds_an_adapter_with_c_for_the_target_machine() {
    let toml = manifest("machine = \"spectrum\"", "NativeDisplay");

    assert_eq!(errors(&toml), Vec::<String>::new());
}

/// A target binding an adapter with machine tables says which machine
/// it's for, at the binding.
#[test]
fn reports_a_target_without_a_machine() {
    let toml = manifest("", "NativeDisplay");

    assert_eq!(
        errors(&toml),
        ["19: `NativeDisplay` has C for the machines `desktop` and `spectrum`, but target `zx` doesn't say which machine it's for: add one under `[target.zx]`, such as `machine = \"desktop\"`"]
    );
}

/// A target for a machine the adapter has no table for can't bind it.
#[test]
fn reports_a_machine_the_adapter_has_no_c_for() {
    let toml = manifest("machine = \"c64\"", "NativeDisplay");

    assert_eq!(
        errors(&toml),
        ["19: `NativeDisplay` has C for the machines `desktop` and `spectrum`, but target `zx` is for the machine `c64`: set its `machine` to one of those, or bind another adapter"]
    );
}

/// An adapter with no machine tables works whatever the target's
/// `machine` says, or without one.
#[test]
fn an_adapter_without_machines_ignores_the_machine() {
    for machine in ["", "machine = \"c64\""] {
        assert_eq!(
            errors(&manifest(machine, "PlainDisplay")),
            Vec::<String>::new()
        );
    }
}

/// A program binding a package's adapter is checked against the machines
/// in the package's croft.toml.
#[test]
fn checks_a_package_adapter_against_its_machines() {
    let package_toml = format!("[package]\nname = \"freight\"\n\n{TABLES}");
    let package_tables = Manifest::parse(&package_toml, SourceId(8))
        .unwrap()
        .adapters;

    let program = "context Yard {
  export { Run }

  service Run {
    export { run }

    fn run() {
      calls { Display } from Freight.Dispatch
    } = Display.show(4)
  }
}

domain Shipping {
  contexts {
    Yard uses Freight.Dispatch
  }

  import { Run } from Yard
} = {
  Run.run()
}
";

    let check = |machine: &str| {
        let toml = format!("[package]\nname = \"shipping\"\n\n[target.zx]\n{machine}\n\n[target.zx.adapters]\nDisplay = \"NativeDisplay\"\n");

        let mut manifest = Manifest::parse(&toml, SourceId(9)).unwrap();
        manifest.package_adapters = vec![PackageAdapters {
            prefix: "Freight".to_string(),
            adapters: package_tables.clone(),
        }];

        let mut package = parse(DISPATCH, SourceId(1)).unwrap();
        package.package = Some("Freight".to_string());

        let files = vec![parse(program, SourceId(0)).unwrap(), package];

        match crate::check(files, Some(manifest)) {
            Ok(_) => Vec::new(),
            Err(errors) => (errors.into_iter()).map(|error| error.message).collect(),
        }
    };

    assert_eq!(check("machine = \"desktop\""), Vec::<String>::new());

    assert_eq!(
        check(""),
        ["`NativeDisplay` has C for the machines `desktop` and `spectrum`, but target `zx` doesn't say which machine it's for: add one under `[target.zx]`, such as `machine = \"desktop\"`"]
    );
}
