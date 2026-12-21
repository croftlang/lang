//! What can come before a variant in a `match` arm: the type being matched
//! there, written any way that type can be written, and nothing else.

use super::{assert_error, errors};

/// A shop with an enum, an enum of a room's errors, another enum of errors, an enum
/// that includes another and an imported standard error, with `extra` added.
fn shop(extra: &str) -> String {
    format!(
        "module shop\n\
         import {{ FileError, FileError as Problem }} from std.files\n\
         struct RoomId: Int\n\
         error Locked {{}}\n\
         error Flooded {{}}\n\
         error RoomError {{\n ..Locked\n ..Flooded\n }}\n\
         error Lost {{}}\n\
         enum Coin {{ Gold(amount: Int), Copper }}\n\
         enum Purse {{ Holds(coin: Coin), Empty }}\n\
         error DoorError {{\n ..RoomError\n ..Lost\n }}\n\
         error StoreError {{\n ..Lost\n Closed\n }}\n\
         error Wrapped {{\n ..StoreError\n }}\n\
         fn open(): Result<Int, FileError> {{ Err(FileError.NotFound) }}\n\
         {extra}\n"
    )
}

/// A function giving back an `Int` from a `match` on a parameter of type
/// `ty` with `arms`, one per line.
fn matching(ty: &str, arms: &[&str]) -> String {
    shop(&format!(
        "fn count(held: {ty}): Int {{\n  match held {{\n  {}\n  }}\n}}",
        arms.join("\n")
    ))
}

#[test]
fn accepts_the_type_being_matched_written_any_way_it_can_be() {
    for copper in ["Copper", "Coin.Copper", "shop.Coin.Copper"] {
        let arms = ["Gold(n) -> n", &format!("{copper} -> 1")];

        assert_eq!(errors(&matching("Coin", &arms)), Vec::<String>::new());
    }

    for found in [
        "NotFound",
        "FileError.NotFound",
        "Problem.NotFound",
        "std.files.FileError.NotFound",
        "std.files.NotFound",
    ] {
        let arms = [&format!("{found} -> 1"), "_ -> 2"];

        assert_eq!(errors(&matching("FileError", &arms)), Vec::<String>::new());
    }
}

#[test]
fn accepts_an_included_errors_own_name_and_the_enum_that_declares_a_variant() {
    for locked in ["Locked", "RoomError.Locked"] {
        let arms = [&format!("{locked} -> 1"), "Flooded -> 2"];

        assert_eq!(errors(&matching("RoomError", &arms)), Vec::<String>::new());
    }

    for locked in [
        "Locked",
        "RoomError.Locked",
        "DoorError.Locked",
        "shop.DoorError.Locked",
    ] {
        let arms = [
            &format!("{locked} -> 1"),
            "RoomError.Flooded -> 2",
            "shop.Lost -> 3",
        ];

        assert_eq!(errors(&matching("DoorError", &arms)), Vec::<String>::new());
    }

    for closed in ["Closed", "Wrapped.Closed", "StoreError.Closed"] {
        let arms = [&format!("{closed} -> 1"), "Lost -> 2"];

        assert_eq!(errors(&matching("Wrapped", &arms)), Vec::<String>::new());
    }
}

#[test]
fn reports_a_prefix_that_isnt_the_type_being_matched() {
    let cases = [
        ("Coin", "Bogus.Copper", "`Bogus` isn't `Coin`"),
        ("Coin", "Zed.Coin.Copper", "`Zed.Coin` isn't `Coin`"),
        ("Coin", "Purse.Copper", "`Purse` isn't `Coin`"),
        ("Coin", "shop.Purse.Copper", "`shop.Purse` isn't `Coin`"),
        (
            "Coin",
            "std.files.FileError.Copper",
            "`std.files.FileError` isn't `Coin`",
        ),
        ("DoorError", "Lost.Lost", "`Lost` isn't `DoorError`"),
        (
            "DoorError",
            "StoreError.Lost",
            "`StoreError` isn't `DoorError`",
        ),
        ("Wrapped", "Lost.Closed", "`Lost` isn't `Wrapped`"),
    ];

    for (ty, arm, prefix) in cases {
        let arms = [&format!("{arm} -> 1"), "_ -> 2"];

        assert_error(
            &matching(ty, &arms),
            &format!("{prefix}, the type this arm matches"),
        );
    }
}

#[test]
fn reports_a_wrong_prefix_at_any_depth() {
    let arms = ["Ok(n) -> n", "Err(Bogus.NotFound) -> 1", "Err(other) -> 2"];

    assert_error(
        &matching("Result<Int, FileError>", &arms),
        "`Bogus` isn't `FileError`, the type this arm matches",
    );

    let arms = [
        "Some(Holds(Purse.Gold(n))) -> n",
        "Some(Purse.Holds(Coin.Copper)) -> 1",
        "Some(Empty) -> 0",
        "None -> 9",
    ];

    assert_error(
        &matching("Option<Purse>", &arms),
        "`Purse` isn't `Coin`, the type this arm matches",
    );
}

#[test]
fn reports_anything_in_front_of_a_built_in_variant_or_the_wildcard() {
    assert_error(
        &matching("Option<Int>", &["Option.Some(n) -> n", "None -> 0"]),
        "`Some` is built in, so write it without `Option.` in front",
    );

    assert_error(
        &matching("Result<Int, Lost>", &["Ok(n) -> n", "Bogus.Err(e) -> 0"]),
        "`Err` is built in, so write it without `Bogus.` in front",
    );

    assert_error(
        &matching("Coin", &["Copper -> 1", "Coin._ -> 0"]),
        "`_` stands for every variant left, so write it without `Coin.` in front",
    );
}

#[test]
fn reports_anything_in_front_of_the_wildcard_at_any_depth() {
    let cases: [(&str, &[&str], &str); 4] = [
        (
            "Option<Coin>",
            &["Some(Coin.Copper) -> 1", "Some(Coin._) -> 2", "None -> 0"],
            "Coin",
        ),
        (
            "Option<Purse>",
            &[
                "Some(Holds(shop.Coin._)) -> 1",
                "Some(Empty) -> 2",
                "None -> 0",
            ],
            "shop.Coin",
        ),
        (
            "Result<Int, DoorError>",
            &["Ok(n) -> n", "Err(DoorError._) -> 1"],
            "DoorError",
        ),
        (
            "Result<Int, Short>",
            &["Ok(n) -> n", "Err(Short { coin: Coin._ }) -> 1"],
            "Coin",
        ),
    ];

    for (ty, arms, front) in cases {
        let source =
            matching(ty, arms).replace("fn count(", "error Short { coin: Coin }\nfn count(");

        assert_error(
            &source,
            &format!("`_` stands for every variant left, so write it without `{front}.` in front"),
        );
    }
}

#[test]
fn reports_a_wildcard_naming_fields_at_any_depth() {
    let arms = ["Some(Copper) -> 1", "Some(_(n)) -> n", "None -> 0"];

    assert_error(
        &matching("Option<Coin>", &arms),
        "`_` stands for several variants, so it can't name their fields",
    );
}
