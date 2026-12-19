//! C names for Croft declarations and types.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::Type;

use crate::Generator;

/// Where `span` is, as `debug` and build errors write it: the file's path
/// from the project folder, the line and the column, `engine/parser.croft:12:5`.
/// Only the line and column when the file's path isn't known.
pub fn source_place(program: &croft_analysis::Program, span: croft_syntax::Span) -> String {
    match program.sources.get(span.source.0 as usize) {
        Some(path) => format!("{path}:{}:{}", span.line, span.column),
        None => format!("{}:{}", span.line, span.column),
    }
}

/// `Dungeon_Room_Enemy` for `Room.Enemy` in context `Dungeon`, and
/// `Shop_Pair_Int_String` for the instance `Pair<Int, String>`.
pub fn c_name(named: &Resolved) -> String {
    format!(
        "{}_{}",
        c_identifier(&named.context),
        c_identifier(&named.name)
    )
}

/// The C name for something `owner` declares inside it, such as an enum's
/// variant, a command or a port's operation: `Ward_Bed_admit` for `admit` on
/// `Bed`. It's the C name `Bed.admit` would get.
pub fn c_member_name(owner: &Resolved, member: &str) -> String {
    format!("{}_{}", c_name(owner), c_identifier(member))
}

/// A Croft name as a C identifier, different for every two names. ASCII
/// letters, digits and `_` stay as they are, and `_0` starts a code for
/// anything else: any other letter is `_0x`, its code in hex and `_` (`café`
/// is `caf_0xe9_`), and a `_` written just before a `0` is `_0_`. A `.` and
/// the brackets, commas and spaces of a generic instance's name become one
/// `_`, with none at the end.
///
/// A `_` that stands for a `.` can't be read as a written one, because of how
/// Croft names are written: a part before a `.` is in PascalCase, so it never
/// holds `_`, and a part after one never starts with a digit, so it never
/// starts a code either.
fn c_identifier(name: &str) -> String {
    let mut out = String::new();
    let mut separated = false;
    let mut chars = name.chars().peekable();

    while let Some(c) = chars.next() {
        let is_separator = c.is_ascii() && !c.is_ascii_alphanumeric() && c != '_';

        if is_separator {
            separated = true;
            continue;
        }

        if separated && !out.is_empty() {
            out.push('_');
        }

        separated = false;

        match c {
            '_' if chars.peek() == Some(&'0') => out.push_str("_0_"),
            c if c.is_ascii() => out.push(c),
            c => out.push_str(&format!("_0x{:x}_", u32::from(c))),
        }
    }

    out
}

/// The C name for a field, a variant's part in a union, a local or a
/// parameter: the name as written when it's plain ASCII that C doesn't keep
/// for itself, else `X_` and the name as `c_identifier` writes it (`int` is
/// `X_int`, `día` is `X_d_0xed_a`). Names starting with `croft_` are kept for
/// the compiler's own fields, such as `croft_flags`, so they're written that
/// way too. Croft writes these names in snake_case or PascalCase, so no name
/// as written starts with `X_`.
pub fn c_field(name: &str) -> String {
    let plain = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');

    if plain && !C_RESERVED.contains(&name) && !name.starts_with("croft_") {
        return name.to_string();
    }

    format!("X_{}", c_identifier(name))
}

/// The C name for a parameter: `p_` and the name as `c_field` writes it.
pub fn c_parameter(name: &str) -> String {
    format!("p_{}", c_field(name))
}

/// The C name for a local: `v_` and the name as `c_field` writes it.
pub fn c_local(name: &str) -> String {
    format!("v_{}", c_field(name))
}

/// The words that can't name a field in C: C89's keywords, `inline` and
/// `restrict`, which C99 compilers and z88dk keep too, and the names the
/// standard headers may define as macros (`stdout` is one on z88dk, `errno` on
/// macOS).
const C_RESERVED: [&str; 38] = [
    "auto", "break", "case", "char", "const", "continue", "default", "do", "double", "else",
    "enum", "extern", "float", "for", "goto", "if", "int", "long", "register", "return", "short",
    "signed", "sizeof", "static", "struct", "switch", "typedef", "union", "unsigned", "void",
    "volatile", "while", "inline", "restrict", "errno", "stdin", "stdout", "stderr",
];

/// The C name for an error's code: `CROFT_ERROR_Dungeon_Room_NotFound`.
pub fn error_code(error: &Resolved) -> String {
    format!("CROFT_ERROR_{}", c_name(error))
}

/// The C name for an event's kind in the event queue.
pub fn event_kind(event: &Resolved) -> String {
    format!("CROFT_EVENT_{}", c_name(event))
}

/// The C name for an aggregate's kind, which its queued events carry.
pub fn aggregate_kind(aggregate: &Resolved) -> String {
    format!("CROFT_AGGREGATE_{}", c_name(aggregate))
}

/// The most bytes a C string literal can hold: C90 compilers only have to
/// take 509 characters in one literal, and clang's `-pedantic` stops at more.
/// Joining literals (`"a" "b"`) doesn't help, since the limit is on the
/// joined literal.
pub const LONGEST_C_STRING: usize = 509;

/// How many of a long text's bytes go on each line of its array.
const BYTES_PER_LINE: usize = 12;

/// Text as a C array's initializer: a string literal, or when it's longer
/// than `LONGEST_C_STRING`, its bytes as character constants in braces,
/// ending with a 0 as the literal would.
pub fn c_array_text(text: &str) -> String {
    if text.len() <= LONGEST_C_STRING {
        return c_string(text);
    }

    let mut lines: Vec<String> = (text.as_bytes().chunks(BYTES_PER_LINE))
        .map(|bytes| {
            let characters: Vec<String> = bytes.iter().map(|byte| c_character(*byte)).collect();
            characters.join(", ")
        })
        .collect();

    lines.push("0".to_string());

    format!("{{\n    {}\n}}", lines.join(",\n    "))
}

/// One byte as a C character constant: printable ASCII as itself, and any
/// other byte, or a quote, backslash or `?`, escaped. A byte past ASCII is an
/// octal escape, so it fits a `char` that's signed without a warning.
pub(crate) fn c_character(byte: u8) -> String {
    match byte {
        b'\'' => "'\\''".to_string(),
        b'\\' => "'\\\\'".to_string(),
        b'?' => "'\\?'".to_string(),
        b'\n' => "'\\n'".to_string(),
        b'\r' => "'\\r'".to_string(),
        b'\t' => "'\\t'".to_string(),
        b' '..=b'~' => format!("'{}'", char::from(byte)),
        _ => format!("'\\{byte:03o}'"),
    }
}

/// The name of the array that holds the long text at `index` of
/// `Generator::long_texts`.
fn long_text_name(index: usize) -> String {
    format!("croft_long_text_{index}")
}

/// Whether `source` names `name` itself, not a longer name it starts.
fn uses_name(source: &str, name: &str) -> bool {
    (source.match_indices(name)).any(|(start, _)| {
        let after = source[start + name.len()..].chars().next();
        !after.is_some_and(|next| next.is_ascii_alphanumeric() || next == '_')
    })
}

/// Escapes text for a C string literal that holds the same bytes. Every
/// byte outside printable ASCII is a 3-digit octal escape, so UTF-8 prints as
/// written and the C stays ASCII, and `?` is `\?` so no `??/` is a trigraph.
pub fn c_string(text: &str) -> String {
    let mut escaped = String::from("\"");

    for byte in text.bytes() {
        match byte {
            b'"' => escaped.push_str("\\\""),
            b'\\' => escaped.push_str("\\\\"),
            b'?' => escaped.push_str("\\?"),
            b'\n' => escaped.push_str("\\n"),
            b'\r' => escaped.push_str("\\r"),
            b'\t' => escaped.push_str("\\t"),
            b' '..=b'~' => escaped.push(char::from(byte)),
            // Always three digits, so a digit after it isn't read as part of it.
            _ => escaped.push_str(&format!("\\{byte:03o}")),
        }
    }

    escaped.push('"');

    escaped
}

impl<'a> Generator<'a> {
    /// Text as C that points at its bytes, ending with a 0: a string literal,
    /// or for text longer than one literal can hold (`LONGEST_C_STRING`),
    /// the name of a file-scope array of its bytes, kept once however often
    /// the same text is used.
    pub fn c_text(&self, text: &str) -> String {
        if text.len() <= LONGEST_C_STRING {
            return c_string(text);
        }

        let mut texts = self.long_texts.borrow_mut();

        let index = match texts.iter().position(|kept| kept == text) {
            Some(index) => index,
            None => {
                texts.push(text.to_string());
                texts.len() - 1
            }
        };

        long_text_name(index)
    }

    /// The arrays of the long texts `c_text` named that `source` uses, to
    /// go before it. A round of `settle_sizes` may have asked for a text the
    /// final C doesn't use, and an array that isn't used is a warning.
    pub(crate) fn long_text_arrays(&self, source: &str) -> String {
        let mut out = String::new();

        for (index, text) in self.long_texts.borrow().iter().enumerate() {
            let name = long_text_name(index);

            if uses_name(source, &name) {
                out.push_str(&format!(
                    "static const char {name}[] = {};\n\n",
                    c_array_text(text)
                ));
            }
        }

        out
    }

    /// The C type for a Croft type. Every error type shares `croft_error`. Using a
    /// type here records it, so its definition is generated.
    pub fn c_type(&self, ty: &Type) -> String {
        let ty = self.canonical(ty);

        let name = match &ty {
            Type::Int | Type::Decimal(_) => "croft_int".to_string(),
            Type::Float => "double".to_string(),
            Type::Bool => "croft_bool".to_string(),
            Type::String => "croft_string".to_string(),
            Type::Text(length) => {
                self.texts.borrow_mut().insert(i64::from(*length));
                format!("croft_text_{length}")
            }
            Type::Borrowed(_) => "croft_string_view".to_string(),
            Type::Bytes => "croft_bytes".to_string(),
            Type::SizedBytes(length) => {
                self.byte_sizes.borrow_mut().insert(i64::from(*length));
                format!("croft_bytes_{length}")
            }
            Type::Unit | Type::Unknown | Type::Port(_) | Type::Repository(_) | Type::Channel(_) => {
                "croft_unit".to_string()
            }
            Type::Errors(_) => "croft_error".to_string(),
            Type::Named(named) | Type::Signature(named) => c_name(named),
            Type::Next(_) => "croft_next".to_string(),
            Type::List(item) => format!("croft_list_{}", self.short(item)),
            Type::SizedList(item, length) => format!("croft_list{length}_{}", self.short(item)),
            Type::Map(key, value) => format!("croft_map_{}_{}", self.short(key), self.short(value)),
            Type::Set(item) => format!("croft_set_{}", self.short(item)),
            Type::Option(item) => format!("croft_option_{}", self.short(item)),
            Type::Result(value, error) => {
                format!("croft_result_{}_{}", self.short(value), self.short(error))
            }
        };

        self.use_type(&ty);

        name
    }

    /// One form for each type that shares a C type: all errors become `Errors([])`.
    pub fn canonical(&self, ty: &Type) -> Type {
        match ty {
            Type::Errors(_) => Type::Errors(Vec::new()),
            Type::Named(_) if self.model.is_error(ty) => Type::Errors(Vec::new()),
            Type::List(item) => Type::list(self.canonical(item)),
            Type::SizedList(item, length) => {
                self.list_with_room(self.canonical(item), i64::from(*length))
            }
            Type::Map(key, value) => Type::map(self.canonical(key), self.canonical(value)),
            Type::Set(item) => Type::set(self.canonical(item)),
            Type::Option(item) => Type::option(self.canonical(item)),
            Type::Result(value, error) => {
                Type::result(self.canonical(value), self.canonical(error))
            }
            // Every `Next` is a `croft_next`, whichever chain it's for.
            Type::Next(_) => Type::Next(None),
            Type::Unknown | Type::Port(_) | Type::Repository(_) | Type::Channel(_) => Type::Unit,
            // Every borrowed string is a `croft_string_view`, however long.
            Type::Borrowed(_) => Type::Borrowed(1),
            Type::Text(length) if i64::from(*length) == self.sizes.string_capacity => Type::String,
            Type::SizedBytes(length) if i64::from(*length) == self.sizes.bytes_capacity => {
                Type::Bytes
            }
            other => other.clone(),
        }
    }

    /// The part of a list's, map's, option's or result's C name for one of
    /// its types. A `Decimal` is a `croft_int`, but a list of them may hold
    /// a different number of items than a list of `Int`, so it is named
    /// apart.
    pub(crate) fn short(&self, ty: &Type) -> String {
        if let Type::Decimal(places) = ty {
            return format!("decimal{places}");
        }

        let name = self.c_type(ty);

        name.strip_prefix("croft_")
            .map(str::to_string)
            .unwrap_or(name)
    }

    /// Records that the program uses `ty`, so its definition is generated.
    fn use_type(&self, ty: &Type) {
        let mut used = self.used_types.borrow_mut();

        if used.1.insert(ty.clone()) {
            used.0.push(ty.clone());
        }
    }

    /// Passed and stored by value in C: numbers, flags, identities, plain
    /// enums and functions held as values.
    pub fn is_scalar(&self, ty: &Type) -> bool {
        match self.canonical(ty) {
            Type::Int | Type::Float | Type::Decimal(_) | Type::Bool | Type::Unit => true,
            Type::Signature(signature) => !self.is_closing(&signature),
            Type::Named(named) => match named.kind {
                SymbolKind::Identity => true,
                SymbolKind::Enum => self.is_plain_enum(&named),
                _ => false,
            },
            _ => false,
        }
    }

    /// An enum whose variants carry no data is just a number in C.
    pub fn is_plain_enum(&self, named: &Resolved) -> bool {
        self.model
            .variants(named)
            .iter()
            .all(|variant| variant.fields.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name of ASCII letters, digits, `_` and dots keeps the C name it
    /// always had, which the standard adapters' C uses.
    #[test]
    fn keeps_plain_names() {
        assert_eq!(c_identifier("Std.Time"), "Std_Time");
        assert_eq!(c_identifier("Room.Enemy"), "Room_Enemy");
        assert_eq!(c_identifier("Booking.set_up"), "Booking_set_up");

        assert_eq!(
            c_identifier("Pair<Int, Std.Time.Date>"),
            "Pair_Int_Std_Time_Date"
        );
    }

    /// Names that used to share a C name each get their own.
    #[test]
    fn gives_every_name_its_own_c_name() {
        let names = [
            "a",
            "a_",
            "a__",
            "_a",
            "set_up",
            "setup",
            "café",
            "caf",
            "caf_0xe9_",
            "caf_0",
            "Café",
            "Caf",
            "día",
            "dia",
            "d_a",
            "d_0xed_a",
            "é0",
            "é_0",
            "Pair<Int, Int>",
        ];

        let written: std::collections::HashSet<String> =
            names.iter().map(|name| c_identifier(name)).collect();

        assert_eq!(written.len(), names.len());
        assert_eq!(c_identifier("a_"), "a_");
        assert_eq!(c_identifier("café"), "caf_0xe9_");
        assert_eq!(c_identifier("caf_0xe9_"), "caf_0_0xe9_");
    }

    /// A field named with one of C's own words, a letter past ASCII or the
    /// compiler's `croft_` is written with `X_` in front; any other is as written.
    #[test]
    fn writes_fields_c_can_hold() {
        assert_eq!(c_field("count"), "count");
        assert_eq!(c_field("set_up"), "set_up");
        assert_eq!(c_field("int"), "X_int");
        assert_eq!(c_field("stdout"), "X_stdout");
        assert_eq!(c_field("croft_flags"), "X_croft_flags");
        assert_eq!(c_field("día"), "X_d_0xed_a");
        assert_eq!(c_field("Café"), "X_Caf_0xe9_");
    }

    #[test]
    fn escapes_quotes_backslashes_and_named_controls() {
        assert_eq!(c_string("a\"b\\c\nd\re\tf"), r#""a\"b\\c\nd\re\tf""#);
    }

    #[test]
    fn escapes_every_question_mark_so_no_trigraph_is_left() {
        assert_eq!(c_string("a??/b ??= ?"), r#""a\?\?/b \?\?= \?""#);
    }

    #[test]
    fn writes_bytes_outside_printable_ascii_as_three_octal_digits() {
        assert_eq!(c_string("café1"), r#""caf\303\2511""#);
        assert_eq!(c_string("\u{1}\u{7f}"), r#""\001\177""#);
    }

    #[test]
    fn leaves_the_end_of_a_comment_alone_inside_a_string() {
        assert_eq!(c_string("*/"), r#""*/""#);
    }

    /// Text as long as one literal can hold stays a literal, and longer text
    /// is its bytes in braces, escaped as `c_string` escapes them, then a 0.
    #[test]
    fn writes_text_longer_than_one_literal_as_bytes() {
        let longest = "a".repeat(LONGEST_C_STRING);
        assert_eq!(c_array_text(&longest), c_string(&longest));

        let text = format!("é'\\?\n{}", "a".repeat(LONGEST_C_STRING));
        let written = c_array_text(&text);

        assert!(written.starts_with("{\n    '\\303', '\\251', '\\'', '\\\\', '\\?', '\\n', 'a',"));
        assert!(written.ends_with("'a',\n    0\n}"));
        assert!(!written.contains('"'));
    }

    /// A name counts as used only when no longer name starts with it.
    #[test]
    fn finds_a_name_only_on_its_own() {
        assert!(uses_name("f(croft_long_text_1);", "croft_long_text_1"));
        assert!(uses_name("croft_long_text_1", "croft_long_text_1"));
        assert!(!uses_name("f(croft_long_text_12);", "croft_long_text_1"));
        assert!(!uses_name("croft_long_text_1_x", "croft_long_text_1"));
    }
}
