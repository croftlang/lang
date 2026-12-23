//! The `machine` a target is for. C for one machine goes on an adapter of
//! its own, which that machine's target takes, so `machine` only names it.

use croft_syntax::SourceId;

use crate::manifest::Manifest;

/// A croft.toml with one target, `zx`, with `machine` as given (a whole
/// line, or empty for none).
fn manifest(machine: &str) -> String {
    format!("[package]\nname = \"dispatch\"\n\n[target.zx]\nmain = \"dispatch.run\"\n{machine}\n")
}

/// The message `Manifest::parse` gives for `toml`, with its line.
fn parse_error(toml: &str) -> String {
    let error = Manifest::parse(toml, SourceId(1)).unwrap_err();

    format!("{}: {}", error.span.line, error.message)
}

/// A target says which machine it's for with `machine`.
#[test]
fn reads_the_machine_a_target_is_for() {
    let manifest = Manifest::parse(&manifest("machine = \"spectrum\""), SourceId(1)).unwrap();

    let machine = manifest.targets[0]
        .machine
        .as_ref()
        .map(|m| m.name.as_str());
    assert_eq!(machine, Some("spectrum"));
}

/// A target's `machine` is a plain name, like a target's.
#[test]
fn reports_a_wrongly_written_machine() {
    let wrong = [
        (
            "machine = \"zx spectrum\"",
            "6: `zx spectrum` can't be a machine name: use only ASCII letters, digits, `_` and `-`, not starting with `-`, such as `machine = \"spectrum\"`",
        ),
        (
            "machine = \"\"",
            "6: the machine name is empty: use ASCII letters, digits, `_` and `-`, such as `machine = \"spectrum\"`",
        ),
    ];

    for (line, message) in wrong {
        assert_eq!(parse_error(&manifest(line)), message);
    }
}
