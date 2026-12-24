//! The generated C built for a Z80, whose C `int` has only 16 bits, so a
//! `croft_int` is a `long`: z88dk's zsdcc compiler, from its Docker image,
//! builds each program for its test machine, and the `z88dk-ticks`
//! simulator runs it. Every answer must be the one the desktop build gives.
//!
//! Opt in by pulling the image, `docker pull z88dk/z88dk`; the tests are
//! skipped where docker or the image is missing. zsdcc is slow, so building
//! every program takes some minutes. z88dk's other compiler, sccz80, can't
//! return a struct, which the runtime does, so it can't build Croft's C.
//!
//! By hand, in a folder of C from `croft compile . --target test` with
//! `DRIVER` below saved as `driver.c`:
//!
//! ```sh
//! docker run --rm -i -v "$PWD":/src -w /src z88dk/z88dk sh -c \
//!   'zcc +test -compiler=sdcc -Dmain=croft_program_main -o program.bin \
//!    croft_runtime.c program.c driver.c && z88dk-ticks program.bin'
//! ```
//!
//! The simulator passes no arguments, so the driver reads them as one line
//! from the input, `echo "add 2147483647 1" | z88dk-ticks program.bin`, and
//! the program's `main` is renamed so the driver can call it. A program
//! with a `Float` links z88dk's floating point library too, with `-lm` last.

// Shared with run.rs; this file uses only part of it.
#[allow(dead_code)]
mod support;

// Shared with cc65.rs; this file uses only part of it.
#[allow(dead_code)]
mod cases;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use cases::{
    ARITHMETIC, BYTE_INDEX_ENDS, BYTE_ITEMS, CONSTRAINT_VIEWS, INFERRED_RESULTS, KEPT_RANGES,
    LAMBDA_RANGES, LET_SIZES, LONG_ARGUMENTS, LONG_RESULTS, NARROW_ADAPTER_PARAMETERS,
    NARROW_CHECKS, NARROW_PARAMETERS, NARROW_RESULTS, PROGRAMS, PROVEN_RANGES, REPEAT_COUNTS,
    RESULT_RANGES, WHOLE_TEXT,
};
use support::{check_program, check_program_for, compile, generate, has_c_compiler};

/// Writes the C for one program and target into a fresh folder, as a z88dk
/// target has it: its `max_length` is 65535, so its lengths have 16 bits.
fn generate_for_z80(folder: &Path, target: &str, name: &str) -> std::path::PathBuf {
    let mut program = check_program_for(folder, target);

    for config in &mut program.manifest.as_mut().expect("a croft.toml").targets {
        config.max_length = 65535;
    }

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

/// The image z88dk publishes, with zcc and z88dk-ticks.
const IMAGE: &str = "z88dk/z88dk";

/// A `main` for the simulator, which passes no arguments: it reads them from
/// one line of input, split at spaces, and calls the program's own `main`.
const DRIVER: &str = r#"#undef main
#include <stdio.h>
#include <string.h>

int croft_program_main(int argc, char **argv);

int main(void)
{
    static char line[128];
    static char *words[8];
    int count = 1;
    char *word;
    words[0] = "program";
    if (fgets(line, sizeof line, stdin) != NULL) {
        for (word = strtok(line, " \r\n"); word != NULL && count < 8; word = strtok(NULL, " \r\n")) {
            words[count++] = word;
        }
    }
    return croft_program_main(count, words);
}
"#;

/// Builds the C in `folder` as `program.bin`, linking `LINKS`, and runs it
/// once for each line of `cases.txt`, keeping what the run printed in
/// `printed_N` and how it exited in `exited_N`, for the line numbered N from 1.
const BUILD_AND_RUN: &str = "zcc +test -compiler=sdcc -Dmain=croft_program_main \
     -o program.bin croft_runtime.c program.c driver.c $LINKS || exit 1
number=0
while IFS= read -r line; do
  number=$((number + 1))
  printf '%s\\n' \"$line\" | z88dk-ticks program.bin > printed_$number
  echo $? > exited_$number
done < cases.txt";

/// The library zsdcc calls for every sum and comparison of a `Float`,
/// which `croft run` and `croft size` link too when a program has one.
const FLOAT_LIBRARY: &str = "-lm";

/// Whether docker runs and already has the z88dk image.
fn has_z88dk() -> bool {
    Command::new("docker")
        .args(["image", "inspect", IMAGE])
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Builds the C in `folder` with zsdcc and runs it once for each of `cases`,
/// giving how each run exited and what it printed.
fn run_on_z88dk(folder: &Path, cases: &[&str]) -> Vec<(Option<i32>, String)> {
    run_on_z88dk_linking(folder, "", cases)
}

/// Builds the C in `folder` with zsdcc, linking `links`, and runs it once
/// for each of `cases`, giving how each run exited and what it printed.
fn run_on_z88dk_linking(folder: &Path, links: &str, cases: &[&str]) -> Vec<(Option<i32>, String)> {
    fs::write(folder.join("driver.c"), DRIVER).expect("the driver");
    fs::write(folder.join("cases.txt"), cases.join("\n") + "\n").expect("the cases");

    let mount = format!("{}:/src", folder.display());

    let built = Command::new("docker")
        .args(["run", "--rm", "-v", &mount, "-w", "/src"])
        .args(["-e", &format!("LINKS={links}"), IMAGE])
        .args(["sh", "-c", BUILD_AND_RUN])
        .output()
        .expect("docker runs");

    assert!(
        built.status.success(),
        "{}{}",
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );

    (1..=cases.len())
        .map(|number| {
            let exited = fs::read_to_string(folder.join(format!("exited_{number}")))
                .expect("how the run exited");
            let printed =
                fs::read(folder.join(format!("printed_{number}"))).expect("what the run printed");
            let printed = String::from_utf8_lossy(&printed);

            (
                exited.trim().parse().ok(),
                what_the_program_printed(&printed),
            )
        })
        .collect()
}

/// What the program printed in what the simulator prints: after the line
/// it echoes as it reads the input, and before the count of ticks it took.
fn what_the_program_printed(printed: &str) -> String {
    let (_, after_echo) = printed.split_once('\n').unwrap_or(("", printed));

    let before_ticks = match after_echo.rfind("Ticks:") {
        Some(at) => &after_echo[..at],
        None => after_echo,
    };

    before_ticks.trim().to_string()
}

/// Builds the C in `folder` with the system C compiler and runs it once for
/// each of `cases`, giving how each run exited and what it printed.
fn run_on_desktop(folder: &Path, cases: &[&str]) -> Vec<(Option<i32>, String)> {
    let built = compile(folder, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    cases
        .iter()
        .map(|case| {
            let ran = Command::new(folder.join("program"))
                .args(case.split(' '))
                .output()
                .expect("it runs");

            // z88dk-ticks prints the error output with the rest, so the
            // desktop's two are read together: failures come last.
            let printed = format!(
                "{}{}",
                String::from_utf8_lossy(&ran.stdout),
                String::from_utf8_lossy(&ran.stderr)
            );

            (ran.status.code(), printed.trim().to_string())
        })
        .collect()
}

/// Whole-number and decimal arithmetic gives the same answers and stops
/// with the same messages where `int` has 16 bits as on the desktop.
#[test]
fn works_out_whole_numbers_in_32_bits_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/arithmetic");

    let desktop = generate(&source, "test", "arithmetic_z88dk_desktop");
    let z80 = generate_for_z80(&source, "test", "arithmetic_z88dk");

    let expected = run_on_desktop(&desktop, &ARITHMETIC);
    let found = run_on_z88dk(&z80, &ARITHMETIC);

    for ((case, expected), found) in ARITHMETIC.iter().zip(expected).zip(found) {
        assert_eq!(found, expected, "{case}");
    }

    fs::remove_dir_all(desktop).ok();
    fs::remove_dir_all(z80).ok();
}

/// `round` and `floor` give the same whole numbers, and stop with the same
/// message past 32 bits, where `int` has 16 bits and a `Float` has 32 bits
/// as on the desktop. `round 2147483647 1` isn't among them: a 32-bit
/// `Float` can't hold 2147483647, so `to_float` gives 2147483520 there.
#[test]
fn rounds_floats_to_whole_numbers_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/float_conversions");
    let cases = [
        "round 5 2",
        "round 7 2",
        "round -3 2",
        "round -5 2",
        "floor -5 2",
        "floor 5 2",
        "floor -2147483648 1",
        "round_times 65536 32768",
        "floor_times -65536 32769",
        "round 1 0",
        "floor -1 0",
    ];

    let target = "edges";
    let desktop = generate(&source, target, &format!("float_{target}_z88dk_desktop"));
    let z80 = generate_for_z80(&source, target, &format!("float_{target}_z88dk"));

    let expected = run_on_desktop(&desktop, &cases);
    let found = run_on_z88dk_linking(&z80, FLOAT_LIBRARY, &cases);

    for ((case, expected), found) in cases.iter().zip(expected).zip(found) {
        assert_eq!(found, expected, "{case} for the {target} target");
    }

    fs::remove_dir_all(desktop).ok();
    fs::remove_dir_all(z80).ok();
}

/// Reading `Bytes` at either end of `Int` gives nothing where `int` has 16
/// bits, as it does on the desktop.
#[test]
fn reads_nothing_at_the_ends_of_int_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/byte_index_ends");
    let desktop = generate(&source, "test", "byte_index_ends_z88dk_desktop");
    let z80 = generate_for_z80(&source, "test", "byte_index_ends_z88dk");
    let expected = run_on_desktop(&desktop, &BYTE_INDEX_ENDS);
    let found = run_on_z88dk(&z80, &BYTE_INDEX_ENDS);

    assert_eq!(found, expected);
    assert!(found.iter().all(|(code, _)| *code == Some(0)), "{found:?}");
    fs::remove_dir_all(desktop).ok();
    fs::remove_dir_all(z80).ok();
}

/// `repeat` and `pad_left` given a number at either end of `Int` give the
/// same text, or stop with the same message, where `int` has 16 bits as on
/// the desktop.
#[test]
fn repeats_and_pads_text_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/repeat_counts");
    let cases = REPEAT_COUNTS;

    let target = "test";
    let desktop = generate(&source, target, &format!("repeat_counts_{target}_desktop"));
    let z80 = generate_for_z80(&source, target, &format!("repeat_counts_{target}_z88dk"));

    let expected = run_on_desktop(&desktop, &cases);
    let found = run_on_z88dk(&z80, &cases);

    for ((case, expected), found) in cases.iter().zip(expected).zip(found) {
        assert_eq!(found, expected, "{case} for the {target} target");
    }

    fs::remove_dir_all(desktop).ok();
    fs::remove_dir_all(z80).ok();
}

/// Which share of `PROGRAMS` this run builds, and how many shares there
/// are, from `CROFT_Z88DK_SHARD`, such as `2/3` for the second of three.
/// Without it, one run builds them all.
fn shard() -> (usize, usize) {
    let Ok(setting) = std::env::var("CROFT_Z88DK_SHARD") else {
        return (0, 1);
    };

    let parsed = setting.split_once('/').and_then(|(shard, shards)| {
        let shard: usize = shard.trim().parse().ok()?;
        let shards: usize = shards.trim().parse().ok()?;

        (1..=shards).contains(&shard).then_some((shard - 1, shards))
    });

    parsed.unwrap_or_else(|| {
        panic!("CROFT_Z88DK_SHARD is `{setting}`, but it needs a share and a count, such as `2/3`")
    })
}

/// Each program's checks pass where `int` has 16 bits, as they do on the
/// desktop.
#[test]
fn runs_programs_where_int_has_16_bits() {
    if !has_z88dk() {
        eprintln!("skipping: no docker with the {IMAGE} image");
        return;
    }

    let programs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs");

    // zsdcc takes minutes over some programs, so they're built a few at a
    // time; `CROFT_Z88DK_JOBS` sets how many, such as 1 on a busy machine.
    let jobs = std::env::var("CROFT_Z88DK_JOBS")
        .ok()
        .and_then(|jobs| jobs.parse().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(2, |n| n.get()))
        .max(1);

    let (shard, shards) = shard();

    // CI splits the programs between machines, each taking every `shards`th
    // one from its own place, so each gets its share of the slow ones.
    let programs_here: Vec<&str> = (PROGRAMS.iter().copied())
        .enumerate()
        .filter(|(at, _)| at % shards == shard)
        .map(|(_, name)| name)
        .collect();

    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());

    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                while let Some(name) = programs_here.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let folder = programs.join(name);
                    let output = generate_for_z80(&folder, "test", &format!("{name}_z88dk"));

                    let links = if check_program(&folder).uses_float() {
                        FLOAT_LIBRARY
                    } else {
                        ""
                    };
                    let ran = run_on_z88dk_linking(&output, links, &[""]);

                    if ran[0].0 != Some(0) {
                        let failed = format!("{name}: a check failed: {}", ran[0].1);
                        failures.lock().expect("the failures").push(failed);
                    }

                    fs::remove_dir_all(output).ok();
                }
            });
        }
    });

    let failures = failures.into_inner().expect("the failures");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// `debug` writes the same values, laid out the same way, where `int` has
/// 16 bits as on the desktop, and `debug_stop` stops the program there too.
#[test]
fn writes_out_values_with_debug_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/debug");
    let desktop = generate(&source, "test", "debug_z88dk_desktop");
    let z80 = generate_for_z80(&source, "test", "debug_z88dk");

    let expected = run_on_desktop(&desktop, &[""]);
    let found = run_on_z88dk(&z80, &[""]);

    assert_eq!(found, expected);
    fs::remove_dir_all(desktop).ok();
    fs::remove_dir_all(z80).ok();
}

/// zsdcc reads `\?` and octal escapes as the desktop does, so text with
/// trigraphs and UTF-8 prints the same bytes where `int` has 16 bits, and
/// a string's bytes break the same `Length`.
#[test]
fn prints_text_as_written_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/escaped_text");
    let desktop = generate(&source, "test", "escaped_text_z88dk_desktop");
    let z80 = generate_for_z80(&source, "test", "escaped_text_z88dk");

    let expected = run_on_desktop(&desktop, &["x"]);
    let found = run_on_z88dk(&z80, &["x"]);

    assert_eq!(found, expected);
    assert_eq!(found[0].0, Some(1));
    fs::remove_dir_all(desktop).ok();
    fs::remove_dir_all(z80).ok();
}

/// A byte past 255 stops the program where `int` has 16 bits, as on the
/// desktop.
#[test]
fn stops_at_a_byte_past_255_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/byte_items");

    let target = "test";
    let desktop = generate(&source, target, &format!("byte_items_{target}_desktop"));
    let z80 = generate_for_z80(&source, target, &format!("byte_items_{target}_z88dk"));

    let expected = run_on_desktop(&desktop, &BYTE_ITEMS);
    let found = run_on_z88dk(&z80, &BYTE_ITEMS);

    for ((case, expected), found) in BYTE_ITEMS.iter().zip(expected).zip(found) {
        assert_eq!(found, expected, "{case} for the {target} target");
    }

    fs::remove_dir_all(desktop).ok();
    fs::remove_dir_all(z80).ok();
}

/// A string or `Bytes` longer than its parameter stops the program where
/// `int` has 16 bits, as on the desktop.
#[test]
fn fits_long_values_to_their_parameters_where_int_has_16_bits() {
    runs_cases_as_on_the_desktop("long_arguments", &LONG_ARGUMENTS);
}

/// A constraint reads a string or `Bytes` longer than its parameter's size
/// where it is, where `int` has 16 bits, as on the desktop.
#[test]
fn checks_long_values_against_constraints_where_int_has_16_bits() {
    runs_cases_as_on_the_desktop("constraint_views", &CONSTRAINT_VIEWS);
}

/// A string or `Bytes` longer than its result stops the program naming
/// what gave it back, where `int` has 16 bits, as on the desktop.
#[test]
fn fits_long_values_to_their_results_where_int_has_16_bits() {
    runs_cases_as_on_the_desktop("long_results", &LONG_RESULTS);
}

/// A `let` that `set` changes holds every value its `Length` allows where
/// `int` has 16 bits, as on the desktop.
#[test]
fn keeps_a_set_let_in_the_size_its_length_gives_where_int_has_16_bits() {
    runs_cases_as_on_the_desktop("let_sizes", &LET_SIZES);
}

/// A call's result keeps to its function's result `Range`, and arithmetic
/// on it gives the same answers where `int` has 16 bits as on the desktop.
#[test]
fn keeps_a_result_in_its_range_where_int_has_16_bits() {
    runs_cases_as_on_the_desktop("result_ranges", &RESULT_RANGES);
}

/// A result with no `Range` keeps to the numbers its body gives back, and
/// gives the same answers and stops with the same messages where `int` has
/// 16 bits as on the desktop.
#[test]
fn knows_the_numbers_a_result_can_be_where_int_has_16_bits() {
    runs_cases_as_on_the_desktop("inferred_results", &INFERRED_RESULTS);
}

/// A function and a port operation leave out the `Range`s every call keeps,
/// and give the same answers and stop with the same messages where `int`
/// has 16 bits as on the desktop.
#[test]
fn leaves_out_ranges_every_call_keeps_where_int_has_16_bits() {
    runs_cases_as_on_the_desktop("kept_ranges", &KEPT_RANGES);
}

/// A `let` checked as an `int` when its number fits one gives the same
/// answers and stops with the same messages where `int` has 16 bits as on
/// the desktop.
#[test]
fn checks_lets_in_an_int_where_int_has_16_bits() {
    runs_cases_as_on_the_desktop("narrow_checks", &NARROW_CHECKS);
}

/// A result checked as an `int` when its numbers fit one gives the same
/// answers and stops with the same messages where `int` has 16 bits as on
/// the desktop.
#[test]
fn checks_results_in_an_int_where_int_has_16_bits() {
    runs_cases_as_on_the_desktop("narrow_results", &NARROW_RESULTS);
}

/// A function leaves out the `Range` checks its calls proved, and gives
/// the same answers and stops with the same messages where `int` has 16
/// bits as on the desktop.
#[test]
fn leaves_out_proven_range_checks_where_int_has_16_bits() {
    runs_cases_as_on_the_desktop("proven_ranges", &PROVEN_RANGES);
}

/// A parameter checked as it was given and then worked with in a narrower
/// type gives the same answers, and stops with the same messages, where
/// `int` has 16 bits as on the desktop.
#[test]
fn works_with_narrow_parameters_where_int_has_16_bits() {
    runs_cases_as_on_the_desktop("narrow_parameters", &NARROW_PARAMETERS);
}

/// An adapter operation taking its numbers in narrower types gives the same
/// answers, and stops with the same messages, where `int` has 16 bits as on
/// the desktop.
#[test]
fn gives_adapter_operations_narrow_numbers_where_int_has_16_bits() {
    runs_cases_as_on_the_desktop("narrow_adapter_parameters", &NARROW_ADAPTER_PARAMETERS);
}

/// A lambda given as a value of a named signature checks the signature's
/// constraints, and gives the same answers and stops with the same
/// messages where `int` has 16 bits as on the desktop.
#[test]
fn checks_a_lambdas_signature_constraints_where_int_has_16_bits() {
    runs_cases_as_on_the_desktop("lambda_ranges", &LAMBDA_RANGES);
}

/// A whole number whose `Range` fits 16 bits is turned into text in an
/// `unsigned int`, and any other in 32 bits, giving the same text where
/// `int` has 16 bits as on the desktop, both as the `test` target builds
/// strings and as the `fast` target, built for speed, does.
#[test]
fn turns_whole_numbers_into_text_where_int_has_16_bits() {
    runs_cases_as_on_the_desktop("whole_text", &WHOLE_TEXT);
    runs_target_cases_as_on_the_desktop("whole_text", "fast", &WHOLE_TEXT);
}

/// Runs each case of the program `name`, with its `test` target, on z88dk
/// and on the desktop, and expects the same from both.
fn runs_cases_as_on_the_desktop(name: &str, cases: &[&str]) {
    runs_target_cases_as_on_the_desktop(name, "test", cases);
}

/// Runs each case of the program `name`, with `target`, on z88dk and on the
/// desktop, and expects the same from both.
fn runs_target_cases_as_on_the_desktop(name: &str, target: &str, cases: &[&str]) {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/programs")
        .join(name);

    let desktop = generate(&source, target, &format!("{name}_{target}_desktop"));
    let z80 = generate_for_z80(&source, target, &format!("{name}_{target}_z88dk"));

    let expected = run_on_desktop(&desktop, cases);
    let found = run_on_z88dk(&z80, cases);

    for ((case, expected), found) in cases.iter().zip(expected).zip(found) {
        assert_eq!(found, expected, "{case} for the {target} target");
    }

    fs::remove_dir_all(desktop).ok();
    fs::remove_dir_all(z80).ok();
}

/// Large maps and sets find keys through their hash index where `int` has
/// 16 bits and `long` 32, and a full one stops with the same message as on
/// the desktop.
#[test]
fn finds_keys_through_a_hash_index_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/hashed_collections");
    let checks = generate_for_z80(&source, "test", "hashed_collections_z88dk");
    let ran = run_on_z88dk(&checks, &[""]);

    assert_eq!(ran[0].0, Some(0), "a check failed: {}", ran[0].1);

    let desktop = generate(&source, "full", "hashed_full_z88dk_desktop");
    let z80 = generate_for_z80(&source, "full", "hashed_full_z88dk");

    assert_eq!(run_on_z88dk(&z80, &[""]), run_on_desktop(&desktop, &[""]));

    for output in [checks, desktop, z80] {
        fs::remove_dir_all(output).ok();
    }
}

/// The bytes the program wrote in what the simulator prints: after the line
/// it echoes as it reads the input, and before the new line and count of
/// ticks it ends with.
fn bytes_the_program_wrote(printed: &[u8]) -> &[u8] {
    let after_echo = match printed.iter().position(|&byte| byte == b'\n') {
        Some(at) => &printed[at + 1..],
        None => printed,
    };

    let ticks = after_echo.windows(6).rposition(|part| part == b"Ticks:");

    let before_ticks = match ticks {
        Some(at) => &after_echo[..at],
        None => after_echo,
    };

    before_ticks.strip_suffix(b"\n").unwrap_or(before_ticks)
}

/// `Console.write` and `Console.write_bytes` write a character at a time
/// where `int` has 16 bits, in order with `Console.print`, so the bytes
/// match the desktop's, 0 and 255 included. z88dk's test machine starts a
/// new line for a byte 13, as it does for 10, so that one shows as 10.
#[test]
fn writes_text_and_bytes_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/console_output");
    let desktop = generate(&source, "test", "console_output_z88dk_desktop");
    let z80 = generate_for_z80(&source, "test", "console_output_z88dk");

    let built = compile(&desktop, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = Command::new(desktop.join("program"))
        .args(["one", "two"])
        .output()
        .expect("it runs");

    let expected: Vec<u8> = (ran.stdout.iter())
        .map(|&byte| if byte == b'\r' { b'\n' } else { byte })
        .collect();

    let found = run_on_z88dk(&z80, &["one two"]);
    let printed = fs::read(z80.join("printed_1")).expect("what the run printed");

    assert_eq!(found[0].0, Some(0), "{}", found[0].1);
    assert_eq!(bytes_the_program_wrote(&printed), expected.as_slice());
    assert!(expected.contains(&0) && expected.contains(&255));

    fs::remove_dir_all(desktop).ok();
    fs::remove_dir_all(z80).ok();
}

/// std.files's `StdioFiles` builds and runs where `int` has 16 bits: z88dk's
/// `FOPEN_MAX` isn't a number C can size a table with, so the adapter keeps
/// its own count there. Open files read in parts and fail as on the desktop,
/// `NoRoom` included once every place is taken.
#[test]
fn reads_open_files_in_parts_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/open_files");
    let z80 = generate_for_z80(&source, "test", "open_files_z88dk");

    fs::write(z80.join("hello.txt"), "hello world").expect("a file");
    fs::write(z80.join("empty.txt"), "").expect("a file");

    let cases = [
        "parts hello.txt",
        "parts empty.txt",
        "parts missing.txt",
        "closed hello.txt",
        "reused hello.txt",
        "full hello.txt",
    ];

    // The adapter's C goes in with what zcc links.
    let found = run_on_z88dk_linking(&z80, "croft_files.c", &cases);

    let expected = [
        (Some(0), "hell\no wo\nrld\n2"),
        (Some(0), "2"),
        (Some(1), "std.files.NotFound"),
        (Some(1), "std.files.Unreadable"),
        (Some(1), "hell\nstd.files.Unreadable"),
        (Some(1), "std.files.NoRoom"),
    ];

    for ((case, (code, printed)), found) in cases.iter().zip(expected).zip(found) {
        assert_eq!(found, (code, printed.to_string()), "{case}");
    }

    fs::remove_dir_all(z80).ok();
}

/// Natives given narrow numbers build and run where `int` has 16 bits,
/// where `croft_ranged_*` are narrow types: natives.c declares each with the
/// types program.h gives it, so a wrong one doesn't build, and each number
/// reaches the native whole.
#[test]
fn gives_natives_narrow_numbers_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/narrow_natives");
    let z80 = generate_for_z80(&source, "test", "narrow_natives_z88dk");

    fs::copy(source.join("natives.c"), z80.join("natives.c")).expect("the natives");
    fs::copy(source.join("natives.h"), z80.join("natives.h")).expect("the natives");

    let found = run_on_z88dk_linking(&z80, "natives.c", &[""]);

    assert_eq!(
        found,
        vec![(Some(0), "95570\n-8 300\n8 -8\n270004\n6".to_string())]
    );

    fs::remove_dir_all(z80).ok();
}

/// One natives.c builds for two targets where `int` has 16 bits, though a
/// `Range` reading a constant one of them sets makes `x` a byte on one and
/// 16 bits on the other, since it names the type program.h gives `x`.
#[test]
fn names_natives_types_on_each_target_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/native_target_ranges");

    for (target, printed) in [("test", "495\n913"), ("narrow", "431\n721")] {
        let z80 = generate_for_z80(&source, target, "native_target_ranges_z88dk");

        fs::copy(source.join("natives.c"), z80.join("natives.c")).expect("the natives");
        fs::copy(source.join("natives.h"), z80.join("natives.h")).expect("the natives");

        let found = run_on_z88dk_linking(&z80, "natives.c", &[""]);

        assert_eq!(found, vec![(Some(0), printed.to_string())], "{target}");

        fs::remove_dir_all(z80).ok();
    }
}

/// Natives given plain enums build and run where `int` has 16 bits, each
/// enum arriving as its variant's number.
#[test]
fn gives_natives_plain_enums_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/native_enums");
    let z80 = generate_for_z80(&source, "test", "native_enums_z88dk");

    fs::copy(source.join("natives.c"), z80.join("natives.c")).expect("the natives");
    fs::copy(source.join("natives.h"), z80.join("natives.h")).expect("the natives");

    let found = run_on_z88dk_linking(&z80, "natives.c", &[""]);

    assert_eq!(found, vec![(Some(0), "20\n33\ngreen".to_string())]);

    fs::remove_dir_all(z80).ok();
}

/// Plain C natives for each kind of value build and run where `int` has
/// 16 bits: numbers convert to the header's types, strings come as C
/// strings, and `Bytes` and records by pointer.
#[test]
fn calls_plain_c_for_each_kind_of_value_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/plain_natives");
    let z80 = generate_for_z80(&source, "test", "plain_natives_z88dk");

    fs::copy(source.join("natives.c"), z80.join("natives.c")).expect("the natives");
    fs::copy(source.join("natives.h"), z80.join("natives.h")).expect("the natives");

    let found = run_on_z88dk_linking(&z80, "natives.c", &[""]);

    assert_eq!(
        found,
        vec![(
            Some(0),
            "ready\n7000\ngreen\n31\n22\nSam\nScie\n[]\n294\n5 15\nempty\n48 6".to_string()
        )]
    );

    fs::remove_dir_all(z80).ok();
}

/// The module named like its natives builds and runs where `int` has 16
/// bits, with Croft's own C names renamed clear of the natives' and of
/// what screen.h declares.
#[test]
fn keeps_croft_names_clear_of_the_natives_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/native_names");
    let z80 = generate_for_z80(&source, "test", "native_names_z88dk");

    fs::copy(source.join("screen.c"), z80.join("screen.c")).expect("the natives");
    fs::copy(source.join("screen.h"), z80.join("screen.h")).expect("the natives");

    let found = run_on_z88dk_linking(&z80, "screen.c", &[""]);

    assert_eq!(
        found,
        vec![(
            Some(0),
            "setup Sam\nclear 255\nclear 7\npolled\nframes 1 257 42 9\n1".to_string()
        )]
    );

    fs::remove_dir_all(z80).ok();
}

/// Native C that leaves out the natives the program doesn't call, by the
/// `CROFT_USES_` defines in program.h, builds and runs where `int` has 16
/// bits: the native it calls is built, and the one it doesn't isn't.
#[test]
fn defines_the_natives_the_program_calls_where_int_has_16_bits() {
    if !has_c_compiler() || !has_z88dk() {
        eprintln!("skipping: no C compiler, or no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/native_uses");
    let z80 = generate_for_z80(&source, "test", "native_uses_z88dk");

    fs::copy(source.join("natives.c"), z80.join("natives.c")).expect("the natives");
    fs::copy(source.join("natives.h"), z80.join("natives.h")).expect("the natives");

    let found = run_on_z88dk_linking(&z80, "natives.c", &[""]);

    assert_eq!(found, vec![(Some(0), "42".to_string())]);

    fs::remove_dir_all(z80).ok();
}

/// A native written in z80asm's assembly builds with the C where `int` has
/// 16 bits. `croft_uses.inc` names the native the program calls in
/// z80asm's syntax, and the assembly leaves out the routine it doesn't
/// name, which jumps to one nothing defines, so the program only links when
/// it's left out.
#[test]
fn runs_a_native_written_in_assembly_where_int_has_16_bits() {
    if !has_z88dk() {
        eprintln!("skipping: no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/assembly_natives");
    let z80 = generate_for_z80(&source, "z80", "assembly_natives_z88dk");

    for file in ["sevens_z80.asm", "natives.h"] {
        fs::copy(source.join(file), z80.join(file)).expect("the assembly");
    }

    let uses = fs::read_to_string(z80.join("croft_uses.inc")).expect("the uses file");
    assert!(
        uses.ends_with("\nDEFC CROFT_USES_add_seven = 1\n"),
        "{uses}"
    );

    let found = run_on_z88dk_linking(&z80, "sevens_z80.asm", &[""]);

    assert_eq!(found, vec![(Some(0), "12".to_string())]);

    fs::remove_dir_all(z80).ok();
}

/// Builds the C in the folder for a ZX Spectrum, keeping a link map, and
/// runs it on `rom.bin`, a stand-in for the Spectrum's ROM, in
/// `z88dk-ticks`, keeping what it printed in `printed` and how it exited in
/// `exited`.
const ON_A_SPECTRUM: &str = "zcc +zx -compiler=sdcc --reserve-regs-iy -m \
     -o program.bin croft_runtime.c program.c || exit 1
cat rom.bin program.bin > memory.bin
z88dk-ticks memory.bin > printed
echo $? > exited";

/// The first 32 KB of a Spectrum's memory for `z88dk-ticks`, holding only
/// what a program printing through the ROM needs: at 0, a start that calls
/// the program where z88dk puts it, at 32768, and stops the simulator with
/// the exit code the program gives back in BC; and at 16 (`RST 0x10`), a
/// printing routine that hands the character in A to the simulator, as
/// the ROM puts it on the screen, with the ROM's new line (13) as a `\n`.
fn spectrum_rom() -> Vec<u8> {
    let mut memory = vec![0u8; 32768];

    // ld sp, 0xff00; call 0x8000; ld h, b; ld l, c; ld a, 0 (exit); trap; halt.
    let start = [
        0x31, 0x00, 0xff, 0xcd, 0x00, 0x80, 0x60, 0x69, 0x3e, 0x00, 0xed, 0xfe, 0x76,
    ];

    // cp 13; jr nz, +2; ld a, 10; ld l, a; ld h, 0; ld a, 1 (print); trap; ret.
    let print = [
        0xfe, 0x0d, 0x20, 0x02, 0x3e, 0x0a, 0x6f, 0x26, 0x00, 0x3e, 0x01, 0xed, 0xfe, 0xc9,
    ];

    memory[..start.len()].copy_from_slice(&start);
    memory[0x10..0x10 + print.len()].copy_from_slice(&print);

    memory
}

/// On a ZX Spectrum a program that prints nothing of its own prints a failed
/// check through the ROM's `RST 0x10`, and z88dk's own console, with its
/// 64-column font, is left out of the program.
#[test]
fn prints_a_failed_check_through_the_spectrum_rom() {
    if !has_z88dk() {
        eprintln!("skipping: no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/quiet_failure");
    let z80 = generate_for_z80(&source, "test", "quiet_failure_spectrum");

    fs::write(z80.join("rom.bin"), spectrum_rom()).expect("the ROM");

    let mount = format!("{}:/src", z80.display());

    let built = Command::new("docker")
        .args(["run", "--rm", "-v", &mount, "-w", "/src", IMAGE])
        .args(["sh", "-c", ON_A_SPECTRUM])
        .output()
        .expect("docker runs");

    assert!(
        built.status.success(),
        "{}{}",
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );

    let printed = fs::read_to_string(z80.join("printed")).expect("what it printed");
    let exited = fs::read_to_string(z80.join("exited")).expect("how it exited");
    let map = fs::read_to_string(z80.join("program.map")).expect("the link map");

    // z88dk-ticks ends with the count of ticks the run took.
    let (printed, _) = printed.split_once("Ticks:").unwrap_or((&printed, ""));

    assert_eq!(printed.trim(), "halved: number must satisfy Range(0, 9)");
    assert_eq!(exited.trim(), "1");
    assert!(map.contains("fputc_cons_rom_rst"));
    assert!(!map.contains("fputc_cons_generic_full"));
    assert!(!map.contains("CRT_FONT_64"));

    fs::remove_dir_all(z80).ok();
}

/// What zsdcc says as it compiles the program's C in `folder` for its test
/// machine, without linking it.
fn zsdcc_says(folder: &Path) -> String {
    let mount = format!("{}:/src", folder.display());

    let built = Command::new("docker")
        .args(["run", "--rm", "-v", &mount, "-w", "/src", IMAGE])
        .args([
            "zcc",
            "+test",
            "-compiler=sdcc",
            "-c",
            "-o",
            "program.o",
            "program.c",
        ])
        .output()
        .expect("docker runs");

    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );

    assert!(built.status.success(), "{said}");
    said
}

/// A whole number worked out from constants and put in a narrower C type
/// than `croft_int` is cast to it, so zsdcc doesn't warn `overflow in
/// implicit constant conversion` (its warning 158).
#[test]
fn casts_constants_to_narrow_types_where_int_has_16_bits() {
    if !has_z88dk() {
        eprintln!("skipping: no docker with the {IMAGE} image");
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/narrowed_constants");
    let output = generate_for_z80(&source, "test", "narrowed_constants_warnings");
    let said = zsdcc_says(&output);

    fs::remove_dir_all(output).ok();

    assert!(!said.contains("warning 158"), "{said}");
}
