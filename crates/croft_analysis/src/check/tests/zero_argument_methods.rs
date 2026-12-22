//! Built-in methods that take no arguments, such as `length()` and
//! `is_none()`, are called with brackets; fields are read without them.

use super::{assert_error, errors};

/// Checks `body` as a function in a context that imports the collections.
fn shop(functions: &str) -> String {
    format!(
        "module shop\nimport {{ Map, Set }} from std.collections\nstruct Day: Int\n\
         struct Pos {{ x: Int, y: Int }}\nerror Late\n{functions}\n"
    )
}

#[test]
fn calls_every_built_in_method_without_arguments_with_brackets() {
    let source = shop(
        " fn text(name: String): Bool { name.length() > 0 && !name.is_empty() }\n \
         fn bytes(data: Bytes): Bool { data.length() > 0 && !data.is_empty() }\n \
         fn first(xs: List<Int>): Option<Int> { xs.first() }\n \
         fn last(xs: List<Int>): Option<Int> { xs.last() }\n \
         fn blank(xs: List<Int>): Bool { xs.is_empty() }\n \
         fn count(xs: List<Int>): Int { xs.length() }\n \
         fn counted(m: Map<String, Int>): Int { m.keys().length() + m.values().length() + m.length() }\n \
         fn full(m: Map<String, Int>): Bool { m.is_empty() }\n \
         fn held(s: Set<Int>): Int { s.items().length() + s.length() }\n \
         fn empty(s: Set<Int>): Bool { s.is_empty() }\n \
         fn option(o: Option<Int>): Bool { o.is_some() || o.is_none() }\n \
         fn result(r: Result<Int, Late>): Bool { r.is_ok() || r.is_err() }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_built_in_method_without_brackets_is_an_error_that_shows_them() {
    assert_error(
        &shop(" fn f(names: List<String>): Int { names.length }"),
        "`length` is a method, so it takes brackets: `names.length()`",
    );

    assert_error(
        &shop(" fn f(stock: Map<String, Int>): List<String> { stock.keys }"),
        "`keys` is a method, so it takes brackets: `stock.keys()`",
    );

    assert_error(
        &shop(" fn f(found: Option<Int>): Bool { !found.is_none }"),
        "`is_none` is a method, so it takes brackets: `found.is_none()`",
    );

    assert_error(
        &shop(" fn f(a: String, b: String): Int { (a + b).length }"),
        "`length` is a method, so it takes brackets: `(a + b).length()`",
    );
}

#[test]
fn a_port_function_called_on_its_own_is_shown_as_written() {
    assert_error(
        "module shop\nimport { arguments } from std.console\n@io\nfn f(): Int { arguments().length }\n",
        "`length` is a method, so it takes brackets: `arguments().length()`",
    );
}

#[test]
fn a_built_in_method_without_brackets_still_gives_back_its_value() {
    // Only the missing brackets are reported: `first` is still an option.
    assert_error(
        &shop(" fn f(xs: List<Int>): Int { xs.first.unwrap_or(0) }"),
        "`first` is a method, so it takes brackets: `xs.first()`",
    );
}

#[test]
fn a_built_in_method_without_arguments_takes_none() {
    assert_error(
        &shop(" fn f(xs: List<Int>): Int { xs.length(1) }"),
        "`length` takes no arguments, not 1",
    );
}

#[test]
fn a_field_called_with_brackets_is_an_error_that_shows_it_without() {
    assert_error(
        &shop(" fn f(at: Pos): Int { at.x() }"),
        "`x` is a field, so it takes no brackets: `at.x`",
    );

    assert_error(
        &shop(" fn f(day: Day): Int { day.value() }"),
        "`value` is a field, so it takes no brackets: `day.value`",
    );
}

#[test]
fn a_record_field_named_like_a_built_in_method_is_still_a_field() {
    let source = "module shop\nstruct Shelf { length: Int, items: List<Int> & Length(0, 16) }\n\
                  fn f(shelf: Shelf): Int { shelf.length + shelf.items.length() }\n";

    assert_eq!(errors(source), Vec::<String>::new());
}

#[test]
fn a_known_length_is_worked_out_through_the_brackets() {
    assert_error(
        &shop(
            " @constraint\nfn FXs(xs: List<Int>): Bool { !xs.is_empty() }\n\n fn f(xs: List<Int> & FXs): Int { xs.length() }\n \
             fn g(): Int { f([]) }",
        ),
        "`f` is given `[]` for `xs`, which breaks `FXs`",
    );
}
