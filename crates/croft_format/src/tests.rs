//! Tests for the formatter.

use std::path::{Path, PathBuf};

use crate::format_source;

/// `source` formatted, which must succeed.
fn formatted(source: &str) -> String {
    format_source(source).expect("the source formats")
}

#[test]
fn indents_by_the_braces_a_line_is_inside() {
    let source = "module greeter\nfn greet(): String {\n  \"Hello\"\n      }\n";

    let expected = "module greeter\nfn greet(): String {\n  \"Hello\"\n}\n";

    assert_eq!(formatted(source), expected);
}

/// A constraint function is laid out as any other function, its body a code
/// block, and the old `constraint` declaration is refused with the parser's
/// error.
#[test]
fn lays_out_a_constraint_function() {
    let source = "module numbers\n@export\n@constraint\nfn Between(value:Int,low:Int,high:Int):Bool{\nlet above = value>=low\nif !above {\nfalse\n}\nvalue<=high\n}\n";

    let expected = "module numbers\n@export\n@constraint\nfn Between(value: Int, low: Int, high: Int): Bool {\n  let above = value >= low\n\n  if !above {\n    false\n  }\n\n  value <= high\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);

    let old = format_source("module numbers\nconstraint Even(n: Int) { n % 2 == 0 }\n");
    let error = old.expect_err("the old form doesn't format");
    assert!(
        error
            .message
            .starts_with("`constraint` was removed from Croft"),
        "{}",
        error.message
    );
}

#[test]
fn spaces_words_operators_and_punctuation() {
    let source = "module a\nfn f( a :Int,b:Int ):Int{\nlet x=a+b*-1\nlet y = ! ( x>0 ) && x != 2\nlist . length ( )?\n}\n";

    let expected = "module a\nfn f(a: Int, b: Int): Int {\n  let x = a + b * -1\n  let y = !(x > 0) && x != 2\n  list.length()?\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_strings_with_values_as_written() {
    let source = "module a\nfn f(n: Int): String { \"a {  n+1 } \\{ } {f( \"b {n}\" )}\"+\"c\" }\n";

    let expected =
        "module a\nfn f(n: Int): String { \"a {  n+1 } \\{ } {f( \"b {n}\" )}\" + \"c\" }\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_format_codes_as_written() {
    let source = "module a\nfn f(n: Int): String { \"{n:*^8} {f(a: 1):>4}\"+n.format( \"03\" ) }\n";

    let expected =
        "module a\nfn f(n: Int): String { \"{n:*^8} {f(a: 1):>4}\" + n.format(\"03\") }\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn leaves_the_lines_of_a_string_alone() {
    let source = "module a\nfn f(name: String): String {\nlet text = \"Dear {name},\n    thanks for {  name  }.\n  \\\"Bye\\\"\nBye\"\n      text\n}\n";

    let expected = "module a\nfn f(name: String): String {\n  let text = \"Dear {name},\n    thanks for {  name  }.\n  \\\"Bye\\\"\nBye\"\n\n  text\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn spaces_a_lambda_with_two_parameters() {
    let source = "module a\nfn f(xs: List<Int>): Int { xs.fold(0,( total ,x )->total+x) }\n";

    let expected = "module a\nfn f(xs: List<Int>): Int { xs.fold(0, (total, x) -> total + x) }\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn writes_type_arguments_without_spaces() {
    let source = "module a\nfn first < T > (items: List < List < T >>, price: Decimal < 2 >): Option < T > {\nlet small = count < LIMIT\nitems\n}\n";

    let expected = "module a\nfn first<T>(items: List<List<T>>, price: Decimal<2>): Option<T> {\n  let small = count < LIMIT\n  items\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn writes_a_type_arguments_constraint_inside_its_brackets() {
    let source = "module a\nstruct V {\nnames: Map < String & Length(0,64), String & Length(0, LIMIT)> & Length(0, 16)\nlimits: List < Int & Range(0, LIMIT<2)>\n}\n";

    let expected = "module a\nstruct V {\n  names: Map<String & Length(0, 64), String & Length(0, LIMIT)> & Length(0, 16)\n  limits: List<Int & Range(0, LIMIT < 2)>\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn writes_a_named_signature_as_a_line_with_no_body() {
    let source = "module a\nsignature Fare( miles:Int & Range(0,500) ):Int\n@io\n  signature Timed(at: Int): Int\n";

    let expected = "module a\nsignature Fare(miles: Int & Range(0, 500)): Int\n@io\nsignature Timed(at: Int): Int\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_a_minus_in_front_of_a_number_pattern() {
    let source = "module a\nfn f(n: Int): Int {\n  match n {\n  0->1\n  - 1->n\n  0x4F ->n- 1\n  _->0\n  }\n}\nfn g(): Int {\n  match found() {\n  Some( -1 )->1\n  Err(Held{at:-2})->2\n  _->0\n  }\n}\n";

    let expected = "module a\nfn f(n: Int): Int {\n  match n {\n    0 -> 1\n    -1 -> n\n    0x4F -> n - 1\n    _ -> 0\n  }\n}\nfn g(): Int {\n  match found() {\n    Some(-1) -> 1\n    Err(Held { at: -2 }) -> 2\n    _ -> 0\n  }\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn spaces_patterns_inside_a_patterns_brackets() {
    let source = "module a\nfn f(): Int {\n  match open() {\n  Err( std.files.FileError.NotFound )->1\n  Err(Blocked( reason ,at ))->at\n  Err(other)->0\n  Ok(n)->n\n  }\n}\n";

    let expected = "module a\nfn f(): Int {\n  match open() {\n    Err(std.files.FileError.NotFound) -> 1\n    Err(Blocked(reason, at)) -> at\n    Err(other) -> 0\n    Ok(n) -> n\n  }\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn adds_commas_between_items_on_the_same_line() {
    let source =
        "module a\nstruct Pair<A, B> { first: A  second: B }\nstruct Point { x: Int, y: Int }\n\
                  fn f(p: Pair<Int, Int>): Int { match p { Pair(a b) -> a } }\n";

    let expected =
        "module a\nstruct Pair<A, B> { first: A, second: B }\nstruct Point { x: Int, y: Int }\n\
                    fn f(p: Pair<Int, Int>): Int { match p { Pair(a, b) -> a } }\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_every_comment_and_indents_it_with_the_code() {
    let source = "// The greeter.\nmodule greeter\n// Says hello.\n  fn greet(): String {\n\"Hello\"   //   a greeting   \n// before the brace\n}\n";

    let expected = "// The greeter.\nmodule greeter\n// Says hello.\nfn greet(): String {\n  \"Hello\" //   a greeting\n  // before the brace\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_block_comments_in_the_middle_of_a_line() {
    let source =
        "module a\nfn f(  /* first */  x: Int ,y:Int  /* last */ ): Int { x } /*  sum  */ // note\n";

    let expected =
        "module a\nfn f(/* first */ x: Int, y: Int /* last */): Int { x } /*  sum  */ // note\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_the_text_of_a_block_comment_over_several_lines() {
    let source = "module a\n/* Keeps\n   this   text\n\n     as it is. */\nfn f(): Int { 1 }\n/* before */ fn g(): Int { 2 }\n";

    assert_eq!(formatted(source), source);
}

#[test]
fn keeps_a_block_comment_doc_above_its_declaration() {
    let source = "/**\n * The greeter.\n */\nmodule greeter\n/* Says hello. */\nfn greet(): String { \"Hello\" }\n\n  /* Not a doc. */\n\nfn wave(): String { \"Hi\" }\n";

    let expected = "/**\n * The greeter.\n */\nmodule greeter\n/* Says hello. */\nfn greet(): String { \"Hello\" }\n\n/* Not a doc. */\n\nfn wave(): String { \"Hi\" }\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_a_comment_at_the_end_of_a_line_where_it_is() {
    let source =
        "module a\nconst A: Int = 1 // one\nconst B: Int = 2 /* two */\nfn f(): Int { 3 }\n";

    let expected =
        "module a\nconst A: Int = 1 // one\nconst B: Int = 2 /* two */\nfn f(): Int { 3 }\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_code_after_a_block_comment_over_several_lines_on_its_last_line() {
    let source = "module a\nfn f(): Int { 1 } /* one\n  two */ fn g(): Int { 2 }\n";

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
        "module a\nfn f(): Int {\nitems\n.map(x -> x)\n.length()\nlet total = 1 +\n2\ntotal\n}\n";

    let expected = "module a\nfn f(): Int {\n  items\n    .map(x -> x)\n    .length()\n\n  let total = 1 +\n    2\n\n  total\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_one_space_after_contextual_words() {
    let source = "module fixed_clock\n\nimport { Time } from std.time\n\n@adapter(std.time.now)\nfn now(): Time { 3 }\n";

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
    let source = "module shipping\nstruct TrackingId:Int\n\nfn track(id:TrackingId): Int { 1 }\n\nstruct Routed { stops: Int }\n";

    let expected = "module shipping\nstruct TrackingId: Int\n\nfn track(id: TrackingId): Int { 1 }\n\nstruct Routed { stops: Int }\n";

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
    let source = "module routing\n\n@export\nstruct Edge { from: Int, to: Int }\n\n@export\nfn edge(): Edge { Edge { from: 1, to: 2 } }\n";

    formats_to(source, source);
}

#[test]
fn lays_out_decorators() {
    let source = "module routing\n\n// An edge.\n  @ export\n   struct Edge { from: Int, to: Int }\n@export\nfn edge(): Edge { Edge { from: 1, to: 2 } }\n";

    let expected = "module routing\n\n// An edge.\n@export\nstruct Edge { from: Int, to: Int }\n@export\nfn edge(): Edge { Edge { from: 1, to: 2 } }\n";

    assert_eq!(formatted(source), expected);
}

/// Decorators on one line without commas between them get them, as
/// fields do.
#[test]
fn adds_the_commas_between_decorators_on_one_line() {
    let source = "module jobs\n@export @io  @task\nfn run() { Unit }\n";

    formats_to(
        source,
        "module jobs\n@export, @task, @io\nfn run() { Unit }\n",
    );
}

/// Decorators come in one order, `@export`, `@extern`, `@constraint`,
/// `@port`, `@adapter(...)`, `@task`, `@io`, and keep the lines they were
/// written on.
#[test]
fn puts_decorators_in_order_on_the_lines_they_were_written_on() {
    let one_line = "module m\n@io, @adapter(console.print)\nfn print(text: String) { Unit }\n";
    formats_to(
        one_line,
        "module m\n@adapter(console.print), @io\nfn print(text: String) { Unit }\n",
    );

    let stacked = "module m\n// Runs.\n@io\n@task\n@export\nfn run() { Unit }\n";
    formats_to(
        stacked,
        "module m\n// Runs.\n@export\n@task\n@io\nfn run() { Unit }\n",
    );

    // The whole set is put in order, and each line keeps as many as it had.
    let mixed = "module m\n@io, @export\n@extern\nfn total(): Int { 1 }\n";
    formats_to(
        mixed,
        "module m\n@export, @extern\n@io\nfn total(): Int { 1 }\n",
    );

    formats_to(
        "module m\n@export\n@constraint\nfn Even(n: Int): Bool { n % 2 == 0 }\n",
        "module m\n@export\n@constraint\nfn Even(n: Int): Bool { n % 2 == 0 }\n",
    );
}

/// A comment directly above a decorator line, or at its end, moves with it.
/// Where that would make a comment the declaration's doc, or where several
/// decorators share a commented line, the lines stay where they are.
#[test]
fn moves_comments_with_their_decorators() {
    let source = "module m\n// Totals up.\n@io\n@export // seen by others\n// Called from C.\n@extern\nfn total(): Int { 1 }\n";
    let expected = "module m\n// Totals up.\n@export // seen by others\n// Called from C.\n@extern\n@io\nfn total(): Int { 1 }\n";
    formats_to(source, expected);

    let to_the_top = "module m\n@io\n// Seen by others.\n@export\nfn total(): Int { 1 }\n";
    formats_to(to_the_top, to_the_top);

    let shared = "module m\n@io, @export\n// Called from C.\n@extern\nfn total(): Int { 1 }\n";
    formats_to(
        shared,
        "module m\n@export, @io\n// Called from C.\n@extern\nfn total(): Int { 1 }\n",
    );
}

#[test]
fn moves_a_contexts_export_up_under_its_header_line() {
    let source = r#"// Finding paths.
module routing

import { Clock } from time

@export
fn shortest(): Int { 1 }

@export
struct Edge { from: Int, to: Int }
"#;

    let expected = r#"// Finding paths.
module routing

import { Clock } from time

@export
fn shortest(): Int { 1 }

@export
struct Edge { from: Int, to: Int }
"#;

    formats_to(source, expected);
}

#[test]
fn moves_the_calls_of_a_service_to_its_top() {
    let source = r#"module dungeon

@export
@io
fn look() { Unit }
"#;

    let expected = r#"module dungeon

@export
@io
fn look() { Unit }
"#;

    formats_to(source, expected);
}

#[test]
fn orders_a_context_and_a_service_split_by_header_lines() {
    let source = r#"module dungeon

@export
struct Spot { x: Int }

// Moves about.
@export
@io
fn look() { Unit }
"#;

    let expected = r#"module dungeon

@export
struct Spot { x: Int }

// Moves about.
@export
@io
fn look() { Unit }
"#;

    formats_to(source, expected);
}

#[test]
fn leaves_a_comment_with_a_blank_line_under_it_where_it_is() {
    let source = r#"module dungeon

@export
struct Spot { x: Int }

// Values.

// The rest.
const MOST: Int = 3
"#;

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
    let source = "module a\nfn f(): Int {\n  match door() {\n  Err(Blocked{reason:why,at}) -> at\n  Err(Locked{}) -> 0\n  }\n}\n";

    let expected = "module a\nfn f(): Int {\n  match door() {\n    Err(Blocked { reason: why, at }) -> at\n    Err(Locked {}) -> 0\n  }\n}\n";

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

#[test]
fn orders_imports_by_length_with_blocks_last() {
    let source = "import { print } from console
import {
  Booking, Route, Overbooked, Pence, Priced,
  seats, fare, discounted, islander, concession, season_ticket, cheapest
} from fares
import { SailingError, next_sailing, delayed, clock } from timetable
import { quotes, quote_every_route } from harbour
import { high_water } from tides
import { pad_left as padded } from std.text

fn main() {
  print(\"hi\")
}
";

    let expected = "import { print } from console
import { high_water } from tides
import { pad_left as padded } from std.text
import { quotes, quote_every_route } from harbour
import { SailingError, next_sailing, delayed, clock } from timetable

import {
  Booking, Route, Overbooked, Pence, Priced,
  seats, fare, discounted, islander, concession, season_ticket, cheapest
} from fares

fn main() {
  print(\"hi\")
}
";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn puts_a_blank_line_around_each_block_import() {
    let source = "module a
import {
  b, c, d
} from longer_module
import {
  b
} from m
import { x } from y
fn f() {}
";

    let expected = "module a
import { x } from y

import {
  b
} from m

import {
  b, c, d
} from longer_module

fn f() {}
";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn moves_a_comment_with_the_import_below_it() {
    let source = "// The file's own comment stays at the top.
import { quotes, quote_every_route } from harbour
// Printing goes through the console port.
import { print } from console
";

    let expected = "// The file's own comment stays at the top.
// Printing goes through the console port.
import { print } from console
import { quotes, quote_every_route } from harbour
";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn leaves_imports_alone_when_a_comment_stands_on_its_own() {
    let source = "import { quotes, quote_every_route } from harbour

// Not about any one import.

import { print } from console
";

    assert_eq!(formatted(source), source);
}

#[test]
fn keeps_imports_of_the_same_length_in_the_order_written() {
    let source = "import { b } from y\nimport { a } from z\n";

    assert_eq!(formatted(source), source);
}

#[test]
fn puts_a_blank_line_around_a_statement_over_several_lines() {
    let source = "module a
@io
fn f() {
  let routes = [Route.Oban, Route.Mull, Route.Eigg]
  let priced = routes.map(route -> Priced { item: route, fare: fare(booking, route) })
  match cheapest(priced) {
    Some(best) -> print(\"Cheapest: {best.fare.value}p\")
    None -> print(\"No routes\")
  }
  print(\"done\")
}
";

    let expected = "module a
@io
fn f() {
  let routes = [Route.Oban, Route.Mull, Route.Eigg]
  let priced = routes.map(route -> Priced { item: route, fare: fare(booking, route) })

  match cheapest(priced) {
    Some(best) -> print(\"Cheapest: {best.fare.value}p\")
    None -> print(\"No routes\")
  }

  print(\"done\")
}
";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn spaces_statements_inside_a_nested_block_but_not_match_arms_or_fields() {
    let source = "module a
@io
fn f() {
  loop {
    let key = pressed()
    if key == Key.Quit {
      break
    }
    match tick(game) {
      Ok(next) -> {
        game = next
      }
      Err(crash) -> {
        over(\"Crashed\")
        break
      }
    }
  }
  let made = Sailing {
    route: Route.Oban,
    departs: 420
  }
  made
}
";

    let expected = "module a
@io
fn f() {
  loop {
    let key = pressed()

    if key == Key.Quit {
      break
    }

    match tick(game) {
      Ok(next) -> {
        game = next
      }
      Err(crash) -> {
        over(\"Crashed\")
        break
      }
    }
  }

  let made = Sailing {
    route: Route.Oban,
    departs: 420
  }

  made
}
";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn puts_the_blank_line_above_a_statements_comment() {
    let source = "module a
fn f(): Int {
  let a = 1
  // Works out b.
  let b = g(
    a
  )
  b
}
";

    let expected = "module a
fn f(): Int {
  let a = 1

  // Works out b.
  let b = g(
    a
  )

  b
}
";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

/// An adapter's `native:` and `libraries:` are spaced like any named
/// arguments, and a long decorator stays on its line.
#[test]
fn lays_out_the_c_an_adapter_names() {
    let source = "module engine\n\n@adapter(engine.screen_clear,native:[\"../../platform/rendering/desktop_croft.c\",\"../../platform/rendering/desktop.c\"],libraries:[\"sdl3\"])\nfn desktop_screen_clear(color: Int) {\n  native desktop_screen_clear(color)\n}\n";

    let expected = "module engine\n\n@adapter(engine.screen_clear, native: [\"../../platform/rendering/desktop_croft.c\", \"../../platform/rendering/desktop.c\"], libraries: [\"sdl3\"])\nfn desktop_screen_clear(color: Int) {\n  native desktop_screen_clear(color)\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

/// A decorator written over several lines is indented like a call's
/// arguments, and still reads as the decorator above its function.
#[test]
fn lays_out_a_decorator_over_several_lines() {
    let source = "module engine\n\n@adapter(\nengine.screen_setup,\nnative: [\n\"desktop_croft.c\",\n\"desktop.c\",\n],\nlibraries: \"sdl3\",\n)\nfn desktop_screen_setup() {\n  native desktop_screen_setup()\n}\n";

    let expected = "module engine\n\n@adapter(\n  engine.screen_setup,\n  native: [\n    \"desktop_croft.c\",\n    \"desktop.c\",\n  ],\n  libraries: \"sdl3\",\n)\nfn desktop_screen_setup() {\n  native desktop_screen_setup()\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

/// Decorators holding strings are put in order too, and one written over
/// several lines moves as a whole.
#[test]
fn puts_decorators_with_native_files_in_order() {
    let cases = [
        (
            "module engine\n\n@adapter(engine.clear, native: \"a.c\"), @export\nfn clear() {\n  native clear()\n}\n",
            "module engine\n\n@export, @adapter(engine.clear, native: \"a.c\")\nfn clear() {\n  native clear()\n}\n",
        ),
        (
            "module engine\n\n@adapter(engine.clear, native: \"a, b.c\"), @export\nfn clear() {\n  native clear()\n}\n",
            "module engine\n\n@export, @adapter(engine.clear, native: \"a, b.c\")\nfn clear() {\n  native clear()\n}\n",
        ),
        (
            "module engine\n\n@adapter(\n  engine.clear,\n  native: \"a.c\",\n)\n@export\nfn clear() {\n  native clear()\n}\n",
            "module engine\n\n@export\n@adapter(\n  engine.clear,\n  native: \"a.c\",\n)\nfn clear() {\n  native clear()\n}\n",
        ),
    ];

    for (source, expected) in cases {
        assert_eq!(formatted(source), expected, "{source}");
        assert_eq!(formatted(expected), expected, "{expected}");
    }
}
