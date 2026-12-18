//! Checking `croft.toml` against the program: what each target runs, and an
//! adapter for every port each target needs.

use crate::standard::{CONSOLE_CONTEXT, FILE_STORAGE, STORAGE_CONTEXT};
use std::collections::{BTreeSet, HashSet};

use croft_syntax::ast::Identifier;
use croft_syntax::Span;

use super::storage_key::keys_can_meet;
use super::{Checker, Resolved, Scope};
use crate::manifest::{to_path, Manifest, TargetConfig};
use crate::symbols::SymbolKind;

impl<'a> Checker<'a> {
    /// Each target in `croft.toml` has something to run, and an adapter for
    /// every port the services call.
    pub(super) fn check_manifest(&mut self, manifest: &Manifest) {
        let needed = self.ports_used_by_services();
        let mut clashes = HashSet::new();

        for target in &manifest.targets {
            match &target.main {
                Some(main) => self.check_main(main),
                None if self.program.domains.is_empty() => {
                    let message = format!("target `{}` has nothing to run: declare a `domain`, or name a service's operation with `main`", target.name.name);
                    self.error(message, target.name.span);
                }
                None => {}
            }

            self.check_target(manifest, target, &needed);
            self.check_storage_keys(target, &mut clashes);
        }

        self.check_adapter_files(manifest);
    }

    /// Each `[adapter.<name>]` table names an adapter of the program's own.
    /// A package's adapters have their tables in the package's croft.toml.
    fn check_adapter_files(&mut self, manifest: &Manifest) {
        for table in &manifest.adapters {
            let declared = (self.program.contexts.values())
                .filter(|context| !context.is_standard && context.package().is_none())
                .flat_map(|context| &context.adapters)
                .any(|adapter| adapter.name.name == table.name.name);

            if !declared {
                let message = format!(
                    "croft.toml has `[adapter.{}]`, but the program declares no adapter called `{}`",
                    table.name.name, table.name.name
                );

                self.error(message, table.name.span);
            }
        }
    }

    /// A target's `main` names a service's operation, which runs instead of
    /// the domain, so it takes no parameters. It's where the program starts,
    /// not a caller, so it may name one its service doesn't export.
    fn check_main(&mut self, main: &Identifier) {
        if let Some(service) = self.find_quietly(main, SymbolKind::Service) {
            let example = self.first_operation(&service).unwrap_or("run");

            let message = format!(
                "`main` names an operation, such as `{}.{example}`, not the service `{}`",
                main.name, main.name
            );

            self.error(message, main.span);
            return;
        }

        let path = to_path(main);
        let Some(operation) = self.find_anywhere(&path, SymbolKind::Operation, "an operation")
        else {
            return;
        };

        let context = &self.program.contexts[&operation.context];

        let Some(decl) = (context.functions.iter()).find(|f| f.name.name == operation.name) else {
            return;
        };

        if decl.parameters.as_ref().is_some_and(|p| !p.is_empty()) {
            self.error(
                format!("the main operation `{}` must take no parameters", main.name),
                main.span,
            );
        }
    }

    /// The name of the first operation `service` declares, for messages.
    fn first_operation(&self, service: &Resolved) -> Option<&'a str> {
        let context = self.program.contexts.get(&service.context)?;

        (context.services.iter())
            .filter(|part| part.name.name == service.name)
            .flat_map(|part| &part.operations)
            .map(|operation| operation.name.name.as_str())
            .next()
    }

    /// Each adapter a target binds is for the port it is bound to, no port is
    /// bound twice, and every port in `needed` has an adapter.
    fn check_target(
        &mut self,
        manifest: &Manifest,
        target: &TargetConfig,
        needed: &BTreeSet<(String, String)>,
    ) {
        let mut bound = BTreeSet::new();

        for (port_name, adapter_name) in &target.adapters {
            if let Some(repository) = self.find_quietly(port_name, SymbolKind::Repository) {
                self.check_storage(manifest, target, &repository, adapter_name);
                continue;
            }

            let Some(port) = self.find_anywhere(&to_path(port_name), SymbolKind::Port, "a port")
            else {
                continue;
            };

            if port.context == CONSOLE_CONTEXT {
                let message = format!("`{}` is built in, so it needs no adapter", port_name.name);
                self.error(message, port_name.span);
                continue;
            }

            if !bound.insert((port.context.clone(), port.name.clone())) {
                let message = format!(
                    "port `{}` already has an adapter on target `{}`",
                    port.name, target.name.name
                );

                self.error(message, port_name.span);
            }

            let Some(adapter) =
                self.find_anywhere(&to_path(adapter_name), SymbolKind::Adapter, "an adapter")
            else {
                continue;
            };

            let context = &self.program.contexts[&adapter.context];

            let decl = context
                .adapters
                .iter()
                .find(|a| a.name.name == adapter.name)
                .expect("a resolved adapter");

            let scope = Scope {
                context,
                aggregate: None,
                service: None,
                arguments: &[],
                instance: None,
            };

            if self.resolve(&scope, &decl.port).as_ref() != Some(&port) {
                let message = format!(
                    "adapter `{}` is for port `{}`, not `{}`",
                    adapter.name,
                    decl.port.text(),
                    port.name
                );

                self.error(message, adapter_name.span);
            }

            let package = context.package().map(str::to_string);
            self.check_machine(manifest, target, &adapter.name, package, adapter_name);
        }

        // A repository the target doesn't bind is kept in `MemoryStorage`.
        for repository in self.all_of(SymbolKind::Repository) {
            let named = (target.adapters.iter()).any(|(port, _)| {
                self.find_quietly(port, SymbolKind::Repository).as_ref() == Some(&repository)
            });

            if !named {
                self.check_storage_shapes(target, &repository, target.name.span);
            }
        }

        let supplied = |(context, _): &&(String, String)| context != CONSOLE_CONTEXT;

        for (_, port) in needed.difference(&bound).filter(supplied) {
            let message = format!(
                "target `{}` has no adapter for port `{port}`",
                target.name.name
            );

            self.error(message, target.name.span);
        }
    }

    /// An adapter whose `[adapter.<name>]` table has C for some machines
    /// only builds on a target that says which machine it's for, with
    /// `machine`, and only for one of those machines. `package` is the
    /// prefix of the package that declares the adapter, whose croft.toml
    /// has its table, or `None` for the program's own.
    fn check_machine(
        &mut self,
        manifest: &Manifest,
        target: &TargetConfig,
        adapter: &str,
        package: Option<String>,
        written: &Identifier,
    ) {
        let tables = match &package {
            None => &manifest.adapters,
            Some(prefix) => {
                match (manifest.package_adapters.iter()).find(|p| &p.prefix == prefix) {
                    Some(found) => &found.adapters,
                    None => return,
                }
            }
        };

        let Some(table) = tables.iter().find(|table| table.name.name == adapter) else {
            return;
        };

        if table.machines.is_empty() {
            return;
        }

        let machines: Vec<String> = (table.machines.iter())
            .map(|machine| format!("`{}`", machine.name.name))
            .collect();

        let listed = and_list(&machines);
        let target_name = &target.name.name;

        // A machine whose name is in the target's, as `spectrum` is in
        // `spectrum_48k`, is likely the one it's for.
        let suggested = (table.machines.iter())
            .find(|machine| target_name.contains(&machine.name.name))
            .unwrap_or(&table.machines[0]);
        let suggested = &suggested.name.name;

        let message = match &target.machine {
            None => format!(
                "`{adapter}` has C for the machines {listed}, but target `{target_name}` doesn't say which machine it's for: add one under `[target.{target_name}]`, such as `machine = \"{suggested}\"`"
            ),
            Some(machine) if table.machine(&machine.name).is_none() => format!(
                "`{adapter}` has C for the machines {listed}, but target `{target_name}` is for the machine `{}`: set its `machine` to one of those, or bind another adapter",
                machine.name
            ),
            Some(_) => return,
        };

        self.error(message, written.span);
    }

    /// A repository is bound to an adapter for `Storage`, such as
    /// `MemoryStorage` or one of the program's own, or to an adapter written
    /// for the repository itself. `FileStorage` saves through whatever
    /// adapter the target binds to `Files`.
    fn check_storage(
        &mut self,
        manifest: &Manifest,
        target: &TargetConfig,
        repository: &Resolved,
        name: &Identifier,
    ) {
        let Some(adapter) = self.find_anywhere(&to_path(name), SymbolKind::Adapter, "an adapter")
        else {
            return;
        };

        let context = &self.program.contexts[&adapter.context];
        let package = context.package().map(str::to_string);

        self.check_machine(manifest, target, &adapter.name, package, name);

        let Some(decl) = context
            .adapters
            .iter()
            .find(|a| a.name.name == adapter.name)
        else {
            return;
        };

        let scope = Scope {
            context,
            aggregate: None,
            service: None,
            arguments: &[],
            instance: None,
        };

        let port = self.resolve(&scope, &decl.port);

        let is_storage = port
            .as_ref()
            .is_some_and(|p| p.context == STORAGE_CONTEXT && p.name == "Storage");

        if !is_storage && port.as_ref() != Some(repository) {
            let message = format!(
                "`{}` isn't an adapter for `Storage` or for `{}`, so it can't keep its aggregates",
                adapter.name, repository.name
            );

            self.error(message, name.span);
            return;
        }

        if is_storage {
            self.check_storage_shapes(target, repository, name.span);
        }

        let saves_in_files = adapter.context == STORAGE_CONTEXT && adapter.name == FILE_STORAGE;
        let binds_files = target.adapters.iter().any(|(port, _)| port.name == "Files");

        if saves_in_files && !binds_files {
            let message = format!(
                "`FileStorage` saves through `Files`, so target `{}` needs an adapter for `Files`, such as `Files = \"StdioFiles\"`",
                target.name.name
            );

            self.error(message, name.span);
        }
    }

    /// `Storage` provides only finds, saves and removes, so a repository
    /// with any other operation needs an adapter written for it.
    fn check_storage_shapes(
        &mut self,
        target: &TargetConfig,
        repository: &Resolved,
        span: croft_syntax::Span,
    ) {
        let Some(aggregate) = self.repository_aggregate(repository) else {
            return;
        };

        for operation in self.operations_of(repository) {
            if self.storage_shape(&aggregate, &operation).is_none() {
                let message = format!(
                    "`Storage` can't provide `{}.{}`, so target `{}` needs an adapter written for `{}`",
                    repository.name, operation.name, target.name.name, repository.name
                );

                self.error(message, span);
            }
        }
    }

    /// No two repositories a target keeps through the same adapter for
    /// `Storage` can save under the same key, or each would overwrite the
    /// other's aggregates. Keys stay as they are, so saves made before still
    /// load, and one of the two has to be renamed instead. Each pair in
    /// `clashes` is reported once, at the later of the two, on the first
    /// target it clashes on.
    fn check_storage_keys(
        &mut self,
        target: &TargetConfig,
        clashes: &mut HashSet<(Resolved, Resolved)>,
    ) {
        let mut kept: Vec<(Resolved, Resolved, String, Span)> = Vec::new();

        for repository in self.all_of(SymbolKind::Repository) {
            let Some(storage) = self.storage_of(target, &repository) else {
                continue;
            };

            let Some(span) = self.repository_span(&repository) else {
                continue;
            };

            let prefix = self.storage_key_prefix(&repository);
            kept.push((repository, storage, prefix, span));
        }

        kept.sort_by_key(|(_, _, _, span)| (span.source.0, span.line, span.column));

        for (index, (later, storage, prefix, span)) in kept.iter().enumerate() {
            for (earlier, earlier_storage, earlier_prefix, _) in &kept[..index] {
                if earlier_storage != storage || !keys_can_meet(earlier_prefix, prefix) {
                    continue;
                }

                if !clashes.insert((earlier.clone(), later.clone())) {
                    continue;
                }

                let shorter = if earlier_prefix.len() <= prefix.len() {
                    earlier_prefix
                } else {
                    prefix
                };

                let message = format!(
                    "`{}` and `{}` both keep their aggregates under keys that start `{shorter}` on target `{}`, so each would overwrite the other's: rename one so their first {} letters differ",
                    earlier.name,
                    later.name,
                    target.name.name,
                    shorter.chars().count()
                );

                self.error(message, *span);
            }
        }
    }

    /// The adapter for `Storage` a target keeps a repository's aggregates
    /// through: the one it binds, or `MemoryStorage` when it binds none.
    /// `None` for an adapter written for the repository itself, which keeps
    /// them its own way, or one that doesn't resolve.
    fn storage_of(&self, target: &TargetConfig, repository: &Resolved) -> Option<Resolved> {
        let bound = (target.adapters.iter()).find(|(port, _)| {
            self.find_quietly(port, SymbolKind::Repository).as_ref() == Some(repository)
        });

        let Some((_, name)) = bound else {
            return self.lookup(STORAGE_CONTEXT, "MemoryStorage");
        };

        let adapter = self.find_quietly(name, SymbolKind::Adapter)?;
        let context = &self.program.contexts[&adapter.context];
        let decl = (context.adapters.iter()).find(|a| a.name.name == adapter.name)?;

        let scope = Scope {
            context,
            aggregate: None,
            service: None,
            arguments: &[],
            instance: None,
        };

        let port = self.find_path(&scope, &decl.port)?;

        (port.context == STORAGE_CONTEXT && port.name == "Storage").then_some(adapter)
    }

    /// Where a repository's name is declared.
    fn repository_span(&self, repository: &Resolved) -> Option<Span> {
        let context = self.program.contexts.get(&repository.context)?;

        (context.repositories.iter())
            .find(|r| r.name.name == repository.name)
            .map(|r| r.name.span)
    }

    /// A declaration of `kind` from any context, without reporting it when there is none.
    fn find_quietly(&self, name: &Identifier, kind: SymbolKind) -> Option<Resolved> {
        let path = to_path(name);

        self.tables
            .keys()
            .filter_map(|context| self.lookup(context, &path.text()))
            .find(|r| r.kind == kind)
    }
}

/// `items` joined for a message: `a`, `a and b`, or `a, b and c`.
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}
