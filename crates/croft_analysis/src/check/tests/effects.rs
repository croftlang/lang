//! Where port calls and loops are allowed, and how failures are passed up.

use super::{assert_error, errors};

/// A game with a `Screen` port, a `Room` value and its errors, and `extra`
/// beside them.
fn game(extra: &str) -> String {
    format!(
        "module game\n\
         struct RoomId: Int\n\
         @port\nfn clear(): Unit\n\
         @port\nfn find(id: RoomId): Result<Room, NotFound>\n\
         struct Room {{\n id: RoomId\n lives: Int\n }}\n\
         error NotFound {{}}\n\
         error GameError {{\n ..NotFound\n }}\n\
         {extra}\n"
    )
}

#[test]
fn checks_failures_are_handled_and_can_be_passed_up() {
    let service = "@io\nfn run(id: RoomId): Result<Unit, NotFound> {\nfind(id)\nUnit\n} ";

    assert_error(
        &game(service),
        "this `Result` isn't handled: add `?`, or `or` and an error",
    );

    let service = "@io\nfn run(id: RoomId): Unit {\nfind(id)?\nUnit\n} ";

    assert_error(
        &game(service),
        "this body can't fail: give it a `Result` return type",
    );

    let service = "error Lost\n\
                   fn lose(): Result<Unit, Lost> { Err(Lost) }\n\
                   @io\nfn run(id: RoomId): Result<Unit, NotFound> {\nlose()?\n} ";

    assert_error(
        &game(service),
        "`NotFound` doesn't take in `Lost`, so it can't be passed up here",
    );
}

#[test]
fn checks_where_each_effect_is_allowed() {
    assert_error(
        &game("fn f(): Int {\n let lives = 2\n lives = 3\n 3\n}"),
        "`lives` is a `let`, so it can't be assigned: write `let mut lives` where it's named",
    );

    assert_eq!(
        errors(&game("fn f(): Unit {\n loop {\n break\n }\n}")),
        Vec::<String>::new()
    );

    assert_error(
        &game("@io\nfn run(): Unit {\nbreak\n} "),
        "`break` can only be used inside a loop",
    );

    assert_error(
        &game("fn f(): Unit { native beep() }"),
        "only an adapter can call native code such as `beep`",
    );
}

#[test]
fn counts_a_loop_through_a_range() {
    let service = "@io\nfn run(): Unit {\nloop (let row: Int & Range(0, 23)) {\nclear()\n}\n} ";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service = "@io\nfn run(): Unit {\nloop (let row: Int & Length(0, 23)) {\nUnit\n}\n} ";

    assert_eq!(
        errors(&game(service)),
        vec![
            "a counted loop needs a `Range` constraint, such as `& Range(0, 9)`",
            "`Length` checks a `String`, `Bytes`, `List`, `Set` or `Map` and can't be used on an `Int`",
        ]
    );
}

#[test]
fn gives_io_functions_their_command_line_arguments() {
    let service =
        "import { arguments } from std.console\n\n@io\nfn run(): Bool { arguments().contains(\"--demo\") } ";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service =
        "import { arguments } from std.console\n\n@io\nfn run(): Bool { arguments().contains(3) } ";
    assert_error(&game(service), "expected `String`, found `Int`");
}

#[test]
fn gives_io_functions_the_built_in_console() {
    let service = "import { print } from std.console\n\n@io\nfn run(): Unit { print(\"hello\") } ";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service = "import { print } from std.console\n\n@io\nfn run(): Unit { print(3) } ";
    assert_error(&game(service), "expected `String`, found `Int`");

    let service = "@io\nfn run(): Unit { std.console.shout(\"hello\") } ";
    assert_error(&game(service), "can't find `std.console.shout` here");
}

#[test]
fn reads_lines_and_prints_errors_through_the_built_in_console() {
    let service = "import { print_error, read_line } from std.console\n\n@io\nfn run(): Unit {\n  match read_line() {\n  Some(line) -> print_error(line)\n  None -> Unit\n  }\n} ";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service = "import { read_line } from std.console\n\n@io\nfn run(): String { read_line() } ";
    assert_error(&game(service), "expected `String`, found `Option<String>`");
}

#[test]
fn gives_io_functions_the_built_in_exit() {
    let service = "import { exit } from std.console\n\n@io\nfn run(): Unit { exit(3) } ";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service = "import { exit } from std.console\n\nfn run(): Unit { exit(3) } ";
    assert_error(
        &game(service),
        "`run` calls `exit`, a port, so it needs `@io`",
    );

    let service = "import { exit } from std.console\n\n@io\nfn run(): Unit { exit(256) } ";
    assert_error(
        &game(service),
        "`exit` is given `256` for `code`, which breaks `Range(0, 255)`",
    );
}

#[test]
fn checks_known_arguments_to_a_port_operation() {
    let source = game(
        "@port\nfn write(level: Int & Range(1, 3))\n@io\n\
         fn run(): Unit { write(level: 4) } ",
    );

    assert_error(
        &source,
        "`write` is given `4` for `level`, which breaks `Range(1, 3)`",
    );
}

#[test]
fn gives_back_unit_when_there_is_no_return_type() {
    let source = game(
        "@port\nfn write(text: String & Length(0, 65535))\n@io\n\
         fn run(): Unit { write(\"hi\") } \n\
         fn nothing() { Unit }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

/// A shop whose `StoreError` includes `Broken` and has its own variant
/// `Closed`, a `Narrow` enum that only includes `Broken`, a `Wrapped` enum
/// that only includes `StoreError`, `ShopError` declared with `shop_body`, and
/// `extra` beside them.
fn shop(shop_body: &str, extra: &str) -> String {
    format!(
        "module shop\n\
         error Broken {{}}\n\
         error Lost {{}}\n\
         error StoreError {{\n ..Broken\n Closed\n }}\n\
         error Narrow {{\n ..Broken\n }}\n\
         error Wrapped {{\n ..StoreError\n }}\n\
         error ShopError {{\n {shop_body}\n }}\n\
         fn store(): Result<Int, StoreError> {{ Err(StoreError.Closed) }}\n\
         fn narrow(): Result<Int, Narrow> {{ Err(Broken) }}\n\
         fn wrapped(): Result<Int, Wrapped> {{ store() }}\n\
         {extra}\n\
         "
    )
}

/// An enum with a variant of its own is only passed up through an error type
/// that includes it, since nothing else can hold that variant.
#[test]
fn an_enum_with_its_own_variants_passes_up_only_where_it_is_taken_in() {
    let pass_up = "fn buy(): Result<Int, ShopError> {\n let n = store()?\n n\n }";

    assert_error(
        &shop("..Broken", pass_up),
        "`ShopError` doesn't take in `StoreError`, so it can't be passed up here",
    );
    assert_error(
        &shop("..Broken\n Closed", pass_up),
        "`ShopError` doesn't take in `StoreError`, so it can't be passed up here",
    );
    assert_eq!(errors(&shop("..StoreError", pass_up)), Vec::<String>::new());
    assert_eq!(errors(&shop("..Wrapped", pass_up)), Vec::<String>::new());

    let pass_wrapped = "fn buy(): Result<Int, ShopError> {\n let n = wrapped()?\n n\n }";

    assert_error(
        &shop("..Broken", pass_wrapped),
        "`ShopError` doesn't take in `Wrapped`, so it can't be passed up here",
    );
    assert_eq!(
        errors(&shop("..StoreError", pass_wrapped)),
        Vec::<String>::new()
    );
}

/// An enum with no variants of its own passes up through any error type that
/// takes every error it includes.
#[test]
fn an_enum_of_only_taken_in_errors_passes_up_where_they_all_do() {
    let pass_up = "fn buy(): Result<Int, ShopError> {\n let n = narrow()?\n n\n }";

    assert_eq!(
        errors(&shop("..Broken\n ..Lost", pass_up)),
        Vec::<String>::new()
    );
    assert_eq!(
        errors(&shop("..Broken\n Closed", pass_up)),
        Vec::<String>::new()
    );
    assert_error(
        &shop("..Lost", pass_up),
        "`ShopError` doesn't take in `Narrow`, so it can't be passed up here",
    );
}

/// The same rule holds wherever one error type is given for another: a
/// result given back whole, a value given to a typed `let`, and `or`.
#[test]
fn an_enum_with_its_own_variants_is_not_taken_for_another_enum() {
    assert_error(
        &shop("..Broken", "fn buy(): Result<Int, ShopError> { store() }"),
        "expected `Result<Int, ShopError>`, found `Result<Int, StoreError>`",
    );
    assert_error(
        &shop(
            "..Broken",
            "fn pick(): ShopError {\n let error: ShopError = StoreError.Closed\n error\n }",
        ),
        "expected `ShopError`, found `StoreError`",
    );
    assert_error(
        &shop(
            "..Broken",
            "fn buy(): Result<Int, ShopError> {\n let n = narrow() or StoreError.Closed\n n\n }",
        ),
        "`ShopError` doesn't take in `StoreError`, so it can't be passed up here",
    );
}

#[test]
fn calls_a_port_inside_a_constraints_arguments() {
    let function = "import { arguments } from std.console\n\n\
                    @io\nfn run(): Int {\n\
                    let most: Int & AtLeast(arguments().length()) = 40\n\
                    let mut total = 0\n\
                    loop (let i: Int & Range(0, arguments().length())) {\n\
                    total = total + i\n\
                    }\n\
                    most + total\n\
                    }\n\
                    @constraint\nfn AtLeast(number: Int, low: Int): Bool { number >= low }";

    assert_eq!(errors(&game(function)), Vec::<String>::new());
}
