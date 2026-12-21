//! A constraint on a type argument, `List<String where Length(0, 8)>`,
//! checks each item, key or value the type holds, or an option's or a
//! result's value, as a constraint on a field checks the field.

use super::{assert_error, errors};

/// A port's manifest, with `extra` added inside its context.
fn port(extra: &str) -> String {
    format!(
        "module ports\n\
         import {{ Map }} from std.collections\n\
         error Missing\n\
         struct Manifest {{\n\
         crew: List<String & Length(1, 4)> & Length(0, 3)\n\
         berth: Option<Int & Range(1, 9)>\n\
         cargo: Map<String & Length(1, 4), Int & Range(0, 5)> & Length(0, 3)\n\
         }}\n\
         fn board(names: List<String & Length(1, 4)>): Int {{ names.length() }}\n\
         {extra}\n"
    )
}

#[test]
fn a_written_list_item_that_breaks_its_constraint_is_an_error() {
    let source = port(
        "fn load(): Manifest { Manifest { crew: [\"ann\", \"bartholomew\"], berth: None, cargo: [:] } }",
    );

    assert_error(
        &source,
        "`Manifest` is given `\"bartholomew\"` for an item of `crew`, which breaks `Length(1, 4)`",
    );
}

#[test]
fn an_option_s_value_is_checked() {
    let source = port("fn load(): Manifest { Manifest { crew: [], berth: Some(12), cargo: [:] } }");

    assert_error(
        &source,
        "`Manifest` is given `12` for the value of `berth`, which breaks `Range(1, 9)`",
    );
}

#[test]
fn a_map_s_keys_and_values_are_checked() {
    let source =
        port("fn load(): Manifest { Manifest { crew: [], berth: None, cargo: [\"\": 9] } }");

    assert_eq!(
        errors(&source),
        [
            "`Manifest` is given `\"\"` for a key of `cargo`, which breaks `Length(1, 4)`",
            "`Manifest` is given `9` for a value of `cargo`, which breaks `Range(0, 5)`",
        ]
    );
}

#[test]
fn an_argument_s_items_are_checked() {
    let source = port("fn count(): Int { board([\"ann\", \"bartholomew\"]) }");

    assert_error(
        &source,
        "`board` is given `\"bartholomew\"` for an item of `names`, which breaks `Length(1, 4)`",
    );
}

#[test]
fn a_let_s_first_value_is_checked() {
    let source = port(
        "fn count(): Int {\n let names: List<String & Length(1, 2)> = [\"ab\", \"cde\"]\n names.length()\n }",
    );

    assert_error(
        &source,
        "the `let` is given `\"cde\"` for an item of `names`, which breaks `Length(1, 2)`",
    );
}

#[test]
fn values_that_keep_their_constraints_are_accepted() {
    let source = port(
        "fn load(): Manifest { Manifest { crew: [\"ann\"], berth: Some(3), cargo: [\"tea\": 2] } }\n\
         fn count(): Int { board([\"ann\", \"bo\"]) }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_type_argument_s_constraint_must_check_its_type() {
    let source = port("struct Hold {\n tags: List<Bool & Length(0, 4)> & Length(0, 16)\n }");

    assert!(
        errors(&source).iter().any(|e| e.contains("Length")),
        "{:?}",
        errors(&source)
    );
}

#[test]
fn a_result_s_error_type_takes_no_constraint() {
    let source = port("struct Hold {\n found: Result<Int, Missing & Range(0, 1)>\n }");

    assert_error(
        &source,
        "a `Result`'s error type can't take a constraint, since each error is checked by its own fields where it's made: take `& Range(0, 1)` off `Missing`",
    );
}

#[test]
fn each_instance_of_a_generic_value_keeps_its_own_constraint() {
    let source = "module ports\n\
                  struct Pair<A, B> {\n first: A\n second: B\n }\n\
                  fn short(): Pair<String & Length(0, 3), Int> { Pair { first: \"abcd\", second: 1 } }\n\
                  fn long(): Pair<String & Length(0, 8), Int> { Pair { first: \"abcd\", second: 1 } }\n\
                  ";

    let found = errors(source);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("breaks `Length(0, 3)`"), "{found:?}");
}
