//! What a context exports, and what it imports from others.

use croft_syntax::ast::{ImportedName, Path};
use croft_syntax::Span;

use super::leaks::repository_reason;
use super::{Checker, Context, Scope};
use crate::standard::{
    standard_context_named, standard_contexts_of, standard_names, SHARED_FUNCTIONS,
};
use crate::symbols::{split_name, SymbolKind};
use crate::types::Resolved;

impl<'a> Checker<'a> {
    /// A context can only export names it declares itself, and never lets
    /// an aggregate out, by name or through what it exports.
    pub(super) fn check_exports(&mut self, context: &'a Context) {
        let name = &context.name.name;
        let mut seen: Vec<String> = Vec::new();

        for path in &context.exports {
            let text = path.text();

            if seen.contains(&text) {
                let message = format!("`{text}` is already in `{name}`'s `export`");
                self.error(message, path.span());
                continue;
            }

            seen.push(text.clone());

            if let Some(aggregate) = self.owning_aggregate(name, &text) {
                let message = format!(
                    "can't export `{text}`: {}; export {} instead, and for its errors an enum that does `include {aggregate}.Error`",
                    kept_reason(&text, &aggregate),
                    self.identity_phrase(name, &aggregate),
                );

                self.error(message, path.span());
                continue;
            }

            let Some(target) = self.lookup(name, &text) else {
                let message = format!(
                    "cannot export `{}`: context `{name}` does not declare it",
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

            self.check_export_leaks(context, path);
        }
    }

    /// `import { ... } from X` imports only what context `X` exports, or what
    /// a standard context such as `Std.Text` provides.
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

            for name in names {
                let text = name.path.text();

                if !provided.contains(&text.as_str()) {
                    let message = format!("`{from}` does not provide `{text}`");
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
            self.error(format!("context `{from}` cannot import from itself"), span);
            return;
        }

        if !self.program.contexts.contains_key(&from) {
            let message = (self.wrong_context_message(&from))
                .unwrap_or_else(|| format!("cannot find a context named `{from}`"));

            self.error(message, span);
            return;
        }

        for name in names {
            let path = &name.path;
            let text = path.text();

            if let Some(aggregate) = self.owning_aggregate(&from, &text) {
                let message = format!(
                    "can't import `{text}` from `{from}`: {}",
                    self.aggregate_hint(&from, &text, &aggregate)
                );

                self.error(message, path.span());
                continue;
            }

            let found = self.lookup(&from, &text);

            if let Some(aggregate) = found.as_ref().and_then(|f| self.kept_aggregate(f)) {
                let message = format!(
                    "can't import `{text}` from `{from}`: {}; have `{from}` export a service that uses it instead",
                    repository_reason(&aggregate)
                );

                self.error(message, path.span());
                continue;
            }

            match found {
                Some(target) if self.is_exported(&from, &text) => {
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
                    let message = format!("context `{from}` does not export `{text}`");
                    self.error(message, path.span());
                }
            }
        }
    }

    /// The aggregate `name` in `context` is, or belongs to: an entity, error,
    /// command or factory of it, or its errors as a whole. None for anything
    /// else, and for the aggregate's events, which other contexts may hear.
    pub(super) fn owning_aggregate(&self, context: &str, name: &str) -> Option<String> {
        let found = self.lookup(context, name)?;

        if found.kind == SymbolKind::Aggregate {
            return Some(found.name);
        }

        if found.kind == SymbolKind::Event {
            return None;
        }

        let (owner, _) = split_name(name)?;
        let owner = self.lookup(context, owner)?;

        (owner.kind == SymbolKind::Aggregate).then_some(owner.name)
    }

    /// The aggregate of another context that `path` names, written from
    /// `scope`, as the context, the name there and the aggregate. It is named
    /// through an import of the aggregate, with the context in front as
    /// `Ward.Bed.Error`, or as `Bed.Error` when only one other context
    /// declares a `Bed` aggregate.
    pub(super) fn foreign_aggregate(
        &self,
        scope: &Scope,
        path: &Path,
    ) -> Option<(String, String, String)> {
        let local = scope.context.name.name.as_str();
        let (first, rest) = path.segments.split_first()?;
        let rest: Vec<&str> = rest.iter().map(|segment| segment.name.as_str()).collect();
        let rest = rest.join(".");

        let imported = (scope.context.imports.iter()).find_map(|import| {
            let name = (import.names.iter()).find(|name| name.local_name() == first.name)?;
            Some((import.from.text(), name.path.text()))
        });

        if let Some((from, name)) = imported {
            let full = if rest.is_empty() {
                name
            } else {
                format!("{name}.{rest}")
            };

            let aggregate = self.owning_aggregate(&from, &full)?;
            return Some((from, full, aggregate));
        }

        if first.name != local && self.program.contexts.contains_key(&first.name) {
            let aggregate = self.owning_aggregate(&first.name, &rest)?;
            return Some((first.name.clone(), rest, aggregate));
        }

        let text = path.text();

        let mut found: Vec<(String, String, String)> = (self.program.contexts.keys())
            .filter(|context| context.as_str() != local)
            .filter_map(|context| {
                let aggregate = self.owning_aggregate(context, &text)?;
                Some((context.clone(), text.clone(), aggregate))
            })
            .collect();

        match found.len() {
            1 => found.pop(),
            _ => None,
        }
    }

    /// The message for `path`, written in `scope`, when it names an aggregate
    /// of another context or a part of one; None when it doesn't.
    pub(super) fn outside_message(&self, scope: &Scope, path: &Path) -> Option<String> {
        let (context, name, aggregate) = self.foreign_aggregate(scope, path)?;

        Some(format!(
            "can't use `{}` outside context `{context}`: {}",
            path.text(),
            self.aggregate_hint(&context, &name, &aggregate)
        ))
    }

    /// Why `name`, the aggregate `aggregate` of `context` or a part of it,
    /// can't be used elsewhere, and what to use instead.
    pub(super) fn aggregate_hint(&self, context: &str, name: &str, aggregate: &str) -> String {
        format!(
            "{}; use {} instead, and for its errors have `{context}` export an enum that does `include {aggregate}.Error`",
            kept_reason(name, aggregate),
            self.identity_phrase(context, aggregate),
        )
    }

    /// The identity of `aggregate` in `context`, such as "its identity
    /// `BedId`", or just "its identity" when it declares none.
    pub(super) fn identity_phrase(&self, context: &str, aggregate: &str) -> String {
        let identity = (self.program.contexts.get(context)).and_then(|context| {
            (context.identities.iter()).find(|identity| identity.owner.text() == aggregate)
        });

        match identity {
            Some(identity) => format!("its identity `{}`", identity.name.name),
            None => "its identity".to_string(),
        }
    }

    /// A name after `as` replaces the declared one, so it can't be one the
    /// context already has. A built-in method or function keeps its own name,
    /// since it is called as written.
    fn check_aliases(&mut self, context: &Context, from: &str, names: &[&ImportedName]) {
        let scope = Scope {
            context,
            aggregate: None,
            service: None,
            arguments: &[],
            instance: None,
        };

        for name in names {
            let Some(alias) = &name.alias else {
                continue;
            };

            let text = name.path.text();
            let target = self.lookup(from, &text);

            let built_in = standard_contexts_of(&text).any(|standard| standard == from);

            if built_in && target.is_none() {
                let message = format!("`{text}` is built in, so it can't be renamed");
                self.error(message, alias.span);
                continue;
            }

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
    /// `Std.Encoding` for `to_hex` on `Bytes`. Reports the import it needs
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

/// Why `name` stays inside its context: it is the aggregate `aggregate`, or
/// belongs to it.
fn kept_reason(name: &str, aggregate: &str) -> String {
    if name == aggregate {
        return "an aggregate stays inside its own context".to_string();
    }

    format!("it belongs to aggregate `{aggregate}`, which stays inside its own context")
}
