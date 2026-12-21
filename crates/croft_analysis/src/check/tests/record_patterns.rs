//! Patterns written with braces, `Blocked { reason, at }`, which take an
//! error apart by its field names, the way it's made.

use super::{assert_error, errors};

/// A context with errors, an enum of them and an enum with fields, and a
/// function `count` giving back an `Int` from a `match` with `arms`.
fn count(arms: &[&str]) -> String {
    format!(
        "module shop\n\
         error Locked {{}}\n\
         error Blocked {{ reason: String & Length(0, 32), at: Int }}\n\
         error DoorError {{\n ..Locked\n ..Blocked\n }}\n\
         enum Coin {{ Gold(amount: Int), Copper }}\n\
         fn door(): Result<Int, DoorError> {{ Err(Locked) }}\n\
         fn coin(): Coin {{ Coin.Copper }}\n\
         fn count(): Int {{\n  match door() {{\n  {}\n  }}\n}}\n",
        arms.join("\n")
    )
}

#[test]
fn binds_an_errors_fields_by_name_in_any_order() {
    for pattern in [
        "Blocked { reason, at }",
        "Blocked { at, reason }",
        "Blocked { at, reason: why }",
        "DoorError.Blocked { reason, at }",
    ] {
        let value = match pattern.contains("why") {
            true => "at + why.length()",
            false => "at + reason.length()",
        };

        let arms = [
            "Ok(n) -> n".to_string(),
            format!("Err({pattern}) -> {value}"),
            "Err(Locked) -> 0".to_string(),
        ];
        let arms: Vec<&str> = arms.iter().map(String::as_str).collect();

        assert_eq!(errors(&count(&arms)), Vec::<String>::new(), "{pattern}");
    }
}

#[test]
fn gives_each_field_its_own_type() {
    let arms = [
        "Ok(n) -> n",
        "Err(Blocked { reason, at }) -> reason",
        "Err(Locked) -> 0",
    ];

    assert_error(&count(&arms), "expected `Int`, found `String`");
}

#[test]
fn matches_braces_holding_only_dots_like_the_name_alone() {
    let arms = ["Ok(n) -> n", "Err(Blocked { .. }) -> 1", "Err(Locked) -> 0"];
    assert_eq!(errors(&count(&arms)), Vec::<String>::new());

    let arms = ["Ok(n) -> n", "Err(Blocked {}) -> 1", "Err(Locked) -> 0"];
    assert_eq!(
        errors(&count(&arms)),
        vec!["this pattern leaves out `reason` and `at`: name every field, end it with `..` to skip the rest, as in `Blocked { reason, .. }`, or write `Blocked` on its own"]
    );
}

#[test]
fn counts_an_error_matched_with_braces_as_handled() {
    let arms = [
        "Ok(n) -> n",
        "Err(Blocked { reason, at }) -> at",
        "Err(Blocked(reason, at)) -> at",
        "Err(Locked) -> 0",
    ];

    assert_error(&count(&arms), "`Err(Blocked)` is handled more than once");

    let arms = ["Ok(n) -> n", "Err(Blocked { reason, at }) -> at"];
    assert_error(&count(&arms), "this match doesn't handle `Err(Locked)`");
}

#[test]
fn reports_a_field_the_error_does_not_have() {
    let arms = [
        "Ok(n) -> n",
        "Err(Blocked { reason, at, when }) -> at",
        "Err(Locked) -> 0",
    ];

    assert_eq!(errors(&count(&arms)), vec!["`Blocked` has no field `when`"]);
}

#[test]
fn reports_a_field_named_twice() {
    let arms = [
        "Ok(n) -> n",
        "Err(Blocked { reason, at, at: again }) -> at",
        "Err(Locked) -> 0",
    ];

    assert_eq!(errors(&count(&arms)), vec!["`at` is given more than once"]);
}

#[test]
fn needs_every_field_or_none() {
    let arms = [
        "Ok(n) -> n",
        "Err(Blocked { at }) -> at",
        "Err(Locked) -> 0",
    ];

    assert_eq!(
        errors(&count(&arms)),
        vec!["this pattern leaves out `reason`: name every field, end it with `..` to skip the rest, as in `Blocked { at, .. }`, or write `Blocked` on its own"]
    );
}

#[test]
fn keeps_brackets_for_a_variant_made_with_them() {
    let source = count(&["Ok(n) -> n", "Err(_) -> 0"]).replace(
        "fn coin(): Coin { Coin.Copper }",
        "fn coin(): Int {\n  match Coin.Copper {\n   Gold { amount } -> amount\n   Copper -> 0\n  }\n}",
    );

    assert_eq!(
        errors(&source),
        vec!["`Gold` is made with brackets, so its pattern takes them too: `Gold(amount)`"]
    );

    let arms = ["Ok { value: n } -> n", "Err(_) -> 0"];

    assert_eq!(
        errors(&count(&arms)),
        vec!["`Ok` is made with brackets, so its pattern takes them too: `Ok(value)`"]
    );
}

#[test]
fn keeps_a_variant_without_fields_to_its_name() {
    let source = count(&["Ok(n) -> n", "Err(_) -> 0"]).replace(
        "fn coin(): Coin { Coin.Copper }",
        "fn coin(): Int {\n  match Coin.Copper {\n   Gold(amount) -> amount\n   Copper {} -> 0\n  }\n}",
    );

    assert_eq!(
        errors(&source),
        vec!["`Copper` has no fields, so its pattern is just `Copper`"]
    );
}

/// A struct that isn't an error is taken apart the same way, and a field
/// can hold a number to match.
#[test]
fn takes_a_struct_apart_by_its_fields() {
    let source = "module shop\n\
                  struct Booking { cars: Int, vans: Int }\n\
                  fn kind(booking: Booking): Int {\n  match booking {\n  \
                  Booking { cars: 0, .. } -> 0\n  \
                  Booking { cars, vans } -> cars + vans\n  }\n}\n";

    assert_eq!(errors(source), Vec::<String>::new());
}

/// A struct pattern ending in `..` still names fields the struct has.
#[test]
fn reports_a_field_the_struct_hasnt_got() {
    let arms = [
        "Ok(n) -> n",
        "Err(Blocked { when, .. }) -> 1",
        "Err(Locked) -> 0",
    ];
    assert_eq!(errors(&count(&arms)), vec!["`Blocked` has no field `when`"]);
}
