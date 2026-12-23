//! Naming conventions: converting a name to snake_case, checking which
//! case a name is in, and counting things in messages.

/// A count and what it counts, for messages: `1 argument`, `2 arguments`.
pub fn counted(count: impl std::fmt::Display, noun: &str) -> String {
    match count.to_string().as_str() {
        "1" => format!("1 {noun}"),
        count => format!("{count} {noun}s"),
    }
}

/// Converts `InvoiceRepository` to `invoice_repository`.
pub fn to_snake_case(name: &str) -> String {
    let mut result = String::new();
    let chars: Vec<char> = name.chars().collect();

    for (index, &c) in chars.iter().enumerate() {
        if c.is_uppercase() {
            let previous_is_lower = index > 0 && chars[index - 1].is_lowercase();
            let next_is_lower = chars.get(index + 1).is_some_and(|n| n.is_lowercase());
            let previous_is_upper = index > 0 && chars[index - 1].is_uppercase();

            if index > 0 && (previous_is_lower || (previous_is_upper && next_is_lower)) {
                result.push('_');
            }

            result.extend(c.to_lowercase());
        } else {
            result.push(c);
        }
    }

    result
}

/// Whether a name is in PascalCase: a capital first letter and no underscores.
pub fn is_pascal_case(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_uppercase()) && !name.contains('_')
}

/// Whether a name is in snake_case: lower-case letters, digits and underscores,
/// starting with a letter or an underscore.
pub fn is_snake_case(name: &str) -> bool {
    name.chars()
        .all(|c| c.is_lowercase() || c.is_ascii_digit() || c == '_')
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_lowercase() || c == '_')
}

/// Whether a name is in UPPER_SNAKE_CASE: capital letters, digits and
/// underscores, starting with a capital.
pub fn is_upper_snake_case(name: &str) -> bool {
    name.chars()
        .all(|c| c.is_uppercase() || c.is_ascii_digit() || c == '_')
        && name.chars().next().is_some_and(|c| c.is_uppercase())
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
pub fn c_identifier(name: &str) -> String {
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

/// The C name of what `context` declares as `name`, such as `screen_setup`
/// for `setup` in module `screen`: the C name codegen gives a function,
/// and the one C outside the program calls an `@extern` function by.
pub fn c_name(context: &str, name: &str) -> String {
    format!("{}_{}", c_identifier(context), c_identifier(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_to_snake_case() {
        assert_eq!(to_snake_case("InvoiceRepository"), "invoice_repository");
        assert_eq!(to_snake_case("HTTPClient"), "http_client");
        assert_eq!(to_snake_case("NonEmpty"), "non_empty");
    }

    #[test]
    fn recognises_casing() {
        assert!(is_pascal_case("Invoice"));
        assert!(!is_pascal_case("invoice"));
        assert!(is_snake_case("issue_day"));
        assert!(!is_snake_case("issueDay"));
        assert!(is_upper_snake_case("MAX_LINES"));
    }
}
