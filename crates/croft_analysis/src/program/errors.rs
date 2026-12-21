//! Errors are ordinary structs and enums. A struct the program uses as an
//! error, by writing it as the error side of a `Result`, taking it into an
//! enum with `..`, failing with it (`Err(...)`, or after `or`) is kept as
//! an error from here on, and an enum written as the error side of a
//! `Result` is an enum of errors.

use std::collections::HashSet;

use croft_syntax::ast::*;

/// The names of the types a program uses as errors, found by how they're
/// written. A name is the last part of the path, `Overbooked` for
/// `fares.Overbooked`, so a struct of the same name in another module is
/// taken as one too.
#[derive(Debug, Default)]
pub(super) struct ErrorNames {
    /// Written as the error side of a `Result`, `E` in `Result<T, E>`, or
    /// failed with: `Err(E { ... })`, `or E`.
    pub results: HashSet<String>,
    /// Taken into an enum with `..`: `Overbooked` in `enum E { ..Overbooked }`.
    pub spread: HashSet<String>,
    /// Each generic struct with a type parameter it uses as the error side
    /// of a `Result`, and that parameter's place: `Held` and 0 for
    /// `struct Held<E> { held: Result<Int, E> }`, so `Held<Beds>` uses `Beds`
    /// as an error.
    generic_errors: Vec<(String, usize)>,
}

impl ErrorNames {
    /// The names `files` use as errors. A name imported under another,
    /// `import { Unreadable as unreadable }`, counts as the name declared.
    pub(super) fn of(files: &[File]) -> ErrorNames {
        let mut names = ErrorNames::default();

        for item in files
            .iter()
            .flat_map(|f| &f.contexts)
            .flat_map(|c| &c.items)
        {
            if let ContextItem::Value(value) = item {
                names.note_generic_errors(value);
            }
        }

        for item in files
            .iter()
            .flat_map(|f| &f.contexts)
            .flat_map(|c| &c.items)
        {
            names.in_item(item);
        }

        for item in files
            .iter()
            .flat_map(|f| &f.contexts)
            .flat_map(|c| &c.items)
        {
            let ContextItem::Import(import) = item else {
                continue;
            };

            for imported in &import.names {
                let Some(alias) = &imported.alias else {
                    continue;
                };

                let declared = imported.path.last().name.clone();

                if names.results.contains(&alias.name) {
                    names.results.insert(declared.clone());
                }

                if names.spread.contains(&alias.name) {
                    names.spread.insert(declared);
                }
            }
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
            ContextItem::Value(value) => {
                self.in_fields(&value.fields);

                for invariant in &value.invariants {
                    invariant
                        .error
                        .iter()
                        .for_each(|error| self.failed_with(error));
                }
            }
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

    /// The types of `fields`, and the errors their constraints fail with.
    fn in_fields(&mut self, fields: &[Field]) {
        for field in fields {
            self.in_type(&field.ty);
            self.in_constraints(&field.constraints);
        }
    }

    /// The types of `parameters`, and the errors their constraints fail with.
    fn in_parameters(&mut self, parameters: &[Parameter]) {
        for parameter in parameters {
            parameter.types.iter().for_each(|ty| self.in_type(ty));
            self.in_constraints(&parameter.constraints);
        }
    }

    /// The errors `constraints` fail with after `or`.
    fn in_constraints(&mut self, constraints: &[ConstraintUse]) {
        for error in constraints.iter().filter_map(|c| c.error.as_ref()) {
            self.failed_with(error);
        }
    }

    /// The type of `error`, a value something fails with: `Overbooked` in
    /// `Overbooked { requested }`, `Overbooked` or `fares.Overbooked`.
    fn failed_with(&mut self, error: &Expr) {
        let path = match &error.kind {
            ExprKind::Record(path, _) => Some(path.clone()),
            _ => error.as_path(),
        };

        if let Some(path) = path {
            self.results.insert(path.last().name.clone());
        }
    }

    /// Notes each type parameter of the generic struct `value` that it uses
    /// as the error side of a `Result`.
    fn note_generic_errors(&mut self, value: &ValueDecl) {
        let mut inner = ErrorNames::default();
        inner.in_fields(&value.fields);

        for (index, parameter) in value.type_parameters.iter().enumerate() {
            if inner.results.contains(&parameter.name) {
                self.generic_errors.push((value.name.name.clone(), index));
            }
        }
    }

    /// The error side of each `Result` in `ty`, however deep, and the type
    /// arguments a generic struct uses as errors.
    fn in_type(&mut self, ty: &TypeExpr) {
        let name = ty.path.text();

        if let ("Result", [_, error]) = (name.as_str(), ty.arguments.as_slice()) {
            self.results.insert(error.path.last().name.clone());
        }

        let last = &ty.path.last().name;

        for (generic, index) in &self.generic_errors {
            if let (true, Some(argument)) = (generic == last, ty.arguments.get(*index)) {
                self.results.insert(argument.path.last().name.clone());
            }
        }

        for argument in &ty.arguments {
            self.in_type(argument);
        }
    }

    /// The types written on each `let` in `value`, however deep, and what
    /// it fails with: `Err(...)` and the error after `or`.
    fn in_expr(&mut self, value: &Expr) {
        match &value.kind {
            ExprKind::Block(statements) => {
                for statement in statements {
                    if let Statement::Let {
                        ty, constraints, ..
                    } = statement
                    {
                        ty.iter().for_each(|ty| self.in_type(ty));
                        self.in_constraints(constraints);
                    }
                }
            }
            ExprKind::Call(callee, arguments)
                if callee.as_path().is_some_and(|p| p.text() == "Err") =>
            {
                arguments.iter().for_each(|a| self.failed_with(&a.value));
            }
            ExprKind::OrElse(_, error) => self.failed_with(error),
            _ => {}
        }

        for inner in value.children() {
            self.in_expr(inner);
        }
    }
}
