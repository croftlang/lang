//! The hash of a saved aggregate's layout, which every save starts with,
//! changes only when its saved form would: an aggregate holding an error
//! saves it by its place among the errors that field can be, so another
//! error elsewhere in the program leaves the hash alone.

// Shared with run.rs; this file uses only part of it.
#[allow(dead_code)]
mod support;

use std::fs;

use support::generate;

/// A bin that keeps a `Fault`, which is a `Dent` or whatever `fault`
/// includes, with `extra` added to the context.
fn program(include: &str, extra: &str) -> String {
    format!(
        "context Yard {{
    export {{ Check }}

    identity BinId for Bin: Int where Range(1, 9)

    error Dent {{
        depth: Int
    }}

    error Crack

    enum Fault {{
        include Dent
        {include}
    }}

    aggregate Bin {{
        id: BinId
        fault: Fault

        error NotFound

        factory Sample(id: BinId) = Bin {{ id, fault: Dent {{ depth: 2 }} }}
    }}

    repository Bins for Bin

    {extra}

    enum Failure {{
        include Bin.Error
        include StorageError
    }}

    service Check {{
        export {{ run }}

        fn run(): Result<Unit, Failure> {{
            calls {{ Bins }}
        }} = {{
            Bins.save(Bin.Sample(id: 1)?)?
            Unit
        }}
    }}
}}

domain Program {{
    contexts {{ Yard }}
    import {{ Check }} from Yard
}} = Check.run()?
"
    )
}

/// The layout hash a save of `Bin` starts with, in the C made for `source`.
fn bin_hash(name: &str, source: &str) -> String {
    let folder =
        std::env::temp_dir().join(format!("croft_saved_layout_{name}_{}", std::process::id()));

    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("main.croft"), source).unwrap();
    fs::write(
        folder.join("croft.toml"),
        "[package]\nname = \"yard\"\n\n[target.test.adapters]\nFiles = \"StdioFiles\"\nBins = \"FileStorage\"\n",
    )
    .unwrap();

    let output = generate(&folder, "test", &format!("saved_layout_{name}"));
    let c = fs::read_to_string(output.join("program.c")).unwrap();

    fs::remove_dir_all(&folder).ok();
    fs::remove_dir_all(&output).ok();

    let start = c.find("croft_bytes_put_int(&writer, ").expect("a save") + 29;
    let end = start + c[start..].find('L').expect("the hash");

    c[start..end].to_string()
}

/// Another error anywhere else leaves the hash of `Bin`'s layout alone,
/// but one more error its `fault` can be, or a new field on one it can
/// be, changes it.
#[test]
fn hashes_only_the_errors_a_field_can_be() {
    let plain = bin_hash("plain", &program("", ""));

    let unrelated = bin_hash(
        "unrelated",
        &program("", "error Scratch {\n        length: Int\n    }"),
    );

    assert_eq!(plain, unrelated);

    let more = bin_hash("more", &program("include Crack", ""));
    assert_ne!(plain, more);

    let wider = (program("", ""))
        .replace("depth: Int", "depth: Int\n        width: Int")
        .replace("depth: 2", "depth: 2, width: 1");

    assert_ne!(plain, bin_hash("wider", &wider));
}
