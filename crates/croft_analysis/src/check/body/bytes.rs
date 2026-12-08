//! `Bytes`: literals written as a list of numbers, and its methods.

use croft_syntax::ast::{Argument, Expr};
use croft_syntax::Span;

use super::BodyChecker;
use crate::check::known::Known;
use crate::types::Type;

/// What a byte holds, and the message for a known number outside it.
const BYTE: (i128, &str) = (255, "a byte is from 0 to 255");

/// What two bytes hold, for `add_u16` and `add_u16_be`.
const TWO_BYTES: (i128, &str) = (65535, "a number in two bytes is from 0 to 65535");

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// `[0x44, 0x4E]` where `Bytes` is expected: each item a number from 0 to
    /// 255, which is an error here when it's known.
    pub(super) fn bytes_literal(&mut self, items: &[Expr]) -> Type {
        for item in items {
            self.expect(item, &Type::Int);
            self.check_known_in(item, BYTE);
        }

        Type::Bytes
    }

    /// Reports `value` when it's known and isn't from 0 to `most`, which C
    /// would cut down to its low bits. A value that's only known while the
    /// program runs is checked then, with the same message.
    fn check_known_in(&mut self, value: &Expr, (most, message): (i128, &str)) {
        let Some(Known::Number { units, places: 0 }) = self.known_local_value(value) else {
            return;
        };

        if (0..=most).contains(&units) {
            return;
        }

        let written = value.text();

        let found = match written == units.to_string() {
            true => units.to_string(),
            false => format!("`{written}`, which is {units}"),
        };

        self.error(format!("{message}, found {found}"), value.span);
    }

    /// `get` gives the byte at a position, `set` a copy with it changed,
    /// `add` a copy with one more byte on the end, and `slice` the bytes
    /// from one position up to another. `get_u16` and `add_u16` read and
    /// write a number from 0 to 65535 in two bytes, the low byte first, as
    /// the Z80 and 6502 keep them; `get_u16_be` and `add_u16_be` put the
    /// high byte first, as the 68000 does. `to_text` is imported from
    /// `Std.Text`; `to_hex`, `to_base64`, `crc16` and `crc32` from
    /// `Std.Encoding`.
    pub(super) fn bytes_method(
        &mut self,
        name: &str,
        arguments: &[Argument],
        span: Span,
    ) -> Option<Type> {
        let int = Type::Int;
        let given = |index: usize| arguments.get(index).map(|argument| &argument.value);

        let known = match name {
            "add" => given(0).map(|value| (value, BYTE)),
            "set" => given(1).map(|value| (value, BYTE)),
            "add_u16" | "add_u16_be" => given(0).map(|value| (value, TWO_BYTES)),
            _ => None,
        };

        let result = match name {
            "get" => self.fixed(name, arguments, &[int], Type::option(Type::Int), span),
            "add" | "add_u16" | "add_u16_be" => {
                self.fixed(name, arguments, &[int], Type::Bytes, span)
            }
            "get_u16" | "get_u16_be" => {
                self.fixed(name, arguments, &[int], Type::option(Type::Int), span)
            }
            "set" => self.fixed(name, arguments, &[int.clone(), int], Type::Bytes, span),
            "slice" => self.fixed(name, arguments, &[int.clone(), int], Type::Bytes, span),
            "to_text" | "to_hex" | "to_base64" => {
                self.fixed(name, arguments, &[], Type::String, span)
            }
            "crc16" | "crc32" => self.fixed(name, arguments, &[], Type::Int, span),
            _ => None,
        };

        if let Some((value, range)) = known {
            self.check_known_in(value, range);
        }

        result
    }
}
