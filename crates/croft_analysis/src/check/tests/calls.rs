//! Calling port functions by name, in full, and under a name given with
//! `as` in an `import`.

use super::{check_files, errors};

/// A module that exports a port function, a function and a value, for other
/// modules to use.
const DUNGEON: &str = "module dungeon\n\
     import { print } from std.console\n\
     @export\n@port\nfn pressed(): Int\n\
     struct RoomId: Int\n\
     @export\nstruct Moved { to: Int }\n\
     @export\n@io\nfn greet(): Unit { print(\"hello\") }\n";

/// The errors in `DUNGEON` and `main`, checked as one program.
fn program(main: &str) -> Vec<String> {
    match check_files(&[DUNGEON, main]) {
        Ok(_) => Vec::new(),
        Err(errors) => errors,
    }
}

/// The errors in a `game` module over `DUNGEON` with `imports`, whose `run`
/// has `body`.
fn game(imports: &str, body: &str) -> Vec<String> {
    program(&format!(
        "module game\n{imports}\n@io\nfn run(): Unit {{\n{body}\n}}\n"
    ))
}

#[test]
fn calls_a_port_from_another_module_by_the_name_it_is_given() {
    let imports =
        "import { print as say } from std.console\nimport { pressed as keys } from dungeon";
    let body = "say(keys().to_string())";

    assert_eq!(game(imports, body), Vec::<String>::new());
}

#[test]
fn calls_a_port_by_its_own_name_or_in_full() {
    let imports = "import { print } from std.console\nimport { pressed } from dungeon";
    let body = "print(pressed().to_string())\nprint(dungeon.pressed().to_string())";

    assert_eq!(game(imports, body), Vec::<String>::new());
}

#[test]
fn names_the_name_an_import_gives_a_port() {
    let renamed = game("import { print as say } from std.console", "print(\"hi\")");

    assert_eq!(renamed, ["`print` is imported as `say`, so call it `say`"]);
}

#[test]
fn checks_what_an_import_brings_in_from_a_module() {
    let unexported = game("import { RoomId } from dungeon", "Unit");
    assert_eq!(unexported, ["module `dungeon` doesn't export `RoomId`"]);

    let missing = game("import { beep } from dungeon", "Unit");
    assert_eq!(missing, ["module `dungeon` doesn't export `beep`"]);
}

/// `@extern` lets C outside the program call a function, but only
/// `@export` lets another module use it.
#[test]
fn imports_an_extern_function_only_when_it_is_exported() {
    let ledger = |decorators: &str| {
        format!(
            "module ledger\n{decorators}\nfn add(a: Int, b: Int): Int {{ a + b }}\n\n\
             module till\nimport {{ add }} from ledger\nfn run(): Int {{ add(1, 2) }}\n"
        )
    };

    assert_eq!(
        errors(&ledger("@extern")),
        ["module `ledger` doesn't export `add`"]
    );
    assert_eq!(errors(&ledger("@export, @extern")), Vec::<String>::new());
}

#[test]
fn calls_a_standard_port_from_its_standard_module() {
    let notes = "module notes\n\
         import { FileError, read, write } from std.files\n\
         @io\nfn run(): Result<Unit, FileError> {\n\
         let data = read(\"notes.txt\", 4096)?\nwrite(\"copy.txt\", data)\n}\n";

    assert_eq!(errors(notes), Vec::<String>::new());
}

#[test]
fn uses_a_name_given_with_as_in_place_of_the_declared_one() {
    let scoring = "module scoring\n\
         import { Moved as Step, greet as welcome } from dungeon\n\
         @io\nfn run(): Unit { welcome() }\n\
         fn to(moved: Step): Int { moved.to }\n";
    assert!(check_files(&[DUNGEON, scoring]).is_ok());

    let declared = scoring.replace("{ welcome() }", "{ greet() }");
    let found = check_files(&[DUNGEON, &declared]).err().unwrap();
    assert_eq!(
        found,
        ["`greet` is imported as `welcome`, so call it `welcome`"]
    );
}

#[test]
fn renames_a_built_in_method_on_import() {
    let source = "module words\nimport { pad_left as padded, trim as strip } from std.text\n\
                  fn f(text: String): String { text.strip().padded(7, \" \") }\n";
    assert!(errors(source).is_empty(), "{:?}", errors(source));
}

#[test]
fn renames_a_built_in_function_and_type_on_import() {
    let source = "module words\nimport { max as biggest } from std.numbers\n\
                  import { Map as Dict } from std.collections\n\
                  fn f(counts: Dict<String, Int>): Int { biggest(counts.length(), 1) }\n";
    assert!(errors(source).is_empty(), "{:?}", errors(source));
}

#[test]
fn says_a_renamed_built_in_method_is_called_on_a_value() {
    let source = "module words\nimport { pad_left as padded } from std.text\n\
                  fn f(text: String): String { padded(text, 7, \" \") }\n";
    assert_eq!(
        errors(source),
        ["`padded` is `pad_left`, which is a method: call it on the value it works on, as in `text.padded(...)`"]
    );
}

#[test]
fn calls_a_renamed_built_in_function_by_its_alias() {
    let source = "module words\nimport { max as biggest } from std.numbers\n\
                  fn f(n: Int): Int { max(n, 1) }\n";
    assert_eq!(
        errors(source),
        ["`max` is imported as `biggest`, so call it `biggest`"]
    );
}
