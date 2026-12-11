//! Ports, adapters, repositories, and what contexts export and import.

use super::{assert_error, dungeon, errors};

/// A `Screen` port with two operations.
const SCREEN: &str = "port Screen {\n fn clear(): Unit\n fn draw(at: Position): Unit\n}";

/// The dungeon with `SCREEN` and a `TestScreen` adapter holding `operations`.
fn with_adapter(operations: &str) -> String {
    dungeon(&format!(
        "{SCREEN}\nadapter TestScreen for Screen {{\n{operations}\n}}"
    ))
}

#[test]
fn checks_adapters_provide_their_port() {
    let complete = "fn clear() = Unit\nfn draw(at) = Unit";
    assert_eq!(errors(&with_adapter(complete)), Vec::<String>::new());

    assert_error(
        &with_adapter("fn clear() = Unit"),
        "adapter `TestScreen` doesn't provide `draw` from port `Screen`",
    );

    let extra = format!("{complete}\nfn beep() = Unit");

    assert_error(
        &with_adapter(&extra),
        "port `Screen` has no operation `beep`",
    );

    let wrong = "fn clear() = Unit\nfn draw() = Unit";

    assert_error(
        &with_adapter(wrong),
        "`draw` takes 1 parameter in port `Screen`, found 0",
    );
}

#[test]
fn checks_ports_only_declare_operations() {
    let source = dungeon("port Screen {\n fn clear(): Unit = Unit\n}");

    assert_error(
        &source,
        "a port only declares `clear`; an adapter gives it a body",
    );
}

#[test]
fn checks_services_use_ports() {
    let source = dungeon(&format!(
        "{SCREEN}\nservice Play {{ fn run(): Unit {{\n calls {{ Screen, Position }}\n}} = Unit }}"
    ));

    assert_error(
        &source,
        "expected a port, repository or channel, but `Position` is a value",
    );

    assert_error(
        &dungeon("fn f(): Int {\n calls { Screen }\n} = 3"),
        "only a service can call ports",
    );
}

#[test]
fn checks_export_and_import() {
    let scoring =
        |names: &str| format!("context Scoring {{\n import {{ {names} }} from Dungeon\n}}");
    let dungeon = dungeon("export { RoomId }");
    let checked = |names: &str| super::check_files(&[&dungeon, &scoring(names)]);
    assert!(checked("RoomId").is_ok());

    assert_eq!(
        checked("Position").err().unwrap(),
        vec!["context `Dungeon` doesn't export `Position`"]
    );

    assert_error(
        &super::dungeon("export { Door }"),
        "can't export `Door`: context `Dungeon` doesn't declare it",
    );
}

/// A `Room` aggregate with an entity, an error and an event, for checking
/// what can leave the `Dungeon` context.
const ROOM: &str = "aggregate Room {\n id: RoomId\n entity Enemy { id: EnemyId }\n error Locked\n event Entered { room: RoomId }\n }\n\
                    identity EnemyId for Room.Enemy: Int";

/// What `Room` and its parts get as a hint when named outside `Dungeon`.
const ROOM_HINT: &str = "use its identity `RoomId` instead, and for its errors have `Dungeon` export an enum that does `include Room.Error`";

#[test]
fn never_exports_an_aggregate_or_its_parts() {
    let hint = "export its identity `RoomId` instead, and for its errors an enum that does `include Room.Error`";

    assert_error(
        &dungeon(&format!("export {{ Room }}\n{ROOM}")),
        &format!("can't export `Room`: an aggregate stays inside its own context; {hint}"),
    );

    for part in ["Room.Enemy", "Room.Locked", "Room.Error"] {
        assert_error(
            &dungeon(&format!("export {{ {part} }}\n{ROOM}")),
            &format!(
                "can't export `{part}`: it belongs to aggregate `Room`, which stays inside its own context; {hint}"
            ),
        );
    }

    let shared = "export { RoomId, Room.Entered, DungeonError }\nenum DungeonError {\n include Room.Error\n }";
    assert_eq!(
        errors(&dungeon(&format!("{shared}\n{ROOM}"))),
        Vec::<String>::new()
    );
}

#[test]
fn never_uses_an_aggregate_from_another_context() {
    let dungeon = dungeon(&format!("export {{ RoomId }}\n{ROOM}"));
    let scoring = |body: &str| format!("context Scoring {{\n{body}\n}}");
    let checked = |body: &str| super::check_files(&[&dungeon, &scoring(body)]).err();

    assert_eq!(
        checked("import { Room } from Dungeon"),
        Some(vec![format!(
            "can't import `Room` from `Dungeon`: an aggregate stays inside its own context; {ROOM_HINT}"
        )])
    );

    assert_eq!(
        checked("import { Room.Enemy } from Dungeon"),
        Some(vec![format!(
            "can't import `Room.Enemy` from `Dungeon`: it belongs to aggregate `Room`, which stays inside its own context; {ROOM_HINT}"
        )])
    );

    let outside = |name: &str| {
        format!(
            "can't use `{name}` outside context `Dungeon`: it belongs to aggregate `Room`, which stays inside its own context; {ROOM_HINT}"
        )
    };

    let include = "enum Problem {\n include Room.Error\n Closed\n }";
    assert_eq!(checked(include), Some(vec![outside("Room.Error")]));

    let imported = format!("import {{ Room }} from Dungeon\n{include}");
    let imported = checked(&imported).unwrap();
    assert_eq!(imported.len(), 2);
    assert_eq!(imported[1], outside("Room.Error"));

    let qualified = "enum Problem {\n include Dungeon.Room.Error\n }";
    assert_eq!(
        checked(qualified),
        Some(vec![outside("Dungeon.Room.Error")])
    );

    let typed = "value Visit { room: Dungeon.Room }";
    assert_eq!(
        checked(typed),
        Some(vec![format!(
            "can't use `Dungeon.Room` outside context `Dungeon`: an aggregate stays inside its own context; {ROOM_HINT}"
        )])
    );

    let entity = "value Visit { enemy: Room.Enemy }";
    assert_eq!(checked(entity), Some(vec![outside("Room.Enemy")]));
}

/// Why `Rooms`, a repository for `Room`, stays in `Dungeon`.
const ROOMS_REASON: &str =
    "it keeps aggregate `Room`, and a repository stays inside its aggregate's context";

#[test]
fn never_exports_a_repository() {
    assert_error(
        &dungeon("export { Rooms }\nrepository Rooms for Room"),
        &format!("can't export `Rooms`: {ROOMS_REASON}; export a service that uses it instead"),
    );

    let dungeon = dungeon("export { RoomId }\nrepository Rooms for Room");
    let checked = |body: &str| super::check_files(&[&dungeon, body]).err();

    let hint = "have `Dungeon` export a service that uses it instead";

    assert_eq!(
        checked("context Scoring {\n import { Rooms } from Dungeon\n}"),
        Some(vec![format!(
            "can't import `Rooms` from `Dungeon`: {ROOMS_REASON}; {hint}"
        )])
    );

    let calls =
        "context Scoring {\n service Count { fn run(): Unit {\n calls { Rooms } from Dungeon\n } = Unit }\n}";
    assert_eq!(
        checked(calls),
        Some(vec![format!(
            "can't import `Rooms` from `Dungeon`: {ROOMS_REASON}; {hint}"
        )])
    );
}

#[test]
fn never_exports_what_holds_an_aggregate() {
    let leaks = [
        (
            "Enter",
            "service Enter {\n export { run }\n fn run(room: Room): Unit = Unit\n }",
            "parameter `room` names aggregate `Room`",
        ),
        (
            "find",
            "fn find(id: RoomId): Option<Room> = None",
            "its result names aggregate `Room`",
        ),
        (
            "Open",
            "service Open {\n export { run }\n fn run(): Result<Unit, Room.Error> = Ok(Unit)\n }",
            "its result names `Room.Error` of aggregate `Room`",
        ),
        (
            "Unlock",
            "service Unlock {\n export { run }\n fn run(): Result<Unit, Room.Locked> = Ok(Unit)\n }",
            "its result names `Room.Locked` of aggregate `Room`",
        ),
        (
            "Visit",
            "value Visit { enemies: List<Room.Enemy> }",
            "field `enemies` names `Room.Enemy` of aggregate `Room`",
        ),
        (
            "Visit",
            "value Visit { stop: Stop }\nvalue Stop { room: Room }",
            "field `stop` holds aggregate `Room` through `Stop`",
        ),
        (
            "Outcome",
            "enum Outcome {\n Won(room: Room)\n Lost\n }",
            "field `room` of `Won` names aggregate `Room`",
        ),
        (
            "Plan",
            "port Plan {\n fn show(room: Room): Unit\n }",
            "parameter `room` of `show` names aggregate `Room`",
        ),
        (
            "Plan",
            "port Plan {\n fn first(): Option<Room>\n }",
            "the result of `first` names aggregate `Room`",
        ),
        (
            "Guarded",
            "constraint Guarded(enemy: Room.Enemy) = enemy.id > 0",
            "parameter `enemy` names `Room.Enemy` of aggregate `Room`",
        ),
        (
            "Room.Left",
            "aggregate Room {\n id: RoomId\n entity Enemy { id: EnemyId }\n event Left { enemy: Enemy }\n }\n\
             identity EnemyId for Room.Enemy: Int",
            "field `enemy` names `Room.Enemy` of aggregate `Room`",
        ),
    ];

    let hint = "an aggregate stays inside its own context, so use its identity `RoomId` instead, and for its errors export an enum that does `include Room.Error`";

    for (name, declaration, held) in leaks {
        let room = if declaration.contains("aggregate Room") {
            ""
        } else {
            ROOM
        };

        assert_error(
            &dungeon(&format!("export {{ {name} }}\n{declaration}\n{room}")),
            &format!("can't export `{name}`: {held}; {hint}"),
        );

        assert_eq!(
            errors(&dungeon(&format!("{declaration}\n{room}"))),
            Vec::<String>::new(),
            "`{name}` is fine while it isn't exported"
        );
    }

    // An operation its service doesn't export stays inside the context, so
    // it may take the aggregate.
    let kept = "export { Enter }\n\
                service Enter {\n export { run }\n fn run(id: RoomId): Unit = Unit\n fn enter(room: Room): Unit = Unit\n }";
    assert_eq!(
        errors(&dungeon(&format!("{kept}\n{ROOM}"))),
        Vec::<String>::new()
    );

    let shared = "export { Enter, DungeonError, Room.Entered }\n\
                  enum DungeonError {\n include Room.Error\n }\n\
                  service Enter {\n export { run }\n fn run(room: RoomId): Result<Unit, DungeonError> = Ok(Unit)\n }";
    assert_eq!(
        errors(&dungeon(&format!("{shared}\n{ROOM}"))),
        Vec::<String>::new()
    );
}

/// The dungeon with a `Rooms` repository declaring `operations`, and `extra`
/// beside it.
fn with_repository(operations: &str, extra: &str) -> String {
    dungeon(&format!(
        "aggregate Room {{\n id: RoomId\n error NotFound\n }}\n\
         identity DoorId for Door: Int where Range(1, 9)\n\
         aggregate Door {{\n id: DoorId\n }}\n\
         repository Rooms for Room {{\n{operations}\n}}\n{extra}"
    ))
}

#[test]
fn checks_a_repositorys_own_operations() {
    let find = "fn find(id: RoomId): Result<Option<Room>, StorageError>";
    let empty = "fn empty(): Result<List<Room>, StorageError>";

    assert_eq!(
        errors(&with_repository(&format!("{find}\n{empty}"), "")),
        Vec::<String>::new()
    );

    assert_error(
        &with_repository("fn find(id: RoomId): Option<Room>", ""),
        "`find` can fail with `StorageError`, whichever adapter keeps the aggregates: `Result<..., StorageError>`",
    );

    assert_error(
        &with_repository("fn door(id: RoomId): Result<Door, StorageError>", ""),
        "repository `Rooms` keeps `Room`, so `door` can't take or give back `Door`",
    );

    assert_error(
        &dungeon("aggregate Room {\n id: RoomId\n }\nrepository Rooms for Room {\n}"),
        "repository `Rooms` declares no operations; leave out the braces for `find` and `save`",
    );
}

#[test]
fn calls_only_what_a_repository_declares() {
    let find = "fn find(id: RoomId): Result<Option<Room>, StorageError>";

    let service = |body: &str| {
        format!("service Look {{ fn run(): Result<Unit, StorageError> {{\n calls {{ Rooms }}\n}} = {{\n{body}\n}} }}")
    };

    let found = service("let room = Rooms.find(1)?\nOk(Unit)");
    assert_eq!(errors(&with_repository(find, &found)), Vec::<String>::new());

    assert_error(
        &with_repository(find, &service("Rooms.save(Room { id: 1 })")),
        "repository `Rooms` has no operation `save`; it has `find`",
    );
}

#[test]
fn issues_on_an_identity_only_with_a_find_and_a_save() {
    let source = |find: &str| {
        dungeon(&format!(
            "aggregate Room {{\n id: RoomId\n lit: Bool\n error NotFound\n command Light = {{\n set lit = true\n }}\n }}\n\
             enum Lookup {{\n include Room.NotFound\n include StorageError\n }}\n\
             repository Rooms for Room {{\n{find}\n fn save(room: Room): Result<Unit, StorageError>\n}}\n\
             service Light {{ fn run(): Result<Unit, Room.Error> {{\n calls {{ Rooms }}\n}} = issue Light on Room(1) }}"
        ))
    };

    let found = errors(&source("fn load(id: RoomId): Result<Room, Lookup>"));

    assert!(
        found.iter().all(|e| !e.contains("loads and saves")),
        "{found:?}"
    );

    let missing = errors(&source(
        "fn load(id: RoomId): Result<Option<Room>, StorageError>",
    ));

    assert!(
        missing.contains(&"issuing a command on `Room(...)` loads and saves it through `Rooms`, which needs a find by identity that fails with `Room.NotFound`, and a save".to_string()),
        "{missing:?}"
    );
}

/// A `Dice` port whose `roll` has `contract` as its contract, and a service
/// that calls it with `call`.
fn with_contract(contract: &str, call: &str) -> String {
    dungeon(&format!(
        "port Dice {{\n fn roll(low: Int, high: Int): Int {{\n {contract}\n }}\n}}\n\
         service Play {{ fn run(): Int {{\n calls {{ Dice }}\n}} = {call} }}"
    ))
}

#[test]
fn checks_a_port_contract_at_each_call() {
    assert_eq!(
        errors(&with_contract("low <= high", "Dice.roll(1, 6)")),
        Vec::<String>::new()
    );

    assert_error(
        &with_contract("low <= high", "Dice.roll(6, 1)"),
        "`Dice.roll(6, 1)` breaks `low <= high`",
    );

    assert_error(
        &with_contract("low + 1", "Dice.roll(1, 6)"),
        "expected `Bool`, found `Int`",
    );

    assert_error(
        &with_contract("missing > 0", "Dice.roll(1, 6)"),
        "can't find `missing` here",
    );
}

#[test]
fn checks_a_port_contract_only_holds() {
    let source = with_contract("low <= high or Reversed", "Dice.roll(1, 6)")
        .replace("port Dice", "error Reversed\nport Dice");

    assert_error(
        &source,
        "a port's contract line must hold, so `roll` can't fail with `Reversed`; give it a `Result` its adapter fails with",
    );
}

/// A port's parameter constraints are the caller's to keep too.
#[test]
fn checks_a_known_argument_against_a_port_parameter() {
    let source = dungeon(
        "port Dice {\n fn roll(sides: Int where Range(2, 20)): Int\n}\n\
         service Play { fn run(): Int {\n calls { Dice }\n} = Dice.roll(1) }",
    );

    assert_error(
        &source,
        "`Dice.roll` is given `1` for `sides`, which breaks `Range(2, 20)`",
    );
}

/// A port's parameter constraint can read another parameter.
#[test]
fn checks_a_port_parameter_constraint_that_reads_another_parameter() {
    let source = dungeon(
        "port Dice {\n fn between(low: Int, high: Int where Range(low, 99)): Int\n}\n\
         service Play { fn run(): Int {\n calls { Dice }\n} = Dice.between(6, 1) }",
    );

    assert_error(
        &source,
        "`Dice.between` is given `1` for `high`, which breaks `Range(low, 99)`, with `low` given `6`",
    );
}

/// A context sees all its own names, whatever it exports, so it can write
/// them with its own name in front too.
#[test]
fn lets_a_context_name_its_own_types_with_its_name_in_front() {
    let source = dungeon(
        "value Box<T> { item: T }\n\
         enum Problem {\n include Dungeon.Room.Error\n }\n\
         fn far(at: Dungeon.Position): Dungeon.Position = at\n\
         fn total(): Int = {\n\
             let p: Dungeon.Position = far(Position { x: 1, y: 2 })\n\
             let b: Dungeon.Box<Dungeon.Position> = Box { item: p }\n\
             b.item.x\n\
         }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

/// An adapter operation may leave its types out, taking the port's, but a
/// type it writes must be one its own context can name, and the port's.
#[test]
fn checks_the_types_an_adapter_operation_writes() {
    let written = "fn clear(): Unit = Unit\nfn draw(at: Position): Unit = Unit";
    assert_eq!(errors(&with_adapter(written)), Vec::<String>::new());

    assert_error(
        &with_adapter("fn clear(): Unit = Unit\nfn draw(at: Spot): Unit = Unit"),
        "can't find a type named `Spot`",
    );

    assert_error(
        &with_adapter("fn clear(): List<Spot> = []\nfn draw(at) = Unit"),
        "can't find a type named `Spot`",
    );

    assert_error(
        &with_adapter("fn clear(): Int = 1\nfn draw(at) = Unit"),
        "`clear` gives back `Unit` in port `Screen`, found `Int`",
    );

    assert_error(
        &with_adapter("fn clear() = Unit\nfn draw(at: Int): Unit = Unit"),
        "`at` is `Position` in port `Screen`, found `Int`",
    );
}

/// A type the port's context names, but the adapter's doesn't import, isn't
/// one the adapter can write.
#[test]
fn an_adapter_writes_only_types_its_context_can_name() {
    let engine =
        "context Engine {\n    export { Lexicon, Verb }\n    value Verb { id: String }\n    \
                  port Lexicon {\n        fn verbs(): List<Verb>\n    }\n}";

    let game = "context Game {\n    import { Lexicon } from Engine\n    \
                adapter Words for Lexicon {\n        fn verbs(): List<Verb> = []\n    }\n}";

    let found = super::check_files(&[engine, game])
        .err()
        .unwrap_or_default();
    assert_eq!(found, ["can't find a type named `Verb`"]);
}

/// A type an adapter operation writes is recorded, so editors show it and
/// go to it.
#[test]
fn records_the_types_an_adapter_operation_writes() {
    let engine =
        "context Engine {\n    export { Lexicon, Verb }\n    value Verb { id: String }\n    \
                  port Lexicon {\n        fn verbs(): List<Verb>\n    }\n}";

    let game = "context Game {\n    import { Lexicon, Verb } from Engine\n    \
                adapter Words for Lexicon {\n        fn verbs(): List<Verb> = []\n    }\n}";

    let files = [engine, game]
        .iter()
        .enumerate()
        .map(|(index, source)| {
            croft_syntax::parse(source, croft_syntax::SourceId(index as u32)).expect("valid syntax")
        })
        .collect();

    let analysis = crate::analyze(files, None);
    assert!(
        analysis.diagnostics.is_empty(),
        "{:?}",
        analysis.diagnostics
    );

    let references = &analysis.program.facts.references;
    let in_adapter = (references.iter())
        .find(|r| r.name == "Verb" && r.span.source.0 == 1 && r.span.line == 4)
        .unwrap_or_else(|| panic!("{references:?}"));

    assert_eq!(in_adapter.target.name, "Verb");
    assert_eq!(in_adapter.target.context, "Engine");
}

/// An adapter fills in a port's operation, so the operation's constraints
/// belong on the port, where callers can see them. A contract block on the
/// adapter's operation would never be checked.
#[test]
fn an_adapter_operation_has_no_contract_block() {
    let dice = |operation: &str| {
        dungeon(&format!(
            "port Dice {{\n fn roll(sides: Int): Int\n}}\n\
             adapter TestDice for Dice {{\n{operation}\n}}"
        ))
    };

    assert_eq!(
        errors(&dice("fn roll(sides) {\n sides > 1\n} = sides")),
        vec!["an adapter operation can't have a contract block: put `sides > 1` on `roll` in port `Dice`"]
    );

    assert_eq!(
        errors(&dice("fn roll(sides) {\n sides where Range(2, 20)\n} = sides")),
        vec!["an adapter operation can't have a contract block: put `sides where Range(2, 20)` on `roll` in port `Dice`"]
    );

    assert_eq!(
        errors(&dice("fn roll(sides) {\n calls { Console }\n} = sides")),
        vec!["only a service can call ports"]
    );

    // The body is still checked.
    assert_eq!(
        errors(&dice("fn roll(sides) {\n sides > 1\n} = \"six\"")),
        vec![
            "an adapter operation can't have a contract block: put `sides > 1` on `roll` in port `Dice`",
            "expected `Int`, found `String`",
        ]
    );
}

/// A repository's operations can't have a contract either, so there's
/// nowhere to move one to.
#[test]
fn a_repository_adapter_operation_has_no_contract_block() {
    let source = dungeon(
        "repository Rooms for Room {\n fn first(id: RoomId): Result<Room, StorageError>\n}\n\
         adapter TestRooms for Rooms {\n fn first(id) {\n id == id\n} = Ok(Room { id })\n}",
    );

    assert_eq!(
        errors(&source),
        vec!["an adapter operation can't have a contract block, and repository `Rooms` can't have one either: check `id == id` before calling `first`"]
    );
}
