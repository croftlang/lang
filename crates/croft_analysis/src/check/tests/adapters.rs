//! Modules of adapters, and modules of adapters split across files.

use croft_syntax::{parse, SourceId};

use super::check_files;

/// The port functions every test's adapters fill.
const CLOCK: &str =
    "module time\n\n@export\n@port\nfn now(): Int\n\n@export\n@port\nfn later(): Int\n";

/// Checks `sources` as one program and gives back each error with the index
/// of the file it's reported in and its line.
fn placed_errors(sources: &[&str]) -> Vec<(u32, u32, String)> {
    let files = (sources.iter().enumerate())
        .map(|(index, source)| parse(source, SourceId(index as u32)).expect("valid syntax"))
        .collect();

    match crate::check::check(files, None) {
        Ok(_) => Vec::new(),
        Err(errors) => (errors.into_iter())
            .map(|error| (error.span.source.0, error.span.line, error.message))
            .collect(),
    }
}

#[test]
fn reads_each_adapter_function_of_a_module_as_an_adapter() {
    let adapters = "module fixed_clock\n\nlet mut start: Int = 3\n\n\
                    @adapter(time.now)\nfn now(): Int { start }\n\n\
                    @adapter(time.later)\nfn later(): Int { start + 1 }\n";

    let program = check_files(&[CLOCK, adapters]).expect("no errors");
    let fixed = &program.contexts["fixed_clock"];

    assert_eq!(fixed.adapters.len(), 2);
    assert_eq!(fixed.consts.len(), 1);
}

#[test]
fn merges_a_module_of_adapters_split_across_files() {
    let first = "module fixed_clock\n\nlet mut start: Int = 3\n\n@adapter(time.now)\nfn now(): Int { start }\n";
    let second = "module fixed_clock\n\n@adapter(time.later)\nfn later(): Int { start + 1 }\n";

    let program = check_files(&[CLOCK, first, second]).expect("no errors");

    assert_eq!(program.contexts["fixed_clock"].adapters.len(), 2);
}

#[test]
fn reports_each_mistake_in_the_file_its_written_in() {
    let first = "module fixed_clock\n\nlet mut start: Int = 3\n\n@adapter(time.now)\nfn now(): Int { start }\n";
    let second = "module fixed_clock\n\nlet mut start: Int = 4\n\n\
                  @adapter(time.later)\nfn later(): Int { true }\n";

    assert_eq!(
        placed_errors(&[CLOCK, first, second]),
        [
            (2, 3, "`start` is declared more than once".to_string()),
            (2, 6, "expected `Int`, found `Bool`".to_string()),
        ]
    );
}

#[test]
fn reports_a_function_a_module_of_adapters_declares_twice() {
    let adapters = "module fixed_clock\n\n@adapter(time.now)\nfn now(): Int { 1 }\n\n\
                    @adapter(time.later)\nfn later(): Int { 2 }\n\n@adapter(time.now)\nfn now(): Int { 3 }\n";

    assert_eq!(
        placed_errors(&[CLOCK, adapters]),
        [(1, 10, "`now` is declared more than once".to_string())]
    );
}

/// An adapter counts as `@io`, so it may call a port it imports, under its
/// own name or another.
#[test]
fn an_adapter_calls_a_port_it_imports() {
    let game = "module game\n\n@export\n@port\nfn show(n: Int)\n";

    for (import, call) in [("print", "print"), ("print as say", "say")] {
        let adapters = format!(
            "module shout\n\nimport {{ {import} }} from std.console\n\n\
             @adapter(game.show)\nfn show(n: Int) {{\n  {call}(\"{{n}}\")\n}}\n"
        );

        assert_eq!(check_files(&[game, &adapters]).err(), None, "{import}");
    }
}

/// A port with constraints on its parameters and its result, and one
/// parameter with none.
const DICE: &str = "module dice\n\n\
    import { AtLeast } from std.numbers\n\n\
    const LAST: Int = 6\n\n\
    @export\n@port\nfn between(low: Int, high: Int & AtLeast(low)): Int\n\n\
    @export\n@port\nfn roll(sides: Int & Range(1, LAST) & AtLeast(1)): Int & Range(1, 6)\n\n\
    @export\n@port\nfn score(points: Int)\n";

/// Checks the dice ports with a module of adapters whose functions are
/// `adapters`, and gives back the errors.
fn dice_errors(adapters: &str) -> Vec<String> {
    let module =
        format!("module fixed_dice\n\nimport {{ AtLeast }} from std.numbers\n\n{adapters}");

    check_files(&[DICE, &module]).err().unwrap_or_default()
}

/// The message for an adapter's parameter or result whose constraints
/// aren't its port's.
const KEEP: &str = "an adapter keeps its port's constraints, so leave them out or write the port's";

#[test]
fn an_adapter_leaves_its_ports_constraints_out_or_writes_them_all() {
    let left_out = "@adapter(dice.between)\nfn between(low: Int, high: Int): Int { low }\n\
        @adapter(dice.roll)\nfn roll(sides: Int): Int { 1 }\n";
    assert_eq!(dice_errors(left_out), Vec::<String>::new());

    // Written as the port writes them, in any order.
    let written =
        "@adapter(dice.between)\nfn between(low: Int, high: Int & AtLeast(low)): Int { low }\n";
    assert_eq!(dice_errors(written), Vec::<String>::new());

    let reordered = "import { LAST } from dice\n\n\
        @adapter(dice.roll)\nfn roll(sides: Int & AtLeast(1) & Range(1, LAST)): Int & Range(1, 6) { 1 }\n";
    let exported = DICE.replace("const LAST", "@export\nconst LAST");
    let module = format!("module fixed_dice\n\nimport {{ AtLeast }} from std.numbers\n{reordered}");
    assert_eq!(check_files(&[&exported, &module]).err(), None);
}

#[test]
fn reports_an_adapters_constraint_its_port_doesnt_have() {
    let adapters = "@adapter(dice.score)\nfn score(points: Int & Range(0, 1)) { Unit }\n";

    assert_eq!(
        dice_errors(adapters),
        [format!(
            "`points` is `Int` in port function `dice.score`, found `Int & Range(0, 1)`: {KEEP}"
        )]
    );
}

#[test]
fn reports_an_adapters_constraints_that_arent_its_ports() {
    let adapters =
        "@adapter(dice.between)\nfn between(low: Int, high: Int & Range(0, 5)): Int { low }\n";

    assert_eq!(
        dice_errors(adapters),
        [format!("`high` is `Int & AtLeast(low)` in port function `dice.between`, found `Int & Range(0, 5)`: {KEEP}")]
    );

    // Only some of them is a mistake too.
    let adapters = "@adapter(dice.roll)\nfn roll(sides: Int & AtLeast(1)): Int { 1 }\n";

    assert_eq!(
        dice_errors(adapters),
        [format!("`sides` is `Int & Range(1, LAST) & AtLeast(1)` in port function `dice.roll`, found `Int & AtLeast(1)`: {KEEP}")]
    );
}

#[test]
fn reports_an_adapters_result_constraints_that_arent_its_ports() {
    let adapters = "@adapter(dice.roll)\nfn roll(sides: Int): Int & Range(0, 9) { 1 }\n";

    assert_eq!(
        dice_errors(adapters),
        [format!("`roll` gives back `Int & Range(1, 6)` in port function `dice.roll`, found `Int & Range(0, 9)`: {KEEP}")]
    );

    let adapters =
        "@adapter(dice.between)\nfn between(low: Int, high: Int): Int & Range(0, 9) { low }\n";

    assert_eq!(
        dice_errors(adapters),
        [format!("`between` gives back `Int` in port function `dice.between`, found `Int & Range(0, 9)`: {KEEP}")]
    );
}

/// Every name an adapter's constraints write must be one its own module
/// can see, and mean what it means in the port.
#[test]
fn reports_names_an_adapters_constraints_cant_find() {
    let adapters =
        "@adapter(dice.roll)\nfn roll(sides: Int & Range(1, LAST) & AtLeast(1)): Int { 1 }\n";
    assert_eq!(dice_errors(adapters), ["can't find `LAST` here"]);

    // A name that isn't there at all is reported as that, not as a
    // mismatch.
    let adapters = "@adapter(dice.roll)\nfn roll(sides: Int & Range(1, NOT_DECLARED) & AtLeast(1)): Int { 1 }\n";
    assert_eq!(dice_errors(adapters), ["can't find `NOT_DECLARED` here"]);

    let adapters = "@adapter(dice.score)\nfn score(points: Int & Rnage(0, 1)) { Unit }\n";
    assert_eq!(
        dice_errors(adapters),
        ["can't find a constraint named `Rnage`"]
    );

    let adapters = "const LAST: Int = 9\n\n\
        @adapter(dice.roll)\nfn roll(sides: Int & Range(1, LAST) & AtLeast(1)): Int { 1 }\n";

    assert_eq!(
        dice_errors(adapters),
        ["`LAST` in `sides`'s constraints is `fixed_dice.LAST` here, but `dice.LAST` in port function `dice.roll`: use the port's"]
    );
}

/// The constraints inside a type's angle brackets are the port's too.
#[test]
fn reports_an_adapters_item_constraints_that_arent_its_ports() {
    let port = "module names\n\n\
        @export\n@port\nfn names(): List<String & Length(0, 8)> & Length(0, 4)\n";

    let adapter = |result: &str| {
        let module =
            format!("module fixed_names\n\n@adapter(names.names)\nfn names(): {result} {{ [] }}\n");
        check_files(&[port, &module]).err().unwrap_or_default()
    };

    assert_eq!(adapter("List<String>"), Vec::<String>::new());
    assert_eq!(
        adapter("List<String & Length(0, 8)> & Length(0, 4)"),
        Vec::<String>::new()
    );

    assert_eq!(
        adapter("List<String & Length(0, 9)> & Length(0, 4)"),
        [format!("`names` gives back `List<String & Length(0, 8)> & Length(0, 4)` in port function `names.names`, found `List<String & Length(0, 9)> & Length(0, 4)`: {KEEP}")]
    );
}

/// An adapter may name its parameters differently, and its constraints
/// then read them by its own names.
#[test]
fn an_adapters_constraints_read_its_own_parameter_names() {
    let adapters = "@adapter(dice.between)\nfn between(least: Int, most: Int & AtLeast(least)): Int { least }\n";
    assert_eq!(dice_errors(adapters), Vec::<String>::new());

    let adapters =
        "@adapter(dice.between)\nfn between(least: Int, most: Int & AtLeast(low)): Int { least }\n";
    assert_eq!(dice_errors(adapters), ["can't find `low` here"]);

    // The port's constraints are shown with the adapter's names.
    let adapters =
        "@adapter(dice.between)\nfn between(least: Int, most: Int & AtLeast(0)): Int { least }\n";

    assert_eq!(
        dice_errors(adapters),
        [format!("`most` is `Int & AtLeast(least)` in port function `dice.between`, found `Int & AtLeast(0)`: {KEEP}")]
    );
}
