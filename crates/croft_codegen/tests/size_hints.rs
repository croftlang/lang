//! Size hints: the `Length` or `Range` `size_hints` suggests for
//! each field, result and target of a program, with the bytes each saves.

// Shared with run.rs; this file uses only part of it.
#[allow(dead_code)]
mod support;

use std::path::Path;

use croft_codegen::{size_hints, SizeHint};

use support::check_program;

/// The size hints for the test program `name` on its `test` target.
fn hints(name: &str) -> Vec<SizeHint> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/programs")
        .join(name);
    let program = check_program(&folder);

    size_hints(&program, "test").expect("size hints")
}

/// The size hint for the name declared on `line` of `name`'s program.
fn hint_on(name: &str, line: u32) -> Option<SizeHint> {
    hints(name).into_iter().find(|hint| hint.span.line == line)
}

/// What a size hint says on its own, the text it suggests writing, and
/// the bytes it saves.
fn said(hint: Option<SizeHint>) -> Option<(String, String, i64)> {
    hint.map(|hint| (hint.message(None), hint.write, hint.saves))
}

/// A field every value of which is a literal never holds more than the
/// longest, and a `Length` of that would save the rest of each value.
#[test]
fn a_field_given_only_literals_holds_the_longest() {
    assert_eq!(
        said(hint_on("size_hints", 10)),
        Some((
            "`Note.text` never holds more than 17 characters; `Length(0, 17)` instead of \
             `Length(0, 32)` would save 15 bytes per `Note`"
                .to_string(),
            "text: String & Length(0, 17)".to_string(),
            15
        ))
    );
}

/// A field with a `Length` is listed too, keeping its least, and says it's
/// smaller than that `Length` (decision 9b).
#[test]
fn a_field_with_a_length_is_listed_as_smaller_than_it() {
    let hint = hint_on("size_hints", 11).expect("a size hint for `title`");

    assert_eq!(hint.write, "title: String & Length(1, 4)");
    assert_eq!(hint.notes, vec!["lowers your Length".to_string()]);
    assert_eq!(
        hint.message(None),
        "`Note.title` never holds more than 4 characters; `Length(1, 4)` instead of \
         `Length(1, 40)` would save 36 bytes per `Note`"
    );
}

/// One place whose size isn't known, such as the program's arguments,
/// leaves a field with no size hint.
#[test]
fn a_field_given_a_value_of_unknown_size_gets_no_size_hint() {
    assert_eq!(said(hint_on("size_hints", 12)), None);
}

/// A list field's `Length` counts its items.
#[test]
fn a_list_field_gets_room_for_its_most_items() {
    assert_eq!(
        said(hint_on("size_hints", 13)),
        Some((
            "`Note.stops` never holds more than 2 items; `Length(0, 2)` instead of \
             `Length(0, 16)` would save 476 bytes per `Note`"
                .to_string(),
            "stops: List<String & Length(0, 32)> & Length(0, 2)".to_string(),
            476
        ))
    );
}

/// A whole-number field gets a `Range` only when every value it's given is
/// known, and only when that keeps it in fewer bytes.
#[test]
fn a_whole_number_field_whose_values_are_known_gets_a_range() {
    assert_eq!(
        said(hint_on("size_hints", 14)),
        Some((
            "`Note.count` is only ever 3 to 7; `Range(3, 7)` would keep it in 1 byte instead \
             of 4"
                .to_string(),
            "count: Int & Range(3, 7)".to_string(),
            3
        ))
    );
}

/// A field given more than its `Length` holds gets no size hint: the
/// `Length` is a rule of the program, checked as the value goes in, so a
/// bigger one isn't suggested.
#[test]
fn a_field_given_more_than_its_length_gets_no_size_hint() {
    assert_eq!(said(hint_on("size_hints", 15)), None);
}

/// A variant's field is sized like any other, and saves bytes in its enum.
#[test]
fn a_variant_field_gets_a_size_hint() {
    assert_eq!(
        said(hint_on("size_hints", 19)),
        Some((
            "`Stop.Quay.name` never holds more than 5 characters; `Length(0, 5)` instead of \
             `Length(0, 32)` would save 27 bytes per `Stop`"
                .to_string(),
            "name: String & Length(0, 5)".to_string(),
            27
        ))
    );
}

/// An exported function's result is sized from what its body gives back,
/// as a private one's is, so it gets no size hint.
#[test]
fn an_exported_result_needs_no_size_hint() {
    assert_eq!(said(hint_on("size_hints", 24)), None);
}

/// Size hints come most saved first, after those that keep a value whole.
#[test]
fn size_hints_come_most_saved_first() {
    let saves: Vec<i64> = hints("size_hints").iter().map(|hint| hint.saves).collect();

    assert_eq!(saves, vec![476, 36, 27, 15, 3]);
}

/// A size worked out from a Croft adapter's literals has no room for more
/// values (decision 10a).
#[test]
fn a_size_from_an_adapters_literals_has_no_room_for_more() {
    let hint = hint_on("size_hint_settings", 10).expect("a size hint for `Berth.name`");

    assert_eq!(
        hint.message(None),
        "`Berth.name` never holds more than 8 characters; `Length(0, 8)` instead of \
         `Length(0, 32)` would save 24 bytes per `Berth`. That's exactly what `quayside.all` has now, so adding a value there means raising it"
    );
    assert_eq!(
        hint.notes,
        vec![
            "lowers your Length".to_string(),
            "no room to add more".to_string()
        ]
    );
}
