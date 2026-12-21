//! Services: calling their operations, what each exports, and the `calls`
//! each operation lists.

use super::{assert_error, check_files, errors};

/// A context with a `Screen` and a `Console` port, a bare `Room`, and `extra`.
fn arcade(extra: &str) -> String {
    format!(
        "module arcade\n\
         port Screen {{\n fn clear(): Unit\n}}\n\
         port Clock {{\n fn tick(): Int\n}}\n\
         {extra}\n"
    )
}

/// A service that exports `play`, which calls `draw`, which clears the screen.
const GAME: &str = "@export service Game {\n\
                    @export \
                    fn play() {\n calls { Screen }\n} = draw()\n\
                    fn draw() {\n calls { Screen }\n} = Screen.clear()\n\
                    }";

#[test]
fn calls_operations_of_its_own_and_other_services() {
    let source = arcade(&format!(
        "{GAME}\nservice Turns {{\n fn take() = Game.play()\n fn again() = take()\n}}"
    ));

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn calls_an_operation_of_another_context() {
    let main = "module fun\nimport { Game } from arcade\nservice Main { fn run(): Unit {\n} = {\nGame.play()\narcade.Game.play()\n} }\n";
    assert!(check_files(&[&arcade(GAME), main]).is_ok());

    let main =
        "module fun\nimport { Game } from arcade\nservice Main { fn run(): Unit {\ncalls { Console }\n} = Game.draw() }\n";
    assert_eq!(
        check_files(&[&arcade(GAME), main]).err().unwrap(),
        [UNEXPORTED_DRAW]
    );
}

/// What calling `Game.draw` from outside `Game` is told.
const UNEXPORTED_DRAW: &str = "`draw` isn't exported from `Game`, so only `Game`'s own \
                               operations can call it: write `@export` above it";

#[test]
fn keeps_an_unexported_operation_to_its_own_service() {
    assert_error(
        &arcade(&format!(
            "{GAME}\nservice Turns {{\n fn take() = Game.draw()\n}}"
        )),
        UNEXPORTED_DRAW,
    );

    // A service with no `export` exports nothing, like a context.
    assert_error(
        &arcade(
            "service Game {\n fn play() = Unit\n}\nservice Turns {\n fn take() = Game.play()\n}",
        ),
        "`play` isn't exported from `Game`, so only `Game`'s own operations can call it: \
         write `@export` above it",
    );
}

#[test]
fn reads_a_services_export_and_calls_anywhere_among_its_operations() {
    let first = "module arcade\nport Screen {\n fn clear(): Unit\n}\n@export \
                 service Game\n@export fn play() = draw()\ncalls { Screen }\n";
    let second = "module arcade\nservice Game\n@export fn draw() = Screen.clear()\n\
                  calls { Screen }\n";
    let main = "module fun\nimport { Game } from arcade\nservice Main { fn run(): Unit {\n} = {\nGame.play()\nGame.draw()\n} }\n";

    assert!(check_files(&[first, second, main]).is_ok());

    // Lists written twice join, and a name in both is still reported.
    assert_eq!(
        errors(&arcade(
            "service Game {\n @export fn play() = Screen.clear()\n calls { Screen }\n \
             calls { Screen }\n}"
        )),
        ["`Screen` is already in `calls`"]
    );
}

#[test]
fn reaches_another_context_only_through_both_exports() {
    // `Arcade` exports `Game`, but `Game` doesn't export `draw`.
    let main =
        "module fun\nimport { Game } from arcade\nservice Main { fn run(): Unit {\ncalls { Console }\n} = arcade.Game.draw() }\n";
    assert_eq!(
        check_files(&[&arcade(GAME), main]).err().unwrap(),
        [UNEXPORTED_DRAW]
    );

    // `Game` exports `play`, but `Arcade` doesn't export `Game`.
    let hidden = "module arcade\nport Screen {\nfn clear(): Unit\n}\n".to_string()
        + &GAME.replacen("@export service", "service", 1);
    let main =
        "module fun\nimport { Game } from arcade\nservice Main { fn run(): Unit {\ncalls { Console }\n} = Game.play() }\n";
    assert_eq!(
        check_files(&[&hidden, main]).err().unwrap(),
        ["module `arcade` doesn't export `Game`"]
    );
}

#[test]
fn calls_a_service_only_through_its_operations() {
    assert_error(
        &arcade(&format!(
            "{GAME}\nservice Turns {{\n fn take() = Game()\n}}"
        )),
        "`Game` is a service, so call one of its operations: `Game.operation(...)`",
    );

    assert_error(
        &arcade(&format!("{GAME}\nfn take(): Unit = Game.play()")),
        "only a service operation can run another service",
    );
}

#[test]
fn gives_operations_the_calls_their_service_lists() {
    let source = arcade(
        "service Game {\n calls { Screen, Clock }\n fn play() = Screen.clear()\n\
         fn tick(): Int {\n calls { Clock }\n} = Clock.tick()\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());

    let source = arcade(
        "service Game {\n calls { Screen }\n fn tick(): Int {\n calls { Clock }\n} = Clock.tick()\n}",
    );

    assert_error(
        &source,
        "`tick` calls `Clock`, which `Game` doesn't list in its `calls`",
    );

    assert_error(
        &arcade("service Game {\n calls { Screen }\n fn tick(): Int = Clock.tick()\n}"),
        "can't find `Clock.tick` here",
    );
}

#[test]
fn lists_the_ports_of_another_operation_it_calls() {
    let source = arcade(
        "service Game {\n fn play() {\n calls { Clock }\n} = draw()\n\
         fn draw() {\n calls { Screen }\n} = Screen.clear()\n}",
    );

    assert_error(
        &source,
        "`play` calls `draw`, which calls `Screen`: add `Screen` to `play`'s `calls`",
    );

    // The ports of another service's operations aren't counted.
    let source = arcade(&format!(
        "{GAME}\nservice Turns {{\n fn take() {{\n calls {{ Clock }}\n}} = Game.play()\n}}"
    ));

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn joins_a_service_written_in_several_files() {
    let first = "module arcade\nport Screen {\n fn clear(): Unit\n}\n\
                 @export service Game\ncalls { Screen }\n@export fn play() = draw()\n";
    let second =
        "module arcade\nservice Game\nfn draw() {\n calls { Screen }\n} = Screen.clear()\n";

    assert!(check_files(&[first, second]).is_ok());

    // Each file may export its own operations, and the lists join.
    let second =
        "module arcade\nservice Game\n@export fn draw() {\n calls { Screen }\n} = Screen.clear()\n";
    let main = "module fun\nimport { Game } from arcade\nservice Main { fn run(): Unit {\n} = {\nGame.play()\nGame.draw()\n} }\n";
    assert!(check_files(&[first, second, main]).is_ok());

    // Each file's `calls` are its own.
    let second = "module arcade\nservice Game\nfn draw() = Screen.clear()\n";
    assert_eq!(
        check_files(&[first, second]).err().unwrap(),
        ["can't find `Screen.clear` here"]
    );

    let second = "module arcade\nservice Game\nfn play() = Unit\n";
    assert_eq!(
        check_files(&[first, second]).err().unwrap(),
        ["`Game.play` is declared more than once"]
    );
}

#[test]
fn names_services_and_operations_in_their_own_case() {
    assert_eq!(
        errors("module arcade\nservice game {\nfn Play() = Unit\n}\n"),
        [
            "service `game` should be written in PascalCase",
            "operation `Play` should be written in snake_case",
        ]
    );
}
