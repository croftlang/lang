//! Native adapter functions that wait through the scheduler: a task gives
//! up its turn, and code outside the tasks gives them turns, until a socket
//! is ready or a time comes. The program in `tests/waits` uses a pipe, and
//! the one in `tests/timers` uses `Clock.wait`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long a run may take. A task that can't give up its turn holds up
/// every task, so the broken program never finishes.
const RUN_LIMIT: Duration = Duration::from_secs(60);

/// Whether a C compiler named `cc` is installed.
fn has_c_compiler() -> bool {
    Command::new("cc")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// A copy of `tests/<program>` in a fresh folder for `target`, so the
/// tests don't build over each other.
fn project(program: &str, target: &str) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(program);
    let folder = std::env::temp_dir().join(format!(
        "croft_cli_{program}_{target}_{}",
        std::process::id()
    ));

    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(&folder).unwrap();

    for entry in fs::read_dir(&source).unwrap() {
        let path = entry.unwrap().path();
        fs::copy(&path, folder.join(path.file_name().unwrap())).unwrap();
    }

    folder
}

/// What the pipe program prints when built and run for `target`.
fn run(target: &str) -> Option<String> {
    run_program("waits", target)
}

/// What `tests/<program>` prints when built and run for `target`.
fn run_program(program: &str, target: &str) -> Option<String> {
    if !has_c_compiler() {
        eprintln!("skipping: no C compiler named `cc`");
        return None;
    }

    let folder = project(program, target);
    let mut child = Command::new(env!("CARGO_BIN_EXE_croft"))
        .arg("run")
        .arg(&folder)
        .args(["--target", target])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("croft runs");

    let started = Instant::now();

    while child.try_wait().expect("croft is running").is_none() {
        if started.elapsed() > RUN_LIMIT {
            child.kill().ok();
            panic!("still running after {} s", RUN_LIMIT.as_secs());
        }

        std::thread::sleep(Duration::from_millis(20));
    }

    let output = child.wait_with_output().expect("croft finished");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    fs::remove_dir_all(&folder).ok();

    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The reader gives up its turn while the pipe is empty, so the writer
/// runs. Once the write wakes the reader, it joins the end of the tasks
/// due a turn, after the writer, so the writer's next print comes first.
#[test]
fn gives_up_a_task_turn_while_a_socket_isnt_ready() {
    let Some(printed) = run("tasks") else {
        return;
    };

    assert_eq!(printed, "waiting\none\ntwo\nwrote\nread 7\n");
}

/// Code outside the tasks gives them turns while it waits, and reads as
/// soon as the writer has written, before the writer's next turn.
#[test]
fn gives_the_tasks_turns_while_code_outside_them_waits() {
    let Some(printed) = run("outside") else {
        return;
    };

    assert_eq!(printed, "one\ntwo\nread 7\nwrote\n");
}

/// With every task waiting, the scheduler waits for the socket to be
/// ready, here once another process writes.
#[test]
fn waits_for_a_socket_when_every_task_is_waiting() {
    let Some(printed) = run("later") else {
        return;
    };

    assert_eq!(printed, "waiting\nread 9\n");
}

/// A task waits on the pipe two operations down from the one `spawn`
/// started, and the writer runs meanwhile, even between the operations.
#[test]
fn gives_up_a_task_turn_in_operations_it_calls() {
    let Some(printed) = run("helped") else {
        return;
    };

    assert_eq!(printed, "waiting\none\nreading\ntwo\nwrote\nread 14\n");
}

/// Tasks waiting for different times finish in the order their time comes,
/// and together take about as long as the longest wait.
#[test]
fn gives_up_a_task_turn_while_it_waits_for_a_time() {
    let Some(printed) = run_program("timers", "tasks") else {
        return;
    };

    assert_eq!(
        printed,
        "first\nfast\nmiddle\nslow\ntook about as long as the longest wait\n"
    );
}

/// Code outside the tasks gives them turns while it waits for a time.
#[test]
fn gives_the_tasks_turns_while_code_outside_them_waits_for_a_time() {
    let Some(printed) = run_program("timers", "outside") else {
        return;
    };

    assert_eq!(printed, "task\noutside\n");
}

/// A program with no tasks waits for the time on its own.
#[test]
fn waits_for_a_time_without_tasks() {
    let Some(printed) = run_program("timers", "alone") else {
        return;
    };

    assert_eq!(printed, "waited\n");
}
