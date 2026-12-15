//! Where loading, saving, issuing, port calls and loops are allowed, and how
//! failures are passed up.

use super::{assert_error, errors};

/// A game with a `Screen` port, a `Room` aggregate and its repository, and
/// `extra` beside them.
fn game(extra: &str) -> String {
    format!(
        "context Game {{\n\
         identity RoomId for Room: Int\n\
         port Screen {{\n fn clear(): Unit\n}}\n\
         aggregate Room {{\n\
             id: RoomId\n\
             lives: Int\n\
             error NotFound\n\
             event Healed {{ lives: Int }}\n\
             command Heal(amount: Int) = {{\n set lives = lives + amount\n emit Healed {{ lives }}\n }}\n\
         }}\n\
         repository Rooms for Room\n\
         enum GameError {{\n include Room.Error\n include StorageError\n }}\n\
         {extra}\n}}"
    )
}

#[test]
fn accepts_a_service_that_loads_changes_and_saves() {
    let service =
        "service Play { fn run(id: RoomId): Result<Unit, GameError> {\n calls { Rooms, Screen }\n} = {\n\
                   let room = Rooms.find(id)?\n let healed = issue Heal(amount: 1) on room?\n\
                   Rooms.save(healed)?\n issue Heal(amount: 2) on Room(id)?\n Screen.clear()\n} }";

    assert_eq!(errors(&game(service)), Vec::<String>::new());
}

#[test]
fn checks_failures_are_handled_and_can_be_passed_up() {
    let service = "service Play { fn run(id: RoomId): Result<Unit, Room.Error> {\n calls { Rooms }\n} = {\n Rooms.find(id)\n Unit\n} }";

    assert_error(
        &game(service),
        "this `Result` isn't handled: add `?`, or `or` and an error",
    );

    let service =
        "service Play { fn run(id: RoomId): Unit {\n calls { Rooms }\n} = {\n Rooms.find(id)?\n Unit\n} }";

    assert_error(
        &game(service),
        "this body can't fail: give it a `Result` return type",
    );

    let service = "service Play { fn run(id: RoomId): Result<Unit, Room.Error> {\n calls { Rooms }\n} = {\n issue Heal(amount: 1) on Room(id)?\n} }";

    assert_error(
        &game(service),
        "`Room.Error` doesn't include `StorageError`, so it can't be passed up here",
    );
}

#[test]
fn checks_where_each_effect_is_allowed() {
    assert_error(
        &game("fn f(): Int = {\n set lives = 3\n 3\n}"),
        "`set` only works in commands, adapters and services",
    );

    assert_error(
        &game("fn f(): Unit = {\n loop {\n break\n }\n}"),
        "only services and adapters can loop; use a list method such as `map` here",
    );

    assert_error(
        &game("service Play { fn run(): Unit = {\n break\n} }"),
        "`break` can only be used inside a loop",
    );

    assert_error(
        &game("fn f(): Unit = emit Healed { lives: 1 }"),
        "only a command or factory can raise an event",
    );

    assert_error(
        &game("fn f(): Unit = native beep()"),
        "only an adapter can call native code such as `beep`",
    );

    let source = game("fn f(id: RoomId): Unit = {\n issue Heal(amount: 1) on Room(id)\n Unit\n}");
    let found = errors(&source);
    assert!(found
        .contains(&"only services and policies can load an aggregate by its identity".to_string()));
}

#[test]
fn checks_issued_commands_and_their_arguments() {
    let issue = |text: &str| {
        game(&format!(
            "fn f(room: Room): Result<Room, Room.Error> = {text}"
        ))
    };

    assert_eq!(
        errors(&issue("issue Heal(amount: 1) on room")),
        Vec::<String>::new()
    );

    assert_error(
        &issue("issue Heal(1) on room"),
        "arguments to `Heal` are always named: `name: value`",
    );

    assert_error(&issue("issue Jump on room"), "`Room` has no command `Jump`");
}

#[test]
fn counts_a_loop_through_a_range() {
    let service = "service Draw { fn run(): Unit {\n calls { Screen }\n} = {\n loop (let row where Range(0, 23)) {\n Screen.clear()\n }\n} }";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service =
        "service Draw { fn run(): Unit = {\n loop (let row where Length(0, 23)) {\n Unit\n }\n} }";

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
        "service Start { fn run(): Bool {\n calls { Arguments }\n} = Arguments.all().contains(\"--demo\") }";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service =
        "service Start { fn run(): Bool {\n calls { Arguments }\n} = Arguments.all().contains(3) }";
    assert_error(&game(service), "expected `String`, found `Int`");
}

#[test]
fn gives_services_the_built_in_console() {
    let service =
        "service Greet { fn run(): Unit {\n calls { Console }\n} = Console.print(\"hello\") }";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service = "service Greet { fn run(): Unit {\n calls { Console }\n} = Console.print(3) }";
    assert_error(&game(service), "expected `String`, found `Int`");

    let service =
        "service Greet { fn run(): Unit {\n calls { Console }\n} = Console.shout(\"hello\") }";
    assert_error(&game(service), "port `Console` has no operation `shout`");
}

#[test]
fn reads_lines_and_prints_errors_through_the_built_in_console() {
    let service = "service Echo { fn run(): Unit {\n calls { Console }\n} = match Console.read_line() {\n Some(line) -> Console.print_error(line)\n None -> Unit\n} }";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service =
        "service Echo { fn run(): String {\n calls { Console }\n} = Console.read_line() }";
    assert_error(&game(service), "expected `String`, found `Option<String>`");
}

#[test]
fn gives_services_the_built_in_process() {
    let service = "service Quit { fn run(): Unit {\n calls { Process }\n} = Process.exit(3) }";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service = "service Quit { fn run(): Unit = Process.exit(3) }";
    assert_error(&game(service), "can't find `Process.exit` here");

    let service = "service Quit { fn run(): Unit {\n calls { Process }\n} = Process.exit(256) }";
    assert_error(
        &game(service),
        "`Process.exit` is given `256` for `code`, which breaks `Range(0, 255)`",
    );
}

#[test]
fn checks_known_arguments_to_a_port_operation() {
    let source = game(
        "port Log {\n fn write(level: Int where Range(1, 3))\n}\n\
         service Note { fn run(): Unit {\n calls { Log }\n} = Log.write(level: 4) }",
    );

    assert_error(
        &source,
        "`Log.write` is given `4` for `level`, which breaks `Range(1, 3)`",
    );
}

#[test]
fn gives_back_unit_when_there_is_no_return_type() {
    let source = game(
        "port Log {\n fn write(text: String)\n}\n\
         service Note { fn run(): Unit {\n calls { Log }\n} = Log.write(\"hi\") }\n\
         fn nothing() = Unit",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

/// An aggregate with no errors or invariants never fails, so issuing its
/// commands gives back the aggregate itself, and an enum may still include
/// its empty error set.
#[test]
fn an_aggregate_with_no_errors_gives_back_itself() {
    let source = "context Shipping {\n\
         identity EventId for Handling: Int\n\
         error NoRoute\n\
         aggregate Handling {\n id: EventId\n event Registered {}\n command Register = {\n emit Registered {}\n }\n }\n\
         enum ShippingError {\n include NoRoute\n }\n\
         enum Everything {\n include Handling.Error\n include NoRoute\n }\n\
         service Register { fn run(handling: Handling): Result<Handling, ShippingError> = {\n let registered = issue Register on handling\n Ok(registered)\n } }\n\
         }";

    assert_eq!(errors(source), Vec::<String>::new());
}

/// `?`, `or` and `match` on a command or factory of an aggregate that can't
/// fail are mistakes: it gives back the aggregate itself, not a `Result`.
#[test]
fn reports_a_question_mark_after_what_cant_fail() {
    let source = |line: &str| {
        format!(
            "context Store {{\n\
             identity PackId for Pack: Int\n\
             error Lost\n\
             aggregate Pack {{\n id: PackId\n factory Open(id: PackId) = Pack {{ id }}\n\
             command Seal = {{\n Unit\n }}\n }}\n\
             service Count {{\n fn run(): Result<Int, Lost> = {{\n\
             let pack = Pack.Open(id: 1)\n {line}\n Ok(1)\n }} }}\n\
             }}"
        )
    };

    let cant_fail = |operator: &str| {
        format!(
            "{operator} needs something that can fail, but `Pack` has no errors or invariants, \
             so its commands and factories give back the `Pack` itself: take out the {operator}"
        )
    };

    assert_error(
        &source("let sealed = issue Seal on pack?"),
        &cant_fail("`?`"),
    );
    assert_error(&source("let made = Pack.Open(id: 2)?"), &cant_fail("`?`"));
    assert_error(
        &source("let sealed = issue Seal on pack or Lost"),
        &cant_fail("`or`"),
    );

    assert_error(
        &source("let sealed = match issue Seal on pack {\n Ok(p) -> 1\n Err(e) -> 0\n }"),
        "can't match on `Pack`, which isn't a `Result`: `Pack` has no errors or invariants, \
         so its commands and factories give back the `Pack` itself",
    );
}

/// An enum that includes an empty error set takes that set, whether the enum
/// holds nothing else, a variant, or only other empty sets, and an enum that
/// includes that enum takes it in turn.
#[test]
fn an_enum_that_includes_an_empty_error_set_passes_it_up() {
    let store = |enum_body: &str| {
        format!(
            "context Store {{\n\
             identity PackId for Pack: Int\n\
             identity CrateId for Crate: Int\n\
             aggregate Pack {{\n id: PackId\n factory Open(id: PackId) = Pack {{ id }}\n\
             command Seal = {{\n Unit\n }}\n }}\n\
             aggregate Crate {{\n id: CrateId\n }}\n\
             enum StoreError {{\n {enum_body}\n }}\n\
             service Count {{\n export {{ run }}\n fn run(): Result<Int, StoreError> = {{\n\
             let pack = Pack.Open(id: 1)\n let sealed = issue Seal on pack\n Ok(1)\n }} }}\n\
             enum ShopError {{\n include StoreError\n }}\n\
             service Total {{ fn run(): Result<Int, ShopError> = Count.run()? + 1 }}\n\
             }}"
        )
    };

    assert_eq!(errors(&store("include Pack.Error")), Vec::<String>::new());
    assert_eq!(
        errors(&store("Closed\n include Pack.Error")),
        Vec::<String>::new()
    );
    assert_eq!(errors(&store("include Crate.Error")), Vec::<String>::new());
}

/// The error after `issue ... or` is resolved like any other: a variant its
/// enum doesn't declare, or a name that names nothing, is reported.
#[test]
fn issue_or_needs_an_error_that_exists() {
    let issue = |error: &str| {
        game(&format!(
            "error Lost\n\
             service Play {{ fn run(id: RoomId): Result<Unit, GameError> {{\n calls {{ Rooms }}\n}} = {{\n\
             issue Heal(amount: 1) on Room(id) or {error}\n Unit\n}} }}"
        ))
    };

    assert_eq!(errors(&issue("Room.NotFound")), Vec::<String>::new());
    assert_eq!(errors(&issue("GameError.NotFound")), Vec::<String>::new());

    assert_error(
        &issue("GameError.Missing"),
        "`GameError` has no variant `Missing`",
    );
    assert_error(&issue("Room.Missing"), "can't find `Room.Missing` here");
    assert_error(
        &issue("Nowhere.Missing"),
        "can't find `Nowhere.Missing` here",
    );
    assert_error(&issue("Missing"), "can't find `Missing` here");

    assert_error(
        &issue("Lost"),
        "`GameError` doesn't include `Lost`, so it can't be passed up here",
    );
}

/// A shop whose `StoreError` includes `Broken` and has its own variant
/// `Closed`, a `Narrow` enum that only includes `Broken`, a `Wrapped` enum
/// that only includes `StoreError`, `ShopError` declared with `shop_body`, and
/// `extra` beside them.
fn shop(shop_body: &str, extra: &str) -> String {
    format!(
        "context Shop {{\n\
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
         }}"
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
