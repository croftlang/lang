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
        holds_and_from(span_of("let ", "name")),
        (Some(Holds::Characters(44)), SizeSource::Inferred)
    );
}

/// A string set from itself outside a loop grows only by what it adds.
#[test]
fn a_let_set_from_itself_outside_a_loop_grows_by_what_it_adds() {
    assert_eq!(
        holds_and_from(span_of("let ", "route")),
        (Some(Holds::Characters(29)), SizeSource::Inferred)
    );
}

/// A string set from itself in a loop keeps the target's default, and says
/// why (decision 4a).
#[test]
fn a_let_set_from_itself_in_a_loop_keeps_the_default() {
    assert_eq!(
        holds_and_from(span_of("let ", "report")),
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
        holds_and_from(span_of("let ", "label")),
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

/// An operation its service exports can be called from other services, so
/// its result keeps the target's default, while one it doesn't export is
/// sized from its body.
#[test]
fn an_exported_operations_result_keeps_the_default() {
    let folder = std::env::temp_dir().join(format!("croft_exported_{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();

    fs::write(
        folder.join("croft.toml"),
        "[package]\nname = \"exported\"\n\n[target.test]\nmain = \"Start.run\"\n",
    )
    .unwrap();

    let source = "module ports\n\n\
                  @export\n\
                  service Harbour {\n\
                  \x20 @export\n\
                  \x20 fn notice(): String = quiet()\n\n\
                  \x20 fn quiet(): String = \"Quiet\"\n\
                  }\n\n\
                  service Start {\n\
                  \x20 fn run() {\n\
                  \x20   calls { Console }\n\
                  \x20 } = Console.print(Harbour.notice())\n\
                  }\n";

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
        at(6, 6),
        Some((
            Some(Holds::Characters(32)),
            SizeSource::Default {
                setting: "strings_length".to_string(),
                reason: None,
            }
        ))
    );
    assert_eq!(
        at(8, 6),
        Some((Some(Holds::Characters(5)), SizeSource::Inferred))
    );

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
        "[package]\nname = \"too_long\"\n\n[target.test]\nmain = \"Start.run\"\nmax_length = 65535\n\n\
         [target.desktop]\nmain = \"Start.run\"\n",
    )
    .unwrap();

    fs::write(
        folder.join("main.croft"),
        "module long\n\n\
         import { repeat } from std.text\n\n\
         service Start {\n\
         \x20 fn run(): Unit {\n\
         \x20   calls { Arguments, Console }\n\
         \x20 } = {\n\
         \x20   twice(\"x\".repeat(Arguments.all().length()))\n\
         \x20 }\n\n\
         \x20 fn twice(a: String where Length(0, 40000)) {\n\
         \x20   calls { Console }\n\
         \x20 } = {\n\
         \x20   let report = \"\"\n\
         \x20   if a.length() > 1 {\n\
         \x20     set report = a + a\n\
         \x20   }\n\
         \x20   Console.print(report)\n\
         \x20 }\n\
         }\n",
    )
    .unwrap();

    let program = check_program(&folder);
    let error = croft_codegen::generate(&program, "test").err();

    assert_eq!(
        error.as_deref(),
        Some(
            "main.croft:15:9: `report` can hold 80000 characters, more than any string can \
             (65535): give it a `Length`, such as `let report: String where Length(0, 4000) = \"\"`"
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
        line: 12,
        column: 9,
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
        "[package]\nname = \"unit_sizes\"\n\n[target.test]\nmain = \"Start.run\"\n",
    )
    .unwrap();

    let source = "module ports\n\n\
                  value Spot { x: Int, y: Int }\n\n\
                  service Start {\n\
                  \x20 fn run() {\n\
                  \x20   calls { Console }\n\
                  \x20 } = {\n\
                  \x20   let spot = Spot { x: 1, y: 2 }\n\
                  \x20   set spot = spot with { x: 3 }\n\
                  \x20   Console.print(spot.x.to_string())\n\
                  \x20   tell()\n\
                  \x20 }\n\n\
                  \x20 fn tell() {\n\
                  \x20   calls { Console }\n\
                  \x20 } = Console.print(\"x\")\n\
                  }\n";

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
    assert_eq!(at(6, 6), None);
    assert_eq!(at(15, 6), None);

    // `spot` takes its 8 bytes.
    assert_eq!(at(9, 9), Some((8, SizeSource::Type)));

    fs::remove_dir_all(folder).ok();
}
