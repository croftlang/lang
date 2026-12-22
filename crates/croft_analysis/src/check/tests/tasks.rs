//! `spawn`: where it's allowed and what it can start.

use super::{assert_error, errors};

/// An office with a port function `log` and `extra` beside it.
fn office(extra: &str) -> String {
    format!(
        "module office\n\
         @port\nfn log(entry: String & Length(0, 65535)): Unit\n\
         {extra}\n"
    )
}

#[test]
fn spawns_a_task_from_an_io_function() {
    let source = office(
        "@io\nfn open() {\nspawn note(\"a\")\nspawn note(\"b\")\n}\n\
         @task\nfn note(entry: String) { log(entry) }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn spawns_only_from_io_functions() {
    assert_error(
        &office(
            "@task\nfn note(entry: String) { log(entry) }\n\
             fn busy() { spawn note(\"a\") }",
        ),
        "`busy` starts a task with `spawn`, so it needs `@io`",
    );
}

#[test]
fn spawns_only_tasks() {
    assert_error(
        &office(
            "fn twice(count: Int) { Unit }\n\
             @io\nfn open() { spawn twice(2) }",
        ),
        "`spawn` only starts a function with `@task` above it, such as `spawn answer(request)`",
    );
}

#[test]
fn spawns_no_tasks_from_a_task() {
    assert_error(
        &office(
            "@io\nfn open() { spawn note(\"a\") }\n\
             @task\nfn note(entry: String) {\nspawn copy(entry)\n}\n\
             @task\nfn copy(entry: String) { log(entry) }",
        ),
        "`note` can't spawn tasks, because `spawn` starts it as a task and a task can't start tasks of its own",
    );
}

#[test]
fn spawns_no_tasks_from_what_a_task_calls() {
    assert_error(
        &office(
            "@io\nfn open() { spawn note(\"a\") }\n\
             @task\nfn note(entry: String) { keep(entry) }\n\
             @io\nfn keep(entry: String) {\nspawn copy(entry)\n}\n\
             @task\nfn copy(entry: String) { log(entry) }",
        ),
        "`keep` can't spawn tasks, because the task `note` calls it and a task can't start tasks of its own",
    );
}

#[test]
fn keeps_a_task_from_a_modules_let_mut() {
    assert_error(
        &office(
            "let mut count: Int = 0\n\
             @io\nfn open() { spawn note(\"a\") }\n\
             @task\nfn note(entry: String) { keep(entry) }\n\
             @io\nfn keep(entry: String) {\ncount = count + 1\n}",
        ),
        "task `note` reaches `count`, a module's `let mut` through `keep`, but tasks share nothing but channels",
    );
}
