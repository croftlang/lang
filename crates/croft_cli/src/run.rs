//! `croft run`: compiles a project for one target, builds the C with the
//! target's `cc` from `croft.toml` or else the system's C compiler, and runs
//! the program.

use std::env;
use std::path::Path;
use std::process::{Command, ExitStatus};

use crate::compile::{self, Output};
use crate::libraries::{self, Libraries};
use crate::measure::{is_z88dk, math_library, quoted, shell};
use crate::optimise::optimise_options;

/// Strict C89 with every warning on, as the codegen tests build it. The
/// option that optimises it comes from the target's `optimise`.
const FLAGS: [&str; 5] = [
    "-std=c89",
    "-pedantic",
    "-Wall",
    "-Wextra",
    "-Wdeclaration-after-statement",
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
    output.keeps_rules()?;

    // The target's `cc` picks the compiler; without one, `CC` does, as it
    // does for make, and `cc` is the usual name for it.
    let compiler = (output.cc.clone())
        .or_else(|| env::var("CC").ok())
        .unwrap_or_else(|| "cc".to_string());

    let libraries = libraries::find(&output, &compiler)?;

    build_objects(&compiler, &output, &libraries, &output.sources, true)?;

    if !output.native.is_empty() {
        build_objects(&compiler, &output, &libraries, &output.native, false)?;
    }

    if !output.assembly.is_empty() {
        assemble(&compiler, &output)?;
    }

    let file_name = format!("{}{}", output.name, env::consts::EXE_SUFFIX);
    let sources = (output.sources.iter())
        .chain(&output.native)
        .chain(&output.assembly);
    let mut link: Vec<String> = sources.map(|source| quoted(&object(source))).collect();
    link.push("-o".to_string());
    link.push(quoted(&file_name));

    // Libraries go after the object files, since a linker only takes from a
    // library what the files before it still need.
    link.extend(libraries.link.iter().cloned());

    if let Some(library) = math_library(&compiler, output.uses_float, output.uses_math) {
        link.push(library.to_string());
    }

    run_compiler(&compiler, &output, &link)
        .map_err(|error| error + &libraries.note(&output.target))?;

    let program = output.folder.join(&file_name);
    let ran = Command::new(&program)
        .args(theirs)
        .status()
        .map_err(|error| format!("can't run `{}`: {error}", program.display()))?;

    Ok(exit_code(ran))
}

/// The exit code `croft run` passes on for the program's `status`. A program
/// stopped by a signal has no exit code of its own, so this says which signal
/// it was and gives 128 plus its number, as shells do.
#[cfg(unix)]
fn exit_code(status: ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;

    if let Some(code) = status.code() {
        return code;
    }

    let Some(signal) = status.signal() else {
        return 1;
    };

    match signal_name(signal) {
        Some(name) => eprintln!("error: the program stopped with signal {signal} ({name})"),
        None => eprintln!("error: the program stopped with signal {signal}"),
    }

    128 + signal
}

/// The exit code `croft run` passes on for the program's `status`. Windows
/// has no signals, so a missing code only means the program failed.
#[cfg(not(unix))]
fn exit_code(status: ExitStatus) -> i32 {
    status.code().unwrap_or(1)
}

/// The name of a signal whose number is the same on Linux and macOS, so a
/// number with a different meaning on each isn't named wrongly.
#[cfg(unix)]
fn signal_name(signal: i32) -> Option<&'static str> {
    let name = match signal {
        1 => "SIGHUP",
        2 => "SIGINT",
        3 => "SIGQUIT",
        4 => "SIGILL",
        5 => "SIGTRAP",
        6 => "SIGABRT",
        8 => "SIGFPE",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        14 => "SIGALRM",
        15 => "SIGTERM",
        _ => return None,
    };

    Some(name)
}

/// Compiles C files in the output folder to object files beside them, with
/// every warning an error when `strict`. The libraries' options let the C
/// find their headers.
fn build_objects(
    compiler: &str,
    output: &Output,
    libraries: &Libraries,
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

    let optimise = optimise_options(compiler, output.optimise);
    build.extend(optimise.iter().map(|option| option.to_string()));

    build.extend(libraries.compile.iter().cloned());
    build.push("-c".to_string());
    build.extend(sources.iter().map(|source| quoted(source)));

    run_compiler(compiler, output, &build).map_err(|error| error + &libraries.note(&output.target))
}

/// Assembles the assembly files in the output folder to object files
/// beside them, with the target's `cc`, which hands each to its machine's
/// assembler. None of C's options go with them, as they mean nothing to an
/// assembler.
fn assemble(compiler: &str, output: &Output) -> Result<(), String> {
    let mut build = vec!["-c".to_string()];
    build.extend(output.assembly.iter().map(|file| quoted(file)));

    run_compiler(compiler, output, &build)
}

/// Runs one step of the build, the compiler then `arguments`, through the
/// shell so a target's `cc` can hold options of its own. Fails when the
/// compiler does.
fn run_compiler(compiler: &str, output: &Output, arguments: &[String]) -> Result<(), String> {
    let built = shell(&format!("{compiler} {}", arguments.join(" ")))
        .current_dir(&output.folder)
        .status()
        .map_err(|error| format!("can't run the C compiler `{compiler}`: {error}"))?;

    if !built.success() {
        return Err(format!(
            "the C compiler `{compiler}` couldn't build the C in {}",
            output.folder.display()
        ));
    }

    Ok(())
}

/// The object file the compiler writes for a C or assembly file:
/// `program.c` gives `program.o`, and `beep.s` gives `beep.o`.
fn object(source: &str) -> String {
    Path::new(source)
        .with_extension("o")
        .to_string_lossy()
        .into_owned()
}
