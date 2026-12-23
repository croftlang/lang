//! Checking `croft.toml` against the program: what each target runs, and an
//! adapter for every port each target needs.

use std::collections::{BTreeMap, BTreeSet};

use croft_syntax::ast::Identifier;
use croft_syntax::Span;

use super::{Checker, Resolved};
use crate::manifest::{to_path, Manifest, TargetConfig};
use crate::standard::CONSOLE_CONTEXT;
use crate::symbols::SymbolKind;

/// A port, by its module and name.
pub(super) type Port = (String, String);

/// Where the adapter that fills a port on a target comes from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Source {
    /// The line of the target's adapters table at this place in
    /// `TargetConfig::adapters`.
    Line(usize),
    /// The standard adapter that fills the port by default on the target's
    /// kind of machine.
    Default,
}

/// The adapter that fills a port on a target, and where it comes from.
#[derive(Debug, Clone)]
pub(super) struct Filled {
    pub(super) adapter: Resolved,
    pub(super) source: Source,
}

/// The adapter that fills each port on a target.
pub(super) type Filling = BTreeMap<Port, Filled>;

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

            let bound = self.check_target(manifest, target, &needed);

            let bindings = (bound.into_iter())
                .map(|((context, name), adapter)| {
                    let port = Resolved {
                        context,
                        name,
                        kind: SymbolKind::Port,
                    };

                    (port, adapter)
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

    /// Works out the adapter that fills each port on `target` and checks
    /// it: every line of its adapters table names a port and an adapter for
    /// that port, every port it reaches is filled, by a line or by the
    /// standard adapter for its machine, and a module of adapters that
    /// keeps state fills all of its ports or none. The console's ports have
    /// the standard adapters unless a line fills one. Gives back the
    /// adapter that fills each port.
    fn check_target(
        &mut self,
        manifest: &Manifest,
        target: &TargetConfig,
        needed: &BTreeSet<Port>,
    ) -> BTreeMap<Port, Resolved> {
        if let Some(list) = &target.adapter_list {
            self.report_adapter_list(target, list);

            return self.listed_bindings(list);
        }

        let (mut filling, mapped) = self.lines_filling(target);
        let machine = target.standard_machine();

        // A standard adapter bound by default can call ports too, so the
        // ports reached are worked out again until no default is added.
        let reached = loop {
            let bound = plain(&filling);

            // A target with nowhere to start needs an adapter for every
            // port the program calls.
            let reached = self.ports_reached(target, &bound);
            let reached = reached.unwrap_or_else(|| needed.clone());

            let mut added = false;

            for port in &reached {
                // A port a line names, even one whose adapter is reported
                // as wrong, doesn't take the default as well.
                let named = filling.contains_key(port) || mapped.contains(port);

                if named || !self.is_standard_port(port) {
                    continue;
                }

                let Some(adapter) = self.default_adapter(machine, port) else {
                    continue;
                };

                // A standard module's C is written whole and declares
                // natives for every port it fills, so a default takes
                // every port of its module that no line fills.
                let context = &self.program.contexts[&adapter.context];

                for each in &context.adapters {
                    let Some(filled_port) = self.adapted_port(context, each) else {
                        continue;
                    };

                    if mapped.contains(&filled_port) {
                        continue;
                    }

                    let filled = Filled {
                        adapter: Resolved {
                            context: adapter.context.clone(),
                            name: each.name.name.clone(),
                            kind: SymbolKind::Adapter,
                        },
                        source: Source::Default,
                    };

                    filling.entry(filled_port).or_insert(filled);
                }

                added = true;
            }

            if !added {
                break reached;
            }
        };

        for port in &reached {
            let unfilled = !filling.contains_key(port) && !mapped.contains(port);

            if unfilled && port.0 != CONSOLE_CONTEXT {
                self.report_unfilled(target, port);
            }
        }

        self.check_whole_modules(target, &filling);
        self.check_machines(manifest, target, &filling);

        plain(&filling)
    }

    /// Whether `port` is one of the standard library's.
    fn is_standard_port(&self, port: &Port) -> bool {
        (self.program.contexts.get(&port.0)).is_some_and(|context| context.is_standard)
    }

    /// The standard adapter that fills `port` by default on `machine`: the
    /// first of its default modules with an adapter for the port.
    pub(super) fn default_adapter(
        &self,
        machine: croft_std::Machine,
        port: &Port,
    ) -> Option<Resolved> {
        machine.default_adapters().iter().find_map(|module| {
            let context = self.program.contexts.get(*module)?;

            let adapter = (context.adapters.iter())
                .find(|adapter| self.adapted_port(context, adapter).as_ref() == Some(port))?;

            Some(Resolved {
                context: module.to_string(),
                name: adapter.name.name.clone(),
                kind: SymbolKind::Adapter,
            })
        })
    }

    /// The error for a port `target` reaches that nothing fills, with the
    /// line to add. When the program has one adapter for the port, the line
    /// names it.
    fn report_unfilled(&mut self, target: &TargetConfig, port: &Port) {
        let (module, name) = port;
        let target_name = &target.name.name;
        let standard = self.is_standard_port(port);

        // A standard adapter that doesn't build on the target's machine
        // isn't worth suggesting.
        let adapters: Vec<Resolved> = (self.adapters_for(port).into_iter())
            .filter(|adapter| !standard || !self.program.contexts[&adapter.context].is_standard)
            .collect();

        let adapter = match &adapters[..] {
            [only] => format!("{}.{}", only.context, only.name),
            _ => "<module>.<adapter>".to_string(),
        };

        let message = match standard {
            true => format!(
                "target `{target_name}` doesn't say what fills port `{module}.{name}`, and no standard adapter for it builds for the target's machine: add a line such as `{module}.{name} = \"{adapter}\"` under `[target.{target_name}.adapters]`, naming an adapter of your own"
            ),
            false => format!(
                "target `{target_name}` doesn't say what fills port `{module}.{name}`: add a line such as `{module}.{name} = \"{adapter}\"` under `[target.{target_name}.adapters]`"
            ),
        };

        self.error(message, target.name.span);
    }

    /// Every `@adapter` function in the program that fills `port`.
    fn adapters_for(&self, port: &Port) -> Vec<Resolved> {
        let mut found = Vec::new();

        for context in self.program.contexts.values() {
            for adapter in &context.adapters {
                if self.adapted_port(context, adapter).as_ref() == Some(port) {
                    found.push(Resolved {
                        context: context.name.name.clone(),
                        name: adapter.name.name.clone(),
                        kind: SymbolKind::Adapter,
                    });
                }
            }
        }

        found
    }

    /// Whether `module` keeps state that its adapters share: it has a
    /// module-level `let mut`, or it's a standard module whose C keeps
    /// state, such as the files `std.stdio_files` has open.
    fn keeps_state(&self, module: &str) -> bool {
        let Some(context) = self.program.contexts.get(module) else {
            return false;
        };

        let standard = croft_std::adapter(module).is_some_and(|adapter| adapter.keeps_state);

        standard || context.consts.iter().any(|constant| constant.mutable)
    }

    /// A module of adapters that keeps state fills every port of its own
    /// that `target` reaches or maps, once the target takes any port from
    /// it, since its adapters share that state. A port the target takes
    /// from it by default counts too.
    fn check_whole_modules(&mut self, target: &TargetConfig, filling: &Filling) {
        let taken: BTreeSet<String> = (filling.values())
            .map(|filled| filled.adapter.context.clone())
            .filter(|module| self.keeps_state(module))
            .collect();

        let mut reported = BTreeSet::new();

        for module in taken {
            let context = &self.program.contexts[&module];

            let ports: Vec<(Port, String)> = (context.adapters.iter())
                .filter_map(|adapter| {
                    let port = self.adapted_port(context, adapter)?;
                    Some((port, adapter.name.name.clone()))
                })
                .collect();

            // A port the module fills on this target, to name in the message.
            let kept = (ports.iter()).find(|(port, _)| {
                (filling.get(port)).is_some_and(|filled| filled.adapter.context == module)
            });

            let Some((kept, kept_adapter)) = kept else {
                continue;
            };

            for (port, _) in &ports {
                let Some(filled) = filling.get(port) else {
                    continue;
                };

                // Only a line fills a port from another module: a default
                // comes from the module itself.
                let Source::Line(index) = filled.source else {
                    continue;
                };

                if filled.adapter.context == module || !reported.insert(index) {
                    continue;
                }

                let line = &target.adapters[index];
                let other = &filled.adapter.context;
                let target_name = &target.name.name;

                let message = format!(
                    "target `{target_name}` fills `{}.{}` with `{other}.{}` but `{}.{}` with `{module}.{kept_adapter}`. `{module}` keeps state that its adapters share, so its ports come from it together or not at all: to fill them all from `{other}`, write `{}.\"*\" = \"{other}.*\"` under `[target.{target_name}.adapters]`",
                    port.0, port.1, filled.adapter.name, kept.0, kept.1, port.0
                );

                self.error(message, line.port.span);
            }
        }
    }

    /// An adapter whose `[adapter.<name>]` table has C for some machines only
    /// builds on a target for one of them, so each module `target` fills a
    /// port from is checked once, at the first line that names it.
    fn check_machines(&mut self, manifest: &Manifest, target: &TargetConfig, filling: &Filling) {
        let mut checked = BTreeSet::new();

        for filled in filling.values() {
            if filled.source == Source::Default {
                continue;
            }

            let module = &filled.adapter.context;

            if !checked.insert(module.clone()) {
                continue;
            }

            let Some(first) =
                (target.adapters.iter()).find(|line| line.adapter_parts().0 == module)
            else {
                continue;
            };

            let package = self.program.contexts[module].package().map(str::to_string);
            self.check_machine(manifest, target, module, package, first.adapter.span);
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
        written: Span,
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
                "`{adapter}` has C for the machines {listed}, but target `{target_name}` is for the machine `{}`: set its `machine` to one of those, or fill its ports from another module",
                machine.name
            ),
            Some(_) => return,
        };

        self.error(message, written);
    }
}

/// The adapter of each port in `filling`.
fn plain(filling: &Filling) -> BTreeMap<Port, Resolved> {
    (filling.iter())
        .map(|(port, filled)| (port.clone(), filled.adapter.clone()))
        .collect()
}

/// `items` joined for a message: `a`, `a and b`, or `a, b and c`.
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}
