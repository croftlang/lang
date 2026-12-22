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
    /// target has an adapter for every port it reaches. A target with
    /// no `main` is reported when it's built, since `croft check` doesn't run
    /// anything.
    pub(super) fn check_manifest(&mut self, manifest: &Manifest) {
        let needed = self.ports_used_by_services();

        for target in &manifest.targets {
            if let Some(main) = &target.main {
                self.check_main(main);
            }

            self.check_target(manifest, target, &needed);

            let bindings = (self.bindings(target).into_iter())
                .filter_map(|((context, name), adapters)| {
                    let port = Resolved {
                        context,
                        name,
                        kind: SymbolKind::Port,
                    };

                    adapters.first().map(|adapter| (port, adapter.clone()))
                })
                .collect();

            (self.facts.bindings).insert(target.name.name.clone(), bindings);
        }

        self.check_adapter_files(manifest);
    }

    /// Each `[adapter.<name>]` table names a module of the program's own
    /// that holds adapters.
    /// A package's adapters have their tables in the package's croft.toml.
    fn check_adapter_files(&mut self, manifest: &Manifest) {
        for table in &manifest.adapters {
            let declared = (self.program.contexts.values())
                .filter(|context| !context.is_standard && context.package().is_none())
                .any(|context| {
                    context.name.name == table.name.name && !context.adapters.is_empty()
                });

            if !declared {
                let message = format!(
                    "croft.toml has `[adapter.{}]`, but the program has no module called `{}` with `@adapter` functions",
                    table.name.name, table.name.name
                );

                self.error(message, table.name.span);
            }
        }
    }

    /// A target's `main` names a function, where the program starts, so it
    /// takes no parameters. It's where the program starts, not a caller, so
    /// it may name one its module doesn't export.
    fn check_main(&mut self, main: &Identifier) {
        let path = to_path(main);

        let Some(function) = self.find_anywhere(&path, SymbolKind::Function, "a function") else {
            return;
        };

        let context = &self.program.contexts[&function.context];

        let Some(decl) = (context.functions.iter()).find(|f| f.name.name == function.name) else {
            return;
        };

        if decl.parameters.as_ref().is_some_and(|p| !p.is_empty()) {
            self.error(
                format!("the main function `{}` must take no parameters", main.name),
                main.span,
            );
        }
    }

    /// Each module a target lists in `adapters` is one with adapters, and
    /// each port the target reaches has exactly one adapter among them. The
    /// console's ports have the standard adapters unless a listed module
    /// adapts one itself.
    fn check_target(
        &mut self,
        manifest: &Manifest,
        target: &TargetConfig,
        needed: &BTreeSet<(String, String)>,
    ) {
        for module in &target.adapters {
            let Some(context) = self.program.contexts.get(&module.name) else {
                let message = format!(
                    "target `{}` lists `{}` in `adapters`, but there's no module called `{}`",
                    target.name.name, module.name, module.name
                );

                self.error(message, module.span);
                continue;
            };

            if context.adapters.is_empty() {
                let message = format!(
                    "target `{}` lists `{}` in `adapters`, but `{}` has no `@adapter` functions",
                    target.name.name, module.name, module.name
                );

                self.error(message, module.span);
                continue;
            }

            let package = context.package().map(str::to_string);
            self.check_machine(manifest, target, &module.name, package, module);
        }

        let bound = self.bindings(target);

        // A target with nowhere to start needs an adapter for every port
        // the program calls.
        let reached = self.ports_reached(target, &bound);
        let needed = reached.as_ref().unwrap_or(needed);

        for (port, adapters) in &bound {
            if adapters.len() < 2 {
                continue;
            }

            let names: Vec<String> = (adapters.iter())
                .map(|adapter| format!("`{}.{}`", adapter.context, adapter.name))
                .collect();

            let message = format!(
                "port `{}.{}` has more than one adapter on target `{}`: {}",
                port.0,
                port.1,
                target.name.name,
                and_list(&names)
            );

            self.error(message, target.name.span);
        }

        let supplied = |(context, _): &&(String, String)| context != CONSOLE_CONTEXT;

        for (context, port) in needed.iter().filter(supplied) {
            if bound.contains_key(&(context.clone(), port.clone())) {
                continue;
            }

            let message = format!(
                "target `{}` has no adapter for port `{context}.{port}`: list a module with an \
                 `@adapter({context}.{port})` function in its `adapters`",
                target.name.name
            );

            self.error(message, target.name.span);
        }
    }

    /// The adapters in the modules `target` lists, by the port each fills.
    pub(crate) fn bindings(
        &self,
        target: &TargetConfig,
    ) -> std::collections::BTreeMap<(String, String), Vec<Resolved>> {
        let mut bound: std::collections::BTreeMap<(String, String), Vec<Resolved>> =
            std::collections::BTreeMap::new();

        for module in &target.adapters {
            let Some(context) = self.program.contexts.get(&module.name) else {
                continue;
            };

            let scope = Scope {
                context,
                arguments: &[],
                instance: None,
            };

            for adapter in &context.adapters {
                let Some(port) = self.find_path(&scope, &adapter.port) else {
                    continue;
                };

                let found = Resolved {
                    context: context.name.name.clone(),
                    name: adapter.name.name.clone(),
                    kind: SymbolKind::Adapter,
                };

                (bound.entry((port.context, port.name)).or_default()).push(found);
            }
        }

        bound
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

        // A package's croft.toml names its modules without the package's
        // prefix, which the program writes in front.
        let own = match &package {
            Some(prefix) => (adapter.strip_prefix(prefix.as_str()))
                .and_then(|rest| rest.strip_prefix('.'))
                .unwrap_or(adapter),
            None => adapter,
        };

        let Some(table) = tables.iter().find(|table| table.name.name == own) else {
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
                "`{adapter}` has C for the machines {listed}, but target `{target_name}` is for the machine `{}`: set its `machine` to one of those, or list another module of adapters",
                machine.name
            ),
            Some(_) => return,
        };

        self.error(message, written.span);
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
