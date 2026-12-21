//! Where port calls and loops are allowed, and how failures are passed up.

use super::{assert_error, errors};

/// A game with a `Screen` port, a `Room` value and its errors, and `extra`
/// beside them.
fn game(extra: &str) -> String {
    format!(
        "module game\n\
         value RoomId: Int\n\
         @port\nfn clear(): Unit\n@\
         port\nfn find(id: RoomId): Result<Room, NotFound>\n\
         value Room {{\n id: RoomId\n lives: Int\n }}\n\
         error NotFound\n\
         enum GameError {{\n include NotFound\n }}\n\
         {extra}\n"
    )
}

#[test]
fn checks_failures_are_handled_and_can_be_passed_up() {
    let service =
        "@io\nfn run(id: RoomId): Result<Unit, NotFound> {\n} = {\nStore.find(id)\nUnit\n} ";

    assert_error(
        &game(service),
        "this `Result` isn't handled: add `?`, or `or` and an error",
    );

    let service = "@io\nfn run(id: RoomId): Unit {\n} = {\nStore.find(id)?\nUnit\n} ";

    assert_error(
        &game(service),
        "this body can't fail: give it a `Result` return type",
    );

    let service = "error Lost\n\
                   fn lose(): Result<Unit, Lost> = Err(Lost)\n\
                   @io\nfn run(id: RoomId): Result<Unit, NotFound> = {\nlose()?\n} ";

    assert_error(
        &game(service),
        "`NotFound` doesn't include `Lost`, so it can't be passed up here",
    );
}

#[test]
fn checks_where_each_effect_is_allowed() {
    assert_error(
        &game("fn f(): Int = {\n lives = 3\n 3\n}"),
        "`set` only works in adapters and services",
    );

    assert_error(
        &game("fn f(): Unit = {\n loop {\n break\n }\n}"),
        "only services and adapters can loop; use a list method such as `map` here",
    );

    assert_error(
        &game("@io\nfn run(): Unit = {\nbreak\n} "),
        "`break` can only be used inside a loop",
    );

    assert_error(
        &game("fn f(): Unit = native beep()"),
        "only an adapter can call native code such as `beep`",
    );
}

#[test]
fn counts_a_loop_through_a_range() {
    let service =
        "@io\nfn run(): Unit {\n} = {\nloop (let row where Range(0, 23)) {\nScreen.clear()\n}\n} ";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service = "@io\nfn run(): Unit = {\nloop (let row where Length(0, 23)) {\nUnit\n}\n} ";

    assert_eq!(
        errors(&game(service)),
        vec![
            "a counted loop needs a `Range` constraint, such as `where Range(0, 9)`",
            "`Length` checks a `String`, `Bytes`, `List`, `Set` or `Map` and can't be used on an `Int`",
        ]
    );
}

#[test]
fn gives_services_their_command_line_arguments() {
    let service =
        "import { arguments } from std.console\n\n@io\nfn run(): Bool {\n} = arguments().contains(\"--demo\") ";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service =
        "import { arguments } from std.console\n\n@io\nfn run(): Bool {\n} = arguments().contains(3) ";
    assert_error(&game(service), "expected `String`, found `Int`");
}

#[test]
fn gives_services_the_built_in_console() {
    let service =
        "import { print } from std.console\n\n@io\nfn run(): Unit {\n} = print(\"hello\") ";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service = "import { print } from std.console\n\n@io\nfn run(): Unit {\n} = print(3) ";
    assert_error(&game(service), "expected `String`, found `Int`");

    let service = "@io\nfn run(): Unit {\n} = Console.shout(\"hello\") ";
    assert_error(&game(service), "port `Console` has no operation `shout`");
}

#[test]
fn reads_lines_and_prints_errors_through_the_built_in_console() {
    let service = "import { print_error, read_line } from std.console\n\n@io\nfn run(): Unit {\n} = match read_line() {\nSome(line) -> print_error(line)\nNone -> Unit\n} ";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service =
        "import { read_line } from std.console\n\n@io\nfn run(): String {\n} = read_line() ";
    assert_error(&game(service), "expected `String`, found `Option<String>`");
}

#[test]
fn gives_services_the_built_in_process() {
    let service = "import { exit } from std.console\n\n@io\nfn run(): Unit {\n} = exit(3) ";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service = "import { exit } from std.console\n\n fn run(): Unit = exit(3) ";
    assert_error(&game(service), "can't find `Process.exit` here");

    let service = "import { exit } from std.console\n\n@io\nfn run(): Unit {\n} = exit(256) ";
    assert_error(
        &game(service),
        "`Process.exit` is given `256` for `code`, which breaks `Range(0, 255)`",
    );
}

#[test]
fn checks_known_arguments_to_a_port_operation() {
    let source = game(
        "@port\nfn write(level: Int where Range(1, 3))\n@io\n\
         fn run(): Unit {\n} = write(level: 4) ",
    );

    assert_error(
        &source,
        "`Log.write` is given `4` for `level`, which breaks `Range(1, 3)`",
    );
}

#[test]
fn gives_back_unit_when_there_is_no_return_type() {
    let source = game(
        "@port\nfn write(text: String)\n@io\n\
         fn run(): Unit {\n} = write(\"hi\") \n\
         fn nothing() = Unit",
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
         error Broken\n\
         error Lost\n\
         enum StoreError {{\n include Broken\n Closed\n }}\n\
         enum Narrow {{\n include Broken\n }}\n\
         enum Wrapped {{\n include StoreError\n }}\n\
         enum ShopError {{\n {shop_body}\n }}\n\
         fn store(): Result<Int, StoreError> = Err(StoreError.Closed)\n\
         fn narrow(): Result<Int, Narrow> = Err(Broken)\n\
         fn wrapped(): Result<Int, Wrapped> = store()\n\
         {extra}\n\
         "
    )
}

/// An enum with a variant of its own is only passed up through an error type
/// that includes it, since nothing else can hold that variant.
#[test]
fn an_enum_with_its_own_variants_passes_up_only_where_it_is_included() {
    let pass_up = "fn buy(): Result<Int, ShopError> = {\n let n = store()?\n n\n }";

    assert_error(
        &shop("include Broken", pass_up),
        "`ShopError` doesn't include `StoreError`, so it can't be passed up here",
    );
    assert_error(
        &shop("include Broken\n Closed", pass_up),
        "`ShopError` doesn't include `StoreError`, so it can't be passed up here",
    );
    assert_eq!(
        errors(&shop("include StoreError", pass_up)),
        Vec::<String>::new()
    );
    assert_eq!(
        errors(&shop("include Wrapped", pass_up)),
        Vec::<String>::new()
    );

    let pass_wrapped = "fn buy(): Result<Int, ShopError> = {\n let n = wrapped()?\n n\n }";

    assert_error(
        &shop("include Broken", pass_wrapped),
        "`ShopError` doesn't include `Wrapped`, so it can't be passed up here",
    );
    assert_eq!(
        errors(&shop("include StoreError", pass_wrapped)),
        Vec::<String>::new()
    );
}

/// An enum with no variants of its own passes up through any error type that
/// takes every error it includes.
#[test]
fn an_enum_of_only_included_errors_passes_up_where_they_all_do() {
    let pass_up = "fn buy(): Result<Int, ShopError> = {\n let n = narrow()?\n n\n }";

    assert_eq!(
        errors(&shop("include Broken\n include Lost", pass_up)),
        Vec::<String>::new()
    );
    assert_eq!(
        errors(&shop("include Broken\n Closed", pass_up)),
        Vec::<String>::new()
    );
    assert_error(
        &shop("include Lost", pass_up),
        "`ShopError` doesn't include `Narrow`, so it can't be passed up here",
    );
}

/// The same rule holds wherever one error type is given for another: a
/// result given back whole, a value given to a typed `let`, and `or`.
#[test]
fn an_enum_with_its_own_variants_is_not_taken_for_another_enum() {
    assert_error(
        &shop(
            "include Broken",
            "fn buy(): Result<Int, ShopError> = store()",
        ),
        "expected `Result<Int, ShopError>`, found `Result<Int, StoreError>`",
    );
    assert_error(
        &shop(
            "include Broken",
            "fn pick(): ShopError = {\n let error: ShopError = StoreError.Closed\n error\n }",
        ),
        "expected `ShopError`, found `StoreError`",
    );
    assert_error(
        &shop(
            "include Broken",
            "fn buy(): Result<Int, ShopError> = {\n let n = narrow() or StoreError.Closed\n n\n }",
        ),
        "`ShopError` doesn't include `StoreError`, so it can't be passed up here",
    );
}

#[test]
fn calls_a_port_inside_a_constraints_arguments() {
    let function = "import { arguments } from std.console\n\n\
                    @io\nfn run(): Int = {\n\
                    let most: Int where AtLeast(arguments().length()) = 40\n\
                    let mut total = 0\n\
                    loop (let i where Range(0, arguments().length())) {\n\
                    total = total + i\n\
                    }\n\
                    most + total\n\
                    }\n\
                    constraint AtLeast(number: Int, low: Int) = number >= low";

    assert_eq!(errors(&game(function)), Vec::<String>::new());
}
