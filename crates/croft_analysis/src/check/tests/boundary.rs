//! Ports, adapters, and what contexts export and import.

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
        "expected a port or channel, but `Position` is a value",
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
         error Lost\n\
         enum Problem {\n include Dungeon.Lost\n }\n\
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
