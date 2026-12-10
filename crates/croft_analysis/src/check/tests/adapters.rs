//! Adapters written as header lines, and split across files.

use croft_syntax::{parse, SourceId};

use super::check_files;

/// The port every test's adapter is for.
const CLOCK: &str = "context Time\n\nport Clock {\n  fn now(): Int\n  fn later(): Int\n}\n\n\
                     port Timer {\n  fn tick(): Int\n}\n";

/// Checks `sources` as one program and gives back each error with the index
/// of the file it's reported in and its line.
fn placed_errors(sources: &[&str]) -> Vec<(u32, u32, String)> {
    let files = (sources.iter().enumerate())
        .map(|(index, source)| parse(source, SourceId(index as u32)).expect("valid syntax"))
        .collect();

    match crate::check::check(files, None) {
        Ok(_) => Vec::new(),
        Err(errors) => (errors.into_iter())
            .map(|error| (error.span.source.0, error.span.line, error.message))
            .collect(),
    }
}

#[test]
fn checks_an_adapter_header_line_that_claims_the_rest_of_the_file() {
    let adapter = "context Time\nadapter FixedClock for Clock\n\nstart: Int = 3\n\n\
                   fn now() = start\nfn later() = start + 1\n";

    let program = check_files(&[CLOCK, adapter]).expect("no errors");
    let clock = &program.contexts["Time"].adapters[0];

    assert_eq!(clock.fields.len(), 1);
    assert_eq!(clock.operations.len(), 2);
}

#[test]
fn merges_an_adapter_split_across_files() {
    let first =
        "context Time\nadapter FixedClock for Clock\n\nstart: Int = 3\n\nfn now() = start\n";
    let second = "context Time\nadapter FixedClock for Clock\n\nfn later() = start + 1\n";

    let program = check_files(&[CLOCK, first, second]).expect("no errors");
    let adapters = &program.contexts["Time"].adapters;

    assert_eq!(adapters.len(), 1);
    assert_eq!(adapters[0].fields.len(), 1);
    assert_eq!(adapters[0].operations.len(), 2);
}

#[test]
fn checks_the_parts_of_a_split_adapter_together() {
    let first =
        "context Time\nadapter FixedClock for Clock\n\nstart: Int = 3\n\nfn now() = start\n";

    // Neither part provides `later`.
    let second = "context Time\nadapter FixedClock for Clock\n\nstep: Int = 1\n";

    assert_eq!(
        placed_errors(&[CLOCK, first, second]),
        [(
            1,
            2,
            "adapter `FixedClock` does not provide `later` from port `Clock`".to_string()
        )]
    );

    // Each mistake is reported in the file it's written in.
    let second = "context Time\nadapter FixedClock for Clock\n\nstart: Int = 4\n\n\
                  fn later() = 1\nfn now() = 2\nfn tick() = 3\n";

    assert_eq!(
        placed_errors(&[CLOCK, first, second]),
        [
            (2, 4, "field `start` is declared more than once".to_string()),
            (
                2,
                7,
                "operation `now` is declared more than once".to_string()
            ),
            (2, 8, "port `Clock` has no operation `tick`".to_string()),
        ]
    );

    let second = "context Time\nadapter FixedClock for Clock\n\nfn later() {\n  1 > 0\n} = 1\n";

    assert_eq!(
        placed_errors(&[CLOCK, first, second]),
        [(
            2,
            5,
            "an adapter operation can't have a contract block: put `1 > 0` on `later` in port `Clock`"
                .to_string()
        )]
    );
}

#[test]
fn reports_an_operation_an_adapter_declares_twice() {
    let adapter = "context Time {\n  adapter FixedClock for Clock {\n    fn now() = 1\n    \
                   fn later() = 2\n    fn now() = 3\n  }\n}\n";

    assert_eq!(
        placed_errors(&[CLOCK, adapter]),
        [(
            1,
            5,
            "operation `now` is declared more than once".to_string()
        )]
    );
}

#[test]
fn reports_parts_of_an_adapter_for_different_ports() {
    let first = "context Time\nadapter FixedClock for Clock\n\nfn now() = 1\nfn later() = 2\n";
    let second = "context Time\nadapter FixedClock for Timer\n\nfn tick() = 3\n";

    assert_eq!(
        placed_errors(&[CLOCK, first, second]),
        [(
            2,
            2,
            "`FixedClock` is an adapter for `Clock` in another file, but this part is for `Timer`: \
             write `adapter FixedClock for Clock` in every file"
                .to_string()
        )]
    );

    let both = "context Time {\n  adapter FixedClock for Clock {\n    fn now() = 1\n    \
                fn later() = 2\n  }\n\n  adapter FixedClock for Timer {\n    fn tick() = 3\n  }\n}\n";

    assert_eq!(
        placed_errors(&[CLOCK, both]),
        [(
            1,
            7,
            "`FixedClock` is an adapter for `Clock` earlier in this file, but this part is for `Timer`: \
             write `adapter FixedClock for Clock` in every part"
                .to_string()
        )]
    );
}
