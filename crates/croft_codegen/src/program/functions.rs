//! Functions, services and constraints.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::{ConstraintUse, Expr, ExprKind, Parameter, TypeExpr};

use super::constraints::{CheckPlace, Checked};
use super::inference::{is_inferable, TooLong, TooLongPlace, RESULT};
use super::proven_ranges::{assumed_ranges, Checking};

use super::closure::CAPTURED_PARAMETER;
use crate::function::range::Span;
use crate::function::usage::computes_with;
use crate::function::{given_back, kept_result, Returns, Writer};
use crate::names::{c_name, c_parameter};
use crate::types::bounds::{is_bytes, is_string};
use crate::types::width::{ranged_width, width_for};
use crate::value_sizes::SizeSource;
use crate::Generator;

impl<'a> Generator<'a> {
    /// Every function, service operation and constraint, as C.
    pub fn functions(&self, prototypes: &mut Vec<String>) -> String {
        let mut out = String::new();

        for kind in [
            SymbolKind::Constraint,
            SymbolKind::Function,
            SymbolKind::Operation,
        ] {
            for found in self.model.all(kind) {
                out.push_str(&self.function(&found, prototypes).0);
            }
        }

        out
    }

    /// The C names of the `@extern` functions, one to a line. C outside the
    /// program may call them, as a host's shim calls a WebAssembly build's,
    /// so they're kept in `program.c` with everything they call, though
    /// nothing in Croft calls them. A function that's only `@export` is for
    /// the Croft in other modules, so it's kept only when that calls it.
    pub fn extern_functions(&self) -> String {
        let mut out = String::new();

        for found in self.model.all(SymbolKind::Function) {
            if self.is_extern(&found) {
                out.push_str(&c_name(&found));
                out.push('\n');
            }
        }

        out
    }

    /// Writes `body`, a lambda given as a value of `signature`, as the C
    /// function `name`, taking the signature's parameters under the
    /// lambda's names. For a named signature with closures, it takes what
    /// it copied first, as `p_captured`, and reads each of `captures` from
    /// there. Writing it again replaces it, so each round of `settle_sizes`
    /// keeps its own.
    pub fn write_lifted(
        &self,
        name: &str,
        context: &str,
        names: &[String],
        signature: &Resolved,
        captures: &[(String, Type)],
        body: &Expr,
    ) {
        let parameters: Vec<(String, Type)> = (names.iter().cloned())
            .zip(
                self.signature_parameters(signature)
                    .into_iter()
                    .map(|(_, ty)| ty),
            )
            .collect();

        let closing = self.is_closing(signature);
        let leading = match closing {
            true => vec![CAPTURED_PARAMETER.to_string()],
            false => Vec::new(),
        };

        let result = self.signature_result(signature);
        let ranges = self.signature_ranges(signature, &parameters);
        let written = self.signature(name, &leading, &parameters, Some(&result));

        let decl = self.signature_decl(signature);
        let declared: Vec<&Parameter> = (decl.iter())
            .flat_map(|decl| decl.parameters.iter().flatten())
            .collect();
        let constraints: Vec<&[ConstraintUse]> =
            declared.iter().map(|p| p.constraints.as_slice()).collect();
        let return_constraints = decl.map_or(&[][..], |decl| decl.return_constraints.as_slice());
        let return_written = decl.and_then(|decl| decl.return_type.as_ref());

        let mut writer = Writer::new(self, context, Returns::Value(result.clone()));
        writer.label = signature.name.clone();
        writer.function = name.to_string();

        if closing {
            writer.bind_captures(name, captures);
        }

        writer.bind_parameters(&parameters);

        // The lambda checks what the signature says of its arguments when
        // it starts, as a named function that fits the signature does, so
        // its body can rely on each `Range` and `Length`. The checks read
        // the signature's own names, so every lambda of one signature
        // shares one check function.
        let place = CheckPlace {
            context: &signature.context,
            label: &signature.name,
        };

        let checked: Vec<Checked> = (self.signature_parameters(signature).into_iter())
            .zip(&declared)
            .map(|((own, ty), parameter)| {
                (
                    own,
                    ty,
                    parameter.constraints.as_slice(),
                    parameter.types.first(),
                )
            })
            .collect();

        let arguments: Vec<String> = names.iter().map(|name| c_parameter(name)).collect();

        if let Some(call) = self.operation_check(&c_name(signature), &place, &checked, &arguments) {
            writer.line(&call);
        }

        // A constraint with `or` fails the call instead, and may read the
        // other parameters by the signature's names.
        writer.push_scope();

        for ((own, ty, _, _), argument) in checked.iter().zip(&arguments) {
            let value = match self.is_scalar(ty) || is_string(ty) || is_bytes(ty) {
                true => argument.clone(),
                false => format!("(*{argument})"),
            };

            writer.bind(own, value, ty.clone());
        }

        writer.constraint_failures(&checked);
        writer.pop_scope();

        writer.note_parameter_ranges(&parameters, &ranges);
        writer.note_parameter_lengths(&parameters, &constraints);

        writer.result_kept = kept_result(signature, return_constraints, return_written);
        writer.result_check = self.result_check(
            &c_name(signature),
            &place,
            &result,
            return_constraints,
            return_written,
        );
        writer.result_what = format!("{}: the result", place.label);

        let length = writer.result_length(&signature.context, return_constraints, &result);
        let value =
            writer.growing_into(length, |writer| writer.value_into("(*out)", body, &result));

        writer.check_result(&value, &result, given_back(body));

        let code = writer.finish(&written);
        let prototype = format!("{written};");

        (self.lifted.borrow_mut()).insert(name.to_string(), (prototype, code));
    }

    /// Every lambda given as a value, as C, with its prototype added to
    /// `prototypes`.
    pub fn lifted_functions(&self, prototypes: &mut Vec<String>) -> String {
        let lifted = self.lifted.borrow();

        prototypes.extend(lifted.values().map(|(prototype, _)| prototype.clone()));
        lifted.values().map(|(_, code)| code.as_str()).collect()
    }

    /// The C function that checks `constraint` against arguments of the
    /// `given` types. A constraint reads a string or `Bytes` where it is, so
    /// its length is whatever the value's is: one longer than its parameter's
    /// size goes to a copy of the constraint written for that length, named
    /// for it, such as `Notes_Shouting_100`, so what its body makes from it
    /// has room and its arithmetic on the length is checked for it. A copy
    /// whose C would be the same as the constraint's own isn't written, and
    /// each other one is written once, with the rest of the program.
    pub fn constraint_function(&self, constraint: &Resolved, given: &[Type]) -> String {
        let declared = self.parameters_of(constraint);
        let mut parameters = declared.clone();
        let mut lengths = Vec::new();
        let mut longer = false;

        for ((_, ty), given) in parameters.iter_mut().zip(given) {
            if !is_string(ty) && !is_bytes(ty) {
                continue;
            }

            let room = self.bound(ty);
            let length = self.bound(given);

            if (is_string(given) || is_bytes(given)) && length > room {
                *ty = if is_string(ty) {
                    self.text_type(length)
                } else {
                    self.bytes_type(length)
                };

                longer = true;
            }

            lengths.push(self.bound(ty).to_string());
        }

        let own = c_name(constraint);

        if !longer {
            return own;
        }

        let name = format!("{own}_{}", lengths.join("_"));
        let decided = self.constraint_copies.borrow().1.get(&name).copied();

        // A copy being written counts as needed, should it call itself.
        if let Some(needed) = decided {
            return if needed { name } else { own };
        }

        (self.constraint_copies.borrow_mut().1).insert(name.clone(), true);

        let copy = self.function_as(constraint, &name, parameters.clone(), &mut Vec::new());
        let same = self.function_as(constraint, &name, declared, &mut Vec::new());
        let needed = copy.0 != same.0;

        let mut copies = self.constraint_copies.borrow_mut();
        copies.1.insert(name.clone(), needed);

        if !needed {
            return own;
        }

        copies
            .0
            .push((constraint.clone(), name.clone(), parameters));

        name
    }

    /// Every copy of a constraint `constraint_function` asked for, including
    /// those they ask for in turn.
    pub fn constraint_copies(&self, prototypes: &mut Vec<String>) -> String {
        let mut out = String::new();
        let mut index = 0;

        loop {
            let next = self.constraint_copies.borrow().0.get(index).cloned();
            let Some((constraint, name, parameters)) = next else {
                break;
            };

            index += 1;
            out.push_str(
                &self
                    .function_as(&constraint, &name, parameters, prototypes)
                    .0,
            );
        }

        out
    }

    /// A function as C, and what its body was seen to give back. An
    /// `@extern` function whose calls could prove some of its checks is
    /// written under the name Croft calls it by, followed by its entry
    /// point (see `entry_points.rs`).
    fn function(&self, found: &Resolved, prototypes: &mut Vec<String>) -> (String, Option<Type>) {
        let name = self.inside_name(found);

        self.function_as(found, &name, self.parameters_of(found), prototypes)
    }

    /// A function as C, named `name` and taking `parameters`, and what its
    /// body was seen to give back. A constraint checks the `Length`s on its
    /// own parameters, as a function does: it reads what it's given at any
    /// length, so nothing else does.
    fn function_as(
        &self,
        found: &Resolved,
        name: &str,
        parameters: Vec<(String, Type)>,
        prototypes: &mut Vec<String>,
    ) -> (String, Option<Type>) {
        let context = &self.program.contexts[&found.context];
        let lengths: Vec<Vec<ConstraintUse>>;

        // Each parameter's written type and the result's, for the
        // constraints their type arguments have. A constraint's own
        // parameters are checked where it's used.
        let mut written: Vec<Option<&TypeExpr>> = Vec::new();
        let mut result_written: Option<&TypeExpr> = None;

        let (result, declared, body, constraints, return_constraints) = if found.kind
            == SymbolKind::Constraint
        {
            let Some(decl) = context
                .constraints
                .iter()
                .find(|c| c.name.name == found.name)
            else {
                return (String::new(), None);
            };

            lengths = (decl.parameters.iter())
                .map(|parameter| self.lengths_in(&found.context, &parameter.constraints))
                .collect();

            (
                Type::Bool,
                Type::Bool,
                Some(&decl.body),
                lengths.iter().map(Vec::as_slice).collect::<Vec<_>>(),
                &[][..],
            )
        } else {
            let Some(decl) = context.functions.iter().find(|f| f.name.name == found.name) else {
                return (String::new(), None);
            };

            // A generic template is compiled only as its instances.
            if !decl.type_parameters.is_empty() {
                return (String::new(), None);
            }

            let declared = self.function_result(&found.context, decl);
            let result = self.result_of(found).unwrap_or_else(|| declared.clone());

            let constraints = decl
                .parameters
                .iter()
                .flatten()
                .map(|p| p.constraints.as_slice())
                .collect();

            written = (decl.parameters.iter().flatten())
                .map(|p| p.types.first())
                .collect();
            result_written = decl.return_type.as_ref();

            (
                result,
                declared,
                decl.body.as_ref(),
                constraints,
                decl.return_constraints.as_slice(),
            )
        };

        let ranges = self.parameter_ranges(&found.context, &parameters, &constraints);
        let is_own = name == self.inside_name(found) && found.kind != SymbolKind::Constraint;

        // A whole-number parameter with no `Range` of its own may have one
        // from every call (see `program/inference.rs`). No call passes it a
        // number outside that, so it's taken in the narrow C type the range
        // fits, and the calls pass a byte or an `int` where `int` has 16 bits.
        let inferred: Vec<Option<Span>> = (ranges.iter().enumerate())
            .map(|(index, range)| match is_own && range.is_none() {
                true => self.inferred_range(found, index),
                false => None,
            })
            .collect();
        let mut narrow = narrow_inferred(&inferred);

        let spawned = is_own && self.facts.spawned.contains(found);
        let task = is_own && (spawned || self.facts.stepped.contains(found));

        // A `Range` every call passes a number inside needs no check, and its
        // parameter takes the narrow C type the `Range` fits. One a call may
        // pass a number outside is still checked, in a type that holds both
        // what the calls pass and the `Range`.
        let proven = match is_own && !task {
            true => self.ranges_proven_by_calls(found),
            false => Vec::new(),
        };

        for (index, range) in ranges.iter().enumerate() {
            let Some(range) = range else {
                continue;
            };

            let kept = match proven.iter().any(|(at, _)| *at == index) {
                true => Some(*range),
                false => (self.inferred_range(found, index))
                    .filter(|_| is_own && !task)
                    .map(|called| called.union(*range)),
            };

            let width = kept.map_or("croft_int", |kept| width_for(kept.low, kept.high));

            if width != "croft_int" {
                narrow.push((index, ranged_width(width)));
            }
        }

        let left: Vec<Vec<ConstraintUse>> = (constraints.iter().enumerate())
            .map(
                |(index, constraints)| match proven.iter().any(|(at, _)| *at == index) {
                    true => (constraints.iter())
                        .filter(|constraint| {
                            self.constant_range(&found.context, constraint).is_none()
                        })
                        .cloned()
                        .collect(),
                    false => constraints.to_vec(),
                },
            )
            .collect();
        let constraints: Vec<&[ConstraintUse]> = left.iter().map(Vec::as_slice).collect();

        let signature = self.narrowed_signature(name, &parameters, &narrow, Some(&result));
        prototypes.push(format!("{signature};"));

        let mut writer = Writer::new(self, &found.context, Returns::Value(result.clone()));
        writer.label = found.name.clone();
        writer.function = name.to_string();
        writer.task = task;
        writer.keeps_static = self
            .keeps_static(found, &parameters)
            .then(|| name.to_string());
        writer.bind_parameters(&parameters);
        writer.note_parameter_ranges(&parameters, &ranges);
        writer.note_inferred_ranges(&parameters, &inferred);
        writer.note_parameter_lengths(&parameters, &constraints);

        // GCC and Clang still learn the `Range`s no call breaks, as they
        // would from a check.
        for condition in assumed_ranges(&parameters, &proven) {
            writer.line(format!("CROFT_ASSUME({condition});"));
        }

        let place = CheckPlace {
            context: &found.context,
            label: &found.name,
        };

        let checked: Vec<Checked> = (parameters.iter().zip(&constraints).enumerate())
            .map(|(index, ((name, ty), constraints))| {
                let written = written.get(index).copied().flatten();
                (name.clone(), ty.clone(), *constraints, written)
            })
            .collect();

        // Every copy of a constraint shares one check of its arguments, and
        // so does an `@extern` function's entry point.
        let whole = self.argument_check(&c_name(found), &place, &checked);

        if let Some(call) = whole.clone() {
            let (provable, knowable) = match is_own && !task {
                true => (self.provable_ranges(found), self.provable_known(found)),
                false => (Vec::new(), Vec::new()),
            };

            match provable.is_empty() && knowable.is_empty() {
                true => writer.line(&call),
                false => {
                    let checking = Checking {
                        function: name,
                        context: &found.context,
                        parameters: &parameters,
                        narrow: &narrow,
                        constraints: &constraints,
                        result: &result,
                    };

                    writer.line(self.argument_check_line(
                        &checking,
                        &place,
                        &checked,
                        call,
                        (&provable, &knowable),
                    ));
                }
            }
        }

        writer.constraint_failures(&checked);

        // Once checked, a whole number whose `Range` fits a narrower C type
        // is worked with as a copy in that type. A task keeps its parameters
        // between steps, so it reads them where they are.
        if !task {
            let read = |name: &str| body.is_some_and(|body| computes_with(body, name));

            let either: Vec<Option<Span>> = (ranges.iter().zip(&inferred))
                .map(|(range, inferred)| range.or(*inferred))
                .collect();

            writer.narrow_parameters(&parameters, &either, read);
        }

        let before = self.start_asking();

        if let Some(body) = body {
            writer.result_kept = kept_result(found, return_constraints, result_written);
            writer.result_check =
                self.result_check(name, &place, &result, return_constraints, result_written);
            writer.result_what = format!("{}: the result", place.label);

            let length = writer.result_length(&found.context, return_constraints, &result);

            // A copy the body makes is an error at its line, or at the
            // body for one that's just a value.
            writer.at = Some(body.span);
            writer.body_block = matches!(body.kind, ExprKind::Block(_));

            let value =
                writer.growing_into(length, |writer| writer.value_into("(*out)", body, &result));

            writer.check_result(&value, &result, given_back(body));
        }

        writer.wait_for_tasks();

        if task {
            let declared = self.parameter_list(&parameters);
            let functions = writer.task_functions(name, &declared, &parameters, &result, spawned);
            self.tasks.borrow_mut().insert(name.to_string(), functions);
        }

        // The numbers a whole-number result can be, for its callers (see
        // `program/inference.rs`).
        if is_own && self.infers_result_range(found) {
            self.see_argument_range(found, RESULT, writer.given_back.flatten());
        }

        let asked = self.asked_since(before);
        let inferred = is_own && self.infers_result(found);

        // A result every call is in sight of keeps all its body gives back,
        // its inferred size. Any other is never kept in more than its
        // declared type holds, so a string result with no `Length` stays the
        // target's size.
        let returned = (writer.returned.clone()).map(|returned| match inferred {
            true => returned,
            false if self.sizes_inside_from_body(found) => {
                self.within_declared(&self.declared_result_of(found), &returned)
            }
            false => self.narrower(&returned, &declared),
        });

        if is_own && self.watching() {
            if let Some(returned) = &writer.returned {
                self.observe_result(found, returned);
            }
        }

        if is_own {
            self.see_function(found, returned.as_ref(), asked, inferred);
            self.note_function(found, &parameters, &result);
        }

        let mut code = writer.finish(&signature);

        if is_own && name != c_name(found) {
            let types = (parameters.as_slice(), &result);
            code.push_str(&self.entry_point(found, name, types, whole, prototypes));
        }

        (code, returned)
    }

    /// Whether `function`, which takes `parameters`, may keep values larger
    /// than `MOST_ON_STACK` in static storage. That's safe when no call of
    /// it can start while another is still going, so its values are never
    /// needed twice at once. Croft has no recursion, so that holds but for
    /// two cases. A function taking a `Next` runs again inside itself when
    /// a chain lists it twice. And in a program that spawns tasks, the tasks
    /// take turns while code outside them waits at a port call or a channel,
    /// so a task could call an operation while an earlier call of it
    /// waits. Functions never wait, and a task's own operations keep their values in its frame.
    pub(crate) fn keeps_static(&self, function: &Resolved, parameters: &[(String, Type)]) -> bool {
        if (parameters.iter()).any(|(_, ty)| matches!(ty, Type::Next(_))) {
            return false;
        }

        let waits = self.facts.stepped.contains(function);

        !waits || self.facts.spawned.is_empty()
    }

    /// Whether `function`'s result gets an inferred size: a function's or
    /// operation's with no `Length`, exported or not, whose body gives it a
    /// string or `Bytes`. Only one held as a value of a signature keeps the
    /// signature's sizes, since it's called where they can't be seen.
    fn infers_result(&self, function: &Resolved) -> bool {
        let from_body = matches!(function.kind, SymbolKind::Function | SymbolKind::Operation)
            && self.function_decl(function).is_some()
            && !self.facts.function_values.contains(function);

        from_body && !self.has_result_length(function)
    }

    /// Notes what the body of `function` gave back, `returned`, for the
    /// next round of `settle_sizes`, and whether it asked for more than any
    /// string or `Bytes` holds, which `asked` counts.
    fn see_function(
        &self,
        function: &Resolved,
        returned: Option<&Type>,
        asked: (i64, i64),
        inferred: bool,
    ) {
        if !self.settling.get() {
            return;
        }

        let kept = match function.kind {
            SymbolKind::Function => {
                !self.has_result_length(function) || self.sizes_inside_from_body(function)
            }
            _ => inferred,
        };

        let Some(returned) = returned.filter(|_| kept) else {
            return;
        };

        self.see_result(function, returned);

        let bytes = is_bytes(returned);
        let most = if bytes { asked.1 } else { asked.0 };

        if !inferred || !is_inferable(returned) || most <= self.max_length() {
            return;
        }

        let Some(decl) = self.function_decl(function) else {
            return;
        };

        self.see_too_long(TooLong {
            span: decl.name.span,
            place: TooLongPlace::Result {
                function: function.name.clone(),
            },
            asked: most,
            bytes,
        });
    }

    /// Notes the inferred size of each of `function`'s parameters and of its
    /// result, for hover. What a signature says of the rest is read from it.
    fn note_function(&self, function: &Resolved, parameters: &[(String, Type)], result: &Type) {
        if self.settling.get() || !self.infers_sizes(function) {
            return;
        }

        let Some(decl) = self.function_decl(function) else {
            return;
        };

        let inferred = self.inferred.borrow().parameters.clone();
        let written = decl.parameters.iter().flatten();

        for (index, ((_, ty), parameter)) in parameters.iter().zip(written).enumerate() {
            if !inferred.contains_key(&(function.clone(), index)) {
                continue;
            }

            let size = self.parameter_size(ty, SizeSource::Inferred);
            self.noted_sizes
                .borrow_mut()
                .note(parameter.name.span, size);
        }

        if self.results.borrow().contains_key(function) && !self.has_result_length(function) {
            self.note_size(decl.name.span, result, SizeSource::Inferred);
        }
    }
}

impl<'a> Generator<'a> {
    /// The built-in `Length`s among `constraints`, written in `context`, on
    /// the value itself rather than each item.
    fn lengths_in(&self, context: &str, constraints: &[ConstraintUse]) -> Vec<ConstraintUse> {
        (constraints.iter())
            .filter(|constraint| !constraint.each && constraint.name.text() == "Length")
            .filter(|constraint| {
                let found = self.model.resolve(context, None, &constraint.name);

                !found.is_some_and(|found| found.kind == SymbolKind::Constraint)
            })
            .cloned()
            .collect()
    }
}

/// Each parameter whose range in `inferred`, the one every call passes it
/// a number inside, fits a C type narrower than `croft_int`, by its place
/// among the parameters, with that type (`ranged_width` names it).
fn narrow_inferred(inferred: &[Option<Span>]) -> Vec<(usize, String)> {
    (inferred.iter().enumerate())
        .filter_map(|(index, range)| {
            let range = (*range)?;
            let width = width_for(range.low, range.high);

            (width != "croft_int").then(|| (index, ranged_width(width)))
        })
        .collect()
}
