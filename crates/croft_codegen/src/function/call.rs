//! Calls to functions, constraints and services declared in
//! Croft, to enum variants, and to native C code.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Argument, ConstraintUse, Expr, ExprKind};

use super::arguments::reads_from;
use super::block::is_plain_read;
use super::map::sets_nothing;
use super::range::{narrowed, Span};
use super::{Into, Writer};
use crate::names::{c_name, c_parameter, c_string, LONGEST_C_STRING};
use crate::program::natives::{marked, NativeCall};
use crate::program::proven_ranges::{Knowable, CHECKED, KNOWN, PROVEN};
use crate::types::bounds::{is_bytes, is_string, unbounded};
use crate::types::width::{ranged_width, width_for, width_holds};
use crate::TargetError;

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
        // One that writes all of its result needn't have it cleared first.
        if self.gen.fills_result(found, result) {
            let into = match self.gen.made_in_parts(found) {
                true => into.filter(|(target, _)| {
                    !passed.iter().any(|argument| reads_from(argument, target))
                }),
                false => into,
            };

            return self.call_to_fill(&name, passed, result, into);
        }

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

            // What a native gives back is written straight into the value
            // it goes in, cut at the room there, as a field's is.
            if let (Some(value), Some(field)) = (given, self.single_value_field(ty)) {
                if self.native_room(value, &field).is_some() {
                    let temp = self.temp(ty);
                    self.native_in(&format!("{temp}.value"), value, &field);
                    self.check_made_fields(&temp, ty, &[("value", given)]);
                    return temp;
                }
            }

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

    /// `native screen_clear(color)`: a call to the C function of that name,
    /// which the user's header declares, in plain C. Numbers, flags and
    /// plain enums go as values, a string as a NUL-ended `const char *`,
    /// `Bytes` as a `const unsigned char *`, and anything else as a pointer
    /// to its `program.h` type.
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
    ///
    /// A `Unit` result is a plain call. A number, flag or plain enum is the
    /// call's value (a flag is any number but 0). A string comes back as a
    /// `const char *`, copied into the result up to its room, and `Bytes`
    /// as many as C says it wrote into the room it's given. Anything else
    /// is written through a last parameter `T *out`, then each record in
    /// it is checked against its fields' constraints, unless the native is
    /// one of the standard adapters'.
    pub fn native_into(
        &mut self,
        function: &str,
        arguments: &[Argument],
        want: Option<&Type>,
        into: Into<'_>,
    ) -> String {
        let passed: Vec<String> = (arguments.iter())
            .map(|argument| self.native_argument(function, argument))
            .collect();

        self.gen.natives.borrow_mut().push(NativeCall {
            name: function.to_string(),
        });

        let standard = is_standard_native(function);
        let gave = self.native_gave(function);

        // Marked until the C is finished, so it's never taken for one of
        // Croft's own functions of the same name.
        let marked = marked(function);
        let function = marked.as_str();

        let want = want.cloned().unwrap_or(Type::Unit);

        if self.gen.canonical(&want) == Type::Unit {
            self.line(format!("{function}({});", passed.join(", ")));
            return "0".to_string();
        }

        if is_string(&want) {
            return self.native_string(function, passed, &want, into);
        }

        if is_bytes(&want) {
            return self.native_bytes(function, passed, &want, into);
        }

        if self.gen.is_scalar(&want) {
            let call = format!("{function}({})", passed.join(", "));

            let value = match self.gen.canonical(&want) {
                Type::Bool => format!("({call} != 0)"),
                Type::Named(_) => format!("({}) {call}", self.gen.c_type(&want)),
                _ => call,
            };

            let place = self.place_for(&want, into);
            self.line(format!("{place} = {value};"));

            // A plain enum can come back as any number its C type holds.
            if !standard {
                self.check_from_native(&place, &want, &gave);
            }

            return place;
        }

        // Anything else is written through a pointer to its program.h type,
        // in the size wanted, and checked once the user's C has written it,
        // since it can break any constraint a record in it has. The
        // standard adapters' C is Croft's own, tested with the runtime.
        let place = self.call_to(function, passed, &want, into);

        if !standard {
            self.check_from_native(&place, &want, &gave);
        }

        place
    }

    /// The type a native's string or `Bytes` result is made in when it's
    /// written into a place of type `place`. What C gives back has no size
    /// of its own, so it gets the room of the place, and is cut there as a
    /// result is. A place with no size of its own, or any other value, has
    /// none, and the value is made as it would be anywhere.
    pub(super) fn native_room(&self, value: &Expr, place: &Type) -> Option<Type> {
        if !matches!(value.kind, ExprKind::Native(..)) {
            return None;
        }

        match self.gen.owned_type(place) {
            room @ (Type::Text(_) | Type::SizedBytes(_)) => Some(room),
            _ => None,
        }
    }

    /// The room a native's string or `Bytes` result gets in a `let` of
    /// type `ty` with `constraints`: the size its `Length` gives it.
    pub(super) fn native_let_room(
        &self,
        value: &Expr,
        constraints: &[ConstraintUse],
        ty: &Type,
    ) -> Option<Type> {
        if !matches!(ty, Type::String | Type::Bytes) {
            return None;
        }

        let sized = (self.gen).parameter_type(&self.context, ty.clone(), constraints);

        self.native_room(value, &sized)
    }

    /// Writes `value`, a native giving back a string or `Bytes`, straight
    /// into `place`, of type `ty`, which nothing reads yet, cut at the room
    /// there. Gives back where the value is: `place`, or a temporary of the
    /// same room when `place` has another C type.
    pub(super) fn native_in(&mut self, place: &str, value: &Expr, ty: &Type) -> Option<String> {
        let room = self.native_room(value, ty)?;

        let ExprKind::Native(function, arguments) = &value.kind else {
            return None;
        };

        let c = self.native_into(&function.name, arguments, Some(&room), Some((place, ty)));
        self.note_evaluated(value, &room);

        Some(c)
    }

    /// The size a single-value type `ty` keeps its value in, when it's a
    /// string or `Bytes` with a size of its own.
    fn single_value_field(&self, ty: &Type) -> Option<Type> {
        let Type::Named(named) = ty else {
            return None;
        };

        self.gen.own_size(named, "value")
    }

    /// How a check of what native `function` gave back starts its
    /// message: `lamp: \`native lamp_light\` gave back`.
    fn native_gave(&self, function: &str) -> String {
        let call = format!("`native {function}` gave back");

        match self.label.is_empty() {
            true => call,
            false => format!("{}: {call}", self.label),
        }
    }

    /// One argument as native C takes it.
    fn native_argument(&mut self, function: &str, argument: &Argument) -> String {
        let value = &argument.value;
        let ty = self.type_of(value, None);

        if ty == Type::String {
            return self.c_string(function, value);
        }

        if is_bytes(&ty) {
            return self.c_bytes(value);
        }

        if self.gen.is_scalar(&ty) {
            return self.value(value, &ty);
        }

        // A map, set or option whose written type sizes what it holds is
        // passed as it's kept: std.http's natives take its header maps,
        // whose values the target's `header_length` sizes.
        let (c, kept) = self.eval(value, Some(&ty));
        let ty = match kept {
            Type::Map(..) | Type::Set(_) | Type::Option(_)
                if unbounded(&kept) == unbounded(&ty) =>
            {
                kept.clone()
            }
            _ => ty,
        };
        let c = self.convert(c, &kept, &ty);

        self.pass(c, &ty)
    }

    /// A string as C takes it: a NUL-ended `const char *`. A literal is
    /// passed as it's written. Any other string is copied into a buffer of
    /// its most length and one more, with a NUL after it. A string whose
    /// most length Croft can't tell is an error asking for a `Length`.
    fn c_string(&mut self, function: &str, value: &Expr) -> String {
        if let ExprKind::String(text) = &value.kind {
            if text.len() <= LONGEST_C_STRING && !text.contains('\0') {
                return c_string(text);
            }
        }

        let (c, ty) = self.bounded_view(value);

        // A parameter borrows the caller's string, so only its `Length`
        // says how long it can be. Any other string is kept in a type
        // with room for its most.
        let most = match (self.views.contains(&c), ty) {
            (true, _) if self.string_lengths.contains_key(&c) => self.string_lengths[&c],
            (_, Type::Text(most) | Type::Borrowed(most)) => i64::from(most),
            (false, _) => self.gen.bound(&Type::String),
            (true, _) => {
                self.no_length(function, value);
                return "\"\"".to_string();
            }
        };

        let text = self.plain_view(c);
        let copy = self.array_variable("s", "char", &(most + 1).to_string());

        self.line(format!("memcpy({copy}, {text}.text, {text}.length);"));
        self.line(format!("{copy}[{text}.length] = '\\0';"));

        copy
    }

    /// `c`, a string, as something read twice without working it out again:
    /// itself when it's a plain read, or else a view of it kept first.
    fn plain_view(&mut self, c: String) -> String {
        if is_plain_read(&c) {
            return c;
        }

        let view = self.raw_variable("v", "croft_string_view");
        self.line(format!("{view} = {c};"));

        view
    }

    /// `Bytes` as C takes them: a `const unsigned char *` to their first
    /// value. The user passes how many there are. A string's `to_bytes()`
    /// is passed as the string's own characters, with no copy.
    fn c_bytes(&mut self, value: &Expr) -> String {
        if let ExprKind::Call(callee, arguments) = &value.kind {
            if let ExprKind::Field(receiver, method) = &callee.kind {
                let is_text = self.type_of(receiver, None) == Type::String;

                if method.name == "to_bytes" && arguments.is_empty() && is_text {
                    let view = self.view(receiver);
                    let text = self.plain_view(view);

                    return format!("(const unsigned char *) {text}.text");
                }
            }
        }

        let (c, _) = self.bytes_place(value);

        let bytes = match is_plain_read(&c) {
            true => c,
            false => {
                let view = self.raw_variable("b", "croft_bytes_view");
                self.line(format!("{view} = {};", self.bytes_view_of(&c)));
                view
            }
        };

        format!("{bytes}.items")
    }

    /// The error for a string passed to `native` whose most length isn't
    /// known, which asks for a `Length` on the port's parameter when it's
    /// one, or on a `let`.
    fn no_length(&mut self, function: &str, value: &Expr) {
        let named = match &value.kind {
            ExprKind::Name(name) => Some(name.clone()),
            _ => None,
        };

        let parameter = named.as_ref().filter(|name| {
            self.gen.facts.meaning(value.id) == Some(&Meaning::Local)
                && (self.lookup(name)).is_some_and(|(c, _)| c == c_parameter(name))
        });

        let message = match (parameter, &self.port) {
            (Some(name), Some(port)) => format!(
                "`{name}` is passed to `native {function}` as a C string, so Croft needs its most length to copy it: write `{name}: String & Length(0, 64)` on the port `{port}`"
            ),
            (Some(name), None) => format!(
                "`{name}` is passed to `native {function}` as a C string, so Croft needs its most length to copy it: write `{name}: String & Length(0, 64)`"
            ),
            (None, _) => {
                let what = match &named {
                    Some(name) => format!("`{name}`"),
                    None => "This string".to_string(),
                };

                format!(
                    "{what} is passed to `native {function}` as a C string, so Croft needs its most length to copy it: give it a `Length` first, such as `let text: String & Length(0, 64) = ...`, and pass that"
                )
            }
        };

        self.gen.native_errors.borrow_mut().push(TargetError {
            message,
            span: Some(value.span),
        });
    }

    /// A native giving back a string: C returns a `const char *`, which is
    /// copied into the result, cut at the room the result has. A NULL
    /// pointer gives the empty string.
    fn native_string(
        &mut self,
        function: &str,
        passed: Vec<String>,
        want: &Type,
        into: Into<'_>,
    ) -> String {
        let place = self.place_for(want, into);
        let text = self.raw_variable("s", "const char *");
        let length = self.raw_variable("n", "size_t");

        self.line(format!("{text} = {function}({});", passed.join(", ")));
        self.line(format!("{length} = {text} == 0 ? 0 : strlen({text});"));
        self.line(format!("if ({length} > sizeof ({place}.text)) {{"));
        self.line(format!("    {length} = sizeof ({place}.text);"));
        self.line("}");
        self.line(format!("if ({length} > 0) {{"));
        self.line(format!("    memcpy({place}.text, {text}, {length});"));
        self.line("}");
        self.line(format!("{place}.length = (croft_length) {length};"));

        place
    }

    /// A native giving back `Bytes`: C is given where they go and the room
    /// there as its last two parameters, `unsigned char *out, long room`,
    /// and gives back how many it wrote. A count below 0 gives none, and
    /// one past the room gives as many as there's room for.
    fn native_bytes(
        &mut self,
        function: &str,
        mut passed: Vec<String>,
        want: &Type,
        into: Into<'_>,
    ) -> String {
        let place = self.place_for(want, into);
        let count = self.raw_variable("n", "long");
        let sized = format!("(long) sizeof ({place}.items)");

        // Bytes a `Length` from a parameter keeps get only that much room,
        // so the count, cut at the room, keeps to the `Length` too.
        let room = match self.bytes_room.take() {
            Some(most) => {
                let room = self.raw_variable("room", "long");
                self.line(format!(
                    "{room} = {most} < {sized} ? (long) {most} : {sized};"
                ));
                room
            }
            None => sized,
        };

        passed.push(format!("{place}.items"));
        passed.push(room.clone());

        self.line(format!("{count} = {function}({});", passed.join(", ")));
        self.line(format!("if ({count} < 0) {{"));
        self.line(format!("    {count} = 0;"));
        self.line(format!("}} else if ({count} > {room}) {{"));
        self.line(format!("    {count} = {room};"));
        self.line("}");
        self.line(format!("{place}.length = (croft_length) {count};"));

        place
    }
}

/// Whether a native giving back `ty` writes `Bytes`.
pub fn gives_bytes(ty: &Type) -> bool {
    is_bytes(ty)
}

/// Whether `name` is a native of the standard adapters, which their own
/// header declares: Croft's own C, such as `croft_time_today`.
fn is_standard_native(name: &str) -> bool {
    (croft_std::CONTEXTS.iter())
        .flat_map(|context| context.adapters)
        .any(|adapter| {
            croft_analysis::native::declared_names(adapter.h)
                .iter()
                .any(|declared| declared == name)
        })
}
