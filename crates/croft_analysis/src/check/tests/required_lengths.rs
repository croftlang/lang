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

/// Where each error checking `source` reports is, as `line:column`, with
/// its message.
fn placed_errors(source: &str) -> Vec<String> {
    let file = croft_syntax::parse(source, croft_syntax::SourceId(0)).expect("valid syntax");

    match crate::check(vec![file], None) {
        Ok(_) => Vec::new(),
        Err(errors) => (errors.into_iter())
            .map(|error| {
                format!(
                    "{}:{}: {}",
                    error.span.line, error.span.column, error.message
                )
            })
            .collect(),
    }
}

/// An instance of a generic struct whose type argument fills a field with
/// a `String`, `Bytes`, list, map or set needs a `Length` on that type
/// argument, as the field would, whether the type is written or worked
/// out from a record. It's reported where the type argument is written,
/// or at the record, once for each instance.
#[test]
fn a_generic_struct_needs_one_on_a_type_argument_that_fills_a_field() {
    let source = "module dungeon\n\
                  struct Box<T> { item: T }\n\
                  fn label(): Int {\n  \
                    let named = Box { item: \"a name longer than thirty-two characters\" }\n  \
                    let kept: Box<List<Int>> = Box { item: [1, 2] }\n  \
                    let again: Box<List<Int>> = Box { item: [3] }\n  \
                    let fine: Box<String & Length(0, 64)> = Box { item: \"ok\" }\n  \
                    let count: Box<Int> = Box { item: 4 }\n  \
                    named.item.length() + kept.item.length() + again.item.length() + count.item\n\
                  }\n";

    let reason = "a value keeps room for the most each of its fields can hold";

    assert_eq!(
        placed_errors(source),
        vec![
            format!(
                "4:15: the type argument `String` of `Box<String>` needs a `Length`, since it \
                 fills field `item` and {reason}: write `Box<String & Length(0, 32)>`"
            ),
            format!(
                "5:17: the type argument `List<Int>` of `Box<List<Int>>` needs a `Length`, since \
                 it fills field `item` and {reason}: write `Box<List<Int> & Length(0, 16)>`"
            ),
        ]
    );
}

/// A generic function given an instance whose type argument has a `Length`
/// makes its own instances with that `Length` kept, so what it gives back
/// needs none written again.
#[test]
fn a_generic_function_keeps_the_length_of_a_type_argument() {
    let source = "module dungeon\n\
                  struct Pair<A, B> { first: A, second: B }\n\
                  fn swap<A, B>(pair: Pair<A, B>): Pair<B, A> {\n  \
                    Pair { first: pair.second, second: pair.first }\n\
                  }\n\
                  fn label(): Int {\n  \
                    let pair: Pair<Int, String & Length(0, 64)> = Pair { first: 1, second: \"x\" }\n  \
                    swap(pair).first.length()\n\
                  }\n";

    assert_eq!(placed_errors(source), Vec::<String>::new());
}
