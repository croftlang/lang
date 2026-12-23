//! Reading a target's adapters table: each line names a port, or ports
//! with a `*`, and the `@adapter` function that fills each. The old
//! `adapters = [...]` list of modules is an error showing the table that
//! does what it did.

use std::collections::{BTreeMap, BTreeSet};

use croft_syntax::ast::AdapterDecl;

use super::manifest::{Filled, Filling, Port, Source};
use super::{Checker, Resolved, Scope};
use crate::manifest::{last_part, written_line, AdapterLine, AdapterList, TargetConfig};
use crate::program::Context;
use crate::symbols::SymbolKind;

impl<'a> Checker<'a> {
    /// The port `adapter`, declared in `context`, fills, if it names one.
    pub(super) fn adapted_port(&self, context: &Context, adapter: &AdapterDecl) -> Option<Port> {
        let scope = Scope {
            context,
            arguments: &[],
            instance: None,
        };

        let port = self.find_path(&scope, &adapter.port)?;

        (port.kind == SymbolKind::Port).then_some((port.context, port.name))
    }

    /// The adapter each line of `target`'s adapters table fills a port
    /// with, and every port a line names, filled or not, so a port whose
    /// line is wrong isn't reported again as missing. A line naming one
    /// port wins over a line with a `*` that also matches it.
    pub(super) fn lines_filling(&mut self, target: &TargetConfig) -> (Filling, BTreeSet<Port>) {
        let mut filling = Filling::new();
        let mut mapped = BTreeSet::new();

        for (index, line) in target.adapters.iter().enumerate() {
            if line.is_wildcard() {
                continue;
            }

            let Some(port) = self.line_port(target, line) else {
                continue;
            };

            mapped.insert(port.clone());

            if let Some(adapter) = self.line_adapter(target, line, &port, &line.adapter.name) {
                let source = Source::Line(index);
                filling.insert(port, Filled { adapter, source });
            }
        }

        let exact = mapped.clone();
        let mut matched_by: BTreeMap<Port, usize> = BTreeMap::new();
        let mut reported = BTreeSet::new();

        for (index, line) in target.adapters.iter().enumerate() {
            if !line.is_wildcard() {
                continue;
            }

            let mut missing: Vec<(Port, String)> = Vec::new();

            for (port, text) in self.line_ports(target, line) {
                if exact.contains(&port) {
                    continue;
                }

                if let Some(&first) = matched_by.get(&port) {
                    if reported.insert((first, index)) {
                        self.report_two_wildcards(target, first, index, &port);
                    }

                    continue;
                }

                matched_by.insert(port.clone(), index);
                mapped.insert(port.clone());

                let adapter = line.adapter.name.replacen('*', &text, 1);

                // Adapters the module doesn't have are reported together,
                // in one message for the line.
                if self.is_missing_adapter(&adapter) {
                    missing.push((port, adapter));
                    continue;
                }

                if let Some(adapter) = self.line_adapter(target, line, &port, &adapter) {
                    let source = Source::Line(index);
                    filling.insert(port, Filled { adapter, source });
                }
            }

            self.report_missing_adapters(target, line, &missing);
        }

        (filling, mapped)
    }

    /// Whether `adapter`, written in full, names nothing in a module the
    /// program has: no adapter and no other function.
    fn is_missing_adapter(&self, adapter: &str) -> bool {
        let (module, name) = last_part(adapter);

        let Some(context) = self.program.contexts.get(module) else {
            return false;
        };

        let adapts = (context.adapters.iter()).any(|decl| decl.name.name == name);
        let is_function = (context.functions.iter()).any(|function| function.name.name == name);

        !adapts && !is_function
    }

    /// The error for the adapters a line with a `*` names that its module
    /// doesn't have, once for the line. One alone gets the message any
    /// line gets.
    fn report_missing_adapters(
        &mut self,
        target: &TargetConfig,
        line: &AdapterLine,
        missing: &[(Port, String)],
    ) {
        if let [(port, adapter)] = missing {
            self.line_adapter(target, line, port, adapter);
            return;
        }

        let Some((_, first)) = missing.first() else {
            return;
        };

        let (module, _) = last_part(first);

        let names: Vec<String> = (missing.iter())
            .map(|(_, adapter)| format!("`{}`", last_part(adapter).1))
            .collect();

        let names = match &names[..] {
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
            [] => String::new(),
        };

        let message = format!(
            "`{}` under `[target.{}.adapters]` needs adapters that `{module}` doesn't have: {names}. Write them in `{module}`, or give each of those ports a line of its own",
            line.written(),
            target.name.name,
        );

        self.error(message, line.adapter.span);
    }

    /// The port a line with no `*` names, reporting a key that doesn't
    /// name one.
    fn line_port(&mut self, target: &TargetConfig, line: &AdapterLine) -> Option<Port> {
        let (module, name) = line.port_parts();
        let context = self.line_module(target, line)?;

        if context.ports.iter().any(|port| port.name.name == name) {
            return Some((module.to_string(), name.to_string()));
        }

        let declared = (context.functions.iter().map(|function| &function.name))
            .chain(context.adapters.iter().map(|adapter| &adapter.name))
            .any(|declared| declared.name == name);

        let message = match declared {
            true => format!(
                "`{}` isn't a port: each key under `[target.{}.adapters]` names a `@port` function, and its value names the adapter that fills it",
                line.port.name, target.name.name
            ),
            false => format!(
                "`{module}` has no port called `{name}`, which `{}` under `[target.{}.adapters]` names",
                line.port.name, target.name.name
            ),
        };

        self.error(message, line.port.span);
        None
    }

    /// The ports a line with a `*` matches in its module, each with the
    /// text its `*` stands for, reporting a line that matches none.
    fn line_ports(&mut self, target: &TargetConfig, line: &AdapterLine) -> Vec<(Port, String)> {
        let (module, pattern) = line.port_parts();

        let Some(context) = self.line_module(target, line) else {
            return Vec::new();
        };

        let (before, after) = pattern.split_once('*').unwrap_or((pattern, ""));

        let matched: Vec<(Port, String)> = (context.ports.iter())
            .filter_map(|port| {
                let name = &port.name.name;
                let rest = name.strip_prefix(before)?.strip_suffix(after)?;

                // `ab*ba` doesn't match `aba`: the two ends can't overlap.
                (name.len() >= before.len() + after.len()).then_some(rest)?;

                Some(((module.to_string(), name.clone()), rest.to_string()))
            })
            .collect();

        if matched.is_empty() {
            let message = format!(
                "`{}` under `[target.{}.adapters]` matches no port in `{module}`: check its spelling against the module's `@port` functions",
                line.written().split(" = ").next().unwrap_or_default(),
                target.name.name
            );

            self.error(message, line.port.span);
        }

        matched
    }

    /// The module a line's key names, reporting one the program doesn't
    /// have.
    fn line_module(&mut self, target: &TargetConfig, line: &AdapterLine) -> Option<&'a Context> {
        let (module, _) = line.port_parts();

        if let Some(context) = self.program.contexts.get(module) {
            return Some(context);
        }

        let message = format!(
            "there's no module called `{module}`, which `{}` under `[target.{}.adapters]` names",
            line.port.name, target.name.name
        );

        self.error(message, line.port.span);
        None
    }

    /// The `@adapter` function called `adapter` that a line fills `port`
    /// with, reporting one that doesn't exist, isn't an adapter, or fills
    /// another port.
    fn line_adapter(
        &mut self,
        target: &TargetConfig,
        line: &AdapterLine,
        port: &Port,
        adapter: &str,
    ) -> Option<Resolved> {
        let (module, name) = last_part(adapter);
        let target_name = &target.name.name;
        let port_name = format!("{}.{}", port.0, port.1);

        // A line with a `*` names its adapters through the pattern, so a
        // message about one of them says which line it came from.
        let through = match line.is_wildcard() {
            true => format!(" through `{}`", line.written()),
            false => String::new(),
        };

        let Some(context) = self.program.contexts.get(module) else {
            let message = format!(
                "target `{target_name}` fills `{port_name}` with `{adapter}`{through}, but there's no module called `{module}`"
            );

            self.error(message, line.adapter.span);
            return None;
        };

        let Some(decl) = (context.adapters.iter()).find(|decl| decl.name.name == name) else {
            let is_function = (context.functions.iter()).any(|function| function.name.name == name);

            let message = match is_function {
                true => format!(
                    "target `{target_name}` fills `{port_name}` with `{adapter}`{through}, but `{adapter}` isn't an `@adapter` function: write `@adapter({port_name})` above it"
                ),
                false => format!(
                    "target `{target_name}` fills `{port_name}` with `{adapter}`{through}, but `{module}` has no adapter called `{name}`"
                ),
            };

            self.error(message, line.adapter.span);
            return None;
        };

        let fills = self.adapted_port(context, decl);

        if fills.as_ref() != Some(port) {
            let fills = fills.map_or(decl.port.text(), |(module, name)| {
                format!("{module}.{name}")
            });

            let message = format!(
                "target `{target_name}` fills `{port_name}` with `{adapter}`{through}, but that adapter fills `{fills}`"
            );

            self.error(message, line.adapter.span);
            return None;
        }

        Some(Resolved {
            context: module.to_string(),
            name: name.to_string(),
            kind: SymbolKind::Adapter,
        })
    }

    /// The error for two lines with a `*` that both match `port`, at the
    /// second.
    fn report_two_wildcards(
        &mut self,
        target: &TargetConfig,
        first: usize,
        second: usize,
        port: &Port,
    ) {
        let first = &target.adapters[first];
        let second = &target.adapters[second];

        let message = format!(
            "`{}` and `{}` under `[target.{}.adapters]` both match port `{}.{}`: give it a line of its own, which wins over both, or change one of them so they don't overlap",
            first.written(),
            second.written(),
            target.name.name,
            port.0,
            port.1
        );

        self.error(message, second.port.span);
    }

    /// The error for the old `adapters = [...]` list, at its key: it shows
    /// the table that fills the ports the listed modules filled, leaving
    /// out standard adapters that are already the target's defaults.
    pub(super) fn report_adapter_list(&mut self, target: &TargetConfig, list: &AdapterList) {
        let target_name = &target.name.name;
        let lines = self.table_for_list(target, list);

        let message = match lines.is_empty() {
            true => format!(
                "`adapters = [...]` was removed from Croft, and the standard adapters it lists are the ones target `{target_name}` uses by default: delete this line"
            ),
            false => format!(
                "`adapters = [...]` was removed from Croft: a target names the adapter that fills each port in a table of its own. Delete this line and add this table:\n\n[target.{target_name}.adapters]\n{}",
                lines.join("\n")
            ),
        };

        self.error(message, list.key);
    }

    /// The lines of an adapters table that do what `list` did on `target`:
    /// for each listed module, a line for each port its adapters fill, or
    /// one line with a `*` when every port of a module is filled by an
    /// adapter named after it in the same way. A standard module that's
    /// already the target's default for a port needs no line for it.
    fn table_for_list(&self, target: &TargetConfig, list: &AdapterList) -> Vec<String> {
        let machine = target.standard_machine();
        let mut lines = Vec::new();
        let mut written: BTreeSet<Port> = BTreeSet::new();

        for module in &list.modules {
            let Some(context) = self.program.contexts.get(&module.name) else {
                continue;
            };

            // The ports each module of ports has filled from this module,
            // in the order the adapters are written.
            let mut by_module: Vec<(String, Vec<(String, String)>)> = Vec::new();

            for adapter in &context.adapters {
                let Some(port) = self.adapted_port(context, adapter) else {
                    continue;
                };

                let default = self.default_adapter(machine, &port);

                if default.is_some_and(|default| default.context == module.name) {
                    continue;
                }

                // A port two listed modules fill keeps the first, as the
                // list did.
                if !written.insert(port.clone()) {
                    continue;
                }

                let entry = match by_module.iter_mut().find(|(name, _)| *name == port.0) {
                    Some(entry) => entry,
                    None => {
                        by_module.push((port.0.clone(), Vec::new()));
                        by_module.last_mut().expect("just added")
                    }
                };

                entry.1.push((port.1, adapter.name.name.clone()));
            }

            for (port_module, filled) in by_module {
                let every = (self.program.contexts.get(&port_module))
                    .map_or(0, |context| context.ports.len());

                let whole = every == filled.len() && filled.len() > 1;

                match whole.then(|| shared_pattern(&filled)).flatten() {
                    Some(pattern) => lines.push(written_line(
                        &format!("{port_module}.*"),
                        &format!("{}.{pattern}", module.name),
                    )),
                    None => lines.extend(filled.iter().map(|(port, adapter)| {
                        written_line(
                            &format!("{port_module}.{port}"),
                            &format!("{}.{adapter}", module.name),
                        )
                    })),
                }
            }
        }

        lines
    }

    /// What the old list bound on a target: every adapter in each listed
    /// module, by the port it fills, the first listed winning.
    pub(super) fn listed_bindings(&self, list: &AdapterList) -> BTreeMap<Port, Resolved> {
        let mut bound = BTreeMap::new();

        for module in &list.modules {
            let Some(context) = self.program.contexts.get(&module.name) else {
                continue;
            };

            for adapter in &context.adapters {
                let Some(port) = self.adapted_port(context, adapter) else {
                    continue;
                };

                bound.entry(port).or_insert_with(|| Resolved {
                    context: module.name.clone(),
                    name: adapter.name.name.clone(),
                    kind: SymbolKind::Adapter,
                });
            }
        }

        bound
    }
}

/// The adapter's name with a `*` where its port's name goes, when every
/// adapter in `filled` is named after its port in the same way: `*` when
/// each has its port's name, and `desktop_*` when each is `desktop_` then
/// its port's name.
fn shared_pattern(filled: &[(String, String)]) -> Option<String> {
    let (first_port, first_adapter) = filled.first()?;

    // The port's name may be in its adapter's name more than once, so each
    // place is tried.
    let places = (first_adapter.match_indices(first_port.as_str())).map(|(at, _)| at);

    for at in places {
        let before = &first_adapter[..at];
        let after = &first_adapter[at + first_port.len()..];

        let fits =
            (filled.iter()).all(|(port, adapter)| *adapter == format!("{before}{port}{after}"));

        if fits {
            return Some(format!("{before}*{after}"));
        }
    }

    None
}
