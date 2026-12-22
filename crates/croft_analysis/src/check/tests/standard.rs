//! Standard modules written in Croft, such as `std.files`.

use super::{assert_error, errors};

const NOTES: &str = "module notes\n\
     import { FileError, NotFound, read, read_part, size, write } from std.files\n\
     @export\n@io\nfn run(): Result<Unit, FileError> {\n\
         let data = read(\"notes.txt\", 4096)?\n\
         write(\"copy.txt\", data)\n\
     } \n\
     \n\
     module program\nimport { run } from notes\nimport { FileError } from std.files\n@io\nfn main(): Result<Unit, FileError> { run() }\n";

#[test]
fn joins_a_standard_context_when_it_is_imported() {
    assert_eq!(errors(NOTES), Vec::<String>::new());
}

#[test]
fn names_the_import_a_standard_name_needs() {
    let source = NOTES.replace(
        "import { FileError, NotFound, read, read_part, size, write } from std.files\n",
        "",
    );

    assert_eq!(
        errors(&source),
        ["`FileError` needs `import { FileError } from std.files`",]
    );

    let source = NOTES.replace("NotFound, read, ", "NotFound, ");

    assert_eq!(
        errors(&source),
        ["`read` needs `import { read } from std.files`"]
    );
}

#[test]
fn reports_a_name_a_standard_context_does_not_export() {
    let source = NOTES.replace("NotFound, ", "Missing, ");
    assert_error(&source, "module `std.files` doesn't export `Missing`");
}

/// `read` says the most it reads, which sizes its result, so a
/// number not known when the program is compiled is an error, as is one
/// outside `Range(1, 65535)`. Leaving it out names it.
#[test]
fn reads_a_file_of_at_most_a_known_size() {
    let read = |given: &str| NOTES.replace("let data = read(\"notes.txt\", 4096)?", given);

    let limit = "let limit = 512\nlet data = read(\"notes.txt\", limit * 2)?";
    assert_eq!(errors(&read(limit)), Vec::<String>::new());

    assert_error(
        &read("let data = read(\"notes.txt\")?"),
        "`read` needs a value for `most`",
    );

    assert_error(
        &read("let data = read(\"notes.txt\", 70000)?"),
        "`read` is given `70000` for `most`, which breaks `Range(1, 65535)`",
    );

    let measured = "let first = read(\"notes.txt\", 16)?\n\
                    let data = read(\"notes.txt\", first.length())?";

    assert_error(
        &read(measured),
        "`most` must be known when the program is compiled, since it says how much room \
         `read` keeps for its result: use a number or a constant",
    );
}

/// `read_part` says how many bytes it reads, which sizes its result,
/// so a length not known when the program is compiled is an error, as is
/// one outside `Range(1, 65535)` or an offset below 0. The offset may be
/// known only when it runs.
#[test]
fn reads_part_of_a_file_of_a_known_length() {
    let read = |given: &str| NOTES.replace("let data = read(\"notes.txt\", 4096)?", given);

    let offset = "let total = size(\"notes.txt\")?\n\
                  let data = read_part(\"notes.txt\", total - 16, 16)?";
    assert_eq!(errors(&read(offset)), Vec::<String>::new());

    assert_error(
        &read("let data = read_part(\"notes.txt\", 0, 0)?"),
        "`read_part` is given `0` for `length`, which breaks `Range(1, 65535)`",
    );

    assert_error(
        &read("let data = read_part(\"notes.txt\", -1, 16)?"),
        "`read_part` is given `-1` for `offset`, which breaks `Range(0, 2147483647)`",
    );

    let measured = "let total = size(\"notes.txt\")?\n\
                    let data = read_part(\"notes.txt\", 0, total)?";

    assert_error(
        &read(measured),
        "`length` must be known when the program is compiled, since it says how much room \
         `read_part` keeps for its result: use a number or a constant",
    );
}

/// A game rolling a die through std.random, with `roll` in its body.
fn dice(roll: &str) -> String {
    format!(
        "module dice\n\
         import {{ between }} from std.random\n\
         @export\n@io\nfn run(sides: Int): Int {{\n{roll}\n}} \n\
         \n\
         module program\nimport {{ run }} from dice\n@io\nfn main(): Unit {{\nrun(6)\nUnit\n}}\n"
    )
}

#[test]
fn joins_std_random_when_it_is_imported() {
    assert_eq!(errors(&dice("between(1, sides)")), Vec::<String>::new());
    assert_eq!(errors(&dice("between(4, 4)")), Vec::<String>::new());
}

/// `low <= high` is the caller's to keep, so known numbers that break it
/// are an error, and unknown ones are left to the program.
#[test]
fn reports_a_known_low_above_high() {
    assert_error(
        &dice("between(6, 1)"),
        "`between` is given `1` for `high`, which breaks `AtLeast(low)`, with `low` given `6`",
    );

    assert_error(
        &dice("let low = 7\nbetween(low, 6)"),
        "`between` is given `6` for `high`, which breaks `AtLeast(low)`, with `low` given `7`",
    );

    assert_eq!(errors(&dice("between(sides, 1)")), Vec::<String>::new());
}

/// A calendar that makes `date` from Std.Time.
fn calendar(date: &str) -> String {
    format!(
        "module calendar\n\
         import {{ Date }} from std.time\n\
         @export\nfn due(): Date {{ {date} }}\n\
         \n\
         module program\nimport {{ due }} from calendar\nfn run(): Unit {{\ndue()\nUnit\n}} \n"
    )
}

/// A `Date` is a day the calendar has: 30 February is an error, and 29
/// February only in a leap year.
#[test]
fn reports_a_known_date_that_does_not_exist() {
    let broken = |date: &str| format!("`{date}` breaks `Date`'s invariant `DayInMonth`");

    for date in [
        "Date { year: 2025, month: 2, day: 29 }",
        "Date { year: 1900, month: 2, day: 29 }",
        "Date { year: 2024, month: 2, day: 30 }",
        "Date { year: 2026, month: 4, day: 31 }",
        "Date { year: 2026, month: 11, day: 31 }",
    ] {
        assert_error(&calendar(date), &broken(date));
    }

    for date in [
        "Date { year: 2024, month: 2, day: 29 }",
        "Date { year: 2000, month: 2, day: 29 }",
        "Date { year: 2026, month: 2, day: 28 }",
        "Date { year: 2026, month: 4, day: 30 }",
        "Date { year: 2026, month: 12, day: 31 }",
        "Date { year: 2026, month: 7, day: 31 }",
        "Date { year: 2026, month: 8, day: 31 }",
    ] {
        assert_eq!(errors(&calendar(date)), Vec::<String>::new(), "{date}");
    }
}

/// Std.Time's `add_days`, called with `date` and `days`.
fn adding_days(date: &str, days: &str) -> String {
    format!(
        "module calendar\n\
         import {{ Date, add_days }} from std.time\n\
         fn later(): Int {{ add_days({date}, {days}).year }}\n\
         "
    )
}

#[test]
fn a_date_past_the_calendar_from_known_values_is_an_error_at_the_call() {
    assert_error(
        &adding_days("Date { year: 9999, month: 12, day: 31 }", "1"),
        "`add_days(Date { year: 9999, month: 12, day: 31 }, 1)` calls `date_from_day_number(3652365)`, whose `number` breaks `Range(306, LAST_DAY)`",
    );

    assert_eq!(
        errors(&adding_days("Date { year: 2026, month: 12, day: 31 }", "1")),
        Vec::<String>::new()
    );
}

/// Games held in leap years, with the rules Std.Time exports: a
/// constraint built on `is_leap_year`, and `DayInMonth` on a field.
fn games(year: &str) -> String {
    format!(
        "module calendar\n\
         import {{ Date, DayInMonth, is_leap_year }} from std.time\n\
         @constraint\nfn LeapYear(year: Int): Bool {{ is_leap_year(year) }}\n\
         @export\nstruct Games {{\n year: Int & LeapYear\n opening: Date & DayInMonth\n}}\n\
         @export\nfn held(): Games {{ Games {{ year: {year}, opening: Date {{ year: 2024, month: 7, day: 26 }} }} }}\n\
         \n\
         module program\nimport {{ held }} from calendar\nfn run(): Unit {{\nheld()\nUnit\n}} \n"
    )
}

/// `DayInMonth` and `is_leap_year` are Std.Time's to share, so a program's
/// own rules can use them, and a known year that isn't a leap year is an
/// error.
#[test]
fn uses_the_calendar_rules_std_time_exports() {
    for year in ["2024", "2000", "1996"] {
        assert_eq!(errors(&games(year)), Vec::<String>::new(), "{year}");
    }

    for year in ["2025", "1900", "2100"] {
        assert_error(
            &games(year),
            &format!("`Games` is given `{year}` for `year`, which breaks `LeapYear`"),
        );
    }
}
