//! A `Length` is needed on struct, error and variant fields, `@port`
//! results, inside `@port` parameters, and on a channel's messages,
//! wherever their types hold a `String`, `Bytes`, list, map or set.
//! Everything else is sized from its values.

use super::{dungeon, errors};

/// A field's message, with its place and the form to write.
fn field(place: &str, form: &str) -> String {
    format!(
        "{place} needs a `Length` wherever its type holds a `String`, `Bytes`, list, map or set, \
         since a value keeps room for the most each of its fields can hold: write `{form}`"
    )
}

#[test]
fn a_struct_field_needs_a_length() {
    assert_eq!(
        errors(&dungeon("struct Player { name: String, lives: Int }")),
        vec![field(
            "field `name` of `Player`",
            "name: String & Length(0, 32)"
        )]
    );
}

#[test]
fn the_items_of_a_field_need_one_too() {
    assert_eq!(
        errors(&dungeon("struct Bag { tags: List<String> & Length(0, 9) }")),
        vec![field(
            "field `tags` of `Bag`",
            "tags: List<String & Length(0, 32)> & Length(0, 9)"
        )]
    );

    assert_eq!(
        errors(&dungeon("struct Bag { seen: std.collections.Map<String & Length(0, 8), Bytes> }")),
        vec![field(
            "field `seen` of `Bag`",
            "seen: std.collections.Map<String & Length(0, 8), Bytes & Length(0, 64)> & Length(0, 16)"
        )]
    );
}

#[test]
fn error_and_variant_fields_need_one() {
    assert_eq!(
        errors(&dungeon("error Refused { why: String }")),
        vec![field(
            "field `why` of error `Refused`",
            "why: String & Length(0, 32)"
        )]
    );

    assert_eq!(
        errors(&dungeon("enum Shape { Dot, Label(text: String) }")),
        vec![field(
            "field `text` of variant `Label` of `Shape`",
            "text: String & Length(0, 32)"
        )]
    );
}

#[test]
fn a_single_value_struct_needs_one() {
    assert_eq!(
        errors(&dungeon("struct Name: String")),
        vec![
            "struct `Name` needs a `Length` wherever its type holds a `String`, `Bytes`, list, \
             map or set, since a value keeps room for the most it can hold: write \
             `struct Name: String & Length(0, 32)`"
                .to_string()
        ]
    );
}

#[test]
fn a_port_needs_one_inside_its_parameters_and_on_its_result() {
    assert_eq!(
        errors(&dungeon(
            "@port\nfn show(text: String, tags: List<String>, most: Int & Range(1, 9)): List<Int> & Length(0, 4)\n\
             @port\nfn names(most: Int & Range(1, 9)): Option<String>"
        )),
        vec![
            "parameter `tags` of port `show` needs a `Length` on each `String`, `Bytes`, list, \
             map or set its type holds, since the compiler can't see what a port's adapter \
             keeps: write `tags: List<String & Length(0, 32)>`"
                .to_string(),
            "the result of port `names` needs a `Length` wherever its type holds a `String`, \
             `Bytes`, list, map or set, since the compiler can't see where a port's results \
             come from: write `fn names(most: Int & Range(1, 9)): Option<String & Length(0, 32)>`"
                .to_string(),
        ]
    );
}

/// A port's parameter borrows what it's given, so a `String`, `Bytes` or
/// list there needs no `Length` of its own. One written is still checked.
#[test]
fn a_port_parameter_itself_needs_none() {
    let source = dungeon(
        "@port\nfn print(text: String, data: Bytes, tags: List<String & Length(0, 8)>): Unit\n\
         @port\nfn short(text: String & Length(0, 4)): Unit\n\
         @io\nfn run(): Unit {\n  print(\"any length at all\", [1, 2], [\"a\"])\n  short(\"hello\")\n}",
    );

    assert_eq!(
        errors(&source),
        vec!["`short` is given `\"hello\"` for `text`, which breaks `Length(0, 4)`".to_string()]
    );
}

#[test]
fn a_length_on_a_result_counts_for_what_it_holds() {
    let source = dungeon(
        "error Failed\n@port\nfn read(most: Int & Range(1, 9)): Result<Bytes, Failed> & Length(0, most)",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

/// A channel's own `Length` counts its messages, and the message type in
/// its brackets says how long each is.
#[test]
fn a_channels_messages_need_one() {
    assert_eq!(
        errors(&dungeon("channel lines: Channel<String> & Length(0, 4)")),
        vec![
            "channel `lines` needs a `Length` on each `String`, `Bytes`, list, map or set its \
             messages hold, since the compiler can't see which task sends them: write \
             `channel lines: Channel<String & Length(0, 32)> & Length(0, 4)`"
                .to_string()
        ]
    );

    assert_eq!(
        errors(&dungeon(
            "channel jobs: Channel<Option<List<Int>>> & Length(0, 4)"
        )),
        vec![
            "channel `jobs` needs a `Length` on each `String`, `Bytes`, list, map or set its \
             messages hold, since the compiler can't see which task sends them: write \
             `channel jobs: Channel<Option<List<Int> & Length(0, 16)>> & Length(0, 4)`"
                .to_string()
        ]
    );

    let source = dungeon("channel lines: Channel<String & Length(0, 32)> & Length(0, 8)");

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn lets_results_parameters_and_constants_need_none() {
    let source = dungeon(
        "const GREETING: String = \"a greeting much longer than thirty-two characters\"\n\
         const PRIMES: List<Int> = [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59]\n\
         fn shout(text: String): String { text + \"!\" }\n\
         fn twice(items: List<Int>): List<Int> { items.map(item -> item * 2) }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_generic_struct_is_checked_where_it_is_written() {
    assert_eq!(
        errors(&dungeon(
            "struct Box<T> { item: T, names: List<String & Length(0, 8)> }\n\
             struct Shelf { boxes: Box<String> }"
        )),
        vec![
            field(
                "field `names` of `Box`",
                "names: List<String & Length(0, 8)> & Length(0, 16)"
            ),
            field(
                "field `boxes` of `Shelf`",
                "boxes: Box<String & Length(0, 32)>"
            ),
        ]
    );
}
