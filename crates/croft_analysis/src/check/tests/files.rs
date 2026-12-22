//! Programs split across files, and the snake fixture.

use std::fs;
use std::path::{Path, PathBuf};

use croft_syntax::SourceId;

use super::check_files;
use crate::Manifest;

/// Adds every source file in `folder`, however deep, to `found`.
fn find_source_files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).expect("fixture folder") {
        let path = entry.expect("folder entry").path();

        if path.is_dir() && path.ends_with("target") {
            continue;
        }

        if path.is_dir() {
            find_source_files(&path, found);
        } else if croft_syntax::is_source_file(&path) {
            found.push(path);
        }
    }
}

#[test]
fn accepts_the_snake_fixture() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/snake");
    let mut paths = Vec::new();
    find_source_files(&folder, &mut paths);

    let sources: Vec<String> = paths
        .iter()
        .map(|path| fs::read_to_string(path).unwrap())
        .collect();

    let files = (sources.iter().enumerate())
        .map(|(index, source)| croft_syntax::parse(source, SourceId(index as u32)).unwrap())
        .collect();

    // The files without a header line are the root module, named after
    // the package in croft.toml.
    let toml = fs::read_to_string(folder.join("croft.toml")).unwrap();
    let manifest = Manifest::parse(&toml, SourceId(99)).unwrap();

    let program =
        crate::check::check(files, Some(manifest)).unwrap_or_else(|errors| panic!("{errors:#?}"));

    let mut modules: Vec<&str> = (program.contexts.values())
        .filter(|c| !c.is_standard)
        .map(|c| c.name.name.as_str())
        .collect();

    modules.sort();
    assert_eq!(
        modules,
        [
            "fixed_random",
            "keyboard_controls",
            "scripted_controls",
            "snake",
            "text_screen"
        ]
    );
}

#[test]
fn merges_a_context_split_across_files() {
    let shared = "module dungeon\nstruct RoomId: Int\n";
    let fields = "module dungeon\nstruct Room {\n  id: RoomId\n  lives: Int\n}\n";
    let functions =
        "module dungeon\nfn reset(room: Room): Room { Room { id: room.id, lives: 3 } }\n";
    let program = check_files(&[shared, fields, functions]).expect("no errors");
    let dungeon = &program.contexts["dungeon"];
    assert_eq!(dungeon.values.len(), 2);
    assert_eq!(dungeon.functions.len(), 1);
}

#[test]
fn reports_a_name_declared_in_two_files() {
    let first = "module dungeon\nstruct RoomId: Int\n";
    let second = "module dungeon\nstruct RoomId: Int\nstruct Room { id: RoomId }\n";
    let errors = check_files(&[first, second]).err().unwrap();
    assert_eq!(errors, vec!["`RoomId` is declared more than once"]);
}
