//! What a task can't do, and where it can pause. A task's operation runs
//! in a task slot, so a `spawn` in it, or in any operation it calls, would
//! need the scheduler to start a task while it's giving another one its
//! turn. A task pauses at port calls and channels in its own operation and
//! in every operation it calls, however far along, so each operation on the
//! way to one is noted to be written as a step.

use std::collections::{HashMap, HashSet, VecDeque};

use croft_syntax::ast::{Expr, ExprKind, Statement};
use croft_syntax::Span;

use super::body::children;
use super::recursion::{Declaration, Node, Step};
use super::Checker;
use crate::facts::Facts;
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

/// Where an operation spawns a task, and whether it calls a port or a
/// channel.
#[derive(Default)]
struct Uses {
    spawns: Vec<Span>,
    waits: bool,
    /// Each call through a value of a signature, with the signature.
    value_calls: Vec<(Span, Resolved)>,
}

impl<'a> Checker<'a> {
    /// Reports each `spawn` that a task would reach, in an operation that
    /// `spawn` starts or in one it calls however far along, and notes each
    /// operation a task can pause in. Reads what bodies refer to, so it
    /// runs once they're checked.
    pub(super) fn check_tasks(&mut self) {
        if self.facts.spawned.is_empty() {
            return;
        }

        let uses = self.uses_by_operation();
        let nodes = self.call_graph();
        let waiting = waiting_operations(&uses, &nodes);

        let mut tasks: Vec<Declaration> = (self.facts.spawned.iter())
            .map(|task| (task.context.clone(), task.name.clone()))
            .collect();

        tasks.sort();

        let mut reported = HashSet::new();
        let mut messages = Vec::new();
        let mut stepped = HashSet::new();

        for task in tasks {
            let mut seen = HashSet::from([task.clone()]);
            let mut next_up = VecDeque::from([task.clone()]);

            while let Some(at) = next_up.pop_front() {
                if at == task || waiting.contains(&at) {
                    stepped.insert(Resolved {
                        context: at.0.clone(),
                        name: at.1.clone(),
                        kind: SymbolKind::Operation,
                    });
                }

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

                for (span, signature) in found.map(|uses| &uses.value_calls).into_iter().flatten() {
                    if self.signature_ports(signature).is_empty()
                        || !reported.insert((span.source.0, span.line, span.column))
                    {
                        continue;
                    }

                    let message = format!(
                        "a `{}` calls ports, and a call through one can't pause inside a task yet, as this one would in the task `{}`: call a named operation here, or take the ports out of `{}`",
                        signature.name, task.1, signature.name
                    );

                    messages.push((message, *span));
                }

                let Some(node) = nodes.get(&at) else {
                    continue;
                };

                for (next, step) in &node.steps {
                    if runs(&nodes, next, *step) && seen.insert(next.clone()) {
                        next_up.push_back(next.clone());
                    }
                }
            }
        }

        self.facts.stepped = stepped;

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

                if !uses.spawns.is_empty() || uses.waits || !uses.value_calls.is_empty() {
                    found.insert((owner.clone(), operation.name), uses);
                }
            }
        }

        found
    }
}

/// Whether `step` from one declaration to `next` runs `next` as an
/// operation.
fn runs(nodes: &HashMap<Declaration, Node>, next: &Declaration, step: Step) -> bool {
    step == Step::Calls
        && nodes
            .get(next)
            .is_some_and(|n| n.kind == SymbolKind::Operation)
}

/// Every operation that calls a port or a channel, or calls another
/// operation that does, however far along.
fn waiting_operations(
    uses: &HashMap<Declaration, Uses>,
    nodes: &HashMap<Declaration, Node>,
) -> HashSet<Declaration> {
    let mut waiting: HashSet<Declaration> = (uses.iter())
        .filter(|(_, uses)| uses.waits)
        .map(|(operation, _)| operation.clone())
        .collect();

    loop {
        let more: Vec<Declaration> = (nodes.iter())
            .filter(|(at, node)| node.kind == SymbolKind::Operation && !waiting.contains(*at))
            .filter(|(_, node)| {
                (node.steps.iter())
                    .any(|(next, step)| runs(nodes, next, *step) && waiting.contains(next))
            })
            .map(|(at, _)| at.clone())
            .collect();

        if more.is_empty() {
            return waiting;
        }

        waiting.extend(more);
    }
}

/// Adds where `value`, however deep, spawns a task, and whether it calls a
/// port or a channel.
fn uses_in(facts: &Facts, value: &Expr, uses: &mut Uses) {
    let mut waiting = vec![value];

    while let Some(value) = waiting.pop() {
        if let Some(crate::facts::Meaning::CallValue(signature)) = facts.meanings.get(&value.id) {
            uses.value_calls.push((value.span, signature.clone()));
        }

        match &value.kind {
            ExprKind::Spawn(_) => uses.spawns.push(value.span),
            ExprKind::Call(callee, _) => {
                if let ExprKind::Field(receiver, _) = &callee.kind {
                    if matches!(facts.type_of(receiver.id), Type::Channel(_) | Type::Port(_)) {
                        uses.waits = true;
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
