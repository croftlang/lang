//! The ports a target reaches: those called by what runs from where the
//! target starts, the adapters it binds to them included. A port only code
//! the target never runs calls needs no adapter there, since its call is
//! left out of the C.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use croft_syntax::ast::FunctionDecl;

use super::recursion::{Declaration, Node};
use super::{Checker, Resolved, Scope};
use crate::manifest::{to_path, TargetConfig};
use crate::symbols::SymbolKind;

/// The ports a target binds, by the port, with the adapters that fill each.
type Bound = BTreeMap<(String, String), Vec<Resolved>>;

impl<'a> Checker<'a> {
    /// The ports `target` reaches: those called from where it starts, its
    /// `main` or else the root module's `main`, and from every `@extern`
    /// function, which C outside the program may call. The adapters in
    /// `bound` that fill a reached port run too, so the ports they call
    /// are reached. Gives back nothing when the target has nowhere to
    /// start, which is reported when it's built.
    pub(super) fn ports_reached(
        &self,
        target: &TargetConfig,
        bound: &Bound,
    ) -> Option<BTreeSet<(String, String)>> {
        let start = self.start_of(target)?;
        let graph = self.call_graph();

        let mut waiting: Vec<Declaration> = vec![(start.context, start.name)];

        for (name, context) in &self.program.contexts {
            let external = (context.functions.iter()).filter(|function| function.has("extern"));
            waiting.extend(external.map(|function| (name.clone(), function.name.name.clone())));
        }

        let mut seen = BTreeSet::new();
        let mut ports = BTreeSet::new();

        while let Some(at) = waiting.pop() {
            if !seen.insert(at.clone()) {
                continue;
            }

            for function in self.runs_at(&at, &graph, &mut waiting) {
                let scope = Scope {
                    context: &self.program.contexts[&at.0],
                    arguments: &[],
                    instance: None,
                };

                for called in &function.calls {
                    let Some(port) = self.find_called(&scope, called) else {
                        continue;
                    };

                    if port.kind != SymbolKind::Port {
                        continue;
                    }

                    let key = (port.context, port.name);

                    for adapter in bound.get(&key).into_iter().flatten() {
                        waiting.push((adapter.context.clone(), adapter.name.clone()));
                    }

                    ports.insert(key);
                }
            }
        }

        Some(ports)
    }

    /// The functions that run at `at`, a function, an adapter or anything
    /// else in `graph`, adding what each leads to running to `waiting`.
    fn runs_at(
        &self,
        at: &Declaration,
        graph: &HashMap<Declaration, Node>,
        waiting: &mut Vec<Declaration>,
    ) -> Vec<&'a FunctionDecl> {
        if let Some(node) = graph.get(at) {
            waiting.extend(node.steps.iter().map(|(next, _)| next.clone()));
        }

        let Some(context) = self.program.contexts.get(&at.0) else {
            return Vec::new();
        };

        // A generic function's instance is named after it with its type
        // arguments, `first<Int>`, and calls the ports it does.
        let template = at.1.split('<').next().unwrap_or(&at.1);

        let functions = (context.functions.iter())
            .filter(|function| function.name.name == at.1 || function.name.name == template);

        let adapters = (context.adapters.iter())
            .filter(|adapter| adapter.name.name == at.1)
            .flat_map(|adapter| &adapter.operations);

        let scope = Scope {
            context,
            arguments: &[],
            instance: None,
        };

        let mut found = Vec::new();

        for function in functions {
            found.push(function);
        }

        // Adapters aren't in the graph, so what they call is followed here.
        for operation in adapters {
            let mut steps = Vec::new();

            for value in operation.body.iter() {
                self.steps_in(&scope, value, &mut steps);
            }

            waiting.extend(steps.into_iter().map(|(next, _)| next));
            found.push(operation);
        }

        found
    }

    /// Where `target` starts: the function its `main` names, or else the
    /// root module's `main`, if there is one.
    fn start_of(&self, target: &TargetConfig) -> Option<Resolved> {
        let Some(main) = &target.main else {
            let root = crate::packages::root_module(self.program.manifest.as_ref());

            return self
                .lookup(&root, "main")
                .filter(|found| found.kind == SymbolKind::Function);
        };

        let path = to_path(main);

        // A module's name can have dots in it, so every split is tried.
        let mut found = (1..path.segments.len()).filter_map(|end| {
            let (context, rest) = path.segments.split_at(end);
            let joined = |parts: &[croft_syntax::ast::Identifier]| {
                (parts.iter().map(|part| part.name.as_str()))
                    .collect::<Vec<_>>()
                    .join(".")
            };

            (self.lookup(&joined(context), &joined(rest)))
                .filter(|found| found.kind == SymbolKind::Function)
        });

        found.next()
    }
}
