//! Strings with values put in them: only text and numbers can go in.

use croft_syntax::{parse, SourceId};

use super::{assert_error, errors};

/// A context with a record, an enum and an identity, and `body` among its
/// functions.
fn shop(body: &str) -> String {
    format!(
        "context Shop {{\n\
         import {{ Decimal }} from Std.Numbers\n\
         value Point {{ x: Int, y: Int }}\n\
         value Tag {{ flags: List<Bool> }}\n\
         enum Way {{ North, South }}\n\
         aggregate Parcel {{ id: ParcelId, weight: Int }}\n\
         identity ParcelId for Parcel: Int\n\
         {body}\n}}"
    )
}

#[test]
fn takes_text_and_every_kind_of_number() {
    let source = shop(
        "fn mark(n: Int): Int = n * 2\n\
         fn f(name: String, count: Int where Range(0, 9), price: Decimal<2>, ratio: Float, point: Point): String =\n\
         \"{name} {count} {price} {ratio} {point.x} {mark(count) + 1} {\"{name}!\"}\"",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn suggests_a_field_of_a_record() {
    assert_error(
        &shop("fn f(point: Point): String = \"at {point}\""),
        "`point` is a `Point`, which can't be put in a string. Put in one of its fields instead, such as `{point.x}`.",
    );
}

#[test]
fn suggests_an_identitys_number() {
    assert_error(
        &shop("fn f(id: ParcelId): String = \"parcel {id}\""),
        "`id` is a `ParcelId`, which can't be put in a string. Put in one of its fields instead, such as `{id.value}`.",
    );
}

#[test]
fn says_only_text_and_numbers_can_go_in() {
    assert_eq!(
        errors(&shop(
            "fn f(flag: Bool, way: Way, tag: Tag, list: List<Int>): String = \"{flag} {way} {tag} {list}\""
        )),
        vec![
            "`flag` is a `Bool`, which can't be put in a string. Only text and numbers can.",
            "`way` is a `Way`, which can't be put in a string. Only text and numbers can.",
            "`tag` is a `Tag`, which can't be put in a string. Only text and numbers can.",
            "`list` is a `List<Int>`, which can't be put in a string. Only text and numbers can.",
        ]
    );
}

#[test]
fn quotes_the_value_as_written() {
    assert_error(
        &shop("fn f(a: Int, b: Int): String = \"{a < b}\""),
        "`a < b` is a `Bool`, which can't be put in a string. Only text and numbers can.",
    );
}

#[test]
fn reports_a_value_where_it_is_in_the_braces() {
    let source = shop("fn f(flag: Bool): String = \"is {flag}\"");
    let file = parse(&source, SourceId(0)).expect("valid syntax");

    let errors = crate::check::check(vec![file], None).expect_err("one error");
    let span = errors[0].span;

    assert_eq!((span.line, span.column), (8, 33));
}

#[test]
fn checks_a_value_on_a_later_line_of_a_string() {
    assert_error(
        &shop("fn f(flag: Bool): String = \"first\n  {flag}\""),
        "`flag` is a `Bool`, which can't be put in a string. Only text and numbers can.",
    );
}

#[test]
fn reports_an_unknown_name_in_braces_once() {
    assert_error(
        &shop("fn f(): String = \"{missing}\""),
        "can't find `missing` here",
    );
}
