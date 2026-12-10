//! Size hints: the `Length`, `Range` or setting `size_hints` suggests for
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
        said(hint_on("size_hints", 9)),
        Some((
            "`Note.text` never holds more than 17 characters; `Length(0, 17)` would save 15 \
             bytes per `Note`"
                .to_string(),
            "text: String where Length(0, 17)".to_string(),
            15
        ))
    );
}

/// A field with a `Length` is listed too, keeping its least, and says it's
/// smaller than that `Length` (decision 9b).
#[test]
fn a_field_with_a_length_is_listed_as_smaller_than_it() {
    let hint = hint_on("size_hints", 10).expect("a size hint for `title`");

    assert_eq!(hint.write, "title: String where Length(1, 4)");
    assert_eq!(hint.notes, vec!["smaller than your Length".to_string()]);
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
    assert_eq!(said(hint_on("size_hints", 11)), None);
}

/// A list field's `Length` counts its items.
#[test]
fn a_list_field_gets_room_for_its_most_items() {
    assert_eq!(
        said(hint_on("size_hints", 12)),
        Some((
            "`Note.stops` never holds more than 2 items; `Length(0, 2)` would save 476 bytes \
             per `Note`"
                .to_string(),
            "stops: List<String> where Length(0, 2)".to_string(),
            476
        ))
    );
}

/// A whole-number field gets a `Range` only when every value it's given is
/// known, and only when that keeps it in fewer bytes.
#[test]
fn a_whole_number_field_whose_values_are_known_gets_a_range() {
    assert_eq!(
        said(hint_on("size_hints", 13)),
        Some((
            "`Note.count` is only ever 3 to 7; `Range(3, 7)` would keep it in 1 byte instead \
             of 4"
                .to_string(),
            "count: Int where Range(3, 7)".to_string(),
            3
        ))
    );
}

/// One place known to give a field more than it holds is enough for a
/// bigger `Length`, which costs bytes, and those come first.
#[test]
fn a_field_given_more_than_it_holds_gets_a_bigger_length() {
    let first = hints("size_hints").first().cloned();

    assert_eq!(
        said(first),
        Some((
            "`Note.route` can be given 43 characters (main.croft:37), more than the 32 a \
             `String` holds, so it would be cut short; `Length(0, 43)` would keep it"
                .to_string(),
            "route: String where Length(0, 43)".to_string(),
            -11
        ))
    );
}

/// A variant's field is sized like any other, and saves bytes in its enum.
#[test]
fn a_variant_field_gets_a_size_hint() {
    assert_eq!(
        said(hint_on("size_hints", 18)),
        Some((
            "`Stop.Quay.name` never holds more than 5 characters; `Length(0, 5)` would save 27 \
             bytes per `Stop`"
                .to_string(),
            "name: String where Length(0, 5)".to_string(),
            27
        ))
    );
}

/// An exported function whose result's `Length` is longer than anything
/// its body gives back gets a smaller one.
#[test]
fn an_exported_result_gets_the_most_its_body_gives_back() {
    assert_eq!(
        said(hint_on("size_hints", 22)),
        Some((
            "`Hints.summary` never gives back more than 8 characters; `: String where \
             Length(0, 8)` would save 42 bytes wherever it's kept"
                .to_string(),
            ": String where Length(0, 8)".to_string(),
            42
        ))
    );
}

/// Size hints come most saved first, after those that keep a value whole.
#[test]
fn size_hints_come_most_saved_first() {
    let saves: Vec<i64> = hints("size_hints").iter().map(|hint| hint.saves).collect();

    assert_eq!(saves, vec![-11, 476, 42, 36, 27, 15, 3]);
}

/// A saved type's size hint says a shorter `Length` stops longer saves
/// loading.
#[test]
fn a_saved_types_size_hint_warns_about_older_saves() {
    let hint = hint_on("size_hint_settings", 24).expect("a size hint for `Harbour.name`");

    assert_eq!(
        hint.message(None),
        "`Harbour.name` never holds more than 5 characters; `Length(0, 5)` would save 27 bytes \
         per `Harbour`. `Harbour` is saved, so saves holding a longer `name` would no longer load"
    );
}

/// A size worked out from a Croft adapter's literals holds today's values
/// only (decision 10a).
#[test]
fn a_size_from_an_adapters_literals_holds_todays_values_only() {
    let hint = hint_on("size_hint_settings", 9).expect("a size hint for `Berth.name`");

    assert_eq!(
        hint.message(None),
        "`Berth.name` never holds more than 8 characters; `Length(0, 8)` would save 24 bytes \
         per `Berth`. `Length(0, 8)` holds today's values only: they come from `Quayside`"
    );
    assert_eq!(hint.notes, vec!["holds today's values only".to_string()]);
}

/// When every string kept in the default size is known, `strings_length`
/// can come down to the longest, saving bytes in every one.
#[test]
fn a_program_whose_strings_are_all_known_gets_a_strings_length() {
    let hint = hint_on("size_hint_settings", 4).expect("a size hint for the target");

    assert_eq!(hint.write, "strings_length = 8");
    assert!(
        hint.message(None).starts_with(
            "no string on `test` needs more than 8 characters; `strings_length = 8` would save \
             20 bytes per string, "
        ),
        "{}",
        hint.message(None)
    );
}

/// A program that reads a string from outside gets no `strings_length`,
/// since that string could be longer.
#[test]
fn a_program_that_reads_strings_from_outside_gets_no_strings_length() {
    let all = hints("size_hints");

    assert!(
        !all.iter()
            .any(|hint| hint.write.starts_with("strings_length")),
        "{all:#?}"
    );
}
