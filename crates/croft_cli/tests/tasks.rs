//! `croft size` on a program that spawns tasks: the task slots count as
//! static data, and the deepest stack goes through the steps the
//! scheduler gives turns to. It needs no C compiler.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

/// A service that spawns tasks which print a word. A task keeps its own
/// variables in its slot, so `loud`, a plain function with a long string
/// on the stack, makes the step the deepest way down.
const SOURCE: &str = "\
context Probe {
  service Start {
    calls { Console }

    fn run() = {
      spawn shout(\"one\")
      spawn shout(\"two\")
    }

    fn shout(word: String) = Console.print(loud(word))
  }

  fn loud(word: String): String where Length(0, 200) = word + word + word + \"!\"
}
";

/// The same program with four, eight and twelve task slots.
const MANIFEST: &str = "\
[package]
name = \"tasks\"

[target.four]
main = \"Start.run\"
tasks = 4

[target.eight]
main = \"Start.run\"
tasks = 8

[target.twelve]
main = \"Start.run\"
tasks = 12
";

/// Writes the program and `croft.toml` to a fresh folder.
fn project() -> PathBuf {
    let folder = std::env::temp_dir().join(format!("croft_cli_tasks_{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(&folder).unwrap();

    fs::write(folder.join("main.croft"), SOURCE).unwrap();
    fs::write(folder.join("croft.toml"), MANIFEST).unwrap();

    folder
}

/// What `croft size` prints for one target.
fn size(folder: &PathBuf, target: &str) -> String {
    let output: Output = Command::new(env!("CARGO_BIN_EXE_croft"))
        .arg("size")
        .arg(folder)
        .args(["--target", target])
        .output()
        .expect("croft runs");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// The number in the report's row called `name`, if it has one.
fn row(printed: &str, name: &str) -> Option<i64> {
    printed.lines().find_map(|line| {
        let (label, number) = line.rsplit_once(' ')?;

        (label.trim_end() == name).then(|| number.parse().ok())?
    })
}

/// Each four task slots add the same bytes of static data, and the deepest
/// stack runs through the task's step. The scheduler keeps lists of slot
/// numbers, two bytes each, so slots are counted four at a time to leave
/// the padding after those lists the same.
#[test]
fn size_counts_task_slots_and_steps() {
    let folder = project();

    let printed: Vec<String> = ["four", "eight", "twelve"]
        .iter()
        .map(|target| size(&folder, target))
        .collect();

    let data: Vec<i64> = (printed.iter())
        .map(|printed| row(printed, "Static data").unwrap())
        .collect();

    let four = data[1] - data[0];
    assert!(four > 0, "four slots added no static data: {data:?}");
    assert_eq!(
        data[2] - data[1],
        four,
        "each four slots should add the same: {data:?}"
    );

    assert!(
        printed[2]
            .contains("croft_tasks_turn > croft_tasks_run > Probe_Start_shout_step > Probe_loud"),
        "the deepest stack doesn't go through the step:\n{}",
        printed[2]
    );

    fs::remove_dir_all(&folder).ok();
}
