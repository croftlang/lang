//! Named signatures and `@io`: a pure `@signature` holds only pure
//! functions and lambdas, an `@io @signature` holds either kind, and only
//! `@io` code calls through an `@io` one.

use super::{assert_error, errors};

/// An office with two port functions, an `@io` function `file` that calls
/// one, and `extra`.
fn office(extra: &str) -> String {
    format!(
        "module office\n\
         @port\nfn write(entry: String & Length(0, 65535)): Unit\n@port\nfn ring(): Unit\n\
         @io\nfn file(entry: String) {{ write(entry) }}\n\
         {extra}\n"
    )
}

#[test]
fn holds_io_functions_and_calls_through_them() {
    let source = office(
        "@io @signature\nfn Note(entry: String): Unit\n\
         @io\nfn chime(entry: String) { ring() }\n\
         @io\nfn take(notes: List<Note> & Length(0, 4)) {\n\
         let taken = notes.map(note -> note(\"a\"))\n\
         }\n\
         @io\nfn run() { take([file, chime, entry -> file(entry)]) }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_pure_signature_holds_only_pure_functions() {
    assert_error(
        &office(
            "@signature\nfn Plain(entry: String): Unit\n\
             @io\nfn pick() {\n\
             let plain: Plain = file\n\
             }",
        ),
        "`file` doesn't fit `Plain`: it's `@io`, and `Plain` isn't, so it holds only pure functions: write `@io` above `Plain`, or make `file` pure",
    );
}

#[test]
fn only_io_code_calls_through_an_io_signature() {
    assert_error(
        &office(
            "@io @signature\nfn Note(entry: String): Unit\n\
             fn send(note: Note): Unit { note(\"a\") }",
        ),
        "`send` calls through a `Note`, which is `@io`, so it needs `@io`",
    );

    assert_eq!(
        errors(&office(
            "@io @signature\nfn Note(entry: String): Unit\n\
             @io\nfn send(note: Note): Unit { note(\"a\") }"
        )),
        Vec::<String>::new()
    );
}

#[test]
fn a_next_of_an_io_signature_is_called_from_io_code() {
    let found = errors(&office(
        "@io @signature\nfn Note(entry: String): Unit\n\
         fn passing(entry: String, next: Next<Note>): Unit { next(entry) }",
    ));

    assert_eq!(
        found,
        vec!["`passing` calls through a `Note`, which is `@io`, so it needs `@io`"]
    );
}

#[test]
fn a_task_calls_through_one_without_pausing() {
    let source = office(
        "@io @signature\nfn Note(entry: String): Unit\n\
         @io\nfn open() { spawn note() }\n\
         @task\nfn note() {\n\
         let note: Note = file\n\
         note(\"a\")\n\
         }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}
