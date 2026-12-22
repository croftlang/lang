//! Functions, service operations, named signatures and constraints.

use super::channel::snake_case;
use super::{ParseResult, Parser};
use crate::ast::{
    ConstraintDecl, Decorator, Expr, ExprKind, FunctionDecl, FunctionKind, Statement, TypeExpr,
};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

/// What an old contract block, the braces between a signature and `=`, gets.
const CONTRACT_REMOVED: &str = "contract blocks were removed from Croft: put each rule on the \
     parameter it checks with `&`, where it can read the parameters before it, as in \
     `high: Int & AtLeast(low)`, and write the body in braces with no `=`";

impl Parser {
    /// Anything with a signature: a name, parameters, a return type with
    /// constraints and a body in braces. Only the name is required. `owner` says what it belongs to, for the message about the
    /// old `private`.
    pub(super) fn parse_function(&mut self, owner: Owner) -> ParseResult<FunctionDecl> {
        self.reject_private(owner)?;
        self.parse_signature(owner, FunctionKind::Function)
    }

    /// `signature Handler(request: Request): Response`: a named signature,
    /// written as a `fn` line with `signature` in place of `fn` and no body.
    pub(super) fn parse_named_signature(&mut self, owner: Owner) -> ParseResult<FunctionDecl> {
        let signature = self.parse_signature(owner, FunctionKind::Signature)?;
        self.check_named_signature(signature)
    }

    /// `private` in front of a function or an operation. It once kept a service's operation to its own service,
    /// which its `export` now decides, so it gets an error saying so.
    pub(super) fn reject_private(&self, owner: Owner) -> ParseResult<()> {
        let function = matches!(self.peek_nth(1).kind, TokenKind::Keyword(Keyword::Fn));

        if !self.check_word("private") || !function {
            return Ok(());
        }

        let name = match &self.peek_nth(2).kind {
            TokenKind::Identifier(name) => name.clone(),
            _ => "it".to_string(),
        };

        Err(Diagnostic::new(owner.private_message(&name), self.span()))
    }

    /// A function, port function or named signature, which starts with
    /// `fn`, or with `signature` when `kind` is a named signature. `owner`
    /// decides what the old `fn private name` form is told.
    fn parse_signature(&mut self, owner: Owner, kind: FunctionKind) -> ParseResult<FunctionDecl> {
        let doc = self.doc();
        let word = if kind == FunctionKind::Signature {
            self.expect_word("signature")?;
            "signature"
        } else {
            self.expect_keyword(Keyword::Fn)?;
            self.reject_private_after_fn(kind, owner)?;
            "fn"
        };

        let name = self.expect_identifier()?;
        let type_parameters = self.parse_type_parameters()?;

        let parameters = if self.check(&TokenKind::LeftParen) {
            Some(self.parse_parameters()?)
        } else {
            None
        };

        let (mut return_type, mut return_constraints) = (None, Vec::new());

        if self.eat(&TokenKind::Colon) {
            return_type = Some(self.parse_type()?);
            // The `{` after the result's constraints starts the body, so an
            // error named there with `or` can't take braces.
            return_constraints = self.with_records(false, Self::parse_constraints)?;
        }

        let has_parameters = parameters.as_ref().is_some_and(|all| !all.is_empty());
        let has_brackets = parameters.is_some();

        let signature = || {
            let mut text = format!("{word} {}", name.name);

            if has_parameters {
                text.push_str("(...)");
            } else if has_brackets {
                text.push_str("()");
            }

            if let Some(ty) = &return_type {
                text.push_str(&format!(": {}", ty.text()));
            }

            for constraint in &return_constraints {
                text.push_str(&format!(" & {}", constraint.text()));
            }

            text
        };

        if self.check(&TokenKind::Equal) && kind == FunctionKind::Signature {
            let message = format!(
                "a named signature is a type, so it has no body: end `{}` after its result \
                 type, and write a function that fits it to give one",
                name.name
            );

            return Err(Diagnostic::new(message, self.span()));
        }

        if self.check(&TokenKind::Equal) {
            return Err(self.body_after_equals(&signature()));
        }

        let body = if self.check(&TokenKind::LeftBrace) {
            Some(only_value(self.parse_block()?))
        } else {
            None
        };

        if body.is_some() && self.check(&TokenKind::Equal) {
            return Err(Diagnostic::new(CONTRACT_REMOVED, self.span()));
        }

        Ok(FunctionDecl {
            doc,
            kind,
            name,
            type_parameters,
            parameters,
            return_type,
            return_constraints,
            calls: Vec::new(),
            body,
            decorators: Vec::new(),
        })
    }

    /// `signature Handler(request: Request): Response`. A named signature
    /// is only a type, so it has no body, and it can't be generic yet.
    fn check_named_signature(&mut self, signature: FunctionDecl) -> ParseResult<FunctionDecl> {
        if !signature.type_parameters.is_empty() {
            let message = format!(
                "named signature `{}` can't have type parameters yet: write one for each type it's used with",
                signature.name.name
            );

            return Err(Diagnostic::new(message, signature.name.span));
        }

        if signature.parameters.is_none() {
            let message = format!(
                "a named signature lists its parameters, even when it has none: `signature {}()`",
                signature.name.name
            );

            return Err(Diagnostic::new(message, signature.name.span));
        }

        if let Some(body) = &signature.body {
            let message = format!(
                "a named signature is a type, so it has no body: take the braces off `{}`, and write a function that fits it to give one",
                signature.name.name
            );

            return Err(Diagnostic::new(message, body.span));
        }

        Ok(signature)
    }

    /// The error for a body written after `=`, as Croft once had it: a
    /// body now goes in braces straight after the signature, as in
    /// `fn fare(...): Pence { ... }`.
    fn body_after_equals(&self, signature: &str) -> Diagnostic {
        let message = format!(
            "a body goes in braces straight after the signature, with no `=`: `{signature} {{ ... }}`"
        );

        Diagnostic::new(message, self.span())
    }

    /// `private` was once also written after `fn`, `fn private describe(...)`,
    /// so that form gets the same error as `private fn`. `fn private(...)` is
    /// still a function called `private`: only a name after it is the old form.
    fn reject_private_after_fn(&self, kind: FunctionKind, owner: Owner) -> ParseResult<()> {
        let old_form = kind == FunctionKind::Function
            && self.check_word("private")
            && matches!(self.peek_nth(1).kind, TokenKind::Identifier(_));

        let (true, TokenKind::Identifier(name)) = (old_form, &self.peek_nth(1).kind) else {
            return Ok(());
        };

        Err(Diagnostic::new(owner.private_message(name), self.span()))
    }

    /// `@constraint fn AtLeast(value: Int, low: Int): Bool { value >= low }`:
    /// a function the checker calls on a value whose type names it after
    /// `&`, as in `high: Int & AtLeast(low)`, which is also a plain pure
    /// function any body may call. The value it checks is its first
    /// parameter, it gives back a `Bool`, and its body is pure, so `@export`
    /// is the only other decorator it may have.
    pub(super) fn parse_constraint_function(
        &mut self,
        module: &str,
        decorators: &[Decorator],
    ) -> ParseResult<ConstraintDecl> {
        let function = self.parse_function(Owner::Context(module))?;
        let name = &function.name.name;
        let parameters = function.parameters.clone().unwrap_or_default();

        let written: Vec<String> = (parameters.iter())
            .map(|parameter| {
                let types: Vec<String> = parameter.types.iter().map(TypeExpr::text).collect();
                let mut text = format!("{}: {}", parameter.name.name, types.join(" or "));

                for constraint in &parameter.constraints {
                    text.push_str(&format!(" & {}", constraint.text()));
                }

                text
            })
            .collect();

        let written = written.join(", ");
        let form =
            format!("`fn {name}({written}): Bool {{ ... }}` with `@constraint` on the line above");

        for decorator in decorators {
            let reason = match decorator.name.name.as_str() {
                "export" | "constraint" => continue,
                "io" => "the compiler runs a constraint to check the values it already knows, \
                         so its body must be pure"
                    .to_string(),
                "port" => "a port function has no body, and a constraint needs one to check \
                           its value"
                    .to_string(),
                "adapter" => "an adapter gives a port function its body on one target, and a \
                              constraint checks its value the same way on every target"
                    .to_string(),
                "task" => "a task runs beside the program and gives back nothing, and a \
                           constraint gives back a `Bool`"
                    .to_string(),
                _ => {
                    let names: Vec<&str> = (parameters.iter())
                        .map(|parameter| parameter.name.name.as_str())
                        .collect();

                    format!(
                        "C outside the program can only call a plain function, so write one \
                         that calls it, such as `fn {}({written}): Bool {{ {name}({}) }}`",
                        snake_case(name),
                        names.join(", ")
                    )
                }
            };

            let message = format!(
                "`@{}` can't go on constraint function `{name}`: {reason}",
                decorator.name.name
            );

            return Err(Diagnostic::new(message, decorator.name.span));
        }

        if !function.type_parameters.is_empty() {
            let message = format!(
                "constraint function `{name}` can't have type parameters: write one for each \
                 type it checks"
            );

            return Err(Diagnostic::new(message, function.name.span));
        }

        if parameters.is_empty() {
            let message = format!(
                "constraint function `{name}` takes the value it checks as its first \
                 parameter, as in `fn {name}(value: Int): Bool {{ ... }}` with `@constraint` above it"
            );

            return Err(Diagnostic::new(message, function.name.span));
        }

        let result = function.return_type.as_ref().map(|ty| {
            let mut text = ty.text();

            for constraint in &function.return_constraints {
                text.push_str(&format!(" & {}", constraint.text()));
            }

            (text, ty.path.span())
        });

        match result {
            Some((text, _)) if text == "Bool" => {}
            Some((text, span)) => {
                let message = format!(
                    "constraint function `{name}` gives back `{text}`, but a constraint gives \
                     back a `Bool`, which is true when the value keeps the rule: write {form}"
                );

                return Err(Diagnostic::new(message, span));
            }
            None => {
                let message = format!(
                    "constraint function `{name}` must say it gives back a `Bool`, which is \
                     true when the value keeps the rule: write {form}"
                );

                return Err(Diagnostic::new(message, function.name.span));
            }
        }

        let Some(body) = function.body else {
            let message = format!(
                "constraint function `{name}` needs a body in braces that checks its value: \
                 write {form}"
            );

            return Err(Diagnostic::new(message, function.name.span));
        };

        Ok(ConstraintDecl {
            doc: function.doc,
            name: function.name,
            parameters,
            body,
        })
    }
}

/// What a function or operation belongs to, which decides what
/// the old `private` in front of it is told.
#[derive(Clone, Copy)]
pub(super) enum Owner<'a> {
    /// A function of the module with this name.
    Context(&'a str),
}

impl Owner<'_> {
    /// The error for `private` written on `name`, saying what to do now.
    fn private_message(self, name: &str) -> String {
        let (owner, what) = match self {
            Owner::Context("") => {
                return format!(
                    "`private` is gone: the root module's functions are private unless \
                     `@export` is written above them, so drop `private` from `{name}`"
                );
            }
            Owner::Context(context) => (context, "functions"),
        };

        format!(
            "`private` is gone: `{owner}`'s {what} are private unless `@export` is written \
             above them, so drop `private` from `{name}`"
        )
    }
}

/// A body's one value, when its braces hold nothing else: `{ a + b }` is
/// read as `a + b`, as `= a + b` was before bodies took braces, so
/// everything after sees one expression, as it did. A guard stays in its
/// block, since on its own it would be the body's whole value.
fn only_value(body: Expr) -> Expr {
    let ExprKind::Block(statements) = &body.kind else {
        return body;
    };

    let single = matches!(
        statements.as_slice(),
        [Statement::Expr(value)] if !matches!(value.kind, ExprKind::If(..))
    );

    if !single {
        return body;
    }

    let ExprKind::Block(mut statements) = body.kind else {
        unreachable!("checked above");
    };

    match statements.pop() {
        Some(Statement::Expr(value)) => value,
        _ => unreachable!("checked above"),
    }
}
