//! Built-in functions: the numbers of `std.numbers`, `from_code` and
//! `from_hex` of `std.text`, the decoders of `std.encoding`, `Some`, `Ok`,
//! `Err`, `debug`, `debug_stop`, `Range` and `Length`.

use croft_analysis::Type;
use croft_syntax::ast::{Argument, ExprKind};

use super::range::WHOLE_LOW;
use super::{Into, Writer};
use crate::types::bounds::{is_string, unbounded};

impl<'g, 'a> Writer<'g, 'a> {
    /// A call to a built-in function such as `max` or `Some`.
    pub fn builtin(
        &mut self,
        name: &str,
        arguments: &[Argument],
        ty: &Type,
        into: Into<'_>,
    ) -> String {
        let value = |writer: &mut Self, index: usize, want: &Type| match arguments.get(index) {
            Some(argument) => writer.value(&argument.value, want),
            None => "0".to_string(),
        };

        match name {
            "max" | "min" | "abs" => {
                let first = value(self, 0, ty);

                // Only the lowest whole number has no answer, needing 33 bits.
                if name == "abs" {
                    return match arguments.first().and_then(|a| self.range_of(&a.value)) {
                        Some(range) if range.low > WHOLE_LOW => format!("CROFT_ABS({first})"),
                        _ => format!("croft_int_abs({first})"),
                    };
                }

                let second = value(self, 1, ty);

                format!("CROFT_{}({first}, {second})", name.to_uppercase())
            }
            "clamp" => {
                let number = value(self, 0, ty);
                let low = value(self, 1, ty);
                let high = value(self, 2, ty);

                if *ty == Type::Int {
                    if let Some(clamped) = self.narrow_clamp(arguments, [&number, &low, &high]) {
                        return clamped;
                    }
                }

                let kind = if *ty == Type::Float { "float" } else { "int" };

                format!("croft_{kind}_clamp({number}, {low}, {high})")
            }
            "sign" => {
                let given = arguments
                    .first()
                    .map_or(Type::Int, |a| self.type_of(&a.value, None));

                format!("CROFT_SIGN({})", value(self, 0, &given))
            }
            "pow" => {
                let base = value(self, 0, &Type::Int);
                let exponent = value(self, 1, &Type::Int);

                format!("croft_int_pow({base}, {exponent})")
            }
            "sqrt" => format!("croft_float_sqrt({})", value(self, 0, &Type::Float)),
            "checked_add" | "checked_subtract" | "checked_multiply" => {
                let a = value(self, 0, &Type::Int);
                let b = value(self, 1, &Type::Int);
                let temp = self.place_for(ty, into);

                self.line(format!(
                    "{temp}.some = croft_int_{name}({a}, {b}, &{temp}.value);"
                ));

                temp
            }
            "from_code" => {
                let code = value(self, 0, &Type::Int);
                let temp = self.temp(&self.gen.text_type(1));

                self.line(format!(
                    "croft_string_from_code({code}, CROFT_OUT({temp}));"
                ));

                temp
            }
            "from_hex" if *ty == Type::option(Type::Int) => {
                let text = match arguments.first() {
                    Some(argument) => self.view(&argument.value),
                    None => "croft_string_view_from(\"\", 0)".to_string(),
                };

                let temp = self.place_for(ty, into);

                self.line(format!(
                    "{temp}.some = croft_string_from_hex({text}, &{temp}.value);"
                ));

                temp
            }
            "from_hex" | "from_base64" => {
                let Some(argument) = arguments.first() else {
                    return "0".to_string();
                };

                let (text, bounded) = self.bounded_view(&argument.value);
                let length = self.gen.bound(&bounded);

                // One byte for each two digits, or three for each four characters.
                let most = match name {
                    "from_hex" => length / 2,
                    _ => length / 4 * 3,
                };

                let made = Type::option(self.gen.bytes_type(most));
                let temp = self.place_for(&made, into);

                self.line(format!(
                    "{temp}.some = croft_bytes_{name}({text}, CROFT_BYTES_OUT({temp}.value));"
                ));

                temp
            }
            "Some" | "Ok" | "Err" => {
                let (flag, field, on, inner) = match ty {
                    Type::Option(item) => ("some", "value", "1", (**item).clone()),
                    Type::Result(item, _) if name == "Ok" => ("ok", "value", "1", (**item).clone()),
                    Type::Result(_, error) => ("ok", "error", "0", (**error).clone()),
                    _ => return "0".to_string(),
                };

                let Some(argument) = arguments.first() else {
                    return "0".to_string();
                };

                // `Err(e)` holds no value, so it's made straight in a result
                // of any size that holds the same error.
                let failing = into.map(|(_, wanted)| wanted).filter(|wanted| {
                    name == "Err"
                        && matches!(wanted, Type::Result(_, error) if unbounded(error) == unbounded(&inner))
                });

                // With no strings to bound, the value is made straight in place.
                // `Some(x)` of a value it writes all of writes both of an
                // option's fields, so it isn't cleared first. `Ok` and `Err`
                // leave the other of a result's value and error unwritten,
                // so a result still is.
                if unbounded(&inner) == self.gen.narrowest(&unbounded(&inner)) {
                    let made = failing.cloned().unwrap_or_else(|| ty.clone());
                    let temp = match name == "Some" && self.gen.is_written_whole(&inner) {
                        true => self.place_to_fill(&made, into),
                        false => self.place_for(&made, into),
                    };
                    self.line(format!("{temp}.{flag} = {on};"));
                    self.value_into(&format!("{temp}.{field}"), &argument.value, &inner);
                    return temp;
                }

                // `Some(x)` and `Ok(x)` keep the bounds of `x`. `Err(e)` holds
                // no value, so its value takes the least room.
                let (c, given) = match &argument.value.kind {
                    ExprKind::String(text) if is_string(&inner) => {
                        (None, self.gen.exact_text_type(text.len() as i64))
                    }
                    _ => {
                        let (c, bounded) = self.eval(&argument.value, Some(&inner));
                        let given = self.gen.keep_bound(&bounded, &inner);
                        (Some(self.convert(c, &bounded, &given)), given)
                    }
                };

                let made = match ty {
                    Type::Option(_) => Type::option(given.clone()),
                    Type::Result(_, error) if name == "Ok" => {
                        Type::result(given.clone(), (**error).clone())
                    }
                    Type::Result(value, _) => match failing {
                        Some(Type::Result(wanted, error))
                            if self.gen.c_type(error) == self.gen.c_type(&given) =>
                        {
                            Type::result((**wanted).clone(), given.clone())
                        }
                        _ => Type::result(self.gen.narrowest(value), given.clone()),
                    },
                    _ => ty.clone(),
                };

                let temp = self.place_for(&made, into);
                self.line(format!("{temp}.{flag} = {on};"));
                let place = format!("{temp}.{field}");

                match c {
                    Some(c) => self.copy_into(&place, &c, &given, &given),
                    None => self.assign(&place, &argument.value, &given),
                }

                temp
            }
            "debug" | "debug_stop" => self.debug(name, arguments, ty),
            "Range" => {
                // A `Float` takes `Float` bounds; anything else is an `Int`.
                let given = arguments
                    .first()
                    .map_or(Type::Int, |a| self.type_of(&a.value, None));

                let bound = if given == Type::Float {
                    Type::Float
                } else {
                    Type::Int
                };

                let number = value(self, 0, &bound);
                let low = value(self, 1, &bound);
                let high = value(self, 2, &bound);

                format!("({number} >= {low} && {number} <= {high})")
            }
            "Length" => {
                let items_type = arguments
                    .first()
                    .map_or(Type::Unknown, |a| self.type_of(&a.value, None));

                let items = value(self, 0, &items_type);
                let low = value(self, 1, &Type::Int);

                let high = if arguments.len() > 2 {
                    value(self, 2, &Type::Int)
                } else {
                    low.clone()
                };

                format!(
                    "((croft_int) {items}.length >= {low} && (croft_int) {items}.length <= {high})"
                )
            }
            _ => "0".to_string(),
        }
    }

    /// `debug(value)`: writes where it is, the expression and its value to
    /// the error output, and gives the value back. `debug_stop` then stops
    /// the program.
    fn debug(&mut self, name: &str, arguments: &[Argument], ty: &Type) -> String {
        let Some(argument) = arguments.first() else {
            return "0".to_string();
        };

        let (c, bounded) = self.eval(&argument.value, Some(ty));

        // Anything but a number is written from where it's kept.
        let place =
            if self.gen.is_scalar(&bounded) || matches!(bounded, Type::Borrowed(_)) || is_place(&c)
            {
                c
            } else {
                let temp = self.temp(&bounded);
                self.copy_into(&temp, &c, &bounded, &bounded);
                temp
            };

        let span = argument.value.span;
        let at = crate::names::source_place(self.gen.program, span);
        let line = at.rsplit_once(':').map_or(at.as_str(), |(line, _)| line);
        let header = format!("{line}: {} = ", argument.value.text());

        self.line(format!("croft_debug_start({});", self.gen.c_text(&header)));

        for line in self.gen.debug_write(&place, &bounded, "&croft_debug_state") {
            self.line(line);
        }

        self.line("croft_debug_end();");

        if name == "debug_stop" {
            self.line("croft_debug_stop();");
        }

        place
    }

    /// `clamp(number, low, high)` worked out in a C `int`, when all three
    /// have ranges that fit one and the low's can't be above the high's,
    /// so there's nothing to check. Each that isn't a place or a number
    /// written out is worked out once first, in order, since `CROFT_CLAMP`
    /// reads them more than once. On an 8-bit machine that's far quicker
    /// than `croft_int_clamp`'s three 32-bit numbers. `None` when the
    /// runtime function is needed.
    fn narrow_clamp(&mut self, arguments: &[Argument], c: [&String; 3]) -> Option<String> {
        let mut ranges = Vec::new();

        for argument in arguments.iter().take(3) {
            ranges.push(
                self.range_of(&argument.value)
                    .filter(|span| span.fits_int())?,
            );
        }

        let [_, low, high] = ranges[..] else {
            return None;
        };

        if low.high > high.low {
            return None;
        }

        let kept: Vec<String> = (c.into_iter())
            .map(|c| {
                if is_place(c) || c.parse::<i64>().is_ok() {
                    return c.clone();
                }

                let held = self.raw_variable("clamped", "int");
                self.line(format!("{held} = {c};"));
                held
            })
            .collect();

        Some(format!(
            "CROFT_CLAMP({}, {}, {})",
            kept[0], kept[1], kept[2]
        ))
    }
}

/// Whether `c` names somewhere a value is kept, such as `v_dose`,
/// `(*rooms).items[2]` or `t3.value`, so its address can be taken.
pub(super) fn is_place(c: &str) -> bool {
    let rest = match c.strip_prefix("(*") {
        Some(inner) => match inner.split_once(')') {
            Some((name, rest)) if is_name(name) => rest,
            _ => return false,
        },
        None => {
            let end = c.find(['.', '-', '[']).unwrap_or(c.len());

            if !is_name(&c[..end]) {
                return false;
            }

            &c[end..]
        }
    };

    let mut rest = rest;

    while !rest.is_empty() {
        let after = if let Some(field) = rest.strip_prefix('.') {
            field
        } else if let Some(field) = rest.strip_prefix("->") {
            field
        } else if let Some(index) = rest.strip_prefix('[') {
            let Some((inside, after)) = index.split_once(']') else {
                return false;
            };

            if !inside
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return false;
            }

            rest = after;
            continue;
        } else {
            return false;
        };

        let end = after.find(['.', '-', '[']).unwrap_or(after.len());

        if !is_name(&after[..end]) {
            return false;
        }

        rest = &after[end..];
    }

    true
}

/// Whether `text` is a C name.
fn is_name(text: &str) -> bool {
    let mut chars = text.chars();

    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
