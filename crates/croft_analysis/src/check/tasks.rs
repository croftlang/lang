//! What a task can't do. A task's operation runs in a task slot, so a
//! `spawn` in it, or in any operation it calls, would need the scheduler to
//! start a task while it's giving another one its turn. A task waits on a
//! channel by giving up its turn, which only its own operation can do: an
//! operation it calls runs to its end.

use std::collections::{HashMap, HashSet, VecDeque};

use croft_syntax::ast::{Expr, ExprKind, Statement};
use croft_syntax::Span;

use super::body::children;
use super::recursion::{Declaration, Step};
use super::Checker;
use crate::facts::Facts;
use crate::symbols::SymbolKind;
use crate::types::Type;

/// Where an operation spawns a task and where it uses a channel.
#[derive(Default)]
struct Uses {
    spawns: Vec<Span>,
    channels: Vec<Span>,
}

impl<'a> Checker<'a> {
    /// Reports each `spawn` that a task would reach, in an operation that
    /// `spawn` starts or in one it calls however far along, and each use of
    /// a channel in an operation a task calls. Reads what bodies refer to,
    /// so it runs once they're checked.
    pub(super) fn check_tasks(&mut self) {
        if self.facts.spawned.is_empty() {
            return;
        }

        let uses = self.uses_by_operation();

        if uses.is_empty() {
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
                let found = uses.get(&at);

                for span in found.map(|uses| &uses.spawns).into_iter().flatten() {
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

                let channels = found.map(|uses| &uses.channels).into_iter().flatten();

                for span in channels.filter(|_| at != task) {
                    if !reported.insert((span.source.0, span.line, span.column)) {
                        continue;
                    }

                    let message = format!(
                        "`{}` can't use a channel, because the task `{}` calls it. A task only waits on a channel in its own operation, so move the call into `{}`",
                        at.1, task.1, task.1
                    );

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

    /// Where each operation spawns a task or uses a channel, by the
    /// operation, leaving out those that do neither.
    fn uses_by_operation(&self) -> HashMap<Declaration, Uses> {
        let mut found = HashMap::new();

        for context in self.program.contexts.values() {
            let owner = &context.name.name;

            for function in &context.functions {
                let Some(operation) = self.lookup(owner, &function.name.name) else {
                    continue;
                };

                if operation.kind != SymbolKind::Operation {
                    continue;
                }

                let mut uses = Uses::default();

                if let Some(body) = &function.body {
                    uses_in(&self.facts, body, &mut uses);
                }

                if !uses.spawns.is_empty() || !uses.channels.is_empty() {
                    found.insert((owner.clone(), operation.name), uses);
                }
            }
        }

        found
    }
}

/// Adds where `value`, however deep, spawns a task or calls a channel.
fn uses_in(facts: &Facts, value: &Expr, uses: &mut Uses) {
    let mut waiting = vec![value];

    while let Some(value) = waiting.pop() {
        match &value.kind {
            ExprKind::Spawn(_) => uses.spawns.push(value.span),
            ExprKind::Call(callee, _) => {
                if let ExprKind::Field(receiver, _) = &callee.kind {
                    if matches!(facts.type_of(receiver.id), Type::Channel(_)) {
                        uses.channels.push(value.span);
                    }
                }
            }
            _ => {}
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
