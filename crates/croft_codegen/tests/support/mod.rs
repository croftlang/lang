//! Generating, building and running Croft programs for the tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use croft_syntax::{parse, SourceId};

/// Every warning is an error, and nothing past C89 is allowed.
pub const FLAGS: [&str; 7] = [
    "-std=c89",
    "-pedantic",
    "-Wall",
    "-Wextra",
    "-Werror",
    "-Wdeclaration-after-statement",
    "-O2",
];

/// What `compile` adds when `CROFT_SANITIZE=1`: AddressSanitizer and
/// UndefinedBehaviorSanitizer, stopping at the first report, at `-O1` so a
/// report names the line it came from.
pub const SANITIZER_FLAGS: [&str; 5] = [
    "-O1",
    "-g",
    "-fsanitize=address,undefined",
    "-fno-sanitize-recover=all",
    "-fno-omit-frame-pointer",
];

/// What macOS also needs. With AddressSanitizer on, its headers no longer
/// turn `sprintf` into the checked builtin, so they warn that it's
/// deprecated; and `-g` there writes a `.dSYM` folder beside the program,
/// which the tests that list a folder's files don't expect.
#[cfg(target_os = "macos")]
const PLATFORM_SANITIZER_FLAGS: [&str; 2] = ["-g0", "-Wno-deprecated-declarations"];

/// What other systems also need: nothing.
#[cfg(not(target_os = "macos"))]
const PLATFORM_SANITIZER_FLAGS: [&str; 0] = [];

/// Whether the tests build C with the sanitizers, which `CROFT_SANITIZE=1`
/// asks for. It's off by default: a sanitized build takes a few times as long.
pub fn sanitizing() -> bool {
    std::env::var("CROFT_SANITIZE").is_ok_and(|value| value == "1")
}

/// Every source file in a folder and the folders inside it, sorted by path.
pub fn source_files(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();

    for entry in fs::read_dir(folder).expect("a program folder") {
        let path = entry.expect("a folder entry").path();

        if path.is_dir() {
            found.extend(source_files(&path));
        } else if croft_syntax::is_source_file(&path) {
            found.push(path);
        }
    }

    found.sort();

    found
}

/// Parses and checks the program in a folder, with its croft.toml, as the
/// `test` target builds it.
pub fn check_program(folder: &Path) -> croft_analysis::Program {
    check_program_for(folder, "test")
}

/// Parses and checks the program in a folder, with its croft.toml, as
/// `target` builds it, with the constants that target sets.
pub fn check_program_for(folder: &Path, target: &str) -> croft_analysis::Program {
    let files = source_files(folder)
        .iter()
        .enumerate()
        .map(|(index, path)| {
            let text = fs::read_to_string(path).unwrap();
            let mut file = parse(&text, SourceId(index as u32)).expect("valid syntax");

            // Where the file is, for the paths its adapters' C is read from.
            let inside = path.strip_prefix(folder).unwrap().to_string_lossy();

            file.location = Some(croft_syntax::ast::FileLocation {
                path: inside.replace('\\', "/"),
                folder: Some(folder.to_path_buf()),
            });

            file
        })
        .collect();

    let toml =
        fs::read_to_string(folder.join(croft_analysis::MANIFEST_FILE)).expect("a croft.toml");
    let manifest =
        croft_analysis::Manifest::parse(&toml, SourceId(999)).expect("a valid croft.toml");

    let mut program =
        croft_analysis::check(files, Some(manifest)).unwrap_or_else(|errors| panic!("{errors:#?}"));

    if let Some(checked) = croft_analysis::check_for_target(&program, target) {
        program = checked.unwrap_or_else(|errors| panic!("{errors:#?}"));
    }

    program.sources = (source_files(folder).iter())
        .map(|path| {
            path.strip_prefix(folder)
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();

    program
}

/// Writes the C for one program and target into a fresh folder.
pub fn generate(folder: &Path, target: &str, name: &str) -> PathBuf {
    let program = check_program_for(folder, target);

    let output = std::env::temp_dir().join(format!(
        "croft_codegen_{name}_{target}_{}",
        std::process::id()
    ));

    fs::create_dir_all(&output).unwrap();

    for file in croft_codegen::generate(&program, target).expect("generated C") {
        fs::write(output.join(&file.name), file.contents).unwrap();
    }

    output
}

/// Whether a C compiler named `cc` is installed.
pub fn has_c_compiler() -> bool {
    Command::new("cc")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Runs `cc` in a folder with the strict C89 flags and the given arguments,
/// and with the sanitizers when `sanitizing` says so.
pub fn compile(folder: &Path, extra: &[&str]) -> std::process::Output {
    let mut sanitizer: Vec<&str> = Vec::new();

    if sanitizing() {
        sanitizer.extend(SANITIZER_FLAGS);
        sanitizer.extend(PLATFORM_SANITIZER_FLAGS);
    }

    Command::new("cc")
        .args(FLAGS)
        .args(sanitizer)
        .args(extra)
        .current_dir(folder)
        .output()
        .expect("the C compiler runs")
}

/// Builds and runs the program of that name in `tests/programs`.
pub fn run_program(name: &str) {
    run_program_at(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/programs")
            .join(name),
        name,
    );
}

/// Builds a program for the `test` target and runs it, failing if it exits with an error.
pub fn run_program_at(source: &Path, name: &str) {
    if !has_c_compiler() {
        eprintln!("skipping {name}: no C compiler named `cc`");
        return;
    }

    let output = generate(source, "test", name);
    let mut files = vec!["croft_runtime.c", "program.c", "-o", "program"];

    // Linux keeps `sqrt` in libm, which only `-lm` links.
    if check_program(source).uses_math() {
        files.push("-lm");
    }

    let built = compile(&output, &files);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = Command::new(output.join("program"))
        .output()
        .expect("the program runs");

    assert!(
        ran.status.success(),
        "a check failed: {}",
        String::from_utf8_lossy(&ran.stderr)
    );

    fs::remove_dir_all(output).ok();
}
