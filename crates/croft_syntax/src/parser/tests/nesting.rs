//! Parser tests for the most levels code may nest, which keeps every later
//! step that walks the tree from running out of stack.

use crate::ast::File;
use crate::span::{Diagnostic, SourceId};

/// The stack a program's main thread gets on macOS and Linux, which is where
/// `croft check` and the language server parse. Test threads get far less.
const MAIN_STACK: usize = 8 * 1024 * 1024;

/// What `croft check` says about code nested too deep.
const TOO_DEEP: &str = "nested more than 256 levels deep";

/// Parses `source` on a thread with the stack `croft` itself runs with.
fn parse(source: &str) -> Result<File, Diagnostic> {
    let source = source.to_string();

    std::thread::Builder::new()
        .stack_size(MAIN_STACK)
        .spawn(move || crate::parse(&source, SourceId(0)))
        .expect("a thread to parse on")
        .join()
        .expect("the parser not to panic")
}

/// The error a one line function body fails to parse with.
fn body_error(body: &str) -> Diagnostic {
    let source = format!("context Test\n\nfn f(x: Int): Int = {body}\n");

    parse(&source).expect_err("expected a parse error")
}

/// Whether a one line function body parses.
fn body_parses(body: &str) -> bool {
    let source = format!("context Test\n\nfn f(x: Int): Int = {body}\n");

    parse(&source).is_ok()
}

/// The column `body` starts at in `body_error`'s source.
const BODY_COLUMN: usize = "fn f(x: Int): Int = ".len() + 1;

/// Asserts `error` says the code is too deep, at `offset` bytes into the body.
fn assert_too_deep(error: &Diagnostic, offset: usize) {
    assert!(error.message.contains(TOO_DEEP), "{}", error.message);
    assert_eq!(error.span.line, 3, "{}", error.message);
    assert_eq!(error.span.column as usize, BODY_COLUMN + offset);
}

#[test]
fn reads_brackets_256_levels_deep() {
    assert!(body_parses(&format!(
        "{}x{}",
        "(".repeat(256),
        ")".repeat(256)
    )));
}

#[test]
fn rejects_brackets_257_levels_deep_at_the_part_too_deep() {
    let error = body_error(&format!("{}x{}", "(".repeat(257), ")".repeat(257)));

    assert_too_deep(&error, 257);
}

#[test]
fn rejects_blocks_nested_too_deep() {
    assert!(body_parses(&format!(
        "{}x{}",
        "{ ".repeat(256),
        " }".repeat(256)
    )));

    let error = body_error(&format!("{}x{}", "{ ".repeat(257), " }".repeat(257)));

    assert_too_deep(&error, 2 * 257);
}

#[test]
fn rejects_guards_nested_too_deep() {
    let guards = |depth: usize| {
        parse(&format!(
            "context Test\n\nfn f(b: Bool): Int = {{\n{}1\n{}2\n}}\n",
            "if b {\n".repeat(depth),
            "}\n".repeat(depth)
        ))
    };

    assert!(guards(255).is_ok());

    let error = guards(300).expect_err("expected a parse error");

    // The 256th guard sits 256 levels inside the body, so its condition is
    // the first part nested deeper.
    assert_eq!(
        error.message,
        "this is nested more than 256 levels deep: move the inner part into a `let` or a function of its own"
    );
    assert_eq!((error.span.line, error.span.column), (3 + 256, 4));
}

#[test]
fn rejects_signs_nested_too_deep_at_the_sign_too_deep() {
    assert!(body_parses(&format!("{}x", "- ".repeat(256))));
    assert!(body_parses(&format!("{}true", "!".repeat(256))));

    let error = body_error(&format!("{}true", "!".repeat(300)));

    assert_too_deep(&error, 256);
}

#[test]
fn rejects_lists_nested_too_deep() {
    let error = body_error(&format!("{}x{}", "[".repeat(300), "]".repeat(300)));

    assert_too_deep(&error, 257);
}

#[test]
fn rejects_calls_nested_too_deep() {
    let error = body_error(&format!("{}x{}", "g(".repeat(300), ")".repeat(300)));

    assert_too_deep(&error, 2 * 257);
}

#[test]
fn reads_a_chain_of_256_operators() {
    assert!(body_parses(&vec!["x"; 257].join(" + ")));
    assert!(body_parses(&vec!["x"; 257].join(" * ")));
    assert!(body_parses(&vec!["x"; 257].join(" && ")));
}

#[test]
fn rejects_a_chain_of_257_operators_at_the_operator_too_deep() {
    let error = body_error(&vec!["x"; 258].join(" + "));

    assert_too_deep(&error, 256 * 4 + 2);
    assert_eq!(
        error.message,
        "this is nested more than 256 levels deep, since each `+` in a chain adds a level: split the chain into `let` lines"
    );
}

#[test]
fn rejects_a_long_chain_of_fields_and_calls() {
    let error = body_error(&format!("x{}", ".y".repeat(300)));

    assert_too_deep(&error, 1 + 256 * 2);

    let error = body_error(&format!("x{}", "()".repeat(300)));

    assert_too_deep(&error, 1 + 256 * 2);
}

#[test]
fn rejects_a_long_chain_of_or() {
    let error = body_error(&format!("x{}", " or x".repeat(300)));

    assert_too_deep(&error, 1 + 256 * 5 + 1);
}

#[test]
fn counts_a_chain_on_top_of_what_its_first_operand_nests() {
    let deep = format!("{}x{}", "(".repeat(200), ")".repeat(200));

    assert!(body_parses(&format!("{deep}{}", " + x".repeat(56))));

    let error = body_error(&format!("{deep}{}", " + x".repeat(100)));

    assert_too_deep(&error, deep.len() + 56 * 4 + 1);
}

#[test]
fn counts_a_chain_on_top_of_what_a_later_operand_nests() {
    let deep = |depth: usize| format!("{}x{}", "(".repeat(depth), ")".repeat(depth));

    assert!(body_parses(&format!("x + {}", deep(255))));

    let error = body_error(&format!("x + {}", deep(256)));

    assert_too_deep(&error, 2);
}

#[test]
fn rejects_types_nested_too_deep() {
    let parses = |depth: usize| {
        let ty = format!("{}Int{}", "List<".repeat(depth), ">".repeat(depth));
        parse(&format!("context Test\n\nfn f(x: {ty}): Int = 1\n"))
    };

    assert!(parses(256).is_ok());

    let error = parses(300).expect_err("expected a parse error");

    assert!(error.message.contains(TOO_DEEP), "{}", error.message);
    assert_eq!(error.span.column as usize, "fn f(x: ".len() + 1 + 257 * 5);
}

#[test]
fn rejects_patterns_nested_too_deep() {
    let parses = |depth: usize| {
        let pattern = format!("{}v{}", "Some(".repeat(depth), ")".repeat(depth));
        parse(&format!(
            "context Test\n\nfn f(x: Int): Int = match x {{\n{pattern} -> 1\n}}\n"
        ))
    };

    assert!(parses(255).is_ok());

    let error = parses(300).expect_err("expected a parse error");

    assert!(error.message.contains(TOO_DEEP), "{}", error.message);
    assert_eq!(error.span.line, 4);
}

#[test]
fn rejects_a_deep_file_without_running_out_of_stack() {
    let error = body_error(&format!("{}x{}", "(".repeat(100_000), ")".repeat(100_000)));
    assert!(error.message.contains(TOO_DEEP), "{}", error.message);

    let error = body_error(&vec!["x"; 100_000].join(" + "));
    assert!(error.message.contains(TOO_DEEP), "{}", error.message);
}
