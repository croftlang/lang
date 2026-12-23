//! Modules of adapters, modules of adapters split across files, and the
//! adapters table of each target that says which adapter fills each port.

use croft_syntax::{parse, SourceId};

use super::check_files;
use super::manifest::{bound, check_source};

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

/// A module whose ports it fills itself, with an adapter on each target:
/// the desktop's for every port, and a quiet one for `screen_clear`.
const ENGINE: &str = "module engine\n\n\
    @export\n@port\nfn screen_setup()\n\n\
    @export\n@port\nfn screen_clear()\n\n\
    @export\n@port\nfn screen_present()\n\n\
    @io\nfn run() {\n  screen_setup()\n  screen_clear()\n  screen_present()\n}\n\n\
    @adapter(engine.screen_setup)\nfn desktop_screen_setup() { Unit }\n\n\
    @adapter(engine.screen_clear)\nfn desktop_screen_clear() { Unit }\n\n\
    @adapter(engine.screen_present)\nfn desktop_screen_present() { Unit }\n\n\
    @adapter(engine.screen_clear)\nfn quiet_screen_clear() { Unit }\n";

/// A croft.toml whose desktop target starts at `engine.run`, with `lines`
/// in its adapters table from line 8, and `settings` under the target.
fn table_with(settings: &str, lines: &str) -> String {
    format!(
        "[package]\nname = \"game\"\n\n[target.desktop]\nmain = \"engine.run\"\n{settings}\n[target.desktop.adapters]\n{lines}\n"
    )
}

/// A croft.toml whose desktop target starts at `engine.run`, with `lines`
/// in its adapters table from line 8.
fn table(lines: &str) -> String {
    table_with("", lines)
}

/// The adapter each port of `ENGINE` and `extra` is filled with on the
/// desktop target with `lines` in its table.
fn engine_bound(extra: &str, lines: &str) -> Vec<(String, String)> {
    bound(&format!("{ENGINE}{extra}"), &table(lines), "desktop")
}

/// The errors checking `ENGINE` and `extra` with `toml` gives.
fn engine_errors(extra: &str, toml: &str) -> Vec<String> {
    check_source(&format!("{ENGINE}{extra}"), toml)
}

/// `(port, adapter)`, both named in full.
fn pair(port: &str, adapter: &str) -> (String, String) {
    (port.to_string(), adapter.to_string())
}

/// The desktop's adapter for each of `ENGINE`'s ports.
const DESKTOP: &str = "engine.screen_setup = \"engine.desktop_screen_setup\"\n\
    engine.screen_clear = \"engine.desktop_screen_clear\"\n\
    engine.screen_present = \"engine.desktop_screen_present\"";

#[test]
fn fills_each_port_with_the_adapter_its_line_names() {
    assert_eq!(
        engine_bound("", DESKTOP),
        [
            pair("engine.screen_clear", "engine.desktop_screen_clear"),
            pair("engine.screen_present", "engine.desktop_screen_present"),
            pair("engine.screen_setup", "engine.desktop_screen_setup"),
        ]
    );
}

/// A `*` in a line's port stands for the same text in its adapter.
#[test]
fn a_wildcard_fills_every_port_it_matches() {
    let lines = "engine.\"screen_*\" = \"engine.desktop_screen_*\"";

    assert_eq!(
        engine_bound("", lines),
        [
            pair("engine.screen_clear", "engine.desktop_screen_clear"),
            pair("engine.screen_present", "engine.desktop_screen_present"),
            pair("engine.screen_setup", "engine.desktop_screen_setup"),
        ]
    );
}

#[test]
fn a_line_naming_one_port_wins_over_a_wildcard() {
    let lines = "engine.\"screen_*\" = \"engine.desktop_screen_*\"\n\
                 engine.screen_clear = \"engine.quiet_screen_clear\"";

    assert_eq!(
        engine_bound("", lines),
        [
            pair("engine.screen_clear", "engine.quiet_screen_clear"),
            pair("engine.screen_present", "engine.desktop_screen_present"),
            pair("engine.screen_setup", "engine.desktop_screen_setup"),
        ]
    );
}

/// The adapter a line names must fill the port the line names, as its
/// `@adapter(...)` says.
#[test]
fn reports_an_adapter_for_another_port() {
    let lines = DESKTOP.replace(
        "engine.screen_clear = \"engine.desktop_screen_clear\"",
        "engine.screen_clear = \"engine.desktop_screen_present\"",
    );

    assert_eq!(
        engine_errors("", &table(&lines)),
        ["9: target `desktop` fills `engine.screen_clear` with `engine.desktop_screen_present`, but that adapter fills `engine.screen_present`"]
    );
}

/// Each line's key names a port and its value an `@adapter` function, both
/// of which the program has.
#[test]
fn reports_a_line_naming_what_the_program_doesnt_have() {
    let every = "engine.\"screen_*\" = \"engine.desktop_screen_*\"";

    let cases = [
        (
            "nowhere.screen_setup = \"engine.desktop_screen_setup\"",
            "9: there's no module called `nowhere`, which `nowhere.screen_setup` under `[target.desktop.adapters]` names",
        ),
        (
            "engine.run = \"engine.desktop_screen_setup\"",
            "9: `engine.run` isn't a port: each key under `[target.desktop.adapters]` names a `@port` function, and its value names the adapter that fills it",
        ),
        (
            "engine.screen_tidy = \"engine.desktop_screen_setup\"",
            "9: `engine` has no port called `screen_tidy`, which `engine.screen_tidy` under `[target.desktop.adapters]` names",
        ),
        (
            "engine.screen_setup = \"nowhere.setup\"",
            "9: target `desktop` fills `engine.screen_setup` with `nowhere.setup`, but there's no module called `nowhere`",
        ),
        (
            "engine.screen_setup = \"engine.run\"",
            "9: target `desktop` fills `engine.screen_setup` with `engine.run`, but `engine.run` isn't an `@adapter` function: write `@adapter(engine.screen_setup)` above it",
        ),
        (
            "engine.screen_setup = \"engine.setup\"",
            "9: target `desktop` fills `engine.screen_setup` with `engine.setup`, but `engine` has no adapter called `setup`",
        ),
    ];

    for (line, expected) in cases {
        let lines = format!("{every}\n{line}");

        assert_eq!(engine_errors("", &table(&lines)), [expected], "{line}");
    }
}

/// A wildcard that matches no port is most likely misspelt.
#[test]
fn reports_a_wildcard_that_matches_no_port() {
    let lines = format!("{DESKTOP}\nengine.\"scren_*\" = \"engine.desktop_screen_*\"");

    assert_eq!(
        engine_errors("", &table(&lines)),
        ["11: `engine.\"scren_*\"` under `[target.desktop.adapters]` matches no port in `engine`: check its spelling against the module's `@port` functions"]
    );
}

/// Every port a wildcard matches needs the adapter it names, whether the
/// target reaches the port or not.
#[test]
fn every_port_a_wildcard_matches_needs_its_adapter() {
    let extra = "module engine\n\n@export\n@port\nfn screen_flip()\n";
    let lines = "engine.\"screen_*\" = \"engine.desktop_screen_*\"";

    assert_eq!(
        engine_errors(extra, &table(lines)),
        ["8: target `desktop` fills `engine.screen_flip` with `engine.desktop_screen_flip` through `engine.\"screen_*\" = \"engine.desktop_screen_*\"`, but `engine` has no adapter called `desktop_screen_flip`"]
    );
}

#[test]
fn two_wildcards_cant_match_one_port() {
    let lines = "engine.\"screen_*\" = \"engine.desktop_screen_*\"\n\
                 engine.\"*_clear\" = \"engine.quiet_*_clear\"";

    assert_eq!(
        engine_errors("", &table(lines)),
        ["9: `engine.\"screen_*\" = \"engine.desktop_screen_*\"` and `engine.\"*_clear\" = \"engine.quiet_*_clear\"` under `[target.desktop.adapters]` both match port `engine.screen_clear`: give it a line of its own, which wins over both, or change one of them so they don't overlap"]
    );

    // A line of its own settles it.
    let settled = format!("{lines}\nengine.screen_clear = \"engine.quiet_screen_clear\"");
    assert_eq!(engine_errors("", &table(&settled)), Vec::<String>::new());
}

/// A reached port with no line is an error giving the line to add, with
/// `<module>.<adapter>` when the program has more than one adapter for it.
#[test]
fn reports_a_reached_port_with_no_line() {
    let lines = "engine.screen_setup = \"engine.desktop_screen_setup\"\n\
                 engine.screen_present = \"engine.desktop_screen_present\"";

    assert_eq!(
        engine_errors("", &table(lines)),
        ["4: target `desktop` doesn't say what fills port `engine.screen_clear`: add a line such as `engine.screen_clear = \"<module>.<adapter>\"` under `[target.desktop.adapters]`"]
    );
}

/// A module of the game's ports, and one of adapters for them that counts
/// in a module-level `let mut`, so its adapters share that state.
const COUNTED: &str = "module game\n\n\
    @export\n@port\nfn clear()\n\n\
    @export\n@port\nfn tick()\n\n\
    @io\nfn run() {\n  clear()\n  tick()\n}\n\n\
    module counter\n\nlet mut ticks: Int = 0\n\n\
    @adapter(game.clear)\nfn clear() {\n  ticks = 0\n}\n\n\
    @adapter(game.tick)\nfn tick() {\n  ticks = ticks + 1\n}\n\n\
    module plain\n\n\
    @adapter(game.clear)\nfn clear() { Unit }\n\n\
    @adapter(game.tick)\nfn tick() { Unit }\n";

/// A module of adapters that keeps state is taken whole or not at all.
#[test]
fn a_module_that_keeps_state_fills_all_its_ports_or_none() {
    let toml = |lines: &str| {
        format!("[package]\nname = \"game\"\n\n[target.desktop]\nmain = \"game.run\"\n\n[target.desktop.adapters]\n{lines}\n")
    };

    for whole in ["game.\"*\" = \"counter.*\"", "game.\"*\" = \"plain.*\""] {
        assert_eq!(check_source(COUNTED, &toml(whole)), Vec::<String>::new());
    }

    let mixed = "game.clear = \"counter.clear\"\ngame.tick = \"plain.tick\"";

    assert_eq!(
        check_source(COUNTED, &toml(mixed)),
        ["9: target `desktop` fills `game.tick` with `plain.tick` but `game.clear` with `counter.clear`. `counter` keeps state that its adapters share, so its ports come from it together or not at all: to fill them all from `plain`, write `game.\"*\" = \"plain.*\"` under `[target.desktop.adapters]`"]
    );

    // A port the target maps counts though it never reaches it.
    let source = COUNTED.replace("  clear()\n  tick()\n", "  clear()\n");
    assert_eq!(check_source(&source, &toml(mixed)).len(), 1);
}

/// A program that reads and writes a file.
const COPIES: &str = "module copies\n\n\
    import { FileError, read, write } from std.files\n\n\
    @io\nfn run(): Result<Unit, FileError> {\n  let data = read(\"in.txt\", 16)?\n  write(\"out.txt\", data)?\n  Unit\n}\n";

/// A module of adapters for every port of `std.files`, made from
/// `std.stdio_files` with natives of its own.
fn recorded_files() -> String {
    let stdio = croft_std::context("std.stdio_files")
        .expect("std.stdio_files")
        .source;
    let start = stdio.find("module stdio_files").expect("its module line");

    stdio[start..]
        .replace("module stdio_files", "module recorded")
        .replace("native croft_files_", "native recorded_")
}

/// A `*` line that names adapters a module doesn't have still fills those
/// ports, so the module's own errors are all that's reported, and the
/// standard adapters don't fill them by default behind its back.
#[test]
fn a_wildcard_with_missing_adapters_doesnt_take_the_default_too() {
    let recorded = "module recorded\n\nimport { FileError } from std.files\n\n\
        @adapter(std.files.write)\nfn write(path: String, data: Bytes): Result<Unit, FileError> {\n  Ok(Unit)\n}\n";
    let source = format!("{COPIES}{recorded}");
    let toml = "[package]\nname = \"copies\"\n\n[target.desktop]\nmain = \"copies.run\"\n\n\
        [target.desktop.adapters]\nstd.files.\"*\" = \"recorded.*\"\n";

    let errors = check_source(&source, toml);

    assert_eq!(
        errors,
        ["8: `std.files.\"*\" = \"recorded.*\"` under `[target.desktop.adapters]` needs adapters that `recorded` doesn't have: `read`, `read_part`, `size`, `append`, `exists`, `remove`, `list`, `make_folder`, `copy`, `rename`, `open`, `read_from` and `close`. Write them in `recorded`, or give each of those ports a line of its own"]
    );
}

/// `std.stdio_files` keeps its open files in its C, so a target takes
/// all of `std.files` from it, by default or by its lines, or none.
#[test]
fn std_stdio_files_fills_every_file_port_or_none() {
    let source = format!("{COPIES}{}", recorded_files());
    let toml = |lines: &str| {
        format!("[package]\nname = \"copies\"\n\n[target.desktop]\nmain = \"copies.run\"\n\n[target.desktop.adapters]\n{lines}\n")
    };

    assert_eq!(
        check_source(&source, &toml("std.files.write = \"recorded.write\"")),
        ["8: target `desktop` fills `std.files.write` with `recorded.write` but `std.files.read` with `std.stdio_files.read`. `std.stdio_files` keeps state that its adapters share, so its ports come from it together or not at all: to fill them all from `recorded`, write `std.files.\"*\" = \"recorded.*\"` under `[target.desktop.adapters]`"]
    );

    let swapped = bound(
        &source,
        &toml("std.files.\"*\" = \"recorded.*\""),
        "desktop",
    );

    assert!(
        swapped
            .iter()
            .all(|(_, adapter)| adapter.starts_with("recorded.")),
        "{swapped:?}"
    );
    assert_eq!(swapped.len(), 14);
}

/// A standard port the target reaches is filled by default, from the
/// standard module of adapters for the target's machine, which comes
/// whole since its C declares every port's native. Nothing is bound for
/// standard ports the program never reaches.
#[test]
fn fills_reached_standard_ports_by_default() {
    let source = "module game\n\n\
        import { now } from std.time\n\n\
        @io\nfn run() {\n  let at = now()\n}\n";
    let toml = "[package]\nname = \"game\"\n\n[target.desktop]\nmain = \"game.run\"\n";

    assert_eq!(
        bound(source, toml, "desktop"),
        [
            pair("std.time.elapsed", "std.system_clock.elapsed"),
            pair("std.time.now", "std.system_clock.now"),
            pair("std.time.today", "std.system_clock.today"),
            pair("std.time.wait", "std.system_clock.wait"),
        ]
    );
}

/// A line overrides a standard default, and the default still fills the
/// ports the line doesn't name.
#[test]
fn a_line_overrides_a_standard_default() {
    let source = "module game\n\n\
        import { now, wait } from std.time\n\n\
        @io\nfn run() {\n  wait(1)\n  let at = now()\n}\n\n\
        module fixed_clock\n\n\
        import { Time } from std.time\n\n\
        @adapter(std.time.now)\nfn now(): Time { Time { hour: 12, minute: 0, second: 0 } }\n";
    let toml = "[package]\nname = \"game\"\n\n[target.desktop]\nmain = \"game.run\"\n\n\
                [target.desktop.adapters]\nstd.time.now = \"fixed_clock.now\"\n";

    let found = bound(source, toml, "desktop");

    assert!(
        found.contains(&pair("std.time.now", "fixed_clock.now")),
        "{found:?}"
    );
    assert!(
        found.contains(&pair("std.time.wait", "std.system_clock.wait")),
        "{found:?}"
    );
}

/// No standard adapter for `std.http`'s client builds for a Spectrum, so
/// a target for one that reaches it names an adapter of its own.
#[test]
fn a_machine_without_a_standard_adapter_needs_a_line() {
    let source = "module game\n\n\
        import { get } from std.http\n\n\
        @io\nfn run() {\n  let page = get(\"https://croftlang.com\", [:])\n}\n";
    let toml = "[package]\nname = \"game\"\n\n[target.zx]\nmain = \"game.run\"\ncc = \"zcc +zx\"\n";

    assert_eq!(
        check_source(source, toml),
        ["4: target `zx` doesn't say what fills port `std.http.get`, and no standard adapter for it builds for the target's machine: add a line such as `std.http.get = \"<module>.<adapter>\"` under `[target.zx.adapters]`, naming an adapter of your own"]
    );
}

/// The old `adapters = [...]` list is an error at its key showing the
/// table that does what it did, leaving out standard modules that are the
/// target's defaults already.
#[test]
fn the_old_list_of_modules_shows_the_table_to_write() {
    let extra = "module big_screen\n\n\
        @adapter(engine.screen_setup)\nfn big_screen_setup() { Unit }\n\n\
        @adapter(engine.screen_clear)\nfn big_screen_clear() { Unit }\n\n\
        @adapter(engine.screen_present)\nfn big_screen_present() { Unit }\n\n\
        module beeper\n\n@adapter(std.console.print)\nfn beep(text: String) { Unit }\n";

    let toml = "[package]\nname = \"game\"\n\n[target.desktop]\nmain = \"engine.run\"\n\
                adapters = [\"big_screen\", \"beeper\", \"std.seeded_random\", \"std.system_clock\"]\n";

    assert_eq!(
        engine_errors(extra, toml),
        ["6: `adapters = [...]` was removed from Croft: a target names the adapter that fills each port in a table of its own. Delete this line and add this table:\n\n\
          [target.desktop.adapters]\n\
          engine.\"*\" = \"big_screen.big_*\"\n\
          std.console.print = \"beeper.beep\"\n\
          std.random.between = \"std.seeded_random.between\""]
    );

    // A list of only the target's defaults is simply deleted.
    let toml =
        "[package]\nname = \"game\"\n\n[target.zx]\nmain = \"engine.run\"\ncc = \"zcc +zx\"\n\
                adapters = [\"std.seeded_random\", \"std.stdio_files\"]\n";

    assert_eq!(
        engine_errors(extra, toml),
        ["7: `adapters = [...]` was removed from Croft, and the standard adapters it lists are the ones target `zx` uses by default: delete this line"]
    );
}
