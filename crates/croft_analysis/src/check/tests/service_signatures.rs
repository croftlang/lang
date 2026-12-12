//! Named signatures written in a service, which hold operations: what
//! they can call, what fits them, and who can call through them.

use super::{assert_error, errors};

/// An office with a `Log` port, a `Desk` service with a named signature
/// `Desk.Note`, a `Filing` service whose operation calls `Log`, and `extra`
/// added inside it.
fn office(extra: &str) -> String {
    format!(
        "context Office {{\n\
         port Log {{\n fn write(entry: String): Unit\n}}\n\
         port Bell {{\n fn ring(): Unit\n}}\n\
         service Filing {{\n\
         export {{ file }}\n\
         calls {{ Log }}\n\
         fn file(entry: String) = Log.write(entry)\n\
         }}\n\
         {extra}\n}}"
    )
}

#[test]
fn holds_operations_of_any_service_and_calls_through_them() {
    let source = office(
        "service Desk {\n\
         export { Note, take }\n\
         calls { Bell }\n\
         signature Note(entry: String): Unit\n\
         fn ring(entry: String) = Bell.ring()\n\
         fn take(notes: List<Note> where Length(0, 4)) = {\n\
         let taken = notes.map(note -> note(\"a\"))\n\
         }\n\
         fn run() = take([Filing.file, ring, entry -> Filing.file(entry)])\n\
         }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_named_signature_outside_a_service_calls_no_ports() {
    assert_error(
        &office("signature Note(entry: String): Unit {\n calls { Log }\n}"),
        "`Note` is written outside a service, so it's pure and can't call ports: write it in the service whose ports it calls",
    );
}

#[test]
fn an_operation_fits_only_a_named_signature_written_in_a_service() {
    assert_error(
        &office(
            "signature Plain(entry: String): Unit\n\
             service Desk {\n\
             fn pick() = {\n\
             let plain: Plain = Filing.file\n\
             }\n\
             }",
        ),
        "`Filing.file` doesn't fit `Plain`: it's a service operation, and `Plain` is written outside a service, so it's pure and holds only functions: write `Plain` in a service, or make `file` a function",
    );
}

#[test]
fn only_an_operation_calls_through_one() {
    assert_error(
        &office(
            "service Desk {\n\
             export { Note }\n\
             signature Note(entry: String): Unit\n\
             }\n\
             fn send(note: Desk.Note): Unit = note(\"a\")",
        ),
        "a `Desk.Note` is written in a service, so it can hold operations, and only a service operation or the domain can call one",
    );
}

#[test]
fn narrows_its_services_calls() {
    assert_error(
        &office(
            "service Desk {\n\
             calls { Bell }\n\
             signature Note(entry: String): Unit {\n calls { Log }\n}\n\
             }",
        ),
        "`Note` calls `Log`, which `Desk` doesn't list in its `calls`",
    );
}

#[test]
fn an_operation_of_the_same_service_calls_only_ports_it_lists() {
    assert_error(
        &office(
            "service Desk {\n\
             calls { Bell, Log }\n\
             signature Note(entry: String): Unit {\n calls { Log }\n}\n\
             fn ring(entry: String) {\n calls { Bell }\n} = Bell.ring()\n\
             fn pick() = {\n\
             let note: Note = ring\n\
             }\n\
             }",
        ),
        "`ring` doesn't fit `Desk.Note`: it calls `Bell`, which `Desk.Note` doesn't list in its `calls`",
    );
}

#[test]
fn a_next_ending_in_a_service_belongs_to_an_operation() {
    let found = errors(&office(
        "service Desk {\n\
         export { Note }\n\
         signature Note(entry: String): Unit\n\
         }\n\
         fn passing(entry: String, next: Next<Desk.Note>): Unit = next(entry)",
    ));

    assert_eq!(
        found,
        vec![
            "a `Next<Desk.Note>` runs operations, since `Desk.Note` is written in a service, so it can only be taken by a service operation or a named signature written in a service".to_string()
        ]
    );
}

#[test]
fn a_task_calls_through_one_without_pausing() {
    let source = office(
        "service Desk {\n\
         export { open }\n\
         signature Note(entry: String): Unit\n\
         fn open() = spawn note()\n\
         fn note() = {\n\
         let note: Note = Filing.file\n\
         note(\"a\")\n\
         }\n\
         }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}
