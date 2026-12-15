//! Reading the generated C back, for `croft size`: the functions it
//! defines with the variables at their tops and the functions they call,
//! the variables it keeps outside any function, and the numbers it names
//! with `#define`. It reads only the shapes the generator writes, not any C.

use std::collections::{BTreeSet, HashMap};

/// Words that can start a statement, so a line starting with one is never
/// a declaration.
const STATEMENT_WORDS: [&str; 10] = [
    "return", "break", "continue", "goto", "if", "else", "for", "while", "do", "switch",
];

/// One variable declared in C, such as `croft_length order[500]`: its type
/// and the rest, with any `*` and `[...]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declaration {
    /// The type with words such as `static` and `const` left out, such as
    /// `croft_u16` or `unsigned long`.
    pub c_type: String,
    /// The name as declared, such as `order[500]` or `*from`.
    pub variable: String,
    /// Whether it's declared `static`: inside a function, that's a value
    /// kept in static storage rather than on the stack.
    pub is_static: bool,
}

/// One function the C defines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    pub name: String,
    /// The variables declared at its top.
    pub variables: Vec<Declaration>,
    /// Every name in its body written before `(`: the functions and
    /// macros it calls, each once.
    pub calls: BTreeSet<String>,
}

/// Each function the C defines, in order. A definition is a signature
/// starting at the left edge, on one line or several, then `{` alone on a
/// line, and runs to the next `}` alone on a line.
pub fn functions(c: &str) -> Vec<Function> {
    let lines: Vec<&str> = c.lines().collect();
    let mut functions = Vec::new();

    for (index, line) in lines.iter().enumerate() {
        if *line != "{" || index == 0 || !lines[index - 1].ends_with(')') {
            continue;
        }

        let start = (0..index)
            .rev()
            .find(|&at| !lines[at].starts_with(char::is_whitespace))
            .unwrap_or(0);

        let Some(name) = function_name(lines[start]) else {
            continue;
        };

        let end = (index + 1..lines.len())
            .find(|&at| lines[at] == "}")
            .unwrap_or(lines.len());

        let body = &lines[index + 1..end];

        let variables = (body.iter())
            .map_while(|line| line.strip_prefix("    ").and_then(local))
            .collect();

        functions.push(Function {
            name,
            variables,
            calls: called_names(body),
        });
    }

    functions
}

/// The variables the C keeps outside any function: lines at the left
/// edge such as `static croft_string croft_memory_keys[16];` or
/// `croft_u16 croft_event_count = 0;`, leaving out types and prototypes.
pub fn globals(c: &str) -> Vec<Declaration> {
    (c.lines())
        .filter(|line| line.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_'))
        .filter(|line| !line.starts_with("typedef") && !line.starts_with("extern"))
        .filter_map(|line| line.strip_suffix(';'))
        .filter_map(|line| {
            let declared = line.split(" = ").next().unwrap_or(line);

            if declared.contains(['(', '{', '}']) {
                return None;
            }

            declaration(declared)
        })
        .collect()
}

/// The structs and unions the C names with `typedef` at the left edge, such
/// as a task's frame: each name, whether it's a union, and its fields.
pub fn typedefs(c: &str) -> HashMap<String, (bool, Vec<Declaration>)> {
    let mut found = HashMap::new();
    let mut open: Option<(bool, Vec<Declaration>)> = None;

    for line in c.lines() {
        if line == "typedef struct {" || line == "typedef union {" {
            open = Some((line == "typedef union {", Vec::new()));
            continue;
        }

        let Some((union, fields)) = open.as_mut() else {
            continue;
        };

        if let Some(name) = (line.strip_prefix("} ")).and_then(|rest| rest.strip_suffix(';')) {
            found.insert(name.to_string(), (*union, std::mem::take(fields)));
            open = None;
            continue;
        }

        let field = (line.trim().strip_suffix(';')).and_then(declaration);
        fields.extend(field);
    }

    found
}

/// The whole numbers the C names with `#define`, such as
/// `#define CROFT_EVENT_CAPACITY 16`.
pub fn defines(c: &str) -> HashMap<String, i64> {
    (c.lines())
        .filter_map(|line| line.strip_prefix("#define "))
        .filter_map(|rest| {
            let (name, value) = rest.split_once(' ')?;
            let value = value.trim().parse::<i64>().ok()?;

            Some((name.to_string(), value))
        })
        .collect()
}

/// The name a function signature defines: `croft_event *croft_events_at(croft_u16 index)`
/// gives `croft_events_at`.
fn function_name(signature: &str) -> Option<String> {
    let (head, _) = signature.split_once('(')?;
    let name = head.split_whitespace().last()?.trim_start_matches('*');

    (!name.is_empty()).then(|| name.to_string())
}

/// One variable declared at the top of a function, from a line such as
/// `croft_u16 index;`, or nothing when the line is a statement.
fn local(line: &str) -> Option<Declaration> {
    let line = line.strip_suffix(';')?;

    if line.starts_with(char::is_whitespace) || line.contains(['(', '=', '+', '-', '.']) {
        return None;
    }

    declaration(line)
}

/// A declaration without its `;` or starting value, such as
/// `static const char *names[4]`, split into type and variable.
fn declaration(text: &str) -> Option<Declaration> {
    let is_static = text.split_whitespace().any(|word| word == "static");

    let words: Vec<&str> = (text.split_whitespace())
        .filter(|word| !matches!(*word, "static" | "const" | "volatile"))
        .collect();

    let (variable, type_words) = words.split_last()?;

    let starts_a_statement =
        (type_words.first()).is_some_and(|first| STATEMENT_WORDS.contains(first));

    if type_words.is_empty() || starts_a_statement {
        return None;
    }

    Some(Declaration {
        c_type: type_words.join(" "),
        variable: variable.to_string(),
        is_static,
    })
}

/// Every name in `body` written just before `(`, leaving out text in
/// strings, characters and comments.
fn called_names(body: &[&str]) -> BTreeSet<String> {
    let text = body.join("\n");
    let characters: Vec<char> = text.chars().collect();
    let mut names = BTreeSet::new();
    let mut at = 0;

    while at < characters.len() {
        let character = characters[at];

        if character == '"' || character == '\'' {
            at = after_quoted(&characters, at);

            continue;
        }

        if character == '/' && characters.get(at + 1) == Some(&'*') {
            at = (at + 2..characters.len().saturating_sub(1))
                .find(|&end| characters[end] == '*' && characters[end + 1] == '/')
                .map_or(characters.len(), |end| end + 2);

            continue;
        }

        if !(character.is_ascii_alphabetic() || character == '_') {
            at += 1;

            continue;
        }

        let start = at;

        while at < characters.len()
            && (characters[at].is_ascii_alphanumeric() || characters[at] == '_')
        {
            at += 1;
        }

        let next = (at..characters.len()).find(|&after| characters[after] != ' ');

        if next.is_some_and(|after| characters[after] == '(') {
            names.insert(characters[start..at].iter().collect());
        }
    }

    names
}

/// Where the string or character starting at `start` ends, just past its
/// closing quote.
fn after_quoted(characters: &[char], start: usize) -> usize {
    let quote = characters[start];
    let mut at = start + 1;

    while at < characters.len() {
        match characters[at] {
            '\\' => at += 2,
            found if found == quote => return at + 1,
            _ => at += 1,
        }
    }

    at
}

/// Tests for reading generated C.
#[cfg(test)]
mod tests {
    use super::{defines, functions, globals, typedefs, Declaration};

    /// A declaration of `variable` with type `c_type`.
    fn declared(c_type: &str, variable: &str) -> Declaration {
        Declaration {
            c_type: c_type.to_string(),
            variable: variable.to_string(),
            is_static: false,
        }
    }

    /// A declaration of `variable` with type `c_type`, kept in static
    /// storage.
    fn kept_static(c_type: &str, variable: &str) -> Declaration {
        Declaration {
            is_static: true,
            ..declared(c_type, variable)
        }
    }

    /// A function's name, the variables at its top and what it calls are
    /// read whatever it returns and however many lines its signature takes.
    #[test]
    fn reads_each_function_with_its_variables_and_calls() {
        let c = "croft_event *croft_events_at(croft_u16 index)\n{\n    return &croft_events[index];\n}\n\n\
                 void Shop_restock(croft_u8 p_day,\n    croft_bool *out)\n{\n    croft_u16 index;\n    croft_int *from;\n\n    \
                 index = croft_count(p_day);\n    puts(\"never(called)\");\n    /* skipped(x) */\n    CROFT_CHECK (index > 0, \"x\");\n}\n";

        let read = functions(c);

        assert_eq!(read.len(), 2);
        assert_eq!(read[0].name, "croft_events_at");
        assert!(read[0].variables.is_empty());
        assert!(read[0].calls.is_empty());

        assert_eq!(read[1].name, "Shop_restock");
        assert_eq!(
            read[1].variables,
            vec![
                declared("croft_u16", "index"),
                declared("croft_int", "*from")
            ]
        );
        assert_eq!(
            read[1].calls.iter().map(String::as_str).collect::<Vec<_>>(),
            vec!["CROFT_CHECK", "croft_count", "puts"]
        );
    }

    /// Variables outside functions are read with their types, leaving out
    /// prototypes, types and lines inside functions.
    #[test]
    fn reads_the_variables_kept_outside_functions() {
        let c = "#define CROFT_EVENT_CAPACITY 16\n\
                 croft_event croft_events[CROFT_EVENT_CAPACITY];\n\
                 static unsigned long croft_random_state = 0;\n\
                 static char **argument_values = 0;\n\
                 void croft_init(void);\n\
                 typedef croft_u8 croft_unit;\n\
                 void croft_init(void)\n{\n    croft_u16 local;\n}\n";

        assert_eq!(
            globals(c),
            vec![
                declared("croft_event", "croft_events[CROFT_EVENT_CAPACITY]"),
                kept_static("unsigned long", "croft_random_state"),
                kept_static("char", "**argument_values"),
            ]
        );
        assert_eq!(defines(c).get("CROFT_EVENT_CAPACITY"), Some(&16));
    }

    /// A variable a function keeps in static storage is read as one, apart
    /// from those on its stack.
    #[test]
    fn reads_a_variable_a_function_keeps_static() {
        let c = "void Shop_count(croft_int *out)\n{\n    static croft_list_int t;\n    croft_length index;\n\n    t.length = 0;\n}\n";

        assert_eq!(
            functions(c)[0].variables,
            vec![
                kept_static("croft_list_int", "t"),
                declared("croft_length", "index")
            ]
        );
    }

    /// Structs and unions written with `typedef` are read with their fields.
    #[test]
    fn reads_the_structs_and_unions_it_names() {
        let c = "typedef struct {\n    croft_u16 resume;\n    const Shop_Crate *p_crate;\n    croft_text_8 t[2];\n} Shop_pack_frame;\n\n\
                 typedef union {\n    Shop_pack_frame Shop_pack;\n} croft_task_frame;\n";

        let read = typedefs(c);

        assert_eq!(
            read["Shop_pack_frame"],
            (
                false,
                vec![
                    declared("croft_u16", "resume"),
                    declared("Shop_Crate", "*p_crate"),
                    declared("croft_text_8", "t[2]"),
                ]
            )
        );
        assert_eq!(
            read["croft_task_frame"],
            (true, vec![declared("Shop_pack_frame", "Shop_pack")])
        );
    }
}
