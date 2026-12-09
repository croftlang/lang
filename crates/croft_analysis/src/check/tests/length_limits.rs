//! A `Length` can't ask for more than a string, `Bytes`, list, map or set
//! can hold: each keeps its length in 16 bits, so at most 65535.

use super::{assert_error, errors};

/// A context with `extra` declared inside it.
fn shipping(extra: &str) -> String {
    format!(
        "context Shipping {{\n\
         import {{ Map, Set }} from Std.Collections\n\
         const MOST_LEGS: Int = 70000\n\
         {extra}\n}}"
    )
}

/// A context with a service whose body is `body`.
fn service(body: &str) -> String {
    shipping(&format!(
        "service Count {{ fn run(): Int = {{\n{body}\n}} }}"
    ))
}

#[test]
fn a_list_let_longer_than_a_list_can_be_is_an_error() {
    let body = "let items: List<Int> where Length(0, 70000) = []\nitems.length()";

    assert_error(
        &service(body),
        "`Length(0, 70000)` is longer than a `List<Int>` can be: it holds at most 65535 items",
    );
}

#[test]
fn a_map_field_longer_than_a_map_can_be_is_an_error() {
    let source = shipping("value Ports { names: Map<Int, String> where Length(0, 65536) }");

    assert_error(
        &source,
        "`Length(0, 65536)` is longer than a `Map<Int, String>` can be: \
         it holds at most 65535 entries",
    );
}

#[test]
fn a_set_parameter_longer_than_a_set_can_be_is_an_error() {
    let source = shipping("fn count(seen: Set<Int> where Length(0, 100000)): Int = seen.length()");

    assert_error(
        &source,
        "`Length(0, 100000)` is longer than a `Set<Int>` can be: it holds at most 65535 items",
    );
}

#[test]
fn a_result_longer_than_a_list_can_be_is_an_error() {
    let source = shipping("fn none(): List<Int> where Length(0, 70000) = []");

    assert_error(
        &source,
        "`Length(0, 70000)` is longer than a `List<Int>` can be: it holds at most 65535 items",
    );
}

#[test]
fn a_length_from_a_constant_is_worked_out() {
    let body = "let legs: List<Int> where Length(0, MOST_LEGS) = []\nlegs.length()";

    assert_error(
        &service(body),
        "`Length(0, MOST_LEGS)` is longer than a `List<Int>` can be: \
         it holds at most 65535 items",
    );
}

#[test]
fn an_exact_length_longer_than_a_list_can_be_is_an_error() {
    let source = shipping("fn count(legs: List<Int> where Length(70000)): Int = legs.length()");

    assert_error(
        &source,
        "`Length(70000)` is longer than a `List<Int>` can be: it holds at most 65535 items",
    );
}

#[test]
fn strings_and_bytes_longer_than_they_can_be_are_errors() {
    let source = shipping("value Note { text: String where Length(0, 70000) }");
    assert_error(
        &source,
        "`Length(0, 70000)` is longer than a `String` can be: it holds at most 65535 characters",
    );

    let source = shipping("value Packet { data: Bytes where Length(0, 70000) }");
    assert_error(
        &source,
        "`Length(0, 70000)` is longer than a `Bytes` can be: it holds at most 65535 values",
    );

    let source = shipping("identity CargoId for Cargo: String where Length(0, 70000)\naggregate Cargo { id: CargoId }");
    assert_error(
        &source,
        "`Length(0, 70000)` is longer than a `String` can be: it holds at most 65535 characters",
    );
}

#[test]
fn each_length_on_the_items_of_a_list_is_limited_too() {
    let source =
        shipping("fn count(names: List<String> where each Length(0, 70000)): Int = names.length()");

    assert_error(
        &source,
        "`each Length(0, 70000)` is longer than a `String` can be: \
         it holds at most 65535 characters",
    );
}

#[test]
fn a_length_of_65535_fits() {
    let body = "let items: List<Int> where Length(0, 65535) = []\n\
                let text: String where Length(0, 65535) = \"\"\n\
                items.length() + text.length()";

    assert_eq!(errors(&service(body)), Vec::<String>::new());
}
