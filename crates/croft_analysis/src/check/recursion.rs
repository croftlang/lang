//! Calls that come back round to where they started. Each call needs room
//! on the stack until it ends, so a function that calls itself, directly or
//! through others, needs room no one can work out before it runs. Croft
//! gives every program a stack of known size instead, so that's an error,
//! and a loop does the same work. Calls count however they're made: by
//! name, inside a lambda, by a constraint a parameter or field uses, by
//! making a value or variant whose fields have constraints, or by issuing a
//! command.
//!
//! A constant on the way has no value instead. Circles made only of
//! constants and constraints are reported on their own, as is a type that
//! holds itself.

use std::collections::{HashMap, HashSet};

use croft_syntax::ast::{ConstraintUse, Expr, ExprId, ExprKind, Field, FunctionDecl, Invariant};
use croft_syntax::ast::{Parameter, Statement};
use croft_syntax::Span;

use super::body::children;
use super::through::lambda_place;
use super::{Checker, Scope};
use crate::facts::Meaning;
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

/// A declaration that runs or is checked when it's used: the context
/// declaring it, and its name.
pub(super) type Declaration = (String, String);

/// How one declaration leads to running another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Step {
    /// A call by name, of a function, operation, factory or constraint.
    Calls,
    /// A constraint a parameter, field, `let` or loop counter uses, or a
    /// constant.
    Uses,
    /// `issue Light on room`.
    Issues,
    /// A record, `with`, single value or variant, whose fields' constraints
    /// and starting values are worked out as it's made.
    Makes,
    /// A call through a value of a signature, to a function the value can
    /// hold there.
    Through,
}

impl Step {
    /// The word for the step in a message, as in `odd` calls `even`.
    fn word(self) -> &'static str {
        match self {
            Step::Calls => "calls",
            Step::Uses => "uses",
            Step::Issues => "issues",
            Step::Makes => "makes",
            Step::Through => "may call",
        }
    }
}

/// One declaration of the call graph: its kind, where its name is written,
/// and what it leads to running, in the order written, once each.
pub(super) struct Node {
    pub(super) kind: SymbolKind,
    pub(super) span: Span,
    pub(super) steps: Vec<(Declaration, Step)>,
}

impl<'a> Checker<'a> {
    /// Reports each circle of calls once, at the first declaration written
    /// in it, naming every step. One that only calls into a circle isn't in
    /// it, so it isn't reported. Reads what bodies refer to, so it runs once
    /// they're checked.
    pub(super) fn check_recursion(&mut self) {
        let nodes = self.call_graph();

        let mut declared: Vec<&Declaration> = nodes.keys().collect();

        // Types come last, so a circle is named from a function or a
        // constraint in it. A generic instance comes after the user's own
        // declarations, and its template's place is reported once.
        declared.sort_by_key(|declaration| {
            let node = &nodes[*declaration];
            let span = node.span;

            (
                node.kind.is_type(),
                declaration.1.contains('<'),
                span.source.0,
                span.line,
                span.column,
                *declaration,
            )
        });

        let mut reported = HashSet::new();
        let mut places = HashSet::new();
        let mut messages = Vec::new();

        for declaration in declared {
            if reported.contains(declaration) {
                continue;
            }

            let Some(circle) = circle_from(declaration, &nodes) else {
                continue;
            };

            reported.extend(circle.iter().map(|(at, _)| at.clone()));

            let constant_or_constraint =
                |kind: SymbolKind| matches!(kind, SymbolKind::Const | SymbolKind::Constraint);

            if (circle.iter()).all(|(at, _)| constant_or_constraint(nodes[at].kind)) {
                continue;
            }

            let circle = starting_at_a_constant(circle, &nodes);
            let span = nodes[&circle[0].0].span;

            if places.insert((span.source.0, span.line, span.column)) {
                messages.push((circle_message(&circle, &nodes), span));
            }
        }

        for (message, span) in messages {
            self.error(message, span);
        }

        self.facts.constant_order = self.constant_order(&nodes);
        (self.facts.through, self.facts.chain_lists) = self.through_calls();
    }

    /// Every constant, each after the constants it reads, otherwise by
    /// context and name, from the call graph `nodes`.
    fn constant_order(&self, nodes: &HashMap<Declaration, Node>) -> Vec<Resolved> {
        let constants = self.all_of(SymbolKind::Const);

        let read: HashMap<Declaration, Vec<Declaration>> = (constants.iter())
            .map(|constant| {
                let declaration = (constant.context.clone(), constant.name.clone());
                (declaration, self.constants_read(constant, nodes))
            })
            .collect();

        let mut placed = HashSet::new();
        let mut order = Vec::new();

        for constant in &constants {
            let declaration = (constant.context.clone(), constant.name.clone());
            place_constant(&declaration, &read, &mut placed, &mut order);
        }

        (order.into_iter())
            .map(|(context, name)| self.named(&context, &name, SymbolKind::Const))
            .collect()
    }

    /// The other constants `constant` reads to be set: those its value and
    /// its constraints use, and those used by what they call or make, on
    /// any number of steps through the call graph `nodes`. Sorted by
    /// context and name.
    fn constants_read(
        &self,
        constant: &Resolved,
        nodes: &HashMap<Declaration, Node>,
    ) -> Vec<Declaration> {
        let declaration = (constant.context.clone(), constant.name.clone());
        let mut steps = (nodes.get(&declaration)).map_or_else(Vec::new, |node| node.steps.clone());

        // Its constraints are checked once it's set, and may read others.
        let context = &self.program.contexts[&constant.context];

        if let Some(written) = (context.consts.iter()).find(|c| c.name.name == constant.name) {
            let scope = self.scope_of(constant);
            self.constraint_steps(&scope, &written.constraints, &mut steps);
        }

        let mut waiting: Vec<Declaration> = steps.into_iter().map(|(at, _)| at).collect();
        let mut seen = HashSet::from([declaration]);
        let mut read = Vec::new();

        while let Some(at) = waiting.pop() {
            if !seen.insert(at.clone()) {
                continue;
            }

            match nodes.get(&at) {
                Some(node) if node.kind == SymbolKind::Const => read.push(at),
                Some(node) => waiting.extend(node.steps.iter().map(|(next, _)| next.clone())),
                None => {}
            }
        }

        read.sort();
        read
    }

    /// Every declaration that runs or is checked when used, and what each
    /// leads to running. Generic templates are left out: their instances
    /// stand for them.
    pub(super) fn call_graph(&self) -> HashMap<Declaration, Node> {
        let mut nodes = HashMap::new();

        for context in self.program.contexts.values() {
            let owner = &context.name.name;

            let mut add = |name: &str, kind: SymbolKind, span: Span, steps| {
                let node = Node { kind, span, steps };
                nodes.insert((owner.clone(), name.to_string()), node);
            };

            for constant in &context.consts {
                let found = self.named(owner, &constant.name.name, SymbolKind::Const);
                let steps = self.steps_in_values(&found, [&constant.value]);

                add(
                    &constant.name.name,
                    SymbolKind::Const,
                    constant.name.span,
                    steps,
                );
            }

            for constraint in &context.constraints {
                let name = &constraint.name.name;
                let found = self.named(owner, name, SymbolKind::Constraint);
                let scope = self.scope_of(&found);

                let mut steps = Vec::new();
                self.parameter_steps(&scope, &constraint.parameters, &mut steps);
                self.steps_in(&scope, &constraint.body, &mut steps);

                add(name, SymbolKind::Constraint, constraint.name.span, steps);
            }

            let functions = (context.functions.iter()).filter(|f| f.type_parameters.is_empty());

            for function in functions {
                let name = &function.name.name;

                let Some(found) = self.lookup(owner, name) else {
                    continue;
                };

                add(
                    name,
                    found.kind,
                    function.name.span,
                    self.function_steps(&found, function),
                );
            }

            for value in context
                .values
                .iter()
                .filter(|v| v.type_parameters.is_empty())
            {
                let found = self.named(owner, &value.name.name, SymbolKind::Value);
                let steps = self.type_steps(&found, &value.fields, &value.invariants);

                add(&value.name.name, SymbolKind::Value, value.name.span, steps);
            }

            for enum_decl in &context.enums {
                let found = self.named(owner, &enum_decl.name.name, SymbolKind::Enum);

                for variant in &enum_decl.variants {
                    let name = format!("{}.{}", enum_decl.name.name, variant.name.name);
                    let steps = self.type_steps(&found, &variant.fields, &[]);

                    add(&name, SymbolKind::Enum, variant.name.span, steps);
                }
            }

            for error in &context.errors {
                let found = self.named(owner, &error.name.name, SymbolKind::Error);
                let steps = self.type_steps(&found, &error.fields, &[]);

                add(&error.name.name, SymbolKind::Error, error.name.span, steps);
            }

            for aggregate in &context.aggregates {
                let name = &aggregate.name.name;
                let found = self.named(owner, name, SymbolKind::Aggregate);
                let steps = self.type_steps(&found, &aggregate.fields, &aggregate.invariants);

                add(name, SymbolKind::Aggregate, aggregate.name.span, steps);

                let records = (aggregate.entities.iter())
                    .map(|entity| (&entity.name, SymbolKind::Entity, &entity.fields[..]))
                    .chain(
                        (aggregate.errors.iter())
                            .map(|e| (&e.name, SymbolKind::Error, &e.fields[..])),
                    )
                    .chain(
                        (aggregate.events.iter())
                            .map(|e| (&e.name, SymbolKind::Event, &e.fields[..])),
                    );

                for (member, kind, fields) in records {
                    let member_name = format!("{name}.{}", member.name);
                    let found = self.named(owner, &member_name, kind);
                    let steps = self.type_steps(&found, fields, &[]);

                    add(&member_name, kind, member.span, steps);
                }

                let commands = (aggregate.commands.iter()).map(|c| (c, SymbolKind::Command));
                let factories = (aggregate.factories.iter()).map(|f| (f, SymbolKind::Factory));

                for (function, kind) in commands.chain(factories) {
                    let member_name = format!("{name}.{}", function.name.name);
                    let found = self.named(owner, &member_name, kind);
                    let steps = self.function_steps(&found, function);

                    add(&member_name, kind, function.name.span, steps);
                }
            }
        }

        let _ = self.add_steps_through_values(&mut nodes);

        nodes
    }

    /// Each function that can run through a value of a named signature,
    /// with the function whose frame it runs above and those in between,
    /// for code generation to count in the program's stack.
    pub(super) fn through_calls(
        &self,
    ) -> (
        Vec<crate::facts::ThroughCall>,
        HashMap<ExprId, Vec<Vec<Resolved>>>,
    ) {
        let mut nodes = self.call_graph();
        let (found, lists) = self.add_steps_through_values(&mut nodes);

        let resolved = |(context, name): &Declaration| {
            let kind = (self.lookup(context, name)).map_or(SymbolKind::Function, |f| f.kind);

            Resolved {
                context: context.clone(),
                name: name.clone(),
                kind,
            }
        };

        let calls = (found.iter())
            .map(|(from, to, via, chain)| crate::facts::ThroughCall {
                from: resolved(from),
                to: resolved(to),
                via: via.iter().map(resolved).collect(),
                chain: *chain,
            })
            .collect();

        let lists = (lists.into_iter())
            .map(|(list, held)| {
                let held = held
                    .iter()
                    .map(|list| list.iter().map(resolved).collect())
                    .collect();
                (list, held)
            })
            .collect();

        (calls, lists)
    }

    /// `name` in `context`, declared as `kind`.
    fn named(&self, context: &str, name: &str, kind: SymbolKind) -> Resolved {
        Resolved {
            context: context.to_string(),
            name: name.to_string(),
            kind,
        }
    }

    /// What a function, operation, command or factory leads to running:
    /// the constraints its parameters and result use, its contract lines,
    /// and its body.
    fn function_steps(
        &self,
        found: &Resolved,
        function: &FunctionDecl,
    ) -> Vec<(Declaration, Step)> {
        let scope = self.scope_of(found);
        let mut steps = Vec::new();

        self.parameter_steps(&scope, function.parameters.iter().flatten(), &mut steps);
        self.constraint_steps(&scope, &function.return_constraints, &mut steps);

        for value in function.preconditions.iter().chain(&function.body) {
            self.steps_in(&scope, value, &mut steps);
        }

        steps
    }

    /// What making a value, entity, aggregate, error, event or variant
    /// leads to running: the constraints and starting values of its fields, and its
    /// invariants.
    fn type_steps(
        &self,
        found: &Resolved,
        fields: &[Field],
        invariants: &[Invariant],
    ) -> Vec<(Declaration, Step)> {
        let scope = self.scope_of(found);
        let mut steps = Vec::new();

        for field in fields {
            self.constraint_steps(&scope, &field.constraints, &mut steps);

            if let Some(value) = &field.value {
                self.steps_in(&scope, value, &mut steps);
            }
        }

        for invariant in invariants {
            self.constraint_steps(
                &scope,
                std::slice::from_ref(&invariant.constraint),
                &mut steps,
            );
        }

        steps
    }

    /// What the values of a declaration with no parameters lead to running.
    fn steps_in_values<'v>(
        &self,
        found: &Resolved,
        values: impl IntoIterator<Item = &'v Expr>,
    ) -> Vec<(Declaration, Step)> {
        let scope = self.scope_of(found);
        let mut steps = Vec::new();

        for value in values {
            self.steps_in(&scope, value, &mut steps);
        }

        steps
    }

    /// What the constraints on `parameters` lead to running.
    fn parameter_steps<'p>(
        &self,
        scope: &Scope,
        parameters: impl IntoIterator<Item = &'p Parameter>,
        steps: &mut Vec<(Declaration, Step)>,
    ) {
        for parameter in parameters {
            self.constraint_steps(scope, &parameter.constraints, steps);
        }
    }

    /// Each constraint in `uses` declared in Croft, looked up from `scope`,
    /// and what its arguments lead to running. Built-in ones such as
    /// `Range` call nothing.
    fn constraint_steps(
        &self,
        scope: &Scope,
        uses: &[ConstraintUse],
        steps: &mut Vec<(Declaration, Step)>,
    ) {
        for constraint in uses {
            let found = self.find_path(scope, &constraint.name);

            if let Some(found) = found.filter(|found| found.kind == SymbolKind::Constraint) {
                add_step(steps, (found.context, found.name), Step::Uses);
            }

            for value in constraint.arguments.iter().chain(&constraint.error) {
                self.steps_in(scope, value, steps);
            }
        }
    }

    /// What `value` leads to running anywhere inside it, lambdas included,
    /// added to `steps`. Constraint names in it are looked up from `scope`.
    pub(super) fn steps_in(
        &self,
        scope: &Scope,
        value: &Expr,
        steps: &mut Vec<(Declaration, Step)>,
    ) {
        let mut waiting = vec![value];

        while let Some(value) = waiting.pop() {
            // A lambda given as a value runs where it's called, so what it
            // runs is its own node's.
            if matches!(
                self.facts.meanings.get(&value.id),
                Some(Meaning::LambdaValue(_))
            ) {
                continue;
            }

            if let Some((found, step)) = self.step_at(value) {
                add_step(steps, found, step);
            }

            let mut inside = children(value);

            // An event's fields are filled where it's raised.
            if let ExprKind::Emit(path, _) = &value.kind {
                if let Some(event) = self.find_path(scope, path) {
                    add_step(steps, (event.context, event.name), Step::Makes);
                }
            }

            if let ExprKind::Loop(Some(counter), _) = &value.kind {
                self.constraint_steps(scope, &counter.constraints, steps);
            }

            if let ExprKind::Block(statements) = &value.kind {
                for statement in statements {
                    match statement {
                        Statement::Let {
                            constraints, value, ..
                        } => {
                            self.constraint_steps(scope, constraints, steps);
                            inside.push(value);
                        }
                        Statement::Set(_, value) | Statement::Expr(value) => inside.push(value),
                    }
                }
            }

            // Last first, so the first written is the first taken.
            waiting.extend(inside.into_iter().rev());
        }
    }

    /// What `value` itself runs, if anything: a call, a constant, a command
    /// issued, or a value or variant made.
    fn step_at(&self, value: &Expr) -> Option<(Declaration, Step)> {
        let named = |found: &Resolved| (found.context.clone(), found.name.clone());

        match (self.facts.meanings.get(&value.id), &value.kind) {
            (Some(Meaning::Const(found)), _) => Some((named(found), Step::Uses)),
            (Some(Meaning::Declared(found)), _) => match found.kind {
                SymbolKind::Function
                | SymbolKind::Translation
                | SymbolKind::Operation
                | SymbolKind::Factory
                | SymbolKind::Constraint => Some((named(found), Step::Calls)),
                SymbolKind::Value => Some((named(found), Step::Makes)),
                _ => None,
            },
            (Some(Meaning::Variant(_, _, Some(error))), _) => Some((named(error), Step::Makes)),
            (Some(Meaning::Variant(owner, variant, None)), _) => {
                let variant = format!("{}.{variant}", owner.name);

                Some(((owner.context.clone(), variant), Step::Makes))
            }
            (
                Some(Meaning::IssueByIdentity(aggregate) | Meaning::IssueOnValue(aggregate)),
                ExprKind::Issue(issue),
            ) => {
                let command = format!("{}.{}", aggregate.name, issue.command.name);

                Some(((aggregate.context.clone(), command), Step::Issues))
            }
            (_, ExprKind::Record(..) | ExprKind::With(..)) => match self.facts.type_of(value.id) {
                Type::Named(found) if found.kind.is_type() => Some((named(found), Step::Makes)),
                _ => None,
            },
            _ => None,
        }
    }
}

/// Adds `found` to `steps` unless it's there already.
pub(super) fn add_step(steps: &mut Vec<(Declaration, Step)>, found: Declaration, step: Step) {
    if !steps.iter().any(|(at, _)| *at == found) {
        steps.push((found, step));
    }
}

/// The way from `start` back to itself through what each declaration leads
/// to running, starting with `start`, each with the step to the next, or
/// `None` when there's none.
fn circle_from(
    start: &Declaration,
    nodes: &HashMap<Declaration, Node>,
) -> Option<Vec<(Declaration, Step)>> {
    /// Follows what `at` leads to, with `way` the steps taken from `start`
    /// so far, and gives back whether one leads back to `start`.
    fn follow(
        at: &Declaration,
        start: &Declaration,
        nodes: &HashMap<Declaration, Node>,
        way: &mut Vec<(Declaration, Step)>,
        seen: &mut HashSet<Declaration>,
    ) -> bool {
        let Some(node) = nodes.get(at) else {
            return false;
        };

        for (next, step) in &node.steps {
            way.push((at.clone(), *step));

            if next == start {
                return true;
            }

            if seen.insert(next.clone()) && follow(next, start, nodes, way, seen) {
                return true;
            }

            way.pop();
        }

        false
    }

    let mut way = Vec::new();
    let mut seen = HashSet::from([start.clone()]);

    follow(start, start, nodes, &mut way, &mut seen).then_some(way)
}

/// Adds `constant` to `order` after the constants it reads, as `read`
/// gives them, each placed the same way first. One already placed, or on
/// the way to being placed, stays where it is, so each comes once even
/// when constants' constraints read each other. Constants whose values
/// read each other are an error `croft check` reports.
fn place_constant(
    constant: &Declaration,
    read: &HashMap<Declaration, Vec<Declaration>>,
    placed: &mut HashSet<Declaration>,
    order: &mut Vec<Declaration>,
) {
    if !placed.insert(constant.clone()) {
        return;
    }

    for first in read.get(constant).into_iter().flatten() {
        place_constant(first, read, placed, order);
    }

    order.push(constant.clone());
}

/// `circle` turned to start at its first constant, if it has one: a
/// constant on the way has no value, which is what to tell the user.
fn starting_at_a_constant(
    mut circle: Vec<(Declaration, Step)>,
    nodes: &HashMap<Declaration, Node>,
) -> Vec<(Declaration, Step)> {
    let constant = (circle.iter()).position(|(at, _)| nodes[at].kind == SymbolKind::Const);

    if let Some(index) = constant {
        circle.rotate_left(index);
    }

    circle
}

/// What to tell the user about `circle`, each declaration with the step to
/// the next. Names from another context than the first are written in full.
fn circle_message(circle: &[(Declaration, Step)], nodes: &HashMap<Declaration, Node>) -> String {
    let ((context, first), first_step) = &circle[0];
    let kind = nodes[&circle[0].0].kind;

    let named = |(owner, name): &Declaration| {
        if let Some(lambda) = lambda_place(name) {
            return lambda;
        }

        if owner == context {
            return format!("`{name}`");
        }

        format!("`{owner}.{name}`")
    };

    let word = (kind.describe().split_once(' ')).map_or("function", |(_, word)| word);
    let (word, first) = match lambda_place(first) {
        Some(lambda) => (
            "lambda",
            lambda.trim_start_matches("the lambda ").to_string(),
        ),
        None => (word, first.clone()),
    };

    if circle.len() == 1 && *first_step == Step::Through {
        return format!(
            "{word} `{first}` may call itself, through a function it passes on that calls \
             what it's given, so the stack it needs has no known size, and every program's \
             stack needs one; use a loop instead"
        );
    }

    if circle.len() == 1 {
        return format!(
            "{word} `{first}` {} itself, so the stack it needs has no known size, \
             and every program's stack needs one; use a loop instead",
            first_step.word(),
        );
    }

    let mut steps = format!("{} {}", named(&circle[0].0), first_step.word());

    for (at, step) in &circle[1..] {
        steps.push_str(&format!(" {}, which {}", named(at), step.word()));
    }

    steps.push_str(&format!(" {}", named(&circle[0].0)));

    if kind == SymbolKind::Const {
        return format!(
            "{word} `{first}` goes round in a circle: {steps}, so it has no value; \
             write one of them without the one it uses"
        );
    }

    let through = match circle.iter().any(|(_, step)| *step == Step::Through) {
        true => ". A call through a named signature's value counts as a call to each function it can hold there",
        false => "",
    };

    format!(
        "{word} `{first}` goes round in a circle: {steps}, so the stack they need has no \
         known size, and every program's stack needs one; use a loop in one of them instead{through}"
    )
}
