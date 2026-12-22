//! Calls to functions, constraints and services declared in
//! Croft, to enum variants, and to native C code.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Argument, Expr, ExprKind};

use super::block::is_plain_read;
use super::map::sets_nothing;
use super::range::{narrowed, Span};
use super::{Into, Writer};
use crate::names::{c_name, c_parameter};
use crate::program::natives::{NativeCall, NativeParameter};
use crate::program::proven_ranges::{Knowable, CHECKED, KNOWN, PROVEN};
use crate::types::bounds::{is_bytes, unbounded};
use crate::types::width::{ranged_width, width_for, width_holds};

impl<'g, 'a> Writer<'g, 'a> {
    /// A call, giving back its value in `into` when it can be written there.
    pub fn call(
        &mut self,
        value: &Expr,
        callee: &Expr,
        arguments: &[Argument],
        ty: &Type,
        into: Into<'_>,
    ) -> String {
        match self.gen.facts.meaning(value.id).cloned() {
            Some(Meaning::Method) => {
                let ExprKind::Field(receiver, method) = &callee.kind else {
                    return "0".to_string();
                };

                self.method(receiver, &method.name, arguments, ty, into)
            }
            Some(Meaning::Builtin(name)) => self.builtin(&name, arguments, ty, into),
            Some(Meaning::Variant(owner, variant, error)) => {
                self.variant_call(&owner, &variant, error.as_ref(), arguments, ty, into)
            }
            Some(Meaning::Declared(found)) => self.call_declared(&found, arguments, ty, into),
            Some(Meaning::CallValue(signature)) => {
                self.call_value(callee, &signature, arguments, into)
            }
            Some(Meaning::CallNext) => self.call_next(arguments, into),
            Some(Meaning::RunChain(signature, _)) => {
                self.run_chain(callee, &signature, arguments, into)
            }
            _ => "0".to_string(),
        }
    }

    /// `handler(request)`: a call to the function a value of `signature`
    /// holds, passed its arguments as every function that fits it takes
    /// them, after what it copied when the value holds a closure.
    fn call_value(
        &mut self,
        callee: &Expr,
        signature: &Resolved,
        arguments: &[Argument],
        into: Into<'_>,
    ) -> String {
        let function = self.value(callee, &Type::Signature(signature.clone()));
        let parameters = self.gen.signature_parameters(signature);
        let mut passed = self.pass_all(arguments, &parameters, &signature.name);
        let result = self.gen.signature_result(signature);

        if self.gen.is_closing(signature) {
            passed.insert(0, format!("&{function}.captured"));
            return self.call_to(&format!("{function}.call"), passed, &result, into);
        }

        self.call_to(&format!("({function})"), passed, &result, into)
    }

    /// A lambda given as a value of `signature`. It's written as a C
    /// function named for where it's written, and the value is that
    /// function, or for a named signature with closures, the function with
    /// a copy of each name it reads from around it.
    pub fn lifted_lambda(&mut self, lambda: &Expr, signature: &Resolved) -> String {
        let ExprKind::Lambda(written, body) = &lambda.kind else {
            return "0".to_string();
        };

        // Named for its file and place, so lambdas in two files of one
        // context never share a name.
        let span = lambda.span;

        let found = Resolved {
            context: self.context.clone(),
            name: format!("lambda_{}_{}_{}", span.source.0, span.line, span.column),
            kind: SymbolKind::Function,
        };

        let name = c_name(&found);
        let names: Vec<String> = written.iter().map(|p| p.name.clone()).collect();
        let captures = self.capture_types(lambda);

        if !captures.is_empty() {
            self.gen.note_closure(&name, signature, &captures);
        }

        self.gen.write_lifted(
            &name,
            &self.context.clone(),
            &names,
            signature,
            &captures,
            body,
        );

        if !self.gen.is_closing(signature) {
            return name;
        }

        self.closure_value(&name, signature, &captures)
    }

    /// Calls `found` as `name`, which may be given a place its arguments
    /// read from unless it can write its result in parts.
    fn call_declared_to(
        &mut self,
        found: &Resolved,
        (passed, name): (Vec<String>, String),
        result: &Type,
        into: Into<'_>,
    ) -> String {
        if self.gen.made_in_parts(found) {
            return self.call_to(&name, passed, result, into);
        }

        self.call_sharing(&name, passed, result, into)
    }

    /// Whether every argument of a call given to a parameter with a constant
    /// `Range` in `provable` (from `provable_ranges` or `operation_ranges`)
    /// is already known to be inside it, so the function needn't check it.
    /// Working out an argument mustn't be able to `set` anything, so what's
    /// known of each holds at the call.
    pub(super) fn proves_ranges(
        &self,
        provable: &[(usize, Vec<Span>)],
        arguments: &[Argument],
        parameters: &[(String, Type)],
    ) -> bool {
        if provable.is_empty() || !arguments.iter().all(|a| sets_nothing(&a.value)) {
            return false;
        }

        let names: Vec<String> = parameters.iter().map(|(name, _)| name.clone()).collect();
        let values = self.ordered(arguments, &names);

        provable.iter().all(|(index, spans)| {
            let known = values
                .get(*index)
                .copied()
                .flatten()
                .and_then(|value| self.range_of(value));

            known.is_some_and(|known| {
                (spans.iter()).all(|span| known.low >= span.low && known.high <= span.high)
            })
        })
    }

    /// Whether every argument of a call given to a parameter with
    /// constraints in `knowable` (from `provable_known` or
    /// `operation_known`) is one `croft check` worked out and found keeps
    /// them, while the call also proves every `Range` the function could
    /// leave out (`proven`, for those in `provable`). `owner` declares the
    /// parameters: the function, or the port of an adapter's operation.
    pub(super) fn knows_kept(
        &self,
        knowable: &[Knowable],
        (provable, proven): (&[(usize, Vec<Span>)], bool),
        arguments: &[Argument],
        parameters: &[(String, Type)],
        owner: &Resolved,
    ) -> bool {
        if knowable.is_empty() || (!provable.is_empty() && !proven) {
            return false;
        }

        if !arguments.iter().all(|a| sets_nothing(&a.value)) {
            return false;
        }

        let names: Vec<String> = parameters.iter().map(|(name, _)| name.clone()).collect();
        let values = self.ordered(arguments, &names);

        knowable.iter().all(|(index, constraints)| {
            let Some(value) = values.get(*index).copied().flatten() else {
                return false;
            };

            (constraints.iter()).all(|constraint| {
                (self.gen.model).known_to_keep(&self.context, value, owner, constraint)
            })
        })
    }

    /// `passed`, with each constant given to a parameter whose `Range` in
    /// `provable` fits a narrower C type cast to that type, which the
    /// function takes the parameter in once every call proves its `Range`
    /// (see `program/proven_ranges.rs`). Only a constant is cast: the C
    /// compiler works it out whichever type the parameter ends up in, while
    /// a cast of anything else costs code when the function keeps taking a
    /// `croft_int`. zsdcc warns of an overflow at a constant with no cast.
    pub(super) fn narrowed_constants(
        &self,
        mut passed: Vec<String>,
        provable: &[(usize, Vec<Span>)],
        arguments: &[Argument],
        parameters: &[(String, Type)],
    ) -> Vec<String> {
        let names: Vec<String> = parameters.iter().map(|(name, _)| name.clone()).collect();
        let values = self.ordered(arguments, &names);

        for (index, spans) in provable {
            let low = spans.iter().map(|span| span.low).max();
            let high = spans.iter().map(|span| span.high).min();

            let (Some(low), Some(high)) = (low, high) else {
                continue;
            };

            let width = width_for(low, high);
            let (fits_low, fits_high) = width_holds(width);

            let constant = (values.get(*index).copied().flatten())
                .and_then(|value| self.range_of(value))
                .filter(|known| known.low == known.high)
                .is_some_and(|known| known.low >= fits_low && known.high <= fits_high);

            if !constant {
                continue;
            }

            if let Some(c) = passed.get_mut(*index) {
                *c = narrowed(c, &ranged_width(width));
            }
        }

        passed
    }

    /// For a call to `function` that doesn't prove the `Range`s in
    /// `provable` it could leave out, the marker for those `Range`s' check,
    /// written here so the call can make it itself, and `CHECKED` to name
    /// the call with. `parameters` are the C names the function's own
    /// definition gives its parameters. Only a call passing each of those
    /// arguments as a plain read can: the check reads it again just before
    /// the call, so it must be the same number. Any other call is named as
    /// it is, and the function checks.
    pub(super) fn may_check_ranges(
        &mut self,
        function: &str,
        provable: &[(usize, Vec<Span>)],
        parameters: &[String],
        passed: &[String],
    ) -> &'static str {
        let arguments: Option<Vec<(String, String)>> = (provable.iter())
            .map(|(index, _)| {
                let name = parameters.get(*index)?;
                let argument = passed
                    .get(*index)
                    .filter(|argument| is_plain_read(argument))?;

                Some((name.clone(), argument.clone()))
            })
            .collect();

        match arguments {
            Some(arguments) if !arguments.is_empty() => {
                let line = self.gen.checked_call_line(function, arguments);
                self.line(line);
                CHECKED
            }
            _ => "",
        }
    }

    /// A call to a function, constraint, service or
    /// single-value type declared in Croft.
    fn call_declared(
        &mut self,
        found: &Resolved,
        arguments: &[Argument],
        ty: &Type,
        into: Into<'_>,
    ) -> String {
        if found.kind == SymbolKind::Value {
            let inner = self
                .gen
                .model
                .single_value_inner(ty)
                .unwrap_or(Type::Unknown);

            let given = arguments.first().map(|argument| &argument.value);
            let value = given.map_or("0".to_string(), |value| self.value(value, &inner));
            return self.wrap_single_value(value, ty, given);
        }

        let parameters = self.gen.parameters_of(found);

        if found.kind == SymbolKind::Constraint {
            let passed = self.pass_to_constraint(arguments, &parameters);

            return self.call_constraint(found, passed, into);
        }

        let provable = self.gen.provable_ranges(found);
        let knowable = self.gen.provable_known(found);
        let proven = self.proves_ranges(&provable, arguments, &parameters);
        let known = self.knows_kept(
            &knowable,
            (&provable, proven),
            arguments,
            &parameters,
            found,
        );
        let passed = self.pass_to(arguments, &parameters, found);
        let castable = self.gen.parameter_constant_ranges(found);
        let passed = self.narrowed_constants(passed, &castable, arguments, &parameters);
        let inside = self.gen.inside_name(found);

        // A call that proves every `Range` the function could leave out, or
        // could check them itself, is named with `KNOWN`, `PROVEN` or
        // `CHECKED` until every call is written (see
        // `program/proven_ranges.rs`). One that can't prove them, to an
        // `@extern` function with an entry point, calls the entry point,
        // which checks them.
        let name = match (known, proven) {
            (true, _) => format!("{KNOWN}{inside}"),
            (false, true) => format!("{PROVEN}{inside}"),
            (false, false) if self.gen.has_entry_point(found) => c_name(found),
            (false, false) => {
                let names: Vec<String> = (parameters.iter())
                    .map(|(name, _)| c_parameter(name))
                    .collect();

                let renamed = self.may_check_ranges(&inside, &provable, &names, &passed);
                format!("{renamed}{inside}")
            }
        };

        let passed = (passed, name);

        let result = match self.gen.result_of(found) {
            Some(result) => self.gen.keep_bound(&result, ty),
            None => ty.clone(),
        };

        let stepped = self.task && self.gen.facts.stepped.contains(found);

        if stepped {
            return self.step_call(found, passed.0, &result, into);
        }

        self.call_declared_to(found, passed, &result, into)
    }

    /// `native zx_cls()`: arguments as Croft passes them, and a pointer for the
    /// result when there is one. The prototype is written from the call.
    pub fn native(
        &mut self,
        function: &str,
        arguments: &[Argument],
        want: Option<&Type>,
    ) -> String {
        self.native_into(function, arguments, want, None)
    }

    /// A native call, as `native` writes it, giving back its result in
    /// `into` when that place has its C type.
    pub fn native_into(
        &mut self,
        function: &str,
        arguments: &[Argument],
        want: Option<&Type>,
        into: Into<'_>,
    ) -> String {
        let mut passed = Vec::new();
        let mut parameters = Vec::new();

        for argument in arguments {
            let ty = self.type_of(&argument.value, None);

            if ty == Type::String {
                parameters.push(other("croft_string_view"));
                passed.push(self.view(&argument.value));
                continue;
            }

            if is_bytes(&ty) {
                parameters.push(other("croft_bytes_view"));
                passed.push(self.bytes_view(&argument.value));
                continue;
            }

            // A whole number with a `Range` is given in a type that holds
            // it, which C converts it to as it's passed. Its `Range` was
            // checked where it was made, so none is cut short.
            if ty == Type::Int {
                parameters.push(NativeParameter::Whole {
                    range: self.written_range(&argument.value),
                    name: argument_name(argument),
                });
                passed.push(self.value(&argument.value, &Type::Int));
                continue;
            }

            // A map, set or option whose written type sizes what it holds is
            // passed as it's kept: std.http's natives take its header maps,
            // whose values the target's `header_length` sizes.
            let (c, kept) = self.eval(&argument.value, Some(&ty));
            let ty = match kept {
                Type::Map(..) | Type::Set(_) | Type::Option(_)
                    if unbounded(&kept) == unbounded(&ty) =>
                {
                    kept.clone()
                }
                _ => ty,
            };
            let c = self.convert(c, &kept, &ty);
            let c_type = self.gen.c_type(&ty);

            parameters.push(NativeParameter::Other(if self.gen.is_scalar(&ty) {
                c_type
            } else {
                format!("const {c_type} *")
            }));

            passed.push(self.pass(c, &ty));
        }

        if let Some(wanted) = want.filter(|want| gives_bytes(want)) {
            return self.native_bytes(function, (passed, parameters), wanted, into);
        }

        // Native C always writes a full string or list, whatever size is
        // wanted, but `Bytes` in the size wanted, as `Files.read(path, most)`
        // has room for the most any call asks for.
        let result = want.map_or(Type::Unit, full_keeping_bytes);
        parameters.push(NativeParameter::Other(format!(
            "{} *",
            self.gen.c_type(&result)
        )));

        self.gen.natives.borrow_mut().push(NativeCall {
            name: function.to_string(),
            parameters,
        });

        self.call_to(function, passed, &result, into)
    }

    /// A native giving back `Bytes`, alone or in a `Result`: it is given a
    /// `croft_bytes_writer` for them, so they go straight into `wanted`'s
    /// size, however large, and then the `Result` without them, if any.
    fn native_bytes(
        &mut self,
        function: &str,
        (mut passed, mut parameters): (Vec<String>, Vec<NativeParameter>),
        wanted: &Type,
        into: Into<'_>,
    ) -> String {
        let wanted = self.gen.owned_type(wanted);
        let temp = self.place_for(&wanted, into);
        let writer = self.raw_variable("writer", "croft_bytes_writer");

        let bytes = match &wanted {
            Type::Result(..) => format!("{temp}.value"),
            _ => temp.clone(),
        };

        self.line(format!(
            "croft_bytes_writer_to(CROFT_BYTES_OUT({bytes}), &{writer});"
        ));

        parameters.push(other("croft_bytes_writer *"));
        passed.push(format!("&{writer}"));

        let outcome = match &wanted {
            Type::Result(_, error) => Some(Type::result(Type::Unit, (**error).clone())),
            _ => None,
        };

        let done = outcome.as_ref().map(|outcome| {
            let done = self.temp(outcome);
            parameters.push(NativeParameter::Other(format!(
                "{} *",
                self.gen.c_type(outcome)
            )));
            passed.push(format!("&{done}"));
            done
        });

        self.line(format!("{function}({});", passed.join(", ")));

        self.gen.natives.borrow_mut().push(NativeCall {
            name: function.to_string(),
            parameters,
        });

        let Some(done) = done else {
            return temp;
        };

        self.line(format!("{temp}.ok = {done}.ok;"));
        self.line(format!("{temp}.error = {done}.error;"));

        temp
    }
}

/// The name a native's argument gives the C type of its parameter: the one
/// written before it, `x: ...`, or else the name it reads, the `x` of `x`
/// or of `position.x`. Anything else has none.
fn argument_name(argument: &Argument) -> Option<String> {
    if let Some(name) = &argument.name {
        return Some(name.name.clone());
    }

    match &argument.value.kind {
        ExprKind::Name(name) => Some(name.clone()),
        ExprKind::Field(_, field) => Some(field.name.clone()),
        _ => None,
    }
}

/// A native's parameter of the C type `c_type`.
fn other(c_type: &str) -> NativeParameter {
    NativeParameter::Other(c_type.to_string())
}

/// `ty` with every string and list full, as `unbounded` makes it, but each
/// `Bytes` in the size it has.
fn full_keeping_bytes(ty: &Type) -> Type {
    match ty {
        Type::SizedBytes(_) | Type::Bytes => ty.clone(),
        Type::Option(item) => Type::option(full_keeping_bytes(item)),
        Type::Result(value, error) => {
            Type::result(full_keeping_bytes(value), full_keeping_bytes(error))
        }
        other => unbounded(other),
    }
}

/// Whether a native giving back `ty` writes `Bytes`: `Bytes` itself, or a
/// `Result` of them.
pub fn gives_bytes(ty: &Type) -> bool {
    match ty {
        Type::Result(value, _) => is_bytes(value),
        ty => is_bytes(ty),
    }
}
