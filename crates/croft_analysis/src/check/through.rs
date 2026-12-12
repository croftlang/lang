//! Calls through a value of a signature, for the rule against calls that
//! come back round. Such a call counts as a call to each function the value
//! can hold there: the one named or the lambda written, when the value is
//! given straight to the parameter it's called through, followed from
//! caller to caller, and every function given as that signature anywhere
//! when it can't be told.

use std::collections::{HashMap, HashSet};

use croft_syntax::ast::{Expr, ExprKind, FunctionDecl, Statement};

use super::body::children;
use super::recursion::{add_step, Declaration, Node, Step};
use super::Checker;
use crate::facts::Meaning;
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

/// What a value of a signature holds where it's given or called, as far as
/// can be told.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Held {
    /// A function or operation named, or a lambda written as a value.
    Function(Declaration),
    /// Whatever the callers of a function give its parameter at this place.
    Parameter(Declaration, usize),
    /// Anything given as the signature.
    Unknown,
}

/// What the program does with values of signatures, gathered from every
/// body.
#[derive(Default)]
struct Uses {
    /// Each call through a value: the declaration it's in, the signature,
    /// and what the value holds.
    calls: Vec<(Declaration, Resolved, Held)>,
    /// What each call gives a function's parameter that takes a signature.
    given: HashMap<(Declaration, usize), Vec<Held>>,
    /// Every function and lambda given as each signature.
    every: HashMap<Resolved, HashSet<Declaration>>,
}

/// A body being read: its declaration and its parameters' names, where
/// they're written, so a value read from one is known to be that parameter.
struct Owner<'d> {
    at: Declaration,
    parameters: Vec<&'d croft_syntax::ast::Identifier>,
}

impl<'a> Checker<'a> {
    /// Adds a step from each declaration that calls through a value of a
    /// signature to each function the value can hold there, and a node for
    /// each lambda given as a value, which runs where it's called.
    pub(super) fn add_steps_through_values(&self, nodes: &mut HashMap<Declaration, Node>) {
        let mut uses = Uses::default();

        for context in self.program.contexts.values() {
            let owner_name = &context.name.name;

            let functions = (context.functions.iter())
                .filter(|f| f.type_parameters.is_empty())
                .map(|f| (f.name.name.clone(), f));

            let members = context.aggregates.iter().flat_map(|aggregate| {
                (aggregate.commands.iter().chain(&aggregate.factories))
                    .map(move |f| (format!("{}.{}", aggregate.name.name, f.name.name), f))
            });

            for (name, function) in functions.chain(members) {
                let owner = Owner {
                    at: (owner_name.clone(), name),
                    parameters: parameter_names(function),
                };

                for value in function.preconditions.iter().chain(&function.body) {
                    self.uses_in(&owner, value, nodes, &mut uses);
                }
            }

            for constant in &context.consts {
                let owner = Owner {
                    at: (owner_name.clone(), constant.name.name.clone()),
                    parameters: Vec::new(),
                };

                self.uses_in(&owner, &constant.value, nodes, &mut uses);
            }
        }

        for (at, signature, held) in &uses.calls {
            let mut targets = HashSet::new();
            let mut seen = HashSet::new();
            uses.reach(held, signature, &mut seen, &mut targets);

            let mut targets: Vec<Declaration> = targets.into_iter().collect();
            targets.sort();

            if let Some(node) = nodes.get_mut(at) {
                for target in targets {
                    add_step(&mut node.steps, target, Step::Through);
                }
            }
        }
    }

    /// Gathers the calls through values, the values given to parameters and
    /// the functions given as each signature in `value`, read as part of
    /// `owner`. A lambda given as a value gets a node of its own and is read
    /// as its own owner.
    fn uses_in(
        &self,
        owner: &Owner,
        value: &Expr,
        nodes: &mut HashMap<Declaration, Node>,
        uses: &mut Uses,
    ) {
        let mut waiting = vec![value];

        while let Some(value) = waiting.pop() {
            match self.facts.meanings.get(&value.id) {
                Some(Meaning::FunctionValue(function, signature)) => {
                    let named = (function.context.clone(), function.name.clone());
                    (uses.every.entry(signature.clone()).or_default()).insert(named);
                }
                Some(Meaning::LambdaValue(signature)) => {
                    let lambda = lambda_declaration(&owner.at.0, value);
                    (uses.every.entry(signature.clone()).or_default()).insert(lambda.clone());

                    if let ExprKind::Lambda(_, body) = &value.kind {
                        self.add_lambda_node(&lambda, value, body, nodes, uses);
                    }

                    continue;
                }
                Some(Meaning::CallValue(signature)) => {
                    if let ExprKind::Call(callee, _) = &value.kind {
                        let held = self.held_by(owner, callee);
                        uses.calls.push((owner.at.clone(), signature.clone(), held));
                    }
                }
                Some(Meaning::Declared(function))
                    if matches!(
                        function.kind,
                        SymbolKind::Function | SymbolKind::Translation | SymbolKind::Operation
                    ) =>
                {
                    if let ExprKind::Call(_, arguments) = &value.kind {
                        self.note_given(owner, function, arguments, uses);
                    }
                }
                _ => {}
            }

            waiting.extend(inside(value).into_iter().rev());
        }
    }

    /// Adds the node for a lambda given as a value, with what its body
    /// leads to running, and reads its body as its own.
    fn add_lambda_node(
        &self,
        lambda: &Declaration,
        value: &Expr,
        body: &Expr,
        nodes: &mut HashMap<Declaration, Node>,
        uses: &mut Uses,
    ) {
        let found = Resolved {
            context: lambda.0.clone(),
            name: lambda.1.clone(),
            kind: SymbolKind::Function,
        };

        let scope = super::Scope {
            context: &self.program.contexts[&found.context],
            aggregate: None,
            service: None,
            arguments: &[],
            instance: None,
        };

        let mut steps = Vec::new();
        self.steps_in(&scope, body, &mut steps);

        let node = Node {
            kind: SymbolKind::Function,
            span: value.span,
            steps,
        };

        nodes.insert(lambda.clone(), node);

        let owner = Owner {
            at: lambda.clone(),
            parameters: Vec::new(),
        };

        self.uses_in(&owner, body, nodes, uses);
    }

    /// Notes what a call to `function` gives each of its parameters that
    /// takes a signature.
    fn note_given(
        &self,
        owner: &Owner,
        function: &Resolved,
        arguments: &[croft_syntax::ast::Argument],
        uses: &mut Uses,
    ) {
        let declared = (self.program.contexts.get(&function.context))
            .and_then(|c| c.functions.iter().find(|f| f.name.name == function.name));

        let Some(declared) = declared else {
            return;
        };

        let names = parameter_names(declared);
        let at = (function.context.clone(), function.name.clone());

        for (position, argument) in arguments.iter().enumerate() {
            if !matches!(self.facts.type_of(argument.value.id), Type::Signature(_)) {
                continue;
            }

            let index = match &argument.name {
                Some(name) => names.iter().position(|n| n.name == name.name),
                None => Some(position),
            };

            if let Some(index) = index {
                let held = self.held_by(owner, &argument.value);
                uses.given
                    .entry((at.clone(), index))
                    .or_default()
                    .push(held);
            }
        }
    }

    /// What `value` holds, as far as can be told: the function it names,
    /// the lambda it is, or the parameter of `owner` it reads.
    fn held_by(&self, owner: &Owner, value: &Expr) -> Held {
        match (self.facts.meanings.get(&value.id), &value.kind) {
            (Some(Meaning::FunctionValue(function, _)), _) => {
                Held::Function((function.context.clone(), function.name.clone()))
            }
            (Some(Meaning::LambdaValue(_)), _) => {
                Held::Function(lambda_declaration(&owner.at.0, value))
            }
            (Some(Meaning::Local), ExprKind::Name(_)) => {
                let defined = (self.facts.locals.iter())
                    .find(|local| local.span == value.span)
                    .and_then(|local| local.defined);

                let index = defined.and_then(|defined| {
                    (owner.parameters.iter()).position(|parameter| parameter.span == defined)
                });

                match index {
                    Some(index) => Held::Parameter(owner.at.clone(), index),
                    None => Held::Unknown,
                }
            }
            _ => Held::Unknown,
        }
    }
}

impl Uses {
    /// Adds each function `held` can be, as a value of `signature`, to
    /// `targets`. `seen` keeps a parameter passed round a circle of calls
    /// from being followed twice.
    fn reach(
        &self,
        held: &Held,
        signature: &Resolved,
        seen: &mut HashSet<Held>,
        targets: &mut HashSet<Declaration>,
    ) {
        if !seen.insert(held.clone()) {
            return;
        }

        match held {
            Held::Function(function) => {
                targets.insert(function.clone());
            }
            Held::Parameter(function, index) => {
                for given in self
                    .given
                    .get(&(function.clone(), *index))
                    .into_iter()
                    .flatten()
                {
                    self.reach(given, signature, seen, targets);
                }
            }
            Held::Unknown => {
                targets.extend(self.every.get(signature).into_iter().flatten().cloned());
            }
        }
    }
}

/// The name a lambda given as a value goes by in the call graph, from
/// where it's written.
fn lambda_declaration(context: &str, lambda: &Expr) -> Declaration {
    let span = lambda.span;

    (
        context.to_string(),
        format!("the lambda at line {}, column {}", span.line, span.column),
    )
}

/// The names of a function's parameters, where they're written.
fn parameter_names(function: &FunctionDecl) -> Vec<&croft_syntax::ast::Identifier> {
    (function.parameters.iter().flatten())
        .map(|parameter| &parameter.name)
        .collect()
}

/// The expressions straight inside `value`, the lines of a block included.
fn inside(value: &Expr) -> Vec<&Expr> {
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

    inside
}
