//! Services: calling their operations, what each exports, and the `calls`
//! each operation lists.

use super::{assert_error, check_files, errors};

/// A context with a `Screen` and a `Console` port, a bare `Room`, and `extra`.
fn arcade(extra: &str) -> String {
    format!(
        "context Arcade {{\n\
         export {{ Game }}\n\
         port Screen {{\n fn clear(): Unit\n}}\n\
         port Clock {{\n fn tick(): Int\n}}\n\
         {extra}\n}}"
    )
}

/// A service that exports `play`, which calls `draw`, which clears the screen.
const GAME: &str = "service Game {\n\
                    export { play }\n\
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
    let main = "context Fun {\n import { Game } from Arcade\n service Main { fn run(): Unit {\n } = {\n Game.play()\n Arcade.Game.play()\n} }\n}";
    assert!(check_files(&[&arcade(GAME), main]).is_ok());

    let main =
        "context Fun {\n import { Game } from Arcade\n service Main { fn run(): Unit {\n calls { Console }\n } = Game.draw() }\n}";
    assert_eq!(
        check_files(&[&arcade(GAME), main]).err().unwrap(),
        [UNEXPORTED_DRAW]
    );
}

/// What calling `Game.draw` from outside `Game` is told.
const UNEXPORTED_DRAW: &str = "`draw` isn't exported from `Game`, so only `Game`'s own \
                               operations can call it: add it to `Game`'s `export`";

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
         add it to `Game`'s `export`",
    );
}

#[test]
fn exports_only_operations_the_service_declares() {
    assert_eq!(
        errors(&arcade(
            "service Game {\n export { play, nope }\n fn play() = Unit\n}"
        )),
        ["can't export `nope`: `Game` has no operation or named signature called `nope`"]
    );

    assert_eq!(
        errors(&arcade(
            "service Game {\n export { play, play }\n fn play() = Unit\n}"
        )),
        ["`play` is already in `Game`'s `export`"]
    );
}

#[test]
fn reads_a_services_export_and_calls_anywhere_among_its_operations() {
    let first = "context Arcade\nport Screen {\n fn clear(): Unit\n}\nexport { Game }\n\
                 service Game\nfn play() = draw()\nexport { play }\ncalls { Screen }\n";
    let second = "context Arcade\nservice Game\nfn draw() = Screen.clear()\n\
                  calls { Screen }\nexport { draw }\n";
    let main = "context Fun {\n import { Game } from Arcade\n service Main { fn run(): Unit {\n } = {\n Game.play()\n Game.draw()\n} }\n}";

    assert!(check_files(&[first, second, main]).is_ok());

    // Lists written twice join, and a name in both is still reported.
    assert_eq!(
        errors(&arcade(
            "service Game {\n fn play() = Screen.clear()\n calls { Screen }\n export { play }\n \
             calls { Screen }\n export { play }\n}"
        )),
        [
            "`Screen` is already in `calls`",
            "`play` is already in `Game`'s `export`"
        ]
    );
}

/// A context's `export` takes each name once too, across all its files.
#[test]
fn exports_each_name_from_a_context_once() {
    let first = "context Arcade\nexport { Game }\nservice Game\nfn play() = Unit\n";
    let second = "context Arcade\nexport { Game }\n";

    assert_eq!(
        check_files(&[first, second]).err().unwrap(),
        ["`Game` is already in `Arcade`'s `export`"]
    );
}

#[test]
fn reaches_another_context_only_through_both_exports() {
    // `Arcade` exports `Game`, but `Game` doesn't export `draw`.
    let main =
        "context Fun {\n import { Game } from Arcade\n service Main { fn run(): Unit {\n calls { Console }\n } = Arcade.Game.draw() }\n}";
    assert_eq!(
        check_files(&[&arcade(GAME), main]).err().unwrap(),
        [UNEXPORTED_DRAW]
    );

    // `Game` exports `play`, but `Arcade` doesn't export `Game`.
    let hidden =
        "context Arcade {\n port Screen {\n fn clear(): Unit\n}\n".to_string() + GAME + "\n}";
    let main =
        "context Fun {\n import { Game } from Arcade\n service Main { fn run(): Unit {\n calls { Console }\n } = Game.play() }\n}";
    assert_eq!(
        check_files(&[&hidden, main]).err().unwrap(),
        ["context `Arcade` doesn't export `Game`"]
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
    let first = "context Arcade\nexport { Game }\nport Screen {\n fn clear(): Unit\n}\n\
                 service Game\nexport { play }\ncalls { Screen }\nfn play() = draw()\n";
    let second =
        "context Arcade\nservice Game\nfn draw() {\n calls { Screen }\n} = Screen.clear()\n";

    assert!(check_files(&[first, second]).is_ok());

    // Each file may export its own operations, and the lists join.
    let second = "context Arcade\nservice Game\nexport { draw }\nfn draw() {\n calls { Screen }\n} = Screen.clear()\n";
    let main = "context Fun {\n import { Game } from Arcade\n service Main { fn run(): Unit {\n } = {\n Game.play()\n Game.draw()\n} }\n}";
    assert!(check_files(&[first, second, main]).is_ok());

    let second = "context Arcade\nservice Game\nexport { play }\nfn draw() {\n calls { Screen }\n} = Screen.clear()\n";
    assert_eq!(
        check_files(&[first, second]).err().unwrap(),
        ["`play` is already in `Game`'s `export`"]
    );

    // Each file's `calls` are its own.
    let second = "context Arcade\nservice Game\nfn draw() = Screen.clear()\n";
    assert_eq!(
        check_files(&[first, second]).err().unwrap(),
        ["can't find `Screen.clear` here"]
    );

    let second = "context Arcade\nservice Game\nfn play() = Unit\n";
    assert_eq!(
        check_files(&[first, second]).err().unwrap(),
        ["`Game.play` is declared more than once"]
    );
}

#[test]
fn names_services_and_operations_in_their_own_case() {
    assert_eq!(
        errors("context Arcade {\n service game {\n fn Play() = Unit\n}\n}"),
        [
            "service `game` should be written in PascalCase",
            "operation `Play` should be written in snake_case",
        ]
    );
}
