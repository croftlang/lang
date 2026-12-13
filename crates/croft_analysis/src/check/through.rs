//! Calls through a value of a named signature, for the rule against calls
//! that come back round. Such a call counts as a call to each function the
//! value can hold there, as far as that can be told: the function named or
//! the lambda written, what a list, constant or field of a value was given
//! anywhere, and, for a parameter, what each caller passes. A call through a
//! parameter counts as made by the caller that passed the function, since
//! that's the frame the function runs above. What can't be told counts as
//! every function given as that named signature anywhere.

use std::collections::{HashMap, HashSet};

use croft_syntax::ast::{Argument, Expr, ExprId, ExprKind, FunctionDecl, Pattern, Statement};
use croft_syntax::Span;

use super::body::children;
use super::recursion::{add_step, Declaration, Node, Step};
use super::Checker;
use crate::facts::Meaning;
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

/// Where a place in the source is, to key the names bound there.
type Place = (u32, u32, u32);

/// A function run through a value: the declaration whose frame it runs
/// above, the function, and the functions it was passed through between.
/// The last is the list a chain runs, when the function is one of its items
/// or its end, so up to that list's length of items can be on the stack
/// below it.
pub(super) type Through = (Declaration, Declaration, Vec<Declaration>, Option<ExprId>);

/// Each list run as a chain whose items are known, by where the list is
/// written: every list it can be, each as the functions in it, in order.
pub(super) type ChainLists = HashMap<ExprId, Vec<Vec<Declaration>>>;

/// A field of a value or variant: the type's context and name, and the field.
type FieldKey = (String, String, String);

/// What a value of a named signature can hold, as far as can be told.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Held {
    /// A function or operation named, or a lambda written as a value.
    Function(Declaration),
    /// Whatever the callers of a function give its parameter at this place.
    Parameter(Declaration, usize),
    /// Whatever a field of a value or variant is given anywhere.
    Field(FieldKey),
    /// Any of these.
    Many(Vec<Held>),
    /// Anything given as the named signature.
    Unknown,
}

/// What the program does with values of named signatures, gathered from
/// every body.
#[derive(Default)]
struct Uses {
    /// Each call through a value: the declaration it's in, the named
    /// signature, and what the value holds.
    calls: Vec<(Declaration, Resolved, Held, Option<ExprId>)>,
    /// What each call gives a function's parameter, with the caller.
    given: HashMap<(Declaration, usize), Vec<(Declaration, Held)>>,
    /// What each field of a value or variant is given anywhere.
    fields: HashMap<FieldKey, Vec<Held>>,
    /// Every function and lambda given as each named signature.
    every: HashMap<Resolved, HashSet<Declaration>>,
    /// What each local name holds, by where it's bound.
    bound: HashMap<Place, Held>,
}

/// A body being read: its declaration and its parameters' names, where
/// they're written, so a value read from one is known to be that parameter.
struct Owner<'d> {
    at: Declaration,
    parameters: Vec<&'d croft_syntax::ast::Identifier>,
}

impl<'a> Checker<'a> {
    /// Adds a step from each declaration that runs a function through a
    /// value of a named signature to each function the value can hold, and
    /// a node for each lambda given as a value, which runs where it's
    /// called.
    pub(super) fn add_steps_through_values(
        &self,
        nodes: &mut HashMap<Declaration, Node>,
    ) -> (Vec<Through>, ChainLists) {
        let mut uses = Uses::default();

        for context in self.program.contexts.values() {
            let owner_name = &context.name.name;

            for value in &context.values {
                let Some(found) = self.lookup(owner_name, &value.name.name) else {
                    continue;
                };

                for field in &value.fields {
                    if let Some(given) = &field.value {
                        let owner = Owner {
                            at: (owner_name.clone(), value.name.name.clone()),
                            parameters: Vec::new(),
                        };

                        let held = self.held_by(&owner, given, &uses).without_parameters();
                        let key = field_key(&found, &field.name.name);
                        uses.fields.entry(key).or_default().push(held);
                    }
                }
            }

            for constant in &context.consts {
                let owner = Owner {
                    at: (owner_name.clone(), constant.name.name.clone()),
                    parameters: Vec::new(),
                };

                self.uses_in(&owner, &constant.value, nodes, &mut uses);
            }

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
        }

        let mut steps = Vec::new();
        let mut lists = ChainLists::new();

        for (at, signature, held, chain) in &uses.calls {
            let mut seen = HashSet::new();
            let mut found = Vec::new();
            uses.attribute(at, held, signature, &[], &mut seen, &mut found);

            for (from, to, via, _) in found {
                steps.push((from, to, via, *chain));
            }

            if let Some(list) = chain {
                if let Some(held_lists) = uses.lists(held, &mut HashSet::new()) {
                    lists.insert(*list, held_lists);
                }
            }
        }

        steps.sort_by(|a, b| (&a.0, &a.1, &a.2).cmp(&(&b.0, &b.1, &b.2)));
        steps.dedup();

        for (from, to, ..) in &steps {
            if let Some(node) = nodes.get_mut(from) {
                add_step(&mut node.steps, to.clone(), Step::Through);
            }
        }

        (steps, lists)
    }

    /// Gathers the calls through values, the values given to parameters and
    /// fields, the names bound, and the functions given as each named
    /// signature in `value`, read as part of `owner`. A lambda given as a
    /// value gets a node of its own and is read as its own owner.
    fn uses_in(
        &self,
        owner: &Owner,
        value: &Expr,
        nodes: &mut HashMap<Declaration, Node>,
        uses: &mut Uses,
    ) {
        let mut waiting = vec![value];

        while let Some(value) = waiting.pop() {
            self.bind_names(owner, value, uses);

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
                        let held = self.held_by(owner, callee, uses);
                        uses.calls
                            .push((owner.at.clone(), signature.clone(), held, None));
                    }
                }
                // A chain runs each of the list's items and its end. Calls
                // through `next` aren't counted: they never go deeper than
                // the list is long.
                Some(Meaning::RunChain(signature, end)) => {
                    if let ExprKind::Call(callee, arguments) = &value.kind {
                        if let (ExprKind::Field(list, _), Some(last)) =
                            (&callee.kind, arguments.last())
                        {
                            let items = self.held_by(owner, list, uses);
                            let chain = (owner.at.clone(), signature.clone(), items, Some(list.id));
                            uses.calls.push(chain);

                            let ending = self.held_by(owner, &last.value, uses);
                            uses.calls
                                .push((owner.at.clone(), end.clone(), ending, Some(list.id)));
                        }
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

            self.note_fields(owner, value, uses);

            waiting.extend(inside(value).into_iter().rev());
        }
    }

    /// Notes what the names `value` binds hold: the `let`s of a block, a
    /// list method's lambda's item, and the names a `match` binds, which
    /// hold what the list or value they come from does.
    fn bind_names(&self, owner: &Owner, value: &Expr, uses: &mut Uses) {
        match &value.kind {
            ExprKind::Block(statements) => {
                for statement in statements {
                    if let Statement::Let { name, value, .. } = statement {
                        let held = self.held_by(owner, value, uses);
                        uses.bound.insert(place(name.span), held);
                    }
                }
            }
            ExprKind::Call(callee, arguments) => {
                let ExprKind::Field(receiver, method) = &callee.kind else {
                    return;
                };

                let held = self.held_by(owner, receiver, uses);

                for argument in arguments {
                    let ExprKind::Lambda(parameters, _) = &argument.value.kind else {
                        continue;
                    };

                    // A fold's first parameter is what it's built so far.
                    let (built, items) = match method.name.as_str() {
                        "fold" => (parameters.first(), parameters.get(1..).unwrap_or(&[])),
                        _ => (None, &parameters[..]),
                    };

                    for parameter in items {
                        uses.bound.insert(place(parameter.span), held.clone());
                    }

                    if let Some(built) = built {
                        uses.bound.insert(place(built.span), Held::Unknown);
                    }
                }
            }
            ExprKind::Match(subject, arms) => {
                let held = self.held_by(owner, subject, uses);

                for arm in arms {
                    let mut names = Vec::new();
                    bound_names(&arm.pattern, &mut names);

                    for name in names {
                        uses.bound.insert(place(name), held.clone());
                    }
                }
            }
            _ => {}
        }
    }

    /// Notes what a record or `with` gives each of its fields.
    fn note_fields(&self, owner: &Owner, value: &Expr, uses: &mut Uses) {
        let (ExprKind::Record(_, fields) | ExprKind::With(_, fields)) = &value.kind else {
            return;
        };

        let Type::Named(found) = self.facts.type_of(value.id) else {
            return;
        };

        for field in fields {
            let held = match &field.value {
                Some(given) => self.held_by(owner, given, uses).without_parameters(),
                None => Held::Unknown,
            };

            let key = field_key(found, &field.name.name);
            uses.fields.entry(key).or_default().push(held);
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
        let scope = super::Scope {
            context: &self.program.contexts[&lambda.0],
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

    /// Notes what a call to `function` gives each of its parameters, with
    /// the caller.
    fn note_given(
        &self,
        owner: &Owner,
        function: &Resolved,
        arguments: &[Argument],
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
            let index = match &argument.name {
                Some(name) => names.iter().position(|n| n.name == name.name),
                None => Some(position),
            };

            if let Some(index) = index {
                let held = self.held_by(owner, &argument.value, uses);
                let given = uses.given.entry((at.clone(), index)).or_default();
                given.push((owner.at.clone(), held));
            }
        }
    }

    /// What `value` holds, as far as can be told: the function it names,
    /// the lambda it is, the items of a list written out, what a constant,
    /// field or local name holds, or the parameter of `owner` it reads. A
    /// method or built-in that takes a value out of a list, option or
    /// result holds what that does.
    fn held_by(&self, owner: &Owner, value: &Expr, uses: &Uses) -> Held {
        match (self.facts.meanings.get(&value.id), &value.kind) {
            (Some(Meaning::FunctionValue(function, _)), _) => {
                Held::Function((function.context.clone(), function.name.clone()))
            }
            (Some(Meaning::LambdaValue(_)), _) => {
                Held::Function(lambda_declaration(&owner.at.0, value))
            }
            (Some(Meaning::Const(constant)), _) => self.constant_holds(constant, uses),
            (Some(Meaning::Local), ExprKind::Name(_)) => self.local_holds(owner, value, uses),
            (Some(Meaning::Property), ExprKind::Field(receiver, field)) => {
                match self.facts.type_of(receiver.id) {
                    Type::Named(found) => Held::Field(field_key(found, &field.name)),
                    _ => Held::Unknown,
                }
            }
            (_, ExprKind::List(items)) => {
                Held::Many(items.iter().map(|i| self.held_by(owner, i, uses)).collect())
            }
            (Some(Meaning::Method), ExprKind::Call(callee, arguments)) => {
                let ExprKind::Field(receiver, _) = &callee.kind else {
                    return Held::Unknown;
                };

                let mut held = vec![self.held_by(owner, receiver, uses)];

                for argument in arguments {
                    if !matches!(argument.value.kind, ExprKind::Lambda(..)) {
                        held.push(self.held_by(owner, &argument.value, uses));
                    }
                }

                Held::Many(held)
            }
            (Some(Meaning::Builtin(_)), ExprKind::Call(_, arguments)) => Held::Many(
                (arguments.iter())
                    .map(|a| self.held_by(owner, &a.value, uses))
                    .collect(),
            ),
            (_, ExprKind::Block(statements)) => match statements.last() {
                Some(Statement::Expr(last)) => self.held_by(owner, last, uses),
                _ => Held::Unknown,
            },
            _ => Held::Unknown,
        }
    }

    /// What a local name holds: what its `let`, lambda or `match` gave it,
    /// or the parameter of `owner` it is.
    fn local_holds(&self, owner: &Owner, value: &Expr, uses: &Uses) -> Held {
        let defined = (self.facts.locals.iter())
            .find(|local| local.span == value.span)
            .and_then(|local| local.defined);

        let Some(defined) = defined else {
            return Held::Unknown;
        };

        if let Some(held) = uses.bound.get(&place(defined)) {
            return held.clone();
        }

        let index = (owner.parameters.iter()).position(|parameter| parameter.span == defined);

        match index {
            Some(index) => Held::Parameter(owner.at.clone(), index),
            None => Held::Unknown,
        }
    }

    /// What a constant holds: what its value does.
    fn constant_holds(&self, constant: &Resolved, uses: &Uses) -> Held {
        let declared = (self.program.contexts.get(&constant.context))
            .and_then(|c| c.consts.iter().find(|k| k.name.name == constant.name));

        let Some(declared) = declared else {
            return Held::Unknown;
        };

        let owner = Owner {
            at: (constant.context.clone(), constant.name.clone()),
            parameters: Vec::new(),
        };

        self.held_by(&owner, &declared.value, uses)
    }
}

impl Held {
    /// The same, with any parameter taken as unknown: a field given a
    /// parameter's value can be read anywhere, far from that call.
    fn without_parameters(self) -> Held {
        match self {
            Held::Parameter(..) => Held::Unknown,
            Held::Many(held) => {
                Held::Many(held.into_iter().map(Held::without_parameters).collect())
            }
            other => other,
        }
    }
}

impl Uses {
    /// Adds a step from `at` to each function `held` can be, as a value of
    /// `signature`. A parameter's functions are run by the caller that
    /// passed them, so the step goes from that caller. `seen` keeps a value
    /// passed round a circle from being followed twice.
    /// Every list a value can be, each as the functions in it in order,
    /// when each is a list written out of named functions and lambdas, or
    /// `None` when one isn't known.
    fn lists(&self, held: &Held, seen: &mut HashSet<Held>) -> Option<Vec<Vec<Declaration>>> {
        if !seen.insert(held.clone()) {
            return Some(Vec::new());
        }

        let mut lists = Vec::new();

        let mut add = |given: &Held, seen: &mut HashSet<Held>| -> Option<()> {
            lists.extend(self.lists(given, seen)?);
            Some(())
        };

        match held {
            Held::Many(items) => {
                let functions: Option<Vec<Declaration>> = (items.iter())
                    .map(|item| match item {
                        Held::Function(function) => Some(function.clone()),
                        _ => None,
                    })
                    .collect();

                lists.push(functions?);
            }
            Held::Field(key) => {
                for given in self.fields.get(key).into_iter().flatten() {
                    add(given, seen)?;
                }
            }
            Held::Parameter(function, index) => {
                let given = self.given.get(&(function.clone(), *index));

                for (_, given) in given.into_iter().flatten() {
                    add(given, seen)?;
                }
            }
            Held::Function(_) | Held::Unknown => return None,
        }

        Some(lists)
    }

    /// `via` is the functions the value was passed through to get from
    /// `at` to where it's called, outermost first.
    fn attribute(
        &self,
        at: &Declaration,
        held: &Held,
        signature: &Resolved,
        via: &[Declaration],
        seen: &mut HashSet<(Declaration, Held)>,
        steps: &mut Vec<Through>,
    ) {
        if !seen.insert((at.clone(), held.clone())) {
            return;
        }

        match held {
            Held::Function(function) => {
                steps.push((at.clone(), function.clone(), via.to_vec(), None))
            }
            Held::Many(held) => {
                for one in held {
                    self.attribute(at, one, signature, via, seen, steps);
                }
            }
            Held::Field(key) => {
                for given in self.fields.get(key).into_iter().flatten() {
                    self.attribute(at, given, signature, via, seen, steps);
                }
            }
            Held::Parameter(function, index) => {
                let given = self.given.get(&(function.clone(), *index));
                let mut further = vec![function.clone()];
                further.extend(via.iter().cloned());

                for (caller, held) in given.into_iter().flatten() {
                    self.attribute(caller, held, signature, &further, seen, steps);
                }
            }
            Held::Unknown => {
                for function in self.every.get(signature).into_iter().flatten() {
                    steps.push((at.clone(), function.clone(), via.to_vec(), None));
                }
            }
        }
    }
}

/// The key for the field `field` of the value or variant `found`.
fn field_key(found: &Resolved, field: &str) -> FieldKey {
    (found.context.clone(), found.name.clone(), field.to_string())
}

/// Where `span` is, as a key.
fn place(span: Span) -> Place {
    (span.source.0, span.line, span.column)
}

/// Where each plain name a pattern binds is written.
fn bound_names(pattern: &Pattern, names: &mut Vec<Span>) {
    if let Some(name) = pattern.plain_name() {
        names.push(name.span);
        return;
    }

    for inner in &pattern.arguments {
        bound_names(inner, names);
    }

    for field in pattern.fields.iter().flatten() {
        bound_names(&field.pattern, names);
    }
}

/// The name a lambda given as a value goes by in the call graph: its
/// file, line and column, as code generation names its function.
/// `lambda_place` turns it back into words for messages.
fn lambda_declaration(context: &str, lambda: &Expr) -> Declaration {
    let span = lambda.span;

    (
        context.to_string(),
        format!("lambda_{}_{}_{}", span.source.0, span.line, span.column),
    )
}

/// How a message names a lambda given as a value, `the lambda at line 4,
/// column 12`, from the name `lambda_declaration` gives it, or `None` for
/// any other name.
pub(super) fn lambda_place(name: &str) -> Option<String> {
    let mut parts = name.strip_prefix("lambda_")?.split('_');
    let (_, line, column) = (parts.next()?, parts.next()?, parts.next()?);

    Some(format!("the lambda at line {line}, column {column}"))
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
