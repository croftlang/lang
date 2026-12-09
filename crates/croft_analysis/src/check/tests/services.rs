//! Services: calling their operations, private operations, and the `calls`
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

/// A service whose `play` calls its private `draw`, which clears the screen.
const GAME: &str = "service Game {\n\
                    fn play() {\n calls { Screen }\n} = draw()\n\
                    private fn draw() {\n calls { Screen }\n} = Screen.clear()\n\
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
    let domain = "domain Fun {\n contexts { Arcade }\n import { Game } from Arcade\n} = {\n Game.play()\n Arcade.Game.play()\n}";
    assert!(check_files(&[&arcade(GAME), domain]).is_ok());

    let domain =
        "domain Fun {\n contexts { Arcade }\n import { Game } from Arcade\n} = Game.draw()";
    assert_eq!(
        check_files(&[&arcade(GAME), domain]).err().unwrap(),
        ["`draw` is private to `Game`, so only its own operations can call it"]
    );
}

#[test]
fn keeps_a_private_operation_to_its_own_service() {
    assert_error(
        &arcade(&format!(
            "{GAME}\nservice Turns {{\n fn take() = Game.draw()\n}}"
        )),
        "`draw` is private to `Game`, so only its own operations can call it",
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
         private fn draw() {\n calls { Screen }\n} = Screen.clear()\n}",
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
                 service Game\ncalls { Screen }\nfn play() = draw()\n";
    let second = "context Arcade\nservice Game\nprivate fn draw() {\n calls { Screen }\n} = Screen.clear()\n";

    assert!(check_files(&[first, second]).is_ok());

    // Each file's `calls` are its own.
    let second = "context Arcade\nservice Game\nprivate fn draw() = Screen.clear()\n";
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
