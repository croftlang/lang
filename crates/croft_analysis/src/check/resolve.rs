//! Finding what a name refers to.
//!
//! A name is looked up in the current aggregate, then the context, then the
//! names the context imports with `import`. A name can also be written with its
//! context in front, `Dungeon.Room.EnemyDefeated` or `Std.Files.FileError`, if
//! that context exports it, if it's the context's own name, since a context
//! sees all its own names, or if it's a type argument the instance being
//! checked was made for, since those name the caller's types, which the
//! caller may keep to itself.

use crate::standard::{wrong_standard_context_message, CONSOLE_CONTEXT, STORAGE_CONTEXT};
use croft_syntax::ast::{Path, TypeExpr};

use crate::facts::{ContextName, Reference};

use super::Checker;
use crate::program::Context;
use crate::symbols::{split_name, SymbolKind};
pub(crate) use crate::types::Resolved;

/// Where a name is being looked up from.
#[derive(Clone, Copy)]
pub(crate) struct Scope<'a> {
    pub context: &'a Context,
    pub aggregate: Option<&'a str>,
    /// The service whose operation is being checked, whose other operations
    /// it names without the service in front.
    pub service: Option<&'a str>,
    /// The type arguments of the generic instance being checked, written out
    /// in full from the caller, or none outside an instance.
    pub arguments: &'a [TypeExpr],
    /// Where the generic instance being checked is in the program's
    /// instances, or none outside an instance.
    pub instance: Option<usize>,
}

impl<'a> Checker<'a> {
    /// The declaration `name` in `context`, if that context declares it.
    pub(super) fn lookup(&self, context: &str, name: &str) -> Option<Resolved> {
        let symbol = self.tables.get(context)?.get(name)?;
        let (context, name) = (context.to_string(), name.to_string());

        Some(Resolved {
            context,
            name,
            kind: symbol.kind,
        })
    }

    /// Whether `context` exports `name`. An exported service's operations
    /// are exported with it; calling one its service doesn't export is
    /// reported where it's called. Its named signatures are exported when
    /// the service's `export` lists them as well.
    pub(super) fn is_exported(&self, context: &str, name: &str) -> bool {
        let Some(found) = self.program.contexts.get(context) else {
            return false;
        };

        if found.exports.iter().any(|path| path.text() == name) {
            return true;
        }

        let Some((service, _)) = split_name(name) else {
            return false;
        };

        let Some(member) = self.lookup(context, name) else {
            return false;
        };

        let service_exported = found.exports.iter().any(|path| path.text() == service);

        // A named signature written in a service is seen outside its
        // context only when the service exports it too.
        match member.kind {
            SymbolKind::Operation => service_exported,
            SymbolKind::Signature => service_exported && found.exports_operation(name),
            _ => false,
        }
    }

    /// Finds what a path names, and notes it for editors. In `Room.Error`,
    /// `Room` is noted too, as the aggregate.
    pub(super) fn resolve(&self, scope: &Scope, path: &Path) -> Option<Resolved> {
        self.note_context(scope, path);

        let found = self.find_path(scope, path)?;
        let mut references = self.references.borrow_mut();

        for end in 1..path.segments.len() {
            let prefix = Path {
                segments: path.segments[..end].to_vec(),
            };

            if let Some(target) = self.find_path(scope, &prefix) {
                let segment = &path.segments[end - 1];

                references.push(Reference {
                    span: segment.span,
                    name: segment.name.clone(),
                    target,
                });
            }
        }

        let last = path.last();

        references.push(Reference {
            span: last.span,
            name: last.name.clone(),
            target: found.clone(),
        });

        Some(found)
    }

    /// Notes the context written in front of a path for editors, such as
    /// `Std.Files` in `Std.Files.FileError` or `Ledger` in
    /// `Ledger.Counter`, unless those parts name something in scope. The
    /// longest context name wins, as it does in `split_context`.
    pub(super) fn note_context(&self, scope: &Scope, path: &Path) {
        let names: Vec<&str> = (path.segments.iter())
            .map(|segment| segment.name.as_str())
            .collect();

        for end in (1..names.len()).rev() {
            let Some(context) = self.context_named(scope, &names[..end].join(".")) else {
                continue;
            };

            let front = Path {
                segments: path.segments[..end].to_vec(),
            };

            if self.find_path(scope, &front).is_some() {
                return;
            }

            self.contexts.borrow_mut().push(ContextName {
                span: path.segments[0].span,
                name: context,
            });

            return;
        }
    }

    /// Finds what a path names, without noting it for editors: in the
    /// aggregate, the context, its imports, the standard contexts that need no
    /// import, then a context written in front, which must export it unless
    /// it's the context's own or one of the instance's type arguments.
    pub(super) fn find_path(&self, scope: &Scope, path: &Path) -> Option<Resolved> {
        let text = path.text();
        let local = scope.context.name.name.as_str();

        if let Some(aggregate) = scope.aggregate {
            if let Some(found) = self.lookup(local, &format!("{aggregate}.{text}")) {
                return Some(found);
            }
        }

        if let Some(service) = scope.service {
            if let Some(found) = self.lookup(local, &format!("{service}.{text}")) {
                return Some(found);
            }
        }

        if let Some(found) = self.lookup(local, &text) {
            return Some(found);
        }

        for import in &scope.context.imports {
            if let Some(name) = import.names.iter().find(|name| name.local_name() == text) {
                return self.lookup(&import.from.text(), &name.path.text());
            }
        }

        // `Bookings.book(...)` with `Bookings` imported: an operation of an
        // imported service, or `Kernel.Handler`, one of its named signatures.
        if let [first, rest @ ..] = path.segments.as_slice() {
            let operation = rest.iter().map(|s| s.name.as_str()).collect::<Vec<_>>();
            let operation = (!operation.is_empty()).then(|| operation.join("."));

            for import in scope.context.imports.iter().filter(|_| operation.is_some()) {
                let Some(name) = (import.names.iter()).find(|name| name.local_name() == first.name)
                else {
                    continue;
                };

                let operation = operation.as_deref().unwrap_or_default();
                let full = format!("{}.{operation}", name.path.text());

                if let Some(found) = self.lookup(&import.from.text(), &full) {
                    if found.kind == SymbolKind::Operation {
                        return Some(found);
                    }

                    if found.kind == SymbolKind::Signature
                        && self.is_exported(&import.from.text(), &full)
                    {
                        return Some(found);
                    }
                }
            }
        }

        // `StorageError` and its errors, and `Console`, `Arguments`,
        // `Environment` and `Process`, need no import.
        for standard in [STORAGE_CONTEXT, CONSOLE_CONTEXT] {
            if self.is_exported(standard, &text) {
                return self.lookup(standard, &text);
            }
        }

        let (context, rest) = self.split_context(scope, path)?;

        // A context sees all its own names, so `Back.Secret` inside `Back`
        // needn't be exported.
        if context == local {
            return self.lookup(local, &rest);
        }

        if self.is_exported(&context, &rest) || names_argument(scope.arguments, &text) {
            return self.lookup(&context, &rest);
        }

        None
    }

    /// A path split into the context written in front and the name after it:
    /// `Dungeon` and `Room.Enemy` for `Dungeon.Room.Enemy`, and `Std.Files`
    /// and `FileError` for `Std.Files.FileError`, since a context's name can
    /// have dots in it. The longest context name wins. `None` when no part
    /// in front names a context.
    fn split_context(&self, scope: &Scope, path: &Path) -> Option<(String, String)> {
        let names: Vec<&str> = (path.segments.iter())
            .map(|segment| segment.name.as_str())
            .collect();

        for end in (1..names.len()).rev() {
            let context = self.context_named(scope, &names[..end].join("."));

            // Standard contexts built into the compiler, such as `Std.Text`,
            // have no names to find here.
            if let Some(context) = context.filter(|c| self.program.contexts.contains_key(c)) {
                return Some((context, names[end..].join(".")));
            }
        }

        None
    }

    /// The context `written` names, seen from `scope`: in a package's
    /// context, another context of the same package first, so `Rates`
    /// inside the package `money` is `Money.Rates`. Then any context, or a
    /// standard one. `None` when it names none.
    fn context_named(&self, scope: &Scope, written: &str) -> Option<String> {
        let own = (scope.context.package())
            .map(|prefix| format!("{prefix}.{written}"))
            .filter(|full| self.program.contexts.contains_key(full));

        if own.is_some() {
            return own;
        }

        let known = self.program.contexts.contains_key(written)
            || crate::standard::standard_names(written).is_some();

        known.then(|| written.to_string())
    }

    /// Why `text` names nothing when it starts with `Std.` but no standard
    /// context, such as `Std.Tiem.Date`, suggesting the one it meant.
    pub(super) fn wrong_context_message(&self, text: &str) -> Option<String> {
        wrong_standard_context_message(text, |context| self.program.contexts.contains_key(context))
    }

    /// Resolves a name that must be one of `kinds`, reporting it otherwise.
    pub(super) fn expect_kind(
        &mut self,
        scope: &Scope,
        path: &Path,
        kinds: &[SymbolKind],
        expected: &str,
    ) -> Option<Resolved> {
        let text = path.text();

        match self.resolve(scope, path) {
            None => {
                let message = (self.outside_message(scope, path))
                    .or_else(|| self.wrong_context_message(&text))
                    .unwrap_or_else(|| crate::standard::not_found_message(expected, &text));

                self.error(message, path.span());
                None
            }
            Some(found) if !kinds.contains(&found.kind) => {
                let actual = found.kind.describe();

                self.error(
                    format!("expected {expected}, but `{text}` is {actual}"),
                    path.span(),
                );

                None
            }
            Some(found) => Some(found),
        }
    }
}

/// Whether `text` is one of `arguments`, or a type argument inside one, such
/// as `Shop.Secret` in `List<Shop.Secret>`.
fn names_argument(arguments: &[TypeExpr], text: &str) -> bool {
    (arguments.iter())
        .any(|argument| argument.path.text() == text || names_argument(&argument.arguments, text))
}
