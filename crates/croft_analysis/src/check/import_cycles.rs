//! Modules that import from each other in a cycle.
//!
//! A module's imports, and the `calls ... from` of its services and
//! functions, may not lead back to it: the modules of a program form a
//! tree from its root module outwards, so each can be read, and its
//! names worked out, before the modules that use it.

use std::collections::{BTreeMap, BTreeSet};

use croft_syntax::Span;

use super::{Checker, Context};

impl<'a> Checker<'a> {
    /// Reports each cycle of imports that starts at `context`, the
    /// module that comes first by name in the cycle, so a cycle is
    /// reported once, at the import that starts it.
    pub(super) fn check_import_cycles(&mut self, context: &Context) {
        let graph = self.import_graph();
        let start = context.name.name.as_str();

        let mut cycles: BTreeSet<Vec<String>> = BTreeSet::new();
        let mut path = vec![start.to_string()];

        find_cycles(&graph, start, &mut path, &mut cycles);

        for cycle in cycles {
            let Some((_, span)) =
                (graph.get(start).into_iter().flatten()).find(|(to, _)| Some(to) == cycle.get(1))
            else {
                continue;
            };

            let mut message = "modules can't import from each other in a cycle: ".to_string();

            for (index, module) in cycle.iter().enumerate() {
                let next = cycle.get(index + 1).unwrap_or(&cycle[0]);

                if index == 0 {
                    message.push_str(&format!("`{module}` imports from `{next}`"));
                } else {
                    message.push_str(&format!(", which imports from `{next}`"));
                }
            }

            self.error(message, *span);
        }
    }

    /// Each of the program's modules and the other modules it imports
    /// from or calls ports from, with where each is first named.
    fn import_graph(&self) -> BTreeMap<String, Vec<(String, Span)>> {
        let mut graph: BTreeMap<String, Vec<(String, Span)>> = BTreeMap::new();

        for (name, context) in &self.program.contexts {
            let imports = context.imports.iter().map(|import| &import.from);

            let calls = (context.functions.iter())
                .flat_map(|function| &function.calls)
                .filter_map(|called| called.from.as_ref());

            let edges = graph.entry(name.clone()).or_default();

            for from in imports.chain(calls) {
                let text = from.text();
                let known = self.program.contexts.contains_key(&text);

                if !known || text == *name || edges.iter().any(|(to, _)| *to == text) {
                    continue;
                }

                edges.push((text, from.span()));
            }
        }

        graph
    }
}

/// Adds to `cycles` each cycle through `path`'s first module whose other
/// modules all come after it by name, found by walking on from the last.
fn find_cycles(
    graph: &BTreeMap<String, Vec<(String, Span)>>,
    at: &str,
    path: &mut Vec<String>,
    cycles: &mut BTreeSet<Vec<String>>,
) {
    for (next, _) in graph.get(at).into_iter().flatten() {
        if *next == path[0] {
            cycles.insert(path.clone());
            continue;
        }

        if *next < path[0] || path.contains(next) {
            continue;
        }

        path.push(next.clone());
        find_cycles(graph, next, path, cycles);
        path.pop();
    }
}
