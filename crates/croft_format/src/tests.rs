//! Tests for the formatter.

use std::path::{Path, PathBuf};

use crate::format_source;

/// `source` formatted, which must succeed.
fn formatted(source: &str) -> String {
    format_source(source).expect("the source formats")
}

#[test]
fn indents_by_the_braces_a_line_is_inside() {
    let source = "context Greeter {\nfn greet(): String = {\n  \"Hello\"\n      }\n}\n";

    let expected = "context Greeter {\n  fn greet(): String = {\n    \"Hello\"\n  }\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn spaces_words_operators_and_punctuation() {
    let source = "context A {\nfn f( a :Int,b:Int ):Int={\nlet x=a+b*-1\nlet y = ! ( x>0 ) && x != 2\nlist . length ( )?\n}\n}\n";

    let expected = "context A {\n  fn f(a: Int, b: Int): Int = {\n    let x = a + b * -1\n    let y = !(x > 0) && x != 2\n    list.length()?\n  }\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_strings_with_values_as_written() {
    let source =
        "context A {\nfn f(n: Int): String = \"a {  n+1 } \\{ } {f( \"b {n}\" )}\"+\"c\"\n}\n";

    let expected =
        "context A {\n  fn f(n: Int): String = \"a {  n+1 } \\{ } {f( \"b {n}\" )}\" + \"c\"\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_format_codes_as_written() {
    let source =
        "context A {\nfn f(n: Int): String = \"{n:*^8} {f(a: 1):>4}\"+n.format( \"03\" )\n}\n";

    let expected =
        "context A {\n  fn f(n: Int): String = \"{n:*^8} {f(a: 1):>4}\" + n.format(\"03\")\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn leaves_the_lines_of_a_string_alone() {
    let source = "context A {\nfn f(name: String): String = {\nlet text = \"Dear {name},\n    thanks for {  name  }.\n  \\\"Bye\\\"\nBye\"\n      text\n}\n}\n";

    let expected = "context A {\n  fn f(name: String): String = {\n    let text = \"Dear {name},\n    thanks for {  name  }.\n  \\\"Bye\\\"\nBye\"\n    text\n  }\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn spaces_a_lambda_with_two_parameters() {
    let source = "context A {\nfn f(xs: List<Int>): Int = xs.fold(0,( total ,x )->total+x)\n}\n";

    let expected =
        "context A {\n  fn f(xs: List<Int>): Int = xs.fold(0, (total, x) -> total + x)\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn writes_type_arguments_without_spaces() {
    let source = "context A {\nfn first < T > (items: List < List < T >>, price: Decimal < 2 >): Option < T > = {\nlet small = count < LIMIT\nitems\n}\n}\n";

    let expected = "context A {\n  fn first<T>(items: List<List<T>>, price: Decimal<2>): Option<T> = {\n    let small = count < LIMIT\n    items\n  }\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn writes_a_type_arguments_constraint_inside_its_brackets() {
    let source = "context A {\nvalue V {\nnames: Map < String where Length(0,64), String where Length(0, LIMIT)> where Length(0, 16)\nlimits: List < Int where Range(0, LIMIT<2)>\n}\n}\n";

    let expected = "context A {\n  value V {\n    names: Map<String where Length(0, 64), String where Length(0, LIMIT)> where Length(0, 16)\n    limits: List<Int where Range(0, LIMIT < 2)>\n  }\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn writes_a_signature_as_a_function_with_no_body() {
    let source = "context A {\nsignature   Fare( miles:Int where Range(0,500) ):Int\nsignature Timed(at: Int): Int {\ncalls { Clock }\n}\n}\n";

    let expected = "context A {\n  signature Fare(miles: Int where Range(0, 500)): Int\n  signature Timed(at: Int): Int {\n    calls { Clock }\n  }\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_a_minus_in_front_of_a_number_pattern() {
    let source = "context A {\nfn f(n: Int): Int = match n {\n0->1\n- 1->n\n0x4F ->n- 1\n_->0\n}\nfn g(): Int = match found() {\nSome( -1 )->1\nErr(Held{at:-2})->2\n_->0\n}\n}\n";

    let expected = "context A {\n  fn f(n: Int): Int = match n {\n    0 -> 1\n    -1 -> n\n    0x4F -> n - 1\n    _ -> 0\n  }\n  fn g(): Int = match found() {\n    Some(-1) -> 1\n    Err(Held { at: -2 }) -> 2\n    _ -> 0\n  }\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn spaces_patterns_inside_a_patterns_brackets() {
    let source = "context A {\nfn f(): Int = match open() {\nErr( Std.Files.FileError.NotFound )->1\nErr(Blocked( reason ,at ))->at\nErr(other)->0\nOk(n)->n\n}\n}\n";

    let expected = "context A {\n  fn f(): Int = match open() {\n    Err(Std.Files.FileError.NotFound) -> 1\n    Err(Blocked(reason, at)) -> at\n    Err(other) -> 0\n    Ok(n) -> n\n  }\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn adds_commas_between_items_on_the_same_line() {
    let source =
        "context A {\nvalue Pair<A, B> { first: A  second: B }\nvalue Point { x: Int, y: Int }\n\
                  fn f(p: Pair<Int, Int>): Int = match p { Pair(a b) -> a }\n}\n";

    let expected = "context A {\n  value Pair<A, B> { first: A, second: B }\n  value Point { x: Int, y: Int }\n  \
                    fn f(p: Pair<Int, Int>): Int = match p { Pair(a, b) -> a }\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_every_comment_and_indents_it_with_the_code() {
    let source = "// The greeter.\ncontext Greeter {\n// Says hello.\n  fn greet(): String = {\n\"Hello\"   //   a greeting   \n// before the brace\n}\n}\n";

    let expected = "// The greeter.\ncontext Greeter {\n  // Says hello.\n  fn greet(): String = {\n    \"Hello\" //   a greeting\n    // before the brace\n  }\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_block_comments_in_the_middle_of_a_line() {
    let source = "context A {\nfn f(  /* first */  x: Int ,y:Int  /* last */ ): Int = x /*  sum  */ // note\n}\n";

    let expected = "context A {\n  fn f(/* first */ x: Int, y: Int /* last */): Int = x /*  sum  */ // note\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_the_text_of_a_block_comment_over_several_lines() {
    let source = "context A {\n      /* Keeps\n     this   text\n\n       as it is. */\nfn f(): Int = 1\n/* before */ fn g(): Int = 2\n}\n";

    let expected = "context A {\n  /* Keeps\n     this   text\n\n       as it is. */\n  fn f(): Int = 1\n  /* before */ fn g(): Int = 2\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_a_block_comment_doc_above_its_declaration() {
    let source = "/**\n * The greeter.\n */\ncontext Greeter {\n/* Says hello. */\nfn greet(): String = \"Hello\"\n\n  /* Not a doc. */\n\nfn wave(): String = \"Hi\"\n}\n";

    let expected = "/**\n * The greeter.\n */\ncontext Greeter {\n  /* Says hello. */\n  fn greet(): String = \"Hello\"\n\n  /* Not a doc. */\n\n  fn wave(): String = \"Hi\"\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_a_comment_at_the_end_of_a_line_where_it_is() {
    let source =
        "context A {\nconst A: Int = 1 // one\nconst B: Int = 2 /* two */\nfn f(): Int = 3\n}\n";

    let expected = "context A {\n  const A: Int = 1 // one\n  const B: Int = 2 /* two */\n  fn f(): Int = 3\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_code_after_a_block_comment_over_several_lines_on_its_last_line() {
    let source = "context A {\nfn f(): Int = 1 /* one\n  two */ fn g(): Int = 2\n}\n";

    let expected = "context A {\n  fn f(): Int = 1 /* one\n  two */ fn g(): Int = 2\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn cuts_blank_lines_to_one_and_drops_them_inside_brackets() {
    let source = "\n\ncontext A {\n\n\nconst X: Int = 1\n\n\n\nconst Y: Int = 2\n\n}\n\n\n";

    let expected = "context A {\n  const X: Int = 1\n\n  const Y: Int = 2\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn indents_lines_that_carry_on_an_expression() {
    let source = "context A {\nfn f(): Int = {\nitems\n.map(x -> x)\n.length()\nlet total = 1 +\n2\ntotal\n}\n}\n";

    let expected = "context A {\n  fn f(): Int = {\n    items\n      .map(x -> x)\n      .length()\n    let total = 1 +\n      2\n    total\n  }\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_one_space_after_contextual_words() {
    let source = "context Shop {\n  value ShelfId: Int where Range(1, 99)\n  value Shelf { id: ShelfId }\n  adapter FixedClock for Clock {\n    fn now() = 3\n  }\n}\n";

    assert_eq!(formatted(source), source);
}

#[test]
fn keeps_numbers_and_strings_as_written() {
    let source = "context A {\n  const MASK: Int = 0b1010_0001\n  const BIG: Int = 999_999\n  const TEXT: String = \"tab\\tquote\\\"\"\n}\n";

    assert_eq!(formatted(source), source);
}

#[test]
fn keeps_exponents_as_written() {
    let source = "context A {\n  const SMALL: Float = 1.66007664274403694e-03\n  const BIG: Float = 6.02E23\n  const ROUND: Float = 1_000e+0_3\n}\n";

    assert_eq!(formatted(source), source);
}

#[test]
fn keeps_files_without_braces_at_the_left() {
    let source = "context Shipping\nvalue TrackingId:Int\n\nfn track(id:TrackingId): Int = 1\n\nvalue Routed { stops: Int }\n";

    let expected = "context Shipping\nvalue TrackingId: Int\n\nfn track(id: TrackingId): Int = 1\n\nvalue Routed { stops: Int }\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn keeps_an_adapter_header_line_at_the_left() {
    let source =
        "context Time\n\nadapter FixedClock for Clock\n\n  start:Int=3\n\n    fn now()=start\n";

    let expected =
        "context Time\n\nadapter FixedClock for Clock\n\nstart: Int = 3\n\nfn now() = start\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}

#[test]
fn keeps_a_braced_adapter_braced() {
    let source =
        "context Time\n\nadapter FixedClock for Clock {\nstart: Int = 3\nfn now() = start\n}\n";

    let expected =
        "context Time\n\nadapter FixedClock for Clock {\n  start: Int = 3\n  fn now() = start\n}\n";

    assert_eq!(formatted(source), expected);
}

#[test]
fn refuses_a_file_that_does_not_parse() {
    let error = format_source("context A {\n").unwrap_err();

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
fn moves_a_contexts_export_to_the_top_with_its_comments() {
    let source = r#"context Routing {
  value Edge { from: Int, to: Int }

  // What other contexts see.
  export { Edge } // just the one
}
"#;

    let expected = r#"context Routing {
  // What other contexts see.
  export { Edge } // just the one

  value Edge { from: Int, to: Int }
}
"#;

    formats_to(source, expected);
}

#[test]
fn moves_a_contexts_export_to_the_top_with_a_block_comment_above_it() {
    let source = r#"context Routing {
  value Edge { from: Int, to: Int }

  /*
   * What other contexts see.
   */
  export { Edge } /* just the one */
}
"#;

    let expected = r#"context Routing {
  /*
   * What other contexts see.
   */
  export { Edge } /* just the one */

  value Edge { from: Int, to: Int }
}
"#;

    formats_to(source, expected);
}

#[test]
fn moves_a_contexts_export_up_under_its_header_line() {
    let source = r#"// Finding paths.
context Routing

import { Clock } from Time

fn shortest(): Int = 1

export {
  shortest,
  Edge,
}

value Edge { from: Int, to: Int }
"#;

    let expected = r#"// Finding paths.
context Routing

export {
  shortest,
  Edge,
}

import { Clock } from Time

fn shortest(): Int = 1

value Edge { from: Int, to: Int }
"#;

    formats_to(source, expected);
}

#[test]
fn puts_a_services_export_first_then_its_calls() {
    let source = r#"context Dungeon {
  service Movement {
    fn look() = Unit

    // The rooms it reads.
    calls { Rooms }

    // Takes something.
    fn take(id: Int) = Unit
    export { take, look }
  }
}
"#;

    let expected = r#"context Dungeon {
  service Movement {
    export { take, look }
    // The rooms it reads.
    calls { Rooms }

    fn look() = Unit

    // Takes something.
    fn take(id: Int) = Unit
  }
}
"#;

    formats_to(source, expected);
}

#[test]
fn puts_a_services_lists_first_under_its_header_line() {
    let source = r#"context Dungeon
service Movement

// Looks around.
fn look() = Unit

calls { Rooms }
export { look }
"#;

    let expected = r#"context Dungeon
service Movement

export { look }
calls { Rooms }

// Looks around.
fn look() = Unit
"#;

    formats_to(source, expected);
}

#[test]
fn keeps_every_export_and_calls_in_the_order_written() {
    let source = r#"context Dungeon {
  service Movement {
    calls { Console as console }
    fn look() = Unit
    export { look }
    calls { Files } from Std.Files
    export { take }
    fn take() = Unit
  }
}
"#;

    let expected = r#"context Dungeon {
  service Movement {
    export { look }
    export { take }
    calls { Console as console }
    calls { Files } from Std.Files

    fn look() = Unit
    fn take() = Unit
  }
}
"#;

    formats_to(source, expected);
}

#[test]
fn orders_a_context_and_the_services_inside_it() {
    let source = r#"context Dungeon {
  service Movement {
    fn look() = Unit
    export { look }
  }

  export { Movement }
}
"#;

    let expected = r#"context Dungeon {
  export { Movement }

  service Movement {
    export { look }

    fn look() = Unit
  }
}
"#;

    formats_to(source, expected);
}

#[test]
fn orders_a_context_and_a_service_split_by_header_lines() {
    let source = r#"context Dungeon

value Spot { x: Int }
export { Movement, Spot }

// Moves about.
service Movement

fn look() = Unit
export { look }
"#;

    let expected = r#"context Dungeon

export { Movement, Spot }

value Spot { x: Int }

// Moves about.
service Movement

export { look }

fn look() = Unit
"#;

    formats_to(source, expected);
}

#[test]
fn leaves_a_comment_with_a_blank_line_under_it_where_it_is() {
    let source = r#"context Dungeon {
  value Spot { x: Int }

  // Values.

  export { Spot }
  // The rest.
  const MOST: Int = 3
}
"#;

    let expected = r#"context Dungeon {
  export { Spot }

  value Spot { x: Int }

  // Values.

  // The rest.
  const MOST: Int = 3
}
"#;

    formats_to(source, expected);
}

#[test]
fn leaves_an_export_sharing_a_line_where_it_is() {
    let source =
        "context Dungeon {\n  service Movement { fn look() = Unit\n    export { look } }\n}\n";

    formats_to(source, source);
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
    let source = "context A {\nfn f(): Int = match door() {\nErr(Blocked{reason:why,at}) -> at\nErr(Locked{}) -> 0\n}\n}\n";

    let expected = "context A {\n  fn f(): Int = match door() {\n    Err(Blocked { reason: why, at }) -> at\n    Err(Locked {}) -> 0\n  }\n}\n";

    assert_eq!(formatted(source), expected);
    assert_eq!(formatted(expected), expected);
}
