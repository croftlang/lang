//! Adapters: one port's operations, written for one target.

use croft_syntax::ast::{AdapterDecl, ConstraintUse, Expr, ExprKind, FunctionDecl, TypeExpr};

use super::body::children;
use super::constraints::ConstraintPlace;
use super::operations::Operation;
use super::{Checker, Scope};
use crate::symbols::SymbolKind;
use crate::types::Type;

/// What an adapter says when its constraints aren't its port's.
const KEEP: &str = "an adapter keeps its port's constraints, so leave them out or write the port's";

impl<'a> Checker<'a> {
    /// An adapter fills the port function its `@adapter(...)` names, with
    /// the same parameters and result.
    pub(super) fn check_adapter(&mut self, scope: &Scope<'a>, adapter: &AdapterDecl) {
        let kinds = [SymbolKind::Port];

        let Some(found) = self.expect_kind(scope, &adapter.port, &kinds, "a port") else {
            return;
        };

        let expected = self.operations_of(&found);
        let port = format!("port function `{}.{}`", found.context, found.name);
        let port_scope = self.scope_of(&found);

        for (index, operation) in adapter.operations.iter().enumerate() {
            let earlier = &adapter.operations[..index];

            if earlier.iter().any(|op| op.name.name == operation.name.name) {
                let message = format!(
                    "operation `{}` is declared more than once",
                    operation.name.name
                );

                self.error(message, operation.name.span);
                continue;
            }

            match expected.iter().find(|op| op.name == operation.name.name) {
                Some(expected) => {
                    let before = self.errors.len();

                    let ports = (&port_scope, port.as_str());
                    self.check_adapter_operation(scope, operation, expected, ports);

                    // An operation whose own types are wrong isn't checked again in its body.
                    let name = format!("{}.{}", adapter.name.name, operation.name.name);
                    self.note_faulty(scope.context, &name, before);
                }
                None => {
                    let message = format!(
                        "port `{}` has no operation `{}`",
                        found.name, operation.name.name
                    );

                    self.error(message, operation.name.span);
                }
            }
        }

        for expected in &expected {
            if !adapter
                .operations
                .iter()
                .any(|op| op.name.name == expected.name)
            {
                let message = format!(
                    "adapter `{}` doesn't provide `{}` from port `{}`",
                    adapter.name.name, expected.name, found.name
                );

                self.error(message, adapter.name.span);
            }
        }
    }

    /// An adapter takes as many parameters as the port function it fills,
    /// `expected`, and has a body. Each type it writes must be one its own
    /// module can name, and the same as the port's. Its constraints are
    /// left out, or are the port's, in any order. `port` is the port's
    /// scope and how messages name it.
    fn check_adapter_operation(
        &mut self,
        scope: &Scope<'a>,
        operation: &FunctionDecl,
        expected: &Operation<'a>,
        port: (&Scope<'a>, &str),
    ) {
        let (port_scope, port) = port;
        let name = &operation.name;
        let parameters = operation.parameters.as_deref().unwrap_or_default();
        let wanted = expected.parameters.len();
        let same_count = parameters.len() == wanted;

        if !same_count {
            let message = format!(
                "adapter `{}` takes {}, but {port} takes {}: give it the same parameters as \
                 the port",
                name.name,
                crate::naming::counted(parameters.len(), "parameter"),
                wanted
            );

            self.error(message, name.span);
        }

        if operation.body.is_none() {
            self.error(
                format!("`{}` needs a body in braces after its signature", name.name),
                name.span,
            );
        }

        // With a different count the places don't line up, so each
        // parameter's type is compared with the port's of the same name, if
        // any, and its constraints aren't compared at all.
        if !same_count {
            for parameter in parameters {
                let Some(written) = parameter.types.first() else {
                    continue;
                };

                let paired = (expected.parameters.iter())
                    .find(|(port_name, ..)| *port_name == parameter.name.name);

                let Some((_, wanted, _)) = paired else {
                    self.check_type(scope, written, false);
                    continue;
                };

                if let Some(found) = self.written_type(scope, written, wanted) {
                    let message = format!(
                        "`{}` is `{wanted}` in {port}, found `{found}`",
                        parameter.name.name
                    );

                    self.error(message, written.path.span());
                }
            }
        }

        let renamed: Vec<(String, String)> = (expected.parameters.iter().zip(parameters))
            .filter(|((port, _, _), own)| *port != own.name.name)
            .map(|((port, _, _), own)| (port.clone(), own.name.name.clone()))
            .collect();

        let names: Vec<&str> = parameters.iter().map(|p| p.name.name.as_str()).collect();
        let pairs = (parameters.iter().zip(&expected.parameters)).filter(|_| same_count);

        for (index, (parameter, (_, wanted, constraints))) in pairs.enumerate() {
            let written = parameter.types.first();

            if let Some(written) = written {
                if let Some(found) = self.written_type(scope, written, wanted) {
                    let message = format!(
                        "`{}` is `{wanted}` in {port}, found `{found}`",
                        parameter.name.name
                    );

                    self.error(message, written.path.span());
                    continue;
                }
            }

            let declared = Declared {
                ty: expected.parameter_types.get(index).copied().flatten(),
                constraints,
                fallback: wanted,
            };

            let own = Declared {
                ty: written,
                constraints: &parameter.constraints,
                fallback: wanted,
            };

            let text = |declared: &str, found: &str| {
                format!(
                    "`{}` is `{declared}` in {port}, found `{found}`: {KEEP}",
                    parameter.name.name
                )
            };

            let place = ConstraintPlace::Declaration;
            let what = format!("`{}`'s constraints", parameter.name.name);

            let check = KeptConstraints {
                port_scope,
                port,
                what: &what,
                place,
                at: parameter.name.span,
                renamed: &renamed,
            };

            self.check_kept_constraints(scope, &check, &declared, &own, &names, text);
        }

        let Some(written) = &operation.return_type else {
            return;
        };

        if let Some(found) = self.written_type(scope, written, &expected.result) {
            let message = format!(
                "`{}` gives back `{}` in {port}, found `{found}`",
                name.name, expected.result
            );

            self.error(message, written.path.span());
            return;
        }

        let declared = Declared {
            ty: expected.result_type,
            constraints: expected.result_constraints,
            fallback: &expected.result,
        };

        let own = Declared {
            ty: Some(written),
            constraints: &operation.return_constraints,
            fallback: &expected.result,
        };

        let text = |declared: &str, found: &str| {
            format!(
                "`{}` gives back `{declared}` in {port}, found `{found}`: {KEEP}",
                name.name
            )
        };

        let what = format!("`{}`'s result", name.name);

        let check = KeptConstraints {
            port_scope,
            port,
            what: &what,
            place: ConstraintPlace::Result,
            at: written.path.span(),
            renamed: &renamed,
        };

        self.check_kept_constraints(scope, &check, &declared, &own, &names, text);
    }

    /// Checks the constraints an adapter writes on a parameter or its
    /// result, `own`, against the port's, `declared`: each must be one its
    /// module can find, and together they must be the port's, unless the
    /// adapter leaves them all out. A name in them must mean what it means
    /// in the port. `text` words a mismatch from both as written.
    fn check_kept_constraints(
        &mut self,
        scope: &Scope<'a>,
        check: &KeptConstraints,
        declared: &Declared,
        own: &Declared,
        parameters: &[&str],
        text: impl Fn(&str, &str) -> String,
    ) {
        let inner = own.ty.is_some_and(has_inner_constraints);

        if own.constraints.is_empty() && !inner {
            return;
        }

        let before = self.errors.len();
        self.check_constraints(scope, own.constraints, own.ty, check.place);

        if self.errors.len() > before {
            return;
        }

        let mut constraint_names = Vec::new();
        let mut argument_names = Vec::new();

        let written = own
            .constraints
            .iter()
            .chain(own.ty.into_iter().flat_map(inner_constraints));

        for constraint in written {
            constraint_names.push(constraint.name.clone());

            for argument in &constraint.arguments {
                paths_in(argument, &mut argument_names);
            }
        }

        // A plain name the adapter can't see is reported as that, before
        // its constraints are compared with the port's.
        let unknown: Vec<_> = (argument_names.iter())
            .filter(|path| path.segments.len() == 1)
            .filter(|path| !parameters.contains(&path.text().as_str()))
            .filter(|path| self.find_path(scope, path).is_none())
            .map(|path| (path.text(), path.span()))
            .collect();

        for (name, span) in &unknown {
            self.error(format!("can't find `{name}` here"), *span);
        }

        if !unknown.is_empty() {
            return;
        }

        let renamed = check.renamed;
        let same_outer = keys(own.constraints, &[]) == keys(declared.constraints, renamed);
        let same_inner =
            !inner || own.ty.map(|ty| shape(ty, &[])) == declared.ty.map(|ty| shape(ty, renamed));

        if !same_outer || !same_inner {
            self.error(text(&declared.text(renamed), &own.text(&[])), check.at);
            return;
        }

        for path in constraint_names.into_iter().chain(argument_names) {
            let written = path.text();

            if parameters.contains(&written.as_str()) {
                continue;
            }

            let here = self.find_path(scope, &path);
            let there = self.find_path(check.port_scope, &path);

            // A name written in full the adapter can't find is reported
            // where its body is checked.
            let (Some(here), Some(there)) = (here, there) else {
                continue;
            };

            if here != there {
                let message = format!(
                    "`{written}` in {} is `{}.{}` here, but `{}.{}` in {}: use the port's",
                    check.what, here.context, here.name, there.context, there.name, check.port
                );

                self.error(message, path.span());
            }
        }
    }

    /// Checks a type an adapter operation writes, and gives it back when it
    /// isn't `wanted`. A type that can't be found is reported as that, not as
    /// a mismatch.
    fn written_type(
        &mut self,
        scope: &Scope<'a>,
        written: &TypeExpr,
        wanted: &Type,
    ) -> Option<Type> {
        let before = self.errors.len();
        self.check_type(scope, written, false);

        if self.errors.len() > before {
            return None;
        }

        let found = self.lower_type(scope, written);

        if found.is_unknown() || wanted.is_unknown() || found == *wanted {
            return None;
        }

        Some(found)
    }
}

/// A parameter's or result's type and constraints, as a port or an adapter
/// writes them. `fallback` is the type when none is written.
struct Declared<'d> {
    ty: Option<&'d TypeExpr>,
    constraints: &'d [ConstraintUse],
    fallback: &'d Type,
}

impl Declared<'_> {
    /// The type with its constraints, as written, `Int & Range(0, 5)`, each
    /// parameter they read under the name `renamed` gives it.
    fn text(&self, renamed: &[(String, String)]) -> String {
        let mut text = self
            .ty
            .map_or_else(|| self.fallback.to_string(), TypeExpr::text);

        for constraint in self.constraints {
            let mut constraint = constraint.clone();

            for argument in &mut constraint.arguments {
                rename(argument, renamed);
            }

            text.push_str(" & ");
            text.push_str(&constraint.text());
        }

        text
    }
}

/// Where the constraints `check_kept_constraints` checks are written.
struct KeptConstraints<'s, 'a> {
    port_scope: &'s Scope<'a>,
    port: &'s str,
    /// What holds them, for messages: `` `high`'s constraints ``.
    what: &'s str,
    place: ConstraintPlace,
    at: croft_syntax::Span,
    /// The adapter's name for each port parameter it names differently.
    renamed: &'s [(String, String)],
}

/// Each constraint as a key that's the same however its arguments were
/// named, in order, so two lists can be compared in any order. `renamed`
/// gives the adapter's name for each port parameter whose name differs.
fn keys(constraints: &[ConstraintUse], renamed: &[(String, String)]) -> Vec<String> {
    let mut keys: Vec<String> = constraints.iter().map(|c| key(c, renamed)).collect();
    keys.sort();

    keys
}

/// A constraint as its name and the text of its arguments, in order, each
/// parameter in them under the name `renamed` gives it.
fn key(constraint: &ConstraintUse, renamed: &[(String, String)]) -> String {
    let arguments: Vec<String> = (constraint.arguments.iter())
        .map(|argument| {
            let mut argument = argument.clone();
            rename(&mut argument, renamed);

            argument.text()
        })
        .collect();
    let each = if constraint.each { "each " } else { "" };

    format!("{each}{}({})", constraint.name.text(), arguments.join(", "))
}

/// Whether a type argument of `ty`, however deep, has constraints:
/// `List<String & Length(0, 8)>`.
fn has_inner_constraints(ty: &TypeExpr) -> bool {
    !inner_constraints(ty).is_empty()
}

/// The constraints on `ty`'s type arguments, however deep.
fn inner_constraints(ty: &TypeExpr) -> Vec<&ConstraintUse> {
    let mut found = Vec::new();

    for argument in &ty.arguments {
        found.extend(&argument.constraints);
        found.extend(inner_constraints(argument));
    }

    found
}

/// Gives each name in `value` that `renamed` lists its new name.
fn rename(value: &mut Expr, renamed: &[(String, String)]) {
    if let ExprKind::Name(name) = &mut value.kind {
        if let Some((_, new)) = renamed.iter().find(|(old, _)| old == name) {
            *name = new.clone();
        }
    }

    for child in value.children_mut() {
        rename(child, renamed);
    }
}

/// `ty` written out with each type argument's constraints in one order, so
/// two types compare the same whatever order those were written in.
fn shape(ty: &TypeExpr, renamed: &[(String, String)]) -> String {
    let arguments: Vec<String> = (ty.arguments.iter())
        .map(|argument| {
            let constraints = keys(&argument.constraints, renamed).join(" & ");
            format!("{} & {constraints}", shape(argument, renamed))
        })
        .collect();

    format!("{}<{}>", ty.path.text(), arguments.join(", "))
}

/// Adds each name `value` reads, written plainly or in full, to `paths`.
fn paths_in(value: &Expr, paths: &mut Vec<croft_syntax::ast::Path>) {
    if let Some(path) = value.as_path() {
        paths.push(path);
        return;
    }

    for child in children(value) {
        paths_in(child, paths);
    }
}
