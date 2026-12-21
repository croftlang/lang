//! Ports, adapters, and what contexts export and import.

use super::{assert_error, dungeon, errors};

/// Two port functions, `clear` and `draw`.
const SCREEN: &str =
    "@export\n@port\nfn clear(): Unit\n\n@export\n@port\nfn draw(at: Position): Unit";

/// The dungeon with `SCREEN`, and a `test_screen` module of adapters
/// holding `adapters`.
fn with_adapter(adapters: &str) -> String {
    dungeon(&format!(
        "{SCREEN}\nmodule test_screen\nimport {{ Position }} from dungeon\n\n{adapters}"
    ))
    .replacen("value Position", "@export\nvalue Position", 1)
}

#[test]
fn checks_adapters_fit_their_port() {
    let complete = "@adapter(dungeon.clear)\nfn clear(): Unit = Unit\n\
                    @adapter(dungeon.draw)\nfn draw(at: Position): Unit = Unit";
    assert_eq!(errors(&with_adapter(complete)), Vec::<String>::new());

    let extra = format!("{complete}\n@adapter(dungeon.beep)\nfn beep(): Unit = Unit");

    assert_error(
        &with_adapter(&extra),
        "can't find a port named `dungeon.beep`",
    );

    let wrong = "@adapter(dungeon.draw)\nfn draw(): Unit = Unit";

    assert_error(
        &with_adapter(wrong),
        "`draw` takes 1 parameter in port function `dungeon.draw`, found 0",
    );
}

#[test]
fn checks_only_io_functions_call_ports() {
    let source = dungeon(&format!("{SCREEN}\n@io\nfn run(): Unit = clear()"));
    assert_eq!(errors(&source), Vec::<String>::new());

    assert_error(
        &dungeon(&format!("{SCREEN}\nfn run(): Unit = clear()")),
        "`run` calls `clear`, a port, so it needs `@io`",
    );
}

#[test]
fn checks_export_and_import() {
    let scoring = |names: &str| format!("module scoring\nimport {{ {names} }} from dungeon\n");
    let dungeon = dungeon("").replacen("value RoomId", "@export value RoomId", 1);
    let checked = |names: &str| super::check_files(&[&dungeon, &scoring(names)]);
    assert!(checked("RoomId").is_ok());

    assert_eq!(
        checked("Position").err().unwrap(),
        vec!["module `dungeon` doesn't export `Position`"]
    );
}

/// A port function `roll` with `contract` as its contract, and a function
/// that calls it with `call`.
fn with_contract(contract: &str, call: &str) -> String {
    dungeon(&format!(
        "@port\nfn roll(low: Int, high: Int): Int {{\n{contract}\n}}\n@io\n\
         fn run(): Int = {call} "
    ))
}

#[test]
fn checks_a_port_contract_at_each_call() {
    assert_eq!(
        errors(&with_contract("low <= high", "roll(1, 6)")),
        Vec::<String>::new()
    );

    assert_error(
        &with_contract("low <= high", "roll(6, 1)"),
        "`roll(6, 1)` breaks `low <= high`",
    );

    assert_error(
        &with_contract("low + 1", "roll(1, 6)"),
        "expected `Bool`, found `Int`",
    );

    assert_error(
        &with_contract("missing > 0", "roll(1, 6)"),
        "can't find `missing` here",
    );
}

#[test]
fn checks_a_port_contract_only_holds() {
    let source = with_contract("low <= high or Reversed", "roll(1, 6)")
        .replace("@port", "error Reversed\n@port");

    assert_error(
        &source,
        "a port's contract line must hold, so `roll` can't fail with `Reversed`; give it a `Result` its adapter fails with",
    );
}

/// A port's parameter constraints are the caller's to keep too.
#[test]
fn checks_a_known_argument_against_a_port_parameter() {
    let source = dungeon(
        "@port\nfn roll(sides: Int where Range(2, 20)): Int\n@io\n\
         fn run(): Int = roll(1) ",
    );

    assert_error(
        &source,
        "`roll` is given `1` for `sides`, which breaks `Range(2, 20)`",
    );
}

/// A port's parameter constraint can read another parameter.
#[test]
fn checks_a_port_parameter_constraint_that_reads_another_parameter() {
    let source = dungeon(
        "@port\nfn between(low: Int, high: Int where Range(low, 99)): Int\n@io\n\
         fn run(): Int = between(6, 1) ",
    );

    assert_error(
        &source,
        "`between` is given `1` for `high`, which breaks `Range(low, 99)`, with `low` given `6`",
    );
}

/// A context sees all its own names, whatever it exports, so it can write
/// them with its own name in front too.
#[test]
fn lets_a_context_name_its_own_types_with_its_name_in_front() {
    let source = dungeon(
        "value Box<T> { item: T }\n\
         error Lost\n\
         enum Problem {\n include dungeon.Lost\n }\n\
         fn far(at: dungeon.Position): dungeon.Position = at\n\
         fn total(): Int = {\n\
             let p: dungeon.Position = far(Position { x: 1, y: 2 })\n\
             let b: dungeon.Box<dungeon.Position> = Box { item: p }\n\
             b.item.x\n\
         }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

/// An adapter writes its types, and each must be one its own module can
/// name, and the port's.
#[test]
fn checks_the_types_an_adapter_operation_writes() {
    let written = "@adapter(dungeon.clear)\nfn clear(): Unit = Unit\n\
                   @adapter(dungeon.draw)\nfn draw(at: Position): Unit = Unit";
    assert_eq!(errors(&with_adapter(written)), Vec::<String>::new());

    assert_error(
        &with_adapter("@adapter(dungeon.draw)\nfn draw(at: Spot): Unit = Unit"),
        "can't find a type named `Spot`",
    );

    assert_error(
        &with_adapter("@adapter(dungeon.clear)\nfn clear(): List<Spot> = []"),
        "can't find a type named `Spot`",
    );

    assert_error(
        &with_adapter("@adapter(dungeon.clear)\nfn clear(): Int = 1"),
        "`clear` gives back `Unit` in port function `dungeon.clear`, found `Int`",
    );

    assert_error(
        &with_adapter("@adapter(dungeon.draw)\nfn draw(at: Int): Unit = Unit"),
        "`at` is `Position` in port function `dungeon.draw`, found `Int`",
    );
}

/// A type the port's module names, but the adapter's doesn't import, isn't
/// one the adapter can write.
#[test]
fn an_adapter_writes_only_types_its_context_can_name() {
    let engine = "module engine\n@export\nvalue Verb { id: String }\n@export\n@port\nfn verbs(): List<Verb>\n";

    let game = "module game\n\n@adapter(engine.verbs)\nfn verbs(): List<Verb> = []\n";

    let found = super::check_files(&[engine, game])
        .err()
        .unwrap_or_default();
    assert_eq!(found, ["can't find a type named `Verb`"]);
}

/// A type an adapter writes is recorded, so editors show it and go to it.
#[test]
fn records_the_types_an_adapter_operation_writes() {
    let engine = "module engine\n@export\nvalue Verb { id: String }\n@export\n@port\nfn verbs(): List<Verb>\n";

    let game = "module game\nimport { Verb } from engine\n\n\
                @adapter(engine.verbs)\nfn verbs(): List<Verb> = []\n";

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
        .find(|r| r.name == "Verb" && r.span.source.0 == 1 && r.span.line == 5)
        .unwrap_or_else(|| panic!("{references:?}"));

    assert_eq!(in_adapter.target.name, "Verb");
    assert_eq!(in_adapter.target.context, "engine");
}

/// An adapter fills in a port function, so its constraints belong on the
/// port, where callers can see them. A contract block on the adapter would
/// never be checked.
#[test]
fn an_adapter_operation_has_no_contract_block() {
    let dice = |adapter: &str| {
        dungeon(&format!(
            "@export\n@port\nfn roll(sides: Int): Int\nmodule test_dice\n\n@adapter(dungeon.roll)\n{adapter}\n"
        ))
    };

    assert_eq!(
        errors(&dice("fn roll(sides: Int): Int {\n sides > 1\n} = sides")),
        vec!["an adapter can't have a contract block: put `sides > 1` on port function `dungeon.roll`"]
    );

    assert_eq!(
        errors(&dice("fn roll(sides: Int): Int {\n sides where Range(2, 20)\n} = sides")),
        vec!["an adapter can't have a contract block: put `sides where Range(2, 20)` on port function `dungeon.roll`"]
    );

    assert_eq!(
        errors(&dice("fn roll(sides: Int): Int = sides")),
        Vec::<String>::new()
    );

    // The body is still checked.
    assert_eq!(
        errors(&dice("fn roll(sides: Int): Int {\n sides > 1\n} = \"six\"")),
        vec![
            "an adapter can't have a contract block: put `sides > 1` on port function `dungeon.roll`",
            "expected `Int`, found `String`",
        ]
    );
}
