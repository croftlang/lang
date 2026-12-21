//! What an error's fields can hold: another error directly, whether one
//! error or an enum of errors, but never the error itself, and
//! never an error inside a list, option or other value.

use super::{assert_error, dungeon, errors};

/// A context with errors that hold others: in `Room`, in an enum with a
/// variant of its own, and two deep, with `extra` beside them.
fn doors(extra: &str) -> String {
    dungeon(&format!(
        "error Full {{}}\n\
         error Lost {{ why: Blocked }}\n\
         error RoomError {{\n ..Full\n ..Lost\n }}\n\
         error Locked {{}}\n\
         error Blocked {{ at: Int }}\n\
         error DoorError {{\n ..Locked\n ..Blocked\n Jammed(inner: Locked)\n }}\n\
         error Wrapped {{ inner: Locked }}\n\
         error Carried {{ inner: Wrapped, note: Int }}\n\
         error AnyDoor {{ inner: DoorError }}\n\
         error InRoom {{ inner: RoomError }}\n\
         {extra}"
    ))
}

#[test]
fn an_error_can_hold_another_error_directly() {
    let source = doors(
        "fn a(error: Carried): Int { error.note }\n\
         fn b(): Result<Int, AnyDoor> { Err(AnyDoor { inner: DoorError.Jammed(inner: Locked) }) }\n\
         fn c(): Result<Int, InRoom> { Err(InRoom { inner: Lost { why: Blocked { at: 3 } } }) }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn says_an_error_cant_hold_itself() {
    assert_error(
        &doors("error Loop { inner: Loop }\nerror Uses {\n ..Loop\n }"),
        "error `Loop` can't hold itself, but its field `inner` can; \
         give `inner` an error that never holds `Loop`",
    );

    assert_error(
        &doors("error Either {\n ..Locked\n ..Loop\n }\nerror Loop { inner: Either }"),
        "error `Loop` can't hold itself, but its field `inner` can; \
         give `inner` an error that never holds `Loop`",
    );

    assert_eq!(
        errors(&doors(
            "error Ping { pong: Pong }\nerror Pong { ping: Ping }\nerror Uses {\n ..Ping\n ..Pong\n }"
        )),
        vec![
            "error `Ping` can't hold itself, but its field `pong` can; \
             give `pong` an error that never holds `Ping`",
            "error `Pong` can't hold itself, but its field `ping` can; \
             give `ping` an error that never holds `Pong`",
        ],
    );
}

#[test]
fn says_an_enum_variant_cant_hold_itself() {
    assert_error(
        &doors("error Spin {\n ..Locked\n Again(inner: Spin)\n }"),
        "error `Spin.Again` can't hold itself, but its field `inner` can; \
         give `inner` an error that never holds `Spin.Again`",
    );
}

#[test]
fn says_an_error_holds_another_only_directly() {
    assert_error(
        &doors("error Many { all: List<Locked> & Length(0, 16) }\nerror Uses {\n ..Many\n }"),
        "error `Many` can only hold another error directly, but its field `all` keeps \
         `Locked` inside `List<Locked>`; give `Many` a field of type `Locked` instead",
    );

    assert_error(
        &doors("error Maybe { inner: Option<Blocked> }\nerror Uses {\n ..Maybe\n }"),
        "error `Maybe` can only hold another error directly, but its field `inner` keeps \
         `Blocked` inside `Option<Blocked>`; give `Maybe` a field of type `Blocked` instead",
    );

    assert_error(
        &doors("struct Holder { error: Locked }\nerror Held { holder: Holder }\nerror Uses {\n ..Held\n }"),
        "error `Held` can only hold another error directly, but its field `holder` keeps \
         `Locked` inside `Holder`; give `Held` a field of type `Locked` instead",
    );

    assert_error(
        &doors("enum Box {\n Full(error: Wrapped)\n Empty\n }\nerror Boxed { inner: Box }\nerror Uses {\n ..Boxed\n ..Wrapped\n }"),
        "error `Boxed` can only hold another error directly, but its field `inner` keeps \
         `Wrapped` inside `Box`; give `Boxed` a field of type `Wrapped` instead",
    );
}

#[test]
fn a_value_or_list_can_still_hold_errors_outside_an_error() {
    let source = doors(
        "struct Holder { error: Carried }\n\
         fn a(): List<Locked> { [Locked] }\n\
         fn b(holder: Holder): Int { holder.error.note }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}
