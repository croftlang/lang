//! `croft run`: compiles a project for one target, builds the C with the
//! target's `cc` from `croft.toml` or else the system's C compiler, and runs
//! the program.

use std::env;
use std::path::Path;
use std::process::Command;

use crate::compile::{self, Output};
use crate::measure::{float_library, is_z88dk, quoted, shell};

/// Optimised, strict C89 with every warning on, as the codegen tests build it.
const FLAGS: [&str; 6] = [
    "-std=c89",
    "-pedantic",
    "-Wall",
    "-Wextra",
    "-Wdeclaration-after-statement",
    "-O2",
];

/// Makes every warning an error for the C the compiler writes, standard adapters
/// included. The project's own native C gets the same warnings without it, so a
/// warning there is shown but doesn't stop the build.
const WARNINGS_AS_ERRORS: &str = "-Werror";

/// Runs the program and returns its exit code. Arguments after `--` go to the program.
pub fn run(arguments: &[String]) -> Result<i32, String> {
    let (ours, theirs) = match arguments.iter().position(|a| a == "--") {
        Some(split) => (&arguments[..split], &arguments[split + 1..]),
        None => (arguments, &[][..]),
    };

    let (path, target) = compile::parse_arguments(ours)?;
    let output = compile::write_c(&path, target)?;

    // The target's `cc` picks the compiler; without one, `CC` does, as it
    // does for make, and `cc` is the usual name for it.
    let compiler = (output.cc.clone())
        .or_else(|| env::var("CC").ok())
        .unwrap_or_else(|| "cc".to_string());

    build_objects(&compiler, &output, &output.sources, true)?;

    if !output.native.is_empty() {
        build_objects(&compiler, &output, &output.native, false)?;
    }

    let file_name = format!("{}{}", output.name, env::consts::EXE_SUFFIX);
    let sources = output.sources.iter().chain(&output.native);
    let mut link: Vec<String> = sources.map(|source| quoted(&object(source))).collect();
    link.push("-o".to_string());
    link.push(quoted(&file_name));

    // A standard adapter's C can need a library, as `CurlHttp` needs libcurl.
    for name in &output.sources {
        link.extend(
            croft_std::links_for(name)
                .iter()
                .map(|library| library.to_string()),
        );
    }

    if let Some(library) = float_library(&compiler, output.uses_float) {
        link.push(library.to_string());
    }

    run_compiler(&compiler, &output, &link)?;

    let program = output.folder.join(&file_name);
    let ran = Command::new(&program)
        .args(theirs)
        .status()
        .map_err(|error| format!("cannot run `{}`: {error}", program.display()))?;

    // A program ended by a signal has no exit code; report it as a failure.
    Ok(ran.code().unwrap_or(1))
}

/// Compiles C files in the output folder to object files beside them, with
/// every warning an error when `strict`.
fn build_objects(
    compiler: &str,
    output: &Output,
    sources: &[String],
    strict: bool,
) -> Result<(), String> {
    let mut build: Vec<String> = Vec::new();

    // z88dk's `zcc` takes options of its own, not GCC's.
    if !is_z88dk(compiler) {
        build.extend(FLAGS.iter().map(|flag| flag.to_string()));

        if strict {
            build.push(WARNINGS_AS_ERRORS.to_string());
        }
    }

    build.push("-c".to_string());
    build.extend(sources.iter().map(|source| quoted(source)));

    run_compiler(compiler, output, &build)
}

/// Runs one step of the build, the compiler then `arguments`, through the
/// shell so a target's `cc` can hold options of its own. Fails when the
/// compiler does.
fn run_compiler(compiler: &str, output: &Output, arguments: &[String]) -> Result<(), String> {
    let built = shell(&format!("{compiler} {}", arguments.join(" ")))
        .current_dir(&output.folder)
        .status()
        .map_err(|error| format!("cannot run the C compiler `{compiler}`: {error}"))?;

    if !built.success() {
        return Err(format!(
            "the C compiler `{compiler}` could not build the C in {}",
            output.folder.display()
        ));
    }

    Ok(())
}

/// The object file the compiler writes for a C file: `program.c` gives `program.o`.
fn object(source: &str) -> String {
    Path::new(source)
        .with_extension("o")
        .to_string_lossy()
        .into_owned()
}
