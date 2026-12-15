//! `croft check` on the rules each target in `croft.toml` sets, which
//! `croft compile`, `croft run` and `croft size` apply to the one they
//! build: `debug = false`, the whole numbers a z88dk `Float` can't hold
//! exactly, and the stack budget. Every target is checked,
//! or only the one named with `--target`.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

/// A program that calls `debug`, and whose `work` keeps a copy of a list of
/// up to 200 strings on the stack.
const SOURCE: &str = "\
context Probe {
  fn work(items: List<String> where Length(0, 200)): Int = items.reverse().length()

  service Start {
    fn run(): Unit {
      calls { Arguments, Console }
    } = {
      Console.print(debug(work(Arguments.all())).to_string())
    }
  }
}
";

/// Two targets that turn `debug` off, one that keeps it, and none whose
/// stack is too small.
const DEBUG_OFF: &str = "\
[package]
name = \"probe\"

[target.desktop]
main = \"Start.run\"

[target.release]
main = \"Start.run\"
debug = false

[target.spectrum_48k]
main = \"Start.run\"
debug = false
";

/// Two targets whose `stack` is too small for the program, and one with
/// plenty.
const SMALL_STACKS: &str = "\
[package]
name = \"probe\"

[target.small]
main = \"Start.run\"
stack = 4000

[target.roomy]
main = \"Start.run\"
stack = 100000

[target.tiny]
main = \"Start.run\"
stack = 3000
";

/// A program that multiplies a `Float` by 16777217, a whole number z88dk's
/// `Float` can't hold exactly.
const INEXACT_FLOAT: &str = "\
context Probe {
  fn far(x: Float): Float = x * -16777217

  service Start {
    fn run(): Unit {
      calls { Console }
    } = {
      Console.print(far(2.0).to_string())
    }
  }
}
";

/// A desktop target and one built with z88dk.
const DESKTOP_AND_ZX: &str = "\
[package]
name = \"probe\"

[target.desktop]
main = \"Start.run\"

[target.zx]
main = \"Start.run\"
cc = \"zcc +zx -compiler=sdcc\"
";

/// Writes `source` and, when given, `manifest` as `croft.toml` to a fresh
/// folder.
fn project(name: &str, source: &str, manifest: Option<&str>) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("croft_cli_check_{name}_{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(&folder).unwrap();

    fs::write(folder.join("main.croft"), source).unwrap();

    if let Some(manifest) = manifest {
        fs::write(folder.join("croft.toml"), manifest).unwrap();
    }

    folder
}

/// Runs `croft` with `arguments` in `folder`.
fn croft(folder: &PathBuf, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_croft"))
        .args(arguments)
        .current_dir(folder)
        .env("CC", "false")
        .output()
        .expect("croft runs")
}

/// What a command printed on stderr.
fn errors(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The first line of each error a command printed.
fn error_lines(output: &Output) -> Vec<String> {
    (errors(output).lines())
        .filter(|line| line.contains("error: "))
        .map(str::to_string)
        .collect()
}

/// A call to `debug` is an error on each target that turns it off, at the
/// call, naming the target, and not on the one that keeps it.
#[test]
fn reports_debug_on_each_target_that_turns_it_off() {
    let folder = project("debug", SOURCE, Some(DEBUG_OFF));
    let output = croft(&folder, &["check"]);

    assert_eq!(output.status.code(), Some(1), "{}", errors(&output));
    assert_eq!(
        error_lines(&output),
        vec![
            "./main.croft:8:21: error: `debug` is turned off for target `release`: take it out, \
             or remove `debug = false` from `[target.release]`",
            "./main.croft:8:21: error: `debug` is turned off for target `spectrum_48k`: take it \
             out, or remove `debug = false` from `[target.spectrum_48k]`",
        ]
    );
    assert!(
        errors(&output).ends_with("2 errors found\n"),
        "{}",
        errors(&output)
    );

    fs::remove_dir_all(&folder).ok();
}

/// A stack over a target's budget is an error at that target in
/// croft.toml, naming it, for every target it's over.
#[test]
fn reports_the_stack_on_each_target_it_is_too_deep_for() {
    let source = SOURCE.replace("debug(work(Arguments.all()))", "work(Arguments.all())");
    let folder = project("stack", &source, Some(SMALL_STACKS));
    let output = croft(&folder, &["check"]);

    assert_eq!(output.status.code(), Some(1), "{}", errors(&output));

    let lines = error_lines(&output);
    assert_eq!(lines.len(), 2, "{lines:#?}");
    assert!(
        lines[0]
            .starts_with("./croft.toml:4:9: error: the deepest stack on `small` takes at least "),
        "{lines:#?}"
    );
    assert!(
        lines[0].ends_with("or raise `stack` under `[target.small]` in croft.toml"),
        "{lines:#?}"
    );
    assert!(
        lines[1]
            .starts_with("./croft.toml:12:9: error: the deepest stack on `tiny` takes at least "),
        "{lines:#?}"
    );

    // Nothing is written.
    assert!(!folder.join("target").exists());

    fs::remove_dir_all(&folder).ok();
}

/// An `optimise` that's neither "speed" nor "size" is an error in
/// croft.toml, at the value, naming the target.
#[test]
fn reports_an_optimise_that_is_neither_speed_nor_size() {
    let source = SOURCE.replace("debug(work(Arguments.all()))", "work(Arguments.all())");
    let manifest =
        "[package]\nname = \"probe\"\n\n[target.zx]\nmain = \"Start.run\"\noptimise = \"fast\"\n";
    let folder = project("optimise", &source, Some(manifest));
    let output = croft(&folder, &["check"]);

    assert_eq!(output.status.code(), Some(1), "{}", errors(&output));
    assert_eq!(
        error_lines(&output),
        vec![
            "./croft.toml:6:12: error: `optimise` is \"fast\" under `[target.zx]`, but it's \
             \"speed\" for faster code or \"size\" for smaller code"
        ]
    );

    fs::remove_dir_all(&folder).ok();
}

/// A target that still sets `checks` is an error in croft.toml, at the key,
/// naming the target: Croft always checks its constraints now.
#[test]
fn reports_the_removed_checks_setting() {
    let source = SOURCE.replace("debug(work(Arguments.all()))", "work(Arguments.all())");
    let manifest =
        "[package]\nname = \"probe\"\n\n[target.zx]\nmain = \"Start.run\"\nchecks = false\n";
    let folder = project("removed_checks", &source, Some(manifest));
    let output = croft(&folder, &["check"]);

    assert_eq!(output.status.code(), Some(1), "{}", errors(&output));
    assert_eq!(
        error_lines(&output),
        vec![
            "./croft.toml:6:1: error: `checks` under `[target.zx]` has been removed: Croft \
             always checks its constraints at run time where it can't at compile time, so \
             delete this line"
        ]
    );

    fs::remove_dir_all(&folder).ok();
}

/// `--target` checks only the target it names.
#[test]
fn checks_only_the_target_named() {
    let source = SOURCE.replace("debug(work(Arguments.all()))", "work(Arguments.all())");
    let folder = project("narrow", &source, Some(SMALL_STACKS));

    let roomy = croft(&folder, &["check", "--target", "roomy"]);
    assert_eq!(roomy.status.code(), Some(0), "{}", errors(&roomy));
    assert_eq!(
        String::from_utf8_lossy(&roomy.stdout),
        "Checked 2 files: 1 context, no errors\n"
    );

    let tiny = croft(&folder, &["check", ".", "--target=tiny"]);
    assert_eq!(tiny.status.code(), Some(1), "{}", errors(&tiny));

    let lines = error_lines(&tiny);
    assert_eq!(lines.len(), 1, "{lines:#?}");
    assert!(
        lines[0].contains("the deepest stack on `tiny`"),
        "{lines:#?}"
    );

    let folder_debug = project("narrow_debug", SOURCE, Some(DEBUG_OFF));
    let desktop = croft(&folder_debug, &["check", "--target", "desktop"]);
    assert_eq!(desktop.status.code(), Some(0), "{}", errors(&desktop));

    fs::remove_dir_all(&folder).ok();
    fs::remove_dir_all(&folder_debug).ok();
}

/// A target croft.toml doesn't have is an error listing those it does, as
/// `croft compile` gives it.
#[test]
fn an_unknown_target_lists_the_targets() {
    let folder = project("unknown", SOURCE, Some(DEBUG_OFF));

    let check = croft(&folder, &["check", "--target", "amiga"]);
    let compile = croft(&folder, &["compile", "--target", "amiga"]);

    assert_eq!(check.status.code(), Some(1));
    assert!(
        errors(&check).starts_with("error: croft.toml has no target `amiga`; it has `"),
        "{}",
        errors(&check)
    );
    assert_eq!(errors(&check), errors(&compile));

    let missing = croft(&folder, &["check", "--target"]);
    assert_eq!(
        errors(&missing),
        "error: `--target` needs a name, such as `--target desktop`\n"
    );

    fs::remove_dir_all(&folder).ok();
}

/// Without a croft.toml, the program's one `desktop` target is checked,
/// and a stack over the default 1 MiB is reported at the domain.
#[test]
fn checks_the_desktop_target_of_a_project_without_croft_toml() {
    // `work` keeps twenty lists of up to 1800 strings, each under 64 KiB,
    // so they stay on the stack and take more than its 1 MiB.
    let source = "\
context Probe {
  export { Start }

  fn work(items: List<String> where Length(0, 1800)): Int = items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length()

  service Start {
    export { run }

    fn run(): Unit {
      calls { Arguments, Console }
    } = {
      Console.print(work(Arguments.all()).to_string())
    }
  }
}

domain Big {
  contexts { Probe }
  import { Start } from Probe
} = {
  Start.run()
}
";

    let folder = project("no_manifest", source, None);
    let output = croft(&folder, &["check"]);

    assert_eq!(output.status.code(), Some(1), "{}", errors(&output));

    let lines = error_lines(&output);
    assert_eq!(lines.len(), 1, "{lines:#?}");
    assert!(
        lines[0].starts_with("./main.croft:17:8: error: the deepest stack on `desktop` takes "),
        "{lines:#?}"
    );
    assert!(
        lines[0].contains("more than the default stack of 1048576"),
        "{lines:#?}"
    );

    let small = source.replace("1800", "4");
    fs::write(folder.join("main.croft"), small).unwrap();

    let output = croft(&folder, &["check"]);
    assert_eq!(output.status.code(), Some(0), "{}", errors(&output));

    fs::remove_dir_all(&folder).ok();
}

/// `croft compile` and `croft run` still stop at the first call to `debug`
/// on a target that turns it off, as they did before `croft check` did.
#[test]
fn compile_and_run_report_debug_as_before() {
    let folder = project("build_debug", SOURCE, Some(DEBUG_OFF));
    let expected = "error: main.croft:8:21: `debug` is turned off for target `release`: take it \
                    out, or remove `debug = false` from `[target.release]`\n";

    let compile = croft(&folder, &["compile", "--target", "release"]);
    assert_eq!(compile.status.code(), Some(1));
    assert_eq!(errors(&compile), expected);

    let run = croft(&folder, &["run", "--target", "release"]);
    assert_eq!(run.status.code(), Some(1));
    assert_eq!(errors(&run), expected);

    assert!(!folder.join("target").exists());

    fs::remove_dir_all(&folder).ok();
}

/// A whole number used as a `Float` that z88dk's `Float` can't hold
/// exactly is an error at the number on a z88dk target, naming it, and not
/// on the desktop target beside it. `--target desktop` reports nothing.
#[test]
fn reports_a_float_z88dk_cant_hold_on_its_targets_only() {
    let folder = project("inexact_float", INEXACT_FLOAT, Some(DESKTOP_AND_ZX));
    let output = croft(&folder, &["check"]);

    assert_eq!(output.status.code(), Some(1), "{}", errors(&output));
    assert_eq!(
        error_lines(&output),
        vec![
            "./main.croft:2:34: error: `16777217` can't be held exactly by a `Float` on target \
             `zx`, since z88dk gives a `Float` 24 bits for its digits: use a number nearer 0, or \
             write `16777217.0` if the nearest `Float` will do"
        ]
    );
    assert!(
        errors(&output).ends_with("1 error found\n"),
        "{}",
        errors(&output)
    );

    let desktop = croft(&folder, &["check", "--target", "desktop"]);
    assert_eq!(desktop.status.code(), Some(0), "{}", errors(&desktop));
    assert_eq!(
        String::from_utf8_lossy(&desktop.stdout),
        "Checked 2 files: 1 context, no errors\n"
    );

    fs::remove_dir_all(&folder).ok();
}

/// `croft compile`, `croft run` and `croft size` still stop at a whole
/// number z88dk's `Float` can't hold, with the message they gave before
/// `croft check` reported it.
#[test]
fn compile_run_and_size_report_a_float_z88dk_cant_hold_as_before() {
    let folder = project("build_inexact_float", INEXACT_FLOAT, Some(DESKTOP_AND_ZX));
    let expected =
        "error: main.croft:2:34: `16777217` can't be held exactly by a `Float` on target \
                    `zx`, since z88dk gives a `Float` 24 bits for its digits: use a number nearer \
                    0, or write `16777217.0` if the nearest `Float` will do\n";

    for command in ["compile", "run", "size"] {
        let output = croft(&folder, &[command, "--target", "zx"]);
        assert_eq!(output.status.code(), Some(1), "{command}");
        assert_eq!(errors(&output), expected, "{command}");
    }

    assert!(!folder.join("target").exists());

    fs::remove_dir_all(&folder).ok();
}

/// A program whose `let` list holds up to `MOST` numbers, all of them
/// filled, with `MOST` given by `most`.
fn long_list(most: u32) -> String {
    format!(
        "\
context Probe {{
  const MOST: Int = {most}

  service Start {{
    fn run(): Unit {{
      calls {{ Console }}
    }} = {{
      let items: List<Int> where Length(0, MOST) = []
      loop (let i where Range(0, MOST - 1)) {{
        set items = items.add(i)
      }}
      Console.print(items.length().to_string())
    }}
  }}
}}
"
    )
}

/// A desktop target, one built with z88dk, and one whose `max_length` is
/// set lower than the desktop's.
const THREE_MAX_LENGTHS: &str = "\
[package]
name = \"probe\"

[target.desktop]
main = \"Start.run\"

[target.zx]
main = \"Start.run\"
cc = \"zcc +zx -compiler=sdcc\"

[target.capped]
main = \"Start.run\"
max_length = 1000
";

/// A `Length` past a target's `max_length` is an error at the `Length` on
/// that target, naming it, and not on a desktop target, whose `max_length`
/// is the largest `Int`. A z88dk target's is 65535 unless it says.
#[test]
fn reports_a_length_past_max_length_on_its_targets_only() {
    let folder = project(
        "past_max_length",
        &long_list(70000),
        Some(THREE_MAX_LENGTHS),
    );
    let output = croft(&folder, &["check"]);

    assert_eq!(output.status.code(), Some(1), "{}", errors(&output));
    assert_eq!(
        error_lines(&output),
        vec![
            "./main.croft:8:34: error: `Length(0, MOST)` is more than target `zx`'s `max_length` \
             (65535): use a smaller `Length`, or raise `max_length` under `[target.zx]` in \
             croft.toml",
            "./main.croft:8:34: error: `Length(0, MOST)` is more than target `capped`'s \
             `max_length` (1000): use a smaller `Length`, or raise `max_length` under \
             `[target.capped]` in croft.toml",
        ]
    );

    let desktop = croft(&folder, &["check", "--target", "desktop"]);
    assert_eq!(desktop.status.code(), Some(0), "{}", errors(&desktop));

    let compile = croft(&folder, &["compile", "--target", "zx"]);
    assert_eq!(compile.status.code(), Some(1));
    assert_eq!(
        errors(&compile),
        "error: main.croft:8:34: `Length(0, MOST)` is more than target `zx`'s `max_length` \
         (65535): use a smaller `Length`, or raise `max_length` under `[target.zx]` in \
         croft.toml\n"
    );

    fs::remove_dir_all(&folder).ok();
}

/// Lists of 100,000 and 300,000 numbers, 400 KB and 1.2 MB, build on the
/// desktop with its stack left at 1 MiB: a value over 64 KiB is kept in
/// static storage there, so it takes none of the stack.
#[test]
fn a_list_past_65535_items_builds_in_static_storage() {
    let desktop = "[package]\nname = \"probe\"\n\n[target.desktop]\nmain = \"Start.run\"\n";

    for (name, most) in [("long_list", 100000), ("longer_list", 300000)] {
        let folder = project(name, &long_list(most), Some(desktop));
        let output = croft(&folder, &["check"]);
        assert_eq!(output.status.code(), Some(0), "{}", errors(&output));

        let compile = croft(&folder, &["compile"]);
        assert_eq!(compile.status.code(), Some(0), "{}", errors(&compile));

        let c = fs::read_to_string(folder.join("target/croft/desktop/program.c")).unwrap();
        assert!(c.contains("    static croft_list_int t;"), "{c}");

        fs::remove_dir_all(&folder).ok();
    }
}

/// An aggregate kept in storage with a string, `Bytes`, list, map or set
/// that has room past 65535 is an error: a save writes each length in two
/// bytes, so a save made on the desktop still loads on a Z80 or an ST.
#[test]
fn a_saved_aggregate_cant_hold_more_than_65535() {
    let source = "\
context Archive {
  import { Map } from Std.Collections

  identity ShelfId for Shelf: Int where Range(1, 9)

  value Label {
    text: String where Length(0, 100)
    notes: List<Int> where Length(0, 70000)
  }

  aggregate Shelf {
    id: ShelfId
    label: Label
  }

  repository Shelves for Shelf

  service Start {
    fn run(): Unit {
      calls { Console }
    } = {
      Console.print(\"stored\")
    }
  }
}
";

    let manifest = "[package]\nname = \"probe\"\n\n[target.desktop]\nmain = \"Start.run\"\n";
    let folder = project("saved_room", source, Some(manifest));

    let output = croft(&folder, &["check"]);
    assert_eq!(output.status.code(), Some(1), "{}", errors(&output));
    assert_eq!(
        error_lines(&output),
        vec![
            "./main.croft:11:13: error: `Shelf.label.notes` has room for 70000 \
             items, but a saved aggregate keeps each length in two bytes, so nothing in `Shelf` \
             can hold more than 65535: give it a `Length` of at most 65535"
        ]
    );

    let compile = croft(&folder, &["compile"]);
    assert_eq!(compile.status.code(), Some(1));
    assert_eq!(
        errors(&compile),
        "error: main.croft:11:13: `Shelf.label.notes` has room for 70000 items, but a saved \
         aggregate keeps each length in two bytes, so nothing in `Shelf` can hold more than \
         65535: give it a `Length` of at most 65535\n"
    );

    fs::remove_dir_all(&folder).ok();
}

/// `set` at a place past the most items a list's `Length` allows is an
/// error where the place is written, and a call that gives a function such
/// a place is one at the call.
#[test]
fn reports_set_past_the_length_at_the_place_and_the_call() {
    let source = "context Shipping {
  fn past(items: List<Int> where Length(0, 10)): List<Int> = items.set(10, 0)

  fn put(items: List<Int> where Length(0, 10), at: Int): List<Int> = items.set(at, 0)

  service Start {
    fn run(): Unit {
      calls { Arguments, Console }
    } = {
      let items = put(Arguments.all().map(text -> text.length()), 12)
      Console.print(past(items).length().to_string())
    }
  }
}
";

    let manifest = "[package]\nname = \"probe\"\n\n[target.desktop]\nmain = \"Start.run\"\n";
    let folder = project("set_past_length", source, Some(manifest));

    let output = croft(&folder, &["check"]);
    assert_eq!(output.status.code(), Some(1), "{}", errors(&output));
    assert_eq!(
        error_lines(&output),
        vec![
            "./main.croft:2:72: error: `set` needs a place from 0 to one less than the list's \
             length, so from 0 to 9 with `Length(0, 10)`, found 10",
            "./main.croft:10:19: error: `put(..., 12)` works out `items.set(12, 0)`, where `set` \
             needs a place from 0 to one less than the list's length, so from 0 to 9 with \
             `Length(0, 10)`, found 12",
        ]
    );

    fs::remove_dir_all(&folder).ok();
}

/// A program that copies values over 64 KiB in each way that's left once
/// the compiler makes what it can in place.
const LARGE_COPIES: &str = "\
context Big

const MOST: Int = 100000

value Doc {
  text: String where Length(0, MOST)
  n: Int
}

fn text_of(doc: Doc): String where Length(0, MOST) = doc.text
fn wrapped(text: String where Length(0, MOST)): Doc = Doc { text, n: 1 }
fn renumbered(doc: Doc): Doc = doc with { n: 2 }

service Texts {
  fn doubled(text: String where Length(0, MOST)): String where Length(0, MOST) = {
    let made: String where Length(0, MOST) = \"\"
    set made = made + text
    set made = made + text
    made
  }

  fn run() = {
    let a: String where Length(0, MOST) = doubled(\"ab\")
    let b = a
    set a = a + \"c\"
    set a = doubled(a)
    let xs: List<Int> where Length(0, 30000) = [1, 2]
    set xs = xs + [3]
    let ys = xs + [4]
    let doc = wrapped(b)
    let other = doc with { n: 5 }
    let total = text_of(renumbered(other)).length() + ys.length()
    debug(total)
    Unit
  }
}
";

/// Each copy of a value over 64 KiB that the compiler can't make in place
/// is an error at its line on a target whose lengths have 32 bits, naming
/// the value and its size, and saying what to write instead.
#[test]
fn reports_each_copy_of_a_large_value() {
    let manifest = "[package]\nname = \"probe\"\n\n[target.desktop]\nmain = \"Texts.run\"\n";
    let folder = project("large_copies", LARGE_COPIES, Some(manifest));
    let output = croft(&folder, &["check"]);
    let rule = "Target `desktop` doesn't copy a value over 64 KiB, since a copy needs as much \
                room again.";

    assert_eq!(output.status.code(), Some(1), "{}", errors(&output));
    assert_eq!(
        error_lines(&output),
        vec![
            format!(
                "./main.croft:10:54: error: this copies `doc.text`, which takes 100004 bytes. \
                 {rule} A function's result is a value of its own. Read `doc.text` where it's \
                 kept instead of calling `text_of`, or give it a smaller `Length`"
            ),
            format!(
                "./main.croft:11:55: error: this copies `text`, which takes 100004 bytes. {rule} \
                 A `Doc` holds its own `text`. Make the value right where the `Doc` is made, or \
                 give it a smaller `Length`"
            ),
            format!(
                "./main.croft:12:32: error: this copies `doc`, which takes 100008 bytes. {rule} \
                 `with` makes a new value. To change `doc` where it's kept, write `set doc = doc \
                 with {{ ... }}`, or give it a smaller `Length`"
            ),
            format!(
                "./main.croft:24:9: error: this copies `a`, which takes 100004 bytes. {rule} Use \
                 `a` itself, or give it a smaller `Length`"
            ),
            format!(
                "./main.croft:26:9: error: this copies the result of `doubled` over `a`, which \
                 takes 100004 bytes. {rule} `doubled` reads `a` while it makes its result, so \
                 the result is made apart and then copied. Keep the result in a new `let`, or \
                 give `a` a smaller `Length`"
            ),
            format!(
                "./main.croft:29:9: error: this copies `xs`, which takes 120004 bytes. {rule} Add \
                 to `xs` where it's kept with `set xs = xs + ...`, or give it a smaller `Length`"
            ),
            format!(
                "./main.croft:31:9: error: this copies `doc.text`, which takes 100004 bytes. \
                 {rule} `with` makes a new value. To change `doc` where it's kept, write `set doc \
                 = doc with {{ ... }}`, or give it a smaller `Length`"
            ),
        ]
    );

    let compile = croft(&folder, &["compile"]);
    assert_eq!(compile.status.code(), Some(1), "{}", errors(&compile));

    fs::remove_dir_all(&folder).ok();
}

/// With room for less than 64 KiB, the same copies are made as they always
/// were, and the program builds.
#[test]
fn copies_values_under_64_kib_as_before() {
    let manifest = "[package]\nname = \"probe\"\n\n[target.desktop]\nmain = \"Texts.run\"\n";
    let source = LARGE_COPIES
        .replace("MOST: Int = 100000", "MOST: Int = 1000")
        .replace("Length(0, 30000)", "Length(0, 300)");

    let folder = project("small_copies", &source, Some(manifest));
    let output = croft(&folder, &["check"]);

    assert_eq!(output.status.code(), Some(0), "{}", errors(&output));
    fs::remove_dir_all(&folder).ok();
}
