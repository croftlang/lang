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
        let io = self.io_functions();
        let waiting = waiting_operations(&uses, &nodes, &io);

        let mut tasks: Vec<Declaration> = (self.facts.spawned.iter())
            .map(|task| (task.context.clone(), task.name.clone()))
            .collect();

        tasks.sort();

        let mut reported = HashSet::new();
        let mut messages = Vec::new();
        let mut stepped = HashSet::new();

        for task in tasks {
            // Each declaration the task reaches, and whether it reaches it
            // only through a value of a named signature, which runs straight
            // through without pausing, so it isn't written as a step.
            let mut seen = HashSet::from([(task.clone(), false)]);
            let mut next_up = VecDeque::from([(task.clone(), false)]);

            while let Some((at, straight)) = next_up.pop_front() {
                if !straight && (at == task || waiting.contains(&at)) {
                    stepped.insert(Resolved {
                        context: at.0.clone(),
                        name: at.1.clone(),
                        kind: SymbolKind::Function,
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

                let Some(node) = nodes.get(&at) else {
                    continue;
                };

                for (next, step) in &node.steps {
                    let reached = match step {
                        Step::Through => Some(true),
                        _ if straight => Some(true),
                        _ => runs(&io, next, *step).then_some(false),
                    };

                    if let Some(straight) = reached {
                        if seen.insert((next.clone(), straight)) {
                            next_up.push_back((next.clone(), straight));
                        }
                    }
                }
            }
        }

        self.facts.stepped = stepped;

        for (message, span) in messages {
            self.error(message, span);
        }
    }

    /// Every function that counts as `@io`, the only ones that can pause.
    fn io_functions(&self) -> HashSet<Declaration> {
        let mut io = HashSet::new();

        for context in self.program.contexts.values() {
            for function in &context.functions {
                if self.counts_as_io(&context.name.name, function) {
                    io.insert((context.name.name.clone(), function.name.name.clone()));
                }
            }
        }

        io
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

                if operation.kind != SymbolKind::Function || !self.counts_as_io(owner, function) {
                    continue;
                }

                let mut uses = Uses::default();

                if let Some(body) = &function.body {
                    uses_in(&self.facts, body, &mut uses);
                }

                if !uses.spawns.is_empty() || uses.waits {
                    found.insert((owner.clone(), operation.name), uses);
                }
            }
        }

        found
    }
}

/// Whether `step` from one declaration to `next` runs `next` as a function
/// that can pause, one of `io`.
fn runs(io: &HashSet<Declaration>, next: &Declaration, step: Step) -> bool {
    step == Step::Calls && io.contains(next)
}

/// Every operation that calls a port or a channel, or calls another
/// operation that does, however far along.
fn waiting_operations(
    uses: &HashMap<Declaration, Uses>,
    nodes: &HashMap<Declaration, Node>,
    io: &HashSet<Declaration>,
) -> HashSet<Declaration> {
    let mut waiting: HashSet<Declaration> = (uses.iter())
        .filter(|(_, uses)| uses.waits)
        .map(|(operation, _)| operation.clone())
        .collect();

    loop {
        let more: Vec<Declaration> = (nodes.iter())
            .filter(|(at, _)| io.contains(*at) && !waiting.contains(*at))
            .filter(|(_, node)| {
                (node.steps.iter())
                    .any(|(next, step)| runs(io, next, *step) && waiting.contains(next))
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
