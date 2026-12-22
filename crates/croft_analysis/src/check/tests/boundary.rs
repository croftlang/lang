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
    .replacen("struct Position", "@export\nstruct Position", 1)
}

#[test]
fn checks_adapters_fit_their_port() {
    let complete = "@adapter(dungeon.clear)\nfn clear(): Unit { Unit }\n\
                    @adapter(dungeon.draw)\nfn draw(at: Position): Unit { Unit }";
    assert_eq!(errors(&with_adapter(complete)), Vec::<String>::new());

    let extra = format!("{complete}\n@adapter(dungeon.beep)\nfn beep(): Unit {{ Unit }}");

    assert_error(
        &with_adapter(&extra),
        "can't find a port named `dungeon.beep`",
    );

    let wrong = "@adapter(dungeon.draw)\nfn draw(): Unit { Unit }";

    assert_error(
        &with_adapter(wrong),
        "adapter `draw` takes 0 parameters, but port function `dungeon.draw` takes 1: give it \
         the same parameters as the port",
    );
}

/// When the counts differ, an adapter's parameters are compared with the
/// port's by name, since their places don't line up.
#[test]
fn compares_parameters_by_name_when_the_counts_differ() {
    let port = "@export\n@port\nfn paint(column: Int, offset: Int, flipped: Bool): Unit";
    let source = |adapter: &str| {
        dungeon(&format!(
            "{port}\nmodule test_screen\n\n@adapter(dungeon.paint)\n{adapter}"
        ))
    };
    let counts = "adapter `paint` takes 2 parameters, but port function `dungeon.paint` takes \
                  3: give it the same parameters as the port";

    assert_eq!(
        errors(&source(
            "fn paint(column: Int, flipped: Bool): Unit { Unit }"
        )),
        vec![counts.to_string()]
    );

    assert_eq!(
        errors(&source(
            "fn paint(column: Int, flipped: Int): Unit { Unit }"
        )),
        vec![
            counts.to_string(),
            "`flipped` is `Bool` in port function `dungeon.paint`, found `Int`".to_string()
        ]
    );
}

#[test]
fn checks_only_io_functions_call_ports() {
    let screened = |run: &str| {
        dungeon(&format!("{SCREEN}\n{run}")).replacen(
            "struct Position",
            "@export\nstruct Position",
            1,
        )
    };

    let source = screened("@io\nfn run(): Unit { clear() }");
    assert_eq!(errors(&source), Vec::<String>::new());

    assert_error(
        &screened("fn run(): Unit { clear() }"),
        "`run` calls `clear`, a port, so it needs `@io`",
    );
}

#[test]
fn checks_export_and_import() {
    let scoring = |names: &str| format!("module scoring\nimport {{ {names} }} from dungeon\n");
    let dungeon = dungeon("").replacen("struct RoomId", "@export\nstruct RoomId", 1);
    let checked = |names: &str| super::check_files(&[&dungeon, &scoring(names)]);
    assert!(checked("RoomId").is_ok());

    assert_eq!(
        checked("Position").err().unwrap(),
        vec!["module `dungeon` doesn't export `Position`"]
    );
}

/// A port function `roll` whose `high` takes `constraint`, and a function
/// that calls it with `call`.
fn port_with(constraint: &str, call: &str) -> String {
    dungeon(&format!(
        "@constraint\nfn AtLeast(n: Int, low: Int): Bool {{ n >= low }}\n\
         @port\nfn roll(low: Int, high: Int & {constraint}): Int\n@io\n\
         fn run(): Int {{ {call} }} "
    ))
}

/// A port's parameter constraints are checked at each call, reading the
/// parameters before them.
#[test]
fn checks_a_port_constraint_at_each_call() {
    assert_eq!(
        errors(&port_with("AtLeast(low)", "roll(1, 6)")),
        Vec::<String>::new()
    );

    assert_error(
        &port_with("AtLeast(low)", "roll(6, 1)"),
        "`roll` is given `1` for `high`, which breaks `AtLeast(low)`, with `low` given `6`",
    );

    assert_error(
        &port_with("AtLeast(missing)", "roll(1, 6)"),
        "can't find `missing` here",
    );
}

/// A port's parameter constraints are the caller's to keep too.
#[test]
fn checks_a_known_argument_against_a_port_parameter() {
    let source = dungeon(
        "@port\nfn roll(sides: Int & Range(2, 20)): Int\n@io\n\
         fn run(): Int { roll(1) } ",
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
        "@port\nfn between(low: Int, high: Int & Range(low, 99)): Int\n@io\n\
         fn run(): Int { between(6, 1) } ",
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
        "struct Box<T> { item: T }\n\
         error Lost\n\
         error Problem {\n ..dungeon.Lost\n }\n\
         fn far(at: dungeon.Position): dungeon.Position { at }\n\
         fn total(): Int {\n\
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
    let written = "@adapter(dungeon.clear)\nfn clear(): Unit { Unit }\n\
                   @adapter(dungeon.draw)\nfn draw(at: Position): Unit { Unit }";
    assert_eq!(errors(&with_adapter(written)), Vec::<String>::new());

    assert_error(
        &with_adapter("@adapter(dungeon.draw)\nfn draw(at: Spot): Unit { Unit }"),
        "can't find a type named `Spot`",
    );

    assert_error(
        &with_adapter("@adapter(dungeon.clear)\nfn clear(): List<Spot> { [] }"),
        "can't find a type named `Spot`",
    );

    assert_error(
        &with_adapter("@adapter(dungeon.clear)\nfn clear(): Int { 1 }"),
        "`clear` gives back `Unit` in port function `dungeon.clear`, found `Int`",
    );

    assert_error(
        &with_adapter("@adapter(dungeon.draw)\nfn draw(at: Int): Unit { Unit }"),
        "`at` is `Position` in port function `dungeon.draw`, found `Int`",
    );
}

/// A type the port's module names, but the adapter's doesn't import, isn't
/// one the adapter can write.
#[test]
fn an_adapter_writes_only_types_its_context_can_name() {
    let engine = "module engine\n@export\nstruct Verb { id: String & Length(0, 32) }\n@export\n@port\nfn verbs(): List<Verb> & Length(0, 16)\n";

    let game = "module game\n\n@adapter(engine.verbs)\nfn verbs(): List<Verb> { [] }\n";

    let found = super::check_files(&[engine, game])
        .err()
        .unwrap_or_default();
    assert_eq!(found, ["can't find a type named `Verb`"]);
}

/// A type an adapter writes is recorded, so editors show it and go to it.
#[test]
fn records_the_types_an_adapter_operation_writes() {
    let engine = "module engine\n@export\nstruct Verb { id: String & Length(0, 32) }\n@export\n@port\nfn verbs(): List<Verb> & Length(0, 16)\n";

    let game = "module game\nimport { Verb } from engine\n\n\
                @adapter(engine.verbs)\nfn verbs(): List<Verb> { [] }\n";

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

/// A parameter's constraints read only the parameters before it.
#[test]
fn a_parameter_constraint_reads_only_earlier_parameters() {
    let source = dungeon(
        "@constraint\nfn AtLeast(n: Int, low: Int): Bool {{ n >= low }}\n\
         fn roll(high: Int & AtLeast(low), low: Int): Int {{ high }}",
    )
    .replace("{{", "{")
    .replace("}}", "}");

    assert_error(
        &source,
        "`AtLeast(low)` on `high` reads `low`, which comes after it: a parameter's constraints \
         read only the parameters before it, so put `low` first",
    );

    let source = dungeon(
        "@constraint\nfn AtLeast(n: Int, low: Int): Bool { n >= low }\nfn roll(high: Int & AtLeast(high)): Int { high }",
    );

    assert_error(
        &source,
        "`AtLeast(high)` on `high` reads `high` itself: a parameter's constraints read only the \
         parameters before it",
    );
}

/// A local named like a port doesn't stop a call to the port by its name,
/// as a local named like a function doesn't stop a call to the function.
#[test]
fn calls_a_port_named_like_a_local() {
    let port = "@export\n@port\nfn prop(prop: Int)";
    let shown = |body: &str| dungeon(&format!("{port}\n\n@io\nfn show(seen: Int) {{\n{body}\n}}"));

    let matched = |call: &str| {
        shown(&format!(
            "  match Some(seen) {{\n    Some(prop) -> {call}\n    None -> {{}}\n  }}"
        ))
    };

    assert_eq!(errors(&matched("prop(prop)")), Vec::<String>::new());

    assert_error(&matched("prop.prop(prop)"), "`Int` has no method `prop`");
}
