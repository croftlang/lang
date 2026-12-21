//! Tests for the formatter.

use std::path::{Path, PathBuf};

use crate::format_source;

/// `source` formatted, which must succeed.
fn formatted(source: &str) -> String {
    format_source(source).expect("the source formats")
}

#[test]
fn indents_by_the_braces_a_line_is_inside() {
    let source = "module greeter\nfn greet(): String = {\n  \"Hello\"\n      }\n";

    let expected = "module greeter\nfn greet(): String = {\n  \"Hello\"\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn spaces_words_operators_and_punctuation() {
    let source = "module a\nfn f( a :Int,b:Int ):Int={\nlet x=a+b*-1\nlet y = ! ( x>0 ) && x != 2\nlist . length ( )?\n}\n";

    let expected = "module a\nfn f(a: Int, b: Int): Int = {\n  let x = a + b * -1\n  let y = !(x > 0) && x != 2\n  list.length()?\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_strings_with_values_as_written() {
    let source = "module a\nfn f(n: Int): String = \"a {  n+1 } \\{ } {f( \"b {n}\" )}\"+\"c\"\n";

    let expected =
        "module a\nfn f(n: Int): String = \"a {  n+1 } \\{ } {f( \"b {n}\" )}\" + \"c\"\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_format_codes_as_written() {
    let source = "module a\nfn f(n: Int): String = \"{n:*^8} {f(a: 1):>4}\"+n.format( \"03\" )\n";

    let expected = "module a\nfn f(n: Int): String = \"{n:*^8} {f(a: 1):>4}\" + n.format(\"03\")\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn leaves_the_lines_of_a_string_alone() {
    let source = "module a\nfn f(name: String): String = {\nlet text = \"Dear {name},\n    thanks for {  name  }.\n  \\\"Bye\\\"\nBye\"\n      text\n}\n";

    let expected = "module a\nfn f(name: String): String = {\n  let text = \"Dear {name},\n    thanks for {  name  }.\n  \\\"Bye\\\"\nBye\"\n  text\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn spaces_a_lambda_with_two_parameters() {
    let source = "module a\nfn f(xs: List<Int>): Int = xs.fold(0,( total ,x )->total+x)\n";

    let expected = "module a\nfn f(xs: List<Int>): Int = xs.fold(0, (total, x) -> total + x)\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn writes_type_arguments_without_spaces() {
    let source = "module a\nfn first < T > (items: List < List < T >>, price: Decimal < 2 >): Option < T > = {\nlet small = count < LIMIT\nitems\n}\n";

    let expected = "module a\nfn first<T>(items: List<List<T>>, price: Decimal<2>): Option<T> = {\n  let small = count < LIMIT\n  items\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn writes_a_type_arguments_constraint_inside_its_brackets() {
    let source = "module a\nvalue V {\nnames: Map < String where Length(0,64), String where Length(0, LIMIT)> where Length(0, 16)\nlimits: List < Int where Range(0, LIMIT<2)>\n}\n";

    let expected = "module a\nvalue V {\n  names: Map<String where Length(0, 64), String where Length(0, LIMIT)> where Length(0, 16)\n  limits: List<Int where Range(0, LIMIT < 2)>\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn writes_a_signature_as_a_function_with_no_body() {
    let source = "module a\nsignature   Fare( miles:Int where Range(0,500) ):Int\nsignature Timed(at: Int): Int {\ncalls { Clock }\n}\n";

    let expected = "module a\nsignature Fare(miles: Int where Range(0, 500)): Int\nsignature Timed(at: Int): Int {\n  calls { Clock }\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_a_minus_in_front_of_a_number_pattern() {
    let source = "module a\nfn f(n: Int): Int = match n {\n0->1\n- 1->n\n0x4F ->n- 1\n_->0\n}\nfn g(): Int = match found() {\nSome( -1 )->1\nErr(Held{at:-2})->2\n_->0\n}\n";

    let expected = "module a\nfn f(n: Int): Int = match n {\n  0 -> 1\n  -1 -> n\n  0x4F -> n - 1\n  _ -> 0\n}\nfn g(): Int = match found() {\n  Some(-1) -> 1\n  Err(Held { at: -2 }) -> 2\n  _ -> 0\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn spaces_patterns_inside_a_patterns_brackets() {
    let source = "module a\nfn f(): Int = match open() {\nErr( std.files.FileError.NotFound )->1\nErr(Blocked( reason ,at ))->at\nErr(other)->0\nOk(n)->n\n}\n";

    let expected = "module a\nfn f(): Int = match open() {\n  Err(std.files.FileError.NotFound) -> 1\n  Err(Blocked(reason, at)) -> at\n  Err(other) -> 0\n  Ok(n) -> n\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn adds_commas_between_items_on_the_same_line() {
    let source =
        "module a\nvalue Pair<A, B> { first: A  second: B }\nvalue Point { x: Int, y: Int }\n\
                  fn f(p: Pair<Int, Int>): Int = match p { Pair(a b) -> a }\n";

    let expected =
        "module a\nvalue Pair<A, B> { first: A, second: B }\nvalue Point { x: Int, y: Int }\n\
                    fn f(p: Pair<Int, Int>): Int = match p { Pair(a, b) -> a }\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_every_comment_and_indents_it_with_the_code() {
    let source = "// The greeter.\nmodule greeter\n// Says hello.\n  fn greet(): String = {\n\"Hello\"   //   a greeting   \n// before the brace\n}\n";

    let expected = "// The greeter.\nmodule greeter\n// Says hello.\nfn greet(): String = {\n  \"Hello\" //   a greeting\n  // before the brace\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_block_comments_in_the_middle_of_a_line() {
    let source =
        "module a\nfn f(  /* first */  x: Int ,y:Int  /* last */ ): Int = x /*  sum  */ // note\n";

    let expected =
        "module a\nfn f(/* first */ x: Int, y: Int /* last */): Int = x /*  sum  */ // note\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_the_text_of_a_block_comment_over_several_lines() {
    let source = "module a\n/* Keeps\n   this   text\n\n     as it is. */\nfn f(): Int = 1\n/* before */ fn g(): Int = 2\n";

    assert_eq!(formatted(source), source);
}

#[test]
fn keeps_a_block_comment_doc_above_its_declaration() {
    let source = "/**\n * The greeter.\n */\nmodule greeter\n/* Says hello. */\nfn greet(): String = \"Hello\"\n\n  /* Not a doc. */\n\nfn wave(): String = \"Hi\"\n";

    let expected = "/**\n * The greeter.\n */\nmodule greeter\n/* Says hello. */\nfn greet(): String = \"Hello\"\n\n/* Not a doc. */\n\nfn wave(): String = \"Hi\"\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_a_comment_at_the_end_of_a_line_where_it_is() {
    let source = "module a\nconst A: Int = 1 // one\nconst B: Int = 2 /* two */\nfn f(): Int = 3\n";

    let expected =
        "module a\nconst A: Int = 1 // one\nconst B: Int = 2 /* two */\nfn f(): Int = 3\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_code_after_a_block_comment_over_several_lines_on_its_last_line() {
    let source = "module a\nfn f(): Int = 1 /* one\n  two */ fn g(): Int = 2\n";

    assert_eq!(formatted(source), source);
}

#[test]
fn cuts_blank_lines_to_one_and_drops_them_inside_brackets() {
    let source = "module a\n\n\nconst X: Int = 1\n\n\n\nconst Y: Int = 2\n";

    let expected = "module a\n\nconst X: Int = 1\n\nconst Y: Int = 2\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn indents_lines_that_carry_on_an_expression() {
    let source =
        "module a\nfn f(): Int = {\nitems\n.map(x -> x)\n.length()\nlet total = 1 +\n2\ntotal\n}\n";

    let expected = "module a\nfn f(): Int = {\n  items\n    .map(x -> x)\n    .length()\n  let total = 1 +\n    2\n  total\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_one_space_after_contextual_words() {
    let source = "module shop\nvalue ShelfId: Int where Range(1, 99)\nvalue Shelf { id: ShelfId }\nadapter FixedClock for Clock {\n  fn now() = 3\n}\n";

    assert_eq!(formatted(source), source);
}

#[test]
fn keeps_numbers_and_strings_as_written() {
    let source = "module a\nconst MASK: Int = 0b1010_0001\nconst BIG: Int = 999_999\nconst TEXT: String = \"tab\\tquote\\\"\"\n";

    assert_eq!(formatted(source), source);
}

#[test]
fn keeps_exponents_as_written() {
    let source = "module a\nconst SMALL: Float = 1.66007664274403694e-03\nconst BIG: Float = 6.02E23\nconst ROUND: Float = 1_000e+0_3\n";

    assert_eq!(formatted(source), source);
}

#[test]
fn keeps_files_without_braces_at_the_left() {
    let source = "module shipping\nvalue TrackingId:Int\n\nfn track(id:TrackingId): Int = 1\n\nvalue Routed { stops: Int }\n";

    let expected = "module shipping\nvalue TrackingId: Int\n\nfn track(id: TrackingId): Int = 1\n\nvalue Routed { stops: Int }\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_an_adapter_header_line_at_the_left() {
    let source =
        "module time\n\nadapter FixedClock for Clock\n\n  start:Int=3\n\n    fn now()=start\n";

    let expected =
        "module time\n\nadapter FixedClock for Clock\n\nstart: Int = 3\n\nfn now() = start\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_a_braced_adapter_braced() {
    let source =
        "module time\n\nadapter FixedClock for Clock {\nstart: Int = 3\nfn now() = start\n}\n";

    let expected =
        "module time\n\nadapter FixedClock for Clock {\n  start: Int = 3\n  fn now() = start\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn refuses_a_file_that_does_not_parse() {
    let error = format_source("module a\nfn (\n").unwrap_err();

    assert!(error.message.contains("expected"), "{}", error.message);
}

#[test]
fn formats_an_empty_file_as_empty() {
    assert_eq!(formatted(""), "");
    assert_eq!(formatted("\n\n"), "");
}

/// Checks that `source` formats to `expected`, and that `expected` stays
/// as it is.
fn formats_to(source: &str, expected: &str) {
    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_a_decorator_on_the_line_above_its_declaration() {
    let source = "module routing\n\n@export\nvalue Edge { from: Int, to: Int }\n\n@export fn edge(): Edge = Edge { from: 1, to: 2 }\n";

    formats_to(source, source);
}

#[test]
fn lays_out_decorators() {
    let source = "module routing\n\n// An edge.\n  @ export\n   value Edge { from: Int, to: Int }\n@export   fn edge(): Edge = Edge { from: 1, to: 2 }\n";

    let expected = "module routing\n\n// An edge.\n@export\nvalue Edge { from: Int, to: Int }\n@export fn edge(): Edge = Edge { from: 1, to: 2 }\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn moves_a_contexts_export_up_under_its_header_line() {
    let source = r#"// Finding paths.
module routing

import { Clock } from time

@export fn shortest(): Int = 1

@export value Edge { from: Int, to: Int }
"#;

    let expected = r#"// Finding paths.
module routing

import { Clock } from time

@export fn shortest(): Int = 1

@export value Edge { from: Int, to: Int }
"#;

    formats_to(source, expected);
}

#[test]
fn puts_a_services_export_first_then_its_calls() {
    let source = r#"module dungeon
service Movement {
  @export fn look() = Unit

  // The rooms it reads.
  calls { Rooms }

  // Takes something.
  @export fn take(id: Int) = Unit
}
"#;

    let expected = r#"module dungeon
service Movement {
  // The rooms it reads.
  calls { Rooms }

  @export fn look() = Unit

  // Takes something.
  @export fn take(id: Int) = Unit
}
"#;

    formats_to(source, expected);
}

#[test]
fn puts_a_services_lists_first_under_its_header_line() {
    let source = r#"module dungeon
service Movement

// Looks around.
@export fn look() = Unit

calls { Rooms }
"#;

    let expected = r#"module dungeon
service Movement

calls { Rooms }

// Looks around.
@export fn look() = Unit
"#;

    formats_to(source, expected);
}

#[test]
fn keeps_every_export_and_calls_in_the_order_written() {
    let source = r#"module dungeon
service Movement {
  calls { Console as console }
  @export fn look() = Unit
  calls { Files } from std.files
  @export fn take() = Unit
}
"#;

    let expected = r#"module dungeon
service Movement {
  calls { Console as console }
  calls { Files } from std.files

  @export fn look() = Unit
  @export fn take() = Unit
}
"#;

    formats_to(source, expected);
}

#[test]
fn moves_the_calls_of_a_service_to_its_top() {
    let source = r#"module dungeon

@export
service Movement {
  @export
  fn look() = Unit
  calls { Screen }
}
"#;

    let expected = r#"module dungeon

@export
service Movement {
  calls { Screen }

  @export
  fn look() = Unit
}
"#;

    formats_to(source, expected);
}

#[test]
fn orders_a_context_and_a_service_split_by_header_lines() {
    let source = r#"module dungeon

@export value Spot { x: Int }

// Moves about.
@export service Movement

@export fn look() = Unit
"#;

    let expected = r#"module dungeon

@export value Spot { x: Int }

// Moves about.
@export service Movement

@export fn look() = Unit
"#;

    formats_to(source, expected);
}

#[test]
fn leaves_a_comment_with_a_blank_line_under_it_where_it_is() {
    let source = r#"module dungeon

@export
value Spot { x: Int }

// Values.

// The rest.
const MOST: Int = 3
"#;

    formats_to(source, source);
}

#[test]
fn leaves_calls_after_an_operation_on_the_brace_line_where_they_are() {
    let source = "module dungeon\nservice Movement { fn look() = Unit\n  calls { Screen }\n}\n";

    formats_to(source, source);
}

#[test]
fn formats_every_file_in_the_repository_and_formatting_again_changes_nothing() {
    let sources = repository_sources();

    assert!(sources.len() > 20, "found {} files", sources.len());

    for path in sources {
        let source = std::fs::read_to_string(&path).expect("the file reads");

        // Some test programs are meant not to parse.
        if croft_syntax::parse(&source, croft_syntax::SourceId(0)).is_err() {
            continue;
        }

        let once = format_source(&source)
            .unwrap_or_else(|error| panic!("{}: {}", path.display(), error.message));

        let twice = format_source(&once)
            .unwrap_or_else(|error| panic!("{} again: {}", path.display(), error.message));

        assert_eq!(
            once,
            twice,
            "{} changes when formatted again",
            path.display()
        );
    }
}

#[test]
fn leaves_the_snake_fixture_and_the_standard_library_as_written() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut sources = Vec::new();

    collect_sources(&root.join("tests/fixtures/snake"), &mut sources);
    collect_sources(&root.join("crates/croft_std/std"), &mut sources);

    assert!(sources.len() > 10, "found {} files", sources.len());

    for path in sources {
        let source = std::fs::read_to_string(&path).expect("the file reads");
        assert_eq!(formatted(&source), source, "{} changed", path.display());
    }
}

/// The numbers, from 1, of the lines a string or a `/* */` comment written
/// across lines carries on onto, whose indentation is part of its text.
fn lines_inside_strings(source: &str) -> std::collections::HashSet<usize> {
    let tokenized = croft_syntax::lexer::tokenize_with_comments(source, croft_syntax::SourceId(0))
        .expect("the source tokenizes");

    let comments = (tokenized.comments.iter()).map(|comment| (comment.span, &comment.range));

    (tokenized.tokens.iter().map(|token| token.span))
        .zip(&tokenized.ranges)
        .chain(comments)
        .flat_map(|(span, range)| {
            let first = span.line as usize;
            let breaks = source[range.clone()].matches('\n').count();

            first + 1..=first + breaks
        })
        .collect()
}

#[test]
fn puts_back_the_indentation_of_every_file_in_the_repository() {
    for path in repository_sources() {
        let source = std::fs::read_to_string(&path).expect("the file reads");

        if croft_syntax::parse(&source, croft_syntax::SourceId(0)).is_err() {
            continue;
        }

        let inside = lines_inside_strings(&source);

        let flattened: String = (source.lines().enumerate())
            .map(|(index, line)| match inside.contains(&(index + 1)) {
                true => format!("{line}\n"),
                false => format!("{}\n", line.trim_start()),
            })
            .collect();

        assert_eq!(
            formatted(&flattened),
            formatted(&source),
            "{}",
            path.display()
        );
    }
}

#[test]
fn spaces_a_pattern_that_names_fields_in_braces() {
    let source = "module a\nfn f(): Int = match door() {\nErr(Blocked{reason:why,at}) -> at\nErr(Locked{}) -> 0\n}\n";

    let expected = "module a\nfn f(): Int = match door() {\n  Err(Blocked { reason: why, at }) -> at\n  Err(Locked {}) -> 0\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

/// Every Croft file in the repository, from the examples to the standard library.
fn repository_sources() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();

    for folder in [
        "examples",
        "tests/fixtures",
        "crates/croft_std/std",
        "crates/croft_codegen/tests",
    ] {
        collect_sources(&root.join(folder), &mut found);
    }

    found
}

/// Adds every source file in `folder` and its subfolders to `found`.
fn collect_sources(folder: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();

        if path.is_dir() {
            collect_sources(&path, found);
            continue;
        }

        if croft_syntax::is_source_file(&path) {
            found.push(path);
        }
    }
}
