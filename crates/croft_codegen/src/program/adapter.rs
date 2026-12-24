//! The adapters this target uses: each `@adapter` function that fills one
//! of its ports, written as a C function the port function's calls go to.

use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::{ConstraintUse, Expr, ExprKind};

use super::constraints::{CheckPlace, Checked};
use super::proven_ranges::{assumed_ranges, Checking};
use crate::function::usage::{any_expr, computes_with};
use crate::function::{given_back, kept_result, Returns, Writer};
use crate::names::{c_name, c_parameter};
use crate::types::bounds::{is_bytes, is_string};
use crate::types::width::{ranged_width, width_for};
use crate::Generator;

impl<'a> Generator<'a> {
    /// The adapters' C functions.
    pub fn adapters(&self, prototypes: &mut Vec<String>) -> String {
        let mut out = String::new();

        let mut bound: Vec<(Resolved, Resolved)> = (self.bindings.iter())
            .map(|(port, adapter)| (port.clone(), adapter.clone()))
            .collect();

        bound.sort_by_key(|(_, adapter)| c_name(adapter));
        bound.dedup_by(|a, b| a.1 == b.1);

        let bound = bound.iter().map(|(port, adapter)| (port, adapter));

        for (port, adapter) in bound {
            let context = &self.program.contexts[&adapter.context];

            let Some(decl) = context
                .adapters
                .iter()
                .find(|a| a.name.name == adapter.name)
            else {
                continue;
            };

            let name = c_name(adapter);

            let expected_operations = self.model.operations_of(port);

            for operation in &decl.operations {
                let Some(expected) = expected_operations
                    .iter()
                    .find(|op| op.name == operation.name.name)
                else {
                    continue;
                };

                let result = self.operation_result(port, &operation.name.name);

                // Typed as a call passes them: a list in the size its `Length` gives.
                let parameters = self.operation_parameters(port, &operation.name.name);

                let mut writer =
                    Writer::new(self, &adapter.context, Returns::Value(result.clone()));

                // The port function declares the checks on the arguments
                // and the result, so their messages name it, as `fill`.
                // Checks the adapter writes itself, such as a `let`'s, name
                // the adapter's own function.
                let label = operation.name.name.clone();

                writer.label = adapter.name.clone();
                writer.result_label = Some(label.clone());
                writer.adapter = Some(format!("{}.{}", adapter.context, adapter.name));
                writer.port = Some(format!("{}.{}", port.context, operation.name.name));

                let names: Vec<String> = operation
                    .parameters
                    .iter()
                    .flatten()
                    .map(|p| p.name.name.clone())
                    .collect();

                let renamed: Vec<(String, Type)> = names
                    .into_iter()
                    .zip(parameters.iter().map(|(_, ty)| ty.clone()))
                    .collect();

                writer.bind_parameters(&renamed);
                writer.result_length = Self::length_names(&operation.return_constraints)
                    .filter(|named| renamed.iter().any(|(name, _)| name == named))
                    .map(str::to_string);

                for ((name, _), (_, _, constraints)) in renamed.iter().zip(&expected.parameters) {
                    if let Some(most) = self.length_bound(&port.context, constraints) {
                        writer.string_lengths.insert(c_parameter(name), most);
                    }
                }

                let function = name.clone();

                let place = CheckPlace {
                    context: &port.context,
                    label: &label,
                };

                // A `Range` every call passes a number inside needs no check,
                // as a function's doesn't, and the rest are checked in a type
                // that holds both what the calls pass and the `Range`.
                let operation_name = &operation.name.name;
                let proven = self.operation_ranges_proven_by_calls(port, operation_name);
                let is_proven = |index: usize| proven.iter().any(|(at, _)| *at == index);

                let declared: Vec<&[ConstraintUse]> = (expected.parameters.iter())
                    .map(|(_, _, constraints)| *constraints)
                    .collect();
                let declared_ranges = self.parameter_ranges(&port.context, &renamed, &declared);

                let narrow: Vec<(usize, String)> = (declared_ranges.iter().enumerate())
                    .filter_map(|(index, range)| {
                        let range = (*range)?;
                        let kept = match is_proven(index) {
                            true => range,
                            false => self
                                .operation_call_range(port, operation_name, index)?
                                .union(range),
                        };
                        let width = width_for(kept.low, kept.high);

                        (width != "croft_int").then(|| (index, ranged_width(width)))
                    })
                    .collect();

                let signature =
                    self.narrowed_signature(&function, &renamed, &narrow, Some(&result));

                prototypes.push(format!("{signature};"));

                let left: Vec<Vec<ConstraintUse>> = (declared.iter().enumerate())
                    .map(|(index, constraints)| match is_proven(index) {
                        true => (constraints.iter())
                            .filter(|constraint| {
                                self.constant_range(&port.context, constraint).is_none()
                            })
                            .cloned()
                            .collect(),
                        false => constraints.to_vec(),
                    })
                    .collect();

                let checked: Vec<Checked> =
                    (parameters.iter().zip(&left).zip(&expected.parameter_types))
                        .map(|(((n, ty), constraints), written)| {
                            (n.clone(), ty.clone(), constraints.as_slice(), *written)
                        })
                        .collect();

                for condition in assumed_ranges(&renamed, &proven) {
                    writer.line(format!("CROFT_ASSUME({condition});"));
                }

                let passed: Vec<String> = renamed.iter().map(|(n, _)| c_parameter(n)).collect();

                // The `Range`s every call proves, or a few check themselves,
                // are left out of the check, and the operation takes those
                // numbers in narrower C types, as a function does.
                if let Some(call) = self.operation_check(&function, &place, &checked, &passed) {
                    let provable = self.operation_ranges(port, &operation.name.name);
                    let knowable = self.operation_known(port, &operation.name.name);

                    let written: Vec<&[ConstraintUse]> = checked
                        .iter()
                        .map(|(_, _, constraints, _)| *constraints)
                        .collect();

                    let checking = Checking {
                        function: &function,
                        context: &port.context,
                        parameters: &renamed,
                        narrow: &narrow,
                        constraints: &written,
                        result: &result,
                    };

                    match provable.is_empty() && knowable.is_empty() {
                        true => writer.line(&call),
                        false => writer.line(self.argument_check_line(
                            &checking,
                            &place,
                            &checked,
                            call,
                            (&provable, &knowable),
                        )),
                    }
                }

                // A native given a parameter takes it in a type that holds
                // its `Range` from the port, checked by the line above or by
                // every call.
                let ranges = declared_ranges;

                for ((name, _), range) in renamed.iter().zip(&ranges) {
                    writer.note_written_range(&c_parameter(name), *range);
                }

                // Once checked, a whole number whose `Range` fits a narrower
                // C type is worked with as a copy in that type.
                let body = operation.body.as_ref();
                writer.narrow_parameters(&renamed, &ranges, |name| {
                    body.is_some_and(|body| computes_with(body, name))
                });

                if let Some(body) = &operation.body {
                    writer.result_kept =
                        kept_result(port, expected.result_constraints, expected.result_type);
                    // A native's string is cut at the room its result has, so
                    // a `Length` from 0 needs no check.
                    let cut = self.is_native_operation(adapter, &operation.name.name)
                        && is_string(&result)
                        && self.only_most_length(&port.context, expected.result_constraints);

                    writer.result_check = match cut {
                        true => None,
                        false => self.result_check(
                            &function,
                            &place,
                            &result,
                            expected.result_constraints,
                            expected.result_type,
                        ),
                    };
                    writer.result_what = format!("{}: the result", place.label);

                    // Its body's `let`s may be made straight in its result,
                    // as a function's are.
                    writer.body_block = matches!(body.kind, ExprKind::Block(_));

                    let length =
                        writer.result_length(&port.context, expected.result_constraints, &result);
                    let value = writer
                        .growing_into(length, |writer| writer.value_into("(*out)", body, &result));

                    writer.check_result(&value, &result, given_back(body));
                }

                out.push_str(&writer.finish(&signature));
            }
        }

        out
    }

    /// The name of each parameter of `adapter`'s `operation`, as the
    /// adapter names them in Croft.
    pub fn adapter_parameter_names(&self, adapter: &Resolved, operation: &str) -> Vec<String> {
        let context = &self.program.contexts[&adapter.context];

        let decl = (context.adapters.iter()).find(|a| a.name.name == adapter.name);
        let operation =
            decl.and_then(|decl| (decl.operations.iter()).find(|op| op.name.name == operation));

        (operation.into_iter())
            .flat_map(|operation| operation.parameters.iter().flatten())
            .map(|parameter| parameter.name.name.clone())
            .collect()
    }

    /// The C name of each parameter of `adapter`'s `operation`, as the
    /// adapter names them, which may differ from its port's names.
    pub fn adapter_parameters(&self, adapter: &Resolved, operation: &str) -> Vec<String> {
        let context = &self.program.contexts[&adapter.context];

        let decl = (context.adapters.iter()).find(|a| a.name.name == adapter.name);
        let operation =
            decl.and_then(|decl| (decl.operations.iter()).find(|op| op.name.name == operation));

        (operation.into_iter())
            .flat_map(|operation| operation.parameters.iter().flatten())
            .map(|parameter| c_parameter(&parameter.name.name))
            .collect()
    }

    /// Whether `constraints` are just a `Length` from 0, `Length(0, 16)`,
    /// which only says how many characters there can be at most.
    fn only_most_length(&self, context: &str, constraints: &[ConstraintUse]) -> bool {
        let [length] = constraints else {
            return false;
        };

        let low = (length.arguments.len() == 2).then(|| &length.arguments[0]);
        let low = low.and_then(|low| {
            crate::types::constant::evaluate(self.program, &self.model, context, low)
        });

        !length.each && length.name.text() == "Length" && low == Some(0)
    }

    /// Whether the body of `adapter`'s `operation` only ever hands its
    /// parameter `name` whole to C. A literal read any other way, as
    /// `path.to_bytes()` and `path.length()`, would be worked out again at
    /// each read, so only one passed whole is given to C as it's written.
    pub fn passes_whole(&self, adapter: &Resolved, operation: &str, name: &str) -> bool {
        let body = self.operation_body(adapter, operation);

        body.is_some_and(|body| only_passed_whole(body, name))
    }

    /// The body of `adapter`'s `operation`, when it has one.
    fn operation_body(&self, adapter: &Resolved, operation: &str) -> Option<&'a Expr> {
        let context = self.program.contexts.get(&adapter.context)?;

        let decl = (context.adapters.iter()).find(|a| a.name.name == adapter.name)?;
        let operation = (decl.operations.iter()).find(|op| op.name.name == operation)?;

        operation.body.as_ref()
    }

    /// Whether `adapter`'s `operation` hands its parameters straight to
    /// native C, its body one `native` call, rather than working with them
    /// in Croft.
    pub fn is_native_operation(&self, adapter: &Resolved, operation: &str) -> bool {
        let body = self.operation_body(adapter, operation);

        matches!(body.map(|body| &body.kind), Some(ExprKind::Native(..)))
    }

    /// Whether `adapter`'s `operation` takes each string and `Bytes` of
    /// any length, since its body only hands them to native C, which is
    /// told how long they are: passed whole, as `path.to_bytes()` or as
    /// `path.length()`. A body that works with one in Croft reads it as no
    /// longer than its size, so a longer one stops the program at the call.
    pub fn takes_any_length(&self, adapter: &Resolved, port: &Resolved, operation: &str) -> bool {
        let Some(body) = self.operation_body(adapter, operation) else {
            return false;
        };

        let names = self.adapter_parameter_names(adapter, operation);
        let parameters = self.operation_parameters(port, operation);

        let texts = (names.iter().zip(&parameters))
            .filter(|(_, (_, ty))| is_string(ty) || is_bytes(ty))
            .map(|(name, _)| name.as_str());

        texts.into_iter().all(|name| only_told_length(body, name))
    }

    /// Whether `adapter`'s `operation` calls native C anywhere in its
    /// body, which may give up a task's turn while it waits on a socket or
    /// a time.
    pub fn calls_native(&self, adapter: &Resolved, operation: &str) -> bool {
        self.operation_body(adapter, operation)
            .is_some_and(has_native)
    }

    /// The `native` call that is the whole body of `adapter`'s
    /// `operation`, when it can be written where the port is called rather
    /// than as a function: one that copies no string into a C string, and
    /// gives back no string or `Bytes`, so it's smaller written in place.
    /// Every argument is a parameter, a constant or a literal. `literals`
    /// names the string parameters the call passes a string literal that
    /// the body only hands whole to C (see `passes_whole`), which C takes
    /// as it's written, so handing one to C copies nothing.
    pub fn inline_native(
        &self,
        adapter: &Resolved,
        operation: &str,
        literals: &[String],
    ) -> Option<&'a Expr> {
        let body = self.operation_body(adapter, operation)?;

        let ExprKind::Native(_, arguments) = &body.kind else {
            return None;
        };

        let plain = arguments.iter().all(|argument| {
            let ty = self.facts.types.get(&argument.value.id);

            match &argument.value.kind {
                ExprKind::String(_) => true,
                ExprKind::Name(name) if literals.contains(name) => true,
                _ if ty == Some(&Type::String) => false,
                ExprKind::Name(_) | ExprKind::Int(_) | ExprKind::Bool(_) => true,
                _ => is_plain_argument(&argument.value),
            }
        });

        let result = self
            .facts
            .types
            .get(&body.id)
            .cloned()
            .unwrap_or(Type::Unit);
        let gives_text = is_string(&result) || is_bytes(&result);

        (plain && !gives_text).then_some(body)
    }
}

/// Whether every use of the parameter `name` in `body` hands it to native
/// C, which is told its length: as a `native` call's argument, whole, as
/// `name.to_bytes()` or as `name.length()`.
fn only_told_length(body: &Expr, name: &str) -> bool {
    let is_name = |value: &Expr| matches!(&value.kind, ExprKind::Name(n) if n == name);

    let method_of = |value: &Expr, methods: &[&str]| match &value.kind {
        ExprKind::Call(callee, arguments) if arguments.is_empty() => matches!(
            &callee.kind,
            ExprKind::Field(receiver, method) if is_name(receiver) && methods.contains(&method.name.as_str())
        ),
        _ => false,
    };

    let (mut read, mut told) = (0, 0);

    any_expr(body, &mut |value| {
        if is_name(value) {
            read += 1;
        }

        if let ExprKind::Native(_, arguments) = &value.kind {
            told += (arguments.iter())
                .filter(|a| is_name(&a.value) || method_of(&a.value, &["to_bytes", "length"]))
                .count();
        }

        false
    });

    read == told
}

/// Whether every use of the parameter `name` in `body` is a whole argument
/// of a `native` call.
fn only_passed_whole(body: &Expr, name: &str) -> bool {
    let is_name = |value: &Expr| matches!(&value.kind, ExprKind::Name(n) if n == name);

    let (mut read, mut whole) = (0, 0);

    any_expr(body, &mut |value| {
        if is_name(value) {
            read += 1;
        }

        if let ExprKind::Native(_, arguments) = &value.kind {
            whole += arguments.iter().filter(|a| is_name(&a.value)).count();
        }

        false
    });

    read == whole
}

/// Whether `value` holds a `native` call anywhere.
fn has_native(value: &Expr) -> bool {
    matches!(value.kind, ExprKind::Native(..)) || value.children().into_iter().any(has_native)
}

/// Whether `value`, an argument to a native, works nothing out that the
/// call's place would have to: a field of a parameter, such as
/// `position.x`, or a string's `to_bytes()` or a value's `length()`.
fn is_plain_argument(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Name(_) | ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::String(_) => true,
        ExprKind::Field(inner, _) => is_plain_argument(inner),
        ExprKind::Call(callee, arguments) if arguments.is_empty() => match &callee.kind {
            ExprKind::Field(receiver, method) => {
                matches!(method.name.as_str(), "to_bytes" | "length") && is_plain_argument(receiver)
            }
            _ => false,
        },
        _ => false,
    }
}
