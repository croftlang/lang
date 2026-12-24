//! Method calls: port operations through the target's adapter, and the
//! built-in methods of every other type.

use croft_analysis::builtin_members::zero_argument_method;
use croft_analysis::standard::CONSOLE_CONTEXT;
use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Argument, Expr, ExprKind};

use super::block::is_plain_read;
use super::interpolation::digits_function;
use super::range::{is_atom, Span};
use super::{Into, Writer};
use crate::names::{c_name, c_string, LONGEST_C_STRING};
use crate::program::constraints::{CheckPlace, Checked};
use crate::program::proven_ranges::{KNOWN, PROVEN};
use crate::types::bounds::{is_bytes, is_string};

/// The most characters a whole number takes as text: `-2147483648`.
const INT_DIGITS: i64 = 11;

/// The most characters a whole number takes in hexadecimal: its 32 bits.
const HEX_DIGITS: i64 = 8;

/// The most characters a `Float` takes as text, with six significant
/// digits: `-1.23457e-308`.
const FLOAT_DIGITS: i64 = 13;

impl<'g, 'a> Writer<'g, 'a> {
    /// `receiver.name(arguments)`, chosen by the type of `receiver`.
    pub fn method(
        &mut self,
        receiver: &Expr,
        name: &str,
        arguments: &[Argument],
        ty: &Type,
        into: Into<'_>,
    ) -> String {
        let receiver_type = self.type_of(receiver, None);

        if arguments.is_empty() && zero_argument_method(&receiver_type, name).is_some() {
            return self.property(receiver, name);
        }

        match &receiver_type {
            Type::Port(port) => self.port_call(port, name, arguments, ty, into),
            Type::Channel(channel) => self.channel_call(channel, name, arguments, ty),
            Type::Int | Type::Float | Type::Decimal(_) | Type::String if name == "format" => {
                let Some(ExprKind::String(codes)) = arguments.first().map(|a| &a.value.kind) else {
                    return "0".to_string();
                };

                self.formatted(receiver, codes).0
            }
            Type::String => {
                let (text, bounded) = self.bounded_view(receiver);
                self.string_method((&text, &bounded), name, arguments, ty)
            }
            // A map or set is used in the sizes it's kept in, such as a
            // field's `Map<String & Length(0, 64), String>`.
            Type::Map(..) => {
                let (map, kept) = self.eval(receiver, Some(&receiver_type));
                let Type::Map(key, value) = &kept else {
                    return "0".to_string();
                };

                self.map_method(&map, key, value, name, arguments, ty)
            }
            Type::Set(..) => {
                let (set, kept) = self.eval(receiver, Some(&receiver_type));
                let Type::Set(item) = &kept else {
                    return "0".to_string();
                };

                self.set_method(&set, item, name, arguments)
            }
            Type::Bytes => {
                let (bytes, bounded) = self.bytes_place(receiver);
                self.bytes_method((&bytes, &bounded), name, arguments, ty)
            }
            Type::Int | Type::Float | Type::Decimal(_) if name == "to_string" => {
                self.number_text(receiver, &receiver_type).0
            }
            Type::Decimal(places) if name == "round" => {
                let number = self.value(receiver, &Type::Decimal(*places));

                format!(
                    "croft_divide_even({number}, {}L)",
                    crate::types::constant::scale(*places)
                )
            }
            Type::Int if name == "to_float" => {
                format!("((double) {})", self.value(receiver, &Type::Int))
            }
            Type::Float if name == "round" || name == "floor" => {
                format!("croft_float_{name}({})", self.value(receiver, &Type::Float))
            }
            Type::Int if name == "to_hex" => {
                let number = self.value(receiver, &Type::Int);
                let digits = self.gen.text_type(HEX_DIGITS);
                let temp = self.temp(&digits);
                self.line(format!("croft_int_to_hex({number}, CROFT_OUT({temp}));"));
                temp
            }
            Type::List(_) => {
                let (list, bounded) = self.eval(receiver, None);

                // `get` and `set` at a place the list always has need no
                // test that it's there.
                let known = matches!(name, "get" | "set")
                    && (arguments.first())
                        .is_some_and(|place| self.has_place(receiver, &place.value, &bounded));

                self.list_method(&list, (&bounded, known), name, arguments, (ty, into))
            }
            Type::Option(_) if name == "unwrap_or" => {
                if let Some(item) = self.known_item(receiver, arguments, ty) {
                    return item;
                }

                let (option, bounded) = self.eval(receiver, None);
                let Type::Option(item) = bounded else {
                    return "0".to_string();
                };
                self.option_method(&option, &item, name, arguments, ty)
            }
            Type::Option(_) => {
                let (option, bounded) = self.eval(receiver, None);
                let Type::Option(item) = bounded else {
                    return "0".to_string();
                };
                self.option_method(&option, &item, name, arguments, ty)
            }
            Type::Result(..) => {
                let (result, bounded) = self.eval(receiver, None);
                let Type::Result(value, error) = bounded else {
                    return "0".to_string();
                };
                self.result_method(&result, (&value, &error), name, arguments, ty)
            }
            _ => "0".to_string(),
        }
    }

    /// `number.to_string()` for a number of type `ty`: a temporary holding
    /// the text, and its type, sized for the longest text the type can give.
    pub(super) fn number_text(&mut self, number: &Expr, ty: &Type) -> (String, Type) {
        if *ty == Type::Int {
            if let Some(span) = self.range_of(number) {
                return self.ranged_number_text(number, span);
            }
        }

        let (digits, function) = match ty {
            Type::Float => (self.gen.text_type(FLOAT_DIGITS), "croft_float_to_string"),
            Type::Decimal(_) => (Type::String, "croft_decimal_to_string"),
            _ => (self.gen.text_type(INT_DIGITS), "croft_int_to_string"),
        };

        let value = self.value(number, ty);
        let temp = self.temp(&digits);

        let arguments = match ty {
            Type::Decimal(places) => format!("{value}, {places}"),
            _ => value,
        };

        self.line(format!("{function}({arguments}, CROFT_OUT({temp}));"));

        (temp, digits)
    }

    /// `number.to_string()` for a whole number that's always inside `span`,
    /// with room for only as many characters as `span` can need. One that
    /// fits 16 bits is turned into text in an `unsigned int` or an `int`,
    /// which an 8-bit machine works out far faster than a 32-bit `long`:
    /// its digits are added to an empty string with no check for room.
    fn ranged_number_text(&mut self, number: &Expr, span: Span) -> (String, Type) {
        let longest = span.low.to_string().len().max(span.high.to_string().len());
        let digits = self.gen.text_type(longest as i64);

        let value = self.value(number, &Type::Int);
        let temp = self.temp(&digits);

        let fitting = digits_function(span).filter(|_| self.gen.bound(&digits) >= longest as i64);

        let Some((function, ty, _)) = fitting else {
            self.line(format!("croft_int_to_string({value}, CROFT_OUT({temp}));"));
            return (temp, digits);
        };

        self.line(format!("{temp}.length = 0;"));
        self.line(format!(
            "{function}({}, CROFT_END({temp}));",
            cast(ty, &value)
        ));

        (temp, digits)
    }

    /// A port operation calls the adapter this target binds to the port.
    fn port_call(
        &mut self,
        port: &Resolved,
        name: &str,
        arguments: &[Argument],
        ty: &Type,
        into: Into<'_>,
    ) -> String {
        self.pause_point();

        // Every target supplies `std.console`'s ports, unless a module it
        // lists adapts one.
        if port.context == CONSOLE_CONTEXT && !self.gen.bindings.contains_key(port) {
            return self.builtin_port_call(port, name, arguments, ty);
        }

        let Some(adapter) = self.gen.bindings.get(port).cloned() else {
            return "0".to_string();
        };

        let parameters = self.gen.operation_parameters(port, name);

        let native = self.gen.takes_any_length(&adapter, port, name);

        // A call that proves the `Range`s the adapter could leave out, or
        // could check them itself, is renamed as a call to a function is
        // (see `program/proven_ranges.rs`).
        let provable = self.gen.operation_ranges(port, name);
        let knowable = self.gen.operation_known(port, name);
        let proven = self.proves_ranges(&provable, arguments, &parameters);
        let known = self.knows_kept(&knowable, (&provable, proven), arguments, &parameters, port);

        let passed = if native {
            self.pass_any_length(arguments, &parameters)
        } else {
            // The parameters have the port function's names, so the
            // message names the port function too.
            self.pass_all(arguments, &parameters, name)
        };

        let castable = self.gen.operation_constant_ranges(port, name);
        let passed = self.narrowed_constants(passed, &castable, arguments, &parameters);
        self.see_operation_ranges(port, name, arguments, &parameters);

        let function = c_name(&adapter);

        let renamed = match (known, proven) {
            (true, _) => KNOWN,
            (false, true) => PROVEN,
            (false, false) => {
                let names = self.gen.adapter_parameters(&adapter, name);
                self.may_check_ranges(&function, &provable, &names, &passed)
            }
        };

        let function = format!("{renamed}{function}");
        let result = self.gen.operation_result(port, name);
        let result = self.gen.keep_bound(&result, ty);

        let ranges_left = !provable.is_empty() && !proven;
        let checked_inside = !known && self.operation_checks(port, name, ranges_left);
        let operation = (adapter.clone(), name.to_string());

        if checked_inside {
            self.gen
                .checked_operations
                .borrow_mut()
                .push((operation.clone(), self.function.clone()));
        }

        // An adapter whose body only calls native C is written here, when
        // it leaves nothing to check: one C call fewer. A string literal
        // the call passes is handed to C as it's written, with no copy.
        // When another call leaves something to check, the function is
        // kept for it anyway, so this call calls it too: written here, the
        // `native` call would take each string apart and read each field at
        // every call, which costs more than the call does.
        let kept = self.gen.kept_operations.borrow().contains(&operation);
        let literals = self.literal_strings(&adapter, name, arguments, &parameters);
        let literal_names: Vec<String> = literals.iter().map(|(n, _)| n.clone()).collect();

        if let Some(body) = self
            .gen
            .inline_native(&adapter, name, &literal_names)
            .filter(|_| !checked_inside && (!kept || !literal_names.is_empty()))
        {
            let names = self.gen.adapter_parameter_names(&adapter, name);
            return self.may_wait(|writer| {
                let here = AdapterParameters {
                    names: &names,
                    types: &parameters,
                    literals: &literals,
                };
                writer.native_here(&adapter, body, here, passed, &result, into)
            });
        }

        if !self.gen.calls_native(&adapter, name) {
            return self.call_to(&function, passed, &result, into);
        }

        match native {
            true => self.may_wait(|writer| writer.call_to_fill(&function, passed, &result, into)),
            false => self.may_wait(|writer| writer.call_to(&function, passed, &result, into)),
        }
    }

    /// Whether the adapter function for `port`'s `operation` checks
    /// anything itself for a call: a constraint on a parameter other than
    /// a `Range` (of which `ranges_left` says whether the call leaves any
    /// to check), or one on the result.
    fn operation_checks(&self, port: &Resolved, operation: &str, ranges_left: bool) -> bool {
        let operations = self.gen.model.operations_of(port);

        let Some(expected) = operations.iter().find(|op| op.name == operation) else {
            return true;
        };

        let mut constraints =
            (expected.parameters.iter()).flat_map(|(_, _, constraints)| *constraints);

        let others = constraints
            .any(|constraint| self.gen.constant_range(&port.context, constraint).is_none());

        others || ranges_left || !expected.result_constraints.is_empty()
    }

    /// The string parameters of `adapter`'s `operation` this call passes a
    /// string literal C can take as it's written, and which the adapter only
    /// hands whole to C, by the adapter's names, each with its C literal.
    fn literal_strings(
        &self,
        adapter: &Resolved,
        operation: &str,
        arguments: &[Argument],
        parameters: &[(String, Type)],
    ) -> Vec<(String, String)> {
        let names = self.gen.adapter_parameter_names(adapter, operation);
        let port_names: Vec<String> = parameters.iter().map(|(n, _)| n.clone()).collect();
        let values = self.ordered(arguments, &port_names);

        (names.into_iter().zip(parameters).zip(values))
            .filter_map(|((name, (_, ty)), value)| {
                let ExprKind::String(text) = &value?.kind else {
                    return None;
                };

                let plain = text.len() <= LONGEST_C_STRING && !text.contains('\0');
                let whole = self.gen.passes_whole(adapter, operation, &name);

                (is_string(ty) && plain && whole).then(|| (name, c_string(text)))
            })
            .collect()
    }

    /// `body`, the `native` call adapter function `adapter` is made of,
    /// written where its port is called: each of its `parameters` stands
    /// for what the call passes it, and one passed a literal is given to C
    /// as it's written. A check of what C gives back names the adapter, as
    /// it does in the adapter's own function.
    fn native_here(
        &mut self,
        adapter: &Resolved,
        body: &Expr,
        parameters: AdapterParameters<'_>,
        passed: Vec<String>,
        result: &Type,
        into: Into<'_>,
    ) -> String {
        let ExprKind::Native(function, arguments) = &body.kind else {
            return "0".to_string();
        };

        self.push_scope();

        let mut literal_views = Vec::new();

        let AdapterParameters {
            names,
            types,
            literals,
        } = parameters;

        for ((name, (_, ty)), c) in names.iter().zip(types).zip(passed) {
            let literal = literals.iter().find(|(n, _)| n == name);

            let value = match self.gen.is_scalar(ty) || is_string(ty) || is_bytes(ty) {
                // A literal is only ever handed to C whole, as itself.
                true if literal.is_some() => c,
                // A string or `Bytes` worked out from more than a name is
                // kept in a view first, since the body may read it twice, as
                // `path.to_bytes()` and `path.length()`.
                true if (is_string(ty) || is_bytes(ty)) && !is_plain_read(&c) => {
                    let view_type = match is_string(ty) {
                        true => "croft_string_view",
                        false => "croft_bytes_view",
                    };
                    let view = self.raw_variable("v", view_type);
                    self.line(format!("{view} = {c};"));
                    self.views.insert(view.clone());
                    view
                }
                true => c,
                false => format!("(*{c})"),
            };

            if let Some((_, text)) = literal {
                literal_views.push(value.clone());
                self.c_strings.insert(value.clone(), text.clone());
            }

            self.bind(name, value, ty.clone());
        }

        let label = std::mem::replace(&mut self.label, adapter.name.clone());
        let c = self.native_into(&function.name, arguments, Some(result), into);
        self.label = label;
        self.pop_scope();

        for view in literal_views {
            self.c_strings.remove(&view);
        }

        c
    }

    /// A port function of `std.console`, which the runtime supplies on
    /// every target unless a listed module adapts it.
    fn builtin_port_call(
        &mut self,
        port: &Resolved,
        name: &str,
        arguments: &[Argument],
        ty: &Type,
    ) -> String {
        // What the port gives back is kept in the size its result's
        // `Length`s give, such as `std.console.TEXT_LENGTH` characters.
        let declared = self.gen.operation_result(port, name);
        let sized = self.gen.keep_bound(&declared, ty);

        match name {
            "read_line" => {
                let line = self.read_line(&sized);
                return self.typed(line, &sized);
            }
            "arguments" => {
                let all = self.all_arguments(&sized);
                return self.typed(all, &sized);
            }
            _ => {}
        }

        let parameters = self.gen.operation_parameters(port, name);
        let passed = self.pass_any_length(arguments, &parameters);
        let passed = self.check_builtin_arguments(port, name, arguments, &parameters, passed);

        match name {
            "print_error" => self.call_into("croft_console_print_error", passed, ty),
            "write" => self.call_into("croft_console_write", passed, ty),
            "write_bytes" => self.call_into("croft_console_write_bytes", passed, ty),
            "print" => self.call_into("croft_console_print", passed, ty),
            "environment_variable" => {
                let value = self.environment_get(passed, &sized);
                self.typed(value, &sized)
            }
            _ => self.call_into("croft_process_exit", passed, ty),
        }
    }

    /// Checks the arguments of an operation the runtime supplies against its
    /// parameters' constraints, as an adapter's operation does, when checks
    /// are on. Each number is kept in a temporary first, so it is worked out
    /// once. Gives back what to pass to the runtime. A call whose every
    /// argument with constraints is one `croft check` worked out and found
    /// keeps them, such as `exit(0)`, has nothing to check.
    fn check_builtin_arguments(
        &mut self,
        port: &Resolved,
        name: &str,
        arguments: &[Argument],
        parameters: &[(String, Type)],
        mut passed: Vec<String>,
    ) -> Vec<String> {
        let operations = self.gen.model.operations_of(port);

        let Some(operation) = operations.iter().find(|op| op.name == name) else {
            return passed;
        };

        if operation.parameters.iter().all(|(_, _, c)| c.is_empty()) {
            return passed;
        }

        let names: Vec<String> = parameters.iter().map(|(name, _)| name.clone()).collect();
        let values = self.ordered(arguments, &names);

        let known =
            (operation.parameters.iter().zip(&values)).all(|((_, _, constraints), value)| {
                constraints.is_empty()
                    || value.is_some_and(|value| {
                        (constraints.iter()).all(|used| {
                            (self.gen.model).known_to_keep(&self.context, value, port, used)
                        })
                    })
            });

        if known {
            return passed;
        }

        for ((_, ty), value) in parameters.iter().zip(passed.iter_mut()) {
            if !self.gen.is_scalar(ty) {
                continue;
            }

            let temp = self.temp(ty);
            self.line(format!("{temp} = {value};"));
            *value = temp;
        }

        let declared = (operation.parameters.iter()).zip(&operation.parameter_types);

        let checked: Vec<Checked> = (parameters.iter().zip(declared))
            .map(|((parameter, ty), ((_, _, constraints), written))| {
                (parameter.clone(), ty.clone(), *constraints, *written)
            })
            .collect();

        let place = CheckPlace {
            context: &port.context,
            label: name,
        };

        let function = c_name(port);

        if let Some(call) = self
            .gen
            .operation_check(&function, &place, &checked, &passed)
        {
            self.line(&call);
        }

        passed
    }

    /// `Console.read_line()`: the next line of input, or None at its end.
    fn read_line(&mut self, ty: &Type) -> String {
        let line = self.temp(ty);

        self.line(format!(
            "croft_console_read_line(&{line}.some, CROFT_OUT({line}.value));"
        ));

        line
    }

    /// `Environment.get(name)`, given the name as passed: the variable's
    /// value, or None when it isn't set.
    fn environment_get(&mut self, passed: Vec<String>, ty: &Type) -> String {
        let name = passed.first().cloned().unwrap_or_default();
        let value = self.temp(ty);

        self.line(format!(
            "croft_environment_get({name}, &{value}.some, CROFT_OUT({value}.value));"
        ));

        value
    }

    /// The port `expr` calls `std.console`'s `arguments` on, when the
    /// runtime supplies it, with no module adapting it.
    pub(super) fn builtin_arguments(&self, expr: &Expr) -> Option<Resolved> {
        let ExprKind::Call(callee, arguments) = &expr.kind else {
            return None;
        };

        let ExprKind::Field(inner, method) = &callee.kind else {
            return None;
        };

        if !arguments.is_empty() || method.name != "arguments" {
            return None;
        }

        if self.gen.facts.meaning(expr.id) != Some(&Meaning::Method) {
            return None;
        }

        match self.type_of(inner, None) {
            Type::Port(port)
                if port.context == CONSOLE_CONTEXT && !self.gen.bindings.contains_key(&port) =>
            {
                Some(port)
            }
            _ => None,
        }
    }

    /// `arguments().length()` or `arguments().is_empty()`, read from the
    /// runtime's count without making the list. More arguments than the
    /// list holds still stop the program, as making it would.
    pub(super) fn argument_count(&mut self, port: &Resolved, field: &str) -> String {
        self.pause_point();

        let sized = self.gen.operation_result(port, "arguments");
        let capacity = self.gen.capacity(&sized);

        self.line(format!(
            "CROFT_CHECK(croft_argument_count() <= {capacity}, \"there are more arguments than a list can hold\");"
        ));

        match field {
            "length" => "((croft_int) croft_argument_count())".to_string(),
            _ => "(croft_argument_count() == 0)".to_string(),
        }
    }

    /// `Arguments.all()`: the program's command-line arguments. With checks
    /// on, more of them than the list holds stops the program.
    fn all_arguments(&mut self, ty: &Type) -> String {
        let list = self.temp(ty);
        let index = self.index_variable();

        self.line(format!("{list}.length = 0;"));

        let capacity = self.gen.capacity(ty);

        self.line(format!(
            "CROFT_CHECK(croft_argument_count() <= {capacity}, \"there are more arguments than a list can hold\");"
        ));

        self.open(format!(
            "for ({index} = 0; {index} < croft_argument_count(); {index}++)"
        ));

        self.line(format!(
            "croft_argument({index}, CROFT_OUT({list}.items[{list}.length]));"
        ));

        self.line(format!("{list}.length++;"));
        self.close();
        self.clear_unused(&list, ty);

        list
    }

    /// Calls the lambda argument with `item`, giving a value of type `result`.
    pub fn lambda(
        &mut self,
        arguments: &[Argument],
        item: String,
        item_type: &Type,
        result: &Type,
    ) -> String {
        self.in_lambda(arguments, item, item_type, |writer, body| {
            writer.value(body, result)
        })
        .unwrap_or_else(|| "0".to_string())
    }

    /// Calls the lambda argument with `item`, as `lambda` does, giving its
    /// value and the type it's kept in: `result`, or a string or `Bytes`
    /// with room for a longer value the lambda is known to give.
    pub fn lambda_with_room(
        &mut self,
        arguments: &[Argument],
        item: String,
        item_type: &Type,
        result: &Type,
    ) -> (String, Type) {
        self.in_lambda(arguments, item, item_type, |writer, body| {
            writer.value_with_room(body, result)
        })
        .unwrap_or_else(|| ("0".to_string(), result.clone()))
    }

    /// Writes the body of the lambda argument with its parameter naming
    /// `item`, of `item_type`, through `write`; nothing when the first
    /// argument isn't a lambda.
    pub(super) fn in_lambda<T>(
        &mut self,
        arguments: &[Argument],
        item: String,
        item_type: &Type,
        write: impl FnOnce(&mut Self, &Expr) -> T,
    ) -> Option<T> {
        let Some(ExprKind::Lambda(parameters, body)) = arguments.first().map(|a| &a.value.kind)
        else {
            return None;
        };

        self.push_scope();

        if let Some(parameter) = parameters.first() {
            self.bind(&parameter.name, item, item_type.clone());
        }

        let value = write(self, body);

        self.pop_scope();

        Some(value)
    }
}

/// `c` cast to the C type `ty`, in brackets unless it's a name, a place or
/// already in brackets, so the cast takes the whole of it.
pub(super) fn cast(ty: &str, c: &str) -> String {
    if is_atom(c) {
        format!("({ty}) {c}")
    } else {
        format!("({ty}) ({c})")
    }
}

/// The parameters of an adapter's `native` call written where its port is
/// called: their C `names`, their `types` as the port gives them, and the
/// string parameters the call passes a literal, each with its C literal.
struct AdapterParameters<'p> {
    names: &'p [String],
    types: &'p [(String, Type)],
    literals: &'p [(String, String)],
}
