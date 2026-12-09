//! Tidying the finished C: what a build without checks uses, and conditions
//! written with one pair of brackets.

/// Whether `line` uses the C name `name`, not just as part of a longer name.
pub(crate) fn mentions(line: &str, name: &str) -> bool {
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';

    line.match_indices(name).any(|(start, _)| {
        let before = line[..start].chars().next_back();
        let after = line[start + name.len()..].chars().next();
        !before.is_some_and(is_name) && !after.is_some_and(is_name)
    })
}

/// Turns `if ((a == b))` into `if (a == b)`, which compilers prefer.
pub(super) fn tidy_condition(text: &str) -> String {
    let Some(start) = text.find("if ((") else {
        return text.to_string();
    };

    let inner = start + 4;
    let mut depth = 0;

    for (offset, c) in text[inner..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;

                if depth == 0 {
                    let close = inner + offset;

                    if text[close + 1..].starts_with(')') {
                        return format!(
                            "{}{}{}",
                            &text[..inner],
                            &text[inner + 1..close],
                            &text[close + 1..]
                        );
                    }

                    return text.to_string();
                }
            }
            _ => {}
        }
    }

    text.to_string()
}

/// The lines a build without `CROFT_CHECKS` compiles.
pub(super) fn unchecked_lines(lines: &[String]) -> Vec<&String> {
    let mut in_checks = false;
    let mut unchecked = Vec::new();

    for line in lines {
        match line.trim() {
            "#ifdef CROFT_CHECKS" => in_checks = true,
            "#endif" if in_checks => in_checks = false,
            _ if !in_checks => unchecked.push(line),
            _ => {}
        }
    }

    unchecked
}

/// Whether `line` only writes to `name`: `name = ...`, `name.field = ...`
/// or `name.items[0] = ...`, where nothing past `name` reads it.
pub(super) fn is_write_to(line: &str, name: &str) -> bool {
    let line = line.trim_start();

    let Some(rest) = line.strip_prefix(name) else {
        return false;
    };

    let Some(target_end) = rest.find(" = ") else {
        return false;
    };

    let path = &rest[..target_end];
    let is_path = |c: char| matches!(c, '.' | '_' | '[' | ']') || c.is_ascii_alphanumeric();

    (path.is_empty() || path.starts_with(['.', '[']))
        && path.chars().all(is_path)
        && !mentions(path, name)
        && !mentions(&rest[target_end + 3..], name)
}

#[cfg(test)]
mod tests {
    use super::is_write_to;

    #[test]
    fn finds_writes_to_a_variable_and_its_fields() {
        assert!(is_write_to("    t_6 = t_4;", "t_6"));
        assert!(is_write_to("    t_6.length = 2;", "t_6"));
    }

    /// A list filled item by item and never read: gcc's
    /// `-Wunused-but-set-variable` stops a `-Werror` build at it.
    #[test]
    fn finds_writes_to_the_items_of_a_list() {
        assert!(is_write_to("    t_6.items[0] = t_4.shape;", "t_6"));
        assert!(is_write_to("    t_6.items[1].as.Circle.radius = 3;", "t_6"));
    }

    #[test]
    fn finds_no_write_where_the_variable_is_read() {
        assert!(!is_write_to("    t_6 = t_6 + 1;", "t_6"));
        assert!(!is_write_to("    t_6.items[t_6.length] = 1;", "t_6"));
        assert!(!is_write_to("    croft_list_add(&t_6, 1);", "t_6"));
    }

    /// `t_60` starts with `t_6` but is another variable.
    #[test]
    fn finds_no_write_to_a_longer_name() {
        assert!(!is_write_to("    t_60 = 1;", "t_6"));
        assert!(!is_write_to("    t_6x.length = 1;", "t_6"));
    }
}
