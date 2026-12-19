//! Method calls: port operations through the target's adapter, repository
//! operations, and the built-in methods of every other type.

use croft_analysis::builtin_members::zero_argument_method;
use croft_analysis::standard::CONSOLE_CONTEXT;
use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::{Argument, Expr, ExprKind};

use super::range::{is_atom, Span};
use super::{Into, Writer};
use crate::names::c_member_name;
use crate::program::constraints::{CheckPlace, Checked};
use crate::program::proven_ranges::{KNOWN, PROVEN};

/// The most characters a whole number takes as text: `-2147483648`.
const INT_DIGITS: i64 = 11;

/// The highest whole number an `unsigned int` holds on every machine.
const U16_HIGH: i64 = 65535;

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
            Type::Repository(repository) => {
                let parameters = self.gen.operation_parameters(repository, name);
                let label = format!("{}.{name}", repository.name);
                let passed = self.pass_all(arguments, &parameters, &label);
                let function = c_member_name(repository, name);
                self.call_to(&function, passed, ty, into)
            }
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
            // field's `Map<String where Length(0, 64), String>`.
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
    /// which an 8-bit machine works out far faster than a 32-bit `long`.
    fn ranged_number_text(&mut self, number: &Expr, span: Span) -> (String, Type) {
        let longest = span.low.to_string().len().max(span.high.to_string().len());
        let digits = self.gen.text_type(longest as i64);

        let value = self.value(number, &Type::Int);
        let temp = self.temp(&digits);

        let call = if span.is_natural() && span.high <= U16_HIGH {
            format!("croft_u16_to_string({}", cast("unsigned int", &value))
        } else if span.fits_int() {
            format!("croft_i16_to_string({}", cast("int", &value))
        } else {
            format!("croft_int_to_string({value}")
        };

        self.line(format!("{call}, CROFT_OUT({temp}));"));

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

        // Every target supplies `Std.Console`'s ports, so no adapter is bound.
        if port.context == CONSOLE_CONTEXT {
            return self.builtin_port_call(port, name, arguments, ty);
        }

        let Some(adapter) = self.gen.bindings.get(port).cloned() else {
            return "0".to_string();
        };

        let parameters = self.gen.operation_parameters(port, name);

        let native = self.gen.is_native_operation(&adapter, name);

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
            // The parameters have the port's names, so the message names
            // the port's operation too.
            let label = format!("{}.{name}", port.name);
            self.pass_all(arguments, &parameters, &label)
        };

        let function = c_member_name(&adapter, name);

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

        if !native {
            return self.call_to(&function, passed, &result, into);
        }

        self.may_wait(|writer| writer.call_to_fill(&function, passed, &result, into))
    }

    /// An operation of `Console`, `Arguments`, `Environment` or `Process`,
    /// which the runtime supplies on every target.
    fn builtin_port_call(
        &mut self,
        port: &Resolved,
        name: &str,
        arguments: &[Argument],
        ty: &Type,
    ) -> String {
        match (port.name.as_str(), name) {
            ("Console", "read_line") => return self.read_line(ty),
            ("Arguments", _) => return self.all_arguments(ty),
            _ => {}
        }

        let parameters = self.gen.operation_parameters(port, name);
        let passed = self.pass_any_length(arguments, &parameters);
        let passed = self.check_builtin_arguments(port, name, &parameters, passed);

        match (port.name.as_str(), name) {
            ("Console", "print_error") => self.call_into("croft_console_print_error", passed, ty),
            ("Console", "write") => self.call_into("croft_console_write", passed, ty),
            ("Console", "write_bytes") => self.call_into("croft_console_write_bytes", passed, ty),
            ("Console", _) => self.call_into("croft_console_print", passed, ty),
            ("Environment", _) => self.environment_get(passed, ty),
            _ => self.call_into("croft_process_exit", passed, ty),
        }
    }

    /// Checks the arguments of an operation the runtime supplies against its
    /// parameters' constraints, as an adapter's operation does, when checks
    /// are on. Each number is kept in a temporary first, so it is worked out
    /// once. Gives back what to pass to the runtime.
    fn check_builtin_arguments(
        &mut self,
        port: &Resolved,
        name: &str,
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

        let label = format!("{}.{name}", port.name);

        let place = CheckPlace {
            context: &port.context,
            aggregate: None,
            label: &label,
        };

        let function = c_member_name(port, name);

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
fn cast(ty: &str, c: &str) -> String {
    if is_atom(c) {
        format!("({ty}) {c}")
    } else {
        format!("({ty}) ({c})")
    }
}
