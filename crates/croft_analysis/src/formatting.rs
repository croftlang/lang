//! Format codes: how a value is written into a string, as in
//! `"{energy:.9}"` or `bay.format("03")`. The codes follow Python's and
//! Rust's, in this order, each one optional:
//!
//! ```text
//! [[fill]align][sign][0][width][.places][kind]
//! ```
//!
//! `align` is `<`, `>` or `^`, with any ASCII character before it as the
//! fill; `sign` is `+` or `-` (the default); `0` pads a number with zeros
//! after its sign; `places` gives a `Float` that many digits after its point,
//! or cuts a `String` to that many characters; `kind` is `x`, `X` or `b`, an
//! `Int` in hexadecimal or binary. Codes starting with `%` are kept for
//! dates. Both a string's braces and `format` read their codes here, so
//! they take the same codes and say the same things about them.

use crate::types::Type;

/// The most characters a width can pad a value to.
pub const MOST_WIDTH: u16 = 255;

/// The most places a `Float` can be written with: about as many
/// significant digits as a 64-bit `double` holds.
pub const MOST_FLOAT_PLACES: u16 = 17;

/// The most characters a `String` can be cut to, the longest a string can be.
const MOST_CUT: u32 = u16::MAX as u32;

/// Where a value goes within its width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// `<`: at the start, padded after.
    Left,
    /// `>`: at the end, padded before.
    Right,
    /// `^`: in the middle, with any odd character of padding after it.
    Centre,
}

/// Which digits a whole number is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    Decimal,
    /// `x`
    Hex,
    /// `X`
    UpperHex,
    /// `b`
    Binary,
}

/// What a value's format codes ask for, read and checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    /// The character padding fills with: a space unless one is written
    /// before the alignment.
    pub fill: u8,
    /// Where the value goes within its width, when the codes say.
    pub align: Option<Align>,
    /// The sign written, `+` or `-`, if any. With `+`, a number at or
    /// above zero is written with a `+`; `-`, the default, writes only a
    /// `-` below zero.
    pub sign: Option<char>,
    /// `0`: a number is padded with zeros after its sign.
    pub zeros: bool,
    /// The fewest characters to write, padding when the value is shorter:
    /// 0 when no width is written.
    pub width: u16,
    /// A `Float`'s digits after the point, or how many characters of a
    /// `String` to keep.
    pub places: Option<u32>,
    /// Which digits an `Int` is written in.
    pub base: Base,
}

impl Format {
    /// Whether a number at or above zero is written with a `+`.
    pub fn plus(&self) -> bool {
        self.sign == Some('+')
    }

    /// Whether a number's text needs padding or a `+` after its digits are
    /// written.
    pub fn pads(&self) -> bool {
        self.width > 0 || self.plus()
    }

    /// The most characters the formatted value can take, when the value
    /// itself, sign and all, takes at most `longest`.
    pub fn longest(&self, longest: i64) -> i64 {
        longest.max(i64::from(self.width))
    }
}

/// The codes `codes` read for a value of type `ty`, or a message saying
/// what's wrong with them: one that doesn't fit what follows it, or one
/// that `ty` can't take. A type that isn't text or a number is reported
/// elsewhere, so only the codes themselves are checked for it.
pub fn read_format(codes: &str, ty: &Type) -> Result<Format, String> {
    let format = parse(codes)?;
    check(&format, ty)?;

    Ok(format)
}

/// What the codes `codes` do to a value of type `ty`, in a sentence, for
/// editors: "Writes the `Float` with 9 places after its point." Codes that
/// don't read give the message saying why.
pub fn describe_format(codes: &str, ty: &Type) -> String {
    let format = match read_format(codes, ty) {
        Ok(format) => format,
        Err(message) => return message,
    };

    let value = match ty {
        Type::Unknown => "the value".to_string(),
        ty => format!("the `{ty}`"),
    };

    let mut parts = Vec::new();

    match format.base {
        Base::Hex => parts.push("in hexadecimal".to_string()),
        Base::UpperHex => parts.push("in upper-case hexadecimal".to_string()),
        Base::Binary => parts.push("in binary".to_string()),
        Base::Decimal => {}
    }

    match (format.places, ty) {
        (Some(1), Type::String) => parts.push("cut to its first character".to_string()),
        (Some(places), Type::String) => parts.push(format!("cut to its first {places} characters")),
        (Some(0), _) => parts.push("rounded to a whole number".to_string()),
        (Some(1), _) => parts.push("with 1 place after its point".to_string()),
        (Some(places), _) => parts.push(format!("with {places} places after its point")),
        (None, _) => {}
    }

    if format.plus() {
        parts.push("with a `+` at or above zero".to_string());
    }

    let width = format.width;
    let fill = match format.fill {
        b' ' => "spaces".to_string(),
        fill => format!("`{}`", fill as char),
    };

    match (format.zeros, format.align) {
        _ if width == 0 => {}
        (true, _) => parts.push(format!(
            "padded with zeros after its sign to {width} characters"
        )),
        (false, Some(Align::Left)) => {
            parts.push(format!("padded with {fill} after it to {width} characters"))
        }
        (false, Some(Align::Centre)) => parts.push(format!(
            "padded with {fill} on both sides to {width} characters"
        )),
        (false, Some(Align::Right)) => parts.push(format!(
            "padded with {fill} before it to {width} characters"
        )),
        (false, None) if *ty == Type::String => {
            parts.push(format!("padded with spaces after it to {width} characters"))
        }
        (false, None) => parts.push(format!(
            "padded with spaces before it to {width} characters"
        )),
    }

    match parts.as_slice() {
        [] => format!("Writes {value} as `to_string` does."),
        [one] => format!("Writes {value} {one}."),
        [first @ .., last] => format!("Writes {value} {}, {last}.", first.join(", ")),
    }
}

/// The codes in `codes`, read in order.
fn parse(codes: &str) -> Result<Format, String> {
    let chars: Vec<char> = codes.chars().collect();
    let align_at = |at: usize| chars.get(at).and_then(|c| align_of(*c));

    if chars.is_empty() {
        return Err(
            "There are no format codes after this `:`. Write some, such as `>8`, or leave the `:` out."
                .to_string(),
        );
    }

    if chars[0] == '%' {
        return Err(
            "Codes starting with `%` are for dates, which can't be formatted yet.".to_string(),
        );
    }

    let mut format = Format {
        fill: b' ',
        align: None,
        sign: None,
        zeros: false,
        width: 0,
        places: None,
        base: Base::Decimal,
    };

    let mut at = 0;

    if let Some(align) = align_at(1) {
        let fill = chars[0];

        if !fill.is_ascii() || fill.is_ascii_control() {
            return Err(format!(
                "`{fill}` can't be a fill, which is one ASCII character, such as `*` or `0`."
            ));
        }

        format.fill = fill as u8;
        format.align = Some(align);
        at = 2;
    } else if let Some(align) = align_at(0) {
        format.align = Some(align);
        at = 1;
    }

    let aligned = &codes[..chars[..at].iter().map(|c| c.len_utf8()).sum()];

    if let Some(sign @ ('+' | '-')) = chars.get(at) {
        format.sign = Some(*sign);
        at += 1;
    }

    if chars.get(at) == Some(&'0') {
        format.zeros = true;
        at += 1;
    }

    let width_starts = at;
    let width = digits(&chars, &mut at);
    let width_text: String = chars[width_starts..at].iter().collect();

    if chars.get(at) == Some(&'.') {
        at += 1;

        let Some(places) = digits(&chars, &mut at) else {
            return Err("`.` needs a number of places after it, such as `.2`.".to_string());
        };

        format.places = Some(places);
    }

    format.base = match chars.get(at) {
        Some('x') => Base::Hex,
        Some('X') => Base::UpperHex,
        Some('b') => Base::Binary,
        _ => Base::Decimal,
    };

    if format.base != Base::Decimal {
        at += 1;
    }

    if let Some(found) = chars.get(at) {
        return Err(format!(
            "`{codes}` has `{found}` where Croft doesn't expect it. Codes go in this order: \
             a fill and alignment such as `*>`, a sign `+`, `0`, a width, `.` and places, \
             then `x`, `X` or `b`, as in `>8`, `+08.2` or `08b`."
        ));
    }

    match width {
        Some(0) => return Err("A width of 0 pads nothing, so give one from 1 to 255.".to_string()),
        Some(width) if width > u32::from(MOST_WIDTH) => {
            return Err(format!(
                "`{width_text}` is too wide: a width can be at most {MOST_WIDTH}."
            ))
        }
        Some(width) => format.width = width as u16,
        None => {}
    }

    if format.zeros && format.align.is_some() {
        return Err(format!(
            "`0` pads a number with zeros after its sign, so it can't follow an alignment \
             such as `{aligned}`. To pad with zeros on one side, write `0>8` or `0<8`."
        ));
    }

    if format.zeros && format.width == 0 {
        return Err(
            "`0` pads a number with zeros up to a width, so it needs one after it, such as `05`."
                .to_string(),
        );
    }

    if format.align.is_some() && format.width == 0 {
        return Err(format!(
            "`{aligned}` lines a value up within a width, so it needs one after it, such as `{aligned}8`."
        ));
    }

    Ok(format)
}

/// Checks that a value of `ty` can take the codes `format` read from
/// `codes`.
fn check(format: &Format, ty: &Type) -> Result<(), String> {
    let named = |ty: &Type| match ty {
        Type::Int => "an `Int`".to_string(),
        other => format!("a `{other}`"),
    };

    let is_string = matches!(ty, Type::String);
    let is_number = matches!(ty, Type::Int | Type::Float | Type::Decimal(_));

    if !is_string && !is_number {
        return Ok(());
    }

    if let (true, Some(sign)) = (is_string, format.sign) {
        return Err(format!(
            "`{sign}` writes a number's sign, which {} doesn't have.",
            named(ty)
        ));
    }

    if is_string && format.zeros {
        return Err(format!(
            "`0` pads a number with zeros after its sign, which {} doesn't have. \
             To pad it with zeros, write `0>8`.",
            named(ty)
        ));
    }

    if format.base != Base::Decimal && *ty != Type::Int {
        let (code, digits) = match format.base {
            Base::Hex => ("x", "in hexadecimal"),
            Base::UpperHex => ("X", "in upper-case hexadecimal"),
            _ => ("b", "in binary"),
        };

        return Err(format!(
            "`{code}` writes a whole number {digits}, which {} isn't.",
            named(ty)
        ));
    }

    let Some(places) = format.places else {
        return Ok(());
    };

    match ty {
        Type::Int => Err(format!(
            "`.{places}` gives a number of places, which {} doesn't have.",
            named(ty)
        )),
        Type::Decimal(own) => Err(format!(
            "`.{places}` gives a number of places, and {} is always written with its {own}.",
            named(ty)
        )),
        Type::Float if places > u32::from(MOST_FLOAT_PLACES) => Err(format!(
            "`.{places}` asks for {places} places, but a `Float` holds only about \
             {MOST_FLOAT_PLACES} significant digits, so places go from 0 to {MOST_FLOAT_PLACES}."
        )),
        Type::String if places > MOST_CUT => Err(format!(
            "`.{places}` keeps more characters than a string can hold, which is at most {MOST_CUT}."
        )),
        _ => Ok(()),
    }
}

/// The alignment `c` stands for, if it's one.
fn align_of(c: char) -> Option<Align> {
    match c {
        '<' => Some(Align::Left),
        '>' => Some(Align::Right),
        '^' => Some(Align::Centre),
        _ => None,
    }
}

/// The number written in digits from `at`, moving `at` past them, or
/// `None` when no digit is there. A number too long to keep is as big as
/// can be kept, which is past every limit.
fn digits(chars: &[char], at: &mut usize) -> Option<u32> {
    let start = *at;
    let mut number: u32 = 0;

    while let Some(digit) = chars.get(*at).and_then(|c| c.to_digit(10)) {
        number = number.saturating_mul(10).saturating_add(digit);
        *at += 1;
    }

    (*at > start).then_some(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The message for `codes` on a value of type `ty`.
    fn rejected(codes: &str, ty: &Type) -> String {
        read_format(codes, ty).expect_err(codes)
    }

    #[test]
    fn reads_every_code_in_order() {
        assert_eq!(
            read_format("*^+012", &Type::Int),
            Err(
                "`0` pads a number with zeros after its sign, so it can't follow an alignment \
                 such as `*^`. To pad with zeros on one side, write `0>8` or `0<8`."
                    .to_string()
            )
        );

        assert_eq!(
            read_format("*^+12x", &Type::Int),
            Ok(Format {
                fill: b'*',
                align: Some(Align::Centre),
                sign: Some('+'),
                zeros: false,
                width: 12,
                places: None,
                base: Base::Hex,
            })
        );

        let float = read_format("+010.3", &Type::Float).expect("codes for a Float");
        assert_eq!(
            (float.plus(), float.zeros, float.width, float.places),
            (true, true, 10, Some(3))
        );
    }

    #[test]
    fn reads_a_fill_that_looks_like_another_code() {
        let format = read_format("0>8", &Type::String).expect("a zero fill");
        assert_eq!(
            (format.fill, format.align, format.zeros),
            (b'0', Some(Align::Right), false)
        );

        let format = read_format("->8", &Type::String).expect("a dash fill");
        assert_eq!((format.fill, format.sign), (b'-', None));

        let format = read_format(">>8", &Type::Int).expect("a fill of `>`");
        assert_eq!((format.fill, format.align), (b'>', Some(Align::Right)));
    }

    #[test]
    fn longest_is_the_width_or_the_value() {
        let format = read_format("8", &Type::Int).expect("a width");
        assert_eq!((format.longest(3), format.longest(11)), (8, 11));
    }

    #[test]
    fn says_what_doesnt_fit_the_order() {
        assert_eq!(
            rejected(".9q", &Type::Float),
            "`.9q` has `q` where Croft doesn't expect it. Codes go in this order: \
             a fill and alignment such as `*>`, a sign `+`, `0`, a width, `.` and places, \
             then `x`, `X` or `b`, as in `>8`, `+08.2` or `08b`."
        );
        assert_eq!(
            rejected(".", &Type::Float),
            "`.` needs a number of places after it, such as `.2`."
        );
        assert_eq!(
            rejected("", &Type::Int),
            "There are no format codes after this `:`. Write some, such as `>8`, or leave the `:` out."
        );
        assert_eq!(
            rejected("%Y-%m-%d", &Type::Int),
            "Codes starting with `%` are for dates, which can't be formatted yet."
        );
        assert_eq!(
            rejected("é>8", &Type::String),
            "`é` can't be a fill, which is one ASCII character, such as `*` or `0`."
        );
    }

    #[test]
    fn asks_for_a_width_where_one_is_needed() {
        assert_eq!(
            rejected("0", &Type::Int),
            "`0` pads a number with zeros up to a width, so it needs one after it, such as `05`."
        );
        assert_eq!(
            rejected("*^", &Type::String),
            "`*^` lines a value up within a width, so it needs one after it, such as `*^8`."
        );
        assert_eq!(
            rejected("00", &Type::Int),
            "A width of 0 pads nothing, so give one from 1 to 255."
        );
        assert_eq!(
            rejected("300", &Type::Int),
            "`300` is too wide: a width can be at most 255."
        );
        assert_eq!(
            rejected("99999999999", &Type::Int),
            "`99999999999` is too wide: a width can be at most 255."
        );
    }

    #[test]
    fn says_which_codes_a_type_cant_take() {
        assert_eq!(
            rejected(".9", &Type::Int),
            "`.9` gives a number of places, which an `Int` doesn't have."
        );
        assert_eq!(
            rejected(".1", &Type::Decimal(2)),
            "`.1` gives a number of places, and a `Decimal<2>` is always written with its 2."
        );
        assert_eq!(
            rejected(".18", &Type::Float),
            "`.18` asks for 18 places, but a `Float` holds only about 17 significant digits, \
             so places go from 0 to 17."
        );
        assert_eq!(
            rejected("08x", &Type::Float),
            "`x` writes a whole number in hexadecimal, which a `Float` isn't."
        );
        assert_eq!(
            rejected("b", &Type::String),
            "`b` writes a whole number in binary, which a `String` isn't."
        );
        assert_eq!(
            rejected("+8", &Type::String),
            "`+` writes a number's sign, which a `String` doesn't have."
        );
        assert_eq!(
            rejected("08", &Type::String),
            "`0` pads a number with zeros after its sign, which a `String` doesn't have. \
             To pad it with zeros, write `0>8`."
        );
    }

    #[test]
    fn describes_what_codes_do() {
        assert_eq!(
            describe_format(".9", &Type::Float),
            "Writes the `Float` with 9 places after its point."
        );
        assert_eq!(
            describe_format("*^+12x", &Type::Int),
            "Writes the `Int` in hexadecimal, with a `+` at or above zero, padded with `*` on \
             both sides to 12 characters."
        );
        assert_eq!(
            describe_format("05", &Type::Int),
            "Writes the `Int` padded with zeros after its sign to 5 characters."
        );
        assert_eq!(
            describe_format(">10.3", &Type::String),
            "Writes the `String` cut to its first 3 characters, padded with spaces before it to \
             10 characters."
        );
        assert_eq!(
            describe_format("-", &Type::Decimal(2)),
            "Writes the `Decimal<2>` as `to_string` does."
        );
        assert_eq!(
            describe_format(".2", &Type::Int),
            "`.2` gives a number of places, which an `Int` doesn't have."
        );
    }

    #[test]
    fn takes_what_each_type_can() {
        for (codes, ty) in [
            (">10.3", Type::String),
            ("*^9", Type::String),
            ("+05", Type::Int),
            ("08b", Type::Int),
            ("X", Type::Int),
            (".0", Type::Float),
            ("+012.17", Type::Float),
            ("-8", Type::Decimal(2)),
            ("q", Type::Unknown),
        ] {
            let found = read_format(codes, &ty);
            assert!(
                found.is_ok() || ty == Type::Unknown,
                "{codes} on {ty}: {found:?}"
            );
        }
    }
}
