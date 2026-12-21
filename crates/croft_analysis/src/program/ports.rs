//! Calls to port functions. A port function is called by its name,
//! `print(text)`, or in full, `console.print(text)`. Inside, each is a port
//! with one operation, so such a call is read as that operation's call,
//! `print.print(text)`, on the port the body sees under the name it wrote,
//! and the body lists each port it calls in its `calls`.

use std::collections::HashMap;

use croft_syntax::ast::*;

use super::Program;

/// The ports and channels a module sees, by the name its code uses for
/// each: its own, the ones it imports and the exported ones of every
/// module, written in full. Each with what its `calls` entry says, and
/// whether it's a channel.
type Visible = HashMap<String, (CalledPort, bool)>;

/// A source of new expression ids, counting down from near the top so they
/// never meet the ids the parser gives out from 0.
struct Ids {
    next: u32,
}

impl Ids {
    /// A new id in `source`.
    fn take(&mut self, source: croft_syntax::SourceId) -> ExprId {
        self.next -= 1;

        ExprId {
            source,
            index: self.next,
        }
    }
}

impl Program {
    /// Reads each call to a port function as a call to its port's
    /// operation, and lists the ports each function and adapter calls.
    pub(super) fn call_ports(&mut self) {
        let mut ids = Ids {
            next: u32::MAX - 16,
        };

        let names: Vec<String> = self.contexts.keys().cloned().collect();

        for name in names {
            let visible = self.visible_ports(&name);

            if visible.is_empty() {
                continue;
            }

            let context = self.contexts.get_mut(&name).expect("a context by its name");

            let functions = (context.functions.iter_mut())
                .chain(context.adapters.iter_mut().flat_map(|a| &mut a.operations));

            for function in functions {
                let mut calls: Vec<CalledPort> = Vec::new();

                if let Some(body) = &mut function.body {
                    call_ports_in(body, &visible, &mut calls, &mut ids);
                }

                function.calls = calls;
            }
        }
    }

    /// The ports the module `name` can call, by the name it calls each by.
    fn visible_ports(&self, name: &str) -> Visible {
        let mut visible = Visible::new();
        let context = &self.contexts[name];

        for (handle, channel) in handles(context) {
            visible.insert(handle.name.clone(), (own_port(&handle.name), channel));
        }

        for import in &context.imports {
            let Some(from) = self.contexts.get(&import.from.text()) else {
                continue;
            };

            for imported in &import.names {
                let declared = imported.path.text();

                if let Some((handle, channel)) = handles(from).find(|(h, _)| h.name == declared) {
                    let local = imported.local_name();

                    // Under another name, the body sees the port as an
                    // alias of its declared name, which its operation has.
                    let called = match local == declared {
                        true => own_port(&local),
                        false => CalledPort {
                            name: ImportedName {
                                path: plain_path(&declared, handle.span),
                                alias: Some(Identifier {
                                    name: local.clone(),
                                    span: handle.span,
                                }),
                            },
                            from: Some(plain_path(&import.from.text(), handle.span)),
                        },
                    };

                    visible.insert(local, (called, channel));
                }
            }
        }

        for (module, other) in &self.contexts {
            for (handle, channel) in handles(other) {
                let exported = (other.exports.iter()).any(|path| path.text() == handle.name);

                if !exported && module != name {
                    continue;
                }

                let full = format!("{module}.{}", handle.name);

                let called = CalledPort {
                    name: ImportedName {
                        path: plain_path(&handle.name, handle.span),
                        alias: Some(Identifier {
                            name: full.clone(),
                            span: handle.span,
                        }),
                    },
                    from: Some(plain_path(module, handle.span)),
                };

                visible.insert(full, (called, channel));
            }
        }

        visible
    }
}

/// The name of each port and channel `context` declares, and whether it's
/// a channel.
fn handles(context: &super::Context) -> impl Iterator<Item = (&Identifier, bool)> {
    let ports = context.ports.iter().map(|port| (&port.name, false));
    let channels = context.channels.iter().map(|channel| (&channel.name, true));

    ports.chain(channels)
}

/// What a port the code sees by `name` without a module in front lists in
/// `calls`: the name, found as any other name is.
fn own_port(name: &str) -> CalledPort {
    CalledPort {
        name: ImportedName {
            path: plain_path(name, croft_syntax::Span::default()),
            alias: None,
        },
        from: None,
    }
}

/// `name` as a path of one part, even when it has dots in it.
fn plain_path(name: &str, span: croft_syntax::Span) -> Path {
    Path {
        segments: vec![Identifier {
            name: name.to_string(),
            span,
        }],
    }
}

/// Reads each call in `value` to a port function in `visible` as a call to
/// its port's operation, adding the port to `calls`.
fn call_ports_in(value: &mut Expr, visible: &Visible, calls: &mut Vec<CalledPort>, ids: &mut Ids) {
    // `quotes.send(quote)`, or `harbour.quotes.send(quote)` in full, which
    // the body sees under the name written in full.
    if let ExprKind::Field(receiver, _) = &mut value.kind {
        if let Some(path) = receiver.as_path() {
            let written = path.text();

            if let Some((called, true)) = visible.get(&written) {
                receiver.kind = ExprKind::Name(written);

                if !calls.contains(called) {
                    calls.push(called.clone());
                }
            }
        }
    }

    if let ExprKind::Call(callee, _) = &mut value.kind {
        if let Some(path) = callee.as_path() {
            let written = path.text();

            if let Some((called, false)) = visible.get(&written) {
                let operation = Identifier {
                    name: called.name.path.last().name.clone(),
                    span: path.last().span,
                };

                let port = Expr {
                    kind: ExprKind::Name(written),
                    span: callee.span,
                    id: ids.take(callee.span.source),
                };

                callee.kind = ExprKind::Field(Box::new(port), operation);

                if !calls.contains(called) {
                    calls.push(called.clone());
                }
            }
        }
    }

    for constraint in constraints_in(value) {
        for argument in constraint.arguments.iter_mut().chain(&mut constraint.error) {
            call_ports_in(argument, visible, calls, ids);
        }
    }

    for child in value.children_mut() {
        call_ports_in(child, visible, calls, ids);
    }
}

/// The constraints written directly in `value`: those of each `let` in a
/// block, its type's included, and those of a counted loop's counter. Their
/// arguments may call ports too: `AtLeast(arguments().length())`.
fn constraints_in(value: &mut Expr) -> Vec<&mut ConstraintUse> {
    match &mut value.kind {
        ExprKind::Loop(Some(counter), _) => counter.constraints.iter_mut().collect(),
        ExprKind::Block(statements) => {
            let mut constraints = Vec::new();

            for statement in statements {
                if let Statement::Let {
                    ty,
                    constraints: own,
                    ..
                } = statement
                {
                    constraints.extend(own.iter_mut());

                    if let Some(ty) = ty {
                        constraints.extend(type_constraints(ty));
                    }
                }
            }

            constraints
        }
        _ => Vec::new(),
    }
}

/// The constraints on a written type's arguments, however deep:
/// `List<Int where AtLeast(low)>`.
fn type_constraints(ty: &mut TypeExpr) -> Vec<&mut ConstraintUse> {
    let mut constraints = Vec::new();

    for argument in &mut ty.arguments {
        argument_constraints(argument, &mut constraints);
    }

    constraints
}

/// Adds the constraint on the type argument `argument` and those inside it
/// to `constraints`.
fn argument_constraints<'a>(
    argument: &'a mut TypeExpr,
    constraints: &mut Vec<&'a mut ConstraintUse>,
) {
    let TypeExpr {
        constraint,
        arguments,
        ..
    } = argument;

    if let Some(constraint) = constraint {
        constraints.push(&mut **constraint);
    }

    for inner in arguments {
        argument_constraints(inner, constraints);
    }
}
