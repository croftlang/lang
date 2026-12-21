//! Errors are ordinary structs and enums. A struct the program uses as an
//! error, by writing it as the error side of a `Result` or taking it into
//! an enum with `..`, is kept as an error from here on, and an enum written
//! as the error side of a `Result` is an enum of errors.

use std::collections::HashSet;

use croft_syntax::ast::*;

/// The names of the types a program uses as errors, found by how they're
/// written. A name is the last part of the path, `Overbooked` for
/// `fares.Overbooked`, so a struct of the same name in another module is
/// taken as one too.
#[derive(Debug, Default)]
pub(super) struct ErrorNames {
    /// Written as the error side of a `Result`: `E` in `Result<T, E>`.
    pub results: HashSet<String>,
    /// Taken into an enum with `..`: `Overbooked` in `enum E { ..Overbooked }`.
    pub spread: HashSet<String>,
}

impl ErrorNames {
    /// The names `files` use as errors.
    pub(super) fn of(files: &[File]) -> ErrorNames {
        let mut names = ErrorNames::default();

        for item in files.iter().flat_map(|f| &f.contexts).flat_map(|c| &c.items) {
            names.in_item(item);
        }

        names
    }

    /// Whether the struct `value` is an error: it's used as one, and it's
    /// a struct with fields of its own, with no type parameters or
    /// invariants. A single-value struct stays a struct.
    pub(super) fn is_error_struct(&self, value: &ValueDecl) -> bool {
        let name = &value.name.name;
        let used = self.results.contains(name) || self.spread.contains(name);

        used && !value.single && value.type_parameters.is_empty() && value.invariants.is_empty()
    }

    /// Whether the enum named `name` is written as the error side of a `Result`.
    pub(super) fn is_error_enum(&self, name: &str) -> bool {
        self.results.contains(name)
    }

    /// The names one declaration uses as errors.
    fn in_item(&mut self, item: &ContextItem) {
        match item {
            ContextItem::Export(_) | ContextItem::Import(_) => {}
            ContextItem::Value(value) => self.in_fields(&value.fields),
            ContextItem::Enum(enum_decl) => {
                for included in &enum_decl.includes {
                    self.spread.insert(included.last().name.clone());
                }

                for variant in &enum_decl.variants {
                    self.in_fields(&variant.fields);
                }
            }
            ContextItem::Const(constant) => {
                self.in_type(&constant.ty);
                self.in_expr(&constant.value);
            }
            ContextItem::Constraint(constraint) => {
                self.in_parameters(&constraint.parameters);
                self.in_expr(&constraint.body);
            }
            ContextItem::Signature(function) | ContextItem::Function(function) => {
                self.in_parameters(function.parameters.as_deref().unwrap_or(&[]));
                function.return_type.iter().for_each(|ty| self.in_type(ty));
                function.body.iter().for_each(|body| self.in_expr(body));
            }
            ContextItem::Channel(channel) => self.in_type(&channel.item),
        }
    }

    /// The types of `fields`.
    fn in_fields(&mut self, fields: &[Field]) {
        for field in fields {
            self.in_type(&field.ty);
        }
    }

    /// The types of `parameters`.
    fn in_parameters(&mut self, parameters: &[Parameter]) {
        for ty in parameters.iter().flat_map(|p| &p.types) {
            self.in_type(ty);
        }
    }

    /// The error side of each `Result` in `ty`, however deep.
    fn in_type(&mut self, ty: &TypeExpr) {
        if let ("Result", [_, error]) = (ty.path.text().as_str(), ty.arguments.as_slice()) {
            self.results.insert(error.path.last().name.clone());
        }

        for argument in &ty.arguments {
            self.in_type(argument);
        }
    }

    /// The types written on each `let` in `value`, however deep.
    fn in_expr(&mut self, value: &Expr) {
        if let ExprKind::Block(statements) = &value.kind {
            for statement in statements {
                if let Statement::Let { ty: Some(ty), .. } = statement {
                    self.in_type(ty);
                }
            }
        }

        for inner in value.children() {
            self.in_expr(inner);
        }
    }
}
