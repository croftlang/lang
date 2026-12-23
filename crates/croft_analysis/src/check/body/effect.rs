//! Calling native code.

use croft_syntax::ast::{Argument, ExprKind, Identifier};
use croft_syntax::Span;

use super::{BodyChecker, BodyKind};
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// `native zx_cls()`: C code, only from an adapter. Its type is the one
    /// expected where it is used, such as the port operation's return type.
    pub(super) fn native(
        &mut self,
        function: &Identifier,
        arguments: &[Argument],
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        if !matches!(self.kind, BodyKind::Adapter) {
            self.error(
                format!(
                    "only an adapter can call native code such as `{}`",
                    function.name
                ),
                span,
            );
        }

        for argument in arguments {
            self.expr(&argument.value, None);
        }

        self.native_once(function);

        if let Some(wrapped @ (Type::Result(..) | Type::Option(_))) = expected {
            let message = wrapped_result(function, arguments, wrapped);
            self.error(message, span);
        }

        expected.cloned().unwrap_or(Type::Unknown)
    }

    /// Notes that this context's package calls the native function, and
    /// reports it when another package, or the program, already calls one
    /// of that name: each defines it in its own C, so the C would hold two.
    fn native_once(&mut self, function: &Identifier) {
        let package = self.scope.context.package().map(str::to_string);

        let Some(first) = self.checker.natives.get(&function.name) else {
            self.checker.natives.insert(function.name.clone(), package);
            return;
        };

        if *first == package {
            return;
        }

        let other = match first {
            Some(prefix) => format!("the package imported as `{prefix}`"),
            None => "the program".to_string(),
        };

        let message = format!(
            "`{}` is already a native function of {other}, and the C can't have two functions with one name: give one of them another name",
            function.name
        );

        self.error(message, function.span);
    }
}

/// The error for a `native` call whose value is to be a `Result` or an
/// `Option`, `wrapped`: C gives back a plain value, and the adapter makes
/// the `Result` or `Option` from it. It shows the lines to write, in the
/// call's own names.
fn wrapped_result(function: &Identifier, arguments: &[Argument], wrapped: &Type) -> String {
    let written: Vec<String> = (arguments.iter())
        .map(|argument| match &argument.value.kind {
            ExprKind::Name(name) => name.clone(),
            _ => "...".to_string(),
        })
        .collect();

    let call = format!("native {}({})", function.name, written.join(", "));

    let (kind, inner, made) = match wrapped {
        Type::Result(value, _) => ("Result", &**value, "Ok"),
        Type::Option(value) => ("Option", &**value, "Some"),
        _ => return String::new(),
    };

    let lines = match inner {
        Type::Unit => format!("`{call}` followed by `{made}(Unit)`"),
        inner => format!("`let value: {inner} = {call}` followed by `{made}(value)`"),
    };

    format!(
        "`native {}` can't give back `{wrapped}`: C gives back a plain value, and the adapter's body makes the `{kind}` from it, such as {lines}",
        function.name
    )
}
