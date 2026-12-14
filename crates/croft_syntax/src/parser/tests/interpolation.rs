//! Strings with values put in them.

use super::{function_body, parse_error};
use crate::ast::{Expr, ExprKind, InterpolatedPart};

/// The value of `fn test(): String = <value>`.
fn value(source: &str) -> Expr {
    function_body(&format!("fn test(): String = {source}"))
}

/// The parts of the string `source`, each text as written in quotes and
/// each value as `Expr::text` prints it, in braces.
fn parts(source: &str) -> Vec<String> {
    let ExprKind::Interpolated(parts) = value(source).kind else {
        panic!("expected an interpolated string in {source}");
    };

    (parts.iter())
        .map(|part| match part {
            InterpolatedPart::Text(text) => format!("{text:?}"),
            InterpolatedPart::Value(value, None) => format!("{{{}}}", value.text()),
            InterpolatedPart::Value(value, Some(codes)) => {
                format!("{{{}:{}}}", value.text(), codes.text)
            }
        })
        .collect()
}

#[test]
fn reads_any_expression_between_braces() {
    assert_eq!(
        parts(r#""Hi {user.name}, {count + 1} {mark(40)} {Point { x: 1 }.x}""#),
        vec![
            "\"Hi \"",
            "{user.name}",
            "\", \"",
            "{count + 1}",
            "\" \"",
            "{mark(40)}",
            "\" \"",
            "{Point { x: 1 }.x}",
        ]
    );
}

#[test]
fn reads_format_codes_after_a_value() {
    assert_eq!(
        parts(r#""{energy:.9} {f(a: 1):>8} {Point { x: 1 }.x:03} {[1: 2].length():x}""#),
        vec![
            "{energy:.9}",
            "\" \"",
            "{f(a: 1):>8}",
            "\" \"",
            "{Point { x: 1 }.x:03}",
            "\" \"",
            "{[1: 2].length():x}",
        ]
    );
}

#[test]
fn quotes_format_codes_as_written() {
    assert_eq!(
        value(r#""at {n:*^9} and {m}""#).text(),
        r#""at {n:*^9} and {m}""#
    );
}

#[test]
fn reads_a_string_with_braces_inside_a_value() {
    assert_eq!(
        parts(r#""a {f("b {c} }")} d""#),
        vec!["\"a \"", "{f(\"b {c} }\")}", "\" d\""]
    );
}

#[test]
fn keeps_a_string_without_values_a_plain_string() {
    assert_eq!(
        value(r#""a \{b} }""#).kind,
        ExprKind::String("a {b} }".into())
    );
    assert_eq!(
        value("\"two\n  lines\"").kind,
        ExprKind::String("two\n  lines".into())
    );
}

#[test]
fn reads_a_string_across_lines() {
    assert_eq!(
        parts("\"first {a}\n  second {b}\n\""),
        vec!["\"first \"", "{a}", "\"\\n  second \"", "{b}", "\"\\n\""]
    );
}

#[test]
fn quotes_a_string_with_values_as_written() {
    assert_eq!(
        value(r#""a\{ {n + 1} \"q\"""#).text(),
        r#""a\{ {n + 1} \"q\"""#
    );
}

#[test]
fn puts_a_value_where_it_was_written() {
    let ExprKind::Interpolated(parts) = value("\"ab {name}\"").kind else {
        panic!("expected an interpolated string");
    };

    let InterpolatedPart::Value(name, _) = &parts[1] else {
        panic!("expected a value");
    };

    // `fn test(): String = ` starts the line, so `name` is at column 26.
    assert_eq!((name.span.line, name.span.column), (2, 26));
}

#[test]
fn names_the_close_of_a_value_that_ends_early() {
    let source = "context Test {\nfn test(): String = \"a {n +}\"\n}";
    assert_eq!(parse_error(source), "expected an expression, found `}`");

    let source = "context Test {\nfn test(): String = \"a {n m}\"\n}";
    assert_eq!(parse_error(source), "expected `}`, found `m`");
}
