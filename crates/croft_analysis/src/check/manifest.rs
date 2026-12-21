//! Checking `croft.toml` against the program: what each target runs, and an
//! adapter for every port each target needs.

use crate::standard::CONSOLE_CONTEXT;
use std::collections::BTreeSet;

use croft_syntax::ast::Identifier;

use super::{Checker, Resolved, Scope};
use crate::manifest::{to_path, Manifest, TargetConfig};
use crate::symbols::SymbolKind;

impl<'a> Checker<'a> {
    /// Each target's `main` names an operation it can start at, and each
    /// target has an adapter for every port the services call. A target with
    /// no `main` is reported when it's built, since `croft check` doesn't run
    /// anything.
    pub(super) fn check_manifest(&mut self, manifest: &Manifest) {
        let needed = self.ports_used_by_services();

        for target in &manifest.targets {
            if let Some(main) = &target.main {
                self.check_main(main);
            }

            self.check_target(manifest, target, &needed);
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

    /// A target's `main` names a service's operation, where the program
    /// starts, so it takes no parameters. It's where the program starts,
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
