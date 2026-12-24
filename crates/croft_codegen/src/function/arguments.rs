//! Putting call arguments in parameter order, and passing them the C way.

use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::{Argument, Expr};

use super::map::sets_nothing;
use super::range::Span;
use super::{Into, Writer};
use crate::program::inference::{operation_key, TooLong, TooLongPlace};
use crate::types::bounds::{is_bytes, is_string, list_item};

/// What a call passes its strings and `Bytes` to, which decides whether
/// each is fitted to its parameter's size first.
#[derive(Clone, Copy)]
enum Receiver<'r> {
    /// C that takes any length: the runtime's own operations, natives, and
    /// constraints, which read what they're given where it is.
    AnyLength,

    /// A body written in Croft, named for messages, which checks its
    /// parameters' own `Length`s itself.
    Body(&'r str),
}

impl<'g, 'a> Writer<'g, 'a> {
    /// The argument for each parameter, by name or position.
    pub fn ordered<'e>(
        &self,
        arguments: &'e [Argument],
        parameters: &[String],
    ) -> Vec<Option<&'e Expr>> {
        let mut ordered = vec![None; parameters.len()];
        let mut position = 0;

        for argument in arguments {
            let index = match &argument.name {
                Some(name) => parameters.iter().position(|p| p == &name.name),
                None => {
                    position += 1;
                    Some(position - 1)
                }
            };

            if let Some(slot) = index.and_then(|index| ordered.get_mut(index)) {
                *slot = Some(&argument.value);
            }
        }

        ordered
    }

    /// Works out each argument for parameters of the given types, and passes
    /// it to `callee`, a body written in Croft: numbers by value, everything
    /// else by pointer. A string or `Bytes` never arrives longer than its
    /// parameter's size, which the body relies on.
    pub fn pass_all(
        &mut self,
        arguments: &[Argument],
        parameters: &[(String, Type)],
        callee: &str,
    ) -> Vec<String> {
        let passed = self.pass_each(arguments, parameters, Receiver::Body(callee), None);

        passed.into_iter().map(|(c, _)| c).collect()
    }

    /// Works out each argument for `function`, as `pass_all` does, and
    /// notes each string or `Bytes` given to a parameter whose size is
    /// inferred from its calls, for the next round of `settle_sizes`, and
    /// the range of each whole number given to one whose range is.
    pub fn pass_to(
        &mut self,
        arguments: &[Argument],
        parameters: &[(String, Type)],
        function: &Resolved,
    ) -> Vec<String> {
        if self.gen.infers_ranges(function) {
            self.see_ranges(arguments, parameters, function);
        }

        let measured =
            (self.gen.settling.get() && self.gen.infers_sizes(function)).then_some(function);
        let passed = self.pass_each(
            arguments,
            parameters,
            Receiver::Body(&function.name),
            measured,
        );

        passed.into_iter().map(|(c, _)| c).collect()
    }

    /// Notes the range of each whole number a call passes to `function`,
    /// or that it isn't known.
    fn see_ranges(
        &self,
        arguments: &[Argument],
        parameters: &[(String, Type)],
        function: &Resolved,
    ) {
        for (index, range) in self.argument_ranges(arguments, parameters) {
            self.gen.see_argument_range(function, index, range);
        }
    }

    /// Notes the range of each whole number a call passes to `operation`
    /// of `port`, or that it isn't known, as `see_ranges` does for a
    /// function. Every call to a port's operation is in sight.
    pub(super) fn see_operation_ranges(
        &self,
        port: &Resolved,
        operation: &str,
        arguments: &[Argument],
        parameters: &[(String, Type)],
    ) {
        let key = operation_key(port, operation);

        for (index, range) in self.argument_ranges(arguments, parameters) {
            self.gen.see_argument_range(&key, index, range);
        }
    }

    /// The range of each whole number a call passes, by the place of its
    /// parameter, when it's known. Working out an argument mustn't be able
    /// to `set` anything, so what's known of each holds at the call.
    fn argument_ranges(
        &self,
        arguments: &[Argument],
        parameters: &[(String, Type)],
    ) -> Vec<(usize, Option<Span>)> {
        let names: Vec<String> = parameters.iter().map(|(name, _)| name.clone()).collect();
        let values = self.ordered(arguments, &names);
        let settled = arguments
            .iter()
            .all(|argument| sets_nothing(&argument.value));

        (parameters.iter().zip(values).enumerate())
            .filter(|(_, ((_, ty), _))| *ty == Type::Int)
            .map(|(index, (_, value))| {
                let range = value
                    .filter(|_| settled)
                    .and_then(|value| self.range_of(value));

                (index, range)
            })
            .collect()
    }

    /// Notes `given`, the type of what a call passes to the parameter at
    /// `index` of `function`, and whether making it asked for more than any
    /// string or `Bytes` holds, which `asked` counts.
    fn see_parameter(
        &self,
        function: &Resolved,
        (index, (name, _)): (usize, &(String, Type)),
        (value, given): (&Expr, &Type),
        asked: (i64, i64),
    ) {
        // A list is kept in the widest any call passes too, so a list
        // parameter needs no `Length` of its own.
        if list_item(given).is_some() {
            self.gen.see_argument(function, index, given);
            return;
        }

        if !is_string(given) && !is_bytes(given) {
            return;
        }

        self.gen.see_argument(function, index, given);

        let bytes = is_bytes(given);
        let most = if bytes { asked.1 } else { asked.0 };

        if most <= self.gen.max_length() {
            return;
        }

        let Some(parameter) = (self.gen.function_decl(function))
            .and_then(|decl| decl.parameters.as_ref()?.get(index))
        else {
            return;
        };

        // The parameter only borrows what it's given, so the value that's
        // too long is the argument, which a `let` with a `Length` can keep.
        self.gen.see_too_long(TooLong {
            span: value.span,
            place: TooLongPlace::Argument {
                function: function.name.clone(),
                name: name.clone(),
                value: value.text(),
                most: self
                    .gen
                    .length_bound(&function.context, &parameter.constraints),
            },
            asked: most,
            bytes,
        });
    }

    /// Works out each argument, as `pass_all` does, for C that takes a string
    /// or `Bytes` of any length: an operation the runtime supplies, or an
    /// adapter's `native` one.
    pub fn pass_any_length(
        &mut self,
        arguments: &[Argument],
        parameters: &[(String, Type)],
    ) -> Vec<String> {
        let passed = self.pass_each(arguments, parameters, Receiver::AnyLength, None);

        passed.into_iter().map(|(c, _)| c).collect()
    }

    /// Works out each argument, as `pass_all` does, for a constraint, which
    /// reads a string or `Bytes` where it is, however long. Each comes with
    /// the type of what it passes, which picks the constraint's function.
    pub fn pass_to_constraint(
        &mut self,
        arguments: &[Argument],
        parameters: &[(String, Type)],
    ) -> Vec<(String, Type)> {
        self.pass_each(arguments, parameters, Receiver::AnyLength, None)
    }

    /// Works out and passes each argument, fitting strings and `Bytes` to
    /// their parameters as `receiver` needs, with the type of what each one
    /// passes: for a string or `Bytes`, the bounded type of what it borrows.
    /// Each string or `Bytes` passed is noted for `measured`, a function
    /// whose parameters get inferred sizes, when there is one.
    fn pass_each(
        &mut self,
        arguments: &[Argument],
        parameters: &[(String, Type)],
        receiver: Receiver<'_>,
        measured: Option<&Resolved>,
    ) -> Vec<(String, Type)> {
        let names: Vec<String> = parameters.iter().map(|(name, _)| name.clone()).collect();
        let values = self.ordered(arguments, &names);
        let mut passed = Vec::new();

        for (index, (parameter, value)) in parameters.iter().zip(values).enumerate() {
            let ty = &parameter.1;

            let passed_value = match value {
                Some(value) if is_string(ty) || is_bytes(ty) => {
                    let before = self.gen.start_asking();
                    let (view, bounded) = self.view_and_type(value, ty);
                    let asked = self.gen.asked_since(before);

                    if let Some(function) = measured {
                        self.see_parameter(function, (index, parameter), (value, &bounded), asked);
                    }

                    let fitted = self.fitted(view, &bounded, parameter, receiver);

                    (fitted, bounded)
                }
                // A list given to a parameter sized from its calls is
                // noted in the size it has, so the parameter has room for
                // it: one `map` or `filter` made is as long as its list.
                Some(value) if measured.is_some() && list_item(ty).is_some() => {
                    let (c, given) = self.eval(value, Some(ty));

                    if let Some(function) = measured {
                        self.see_parameter(function, (index, parameter), (value, &given), (0, 0));
                    }

                    let c = self.convert(c, &given, ty);

                    (self.pass(c, ty), ty.clone())
                }
                Some(value) => {
                    let c = self.value(value, ty);

                    (self.pass(c, ty), ty.clone())
                }
                None => ("0".to_string(), ty.clone()),
            };

            passed.push(passed_value);
        }

        passed
    }

    /// A string or `Bytes` argument as a view, and the bounded type of what
    /// it borrows.
    fn view_and_type(&mut self, value: &Expr, ty: &Type) -> (String, Type) {
        // What a native gives back is made in the room of the parameter's
        // `Length`, since it has no size of its own.
        if let Some(room) = self.native_room(value, ty) {
            let (c, bounded) = self.eval(value, Some(&room));

            return match is_string(ty) {
                true => (self.view_of(&c), bounded),
                false => (self.bytes_view_of(&c), bounded),
            };
        }

        if is_string(ty) {
            return self.bounded_view(value);
        }

        let (c, bounded) = self.bytes_place(value);

        (self.bytes_view_of(&c), bounded)
    }

    /// `view`, a value of type `from`, as `parameter` takes it in `receiver`.
    /// A body reads a string or `Bytes` parameter as no longer than its size:
    /// its arithmetic on the length, and its copies, are written for that
    /// size. So a longer value stops the program at the call. A parameter
    /// with a `Length` of its own is checked against it in the body, which
    /// names the program's own rule, so it's passed as it is.
    fn fitted(
        &mut self,
        view: String,
        from: &Type,
        (name, ty): &(String, Type),
        receiver: Receiver<'_>,
    ) -> String {
        let Receiver::Body(callee) = receiver else {
            return view;
        };

        if !is_string(ty) && !is_bytes(ty) {
            return view;
        }

        let room = self.gen.bound(ty);

        if self.gen.bound(from) <= room {
            return view;
        }

        if !matches!(ty, Type::String | Type::Bytes) {
            return view;
        }

        let (c_type, unit) = if is_bytes(ty) {
            ("croft_bytes_view", "bytes")
        } else {
            ("croft_string_view", "characters")
        };

        let fitted = self.raw_variable("view", c_type);

        self.line(format!("{fitted} = {view};"));

        self.line(format!(
            "CROFT_CHECK({fitted}.length <= {room}, \"{callee}: {name} is longer than {room} {unit}\");"
        ));

        fitted
    }

    /// Passes `c`, a value of `ty`, the way a parameter takes it: a string or
    /// `Bytes` as a view, a number by value, and anything else by pointer.
    pub fn pass(&self, c: String, ty: &Type) -> String {
        if is_string(ty) {
            return self.view_of(&c);
        }

        if is_bytes(ty) {
            return self.bytes_view_of(&c);
        }

        if self.gen.is_scalar(ty) {
            return c;
        }

        match pointer_of(&c) {
            Some(pointer) => pointer.to_string(),
            None => format!("&{c}"),
        }
    }

    /// Calls `function` with the arguments and a temporary for the result.
    pub fn call_into(&mut self, function: &str, passed: Vec<String>, result: &Type) -> String {
        self.call_to(function, passed, result, None)
    }

    /// Calls `function`, as `call_to` does, without clearing the place for
    /// its result first: an adapter function whose body is native C clears
    /// or writes the whole of its result itself.
    pub fn call_to_fill(
        &mut self,
        function: &str,
        mut passed: Vec<String>,
        result: &Type,
        into: Into<'_>,
    ) -> String {
        let place = self.place_to_fill(result, into);

        passed.push(format!("&{place}"));
        self.line(format!("{function}({});", passed.join(", ")));
        place
    }

    /// Calls `function`, giving back its result in `into`, a place and its
    /// type, when that has the result's C type, or else in a temporary.
    pub fn call_to(
        &mut self,
        function: &str,
        passed: Vec<String>,
        result: &Type,
        into: Into<'_>,
    ) -> String {
        // A function that may write its result in parts is never given a
        // place one of its arguments reads from: `pair = swapped(pair)`
        // makes the new pair apart and then copies it.
        let into =
            into.filter(|(target, _)| !passed.iter().any(|argument| reads_from(argument, target)));

        self.call_sharing(function, passed, result, into)
    }

    /// Calls `function` as `call_to` does, but may give it a place its
    /// arguments read from, for a function that reads all it needs before
    /// it writes its result: `state = step(state)` changes the state
    /// where it is.
    pub fn call_sharing(
        &mut self,
        function: &str,
        mut passed: Vec<String>,
        result: &Type,
        into: Into<'_>,
    ) -> String {
        let place = self.place_for(result, into);

        passed.push(format!("&{place}"));
        self.line(format!("{function}({});", passed.join(", ")));
        place
    }
}

/// Whether the C argument `argument` reads from `place` or a part of it, or
/// from what holds it: `&t`, `&t.items[0]` and `CROFT_VIEW(t.name)` all read
/// from `t.name`.
pub(super) fn reads_from(argument: &str, place: &str) -> bool {
    let root = place.split(['.', '[']).next().unwrap_or(place);
    let bytes = argument.as_bytes();
    let mut from = 0;

    while let Some(found) = argument[from..].find(root) {
        let at = from + found;
        let end = at + root.len();
        let before = at.checked_sub(1).map(|i| bytes[i]);
        let after = bytes.get(end).copied();
        let names = |byte: Option<u8>| byte.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_');

        if !names(before) && !names(after) {
            return true;
        }

        from = end;
    }

    false
}

/// The pointer `c` reads through, when it's just that: `p_state` for
/// `(*p_state)`, and `out` for `(*out)`.
pub fn pointer_of(c: &str) -> Option<&str> {
    let pointer = c.strip_prefix("(*")?.strip_suffix(')')?;

    (!pointer.contains(['(', ')', '.', ' '])).then_some(pointer)
}
