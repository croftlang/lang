//! Adapters written as a header line that claims the rest of the file.

use super::{only_context, parse_error, parse_ok};
use crate::ast::{ContextItem, FunctionKind};

#[test]
fn reads_an_adapter_header_line_that_claims_the_rest_of_the_file() {
    let source = "context Time\n\nport Clock {\n  fn now(): Int\n}\n\n\
                  // Always the same time.\nadapter FixedClock for Clock\n\n\
                  start: Int = 3\n\n// Gives the time.\nfn now() = start\n";
    let file = parse_ok(source);

    let [ContextItem::Port(_), ContextItem::Adapter(adapter)] = &only_context(&file).items[..]
    else {
        panic!("expected a port and an adapter")
    };

    assert_eq!(adapter.name.name, "FixedClock");
    assert_eq!(adapter.doc, ["Always the same time."]);
    assert_eq!(adapter.port.text(), "Clock");
    assert_eq!(adapter.fields.len(), 1);
    assert_eq!(adapter.fields[0].name.name, "start");
    assert_eq!(adapter.operations.len(), 1);
    assert_eq!(adapter.operations[0].doc, ["Gives the time."]);
    assert_eq!(adapter.operations[0].kind, FunctionKind::Operation);
}

#[test]
fn reads_a_braced_adapter_after_a_context_header_line() {
    let source =
        "context Time\nadapter FixedClock for Clock {\n  fn now() = 3\n}\n\nfn later(): Int = 4\n";
    let file = parse_ok(source);

    let [ContextItem::Adapter(adapter), ContextItem::Function(_)] = &only_context(&file).items[..]
    else {
        panic!("expected an adapter and a function")
    };

    assert_eq!(adapter.operations.len(), 1);
}

#[test]
fn reports_an_adapter_written_wrongly() {
    assert_eq!(
        parse_error("context Time {\n  adapter FixedClock for Clock\n  fn now() = 3\n}"),
        "an adapter inside a braced context must be braced too: `adapter FixedClock for Clock { ... }`"
    );

    assert_eq!(
        parse_error(
            "context Time\nadapter FixedClock for Clock\n\nport Timer {\n  fn tick(): Int\n}\n"
        ),
        "an adapter holds only its fields and its operations, each written with `fn`"
    );

    assert_eq!(
        parse_error("context Time\nadapter FixedClock for Clock\n\nfn private now() = 3\n"),
        "`private` is gone, so drop it: a context's or a service's `export` decides what other code can call"
    );

    assert_eq!(
        parse_error("context Time\nadapter FixedClock for Clock = {\n}\n"),
        "an adapter's fields and operations go straight in braces, with no `=`: `adapter FixedClock for Clock { ... }`"
    );
}
