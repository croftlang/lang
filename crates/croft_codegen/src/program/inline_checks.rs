//! Check functions written into the one place that calls them. Every check
//! of a function's arguments, an adapter operation's contract or a value's
//! fields is first written as a function of its own (`croft_check_` and a
//! name), since several places may call it. Once the program is put
//! together and the functions nothing calls are left out, a check that's
//! called from just one place is written there instead, as lines of the
//! function that calls it. On the Z80 that saves the call and the function's
//! own start and end, about 40 bytes each, and the check runs the same way.
//!
//! Where an argument just names a place, such as `p_a` or `&v_pos`, the
//! check reads it in place of the parameter, a number converted to the
//! parameter's C type as the call did. Any other argument is worked out
//! once into a variable named and typed as the parameter, at the start of
//! a block around the check's lines. A check is left as a function when its
//! body has a `return`, or when an argument names one of the check's own
//! variables.

use std::collections::HashSet;

use croft_analysis::Type;

use crate::names::c_parameter;
use crate::Generator;

/// A check function's parameter.
#[derive(Clone, Debug)]
pub struct CheckParameter {
    /// Its C name, such as `p_a`.
    pub name: String,
    /// How the check declares it: `croft_int p_a` or `const A_Pos *p_value`.
    pub declared: String,
    /// Whether it's passed as it is, a number or other plain value, so an
    /// argument naming a place may be converted to its C type.
    pub number: bool,
}

impl<'a> Generator<'a> {
    /// Notes how a check function's parameters are declared, for
    /// `inline_checks`.
    pub(crate) fn note_check_parameters(&self, name: &str, parameters: &[(String, Type)]) {
        let declared = self.parameter_list(parameters);

        let noted: Vec<CheckParameter> = (declared.iter().zip(parameters))
            .map(|(written, (parameter, ty))| CheckParameter {
                name: c_parameter(parameter),
                declared: written.clone(),
                number: self.is_scalar(ty),
            })
            .collect();

        (self.check_parameters.borrow_mut()).insert(name.to_string(), noted);
    }

    /// `source`, `program.c` with every function it keeps, with each check
    /// function that one place calls written in that place instead, and
    /// `prototypes`, the check functions' prototypes, without theirs.
    pub fn inline_checks(&self, source: &str, prototypes: &str) -> (String, String) {
        let mut source = source.to_string();
        let mut inlined = HashSet::new();
        let checks = self.checks.borrow();

        for (prototype, _) in checks.iter() {
            let signature = prototype.trim_end_matches(';');

            let Some(name) = check_name(signature) else {
                continue;
            };

            let parameters = self.check_parameters.borrow();

            let Some(parameters) = parameters.get(name) else {
                continue;
            };

            if let Some(written) = inline_check(&source, signature, name, parameters) {
                source = written;
                inlined.insert(prototype.as_str());
            }
        }

        let prototypes: String = (prototypes.split_inclusive('\n'))
            .filter(|line| !inlined.contains(line.trim_end()))
            .collect();

        // No check functions left, so no blank line after them.
        let prototypes = match prototypes.trim().is_empty() {
            true => String::new(),
            false => prototypes,
        };

        (source, prototypes)
    }
}

/// The name a check function's signature gives it: `croft_check_X` in
/// `void croft_check_X(croft_int p_a)`.
fn check_name(signature: &str) -> Option<&str> {
    let before = signature.split('(').next()?;
    before.rsplit(' ').next()
}

/// `source` with the check function `name`, whose signature is `signature`,
/// written in the one place that calls it, or `None` when it can't be.
fn inline_check(
    source: &str,
    signature: &str,
    name: &str,
    parameters: &[CheckParameter],
) -> Option<String> {
    let start = format!("{signature}\n{{\n");
    let at = source.find(&start)?;

    if at > 0 && !source[..at].ends_with('\n') {
        return None;
    }

    let body_start = at + start.len();
    let body_end = body_start + source[body_start..].find("\n}\n")? + 1;
    let mut end = body_end + "}\n".len();

    if source[end..].starts_with('\n') {
        end += 1;
    }

    let body = &source[body_start..body_end];
    let rest = format!("{}{}", &source[..at], &source[end..]);

    // The definition is gone, so the one call left is the only mention.
    if count_name(&rest, name) != 1 {
        return None;
    }

    let call_at = find_name(&rest, name)?;
    let line_start = rest[..call_at].rfind('\n').map_or(0, |found| found + 1);
    let line_end = rest[call_at..]
        .find('\n')
        .map_or(rest.len(), |found| call_at + found);
    let indent = &rest[line_start..call_at];

    if !indent.chars().all(|c| c == ' ') {
        return None;
    }

    let call = &rest[call_at..line_end];
    let arguments = call
        .strip_prefix(name)?
        .strip_prefix('(')?
        .strip_suffix(");")?;
    let arguments = split_arguments(arguments)?;

    if arguments.len() != parameters.len() {
        return None;
    }

    // A name the caller passes only to the check, which doesn't read it,
    // is still marked as used, as the check's own parameter was.
    let caller_start = rest[..line_start].rfind("\n{\n").unwrap_or(0);
    let caller_end = rest[line_end..]
        .find("\n}\n")
        .map_or(rest.len(), |at| line_end + at);
    let caller = format!(
        "{}{}",
        &rest[caller_start..line_start],
        &rest[line_end..caller_end]
    );

    let marked: Vec<&str> = (arguments.iter())
        .filter(|argument| is_name(argument) && count_name(&caller, argument) == 0)
        .map(String::as_str)
        .collect();

    // A name the caller declares in the parameter's own C type needs no
    // conversion.
    let signature_start = rest[..caller_start].rfind('\n').map_or(0, |at| at + 1);
    let declarations = &rest[signature_start..line_start];

    let converted: Vec<bool> = (parameters.iter().zip(&arguments))
        .map(|(parameter, argument)| {
            let c_type = parameter.declared.strip_suffix(parameter.name.as_str());
            let declared = c_type.and_then(|_| declared_type(declarations, argument));

            parameter.number && declared != c_type.map(str::trim)
        })
        .collect();

    let passing = Passing {
        parameters,
        arguments: &arguments,
        marked: &marked,
        converted: &converted,
    };

    let (lines, declares) = written_lines(body, &passing)?;

    let before = rest[..line_start].trim_end();
    let unbraced = before.ends_with(')') || before.ends_with("else");

    let wrapped = declares || (unbraced && lines.len() != 1);

    let mut written = String::new();

    if wrapped {
        written.push_str(&format!("{indent}{{\n"));
    }

    for line in &lines {
        // Each line of a check's body starts one level in.
        let line = line.strip_prefix("    ").unwrap_or(line);
        let inner = if wrapped { "    " } else { "" };
        written.push_str(&format!("{indent}{inner}{line}\n"));
    }

    if wrapped {
        written.push_str(&format!("{indent}}}\n"));
    }

    let after = (line_end + 1).min(rest.len());

    Some(format!(
        "{}{written}{}",
        &rest[..line_start],
        &rest[after..]
    ))
}

/// How a call passes a check its arguments.
struct Passing<'p> {
    /// The check's parameters.
    parameters: &'p [CheckParameter],
    /// The argument given for each.
    arguments: &'p [String],
    /// The names among them the caller reads nowhere else.
    marked: &'p [&'p str],
    /// Whether each argument is converted to its parameter's C type.
    converted: &'p [bool],
}

/// The C type `declarations`, a function's signature and the lines that
/// declare its variables, give `place`, a plain C name or what a pointer
/// such as `(*out)` points to, if they do.
fn declared_type<'d>(declarations: &'d str, place: &str) -> Option<&'d str> {
    if let Some(pointer) = place.strip_prefix("(*").and_then(|p| p.strip_suffix(')')) {
        let c_type = declared_type(declarations, pointer)?;
        return c_type.strip_suffix('*').map(str::trim);
    }

    if !is_name(place) {
        return None;
    }

    let mut parts = declarations.split(['(', ')', ',', ';', '\n']);

    parts.find_map(|part| {
        let part = part.trim();
        let c_type = part.strip_suffix(place)?;

        let whole = c_type.ends_with(' ') || c_type.ends_with('*');
        (whole && !c_type.trim().is_empty()).then(|| c_type.trim())
    })
}

/// The lines of a check's `body` as the call to it would run them, each
/// parameter replaced by its argument or declared and given it, and whether
/// they start with declarations. `None` when that can't be done the same
/// way.
fn written_lines(body: &str, passing: &Passing) -> Option<(Vec<String>, bool)> {
    let &Passing {
        parameters,
        arguments,
        marked,
        converted,
    } = passing;

    let (mut declared, statements) = split_declarations(body)?;

    // Each argument that isn't just a name is given to its parameter after
    // every declaration, not in it: cc65 can't start a struct, such as a
    // croft_bytes_view, from a call.
    let passed: Vec<_> = (parameters.iter().zip(arguments))
        .filter(|(parameter, argument)| **argument != parameter.name && !names_a_place(argument))
        .collect();

    let given: Vec<String> = (passed.iter())
        .map(|(parameter, _)| format!("    {};", parameter.declared))
        .collect();

    let assigned: Vec<String> = (passed.iter())
        .map(|(parameter, argument)| format!("    {} = {argument};", parameter.name))
        .collect();

    let mut declared_names: Vec<&str> = declared.iter().filter_map(|d| declared_name(d)).collect();

    declared_names.extend(
        (parameters.iter().zip(arguments))
            .filter(|(parameter, argument)| {
                **argument != parameter.name && !names_a_place(argument)
            })
            .map(|(parameter, _)| parameter.name.as_str()),
    );

    // A declaration of the check's own would hide an argument it reads.
    let hidden = arguments
        .iter()
        .any(|argument| (declared_names.iter()).any(|declared| count_name(argument, declared) > 0));

    let jumps = ["return", "goto", "case", "default"];

    if hidden || jumps.iter().any(|word| count_name(body, word) > 0) {
        return None;
    }

    let replacements: Vec<(&str, String)> = (parameters.iter().zip(arguments).zip(converted))
        .filter(|((parameter, argument), _)| {
            **argument != parameter.name && names_a_place(argument)
        })
        .map(|((parameter, argument), converted)| {
            let c_type = parameter.declared.strip_suffix(parameter.name.as_str());

            let passed = match c_type {
                Some(c_type) if *converted => format!("(({}) ({argument}))", c_type.trim()),
                _ if is_name(argument) => argument.clone(),
                _ => format!("({argument})"),
            };

            (parameter.name.as_str(), passed)
        })
        .collect();

    // The check marks a parameter it doesn't read as used.
    let unused_parameter = |line: &str| {
        (parameters.iter().zip(arguments)).any(|(parameter, argument)| {
            line.trim() == format!("(void) {};", parameter.name)
                && !marked.contains(&argument.as_str())
        })
    };

    let declares = !declared.is_empty() || !given.is_empty();
    let mut lines: Vec<String> = given;

    lines.extend(declared.drain(..).map(str::to_string));
    lines.extend(assigned);

    lines.extend(
        (statements.iter())
            .filter(|line| !line.trim().is_empty() && !unused_parameter(line))
            .map(|line| replace_names(line, &replacements)),
    );

    Some((lines, declares))
}

/// The declarations a check's `body` starts with, before the blank line
/// that ends them, and the lines after them. `None` when what comes before
/// the first blank line isn't all declarations.
fn split_declarations(body: &str) -> Option<(Vec<&str>, Vec<&str>)> {
    let lines: Vec<&str> = body.lines().collect();

    let Some(blank) = lines.iter().position(|line| line.trim().is_empty()) else {
        return Some((Vec::new(), lines));
    };

    let declared = &lines[..blank];

    if !declared.iter().all(|line| declared_name(line).is_some()) {
        return None;
    }

    Some((declared.to_vec(), lines[blank + 1..].to_vec()))
}

/// The name a declaration line such as `    croft_int t;` or
/// `    croft_length order[16];` declares, when it is one.
fn declared_name(line: &str) -> Option<&str> {
    let line = line.trim().strip_suffix(';')?;
    let before_length = line.split('[').next()?;

    if line.contains(['(', '=']) || !before_length.contains(' ') {
        return None;
    }

    let name = before_length.rsplit([' ', '*']).next()?;

    is_name(name).then_some(name)
}

/// Splits the text between a call's brackets into its arguments, or `None`
/// when they hold a string or character literal.
fn split_arguments(text: &str) -> Option<Vec<String>> {
    if text.contains(['"', '\'']) {
        return None;
    }

    if text.trim().is_empty() {
        return Some(Vec::new());
    }

    let (mut arguments, mut depth, mut current) = (Vec::new(), 0i32, String::new());

    for c in text.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                arguments.push(current.trim().to_string());
                current.clear();
                continue;
            }
            _ => {}
        }

        current.push(c);
    }

    arguments.push(current.trim().to_string());

    Some(arguments)
}

/// Whether an argument only names a place, such as `p_a`, `&v_pos`,
/// `(*out)` or `f->t_2.items[v_i]`, so reading it again gives the same
/// value and does nothing else.
fn names_a_place(argument: &str) -> bool {
    let allowed = |c: char| c.is_ascii_alphanumeric() || " _&*()[]->.".contains(c);

    if argument.is_empty() || !argument.chars().all(allowed) {
        return false;
    }

    if argument.contains("--") || argument.contains("++") {
        return false;
    }

    // A name followed by `(` calls a function, or is a cast.
    let bytes = argument.as_bytes();

    !(1..bytes.len()).any(|at| {
        bytes[at] == b'('
            && argument[..at]
                .trim_end()
                .ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// Whether `text` is one C name.
fn is_name(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `line` with every C name in `replacements` replaced by the text given
/// with it, outside string and character literals.
fn replace_names(line: &str, replacements: &[(&str, String)]) -> String {
    let mut out = String::new();
    let mut chars = line.char_indices().peekable();

    while let Some((at, c)) = chars.next() {
        if c == '"' || c == '\'' {
            out.push(c);

            while let Some((_, inside)) = chars.next() {
                out.push(inside);

                if inside == '\\' {
                    if let Some((_, escaped)) = chars.next() {
                        out.push(escaped);
                    }
                } else if inside == c {
                    break;
                }
            }

            continue;
        }

        if c.is_ascii_alphabetic() || c == '_' {
            let mut end = at + c.len_utf8();

            while let Some(&(next, more)) = chars.peek() {
                if !(more.is_ascii_alphanumeric() || more == '_') {
                    break;
                }

                end = next + more.len_utf8();
                chars.next();
            }

            let word = &line[at..end];

            match replacements.iter().find(|(name, _)| *name == word) {
                Some((_, with)) => out.push_str(with),
                None => out.push_str(word),
            }

            continue;
        }

        out.push(c);
    }

    out
}

/// Where `name` is first written in `text` as a whole C name.
fn find_name(text: &str, name: &str) -> Option<usize> {
    name_places(text, name).next()
}

/// How many times `name` is written in `text` as a whole C name.
fn count_name(text: &str, name: &str) -> usize {
    name_places(text, name).count()
}

/// Each place `name` is written in `text` as a whole C name.
fn name_places<'t>(text: &'t str, name: &'t str) -> impl Iterator<Item = usize> + 't {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';

    text.match_indices(name)
        .filter(move |(at, _)| {
            let before = text[..*at].chars().next_back();
            let after = text[at + name.len()..].chars().next();

            !before.is_some_and(is_part) && !after.is_some_and(is_part)
        })
        .map(|(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::{inline_check, names_a_place, replace_names, CheckParameter};

    /// A parameter declared as `declared`, named by its last word.
    fn parameter(declared: &str, number: bool) -> CheckParameter {
        let name = declared.rsplit([' ', '*']).next().unwrap_or_default();

        CheckParameter {
            name: name.to_string(),
            declared: declared.to_string(),
            number,
        }
    }

    #[test]
    fn writes_a_check_where_it_is_called() {
        let source = "void croft_check_A_f(croft_int p_a, croft_int p_b)\n{\n    (void) p_b;\n    CROFT_CHECK((p_a >= 0L), \"f: a must satisfy Range(0, 9)\");\n}\n\n\
                      void A_f(croft_int p_a, croft_int p_b, croft_int *out)\n{\n    croft_check_A_f(p_a, p_b);\n    (*out) = p_a;\n}\n\n";

        let parameters = [
            parameter("croft_int p_a", true),
            parameter("croft_int p_b", true),
        ];

        let written = inline_check(
            source,
            "void croft_check_A_f(croft_int p_a, croft_int p_b)",
            "croft_check_A_f",
            &parameters,
        );

        assert_eq!(
            written.as_deref(),
            Some(
                "void A_f(croft_int p_a, croft_int p_b, croft_int *out)\n{\n    (void) p_b;\n    CROFT_CHECK((p_a >= 0L), \"f: a must satisfy Range(0, 9)\");\n    (*out) = p_a;\n}\n\n"
            )
        );
    }

    #[test]
    fn keeps_a_check_two_places_call() {
        let source = "void croft_check_A_f(croft_int p_a)\n{\n    CROFT_CHECK((p_a >= 0L), \"f\");\n}\n\n\
                      void A_g(void)\n{\n    croft_check_A_f(v_x);\n    croft_check_A_f(v_y);\n}\n\n";

        let parameters = [parameter("croft_int p_a", true)];

        assert_eq!(
            inline_check(
                source,
                "void croft_check_A_f(croft_int p_a)",
                "croft_check_A_f",
                &parameters
            ),
            None
        );
    }

    #[test]
    fn converts_a_number_and_reads_through_a_pointer() {
        let source = "void croft_check_A_f(croft_int p_a, const A_Pos *p_value)\n{\n    croft_int t;\n\n    t = p_value->x;\n    CROFT_CHECK((p_a >= t), \"p_a\");\n}\n\n\
                      void A_g(void)\n{\n    if (v_x)\n        croft_check_A_f(v_n, &v_pos);\n}\n\n";

        let parameters = [
            parameter("croft_int p_a", true),
            parameter("const A_Pos *p_value", false),
        ];

        let written = inline_check(
            source,
            "void croft_check_A_f(croft_int p_a, const A_Pos *p_value)",
            "croft_check_A_f",
            &parameters,
        );

        assert_eq!(
            written.as_deref(),
            Some(
                "void A_g(void)\n{\n    if (v_x)\n        {\n            croft_int t;\n            t = (&v_pos)->x;\n            CROFT_CHECK((((croft_int) (v_n)) >= t), \"p_a\");\n        }\n}\n\n"
            )
        );
    }

    // Declared first and given its value after, since cc65 can't start a
    // struct from a call.
    #[test]
    fn works_out_an_argument_once() {
        let source = "void croft_check_A_f(croft_bytes_view p_result)\n{\n    CROFT_CHECK((p_result.length >= 8 && p_result.length <= 8), \"f\");\n}\n\n\
                      void A_f(croft_bytes_8 *out)\n{\n    croft_check_A_f(CROFT_BYTES_VIEW((*out)));\n}\n\n";

        let parameters = [parameter("croft_bytes_view p_result", false)];

        let written = inline_check(
            source,
            "void croft_check_A_f(croft_bytes_view p_result)",
            "croft_check_A_f",
            &parameters,
        );

        assert_eq!(
            written.as_deref(),
            Some(
                "void A_f(croft_bytes_8 *out)\n{\n    {\n        croft_bytes_view p_result;\n        p_result = CROFT_BYTES_VIEW((*out));\n        CROFT_CHECK((p_result.length >= 8 && p_result.length <= 8), \"f\");\n    }\n}\n\n"
            )
        );
    }

    #[test]
    fn tells_a_place_from_a_call() {
        assert!(names_a_place("&(*out)"));
        assert!(names_a_place("f->t_2.items[v_i]"));
        assert!(!names_a_place("A_f(v_x)"));
        assert!(!names_a_place("v_x++"));
    }

    #[test]
    fn leaves_text_in_quotes_alone() {
        let replaced = replace_names(
            "CROFT_CHECK(p_a > 0, \"p_a must be \\\"p_a\\\"\");",
            &[("p_a", "v_x".to_string())],
        );

        assert_eq!(
            replaced,
            "CROFT_CHECK(v_x > 0, \"p_a must be \\\"p_a\\\"\");"
        );
    }
}
