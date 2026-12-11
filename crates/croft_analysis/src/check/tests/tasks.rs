//! `spawn`: where it's allowed and what it can start.

use super::{assert_error, check_files, errors};

/// A context with a `Log` port and `extra` beside it.
fn office(extra: &str) -> String {
    format!(
        "context Office {{\n\
         export {{ Desk }}\n\
         port Log {{\n fn write(entry: String): Unit\n}}\n\
         {extra}\n}}"
    )
}

/// What spawning anywhere but a service's operation is told.
const ONLY_SERVICES: &str = "only services can spawn a task; start it from a service's operation";

#[test]
fn spawns_an_operation_from_a_service() {
    let source = office(
        "service Desk {\n\
         export { open }\n\
         calls { Log }\n\
         fn open() = {\n spawn note(\"a\")\n spawn note(\"b\")\n}\n\
         fn note(entry: String) = Log.write(entry)\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn spawns_another_services_operation() {
    let source = office(
        "service Desk {\n\
         export { open }\n\
         fn open() = spawn Notes.note(\"a\")\n}\n\
         service Notes {\n\
         export { note }\n\
         calls { Log }\n\
         fn note(entry: String) = Log.write(entry)\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn spawns_only_from_services() {
    assert_error(
        &office(
            "service Desk {\n\
             export { note }\n\
             calls { Log }\n\
             fn note(entry: String) = Log.write(entry)\n}\n\
             fn busy() = spawn Desk.note(\"a\")",
        ),
        ONLY_SERVICES,
    );

    let domain = "domain Work {\n contexts { Office }\n import { Desk } from Office\n} = {\n spawn Desk.note(\"a\")\n}";
    let source = office(
        "service Desk {\n\
         export { note }\n\
         calls { Log }\n\
         fn note(entry: String) = Log.write(entry)\n}",
    );

    assert_eq!(
        check_files(&[&source, domain]).err().unwrap(),
        [ONLY_SERVICES]
    );
}

#[test]
fn spawns_only_operations() {
    assert_error(
        &office(
            "fn twice(count: Int): Int = count * 2\n\
             service Desk {\n\
             export { open }\n\
             fn open() = spawn twice(2)\n}",
        ),
        "`spawn` only starts a service operation, such as `spawn answer(request)`",
    );
}

#[test]
fn spawns_only_operations_that_give_back_unit() {
    assert_error(
        &office(
            "service Desk {\n\
             export { open }\n\
             fn open() = spawn count()\n\
             fn count(): Int = 3\n}",
        ),
        "`spawn` only starts an operation that gives back `Unit`, since nothing waits for its result, but `Desk.count` gives back `Int`; have it handle its own errors",
    );
}
