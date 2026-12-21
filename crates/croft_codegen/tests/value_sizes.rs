//! The size each `let`, parameter and result is kept in on a target, as
//! `value_sizes` gives it for the editor's hover, and the build error for a
//! value whose inferred size is more than any string holds.

// Shared with run.rs; this file uses only part of it.
#[allow(dead_code)]
mod support;

use std::fs;
use std::path::Path;

use croft_codegen::{value_sizes, Holds, SizeSource, ValueSize};
use croft_syntax::Span;

use support::check_program;

/// The folder of the program whose sizes these tests read.
fn inferred_sizes() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/inferred_sizes")
}

/// Where `name` is declared in the program's one file: the first place
/// `before` is followed by `name`.
fn span_of(before: &str, name: &str) -> Span {
    let source = fs::read_to_string(inferred_sizes().join("main.croft")).expect("main.croft");
    let needle = format!("{before}{name}");

    for (index, line) in source.lines().enumerate() {
        if let Some(column) = line.find(&needle) {
            return Span {
                source: croft_syntax::SourceId(0),
                line: index as u32 + 1,
                column: (column + before.len()) as u32 + 1,
            };
        }
    }

    panic!("`{needle}` isn't in main.croft");
}

/// The size `value_sizes` gives the name declared at `span` on `test`.
fn size_at(span: Span) -> ValueSize {
    let program = check_program(&inferred_sizes());
    let sizes = value_sizes(&program, "test").expect("sizes");

    let found = sizes.get(span).cloned();
    found.unwrap_or_else(|| panic!("no size at {span:?}: {sizes:#?}"))
}

/// What a size says it holds and where that comes from.
fn holds_and_from(span: Span) -> (Option<Holds>, SizeSource) {
    let size = size_at(span);

    (size.holds, size.from)
}

/// A `let` that `set` changes holds the widest value it's given.
#[test]
fn a_set_let_holds_the_widest_value_it_is_given() {
    assert_eq!(
        holds_and_from(span_of("let mut ", "name")),
        (Some(Holds::Characters(44)), SizeSource::Inferred)
    );
}

/// A string set from itself outside a loop grows only by what it adds.
#[test]
fn a_let_set_from_itself_outside_a_loop_grows_by_what_it_adds() {
    assert_eq!(
        holds_and_from(span_of("let mut ", "route")),
        (Some(Holds::Characters(29)), SizeSource::Inferred)
    );
}

/// A string set from itself in a loop keeps the target's default, and says
/// why (decision 4a).
#[test]
fn a_let_set_from_itself_in_a_loop_keeps_the_default() {
    assert_eq!(
        holds_and_from(span_of("let mut ", "report")),
        (
            Some(Holds::Characters(8)),
            SizeSource::Default {
                setting: "strings_length".to_string(),
                reason: Some("set from itself in a loop".to_string()),
            }
        )
    );
}

/// A written `Length` wins, though a `let` whose values are all shorter is
/// kept in the longest of them (decision 3a).
#[test]
fn a_let_with_a_length_is_kept_in_its_longest_value() {
    assert_eq!(
        holds_and_from(span_of("let mut ", "label")),
        (Some(Holds::Characters(7)), SizeSource::Written)
    );
}

/// An operation its service doesn't export is private, so its result
/// holds the longest its body gives back.
#[test]
fn an_unexported_operations_result_holds_what_its_body_gives_back() {
    assert_eq!(
        holds_and_from(span_of("fn ", "greeting")),
        (Some(Holds::Characters(63)), SizeSource::Inferred)
    );
}

/// A context's function its `export` doesn't list counts as private.
#[test]
fn a_function_not_exported_counts_as_private() {
    assert_eq!(
        holds_and_from(span_of("fn ", "welcome")),
        (Some(Holds::Characters(38)), SizeSource::Inferred)
    );
}

/// An unexported operation's parameter holds the longest any call passes, and
/// takes only a view's bytes. The call passes 48 characters and a count of
/// arguments, which can't be more than two digits.
#[test]
fn an_unexported_parameter_holds_the_longest_argument() {
    let size = size_at(span_of("show(", "text"));

    assert_eq!(size.holds, Some(Holds::Characters(50)));
    assert_eq!(size.from, SizeSource::Inferred);
    assert_eq!(size.bytes, 4);
}

/// An exported function's result is what its body gives back, as a private
/// one's is, but it's marked as coming from the body: other modules may
/// call it, so its callers aren't what sized it.
#[test]
fn an_exported_functions_result_is_what_its_body_gives_back() {
    let folder = std::env::temp_dir().join(format!("croft_exported_{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();

    fs::write(
        folder.join("croft.toml"),
        "[package]\nname = \"exported\"\n\n[target.test]\nmain = \"ports.run\"\n",
    )
    .unwrap();

    let source = "module ports\n\n\
                  import { print } from std.console\n\n\
                  @export\n\
                  fn notice(): String { quiet() }\n\n\
                  fn quiet(): String { \"Quiet\" }\n\n\
                  fn run() { print(notice()) }\n";

    fs::write(folder.join("main.croft"), source).unwrap();

    let program = check_program(&folder);
    let sizes = value_sizes(&program, "test").expect("sizes");

    let at = |line: u32, column: u32| {
        let span = Span {
            source: croft_syntax::SourceId(0),
            line,
            column,
        };

        sizes.get(span).cloned().map(|size| (size.holds, size.from))
    };

    assert_eq!(
        at(6, 4),
        Some((Some(Holds::Characters(5)), SizeSource::Body))
    );
    assert_eq!(
        at(8, 4),
        Some((Some(Holds::Characters(5)), SizeSource::Inferred))
    );

    fs::remove_dir_all(folder).ok();
}

/// An `@extern` function keeps its declared sizes as an exported one does,
/// though no other module may use it: C outside the program may call it
/// with any string, so its callers in Croft aren't what sized it.
#[test]
fn an_extern_functions_sizes_are_not_inferred_from_its_calls() {
    let folder = std::env::temp_dir().join(format!("croft_extern_{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();

    fs::write(
        folder.join("croft.toml"),
        "[package]\nname = \"outside\"\n\n[target.test]\nmain = \"ports.run\"\n",
    )
    .unwrap();

    let source = "module ports\n\n\
                  import { print } from std.console\n\n\
                  @extern\n\
                  fn notice(text: String): String { text }\n\n\
                  fn run() { print(notice(\"Quiet\")) }\n";

    fs::write(folder.join("main.croft"), source).unwrap();

    let program = check_program(&folder);
    let sizes = value_sizes(&program, "test").expect("sizes");

    let span = Span {
        source: croft_syntax::SourceId(0),
        line: 6,
        column: 11,
    };

    let size = sizes.get(span).cloned().expect("the parameter's size");

    assert_ne!(size.from, SizeSource::Inferred, "{size:?}");
    assert_ne!(size.holds, Some(Holds::Characters(5)), "{size:?}");

    fs::remove_dir_all(folder).ok();
}

/// A value whose inferred size is more than any string holds on the
/// target, its `max_length`, is a build error naming it and the `Length` to
/// give it. On a desktop target, whose `max_length` is the largest `Int`,
/// it's kept in its inferred size.
#[test]
fn a_let_longer_than_any_string_is_a_build_error() {
    let folder = std::env::temp_dir().join(format!("croft_too_long_{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();

    fs::write(
        folder.join("croft.toml"),
        "[package]\nname = \"too_long\"\n\n[target.test]\nmax_length = 65535\n\n\
         [target.desktop]\n",
    )
    .unwrap();

    fs::write(
        folder.join("main.croft"),
        "import { repeat } from std.text\n\
         import { arguments, print } from std.console\n\n\
         fn main() {\n\
         \x20 twice(\"x\".repeat(arguments().length()))\n\
         }\n\n\
         @io\n\
         fn twice(a: String & Length(0, 40000)) {\n\
         \x20 let mut report = \"\"\n\
         \x20 if a.length() > 1 {\n\
         \x20   report = a + a\n\
         \x20 }\n\
         \x20 print(report)\n\
         }\n",
    )
    .unwrap();

    let program = check_program(&folder);
    let error = croft_codegen::generate(&program, "test").err();

    assert_eq!(
        error.as_deref(),
        Some(
            "main.croft:10:11: `report` can hold 80000 characters, more than any string can \
             (65535): give it a `Length`, such as `let report: String & Length(0, 4000) = \"\"`"
        )
    );

    let desktop = croft_codegen::generate(&program, "desktop").expect("C for the desktop");
    let c = desktop
        .iter()
        .find(|file| file.name == "program.c")
        .unwrap();

    assert!(c.contents.contains("croft_text_80000 "), "{}", c.contents);

    fs::remove_dir_all(folder).ok();
}

/// A `let` that nothing sets, given a value that can be longer than its
/// written `Length`, is kept in that `Length`: a written `Length` is the
/// most it holds.
#[test]
fn a_let_never_set_is_kept_in_its_written_length() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/written_lengths");
    let program = check_program(&folder);
    let sizes = value_sizes(&program, "test").expect("sizes");

    let span = Span {
        source: croft_syntax::SourceId(0),
        line: 11,
        column: 7,
    };
    let size = sizes.get(span).cloned().expect("a size for `more`");

    assert_eq!(
        (size.holds, size.from),
        (Some(Holds::Characters(10)), SizeSource::Written)
    );
}

/// Something that gives back `Unit` has no size, and a record `let` that
/// `set` changes is sized by its type alone, never by a setting.
#[test]
fn unit_results_have_no_size_and_record_lets_name_no_setting() {
    let folder = std::env::temp_dir().join(format!("croft_unit_sizes_{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();

    fs::write(
        folder.join("croft.toml"),
        "[package]\nname = \"unit_sizes\"\n\n[target.test]\n",
    )
    .unwrap();

    let source = "import { print } from std.console\n\n\
                  struct Spot { x: Int, y: Int }\n\n\
                  fn main() {\n\
                  \x20 let mut spot = Spot { x: 1, y: 2 }\n\
                  \x20 spot = { ..spot, x: 3 }\n\
                  \x20 print(spot.x.to_string())\n\
                  \x20 tell()\n\
                  }\n\n\
                  @io\n\
                  fn tell() { print(\"x\") }\n";

    fs::write(folder.join("main.croft"), source).unwrap();

    let program = check_program(&folder);
    let sizes = value_sizes(&program, "test").expect("sizes");

    let at = |line: u32, column: u32| {
        let span = Span {
            source: croft_syntax::SourceId(0),
            line,
            column,
        };

        sizes.get(span).cloned().map(|size| (size.bytes, size.from))
    };

    // `run` and `tell` give back `Unit`.
    assert_eq!(at(5, 4), None);
    assert_eq!(at(13, 4), None);

    // `spot` takes its 8 bytes.
    assert_eq!(at(6, 11), Some((8, SizeSource::Type)));

    fs::remove_dir_all(folder).ok();
}
