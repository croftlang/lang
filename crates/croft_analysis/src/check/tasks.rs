//! A task can't spawn tasks of its own. A task's operation runs in a task
//! slot, so a `spawn` in it, or in any operation it calls, would need the
//! scheduler to start a task while it's giving another one its turn.

use std::collections::{HashMap, HashSet, VecDeque};

use croft_syntax::ast::{Expr, ExprKind, Statement};
use croft_syntax::Span;

use super::body::children;
use super::recursion::{Declaration, Step};
use super::Checker;
use crate::symbols::SymbolKind;

impl<'a> Checker<'a> {
    /// Reports each `spawn` that a task would reach: in an operation that
    /// `spawn` starts, or in one it calls, however far along. Reads what
    /// bodies refer to, so it runs once they're checked.
    pub(super) fn check_task_spawns(&mut self) {
        if self.facts.spawned.is_empty() {
            return;
        }

        let spawning = self.spawns_by_operation();

        if spawning.is_empty() {
            return;
        }

        let nodes = self.call_graph();

        let mut tasks: Vec<Declaration> = (self.facts.spawned.iter())
            .map(|task| (task.context.clone(), task.name.clone()))
            .collect();

        tasks.sort();

        let mut reported = HashSet::new();
        let mut messages = Vec::new();

        for task in tasks {
            let mut seen = HashSet::from([task.clone()]);
            let mut waiting = VecDeque::from([task.clone()]);

            while let Some(at) = waiting.pop_front() {
                for span in spawning.get(&at).into_iter().flatten() {
                    if !reported.insert((span.source.0, span.line, span.column)) {
                        continue;
                    }

                    let message = if at == task {
                        format!(
                            "`{}` can't spawn tasks, because `spawn` starts it as a task and a task can't start tasks of its own",
                            at.1
                        )
                    } else {
                        format!(
                            "`{}` can't spawn tasks, because the task `{}` calls it and a task can't start tasks of its own",
                            at.1, task.1
                        )
                    };

                    messages.push((message, *span));
                }

                let Some(node) = nodes.get(&at) else {
                    continue;
                };

                for (next, step) in &node.steps {
                    let runs = *step == Step::Calls
                        && nodes
                            .get(next)
                            .is_some_and(|n| n.kind == SymbolKind::Operation);

                    if runs && seen.insert(next.clone()) {
                        waiting.push_back(next.clone());
                    }
                }
            }
        }

        for (message, span) in messages {
            self.error(message, span);
        }
    }

    /// Where each operation spawns a task, by the operation.
    fn spawns_by_operation(&self) -> HashMap<Declaration, Vec<Span>> {
        let mut spawning = HashMap::new();

        for context in self.program.contexts.values() {
            let owner = &context.name.name;

            for function in &context.functions {
                let Some(found) = self.lookup(owner, &function.name.name) else {
                    continue;
                };

                if found.kind != SymbolKind::Operation {
                    continue;
                }

                let mut spans = Vec::new();

                if let Some(body) = &function.body {
                    spawns_in(body, &mut spans);
                }

                if !spans.is_empty() {
                    spawning.insert((owner.clone(), found.name), spans);
                }
            }
        }

        spawning
    }
}

/// Adds where each `spawn` anywhere inside `value` is written to `spans`.
fn spawns_in(value: &Expr, spans: &mut Vec<Span>) {
    let mut waiting = vec![value];

    while let Some(value) = waiting.pop() {
        if let ExprKind::Spawn(_) = &value.kind {
            spans.push(value.span);
        }

        let mut inside = children(value);

        if let ExprKind::Block(statements) = &value.kind {
            for statement in statements {
                match statement {
                    Statement::Let { value, .. }
                    | Statement::Set(_, value)
                    | Statement::Expr(value) => inside.push(value),
                }
            }
        }

        waiting.extend(inside.into_iter().rev());
    }
}
