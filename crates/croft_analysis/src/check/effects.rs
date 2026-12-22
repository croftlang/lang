//! Effects: which functions may reach the outside world. Functions are pure
//! unless marked `@io`. `main`, a target's `main`, every `@adapter` and
//! every `@task` count as marked without saying so. A constraint function
//! is always pure.

use std::collections::{HashMap, HashSet};

use croft_syntax::ast::{Expr, ExprKind, FunctionDecl, Statement};
use croft_syntax::Span;

use super::Checker;
use crate::facts::Meaning;
use crate::symbols::SymbolKind;
use crate::types::Resolved;

/// A function, by its module and name.
type Function = (String, String);

/// Each function's effects with where each is written, and whether it's
/// marked `@io` or counts as it.
type Effects = HashMap<Function, (Vec<(Effect, Span)>, bool)>;

/// Something a body does that reaches the outside world, or a call to a
/// function that may, in the order written.
#[derive(Debug, Clone)]
enum Effect {
    /// Calls the port function with this name.
    Port(String),
    /// Uses the channel with this name.
    Channel(String),
    /// Reads the module `let mut` with this name.
    Reads(String),
    /// Changes the module `let mut` with this name.
    Changes(String),
    /// Starts a task.
    Spawn,
    /// Calls through a value of an `@io` named signature.
    CallsIo(String),
    /// Calls `next`, which runs the rest of a chain. It becomes `CallsIo`
    /// when the chain's end is an `@io` named signature.
    CallsNext,
    /// Calls a function declared in Croft.
    Calls(Resolved),
}

impl<'a> Checker<'a> {
    /// Whether `function`, declared in `context`, may reach a port, a
    /// module's `let mut`, a channel or `spawn`.
    pub(crate) fn counts_as_io(&self, context: &str, function: &FunctionDecl) -> bool {
        function.is_marked_io() || self.is_entry(context, &function.name.name)
    }

    /// Whether `found` is a function with `@task` above it.
    pub(crate) fn is_task(&self, found: &crate::types::Resolved) -> bool {
        self.function_decl(found).is_some_and(|f| f.has("task"))
    }

    /// Whether the function `name` in `context` is where the program
    /// starts: the root module's `main`, or a function a target's `main`
    /// names in croft.toml.
    pub(crate) fn is_entry(&self, context: &str, name: &str) -> bool {
        let manifest = self.program.manifest.as_ref();
        let root = crate::packages::root_module(manifest);

        if context == root && name == "main" {
            return true;
        }

        let full = format!("{context}.{name}");

        (manifest.iter().flat_map(|m| &m.targets))
            .filter_map(|target| target.main.as_ref())
            .any(|main| main.name == full)
    }

    /// Each function that reaches a port, a module's `let mut`, a channel
    /// or `spawn`, itself or through what it calls, is `@io`, or counts as
    /// it. One that isn't is reported at the first thing it does that needs
    /// it. A task can't reach a module's `let mut`, since tasks share
    /// nothing but channels.
    pub(super) fn check_effects(&mut self) {
        let mut effects: Effects = HashMap::new();

        for context in self.program.contexts.values() {
            for function in &context.functions {
                if !function.type_parameters.is_empty() {
                    continue;
                }

                let mut found = Vec::new();
                let handles = self.handles(context, function);

                if let Some(body) = &function.body {
                    self.effects_in(body, &handles, &mut found);
                }

                // `next(...)` runs the rest of a chain, which is `@io` when
                // the chain's end is.
                let end = self.next_end(context, function);
                found.retain_mut(|(effect, _)| match effect {
                    Effect::CallsNext => match &end {
                        Some(end) if self.is_io_signature(end) => {
                            *effect = Effect::CallsIo(end.name.clone());
                            true
                        }
                        _ => false,
                    },
                    _ => true,
                });

                let marked = self.counts_as_io(&context.name.name, function);
                let key = (context.name.name.clone(), function.name.name.clone());
                effects.insert(key, (found, marked));
            }
        }

        // A constraint function is never `@io`: the compiler runs it to
        // check the values it knows, so anything it does that needs `@io`
        // is reported as a constraint's own mistake.
        let mut constraints = HashSet::new();

        for context in self.program.contexts.values() {
            for constraint in &context.constraints {
                let mut found = Vec::new();
                self.effects_in(&constraint.body, &HashMap::new(), &mut found);

                let key = (context.name.name.clone(), constraint.name.name.clone());
                constraints.insert(key.clone());
                effects.insert(key, (found, false));
            }
        }

        let needs = needs_io(&effects);
        let mut messages = Vec::new();

        let mut functions: Vec<&Function> = effects.keys().collect();
        functions.sort();

        for function in functions {
            let (found, marked) = &effects[function];

            if *marked || !needs.contains(function) {
                continue;
            }

            let first = (found.iter()).find(|(effect, _)| match effect {
                Effect::Calls(callee) => {
                    let key = (callee.context.clone(), callee.name.clone());
                    needs.contains(&key) || effects.get(&key).is_some_and(|(_, marked)| *marked)
                }
                _ => true,
            });

            let Some((effect, span)) = first else {
                continue;
            };

            let name = &function.1;

            let did = match effect {
                Effect::Port(port) => format!("calls `{port}`, a port"),
                Effect::Channel(channel) => format!("uses `{channel}`, a channel"),
                Effect::Reads(value) => format!("reads `{value}`, a module's `let mut`"),
                Effect::Changes(value) => format!("changes `{value}`, a module's `let mut`"),
                Effect::Spawn => "starts a task with `spawn`".to_string(),
                // Already read as `CallsIo` or dropped above.
                Effect::CallsNext => continue,
                Effect::CallsIo(signature) => {
                    format!("calls through a `{signature}`, which is `@io`")
                }
                Effect::Calls(callee) => {
                    let key = (callee.context.clone(), callee.name.clone());
                    let marked = effects.get(&key).is_some_and(|(_, marked)| *marked);
                    let what = if marked { "is" } else { "needs" };

                    format!("calls `{}`, which {what} `@io`", callee.name)
                }
            };

            let message = if constraints.contains(function) {
                format!(
                    "constraint function `{name}` {did}, but a constraint can't be `@io`: the \
                     compiler runs it to check the values it already knows, so its body must \
                     be pure"
                )
            } else if matches!(effect, Effect::Calls(_)) {
                format!("`{name}` {did}, so it needs `@io` too")
            } else {
                format!("`{name}` {did}, so it needs `@io`")
            };

            messages.push((message, *span));
        }

        messages.extend(self.task_state(&effects));

        for (message, span) in messages {
            self.error(message, span);
        }
    }

    /// What each task reaches that it can't: a module's `let mut`, in its
    /// own body or in any function it calls.
    fn task_state(&self, effects: &Effects) -> Vec<(String, Span)> {
        let mut messages = Vec::new();

        for context in self.program.contexts.values() {
            for task in context.functions.iter().filter(|f| f.has("task")) {
                let start = (context.name.name.clone(), task.name.name.clone());
                let mut seen = HashSet::from([start.clone()]);
                let mut waiting = vec![start];

                while let Some(at) = waiting.pop() {
                    let Some((found, _)) = effects.get(&at) else {
                        continue;
                    };

                    for (effect, _) in found {
                        let value = match effect {
                            Effect::Reads(value) | Effect::Changes(value) => value,
                            Effect::Calls(callee) => {
                                let next = (callee.context.clone(), callee.name.clone());

                                if seen.insert(next.clone()) {
                                    waiting.push(next);
                                }

                                continue;
                            }
                            _ => continue,
                        };

                        let through = match at.1 == task.name.name {
                            true => String::new(),
                            false => format!(" through `{}`", at.1),
                        };

                        let message = format!(
                            "task `{}` reaches `{value}`, a module's `let mut`{through}, but tasks \
                             share nothing but channels",
                            task.name.name
                        );

                        messages.push((message, task.name.span));
                        waiting.clear();
                        break;
                    }
                }
            }
        }

        messages
    }

    /// The ports and channels `function`'s body calls, by the name it
    /// calls each by.
    fn handles(
        &self,
        context: &'a crate::program::Context,
        function: &FunctionDecl,
    ) -> HashMap<String, Resolved> {
        let scope = super::Scope {
            context,
            arguments: &[],
            instance: None,
        };

        (function.calls.iter())
            .filter_map(|called| {
                let found = self.find_called(&scope, called)?;
                Some((called.name.local_name(), found))
            })
            .collect()
    }

    /// The effects in `value` and every expression inside it, in the order
    /// written. `handles` are the ports and channels the body calls.
    fn effects_in(
        &self,
        value: &Expr,
        handles: &HashMap<String, Resolved>,
        found: &mut Vec<(Effect, Span)>,
    ) {
        let facts = &self.facts;

        if let ExprKind::Field(receiver, _) = &value.kind {
            if let ExprKind::Name(name) = &receiver.kind {
                match handles.get(name) {
                    Some(port) if port.kind == SymbolKind::Port => {
                        found.push((Effect::Port(port.name.clone()), receiver.span));
                    }
                    Some(channel) => {
                        found.push((Effect::Channel(channel.name.clone()), receiver.span));
                    }
                    None => {}
                }
            }
        }

        match &value.kind {
            ExprKind::Call(callee, _) => {
                match facts.meaning(value.id).or_else(|| facts.meaning(callee.id)) {
                    Some(Meaning::Declared(callee)) if callee.kind == SymbolKind::Function => {
                        found.push((Effect::Calls(callee.clone()), value.span));
                    }
                    Some(Meaning::CallValue(signature)) if self.is_io_signature(signature) => {
                        found.push((Effect::CallsIo(signature.name.clone()), value.span));
                    }
                    Some(Meaning::CallNext) => found.push((Effect::CallsNext, value.span)),
                    _ => {}
                }
            }
            ExprKind::Name(_) => {
                if let Some(Meaning::Const(constant)) = facts.meaning(value.id) {
                    if self.is_module_let(constant) {
                        found.push((Effect::Reads(constant.name.clone()), value.span));
                    }
                }
            }
            ExprKind::Spawn(_) => found.push((Effect::Spawn, value.span)),
            ExprKind::Block(statements) => {
                for statement in statements {
                    if let Statement::Set(name, changed) = statement {
                        if facts.module_sets.contains_key(&changed.id) {
                            found.push((Effect::Changes(name.name.clone()), name.span));
                        }
                    }
                }
            }
            _ => {}
        }

        for child in value.children() {
            self.effects_in(child, handles, found);
        }
    }

    /// The named signature at the end of the chain `function` takes the
    /// rest of, when its last parameter is a `Next<...>` that names one.
    fn next_end(
        &self,
        context: &'a crate::program::Context,
        function: &FunctionDecl,
    ) -> Option<Resolved> {
        let scope = super::Scope {
            context,
            arguments: &[],
            instance: None,
        };

        let last = function.parameters.iter().flatten().last()?;

        match self.parameter_type(&scope, last) {
            crate::types::Type::Next(Some(end)) => Some(end),
            _ => None,
        }
    }

    /// Whether `found` is a module's `let mut`.
    pub(crate) fn is_module_let(&self, found: &Resolved) -> bool {
        let Some(context) = self.program.contexts.get(&found.context) else {
            return false;
        };

        (context.consts.iter()).any(|c| c.name.name == found.name && c.mutable)
    }
}

/// The functions that reach the outside world, themselves or through what
/// they call, however far along.
fn needs_io(effects: &Effects) -> HashSet<Function> {
    let mut needs: HashSet<Function> = (effects.iter())
        .filter(|(_, (found, marked))| {
            *marked || found.iter().any(|(e, _)| !matches!(e, Effect::Calls(_)))
        })
        .map(|(function, _)| function.clone())
        .collect();

    loop {
        let more: Vec<Function> = (effects.iter())
            .filter(|(function, _)| !needs.contains(*function))
            .filter(|(_, (found, _))| {
                found.iter().any(|(effect, _)| match effect {
                    Effect::Calls(callee) => {
                        needs.contains(&(callee.context.clone(), callee.name.clone()))
                    }
                    _ => false,
                })
            })
            .map(|(function, _)| function.clone())
            .collect();

        if more.is_empty() {
            return needs;
        }

        needs.extend(more);
    }
}
