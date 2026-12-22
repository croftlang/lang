//! Pure by default: a function that reaches a port, a module's `let mut`, a
//! channel or `spawn`, itself or through what it calls, is marked `@io`.

use super::{assert_error, check_files, errors};

/// An `arcade` module with two port functions, and `extra`.
fn arcade(extra: &str) -> String {
    format!(
        "module arcade\n\
         @port\nfn clear(): Unit\n@port\nfn tick(): Int\n\
         {extra}\n"
    )
}

/// An exported `play`, which calls `draw`, which clears the screen.
const GAME: &str = "@export\n@io\nfn play() { draw() }\n@io\nfn draw() { clear() }";

#[test]
fn calls_io_functions_from_io_functions() {
    let source = arcade(&format!(
        "{GAME}\n@io\nfn take() {{ play() }}\n@io\nfn again() {{ take() }}"
    ));

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn needs_io_on_a_function_that_calls_an_io_function() {
    assert_error(
        &arcade(&format!("{GAME}\nfn take(): Unit {{ play() }}")),
        "`take` calls `play`, which is `@io`, so it needs `@io` too",
    );
}

#[test]
fn needs_io_on_each_function_on_the_way_to_a_port() {
    assert_eq!(
        errors(&arcade("fn play() { draw() }\nfn draw() { clear() }")),
        [
            "`play` calls `draw`, which needs `@io`, so it needs `@io` too",
            "`draw` calls `clear`, a port, so it needs `@io`",
        ]
    );
}

#[test]
fn needs_io_to_read_or_change_a_modules_let_mut() {
    let score = "let mut score: Int = 0\n";

    assert_error(
        &arcade(&format!("{score}fn read(): Int {{ score }}")),
        "`read` reads `score`, a module's `let mut`, so it needs `@io`",
    );

    assert_error(
        &arcade(&format!("{score}fn add() {{\n  score = score + 1\n}}")),
        "`add` changes `score`, a module's `let mut`, so it needs `@io`",
    );

    assert_eq!(
        errors(&arcade(&format!(
            "{score}@io\nfn add() {{\n  score = score + 1\n}}"
        ))),
        Vec::<String>::new()
    );
}

#[test]
fn needs_io_to_use_a_channel_or_spawn() {
    let quotes = "channel quotes: Channel<Int> & Length(0, 4)\n";

    assert_error(
        &arcade(&format!("{quotes}fn send() {{ quotes.send(1) }}")),
        "`send` uses `quotes`, a channel, so it needs `@io`",
    );

    assert_error(
        &arcade("@task\nfn beat() { Unit }\nfn start() { spawn beat() }"),
        "`start` starts a task with `spawn`, so it needs `@io`",
    );
}

#[test]
fn calls_an_io_function_of_another_module() {
    let main = "module fun\nimport { play } from arcade\n@io\nfn run(): Unit {\nplay()\narcade.play()\n}\n";
    assert!(check_files(&[&arcade(GAME), main]).is_ok());

    let main = "module fun\nimport { draw } from arcade\n@io\nfn run(): Unit { draw() }\n";
    assert_eq!(
        check_files(&[&arcade(GAME), main]).err().unwrap(),
        ["module `arcade` doesn't export `draw`"]
    );
}

#[test]
fn joins_a_module_written_in_several_files() {
    let first = "module arcade\n@port\nfn clear(): Unit\n@export\n@io\nfn play() { draw() }\n";
    let second = "module arcade\n@io\nfn draw() { clear() }\n";

    assert!(check_files(&[first, second]).is_ok());

    let second = "module arcade\n@io\nfn play() { Unit }\n";
    assert_eq!(
        check_files(&[first, second]).err().unwrap(),
        ["`play` is declared more than once"]
    );
}

#[test]
fn names_functions_in_snake_case() {
    assert_eq!(
        errors("module arcade\nfn Play() { Unit }\n"),
        ["function `Play` should be written in snake_case"]
    );
}
