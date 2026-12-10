//! An identity made from a whole number worked out at run time,
//! `TrackingId(number)`, in its own context, and read back with `.value`.

use super::{assert_error, check_files, errors};

/// A shipping context with `body` as a function there.
fn shipping(body: &str) -> String {
    format!(
        "context Shipping {{\n\
         export {{ TrackingId }}\n\
         identity TrackingId for Cargo: Int where Range(1, 999)\n\
         aggregate Cargo {{ id: TrackingId }}\n\
         {body}\n}}"
    )
}

#[test]
fn its_own_context_makes_an_identity_from_a_number() {
    let source = shipping(
        "fn track(number: Int): TrackingId = TrackingId(number)\n\
         fn next(id: TrackingId): TrackingId = TrackingId(id.value + 1)",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_known_number_that_breaks_its_constraints_is_an_error() {
    assert_error(
        &shipping("fn track(): TrackingId = TrackingId(1000)"),
        "`TrackingId` is given `1000` for `value`, which breaks `Range(1, 999)`",
    );
}

#[test]
fn it_takes_the_type_the_identity_is_built_on() {
    assert_error(
        &shipping("fn track(): TrackingId = TrackingId(\"7\")"),
        "expected `Int`, found `String`",
    );
}

#[test]
fn value_reads_the_number_anywhere() {
    let billing = "context Billing {\n\
                   import { TrackingId } from Shipping\n\
                   fn label(id: TrackingId): String = id.value.to_string()\n}";

    let result = check_files(&[&shipping(""), billing]);
    assert!(result.is_ok(), "{:?}", result.err());
}

#[test]
fn another_context_cant_make_one() {
    let billing = "context Billing {\n\
                   import { TrackingId } from Shipping\n\
                   fn track(number: Int): TrackingId = TrackingId(number)\n}";

    let errors = check_files(&[&shipping(""), billing])
        .err()
        .unwrap_or_default();

    assert_eq!(
        errors,
        vec![
            "only `Shipping` can make a `TrackingId`, so this context has to get one from `Shipping`"
                .to_string()
        ]
    );
}

#[test]
fn only_an_identity_built_on_int_is_made_from_a_number() {
    let source = "context Ports {\n\
                  identity Code for Port: String where Length(2, 5)\n\
                  aggregate Port { id: Code }\n\
                  fn code(text: String): Code = Code(text)\n}";

    assert_error(source, "`Code` is an identity, so it cannot be called");
}
