//! Modules: header lines, the root module, `@export`, imports by module
//! name and imports that go round in a cycle.

use croft_syntax::SourceId;

use super::{assert_error, check_files, errors, parse_modules};
use crate::Manifest;

/// A `fares` module with one exported function and one it keeps.
const FARES: &str =
    "module fares\n\n@export\nfn fare(adults: Int): Int { adults * PRICE }\n\nconst PRICE: Int = 7\n";

#[test]
fn imports_and_names_in_full_what_a_module_exports() {
    let main = "import { fare } from fares\n\nfn total(): Int { fare(2) + fares.fare(1) }\n";

    assert!(check_files(&[FARES, main]).is_ok());
}

#[test]
fn keeps_what_a_module_doesnt_export() {
    let main = "import { PRICE } from fares\n";

    assert_eq!(
        check_files(&[FARES, main]).err().unwrap(),
        ["module `fares` doesn't export `PRICE`"]
    );
}

#[test]
fn names_the_root_module_main_without_a_croft_toml() {
    let program = check_files(&["fn one(): Int { 1 }\n"]).unwrap();

    assert!(program.contexts.contains_key("main"));
}

#[test]
fn names_the_root_module_after_the_package() {
    let toml = "[package]\nname = \"ferry-routes\"\nversion = \"0.1.0\"\n";
    let manifest = Manifest::parse(toml, SourceId(9)).unwrap();

    let files = parse_modules(
        "@export fn one(): Int { 1 }\n\nmodule harbour\nimport { one } from ferry_routes\n\nfn two(): Int { one() + 1 }\n",
        0,
    );

    let program = crate::check::check(files, Some(manifest)).unwrap();

    assert!(program.contexts.contains_key("ferry_routes"));
    assert!(program.contexts.contains_key("harbour"));
}

#[test]
fn reports_modules_that_import_from_each_other() {
    let source = "module fares\nimport { dock } from harbour\n\n@export fn fare(): Int { 1 }\n\n\
                  module harbour\nimport { route } from routes\n\n@export fn dock(): Int { 2 }\n\n\
                  module routes\nimport { fare } from fares\n\n@export fn route(): Int { 3 }\n";

    assert_eq!(
        errors(source),
        [
            "modules can't import from each other in a cycle: `fares` imports from `harbour`, \
          which imports from `routes`, which imports from `fares`"
        ]
    );
}

#[test]
fn says_standard_modules_are_lowercase() {
    assert_error(
        "import { trim } from Std.Text\n",
        "standard modules are written in lowercase now: `std.text`",
    );
}
