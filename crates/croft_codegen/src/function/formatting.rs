//! Values written as their format codes say, in a string's braces as in
//! `"{energy:.9}"`, or by `format` as in `energy.format(".9")`. The number's
//! digits come first, through `to_string` or, for places or another base,
//! the runtime's own; then `croft_format_pad` pads them, adds a `+` or cuts
//! a string short. The result has room for the most characters the codes
//! can give, worked out from the codes and the value's type, so formatting
//! never runs out of room.

use croft_analysis::formatting::{read_format, Align, Base, Format};
use croft_analysis::Type;
use croft_syntax::ast::Expr;

use super::Writer;
use crate::types::bounds::{is_string, unbounded};

/// The most characters a whole number takes in binary, with its sign:
/// `-10000000000000000000000000000000`.
const BINARY_DIGITS: i64 = 33;

/// The most characters a whole number takes in hexadecimal, with its sign:
/// `-80000000`.
const HEX_DIGITS: i64 = 9;

/// The most characters a `Float` takes before its point, with its sign:
/// the largest `double` has 309 digits there. C's `%.Nf` writes them all.
const FLOAT_WHOLE_DIGITS: i64 = 310;

impl<'g, 'a> Writer<'g, 'a> {
    /// `value` written as the format codes `codes` say, in a temporary of
    /// its own, and the most characters it can hold. `croft check` has
    /// checked the codes against the value's type already.
    pub(super) fn formatted(&mut self, value: &Expr, codes: &str) -> (String, i64) {
        let ty = unbounded(&self.type_of(value, None));
        let format =
            read_format(codes, &ty).expect("`croft check` reports format codes that don't read");

        if is_string(&ty) {
            let (view, bounded) = self.bounded_view(value);
            let longest = self.gen.bound(&bounded);
            let cut = format
                .places
                .map_or(longest, |places| longest.min(i64::from(places)));

            return self.padded(&view, &format, (cut, cut), true);
        }

        let (digits, longest) = self.digits(value, &ty, &format);

        if !format.pads() {
            return (digits, longest);
        }

        let view = self.view_of(&digits);
        let signed = self.signed_length(value, &ty, &format, longest);
        self.padded(&view, &format, (longest, signed), false)
    }

    /// The most characters `value`'s digits, `longest` at most, take with
    /// the sign `format` gives them. A `+` takes the place of a `-`, which
    /// `longest` has room for unless the value is a whole number known
    /// never to be negative, or never as long as its highest.
    fn signed_length(&mut self, value: &Expr, ty: &Type, format: &Format, longest: i64) -> i64 {
        let digits_only = format.base == Base::Decimal && format.places.is_none();

        if !format.plus() || *ty != Type::Int || !digits_only {
            return longest;
        }

        match self.range_of(value) {
            Some(span) if span.high >= 0 => longest.max(span.high.to_string().len() as i64 + 1),
            _ => longest,
        }
    }

    /// The number `value`, of type `ty`, in the digits `format` asks for,
    /// before any padding: in a temporary of its own, with the most
    /// characters it can hold.
    fn digits(&mut self, value: &Expr, ty: &Type, format: &Format) -> (String, i64) {
        let written = match (ty, format.base, format.places) {
            (Type::Int, Base::Hex, _) => Some(("16, 0", HEX_DIGITS)),
            (Type::Int, Base::UpperHex, _) => Some(("16, 1", HEX_DIGITS)),
            (Type::Int, Base::Binary, _) => Some(("2, 0", BINARY_DIGITS)),
            _ => None,
        };

        if let Some((base, longest)) = written {
            let number = self.value(value, &Type::Int);
            let temp = self.temp(&self.gen.joined_text_type(longest));

            self.line(format!(
                "croft_int_to_digits({number}, {base}, CROFT_OUT({temp}));"
            ));

            return (temp, longest);
        }

        if let (Type::Float, Some(places)) = (ty, format.places) {
            let longest = FLOAT_WHOLE_DIGITS + places_length(places);
            let number = self.value(value, &Type::Float);
            let temp = self.temp(&self.gen.joined_text_type(longest));

            self.line(format!(
                "croft_float_to_fixed({number}, {places}, CROFT_OUT({temp}));"
            ));

            return (temp, longest);
        }

        let (text, digits) = self.number_text(value, ty);
        let longest = self.gen.bound(&digits);

        (text, longest)
    }

    /// The text `view` cut to its first `cut` characters, then padded as
    /// `format` asks, in a temporary of its own, with the most characters
    /// that can hold. `signed` is the most the text takes with its sign.
    /// `text` is whether it's a string, which goes at the start of its
    /// width unless the codes say, rather than a number, which goes at the
    /// end.
    fn padded(
        &mut self,
        view: &str,
        format: &Format,
        (cut, signed): (i64, i64),
        text: bool,
    ) -> (String, i64) {
        let longest = format.longest(signed);
        let temp = self.temp(&self.gen.joined_text_type(longest));

        let (fill, align) = match (format.zeros, format.align) {
            (true, _) => (b'0', '='),
            (false, Some(Align::Left)) => (format.fill, '<'),
            (false, Some(Align::Right)) => (format.fill, '>'),
            (false, Some(Align::Centre)) => (format.fill, '^'),
            (false, None) if text => (format.fill, '<'),
            (false, None) => (format.fill, '>'),
        };

        self.line(format!(
            "croft_format_pad({view}, {cut}, {}, {fill}, '{align}', {}, CROFT_OUT({temp}));",
            u8::from(format.plus()),
            format.width,
        ));

        (temp, longest)
    }
}

/// The characters `places` digits after a point take, the point included.
fn places_length(places: u32) -> i64 {
    match places {
        0 => 0,
        places => 1 + i64::from(places),
    }
}
