//! Short codes for failure messages, on a target with
//! `error_short_codes = true`. Every message a failed check or a runtime
//! check can stop the program with is written in the C as text, and on an
//! 8-bit machine those texts can take more room than the code that checks.
//! So each one is put in a numbered list, `errors.txt` beside the C, and the
//! C prints its code instead, with the name of what failed when the message
//! starts with one: `E12 Screen.fill` for `Screen.fill: column must satisfy
//! Range(0, LAST_COLUMN)`.
//!
//! Every message Croft's own C gives `croft_fail` as a constant is coded:
//! a `CROFT_CHECK`'s or a `croft_fail` call's text, a `static const char`
//! array one of them names, or a macro in croft.h defined as text. That's every constraint, contract, invariant and
//! result check, and the runtime's own, such as arithmetic past 32 bits or
//! text too long for where it goes. Native C a target or package brings
//! keeps its messages. The codes are numbered in the order the messages
//! first appear in the C, so they're the same for each build of the same
//! program, and the same message always has the same code.

use std::collections::HashMap;

use croft_analysis::manifest::ERRORS_FILE;

use crate::function::mentions;
use crate::names::c_string;
use crate::GeneratedFile;

/// The functions and macros that take a failure message last.
const FAILING: [&str; 2] = ["CROFT_CHECK", "croft_fail"];

/// Puts a short code in place of each failure message in `files`, the C a
/// build writes, and gives back the list of codes for `errors.txt`.
pub fn shorten(files: &mut [GeneratedFile]) -> GeneratedFile {
    let mut codes = Codes::default();

    // program.c first, so its messages get the lowest codes.
    let mut order: Vec<usize> = (0..files.len())
        .filter(|&index| files[index].name.ends_with(".c"))
        .collect();
    order.sort_by_key(|&index| files[index].name != "program.c");

    for index in order {
        files[index].contents = codes.shorten(&files[index].contents);
    }

    // The runtime's messages for arithmetic past 32 bits are macros there.
    let c: String = (files.iter())
        .filter(|file| file.name.ends_with(".c"))
        .map(|file| file.contents.as_str())
        .collect();

    for file in files.iter_mut().filter(|file| file.name == "croft.h") {
        file.contents = codes.shorten_macros(&file.contents, &c);
    }

    // One line to each code, so a new line in a message is written `\n`.
    let listed: String = (codes.messages.iter().enumerate())
        .map(|(index, message)| format!("E{} {}\n", index + 1, message.replace('\n', "\\n")))
        .collect();

    GeneratedFile {
        name: ERRORS_FILE.to_string(),
        contents: listed,
    }
}

/// The messages coded so far, in order, and the code of each.
#[derive(Default)]
struct Codes {
    messages: Vec<String>,
    numbers: HashMap<String, usize>,
}

impl Codes {
    /// What a failure prints in place of `message`: its code, then the
    /// name the message starts with, if any.
    fn short(&mut self, message: &str) -> String {
        let number = match self.numbers.get(message) {
            Some(number) => *number,
            None => {
                self.messages.push(message.to_string());
                self.numbers
                    .insert(message.to_string(), self.messages.len());
                self.messages.len()
            }
        };

        match failed_name(message) {
            Some(name) => format!("E{number} {name}"),
            None => format!("E{number}"),
        }
    }

    /// `header` with a short code in place of the text of each macro that's
    /// a message, such as `#define CROFT_WHOLE_TOO_BIG "a whole number
    /// doesn't fit in 32 bits"`, that `c` uses.
    fn shorten_macros(&mut self, header: &str, c: &str) -> String {
        let mut out = String::new();

        for line in header.split_inclusive('\n') {
            let defined = (line.strip_prefix("#define "))
                .and_then(|rest| rest.split_once(' '))
                .filter(|(name, _)| is_name(name) && mentions(c, name))
                .and_then(|(name, value)| Some((name, read_literal(value.trim_end())?)));

            match defined {
                Some((name, message)) => {
                    let short = self.short(&message);
                    out.push_str(&format!("#define {name} {}\n", c_string(&short)));
                }
                None => out.push_str(line),
            }
        }

        out
    }

    /// `source`, a C file, with a short code in place of each failure
    /// message.
    fn shorten(&mut self, source: &str) -> String {
        let mut places: Vec<(usize, usize, String)> = Vec::new();
        let mut named: Vec<String> = Vec::new();

        for (start, end) in message_arguments(source) {
            let written = &source[start..end];
            let argument = written.trim();

            // Only the argument itself is replaced, not the space around it.
            let start = start + (written.len() - written.trim_start().len());
            let end = start + argument.len();

            if is_name(argument) {
                if !named.iter().any(|name| name == argument) {
                    named.push(argument.to_string());
                }

                continue;
            }

            if let Some(message) = read_literal(argument) {
                places.push((start, end, message));
            }
        }

        // A message kept in an array, as a repository's or a long one is,
        // is coded where the array is written.
        for name in &named {
            if let Some((start, end, message)) = array_text(source, name) {
                places.push((start, end, message));
            }
        }

        places.sort_by_key(|(start, _, _)| *start);

        let mut out = String::new();
        let mut at = 0;

        for (start, end, message) in places {
            let short = self.short(&message);

            out.push_str(&source[at..start]);
            out.push_str(&c_string(&short));
            at = end;
        }

        out.push_str(&source[at..]);
        out
    }
}

/// The name a failure message starts with, which says what failed: the
/// part before its first `: ` or ` must `, when that's a name such as
/// `Screen.fill` or `Pos`.
fn failed_name(message: &str) -> Option<&str> {
    let end = [": ", " must "]
        .iter()
        .filter_map(|after| message.find(after))
        .min()?;

    let name = &message[..end];
    let is_part = |part: &str| is_name(part);

    (name.split('.').all(is_part)).then_some(name)
}

/// Whether `text` is one C name, which is also how a Croft name is written.
fn is_name(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Where the last argument of each `CROFT_CHECK` and `croft_fail` call in
/// `source` is, outside comments, strings and the macro's own definition.
fn message_arguments(source: &str) -> Vec<(usize, usize)> {
    let bytes = source.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;

    while at < bytes.len() {
        match bytes[at] {
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                at = source[at + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |end| at + 2 + end + 2);
            }
            b'"' | b'\'' => at = past_literal(bytes, at),
            b'#' if is_line_start(bytes, at) => {
                at = source[at..].find('\n').map_or(bytes.len(), |end| at + end);
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let end = at
                    + (source[at..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')))
                        .unwrap_or(bytes.len() - at);

                if FAILING.contains(&&source[at..end]) {
                    if let Some(argument) = last_argument(source, end) {
                        found.push(argument);
                    }
                }

                at = end;
            }
            _ => at += 1,
        }
    }

    found
}

/// Whether only spaces come between the line's start and `at`.
fn is_line_start(bytes: &[u8], at: usize) -> bool {
    bytes[..at]
        .iter()
        .rev()
        .take_while(|&&byte| byte != b'\n')
        .all(|&byte| byte == b' ')
}

/// Where the string or character literal starting at `at` ends.
fn past_literal(bytes: &[u8], at: usize) -> usize {
    let quote = bytes[at];
    let mut next = at + 1;

    while next < bytes.len() {
        match bytes[next] {
            b'\\' => next += 2,
            byte if byte == quote => return next + 1,
            _ => next += 1,
        }
    }

    bytes.len()
}

/// Where the last argument of a call is, when `after` is just past the
/// name it calls.
fn last_argument(source: &str, after: usize) -> Option<(usize, usize)> {
    let bytes = source.as_bytes();
    let open = after + source[after..].find(|c: char| c != ' ')?;

    if bytes[open] != b'(' {
        return None;
    }

    let (mut depth, mut start, mut at) = (0, open + 1, open + 1);

    while at < bytes.len() {
        match bytes[at] {
            b'"' | b'\'' => {
                at = past_literal(bytes, at);
                continue;
            }
            b'(' | b'[' | b'{' => depth += 1,
            b']' | b'}' => depth -= 1,
            b')' if depth == 0 => return Some((start, at)),
            b')' => depth -= 1,
            b',' if depth == 0 => start = at + 1,
            _ => {}
        }

        at += 1;
    }

    None
}

/// The text of the `static const char` array `name` in `source`, and where
/// what it's set to is, when it's set to text.
fn array_text(source: &str, name: &str) -> Option<(usize, usize, String)> {
    let declaration = format!("static const char {name}[] = ");
    let start = source.find(&declaration)? + declaration.len();
    let end = start + source[start..].find(";\n")?;
    let value = &source[start..end];

    let text = match value.starts_with('{') {
        true => read_characters(value)?,
        false => read_literal(value)?,
    };

    Some((start, end, text))
}

/// The text of one C string literal, such as `"low <= high must hold"`.
fn read_literal(literal: &str) -> Option<String> {
    let inside = literal.strip_prefix('"')?.strip_suffix('"')?;
    let bytes = unescape(inside)?;

    String::from_utf8(bytes).ok()
}

/// The text of characters in braces ending with 0, as a long text's array
/// is written: `{ 'a', '\n', 0 }`.
fn read_characters(value: &str) -> Option<String> {
    let inside = value.trim().strip_prefix('{')?.strip_suffix('}')?;
    let mut bytes = Vec::new();

    for part in inside.split(',').map(str::trim) {
        if part == "0" {
            break;
        }

        let character = part.strip_prefix('\'')?.strip_suffix('\'')?;
        bytes.extend(unescape(character)?);
    }

    String::from_utf8(bytes).ok()
}

/// The bytes C reads `text` as, between quotes.
fn unescape(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;

    while at < bytes.len() {
        if bytes[at] != b'\\' {
            // An unescaped quote would end the literal: this is two of them.
            if bytes[at] == b'"' {
                return None;
            }

            out.push(bytes[at]);
            at += 1;
            continue;
        }

        let escaped = *bytes.get(at + 1)?;
        at += 2;

        match escaped {
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'0'..=b'7' => {
                let mut value = u32::from(escaped - b'0');
                let mut digits = 1;

                while digits < 3 && at < bytes.len() && (b'0'..=b'7').contains(&bytes[at]) {
                    value = value * 8 + u32::from(bytes[at] - b'0');
                    at += 1;
                    digits += 1;
                }

                out.push(u8::try_from(value).ok()?);
            }
            b'\\' | b'"' | b'\'' | b'?' => out.push(escaped),
            _ => return None,
        }
    }

    Some(out)
}

#[cfg(test)]
mod tests {
    use super::{failed_name, shorten, ERRORS_FILE};

    use crate::GeneratedFile;

    /// A file called `name` holding `contents`.
    fn file(name: &str, contents: &str) -> GeneratedFile {
        GeneratedFile {
            name: name.to_string(),
            contents: contents.to_string(),
        }
    }

    #[test]
    fn codes_each_message_once_in_the_order_it_comes() {
        let mut files = vec![
            file(
                "croft_runtime.c",
                "    CROFT_CHECK(b != 0, \"division by zero\");\n\
                 \x20   return croft_add_checking(a, b, CROFT_WHOLE_TOO_BIG);\n",
            ),
            file(
                "program.c",
                "    CROFT_CHECK((p_column >= 0L && p_column <= 39L), \"Screen.fill: column must satisfy Range(0, LAST_COLUMN)\");\n\
                 /* croft_fail(\"in a comment\") */\n\
                 \x20   croft_fail(\"division by zero\");\n\
                 \x20   CROFT_CHECK(f(a, \"x\"), \"Span must satisfy Ordered\");\n\
                 \x20   CROFT_CHECK((p_column >= 0L), \"Screen.fill: column must satisfy Range(0, LAST_COLUMN)\");\n",
            ),
            file(
                "croft.h",
                "#define CROFT_CHECK(condition, message) if (!(condition)) croft_fail(message)\n\
                 #define CROFT_WHOLE_TOO_BIG \"a whole number doesn't fit in 32 bits\"\n\
                 #define CROFT_DECIMAL_TOO_BIG \"a decimal doesn't fit in 32 bits\"\n",
            ),
        ];

        let errors = shorten(&mut files);

        assert_eq!(errors.name, ERRORS_FILE);
        assert_eq!(
            errors.contents,
            "E1 Screen.fill: column must satisfy Range(0, LAST_COLUMN)\n\
             E2 division by zero\n\
             E3 Span must satisfy Ordered\n\
             E4 a whole number doesn't fit in 32 bits\n"
        );

        assert_eq!(
            files[1].contents,
            "    CROFT_CHECK((p_column >= 0L && p_column <= 39L), \"E1 Screen.fill\");\n\
             /* croft_fail(\"in a comment\") */\n\
             \x20   croft_fail(\"E2\");\n\
             \x20   CROFT_CHECK(f(a, \"x\"), \"E3 Span\");\n\
             \x20   CROFT_CHECK((p_column >= 0L), \"E1 Screen.fill\");\n"
        );
        assert!(files[0]
            .contents
            .starts_with("    CROFT_CHECK(b != 0, \"E2\");\n"));
        assert!(files[2].contents.contains("croft_fail(message)"));
        assert!(files[2]
            .contents
            .contains("#define CROFT_WHOLE_TOO_BIG \"E4\"\n"));

        // Nothing uses this one, so it keeps its text and has no code.
        assert!(files[2]
            .contents
            .ends_with("#define CROFT_DECIMAL_TOO_BIG \"a decimal doesn't fit in 32 bits\"\n"));
    }

    #[test]
    fn codes_a_message_kept_in_an_array() {
        let mut files = vec![file(
            "program.c",
            "static const char key_too_long[] = \"a key for `Cargos` is longer than 8 characters: give it fewer digits\";\n\n\
             void f(void)\n{\n    CROFT_CHECK(fits, key_too_long);\n}\n",
        )];

        let errors = shorten(&mut files);

        assert_eq!(
            errors.contents,
            "E1 a key for `Cargos` is longer than 8 characters: give it fewer digits\n"
        );
        assert!(
            files[0]
                .contents
                .starts_with("static const char key_too_long[] = \"E1\";\n"),
            "{}",
            files[0].contents
        );
    }

    #[test]
    fn reads_escapes_and_character_lists() {
        let mut files = vec![file(
            "program.c",
            "static const char croft_text_0[] = {\n    'a', '\\\\', '\\n', '\\303', '\\251',\n    0\n};\n\n\
             void f(void)\n{\n    croft_fail(croft_text_0);\n    croft_fail(\"say \\\"hi\\\"\\077\");\n}\n",
        )];

        let errors = shorten(&mut files);

        assert_eq!(errors.contents, "E1 a\\\\né\nE2 say \"hi\"?\n");
    }

    #[test]
    fn names_what_failed_when_a_message_starts_with_it() {
        assert_eq!(
            failed_name("Screen.fill: column must satisfy Range(0, 39)"),
            Some("Screen.fill")
        );
        assert_eq!(failed_name("Dosage must satisfy Ordered"), Some("Dosage"));
        assert_eq!(failed_name("division by zero"), None);
        assert_eq!(
            failed_name("a key for `Cargos` is longer than 8 characters: give it fewer digits"),
            None
        );
    }
}
