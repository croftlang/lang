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
