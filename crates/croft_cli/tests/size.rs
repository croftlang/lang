//! `croft size` on small projects written to a temporary folder: when it
//! fails, for a CI job to catch.
//! None of them set `cc`, so no C compiler is needed.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A program whose `down` calls itself, so its stack has no limit.
const RECURSIVE: &str = "\
fn down(n: Int): Int {
  if n <= 0 {
    0
  }
  1 + down(n - 1)
}

fn main() {
  let counted = down(10)
}
";

/// A program whose notes only ever hold literals, so a size hint can
/// suggest a shorter `Length` for each field.
const NOTES: &str = "\
struct Note {
  text: String & Length(0, 32)
  tag: String & Length(0, 20)
}

fn note_for(n: Int): Note {
  if n > 2 {
    Note { text: \"Leith\", tag: \"quay\" }
  }
  Note { text: \"Rotterdam\", tag: \"dock\" }
}

fn main() {
  let length = note_for(3).text.length()
}
";

/// A `croft.toml` with a target that has `memory`, laid out as a Z80, and
/// one that doesn't.
const MANIFEST: &str = "\
[package]
name = \"counter\"

[target.small]
memory = 32000
pointer_size = 2
alignment = 1
struct_alignment = 1

[target.desktop]
";

/// Writes a project with one source file, `app.croft`, and `croft.toml` to
/// a fresh folder.
fn project(name: &str, source: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("croft_cli_size_{name}_{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("app.croft"), source).unwrap();
    fs::write(folder.join("croft.toml"), MANIFEST).unwrap();

    folder
}

/// Runs `croft size` on a folder for one target.
fn croft_size(folder: &PathBuf, target: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_croft"))
        .arg("size")
        .arg(folder)
        .args(["--target", target])
        .env_remove("CC")
        .output()
        .expect("croft runs")
}

/// A function that calls itself is a `croft check` error, so `croft size`
/// stops there on every target, with or without `memory`, naming it.
#[test]
fn stops_at_a_function_that_calls_itself() {
    let folder = project("recursion", RECURSIVE);

    for target in ["small", "desktop"] {
        let output = croft_size(&folder, target);
        let errors = String::from_utf8_lossy(&output.stderr).into_owned();

        assert_eq!(output.status.code(), Some(1), "{errors}");
        assert!(output.stdout.is_empty(), "{errors}");
        assert!(
            errors.contains(
                "error: function `down` calls itself, so the stack it needs has no known size, \
                 and every program's stack needs one; use a loop instead"
            ),
            "{errors}"
        );
    }

    fs::remove_dir_all(&folder).ok();
}

/// `croft size` lists the target's size hints, most saved first, with
/// where each goes, the bytes it saves and the text to write, then what
/// they'd save in all against the memory free now.
#[test]
fn lists_the_size_hints_for_the_target() {
    let folder = project("hints", NOTES);
    let output = croft_size(&folder, "small");
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();

    let expected = "\
Size hints    Saves   Write                         Note
app.croft:2      23   text: String & Length(0, 9)   lowers your Length
app.croft:3      16   tag: String & Length(0, 4)    lowers your Length
Size hints would save about 39 bytes on small (";

    assert!(printed.contains(expected), "{printed}");
    assert!(printed.contains(" free now).\n"), "{printed}");

    fs::remove_dir_all(&folder).ok();
}

/// A target that sets no layout and no `cc` is sized as the machine
/// running Croft, and `croft size` says the layout comes from `cc`.
#[cfg(target_pointer_width = "64")]
#[test]
fn sizes_a_desktop_as_its_compiler_lays_out_memory() {
    let folder = project("layout", NOTES);
    let output = croft_size(&folder, "desktop");
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();

    assert!(
        printed.contains(
            "\n8-byte pointers, values aligned to 8 bytes, from the default compiler, `cc`. \
             You can change the layout with pointer_size, alignment and struct_alignment in croft.toml.\n"
        ),
        "{printed}"
    );

    fs::remove_dir_all(&folder).ok();
}

/// Copies the folder `from` and everything in it to `to`.
fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();

    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();

        match path.is_dir() {
            true => copy_folder(&path, &to.join(entry.file_name())),
            false => drop(fs::copy(&path, to.join(entry.file_name())).unwrap()),
        }
    }
}

/// A module of adapters a target doesn't list sizes nothing on it, so
/// `croft size` for Snake's desktop target, which reads keys from the
/// keyboard, lists no capacity for the `List<Key>` that only its scripted
/// controls keep. The test target, which lists them, does.
#[test]
fn lists_no_capacity_from_a_module_the_target_leaves_out() {
    let snake = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/snake");
    let folder = std::env::temp_dir().join(format!("croft_cli_size_snake_{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    copy_folder(&snake, &folder);

    let listed = |target: &str| {
        let output = croft_size(&folder, target);
        let printed = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(
            output.status.success(),
            "{printed}{}",
            String::from_utf8_lossy(&output.stderr)
        );

        printed.contains("\nList<Key>, items")
    };

    assert!(!listed("desktop"));
    assert!(listed("test"));

    fs::remove_dir_all(&folder).ok();
}
