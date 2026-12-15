//! `set` and `insert` at a place a list can never have: below 0, or at or
//! past the most items its `Length` lets it hold. `croft check` reports one
//! known from literals, constants, arithmetic, names with a known `Range`
//! such as a loop's counter, and through calls to functions. `get` there is
//! allowed: it gives `None`.

use super::{assert_error, errors};

/// A context with `extra` declared inside it, and a `Shelf` value whose
/// `items` hold at most 10.
fn shipping(extra: &str) -> String {
    format!(
        "context Shipping {{\n\
         import {{ Map }} from Std.Collections\n\
         const LAST: Int = 9\n\
         value Shelf {{ items: List<Int> where Length(0, 10) }}\n\
         {extra}\n}}"
    )
}

/// The message for `set` at `found` on a list whose `Length` is
/// `Length(0, 10)`.
fn set_message(found: &str) -> String {
    format!(
        "`set` needs a place from 0 to one less than the list's length, \
         so from 0 to 9 with `Length(0, 10)`, found {found}"
    )
}

/// The message for `insert` at `found` on a list whose `Length` is
/// `Length(0, 10)`.
fn insert_message(found: &str) -> String {
    format!(
        "`insert` needs a place from 0 to the list's length, with room for one more \
         item, so from 0 to 9 with `Length(0, 10)`, found {found}"
    )
}

#[test]
fn reports_set_at_a_literal_place_past_the_length() {
    let source =
        shipping("fn f(items: List<Int> where Length(0, 10)): List<Int> = items.set(10, 0)");

    assert_error(&source, &set_message("10"));
}

#[test]
fn reports_set_at_a_place_worked_out_from_constants() {
    let source =
        shipping("fn f(items: List<Int> where Length(0, 10)): List<Int> = items.set(LAST + 2, 0)");

    assert_error(&source, &set_message("11"));
}

#[test]
fn reports_set_at_a_place_known_from_a_let() {
    let source = shipping(
        "fn f(items: List<Int> where Length(0, 10)): List<Int> = {\n\
         let at = 5 * 2\n\
         items.set(at, 0)\n\
         }",
    );

    assert_error(&source, &set_message("10"));
}

#[test]
fn reports_set_on_a_field_with_a_length() {
    let source = shipping("fn f(shelf: Shelf): List<Int> = shelf.items.set(10, 0)");

    assert_error(&source, &set_message("10"));
}

#[test]
fn reports_set_on_a_let_with_a_length() {
    let source = shipping(
        "service Fill { fn run(start: List<Int> where Length(0, 10)): List<Int> = {\n\
         let items: List<Int> where Length(0, 10) = start\n\
         set items = items.set(12, 0)\n\
         items\n\
         } }",
    );

    assert_error(&source, &set_message("12"));
}

#[test]
fn reports_set_on_an_aggregate_field_in_a_command() {
    let source = shipping(
        "identity ShipId for Ship: Int\n\
         aggregate Ship {\n\
         id: ShipId\n\
         holds: List<Int> where Length(0, 10)\n\
         command Load(weight: Int) = {\n\
         set holds = holds.set(10, weight)\n\
         }\n\
         }",
    );

    assert_error(&source, &set_message("10"));
}

#[test]
fn reports_set_at_a_counter_whose_range_is_past_the_length() {
    let source = shipping(
        "service Fill { fn run(start: List<Int> where Length(0, 10)): List<Int> = {\n\
         let items: List<Int> where Length(0, 10) = start\n\
         loop (let i where Range(10, 12)) {\n\
         set items = items.set(i, 0)\n\
         }\n\
         items\n\
         } }",
    );

    assert_error(&source, &set_message("`i`, which is from 10 to 12"));
}

#[test]
fn reports_set_at_arithmetic_on_a_counter() {
    let source = shipping(
        "service Fill { fn run(start: List<Int> where Length(0, 10)): List<Int> = {\n\
         let items: List<Int> where Length(0, 10) = start\n\
         loop (let i where Range(0, 3)) {\n\
         set items = items.set(i + LAST + 1, 0)\n\
         }\n\
         items\n\
         } }",
    );

    assert_error(
        &source,
        &set_message("`i + LAST + 1`, which is from 10 to 13"),
    );
}

#[test]
fn reports_set_at_a_parameter_whose_range_is_past_the_length() {
    let source = shipping(
        "fn f(items: List<Int> where Length(0, 10), at: Int where Range(10, 20)): List<Int> = \
         items.set(at, 0)",
    );

    assert_error(&source, &set_message("`at`, which is from 10 to 20"));
}

#[test]
fn reports_set_through_a_call() {
    let source = shipping(
        "fn put(items: List<Int> where Length(0, 10), at: Int): List<Int> = items.set(at, 0)\n\
         fn f(items: List<Int> where Length(0, 10)): List<Int> = put(items, 10)",
    );

    assert_error(
        &source,
        &format!(
            "`put(..., 10)` works out `items.set(10, 0)`, where {}",
            set_message("10")
        ),
    );
}

#[test]
fn reports_set_on_a_field_through_a_call() {
    let source = shipping(
        "fn put(shelf: Shelf, at: Int): List<Int> = shelf.items.set(at, 0)\n\
         fn f(shelf: Shelf): List<Int> = put(shelf, LAST + 1)",
    );

    assert_error(
        &source,
        &format!(
            "`put(..., 10)` works out `shelf.items.set(10, 0)`, where {}",
            set_message("10")
        ),
    );
}

#[test]
fn reports_a_place_below_zero_through_a_call() {
    let source = shipping(
        "fn put(items: List<Int>, at: Int): List<Int> = items.set(at, 0)\n\
         fn f(items: List<Int>): List<Int> = put(items, -1)",
    );

    assert_error(
        &source,
        "`put(..., -1)` works out `items.set(-1, 0)`, where `set` needs a place from 0 to \
         one less than the list's length, found -1",
    );
}

#[test]
fn reports_a_place_in_a_function_body_once() {
    let source = shipping(
        "fn put(items: List<Int> where Length(0, 10)): List<Int> = items.set(10, 0)\n\
         fn f(items: List<Int> where Length(0, 10)): List<Int> = put(items)",
    );

    assert_error(&source, &set_message("10"));
}

#[test]
fn reports_insert_past_the_most_the_length_allows() {
    let source =
        shipping("fn f(items: List<Int> where Length(0, 10)): List<Int> = items.insert(10, 0)");

    assert_error(&source, &insert_message("10"));
}

#[test]
fn reports_insert_through_a_call() {
    let source = shipping(
        "fn add_at(items: List<Int> where Length(0, 10), at: Int): List<Int> = \
         items.insert(at, 0)\n\
         fn f(items: List<Int> where Length(0, 10)): List<Int> = add_at(items, 12)",
    );

    assert_error(
        &source,
        &format!(
            "`add_at(..., 12)` works out `items.insert(12, 0)`, where {}",
            insert_message("12")
        ),
    );
}

#[test]
fn reports_insert_at_a_counter_past_the_length() {
    let source = shipping(
        "service Fill { fn run(start: List<Int> where Length(0, 10)): List<Int> = {\n\
         let items: List<Int> where Length(0, 10) = start\n\
         loop (let i where Range(10, 11)) {\n\
         set items = items.insert(i, 0)\n\
         }\n\
         items\n\
         } }",
    );

    assert_error(&source, &insert_message("`i`, which is from 10 to 11"));
}

#[test]
fn reports_insert_past_the_end_of_a_known_list() {
    let source = shipping("fn f(): List<Int> = [1, 2].insert(3, 0)");

    assert_error(&source, "`insert` needs a place from 0 to 2, found 3");
}

#[test]
fn reports_set_and_insert_on_a_list_its_length_keeps_empty() {
    let source = shipping(
        "fn f(items: List<Int> where Length(0, 0)): List<Int> = items.set(0, 1)\n\
         fn g(items: List<Int> where Length(0, 0)): List<Int> = items.insert(0, 1)",
    );

    assert_eq!(
        errors(&source),
        vec![
            "`set` has no place to change in a list that `Length(0, 0)` keeps empty, found 0",
            "`insert` has no room in a list that `Length(0, 0)` keeps empty, found 0",
        ]
    );
}

#[test]
fn allows_places_that_might_be_in_reach() {
    let source = shipping(
        "fn last(items: List<Int> where Length(0, 10)): List<Int> = items.set(LAST, 0)\n\
         fn at_end(items: List<Int> where Length(0, 10)): List<Int> = items.insert(9, 0)\n\
         fn end_of_known(): List<Int> = [1, 2].insert(2, 0)\n\
         fn some(items: List<Int> where Length(0, 10), at: Int where Range(5, 20)): List<Int> = \
         items.set(at, 0)\n\
         fn doubled(items: List<Int> where Length(0, 10), at: Int where Range(3, 6)): \
         List<Int> = items.set(at * 2, 0)\n\
         fn unknown(items: List<Int> where Length(0, 10), at: Int): List<Int> = items.set(at, 0)\n\
         fn no_length(items: List<Int>): List<Int> = items.set(10, 0)\n\
         fn put(items: List<Int> where Length(0, 10), at: Int): List<Int> = items.set(at, 0)\n\
         fn passed(items: List<Int> where Length(0, 10), at: Int): List<Int> = put(items, at)\n\
         fn near(items: List<Int> where Length(0, 10)): List<Int> = put(items, 9)\n\
         service Fill { fn run(start: List<Int> where Length(0, 10)): List<Int> = {\n\
         let items: List<Int> where Length(0, 10) = start\n\
         loop (let i where Range(5, 12)) {\n\
         set items = items.set(i, 0)\n\
         }\n\
         items\n\
         } }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn allows_get_past_the_length() {
    let source =
        shipping("fn f(items: List<Int> where Length(0, 10)): Int = items.get(10).unwrap_or(0)");

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn leaves_a_map_key_and_a_byte_place_alone_through_calls() {
    let source = shipping(
        "fn mark(seen: Map<Int, Bool>, key: Int): Map<Int, Bool> = seen.set(key, true)\n\
         fn marked(seen: Map<Int, Bool>): Map<Int, Bool> = mark(seen, -1)\n\
         fn poke(data: Bytes, at: Int): Bytes = data.set(at, 1)\n\
         fn poked(data: Bytes): Bytes = poke(data, 12)",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}
