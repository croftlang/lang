//! Every `sizeof` in the runtime C, in `croft.h` and in the C written for
//! every test program has its whole operand in brackets: `sizeof (x)` and
//! `sizeof ((s).text)`, never `sizeof x` or `sizeof (s).text`. Both are
//! valid C89, but some compilers (PVSnesLib's 816-tcc) read `sizeof (s)` as
//! the whole operand and then stop at the `.text` after it.

// Shared with run.rs; this file uses only part of it.
#[allow(dead_code)]
mod support;

use std::fs;
use std::path::{Path, PathBuf};

use support::check_program;

/// The generated files that hold C Croft writes itself. The C files a
/// program's adapters bring are left out.
const GENERATED: [&str; 4] = ["program.c", "program.h", "croft.h", "croft_runtime.c"];

/// The folder of this crate.
fn crate_folder() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// Every program folder under `tests/programs`.
fn programs() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(crate_folder().join("tests/programs"))
        .expect("the test programs")
        .map(|entry| entry.expect("a folder entry").path())
        .filter(|path| path.join("croft.toml").exists())
        .collect();

    found.sort();

    found
}

/// The names of the targets a program's croft.toml declares.
fn targets(folder: &Path) -> Vec<String> {
    let toml = fs::read_to_string(folder.join("croft.toml")).expect("a croft.toml");

    toml.lines()
        .filter_map(|line| line.strip_prefix("[target."))
        .filter_map(|rest| rest.strip_suffix(']'))
        .filter(|name| !name.contains('.'))
        .map(str::to_string)
        .collect()
}

/// The index of the bracket that closes the one at `open`, if there is one.
fn closing_bracket(text: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0;

    for (index, byte) in text.iter().enumerate().skip(open) {
        match byte {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;

                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }

    None
}

/// Each line in some C whose `sizeof` doesn't have its whole operand in
/// brackets: one with no bracket after it, or with `.`, `->` or `[` after
/// the bracket closes.
fn unbracketed(c: &str) -> Vec<String> {
    let text = c.as_bytes();
    let mut found = Vec::new();

    for (at, _) in c.match_indices("sizeof") {
        let before = at.checked_sub(1).map(|index| text[index]);
        let after = text.get(at + "sizeof".len()).copied();
        let is_word =
            |byte: Option<u8>| byte.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_');

        if is_word(before) || is_word(after) {
            continue;
        }

        let line_start = c[..at].rfind('\n').map_or(0, |index| index + 1);
        let line_end = c[at..].find('\n').map_or(c.len(), |index| at + index);
        let line = c[line_start..line_end].trim().to_string();

        let rest = c[at + "sizeof".len()..].trim_start();
        let open = c.len() - rest.len();

        if !rest.starts_with('(') {
            found.push(line);
            continue;
        }

        let Some(close) = closing_bracket(text, open) else {
            found.push(line);
            continue;
        };

        let next = c[close + 1..].trim_start();

        if next.starts_with('.') || next.starts_with("->") || next.starts_with('[') {
            found.push(line);
        }
    }

    found
}

/// The runtime's own files, before any are trimmed for a program.
#[test]
fn runtime_brackets_every_sizeof() {
    let runtime = crate_folder().join("src/runtime");
    let mut found = Vec::new();

    for entry in fs::read_dir(&runtime).expect("the runtime folder") {
        let path = entry.expect("a folder entry").path();
        let is_c = path
            .extension()
            .is_some_and(|extension| extension == "c" || extension == "h");

        if !is_c {
            continue;
        }

        let c = fs::read_to_string(&path).expect("a runtime file");
        let name = path.file_name().unwrap().to_string_lossy().into_owned();

        found.extend(
            unbracketed(&c)
                .into_iter()
                .map(|line| format!("{name}: {line}")),
        );
    }

    assert!(
        found.is_empty(),
        "sizeof without brackets round its operand:\n{}",
        found.join("\n")
    );
}

/// The C written for every test program, on every target it declares.
#[test]
fn generated_c_brackets_every_sizeof() {
    let mut found = Vec::new();

    for folder in programs() {
        let program = check_program(&folder);
        let name = folder.file_name().unwrap().to_string_lossy().into_owned();

        for target in targets(&folder) {
            // A program that stops on a target on purpose (`debug` on a
            // release build) writes no C there.
            let Ok(files) = croft_codegen::generate(&program, &target) else {
                continue;
            };

            for file in files
                .iter()
                .filter(|file| GENERATED.contains(&file.name.as_str()))
            {
                found.extend(
                    unbracketed(&file.contents)
                        .into_iter()
                        .map(|line| format!("{name} {target} {}: {line}", file.name)),
                );
            }
        }
    }

    found.sort();
    found.dedup();

    assert!(
        found.is_empty(),
        "sizeof without brackets round its operand:\n{}",
        found.join("\n")
    );
}

/// The check itself: what it lets through and what it reports.
#[test]
fn unbracketed_finds_operands_without_brackets() {
    assert!(unbracketed("n = sizeof (croft_int);").is_empty());
    assert!(unbracketed("n = sizeof ((s).text);").is_empty());
    assert!(unbracketed("n = sizeof (a) / sizeof (a[0]);").is_empty());
    assert!(unbracketed("croft_sizeof_thing(x);").is_empty());

    assert_eq!(
        unbracketed("n = sizeof (s).text;"),
        vec!["n = sizeof (s).text;"]
    );
    assert_eq!(unbracketed("n = sizeof *out;"), vec!["n = sizeof *out;"]);
    assert_eq!(
        unbracketed("n = sizeof (*out)->x;"),
        vec!["n = sizeof (*out)->x;"]
    );
    assert_eq!(
        unbracketed("n = sizeof (a)[0];"),
        vec!["n = sizeof (a)[0];"]
    );
}
