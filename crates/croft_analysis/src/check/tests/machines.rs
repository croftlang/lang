//! An adapter with C for each machine: `[adapter.<name>.<machine>]` tables
//! in croft.toml, and the `machine` a target is for.

use croft_syntax::SourceId;

use crate::manifest::{Manifest, PackageAdapters};

/// A module with a `show` port function and a function the targets run,
/// a module of adapters calling native C and one that doesn't.
const DISPATCH: &str = "module dispatch
\n@export\n@port
fn show(count: Int): Unit
\n@io\nfn run() { show(3) }\nmodule native_display

@adapter(dispatch.show)
fn show(count: Int): Unit { native show_count(count) }
module plain_display

@adapter(dispatch.show)
fn show(count: Int): Unit { Unit }
";

/// The `[adapter.native_display]` tables: C on every machine, then more for
/// `spectrum` and `desktop`.
const TABLES: &str = "[adapter.native_display]
native = [\"c/board.c\", \"c/board.h\"]

[adapter.native_display.spectrum]
native = [\"c/spectrum.c\"]

[adapter.native_display.desktop]
native = [\"c/desktop.c\"]
libraries = [\"SDL2\"]
";

/// A croft.toml with `TABLES` and one target, `zx`, with `machine` as
/// given (a whole line, or empty for none), filling `dispatch.show` from
/// the module of adapters `bound`.
fn manifest(machine: &str, bound: &str) -> String {
    format!(
        "[package]\nname = \"dispatch\"\n\n{TABLES}\n[target.zx]\nmain = \"dispatch.run\"\n{machine}\n\n[target.zx.adapters]\ndispatch.show = \"{bound}.show\"\n"
    )
}

/// The errors checking `DISPATCH` with `toml` gives, each with its line.
fn errors(toml: &str) -> Vec<String> {
    let manifest = Manifest::parse(toml, SourceId(1)).unwrap_or_else(|e| panic!("{}", e.message));
    let files = super::parse_modules(DISPATCH, 0);

    match crate::check(files, Some(manifest)) {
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
        &manifest("machine = \"spectrum\"", "native_display"),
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
            "[adapter.native_display.\"zx spectrum\"]\nnative = [\"c/spectrum.c\"]\n",
            "4: `zx spectrum` can't be a machine name: use only ASCII letters, digits, `_` and `-`, not starting with `-`, such as `machine = \"spectrum\"`",
        ),
        (
            "[adapter.native_display.spectrum]\nnative = [\"../shared/spectrum.c\"]\n",
            "5: native file `../shared/spectrum.c` isn't inside the project: an adapter's C files must be, so they go wherever the project does",
        ),
        (
            "[adapter.native_display.desktop]\nlibraries = [\"-lSDL2\"]\n",
            "5: library `-lSDL2` is written without `-l`: use `\"SDL2\"`",
        ),
        (
            "[adapter.native_display.spectrum]\nnative = [\"c/spectrum.c\"]\nnative_files = [\"c/more.c\"]\n",
            "6: unknown field `native_files`, expected `native` or `libraries`",
        ),
        (
            "[adapter.native_display]\nnattive = [\"c/board.c\"]\n",
            "5: invalid type: sequence, expected `native`, `libraries`, or a machine's table such as `[adapter.native_screen.spectrum]`",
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
        assert_eq!(parse_error(&manifest(line, "native_display")), message);
    }
}

/// A target for a machine the adapter has a table for binds it.
#[test]
fn binds_an_adapter_with_c_for_the_target_machine() {
    let toml = manifest("machine = \"spectrum\"", "native_display");

    assert_eq!(errors(&toml), Vec::<String>::new());
}

/// A target binding an adapter with machine tables says which machine
/// it's for, at the binding.
#[test]
fn reports_a_target_without_a_machine() {
    let toml = manifest("", "native_display");

    assert_eq!(
        errors(&toml),
        ["19: `native_display` has C for the machines `desktop` and `spectrum`, but target `zx` doesn't say which machine it's for: add one under `[target.zx]`, such as `machine = \"desktop\"`"]
    );
}

/// A target for a machine the adapter has no table for can't bind it.
#[test]
fn reports_a_machine_the_adapter_has_no_c_for() {
    let toml = manifest("machine = \"c64\"", "native_display");

    assert_eq!(
        errors(&toml),
        ["19: `native_display` has C for the machines `desktop` and `spectrum`, but target `zx` is for the machine `c64`: set its `machine` to one of those, or fill its ports from another module"]
    );
}

/// An adapter with no machine tables works whatever the target's
/// `machine` says, or without one.
#[test]
fn an_adapter_without_machines_ignores_the_machine() {
    for machine in ["", "machine = \"c64\""] {
        assert_eq!(
            errors(&manifest(machine, "plain_display")),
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

    let program = "module yard
import { show } from freight.dispatch

@export
@io
fn go() { show(4) }

module shipping
import { go } from yard

@io
fn main() { go() }
";

    let check = |machine: &str| {
        let toml = format!("[package]\nname = \"shipping\"\n\n[target.zx]\n{machine}\n\n[target.zx.adapters]\nfreight.dispatch.show = \"freight.native_display.show\"\n");

        let mut manifest = Manifest::parse(&toml, SourceId(9)).unwrap();
        manifest.package_adapters = vec![PackageAdapters {
            prefix: "freight".to_string(),
            adapters: package_tables.clone(),
        }];

        let mut files = super::parse_modules(program, 10);

        for mut package in super::parse_modules(DISPATCH, 1) {
            package.package = Some("freight".to_string());
            files.push(package);
        }

        match crate::check(files, Some(manifest)) {
            Ok(_) => Vec::new(),
            Err(errors) => (errors.into_iter()).map(|error| error.message).collect(),
        }
    };

    assert_eq!(check("machine = \"desktop\""), Vec::<String>::new());

    assert_eq!(
        check(""),
        ["`freight.native_display` has C for the machines `desktop` and `spectrum`, but target `zx` doesn't say which machine it's for: add one under `[target.zx]`, such as `machine = \"desktop\"`"]
    );
}
