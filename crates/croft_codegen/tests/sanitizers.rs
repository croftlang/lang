//! Builds the C of every program under `tests/programs`, and of the
//! Logistics fixture, with AddressSanitizer and UndefinedBehaviorSanitizer,
//! once with checks on and once with `checks = false`, and runs each once
//! with no arguments and no input. Any report from a sanitizer fails the
//! test. The runtime's string, Bytes and number functions are also called
//! with random values, from fixed seeds so a failure repeats.
//!
//! The programs are skipped unless `CROFT_SANITIZE=1`, which also makes
//! every other codegen test build its C with the sanitizers, so the
//! programs `run.rs` gives arguments and input to run with those too:
//!
//! ```sh
//! CROFT_SANITIZE=1 cargo test -p croft_codegen
//! ```

// Shared with run.rs; this file uses only part of it.
#[allow(dead_code)]
mod support;

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use support::{check_program, compile, has_c_compiler, sanitizing};

/// How long one program may run before it counts as stuck.
const RUN_LIMIT: Duration = Duration::from_secs(60);

/// What a sanitizer writes on the error output when it finds something.
const REPORTS: [&str; 4] = [
    "AddressSanitizer",
    "UndefinedBehaviorSanitizer",
    "LeakSanitizer",
    "runtime error:",
];

/// The seeds the runtime is called with, and how many cases each tries.
const FUZZ_SEEDS: [u32; 4] = [1, 2, 3, 20_261_209];
const FUZZ_CASES: u32 = 25_000;

/// The line in `croft.h` that turns checks on, and what a target with
/// `checks = false` has in its place.
const CHECKS_ON: &str = "#ifndef CROFT_CHECKS\n#define CROFT_CHECKS\n#endif";
const CHECKS_OFF: &str = "/* Off: the target sets `checks = false`. */";

/// The line in `croft.h` that keeps lengths in 16 bits, and what a target
/// whose `max_length` is past 65535 has in its place.
const SHORT_LENGTHS: &str = "typedef croft_u16 croft_length;";
const LONG_LENGTHS: &str = "typedef croft_int croft_length;";

/// Every program folder under `tests/programs`, and the Logistics fixture.
fn programs() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));

    let mut found: Vec<PathBuf> = fs::read_dir(root.join("tests/programs"))
        .expect("the test programs")
        .map(|entry| entry.expect("a folder entry").path())
        .filter(|path| path.join("croft.toml").exists())
        .collect();

    found.sort();
    found.push(root.join("../../tests/fixtures/logistics"));

    found
}

/// The sanitizer report in a run's error output, if there's one.
fn report(stderr: &str) -> Option<&str> {
    REPORTS
        .iter()
        .any(|report| stderr.contains(report))
        .then_some(stderr)
}

/// Runs a built program in its folder with no input, keeping what it
/// prints in files there, and gives back its error output. Stops it once
/// it runs past `RUN_LIMIT`.
fn run_once(folder: &Path, program: &str, arguments: &[&str]) -> Result<String, String> {
    let stdout = File::create(folder.join("stdout")).unwrap();
    let stderr = File::create(folder.join("stderr")).unwrap();

    let mut command = Command::new(folder.join(program));
    command
        .args(arguments)
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr);

    if std::env::var_os("ASAN_OPTIONS").is_none() {
        command.env("ASAN_OPTIONS", "detect_leaks=0");
    }

    let mut child = command.spawn().expect("the program starts");
    let started = Instant::now();

    while child.try_wait().expect("the program runs").is_none() {
        if started.elapsed() > RUN_LIMIT {
            child.kill().ok();
            child.wait().ok();

            return Err(format!("still running after {} s", RUN_LIMIT.as_secs()));
        }

        std::thread::sleep(Duration::from_millis(20));
    }

    Ok(fs::read_to_string(folder.join("stderr")).unwrap_or_default())
}

/// Builds the program in `source` for its `test` target, or its first one,
/// with checks on or off, and runs it once. Gives back what went wrong:
/// a build that fails, a run that doesn't finish, or a sanitizer report.
fn build_and_run(source: &Path, checks: bool) -> Result<(), String> {
    let mut program = check_program(source);
    let math = program.uses_math();
    let manifest = program.manifest.as_mut().expect("a croft.toml");

    let index = (manifest.targets.iter())
        .position(|target| target.name.name == "test")
        .unwrap_or(0);
    let target = &mut manifest.targets[index];

    target.checks = checks;

    let name = target.name.name.clone();
    let natives = target.native.clone();

    let folder = source.file_name().unwrap().to_string_lossy();
    let mode = if checks { "checked" } else { "unchecked" };
    let output = std::env::temp_dir().join(format!(
        "croft_sanitize_{folder}_{mode}_{}",
        std::process::id()
    ));

    fs::create_dir_all(&output).unwrap();

    let files = croft_codegen::generate(&program, &name).map_err(|error| format!("{error:?}"))?;

    for file in files {
        fs::write(output.join(&file.name), file.contents).unwrap();
    }

    for native in natives {
        let path = source.join(&native.name);
        fs::copy(&path, output.join(path.file_name().unwrap())).unwrap();
    }

    let mut arguments: Vec<String> = fs::read_dir(&output)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|file| file.ends_with(".c"))
        .collect();

    arguments.sort();

    let curl = arguments.iter().any(|file| file == "croft_http.c");

    arguments.extend(["-I.", "-o", "program"].map(String::from));

    if curl {
        arguments.push("-lcurl".to_string());
    }

    // Linux keeps `sqrt` in libm, which only `-lm` links.
    if math {
        arguments.push("-lm".to_string());
    }

    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let built = compile(&output, &arguments);

    if !built.status.success() {
        let stderr = String::from_utf8_lossy(&built.stderr);

        if stderr.contains("curl/curl.h") {
            eprintln!("skipping {folder}: libcurl's headers aren't installed");
            fs::remove_dir_all(&output).ok();

            return Ok(());
        }

        return Err(format!("didn't build:\n{stderr}"));
    }

    let stderr = run_once(&output, "program", &[])?;

    if let Some(report) = report(&stderr) {
        return Err(report.to_string());
    }

    fs::remove_dir_all(&output).ok();

    Ok(())
}

/// Builds and runs every program with checks on or off, a few at a time,
/// and fails naming each program a sanitizer reported on.
fn sanitize_every_program(checks: bool) {
    if !sanitizing() {
        eprintln!("skipping: set CROFT_SANITIZE=1 to build with the sanitizers");
        return;
    }

    if !has_c_compiler() {
        eprintln!("skipping: no C compiler named `cc`");
        return;
    }

    let programs = programs();
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(2, |count| count.get().min(4));

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);

                let Some(source) = programs.get(index) else {
                    break;
                };

                if let Err(problem) = build_and_run(source, checks) {
                    let name = source.file_name().unwrap().to_string_lossy();
                    failures.lock().unwrap().push(format!("{name}: {problem}"));
                }
            });
        }
    });

    let failures = failures.into_inner().unwrap();

    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn sanitizes_every_program_with_checks_on() {
    sanitize_every_program(true);
}

#[test]
fn sanitizes_every_program_with_checks_off() {
    sanitize_every_program(false);
}

/// Builds `tests/harness/runtime_fuzz.c` over the runtime's C, with checks
/// on or off and lengths of 16 or 32 bits, and runs it from each of
/// `FUZZ_SEEDS`. The harness fails when a function writes a length past its
/// room, a part isn't inside its text, or arithmetic stops when it
/// shouldn't; with the sanitizers, reading or writing past a value also
/// fails it.
fn fuzz_the_runtime(checks: bool, long_lengths: bool) {
    if !has_c_compiler() {
        return;
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mode = if checks { "checked" } else { "unchecked" };
    let width = if long_lengths { 32 } else { 16 };
    let output = std::env::temp_dir().join(format!(
        "croft_runtime_fuzz_{mode}_{width}_{}",
        std::process::id()
    ));

    fs::create_dir_all(&output).unwrap();

    for entry in fs::read_dir(root.join("src/runtime")).unwrap() {
        let path = entry.unwrap().path();
        fs::copy(&path, output.join(path.file_name().unwrap())).unwrap();
    }

    let mut header = fs::read_to_string(output.join("croft.h")).unwrap();

    if !checks {
        assert!(header.contains(CHECKS_ON), "croft.h turns checks on");
        header = header.replace(CHECKS_ON, CHECKS_OFF);
    }

    if long_lengths {
        assert!(header.contains(SHORT_LENGTHS), "croft.h has 16-bit lengths");
        header = header.replace(SHORT_LENGTHS, LONG_LENGTHS);
    }

    fs::write(output.join("croft.h"), header).unwrap();

    fs::copy(
        root.join("tests/harness/runtime_fuzz.c"),
        output.join("runtime_fuzz.c"),
    )
    .unwrap();

    // arithmetic.c takes square roots, which Linux keeps in libm.
    let built = compile(&output, &["-I.", "runtime_fuzz.c", "-o", "fuzz", "-lm"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    for seed in FUZZ_SEEDS {
        let seed = seed.to_string();
        let cases = FUZZ_CASES.to_string();
        let stderr = run_once(&output, "fuzz", &[&seed, &cases]).unwrap();
        let stdout = fs::read_to_string(output.join("stdout")).unwrap();

        assert!(report(&stderr).is_none(), "seed {seed}:\n{stderr}");
        assert!(
            stdout.ends_with(&format!("{cases} cases, 0 failed\n")),
            "seed {seed}:\n{stdout}"
        );
    }

    fs::remove_dir_all(output).ok();
}

#[test]
fn fuzzes_the_runtime_with_checks_on() {
    fuzz_the_runtime(true, false);
}

#[test]
fn fuzzes_the_runtime_with_checks_off() {
    fuzz_the_runtime(false, false);
}

/// As a target whose `max_length` is past 65535 builds it, with 32-bit
/// lengths.
#[test]
fn fuzzes_the_runtime_with_32_bit_lengths_and_checks_on() {
    fuzz_the_runtime(true, true);
}

#[test]
fn fuzzes_the_runtime_with_32_bit_lengths_and_checks_off() {
    fuzz_the_runtime(false, true);
}
