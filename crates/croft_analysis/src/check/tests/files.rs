//! Programs split across files, and the snake fixture.

use std::fs;
use std::path::{Path, PathBuf};

use super::check_files;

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

    let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
    let program = check_files(&sources).unwrap_or_else(|errors| panic!("{errors:#?}"));

    let mut contexts: Vec<&str> = (program.contexts.values())
        .filter(|c| !c.is_standard)
        .map(|c| c.name.name.as_str())
        .collect();

    contexts.sort();
    assert_eq!(contexts, ["Platform", "Snake"]);
}

#[test]
fn merges_a_context_split_across_files() {
    let shared = "context Dungeon\nvalue RoomId: Int\n";
    let fields = "context Dungeon\nvalue Room {\n  id: RoomId\n  lives: Int\n}\n";
    let functions =
        "context Dungeon\nfn reset(room: Room): Room = Room { id: room.id, lives: 3 }\n";
    let program = check_files(&[shared, fields, functions]).expect("no errors");
    let dungeon = &program.contexts["Dungeon"];
    assert_eq!(dungeon.values.len(), 2);
    assert_eq!(dungeon.functions.len(), 1);
}

#[test]
fn reports_a_name_declared_in_two_files() {
    let first = "context Dungeon\nvalue RoomId: Int\n";
    let second = "context Dungeon {\n    value RoomId: Int\n    value Room { id: RoomId }\n}";
    let errors = check_files(&[first, second]).err().unwrap();
    assert_eq!(errors, vec!["`RoomId` is declared more than once"]);
}
