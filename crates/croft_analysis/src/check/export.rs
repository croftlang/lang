//! What a context exports, and what it imports from others.

use croft_syntax::ast::{ImportedName, Path, TypeExpr};
use croft_syntax::Span;

use super::{Checker, Context, Scope};
use crate::standard::{
    standard_context_named, standard_contexts_of, standard_names, SHARED_FUNCTIONS,
};
use crate::types::Resolved;

impl<'a> Checker<'a> {
    /// A context can only export names it declares itself.
    pub(super) fn check_exports(&mut self, context: &'a Context) {
        let name = &context.name.name;
        let mut seen: Vec<String> = Vec::new();

        for path in &context.exports {
            let text = path.text();

            // A service or adapter written in parts may have `@export` on
            // more than one of them.
            if seen.contains(&text) {
                continue;
            }

            seen.push(text.clone());

            let Some(target) = self.lookup(name, &text) else {
                let message = format!(
                    "can't export `{}`: module `{name}` doesn't declare it",
                    path.text()
                );

                self.error(message, path.span());
                continue;
            };

            // Editors show and go to what each exported name is, as for an import.
            let last = path.last();

            self.references.get_mut().push(crate::facts::Reference {
                span: last.span,
                name: last.name.clone(),
                target,
            });
        }
    }

    /// An exported function, port function or named signature can only
    /// take and give back types other modules can use too: each type its
    /// own module declares in its signature must be exported as well, as
    /// Rust won't let a private type into a public function's signature.
    pub(super) fn check_exported_signatures(&mut self, context: &Context) {
        let scope = Scope {
            context,
            arguments: &[],
            instance: None,
        };

        let functions = (context.functions.iter()).map(|function| ("function", function));
        let ports = (context.ports.iter())
            .flat_map(|port| port.operations.iter().map(|op| ("port function", op)));
        let signatures = (context.signatures.iter()).map(|signature| ("signature", signature));

        for (kind, function) in functions.chain(ports).chain(signatures) {
            let name = &function.name.name;

            if !self.is_exported(&context.name.name, name) {
                continue;
            }

            let mut reported: Vec<String> = Vec::new();

            for parameter in function.parameters.iter().flatten() {
                for written in &parameter.types {
                    let place = format!("takes `{{}}` in `{}`", parameter.name.name);
                    self.check_exported_type(&scope, written, (kind, name), &place, &mut reported);
                }
            }

            if let Some(written) = &function.return_type {
                let place = "gives back `{}`";
                self.check_exported_type(&scope, written, (kind, name), place, &mut reported);
            }
        }
    }

    /// Reports each type in `written`, its arguments included, that its own
    /// module declares and doesn't export, once per function. `place` says
    /// how the function uses it, with `{}` where the type's name goes.
    fn check_exported_type(
        &mut self,
        scope: &Scope,
        written: &TypeExpr,
        (kind, function): (&str, &str),
        place: &str,
        reported: &mut Vec<String>,
    ) {
        for argument in &written.arguments {
            self.check_exported_type(scope, argument, (kind, function), place, reported);
        }

        let Some(found) = self.find_path(scope, &written.path) else {
            return;
        };

        let own = found.context == scope.context.name.name;

        if !own || !found.kind.is_type() || self.is_exported(&found.context, &found.name) {
            return;
        }

        if reported.contains(&found.name) {
            return;
        }

        reported.push(found.name.clone());

        let type_name = written.path.text();
        let uses = place.replace("{}", &type_name);

        let message = format!(
            "exported {kind} `{function}` {uses}, which isn't exported: put `@export` above \
             `{type_name}` too, so the modules that use `{function}` can use it"
        );

        self.error(message, written.path.span());
    }

    /// `import { ... } from X` imports only what context `X` exports, or what
    /// a standard context such as `std.text` provides.
    pub(super) fn check_imports(&mut self, context: &Context) {
        for import in &context.imports {
            let names: Vec<&ImportedName> = import.names.iter().collect();
            self.check_import(context, &import.from, &names);
        }

        self.check_shared_imports(context);
    }

    /// Names brought in from `from`, by `import` or by `calls { ... } from`: each
    /// must be exported there, or provided by the standard context.
    pub(super) fn check_import(&mut self, context: &Context, from: &Path, names: &[&ImportedName]) {
        let span = from.span();
        let from = from.text();

        self.check_aliases(context, &from, names);

        if let Some(provided) = standard_names(&from) {
            let standard = standard_context_named(&from);
            let written = self.program.contexts.contains_key(&from);

            for name in names {
                let text = name.path.text();

                // A standard module can also have names written in Croft,
                // such as `AtLeast` in `std.numbers`.
                if written && !provided.contains(&text.as_str()) {
                    self.check_exported_names(&from, &[*name]);
                    continue;
                }

                if !provided.contains(&text.as_str()) {
                    let message = format!("`{from}` doesn't provide `{text}`");
                    self.error(message, name.path.span());
                    continue;
                }

                // Editors describe each name as the standard context gives it.
                self.facts.builtins.push(crate::facts::BuiltinName {
                    span: name.path.last().span,
                    name: text,
                    from: standard,
                });
            }

            return;
        }

        if from == context.name.name {
            self.error(format!("module `{from}` can't import from itself"), span);
            return;
        }

        if !self.program.contexts.contains_key(&from) {
            let message = (self.wrong_context_message(&from))
                .unwrap_or_else(|| format!("can't find a module named `{from}`"));

            self.error(message, span);
            return;
        }

        self.check_exported_names(&from, names);
    }

    /// Each of `names` is exported by the module `from`, which the program
    /// has, and is noted for editors as naming what it declares.
    fn check_exported_names(&mut self, from: &str, names: &[&ImportedName]) {
        for name in names {
            let path = &name.path;
            let text = path.text();

            match self.lookup(from, &text) {
                Some(target) if self.is_exported(from, &text) => {
                    let last = path.last();

                    // The alias in `X as y` shows and goes to `X` too.
                    if let Some(alias) = &name.alias {
                        self.references.get_mut().push(crate::facts::Reference {
                            span: alias.span,
                            name: alias.name.clone(),
                            target: target.clone(),
                        });
                    }

                    self.references.get_mut().push(crate::facts::Reference {
                        span: last.span,
                        name: last.name.clone(),
                        target,
                    });
                }
                _ => {
                    let message = format!("module `{from}` doesn't export `{text}`");
                    self.error(message, path.span());
                }
            }
        }
    }

    /// A name after `as` replaces the declared one, so it can't be one the
    /// context already has. A built-in name's alias is written back as the
    /// name before checking (`standard_aliases`).
    fn check_aliases(&mut self, context: &Context, from: &str, names: &[&ImportedName]) {
        let scope = Scope {
            context,
            arguments: &[],
            instance: None,
        };

        for name in names {
            if name.alias.is_none() {
                continue;
            }

            let target = self.lookup(from, &name.path.text());
            self.check_alias(&scope, name, target.as_ref());
        }
    }

    /// Reports an alias that already names something other than `target` here.
    pub(super) fn check_alias(
        &mut self,
        scope: &Scope,
        name: &ImportedName,
        target: Option<&Resolved>,
    ) {
        let Some(alias) = &name.alias else {
            return;
        };

        let alias_path = Path {
            segments: vec![alias.clone()],
        };

        let taken = self
            .find_path(scope, &alias_path)
            .is_some_and(|found| Some(&found) != target);

        if taken {
            let message = format!(
                "`{}` already names something here, so `{}` can't be called that",
                alias.name,
                name.path.text()
            );

            self.error(message, alias.span);
        }
    }

    /// Whether `context` may use the built-in `name`: either it needs no
    /// import, or the context imports it from a standard context that
    /// provides it. Reports the import it needs when it may not.
    pub(super) fn check_standard(&mut self, context: &Context, name: &str, span: Span) -> bool {
        let Some(standard) = standard_contexts_of(name).next() else {
            return true;
        };

        if imported_standard(context, name).is_some() {
            return true;
        }

        self.report_missing_import(standard, name, span);

        false
    }

    /// Whether `context` imports the built-in `name` from `standard`, the one
    /// standard context whose `name` fits where it is used, such as
    /// `std.encoding` for `to_hex` on `Bytes`. Reports the import it needs
    /// when it doesn't.
    pub(super) fn check_standard_from(
        &mut self,
        context: &Context,
        standard: &str,
        name: &str,
        span: Span,
    ) -> bool {
        if imports(context, standard, name) {
            return true;
        }

        self.report_missing_import(standard, name, span);

        false
    }

    /// Reports that the function `name`, which more than one standard
    /// context provides, needs importing from `standard`, or from any of
    /// them when it isn't known which.
    pub(super) fn report_missing_shared_import(
        &mut self,
        name: &str,
        standard: Option<&str>,
        span: Span,
    ) {
        if let Some(standard) = standard {
            self.report_missing_import(standard, name, span);
            return;
        }

        let imports: Vec<String> = standard_contexts_of(name)
            .map(|standard| format!("`import {{ {name} }} from {standard}`"))
            .collect();

        let message = format!("`{name}` needs {}", imports.join(" or "));
        self.error(message, span);
    }

    /// A function two standard contexts provide, such as `from_hex`, means
    /// what the context imports, so it can't be imported from both.
    fn check_shared_imports(&mut self, context: &Context) {
        for name in SHARED_FUNCTIONS {
            let imported: Vec<(&Path, &ImportedName)> = (context.imports.iter())
                .filter(|import| {
                    standard_names(&import.from.text()).is_some_and(|names| names.contains(&name))
                })
                .flat_map(|import| {
                    (import.names.iter())
                        .filter(|n| n.path.text() == name)
                        .map(move |n| (&import.from, n))
                })
                .collect();

            let Some((first, _)) = imported.first() else {
                continue;
            };

            let first = first.text();
            let other = imported.iter().find(|(from, _)| from.text() != first);

            let Some((second, again)) = other else {
                continue;
            };

            let second = second.text();

            let message = format!(
                "`{name}` can't come from both `{first}` and `{second}`: \
                 they mean different things, so import it from one"
            );

            self.error(message, again.path.span());
        }
    }

    /// Reports that `name` needs importing from `standard`.
    fn report_missing_import(&mut self, standard: &str, name: &str, span: Span) {
        let message = format!("`{name}` needs `import {{ {name} }} from {standard}`");
        self.error(message, span);
    }
}

/// The standard context `context` imports the built-in `name` from, if it
/// imports it from one that provides it.
pub(super) fn imported_standard(context: &Context, name: &str) -> Option<&'static str> {
    standard_contexts_of(name).find(|standard| imports(context, standard, name))
}

/// Whether `context` has `import { name } from standard`.
fn imports(context: &Context, standard: &str, name: &str) -> bool {
    context.imports.iter().any(|import| {
        import.from.text() == standard && import.names.iter().any(|n| n.path.text() == name)
    })
}
