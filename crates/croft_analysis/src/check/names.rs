//! Naming conventions: types and constraint functions in PascalCase, other
//! functions and fields in snake_case and constants in UPPER_SNAKE_CASE.

use croft_syntax::ast::{Field, Identifier, RecordDecl};

use super::types::is_builtin_type;
use super::{Checker, Context};
use crate::naming::{is_pascal_case, is_snake_case, is_upper_snake_case};

/// A naming convention a name must follow.
#[derive(Clone, Copy)]
enum Case {
    Pascal,
    Snake,
    UpperSnake,
}

impl<'a> Checker<'a> {
    /// Reports `name` when it is not in `case`. `what` says what it names.
    fn expect_case(&mut self, name: &Identifier, case: Case, what: &str) {
        // An instance, such as `first<Int>`, is named after its template,
        // which was checked as written.
        if name.name.contains('<') {
            return;
        }

        let (matches, written) = match case {
            Case::Pascal => (is_pascal_case(&name.name), "PascalCase"),
            Case::Snake => (is_snake_case(&name.name), "snake_case"),
            Case::UpperSnake => (is_upper_snake_case(&name.name), "UPPER_SNAKE_CASE"),
        };

        if !matches {
            self.error(
                format!("{what} `{}` should be written in {written}", name.name),
                name.span,
            );
        }
    }

    /// Field names are in snake_case.
    fn expect_fields_case(&mut self, fields: &[Field]) {
        for field in fields {
            self.expect_case(&field.name, Case::Snake, "field");
        }
    }

    /// Error and variant names are in PascalCase, and their fields in snake_case.
    fn expect_records_case(&mut self, records: &[RecordDecl], what: &str) {
        for record in records {
            self.expect_case(&record.name, Case::Pascal, what);
            self.expect_fields_case(&record.fields);
        }
    }

    /// `Int`, `List` and the other built-in types cannot be declared again.
    fn check_builtin_names(&mut self, context: &Context) {
        let table = &self.tables[&context.name.name];

        let clashes: Vec<_> = table
            .symbols
            .iter()
            .filter(|(name, _)| is_builtin_type(name))
            .map(|(name, symbol)| (name.clone(), symbol.span))
            .collect();

        for (name, span) in clashes {
            self.error(
                format!("`{name}` is a built-in type and can't be declared again"),
                span,
            );
        }
    }

    /// Every name a context declares is in the case its kind uses.
    pub(super) fn check_names(&mut self, context: &Context) {
        self.check_builtin_names(context);

        for value in &context.values {
            self.expect_case(&value.name, Case::Pascal, "struct");
            self.expect_fields_case(&value.fields);
        }

        for enum_decl in &context.enums {
            let kind = if enum_decl.error { "error" } else { "enum" };
            self.expect_case(&enum_decl.name, Case::Pascal, kind);
            self.expect_records_case(&enum_decl.variants, "variant");
        }

        self.expect_records_case(&context.errors, "error");

        for constant in &context.consts {
            match constant.mutable {
                true => self.expect_case(&constant.name, Case::Snake, "`let mut`"),
                false => self.expect_case(&constant.name, Case::UpperSnake, "constant"),
            }
        }

        for channel in &context.channels {
            self.expect_case(&channel.name, Case::Snake, "channel");
        }

        // A constraint function is named like a type, since it's written in
        // types beside the built-in `Range` and `Length`.
        for constraint in &context.constraints {
            if !is_pascal_case(&constraint.name.name) {
                let message = format!(
                    "constraint function `{}` should be written in PascalCase, since it's used \
                     in types beside `Range` and `Length`",
                    constraint.name.name
                );

                self.error(message, constraint.name.span);
            }
        }

        let functions = (context.functions.iter())
            .chain(context.ports.iter().flat_map(|port| &port.operations))
            .map(|function| &function.name)
            .chain(context.adapters.iter().map(|adapter| &adapter.name));

        for name in functions {
            self.expect_case(name, Case::Snake, "function");
        }
    }
}
