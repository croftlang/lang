//! Strings with values put in them: only text and numbers can go in.

use croft_syntax::{parse, SourceId};

use super::{assert_error, errors};

/// A context with a record, an enum and a value of one number, and `body` among its
/// functions.
fn shop(body: &str) -> String {
    format!(
        "module shop\n\
         import {{ Decimal }} from std.numbers\n\
         struct Point {{ x: Int, y: Int }}\n\
         struct Tag {{ flags: List<Bool> & Length(0, 16) }}\n\
         enum Way {{ North, South }}\n\
         struct Parcel {{ id: ParcelId, weight: Int }}\n\
         struct ParcelId: Int\n\
         {body}\n"
    )
}

#[test]
fn takes_text_and_every_kind_of_number() {
    let source = shop(
        "fn mark(n: Int): Int { n * 2 }\n\
         fn f(name: String, count: Int & Range(0, 9), price: Decimal<2>, ratio: Float, point: Point): String {\n\
         \"{name} {count} {price} {ratio} {point.x} {mark(count) + 1} {\"{name}!\"}\"\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn suggests_a_field_of_a_record() {
    assert_error(
        &shop("fn f(point: Point): String { \"at {point}\" }"),
        "`point` is a `Point`, which can't be put in a string. Put in one of its fields instead, such as `{point.x}`.",
    );
}

#[test]
fn suggests_an_identitys_number() {
    assert_error(
        &shop("fn f(id: ParcelId): String { \"parcel {id}\" }"),
        "`id` is a `ParcelId`, which can't be put in a string. Put in one of its fields instead, such as `{id.value}`.",
    );
}

#[test]
fn says_only_text_and_numbers_can_go_in() {
    assert_eq!(
        errors(&shop(
            "fn f(flag: Bool, way: Way, tag: Tag, list: List<Int>): String { \"{flag} {way} {tag} {list}\" }"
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
        &shop("fn f(a: Int, b: Int): String { \"{a < b}\" }"),
        "`a < b` is a `Bool`, which can't be put in a string. Only text and numbers can.",
    );
}

#[test]
fn reports_a_value_where_it_is_in_the_braces() {
    let source = shop("fn f(flag: Bool): String { \"is {flag}\" }");
    let file = parse(&source, SourceId(0)).expect("valid syntax");

    let errors = crate::check::check(vec![file], None).expect_err("one error");
    let span = errors[0].span;

    assert_eq!((span.line, span.column), (8, 33));
}

#[test]
fn checks_a_value_on_a_later_line_of_a_string() {
    assert_error(
        &shop("fn f(flag: Bool): String {\n  \"first\n    {flag}\"\n}"),
        "`flag` is a `Bool`, which can't be put in a string. Only text and numbers can.",
    );
}

#[test]
fn reports_an_unknown_name_in_braces_once() {
    assert_error(
        &shop("fn f(): String { \"{missing}\" }"),
        "can't find `missing` here",
    );
}

#[test]
fn takes_format_codes_each_type_can() {
    let source = shop(
        "fn f(name: String, count: Int, price: Decimal<2>, ratio: Float): String {\n\
         \"{name:>10.3} {name:*^9} {count:+05} {count:08b} {count:X} {price:>8} {ratio:.9} {ratio:+012.0}\"\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn starts_format_codes_only_at_a_colon_outside_brackets() {
    let source = shop(
        "fn mark(n: Int): Int { n * 2 }\n\
         fn f(): String { \"{mark(n: 4):>6} {Point { x: 1, y: 2 }.x:03} {[1: 2].length():x}\" }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn says_which_format_codes_a_type_cant_take() {
    assert_eq!(
        errors(&shop(
            "fn f(name: String, count: Int, price: Decimal<2>, ratio: Float): String {\n\
             \"{name:.9x} {count:.2} {price:.1} {ratio:x} {ratio:.18} {name:+8} {name:08}\"\n}"
        )),
        vec![
            "`x` writes a whole number in hexadecimal, which a `String` isn't.",
            "`.2` gives a number of places, which an `Int` doesn't have.",
            "`.1` gives a number of places, and a `Decimal<2>` is always written with its 2.",
            "`x` writes a whole number in hexadecimal, which a `Float` isn't.",
            "`.18` asks for 18 places, but a `Float` holds only about 17 significant digits, \
             so places go from 0 to 17.",
            "`+` writes a number's sign, which a `String` doesn't have.",
            "`0` pads a number with zeros after its sign, which a `String` doesn't have. \
             To pad it with zeros, write `0>8`.",
        ]
    );
}

#[test]
fn says_what_doesnt_read_in_format_codes() {
    assert_eq!(
        errors(&shop(
            "fn f(count: Int): String { \"{count:} {count:>} {count:<08} {count:300} {count:8q}\" }"
        )),
        vec![
            "There are no format codes after this `:`. Write some, such as `>8`, or leave the `:` out.",
            "`>` lines a value up within a width, so it needs one after it, such as `>8`.",
            "`0` pads a number with zeros after its sign, so it can't follow an alignment such as `<`. \
             To pad with zeros on one side, write `0>8` or `0<8`.",
            "`300` is too wide: a width can be at most 255.",
            "`8q` has `q` where Croft doesn't expect it. Codes go in this order: a fill and \
             alignment such as `*>`, a sign `+`, `0`, a width, `.` and places, then `x`, `X` or `b`, \
             as in `>8`, `+08.2` or `08b`.",
        ]
    );
}

#[test]
fn keeps_date_codes_for_later() {
    assert_error(
        &shop("fn f(count: Int): String { \"due {count:%Y-%m-%d}\" }"),
        "Codes starting with `%` are for dates, which can't be formatted yet.",
    );
}

#[test]
fn reports_format_codes_where_they_are() {
    let source = shop("fn f(count: Int): String { \"is {count:.2}\" }");
    let file = parse(&source, SourceId(0)).expect("valid syntax");

    let errors = crate::check::check(vec![file], None).expect_err("one error");
    let span = errors[0].span;

    assert_eq!((span.line, span.column), (8, 39));
}

#[test]
fn checks_a_value_with_codes_that_cant_go_in_a_string() {
    assert_error(
        &shop("fn f(flag: Bool): String { \"{flag:>8}\" }"),
        "`flag` is a `Bool`, which can't be put in a string. Only text and numbers can.",
    );
}

#[test]
fn formats_text_and_numbers_with_a_method() {
    let source = shop(
        "fn f(name: String, count: Int, price: Decimal<2>, ratio: Float): String {\n\
         name.format(\">10\") + count.format(\"03\") + price.format(\"+9\") + ratio.format(\".9\")\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn takes_the_codes_of_format_only_as_written() {
    assert_eq!(
        errors(&shop(
            "fn f(codes: String, ratio: Float): String {\n\
             ratio.format(codes) + ratio.format(\"\") + ratio.format(\"x\") + ratio.format(\"{codes}\")\n}"
        )),
        vec![
            "`format` takes its codes as a string written in the call, such as `format(\".2\")`, \
             so the compiler can work out how long the text can be.",
            "`format` needs some codes, such as `format(\">8\")`.",
            "`x` writes a whole number in hexadecimal, which a `Float` isn't.",
            "`format` takes its codes as a string written in the call, such as `format(\".2\")`, \
             so the compiler can work out how long the text can be.",
        ]
    );
}

#[test]
fn checks_the_argument_of_format_once() {
    assert_error(
        &shop("fn f(ratio: Float): String { ratio.format(2) }"),
        "expected `String`, found `Int`",
    );
}
