//! Leaving out the functions of `program.c` that nothing can call: an
//! adapter operation the program never uses, with the checks of its
//! arguments and contract, or a function nothing calls. cc65 and z88dk link
//! a whole C file at once, so each of those would still cost memory on an
//! 8-bit machine, and so would any native C function it names.
//!
//! What can be called is worked out from the C itself, as `croft size`
//! works out the deepest stack. It starts from `main`, from everything
//! written outside a function and from every `@extern` function, since C
//! outside the program may call those. Then a
//! function is kept when any kept C names it, called or not. A function
//! taken as a value, such as one given for a named signature or a task's
//! step, is named where it's taken, so it's kept too, along with
//! everything it can call.

use std::collections::{HashMap, HashSet};

/// One part of `program.c`: a function, or a `static` variable on one line,
/// with the comments and blank lines just above it, and its name. Text
/// outside those has no name and is always kept.
struct Part<'s> {
    name: Option<&'s str>,
    text: String,
}

/// `source` with every function and one-line `static` variable left out
/// that nothing in `kept` or in `source` outside them names, directly or
/// through the functions it names, and the names left out. `main` is
/// always kept.
pub fn without_unused(source: &str, kept: &[&str]) -> (String, HashSet<String>) {
    let parts = split(source);

    let mut places: HashMap<&str, Vec<usize>> = HashMap::new();

    for (index, part) in parts.iter().enumerate() {
        if let Some(name) = part.name {
            places.entry(name).or_default().push(index);
        }
    }

    let mut reached = vec![false; parts.len()];
    let mut waiting: Vec<&str> = kept.to_vec();

    for (index, part) in parts.iter().enumerate() {
        if part.name.is_none_or(|name| name == "main") {
            reached[index] = true;
            waiting.push(&part.text);
        }
    }

    while let Some(text) = waiting.pop() {
        for name in names_in(text) {
            for &index in places.get(name).into_iter().flatten() {
                if !reached[index] {
                    reached[index] = true;
                    waiting.push(&parts[index].text);
                }
            }
        }
    }

    let mut out = String::new();
    let mut left_out = HashSet::new();

    for (part, reached) in parts.iter().zip(reached) {
        match (reached, part.name) {
            (true, _) => out.push_str(&part.text),
            (false, Some(name)) => {
                left_out.insert(name.to_string());
            }
            (false, None) => {}
        }
    }

    (out, left_out)
}

/// The parts of the header's `prototypes` that use what they name: every
/// one but a prototype alone on its line. A macro such as `CROFT_WAIT_FOR`
/// calls a function where the program uses it, and a block written for
/// native C with a comment, such as the scheduler's, declares functions
/// native C may call, which Croft can't see.
pub fn uses_in_prototypes(prototypes: &[String]) -> String {
    (prototypes.iter())
        .filter(|entry| entry.contains('\n') || prototype_name(entry).is_none())
        .map(|entry| format!("{entry}\n"))
        .collect()
}

/// `prototypes` without the lines declaring a function in `left_out`, so a
/// header doesn't declare a `static` function the C no longer defines.
pub fn without_prototypes(prototypes: &str, left_out: &HashSet<String>) -> String {
    let mut out = String::new();

    for line in prototypes.split_inclusive('\n') {
        let declared = prototype_name(line.trim_end_matches('\n'));

        if declared.is_some_and(|name| left_out.contains(name)) {
            continue;
        }

        out.push_str(line);
    }

    out
}

/// Splits `source` into its parts, in order. A prototype on a line of its
/// own is a part named for its function, so it's kept only with it. A
/// function starts at a line
/// that isn't indented and opens with its name and `(`, and runs on
/// indented lines until a line that is only `{`, then to a line that is
/// only `}`.
fn split(source: &str) -> Vec<Part<'_>> {
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
    let bare = |at: usize| lines[at].trim_end_matches('\n');

    let mut parts: Vec<Part<'_>> = Vec::new();
    let mut above = String::new();
    let mut in_comment = false;
    let mut at = 0;

    while at < lines.len() {
        let line = bare(at);

        // Comments and blank lines go with what comes next.
        if in_comment || line.is_empty() || line.starts_with("/*") {
            in_comment = !line.contains("*/") && (in_comment || line.starts_with("/*"));
            above.push_str(lines[at]);
            at += 1;
            continue;
        }

        if let Some(name) = static_name(line) {
            let text = std::mem::take(&mut above) + lines[at];
            parts.push(Part {
                name: Some(name),
                text,
            });
            at += 1;
            continue;
        }

        // A prototype goes with its function, and isn't a use of it.
        if let Some(name) = prototype_name(line) {
            let text = std::mem::take(&mut above) + lines[at];
            parts.push(Part {
                name: Some(name),
                text,
            });
            at += 1;
            continue;
        }

        if let Some((name, end)) = function_at(&lines, at) {
            let mut text = std::mem::take(&mut above);
            text.extend(lines[at..=end].iter().copied());
            parts.push(Part {
                name: Some(name),
                text,
            });
            at = end + 1;
            continue;
        }

        let text = std::mem::take(&mut above) + lines[at];

        match parts.last_mut() {
            Some(Part {
                name: None,
                text: before,
            }) => before.push_str(&text),
            _ => parts.push(Part { name: None, text }),
        }

        at += 1;
    }

    if !above.is_empty() {
        parts.push(Part {
            name: None,
            text: above,
        });
    }

    parts
}

/// The name of the function whose definition starts at line `start` of
/// `lines`, and the line of its closing `}`, if one starts there.
fn function_at<'s>(lines: &[&'s str], start: usize) -> Option<(&'s str, usize)> {
    let bare = |at: usize| lines[at].trim_end_matches('\n');
    let first = bare(start);

    if first.starts_with([' ', '\t', '#', '}']) || first.ends_with(';') {
        return None;
    }

    let name = name_before_bracket(first)?;

    // The signature may go on over indented lines, then `{` alone.
    let mut open = start + 1;

    while open < lines.len() && bare(open).starts_with([' ', '\t']) {
        open += 1;
    }

    if open >= lines.len() || bare(open) != "{" || !bare(open - 1).ends_with(')') {
        return None;
    }

    let end = (open + 1..lines.len()).find(|&at| bare(at) == "}")?;

    Some((name, end))
}

/// The name of a variable declared `static` on one line, such as
/// `croft_memory_keys` in `static croft_string croft_memory_keys[4];`.
fn static_name(line: &str) -> Option<&str> {
    let declared = line.strip_prefix("static ")?.strip_suffix(';')?;
    let declared = declared.split_once(" =").map_or(declared, |(left, _)| left);

    if declared.contains('(') {
        return None;
    }

    let declared = declared.split_once('[').map_or(declared, |(left, _)| left);
    let name = declared.rsplit([' ', '*']).next()?;

    (!name.is_empty()).then_some(name)
}

/// The name a prototype such as `void f(int a);` declares, if the line is
/// one.
fn prototype_name(line: &str) -> Option<&str> {
    if line.starts_with([' ', '\t', '#', '/', '*', '}']) || !line.ends_with(");") {
        return None;
    }

    if line.starts_with("typedef ") {
        return None;
    }

    name_before_bracket(line)
}

/// The name just before the first `(` of `line`, as in a function's
/// signature, but not in `void (*f)(void)`.
fn name_before_bracket(line: &str) -> Option<&str> {
    let before = &line[..line.find('(')?];
    let name = before.rsplit([' ', '*']).next()?;
    let is_name = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');

    is_name.then_some(name)
}

/// Every C name written in `text`.
fn names_in(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
}

/// Tests for leaving out functions nothing calls.
#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{without_prototypes, without_unused};

    /// A small program: `main` calls `used`, which calls `helper`; nothing
    /// calls `unused`, and only `unused` reads `message`.
    const SOURCE: &str = "croft_int counter;\nstatic void helper(void);\nvoid unused(void);\n\n/* Used by `used`. */\nstatic void helper(void)\n{\n    counter++;\n}\n\nvoid used(int a,\n    int b)\n{\n    helper();\n}\n\nstatic const char message[] = \"never\";\n\n/* Never called. */\nvoid unused(void)\n{\n    croft_fail(message);\n}\n\nint main(int argc, char **argv)\n{\n    used(1, 2);\n    return 0;\n}\n";

    /// A function `main` reaches is kept, through others too, with what's
    /// outside every function; one nothing names is left out, with its
    /// comment and the `static` only it reads.
    #[test]
    fn leaves_out_functions_main_never_reaches() {
        let (kept, left_out) = without_unused(SOURCE, &[]);

        assert_eq!(
            kept,
            "croft_int counter;\nstatic void helper(void);\n\n/* Used by `used`. */\nstatic void helper(void)\n{\n    counter++;\n}\n\nvoid used(int a,\n    int b)\n{\n    helper();\n}\n\nint main(int argc, char **argv)\n{\n    used(1, 2);\n    return 0;\n}\n"
        );
        assert_eq!(
            left_out,
            HashSet::from(["unused".to_string(), "message".to_string()])
        );
    }

    /// A function named anywhere outside a function, or in the other text
    /// given, such as a macro, is kept, as one taken as a value would be.
    #[test]
    fn keeps_a_function_named_outside_any_function() {
        let table = format!("{SOURCE}\nvoid (*table[1])(void) = {{ unused }};\n");
        let (kept, left_out) = without_unused(&table, &[]);

        assert!(kept.contains("void unused(void)\n"), "{kept}");
        assert!(left_out.is_empty());

        let (kept, _) = without_unused(SOURCE, &["#define CALL_IT unused()"]);
        assert!(kept.contains("void unused(void)\n"), "{kept}");
    }

    /// A prototype alone on its line isn't a use of the function, but a
    /// macro or a block written for native C is.
    #[test]
    fn counts_macros_and_blocks_for_native_c_as_uses() {
        let prototypes = [
            "void unused(void);".to_string(),
            "#define CALL_IT() helper()".to_string(),
            "/* For native C. */\nvoid used(int a, int b);".to_string(),
        ];

        assert_eq!(
            super::uses_in_prototypes(&prototypes),
            "#define CALL_IT() helper()\n/* For native C. */\nvoid used(int a, int b);\n"
        );
    }

    /// The header's prototypes lose the lines for functions left out.
    #[test]
    fn leaves_out_the_prototypes_of_functions_left_out() {
        let left_out = HashSet::from(["unused".to_string()]);
        let prototypes = "void used(int a, int b);\nvoid unused(void);\nstatic int kept(void);\n";

        assert_eq!(
            without_prototypes(prototypes, &left_out),
            "void used(int a, int b);\nstatic int kept(void);\n"
        );
    }

    /// A call to a native is marked until the C is finished, so a function
    /// of Croft's own that has the native's name, such as an adapter
    /// written where it's called, isn't kept by that call.
    #[test]
    fn keeps_no_function_for_a_native_of_its_name() {
        let source = "void screen_clear(croft_int p_color, croft_unit *out)\n{\n    croft_native__screen_clear(p_color);\n}\n\nint main(int argc, char **argv)\n{\n    croft_native__screen_clear(255);\n    return 0;\n}\n";

        let (kept, left_out) = without_unused(source, &[]);

        assert!(!kept.contains("void screen_clear("), "{kept}");
        assert_eq!(left_out, HashSet::from(["screen_clear".to_string()]));
    }
}
