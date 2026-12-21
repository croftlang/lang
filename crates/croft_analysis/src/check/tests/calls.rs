//! `calls { ... } from` and names given with `as`, in `calls` and `import`.

use super::{check_files, errors};

/// A context that exports a port, a service and a value, for other contexts to use.
const DUNGEON: &str = "module dungeon\n\
     @export \
     port Keyboard {\n fn pressed(): Int\n}\n\
     value RoomId: Int\n\
     value Room {\n id: RoomId\n}\n\
     @export value Moved { to: Int }\n\
     @export service Greet {\n @export fn run(): Unit {\n calls { Console }\n} = Console.print(\"hello\") }\n\
     ";

/// The errors in `DUNGEON` and `main`, checked as one program.
fn program(main: &str) -> Vec<String> {
    match check_files(&[DUNGEON, main]) {
        Ok(_) => Vec::new(),
        Err(errors) => errors,
    }
}

/// The errors in a `Game` context over `DUNGEON`, whose `Main.run` has
/// `contract` and `body`.
fn game(contract: &str, body: &str) -> Vec<String> {
    program(&format!(
        "module game\nservice Main {{ fn run(): Unit {{\n{contract}\n}} = {{\n{body}\n}} }}\n"
    ))
}

#[test]
fn calls_a_port_from_another_context_by_the_name_it_is_given() {
    let contract = "calls { Keyboard as keys } from dungeon\n calls { Console as out }";
    let body = "out.print(keys.pressed().to_string())";

    assert_eq!(game(contract, body), Vec::<String>::new());
}

#[test]
fn calls_a_port_by_its_own_name() {
    let contract = "calls { Keyboard } from dungeon\n calls { Console }";
    let body = "Console.print(Keyboard.pressed().to_string())";

    assert_eq!(game(contract, body), Vec::<String>::new());
}

#[test]
fn names_the_name_calls_gives_a_port() {
    let renamed = game("calls { Console as out }", "Console.print(\"hi\")");
    assert_eq!(
        renamed,
        ["can't find `Console` here: `calls` names it `out`"]
    );

    let snake_case = game("calls { Console }", "console.print(\"hi\")");
    assert_eq!(
        snake_case,
        ["can't find `console` here: `calls` names it `Console`"]
    );
}

#[test]
fn checks_what_calls_brings_in_from_a_context() {
    let service = game("calls { Greet } from dungeon", "Unit");
    assert_eq!(
        service,
        ["expected a port or channel, but `Greet` is a service"]
    );

    let unexported = game("calls { Screen } from dungeon", "Unit");
    assert_eq!(unexported, ["module `dungeon` doesn't export `Screen`"]);

    let unlisted = program(
        "module arcade\n\nmodule game\nservice Main { fn run(): Unit {\ncalls { Keyboard } from arcade\n} = Unit }\n",
    );
    assert_eq!(unlisted, ["module `arcade` doesn't export `Keyboard`"]);
}

#[test]
fn lists_each_called_port_once_under_a_free_name() {
    let twice = game(
        "calls { Console, Keyboard as Console } from dungeon",
        "Unit",
    );
    assert!(twice.contains(&"`Console` is already in `calls`".to_string()));

    let taken = program(
        "module game\nimport { Greet } from dungeon\nservice Main { fn run(): Unit {\ncalls { Console as Greet }\n} = Unit }\n",
    );
    assert_eq!(
        taken,
        ["`Greet` already names something here, so `Console` can't be called that"]
    );
}

#[test]
fn a_service_calls_a_port_from_another_context() {
    let arcade = "module arcade\n\
         service Play { fn run(): Int {\n calls { Keyboard as keys } from dungeon\n} = keys.pressed() }\n\
         ";

    let upstream = "module game\nservice Main { fn run(): Unit {\ncalls { Console }\n} = Unit }\n";
    assert!(check_files(&[DUNGEON, arcade, upstream]).is_ok());
}

#[test]
fn calls_a_standard_port_from_its_standard_context() {
    let notes = "module notes\n\
         import { FileError } from std.files\n\
         service Keep { fn run(): Result<Unit, FileError> {\n calls { Files as disk } from std.files\n} = {\n\
         let data = disk.read(\"notes.txt\", 4096)?\n disk.write(\"copy.txt\", data)\n} }\n\
         ";

    assert_eq!(errors(notes), Vec::<String>::new());
}

#[test]
fn uses_a_name_given_with_as_in_place_of_the_declared_one() {
    let scoring = "module scoring\n\
         import { Moved as Step, Greet as Welcome } from dungeon\n\
         service Start { fn run(): Unit = Welcome.run() }\n\
         fn to(moved: Step): Int = moved.to\n\
         ";
    let main = "module game\nservice Main { fn run(): Unit {\ncalls { Console }\n} = Unit }\n";
    assert!(check_files(&[DUNGEON, scoring, main]).is_ok());

    let declared = scoring.replace("= Welcome.run()", "= Greet.run()");
    let found = check_files(&[DUNGEON, &declared, main]).err().unwrap();
    assert_eq!(found, ["can't find `Greet.run` here"]);
}

#[test]
fn keeps_the_name_of_a_built_in_method() {
    let source = "module words\nimport { trim as strip } from std.text\n";
    assert_eq!(
        errors(source),
        ["`trim` is built in, so it can't be renamed"]
    );
}
