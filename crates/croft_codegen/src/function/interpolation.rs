//! Strings with values put in them: `"Hello, {name}"`. Each part is read
//! as a view, numbers through `to_string` or as their format codes say,
//! and all of them are added in turn to one string with room for the
//! longest each can be, as `+` sizes joined text.
//!
//! On a target whose `optimise` is `"speed"`, when that string has room for
//! every part at its longest, nothing added can be cut off, so the parts
//! that can be are added onto its end with no check: literal text through
//! `croft_string_add`, and the digits of a whole number whose `Range` fits
//! 16 bits through `croft_u16_append` or `croft_i16_append`.
//! On an 8-bit machine that's several times quicker than making each part
//! a string of its own and adding it through `croft_string_append`, but
//! the runtime grows by more than the program saves, so on the Z80 most
//! programs get bigger. Any other target makes each part a string or a
//! view and appends it.

use croft_analysis::Type;
use croft_syntax::ast::{Expr, InterpolatedPart};

use super::block::is_plain_read;
use super::method::cast;
use super::range::Span;
use super::Writer;
use crate::types::bounds::is_string;

/// One part of a string with values put in it, worked out but not yet
/// added to the string.
enum Piece {
    /// Literal text, as C that points at its characters, and how many
    /// there are.
    Text(String, usize),
    /// A whole number whose `Range` fits 16 bits, as C cast to the type
    /// the runtime function that adds its digits takes, that function,
    /// and the most characters it can add.
    Digits(String, &'static str, i64),
    /// Any other part, as a view, and the most characters it can hold.
    View(String, i64),
}

impl Piece {
    /// The most characters this part can add.
    fn longest(&self) -> i64 {
        match self {
            Piece::Text(_, length) => *length as i64,
            Piece::Digits(_, _, longest) | Piece::View(_, longest) => *longest,
        }
    }
}

impl<'g, 'a> Writer<'g, 'a> {
    /// The string `parts` make, in a temporary of its own.
    pub(super) fn interpolation(&mut self, parts: &[InterpolatedPart]) -> String {
        let pieces: Vec<Piece> = (parts.iter())
            .map(|part| self.interpolated_piece(part))
            .collect();

        let length = pieces.iter().map(Piece::longest).sum();
        let joined = self.gen.joined_text_type(length);
        let temp = self.temp(&joined);

        if !self.gen.for_speed || length > self.gen.bound(&joined) {
            self.append_each(&temp, pieces);
            return temp;
        }

        self.write_each(&temp, pieces);

        temp
    }

    /// Adds every piece to `temp` through `croft_string_append`, which
    /// leaves off what doesn't fit.
    fn append_each(&mut self, temp: &str, pieces: Vec<Piece>) {
        self.line(format!("{temp}.length = 0;"));

        for piece in pieces {
            let view = match piece {
                Piece::Text(text, length) => format!("croft_string_view_from({text}, {length})"),
                Piece::Digits(value, function, longest) => {
                    let digits = self.gen.text_type(longest);
                    let held = self.temp(&digits);
                    self.line(format!("{held}.length = 0;"));
                    self.line(format!("{function}({value}, CROFT_END({held}));"));
                    format!("CROFT_VIEW({held})")
                }
                Piece::View(view, _) => view,
            };

            self.line(format!("croft_string_append({view}, CROFT_OUT({temp}));"));
        }
    }

    /// Writes every piece into `temp`, which has room for them all, so
    /// literal text and digits are added with no check.
    fn write_each(&mut self, temp: &str, pieces: Vec<Piece>) {
        self.line(format!("{temp}.length = 0;"));

        for piece in pieces {
            match piece {
                Piece::Text(_, 0) => {}
                Piece::Text(text, length) => self.line(format!(
                    "croft_string_add({text}, {length}, CROFT_END({temp}));"
                )),
                Piece::Digits(value, function, _) => {
                    self.line(format!("{function}({value}, CROFT_END({temp}));"))
                }
                Piece::View(view, _) => {
                    self.line(format!("croft_string_append({view}, CROFT_OUT({temp}));"))
                }
            }
        }
    }

    /// One part of a string with values put in it.
    fn interpolated_piece(&mut self, part: &InterpolatedPart) -> Piece {
        let value = match part {
            InterpolatedPart::Text(text) => {
                return Piece::Text(self.gen.c_text(text), text.len());
            }
            InterpolatedPart::Value(value, Some(codes)) => {
                let (text, longest) = self.formatted(value, &codes.text);
                return Piece::View(self.view_of(&text), longest);
            }
            InterpolatedPart::Value(value, None) => value,
        };

        let ty = self.type_of(value, None);

        if is_string(&ty) {
            let (view, bounded) = self.bounded_view(value);
            return Piece::View(view, self.gen.bound(&bounded));
        }

        if self.gen.for_speed {
            if let Some(piece) = self.interpolated_digits(value, &ty) {
                return piece;
            }
        }

        let (text, digits) = self.number_text(value, &ty);
        Piece::View(self.view_of(&text), self.gen.bound(&digits))
    }

    /// A whole number whose `Range` fits 16 bits, worked out now, in the
    /// order the parts are written. A plain read or a number written out
    /// has its digits added to the string later. Any other has its digits
    /// added to a string of its own straight away, with the number worked
    /// out inside the call, so nothing it works out runs out of turn: zsdcc
    /// stops with "Unbalanced stack" on some of them kept in a temporary,
    /// such as the length of a string a call gives back.
    fn interpolated_digits(&mut self, value: &Expr, ty: &Type) -> Option<Piece> {
        if *ty != Type::Int {
            return None;
        }

        let span = self.range_of(value)?;
        let (function, ty, longest) = digits_function(span)?;
        let digits = self.gen.text_type(longest);

        // A string of the most digits it can take has to have room for
        // them all, since nothing checks them as they're added.
        if self.gen.bound(&digits) < longest {
            return None;
        }

        let c = self.value(value, &Type::Int);

        if is_plain_read(&c) || is_number(&c) {
            return Some(Piece::Digits(cast(ty, &c), function, longest));
        }

        let held = self.temp(&digits);
        self.line(format!("{held}.length = 0;"));
        self.line(format!("{function}({}, CROFT_END({held}));", cast(ty, &c)));

        Some(Piece::View(format!("CROFT_VIEW({held})"), longest))
    }
}

/// The runtime function that adds the digits of a whole number always
/// inside `span` to the end of a string, the C type it takes the number
/// as, and the most characters it can add, when `span` fits 16 bits:
/// an `unsigned int` up to 65535, or an `int` from -32767 to 32767, which
/// an 8-bit machine works out far faster than a 32-bit `long`.
pub(super) fn digits_function(span: Span) -> Option<(&'static str, &'static str, i64)> {
    let longest = span.low.to_string().len().max(span.high.to_string().len()) as i64;

    if span.is_natural() && span.high <= U16_HIGH {
        return Some(("croft_u16_append", "unsigned int", longest));
    }

    if span.fits_int() {
        return Some(("croft_i16_append", "int", longest));
    }

    None
}

/// The highest whole number an `unsigned int` holds on every machine.
pub(super) const U16_HIGH: i64 = 65535;

/// Whether `c` is a whole number written out, such as `42` or `-7L`.
fn is_number(c: &str) -> bool {
    let digits = c.trim_start_matches('-').trim_end_matches('L');
    !digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_digit())
}
