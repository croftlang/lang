//! `spawn`: where it's allowed and what it can start.

use super::{assert_error, errors};

/// A context with a `Log` port and `extra` beside it.
fn office(extra: &str) -> String {
    format!(
        "module office\n\
         @port\nfn write(entry: String): Unit\n\
         {extra}\n"
    )
}

/// What spawning anywhere but a service's operation is told.
const ONLY_SERVICES: &str = "only services can spawn a task; start it from a service's operation";

#[test]
fn spawns_an_operation_from_a_service() {
    let source = office(
        "@io\n\
         \
         fn open() = {\nspawn note(\"a\")\nspawn note(\"b\")\n}\n@io\n@task\n\
         fn note(entry: String) = Log.write(entry)",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn spawns_another_services_operation() {
    let source = office(
        "@io\n\
         \
         fn open() = spawn note(\"a\")\n@io\n\
         @task\nfn note(entry: String) = Log.write(entry)",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn spawns_only_from_services() {
    assert_error(
        &office(
            "@io\n@task\n\
             \
             fn note(entry: String) = Log.write(entry)\n\
             fn busy() = spawn note(\"a\")",
        ),
        ONLY_SERVICES,
    );
}

#[test]
fn spawns_only_operations() {
    assert_error(
        &office(
            "@task\nfn twice(count: Int): Int = count * 2\n\
             @io\n\
             \
             fn open() = spawn twice(2)",
        ),
        "`spawn` only starts a service operation, such as `spawn answer(request)`",
    );
}

#[test]
fn spawns_only_operations_that_give_back_unit() {
    assert_error(
        &office(
            "@io\n\
             \
             fn open() = spawn count()\n\
             @io\n@task\nfn count(): Int = 3",
        ),
        "`spawn` only starts an operation that gives back `Unit`, since nothing waits for its result, but `Desk.count` gives back `Int`; have it handle its own errors",
    );
}

#[test]
fn spawns_no_tasks_from_a_task() {
    assert_error(
        &office(
            "@io\n\
             \
             fn open() = spawn note(\"a\")\n\
             @io\n@task\nfn note(entry: String) = {\nspawn write(entry)\n}\n@io\n@task\n\
             fn write(entry: String) = Log.write(entry)",
        ),
        "`Desk.note` can't spawn tasks, because `spawn` starts it as a task and a task can't start tasks of its own",
    );
}

#[test]
fn spawns_no_tasks_from_what_a_task_calls() {
    assert_error(
        &office(
            "@io\n\
             \
             fn open() = spawn note(\"a\")\n\
             @io\n@task\nfn note(entry: String) = keep(entry)\n@io\n\
             fn keep(entry: String) = {\nspawn write(entry)\n}\n@io\n@task\n\
             fn write(entry: String) = Log.write(entry)",
        ),
        "`Notes.keep` can't spawn tasks, because the task `Desk.note` calls it and a task can't start tasks of its own",
    );
}
