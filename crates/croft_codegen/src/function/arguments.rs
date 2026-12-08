//! Putting call arguments in parameter order, and passing them the C way.

use croft_analysis::Type;
use croft_syntax::ast::{Argument, Expr};

use super::{Into, Writer};
use crate::types::bounds::{is_bytes, is_string};

/// What a call passes its strings and `Bytes` to, which decides whether
/// each is fitted to its parameter's size first.
#[derive(Clone, Copy)]
enum Receiver<'r> {
    /// C that takes any length: the runtime's own operations, and natives.
    AnyLength,

    /// A body written in Croft, named for messages, which checks its
    /// parameters' own `Length`s itself when checks are on.
    Body(&'r str),

    /// A constraint, named for messages, which checks no `Length` of its
    /// parameters.
    Constraint(&'r str),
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
        self.pass_each(arguments, parameters, Receiver::Body(callee))
    }

    /// Works out each argument, as `pass_all` does, for C that takes a string
    /// or `Bytes` of any length: an operation the runtime supplies, or an
    /// adapter's `native` one.
    pub fn pass_any_length(
        &mut self,
        arguments: &[Argument],
        parameters: &[(String, Type)],
    ) -> Vec<String> {
        self.pass_each(arguments, parameters, Receiver::AnyLength)
    }

    /// Works out each argument, as `pass_all` does, for `constraint`.
    pub fn pass_to_constraint(
        &mut self,
        arguments: &[Argument],
        parameters: &[(String, Type)],
        constraint: &str,
    ) -> Vec<String> {
        self.pass_each(arguments, parameters, Receiver::Constraint(constraint))
    }

    /// Works out and passes each argument, fitting strings and `Bytes` to
    /// their parameters as `receiver` needs.
    fn pass_each(
        &mut self,
        arguments: &[Argument],
        parameters: &[(String, Type)],
        receiver: Receiver<'_>,
    ) -> Vec<String> {
        let names: Vec<String> = parameters.iter().map(|(name, _)| name.clone()).collect();
        let values = self.ordered(arguments, &names);
        let mut passed = Vec::new();

        for (parameter, value) in parameters.iter().zip(values) {
            let ty = &parameter.1;

            let passed_value = match value {
                Some(value) if is_string(ty) || is_bytes(ty) => {
                    let (view, bounded) = self.view_and_type(value, ty);
                    self.fitted(view, &bounded, parameter, receiver)
                }
                Some(value) => {
                    let c = self.value(value, ty);
                    self.pass(c, ty)
                }
                None => "0".to_string(),
            };

            passed.push(passed_value);
        }

        passed
    }

    /// A string or `Bytes` argument as a view, and the bounded type of what
    /// it borrows.
    fn view_and_type(&mut self, value: &Expr, ty: &Type) -> (String, Type) {
        if is_string(ty) {
            return self.bounded_view(value);
        }

        let (c, bounded) = self.bytes_place(value);

        (self.bytes_view_of(&c), bounded)
    }

    /// `view`, a value of type `from`, as `parameter` of `constraint` takes
    /// it, fitted to the parameter's size as `fitted` does.
    pub fn fitted_to_constraint(
        &mut self,
        view: String,
        from: &Type,
        parameter: &(String, Type),
        constraint: &str,
    ) -> String {
        self.fitted(view, from, parameter, Receiver::Constraint(constraint))
    }

    /// `view`, a value of type `from`, as `parameter` takes it in `receiver`.
    /// A body reads a string or `Bytes` parameter as no longer than its size:
    /// its arithmetic on the length, and its copies, are written for that
    /// size. So a longer value stops a checked build at the call, and is cut
    /// to that size when checks are off. A function's or an operation's
    /// parameter with a `Length` of its own is checked against it in the body,
    /// which names the program's own rule, so only an unchecked build cuts it
    /// here; a constraint checks no `Length` of its own, so the call does.
    fn fitted(
        &mut self,
        view: String,
        from: &Type,
        (name, ty): &(String, Type),
        receiver: Receiver<'_>,
    ) -> String {
        let (callee, checked_in_body) = match receiver {
            Receiver::AnyLength => return view,
            Receiver::Body(callee) => (callee, self.gen.checks()),
            Receiver::Constraint(constraint) => (constraint, false),
        };

        if !is_string(ty) && !is_bytes(ty) {
            return view;
        }

        let room = self.gen.bound(ty);

        if self.gen.bound(from) <= room {
            return view;
        }

        let shared = matches!(ty, Type::String | Type::Bytes);

        if !shared && checked_in_body {
            return view;
        }

        let (c_type, unit) = if is_bytes(ty) {
            ("croft_bytes_view", "bytes")
        } else {
            ("croft_string_view", "characters")
        };

        let fitted = self.raw_variable("view", c_type);

        self.line(format!("{fitted} = {view};"));
        self.open(format!("if ({fitted}.length > {room})"));

        if shared || !checked_in_body {
            self.line(format!(
                "CROFT_CHECK(0, \"{callee}: {name} is longer than {room} {unit}\");"
            ));
        }

        self.line(format!("{fitted}.length = {room};"));
        self.close();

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

        match c
            .strip_prefix("(*")
            .and_then(|inner| inner.strip_suffix(')'))
        {
            Some(pointer) if !pointer.contains(['(', ')', '.', ' ']) => pointer.to_string(),
            _ => format!("&{c}"),
        }
    }

    /// Calls `function` with the arguments and a temporary for the result.
    pub fn call_into(&mut self, function: &str, passed: Vec<String>, result: &Type) -> String {
        self.call_to(function, passed, result, None)
    }

    /// Calls `function`, giving back its result in `into`, a place and its
    /// type, when that has the result's C type, or else in a temporary.
    pub fn call_to(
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
