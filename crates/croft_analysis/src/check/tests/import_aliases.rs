//! Terms imported under another name, in any case: `import { Parser as parser }`.

use super::{assert_error, errors};

/// A `Parsing` context exporting a service, an enum and an error, and a
/// `Reading` context importing them with `imports` and running `body`.
fn reading(imports: &str, body: &str) -> String {
    format!(
        "context Parsing {{\n\
         export {{ Parser, Direction, Unreadable }}\n\
         enum Direction {{ North, South }}\n\
         error Unreadable\n\
         service Parser {{\n export {{ count }}\n fn count(text: String): Int = text.length()\n}}\n\
         }}\n\
         context Reading {{\n\
         import {{ {imports} }} from Parsing\n\
         {body}\n\
         }}"
    )
}

#[test]
fn calls_a_service_imported_under_a_lowercase_name() {
    let source = reading(
        "Parser as parser",
        "service Counts {\n fn three(): Int = parser.count(\"abc\")\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn uses_an_enum_imported_under_a_lowercase_name() {
    let source = reading(
        "Direction as direction",
        "fn first(): direction = direction.North\n\
         fn is_north(way: direction): Bool = match way {\n\
         direction.North -> true\n\
         direction.South -> false\n\
         }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn uses_an_error_imported_under_a_lowercase_name() {
    let source = reading(
        "Unreadable as unreadable",
        "fn read(): Result<Int, unreadable> = Err(unreadable)",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn reads_a_local_before_a_term_of_the_same_name() {
    let source = reading(
        "Parser as parser",
        "fn size(): Int = {\n let parser = \"abc\"\n parser.length()\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn still_says_a_lowercase_service_name_alone_is_no_value() {
    let source = reading(
        "Parser as parser",
        "service Counts {\n fn copy(): Int = {\n let held = parser\n 3\n}\n}",
    );

    assert_error(&source, "`parser` is a service, not a value");
}

#[test]
fn still_says_a_function_is_no_value_before_a_dot() {
    let source = "context Reading {\n\
                  fn add(a: Int, b: Int): Int = a + b\n\
                  fn size(): Int = add.length()\n\
                  }";

    assert_error(
        source,
        "`add` is a function, so it's called, as in `add(...)`. To hold it as a value, give it \
         where a named signature's type is written, such as a parameter or a `let` of that type",
    );
}
