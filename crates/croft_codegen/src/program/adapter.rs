//! The adapters this target uses: each `@adapter` function that fills one
//! of its ports, written as a C function the port function's calls go to.

use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::{ConstraintUse, ExprKind};

use super::constraints::{CheckPlace, Checked};
use super::proven_ranges::{assumed_ranges, Checking};
use crate::function::usage::computes_with;
use crate::function::{given_back, kept_result, Returns, Writer};
use crate::names::{c_name, c_parameter};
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
                    writer.result_check = self.result_check(
                        &function,
                        &place,
                        &result,
                        expected.result_constraints,
                        expected.result_type,
                    );
                    writer.result_what = format!("{}: the result", place.label);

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

    /// Whether `adapter`'s `operation` hands its parameters straight to
    /// native C, which takes a string or `Bytes` of any length, rather than
    /// working with them in Croft.
    pub fn is_native_operation(&self, adapter: &Resolved, operation: &str) -> bool {
        let context = &self.program.contexts[&adapter.context];

        let decl = context
            .adapters
            .iter()
            .find(|a| a.name.name == adapter.name);

        let operation =
            decl.and_then(|decl| (decl.operations.iter()).find(|op| op.name.name == operation));

        let body = operation.and_then(|operation| operation.body.as_ref());

        matches!(body.map(|body| &body.kind), Some(ExprKind::Native(..)))
    }
}
