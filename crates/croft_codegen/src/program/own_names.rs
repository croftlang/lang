//! Keeping Croft's own C names clear of the user's. program.c includes the
//! headers beside the adapters' C that declare a native the program calls,
//! and calls each native by its real name, so a C name Croft makes from the
//! program's own names can be one the user's C declares too: the adapter
//! `setup` in module `screen` is `screen_setup`, the name of the native it
//! calls. Then C sees two different things under one name and won't build,
//! or, for a macro, quietly takes the header's.
//!
//! So when the C is finished, each name Croft's own C declares that a
//! header it includes also declares, or that names a native the program
//! calls, is given another: `croft_own_` in front (`croft_own_screen_setup`),
//! which no Croft name gives and no user's C should need. Calls to natives
//! are written with a mark until then (`natives::MARK`), so they keep the
//! native's name. Left as they are: names starting with `croft_` or
//! `CROFT_`, which are the runtime's and its native C's to share, `main`,
//! and every `@extern` function, whose C name is the one C outside the
//! program calls it by (`croft check` reports a header declaring one).

use std::collections::{BTreeMap, BTreeSet, HashSet};

use croft_analysis::native::declared_names;

use super::natives::MARK;

/// What each of Croft's own C names that meets a name in `declared` is
/// given instead, from the names `own` declares (program.h and program.c).
/// `extern_names` holds the C names of the `@extern` functions, and `seen`
/// everything else the C holds, so no new name meets one there.
pub fn own_names(
    own: &[&str],
    declared: &BTreeSet<String>,
    extern_names: &[&str],
    seen: &[&str],
) -> BTreeMap<String, String> {
    let mut renamed = BTreeMap::new();

    if declared.is_empty() {
        return renamed;
    }

    let mut taken: HashSet<String> = (own.iter().chain(seen))
        .flat_map(|text| names_in(text))
        .collect();

    taken.extend(declared.iter().cloned());

    let mut clashing: Vec<String> = (own.iter())
        .flat_map(|text| declared_names(text))
        .filter(|name| declared.contains(name))
        .filter(|name| !is_left_alone(name) && !extern_names.contains(&name.as_str()))
        .collect();

    clashing.sort();
    clashing.dedup();

    for name in clashing {
        let mut new = format!("croft_own_{name}");
        let mut count = 2;

        while taken.contains(&new) {
            new = format!("croft_own_{name}_{count}");
            count += 1;
        }

        taken.insert(new.clone());
        renamed.insert(name, new);
    }

    renamed
}

/// A name that keeps its C name whatever a header declares: one of the
/// runtime's, which its native C shares on purpose, or `main`.
fn is_left_alone(name: &str) -> bool {
    name == "main" || name.starts_with("croft_") || name.starts_with("CROFT_")
}

/// `text` with each name in `renamed` given its new name and each marked
/// call to a native its native's name, outside comments, strings and
/// character constants.
pub fn renamed(text: &str, renamed: &BTreeMap<String, String>) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;

    while at < bytes.len() {
        let byte = bytes[at];
        let start = at;

        match (byte, bytes.get(at + 1)) {
            (b'/', Some(b'*')) => {
                at = text[at + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |end| at + 2 + end + 2);
            }
            (b'/', Some(b'/')) => {
                at = text[at..].find('\n').map_or(bytes.len(), |end| at + end);
            }
            (b'"' | b'\'', _) => {
                at += 1;

                while at < bytes.len() && bytes[at] != byte && bytes[at] != b'\n' {
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }

                at = (at + 1).min(bytes.len());
            }
            (byte, _) if byte.is_ascii_alphabetic() || byte == b'_' => {
                while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') {
                    at += 1;
                }

                let name = &text[start..at];

                match (name.strip_prefix(MARK), renamed.get(name)) {
                    (Some(native), _) => out.push_str(native),
                    (None, Some(new)) => out.push_str(new),
                    (None, None) => out.push_str(name),
                }

                continue;
            }
            // A number, with any letters it has, such as `0x1F` or `10UL`.
            (byte, _) if byte.is_ascii_digit() => {
                while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') {
                    at += 1;
                }
            }
            _ => at += text[at..].chars().next().map_or(1, char::len_utf8),
        }

        out.push_str(&text[start..at.min(bytes.len())]);
    }

    out
}

/// Each name in `text`.
fn names_in(text: &str) -> impl Iterator<Item = String> + '_ {
    (text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')))
        .filter(|word| word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'))
        .map(str::to_string)
}

/// Which of Croft's names are given another, and how the C is rewritten.
#[cfg(test)]
mod tests {
    use super::*;

    /// The names the user's C declares, for these tests.
    fn declared(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    /// A name Croft's C declares that the user's does too is given
    /// another, and one it only uses, the runtime's, `main` and an
    /// `@extern` function's keep theirs.
    #[test]
    fn renames_only_what_croft_declares_that_the_user_does_too() {
        let header = "typedef croft_u8 screen_Speed;\n#define screen_WIDTH (256)\nvoid screen_setup(croft_string_view p_name, croft_unit *out);\nvoid game_tick(croft_unit *out);\nvoid croft_init(void);\n";
        let program = "croft_int screen_count = 0;\n\nint main(int argc, char **argv)\n{\n    memcpy(s, t, 1);\n    return 0;\n}\n";

        let names = own_names(
            &[header, program],
            &declared(&[
                "screen_Speed",
                "screen_WIDTH",
                "screen_setup",
                "screen_count",
                "game_tick",
                "croft_init",
                "main",
                "memcpy",
                "screen_unused",
            ]),
            &["game_tick"],
            &[],
        );

        let expected: Vec<(&str, &str)> = vec![
            ("screen_Speed", "croft_own_screen_Speed"),
            ("screen_WIDTH", "croft_own_screen_WIDTH"),
            ("screen_count", "croft_own_screen_count"),
            ("screen_setup", "croft_own_screen_setup"),
        ];

        let names: Vec<(&str, &str)> = (names.iter())
            .map(|(name, new)| (name.as_str(), new.as_str()))
            .collect();

        assert_eq!(names, expected);
    }

    /// A new name never meets one the C already has.
    #[test]
    fn picks_a_new_name_the_c_has_nowhere() {
        let names = own_names(
            &["void screen_setup(void);\nvoid croft_own_screen_setup(void);\n"],
            &declared(&["screen_setup"]),
            &[],
            &["croft_own_screen_setup_2"],
        );

        assert_eq!(names["screen_setup"], "croft_own_screen_setup_3");
    }

    /// Croft's own name is renamed in code, a marked call keeps the
    /// native's name, and comments, strings, longer names and numbers are
    /// left as they are.
    #[test]
    fn renames_croft_names_and_unmarks_natives() {
        let names = BTreeMap::from([(
            "screen_setup".to_string(),
            "croft_own_screen_setup".to_string(),
        )]);

        let text = "void screen_setup(croft_string_view p_name, croft_unit *out)\n{\n    /* screen_setup */\n    croft_fail(\"screen_setup failed\");\n    croft_native__screen_setup(s, 'x', 0x1F);\n    screen_setup_more = 10UL;\n    CROFT_USES_screen_setup;\n}\n";

        assert_eq!(
            renamed(text, &names),
            "void croft_own_screen_setup(croft_string_view p_name, croft_unit *out)\n{\n    /* screen_setup */\n    croft_fail(\"screen_setup failed\");\n    screen_setup(s, 'x', 0x1F);\n    screen_setup_more = 10UL;\n    CROFT_USES_screen_setup;\n}\n"
        );
    }
}
