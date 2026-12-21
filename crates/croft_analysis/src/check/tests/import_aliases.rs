//! Terms imported under another name, in any case: `import { Parser as parser }`.

use super::{assert_error, errors};

/// A `parsing` module exporting a function, an enum and an error, and a
/// `reading` module importing them with `imports` and running `body`.
fn reading(imports: &str, body: &str) -> String {
    format!(
        "module parsing\n\
         @export\n\
         enum Direction {{ North, South }}\n\
         @export\nstruct Unreadable {{}}\n\
         @export\n@io\nfn count(text: String): Int {{ text.length() }}\n\
         \n\
         module reading\n\
         import {{ {imports} }} from parsing\n\
         {body}\n\
         "
    )
}

#[test]
fn uses_an_enum_imported_under_a_lowercase_name() {
    let source = reading(
        "Direction as direction",
        "fn first(): direction { direction.North }\n\
         fn is_north(way: direction): Bool {\n  match way {\n\
           direction.North -> true\n\
           direction.South -> false\n\
           }\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn uses_an_error_imported_under_a_lowercase_name() {
    let source = reading(
        "Unreadable as unreadable",
        "fn read(): Result<Int, unreadable> { Err(unreadable) }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn reads_a_local_before_a_term_of_the_same_name() {
    let source = reading(
        "count as tally",
        "fn size(): Int {\n let tally = \"abc\"\n tally.length()\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn still_says_a_function_is_no_value_before_a_dot() {
    let source = "module reading\n\
                  fn add(a: Int, b: Int): Int { a + b }\n\
                  fn size(): Int { add.length() }\n\
                  ";

    assert_error(
        source,
        "`add` is a function, so it's called, as in `add(...)`. To hold it as a value, give it \
         where a named signature's type is written, such as a parameter or a `let` of that type",
    );
}
