//! The adapters this target uses. An adapter's fields live in one global
//! struct, which its operations read and `set`.

use std::collections::HashMap;

use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::{ConstraintUse, ExprKind};

use super::super::types::define::struct_definition;
use super::constraints::{CheckPlace, Checked};
use super::proven_ranges::Checking;
use crate::function::usage::computes_with;
use crate::function::{OwnFields, Returns, Writer};
use crate::names::{c_field, c_member_name, c_name, c_parameter};
use crate::Generator;

impl<'a> Generator<'a> {
    /// The adapters' state structs, and their operations.
    pub fn adapters(&self, prototypes: &mut Vec<String>) -> (String, String) {
        let (mut state, mut out) = (String::new(), String::new());

        let mut bound: Vec<(Resolved, Resolved)> = (self.bindings.iter())
            .map(|(port, adapter)| (port.clone(), adapter.clone()))
            .collect();

        let storage = self.model.lookup("Std.Storage", "Storage");

        for (repository, adapter) in &self.storages {
            if self.is_repository_adapter(repository, adapter) {
                bound.push((repository.clone(), adapter.clone()));
            } else if let Some(storage) = &storage {
                bound.push((storage.clone(), adapter.clone()));
            }
        }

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

            let fields: Vec<(String, Type)> = decl
                .fields
                .iter()
                .map(|f| {
                    (
                        f.name.name.clone(),
                        self.model.lower_type(&adapter.context, None, &f.ty),
                    )
                })
                .collect();

            let constraints: HashMap<String, Vec<ConstraintUse>> = (decl.fields.iter())
                .map(|f| (f.name.name.clone(), f.constraints.clone()))
                .collect();

            if !fields.is_empty() {
                let members: String = fields
                    .iter()
                    .map(|(f, ty)| format!("    {} {};\n", self.c_type(ty), c_field(f)))
                    .collect();

                state.push_str(&struct_definition(&format!("{name}_fields"), &members));
                state.push_str(&format!("{name}_fields {name}_state;\n\n"));
            }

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

                // The port declares the checks on the arguments and the
                // result, so their messages name the port's operation, as
                // `Screen.fill`. Checks the adapter writes itself, such as a
                // `let`'s, name the adapter's.
                let label = format!("{}.{}", port.name, operation.name.name);

                writer.label = format!("{}.{}", adapter.name, operation.name.name);
                writer.result_label = Some(label.clone());
                writer.own = Some(OwnFields {
                    prefix: format!("{name}_state."),
                    fields: fields.clone(),
                    owner: None,
                    label: adapter.name.clone(),
                    constraints: constraints.clone(),
                });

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

                let function = c_member_name(adapter, &operation.name.name);
                let signature = self.signature(&function, &[], &renamed, Some(&result));

                prototypes.push(format!("{signature};"));

                let place = CheckPlace {
                    context: &port.context,
                    aggregate: None,
                    label: &label,
                };

                let declared = (expected.parameters.iter()).zip(&expected.parameter_types);

                let checked: Vec<Checked> = (parameters.iter().zip(declared))
                    .map(|((n, ty), ((_, _, constraints), written))| {
                        (n.clone(), ty.clone(), *constraints, *written)
                    })
                    .collect();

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
                // its `Range` from the port, checked by the line above.
                let written: Vec<&[ConstraintUse]> = checked
                    .iter()
                    .map(|(_, _, constraints, _)| *constraints)
                    .collect();
                let ranges = self.parameter_ranges(&port.context, &renamed, &written);

                for ((name, _), range) in renamed.iter().zip(&ranges) {
                    writer.note_written_range(&c_parameter(name), *range);
                }

                // Once checked, a whole number whose `Range` fits a narrower
                // C type is worked with as a copy in that type.
                let body = operation.body.as_ref();
                writer.narrow_parameters(&renamed, &ranges, |name| {
                    body.is_some_and(|body| computes_with(body, name))
                });

                if let Some(call) = self.contract_check(
                    &function,
                    &place,
                    &parameters,
                    expected.preconditions,
                    &passed,
                ) {
                    writer.line(&call);
                }

                if let Some(body) = &operation.body {
                    writer.result_check = self.result_check(
                        &function,
                        &place,
                        &result,
                        expected.result_constraints,
                        expected.result_type,
                    );

                    let length =
                        writer.result_length(&port.context, expected.result_constraints, &result);
                    let value = writer
                        .growing_into(length, |writer| writer.value_into("(*out)", body, &result));

                    writer.check_result(&value, &result);
                }

                out.push_str(&writer.finish(&signature));
            }
        }

        (state, out)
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

    /// Whether `adapter` was written for `repository` itself, giving the
    /// operations it declares, rather than for `Storage`.
    pub fn is_repository_adapter(&self, repository: &Resolved, adapter: &Resolved) -> bool {
        let context = &self.program.contexts[&adapter.context];

        let decl = context
            .adapters
            .iter()
            .find(|a| a.name.name == adapter.name);

        let port = decl.and_then(|decl| self.model.resolve(&adapter.context, None, &decl.port));

        port.as_ref() == Some(repository)
    }
}
