//! Parser tests, and the helpers they share.

mod commas;
mod declarations;
mod decorators;
mod expressions;
mod fixtures;
mod interpolation;
mod nesting;

use crate::ast::{ContextDecl, ContextItem, Expr, File, Statement};
use crate::span::SourceId;

/// Parses `source`, panicking with the error if it fails.
fn parse_ok(source: &str) -> File {
    match super::parse(source, SourceId(0)) {
        Ok(file) => file,
        Err(error) => panic!(
            "{}:{}: {}",
            error.span.line, error.span.column, error.message
        ),
    }
}

/// The message of the error `source` fails to parse with.
fn parse_error(source: &str) -> String {
    super::parse(source, SourceId(0))
        .expect_err("expected a parse error")
        .message
}

/// The one context in `file`.
fn only_context(file: &File) -> &ContextDecl {
    match file.contexts.as_slice() {
        [context] => context,
        other => panic!("expected one context, found {other:?}"),
    }
}

/// The body of the only function in `module test`, as a block.
fn function_block(source: &str) -> Expr {
    let file = parse_ok(&format!("module test\n{source}\n"));

    match &only_context(&file).items[..] {
        [ContextItem::Function(function)] => function.body.clone().expect("a body"),
        other => panic!("expected one function, found {other:?}"),
    }
}

/// The body of the only function in `module test`: the one expression in
/// its braces, or the whole block when it holds more.
fn function_body(source: &str) -> Expr {
    let body = function_block(source);

    match &body.kind {
        crate::ast::ExprKind::Block(statements) => match statements.as_slice() {
            [Statement::Expr(value)] => value.clone(),
            _ => body,
        },
        _ => body,
    }
}

/// The statements of `fn test() { ... }`. A body holding one value is read
/// as that value, so it's given back as one statement.
fn statements(body: &str) -> Vec<Statement> {
    let read = function_block(&format!("fn test() {{\n{body}\n}}"));

    match read.kind {
        crate::ast::ExprKind::Block(statements) => statements,
        _ => vec![Statement::Expr(read)],
    }
}
