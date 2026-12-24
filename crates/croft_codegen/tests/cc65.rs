//! The generated C built for a 6502 by cc65, whose C `int` has 16 bits as
//! on the Z80 but which is a compiler of its own: it rejects C that GCC
//! and z88dk accept, such as a struct local started from a call, and it
//! passes small structs by value its own way. Each program is built for
//! cc65's simulated 6502 (`-t sim6502`) and run in its simulator, `sim65`,
//! which hands the program its arguments and gives back its exit code, so
//! a run gives the answers the desktop build gives. Each is also built for
//! a Commodore 64 and a Plus/4, so their headers and libraries link.
//!
//! Opt in with a cc65 built from its git source, in `CC65_HOME` or with
//! `cl65` on the `PATH`; the tests are skipped where there's none. The
//! cc65 releases, 2.18 and 2.19 (which still calls itself 2.18), pass a
//! 4-byte struct by value wrongly, and Croft passes its strings and `Bytes`
//! that way, so a release is refused. A build from git says so in its
//! version (`cl65 V2.19 - Git 374b4ea`); a release doesn't.
//!
//! By hand, in a folder of C from `croft compile . --target test`:
//!
//! ```sh
//! cl65 -t sim6502 -Or -Cl -W -struct-param -o program.sim \
//!   croft_runtime.c program.c && sim65 program.sim add 2147483647 1
//! ```
//!
//! `-Cl` keeps a function's locals in static memory, as Air's scripts build
//! for the Commodores: cc65 can't reach more than 256 bytes of locals on
//! its own stack, and a Croft function that builds text keeps it as a local.
//! cc65 warns about every struct passed by value, which Croft does on
//! purpose, so `-W -struct-param` turns that warning off.

// Shared with run.rs; this file uses only part of it.
#[allow(dead_code)]
mod support;

mod cases;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use cases::{
    ARITHMETIC, BYTE_INDEX_ENDS, BYTE_ITEMS, CONSTRAINT_VIEWS, INFERRED_RESULTS, KEPT_RANGES,
    LAMBDA_RANGES, LET_SIZES, LONG_ARGUMENTS, LONG_RESULTS, NARROW_ADAPTER_PARAMETERS,
    NARROW_CHECKS, NARROW_PARAMETERS, NARROW_RESULTS, PROGRAMS, PROVEN_RANGES, REPEAT_COUNTS,
    RESULT_RANGES, SLOW_ON_ZSDCC, WHOLE_TEXT,
};
use support::{check_program, check_program_for, compile, generate, has_c_compiler};

/// How every C file is compiled, after the machine: optimised for size, as
/// Air's examples are, with locals in static memory and no warning for a
/// struct passed by value.
const FLAGS: [&str; 4] = ["-Or", "-Cl", "-W", "-struct-param"];

/// The machines each program is built for besides the simulated 6502, as
/// `cl65 -t` names them. They're built and linked, but not run.
const MACHINES: [&str; 2] = ["c64", "plus4"];

/// The most 6502 cycles a run may take before `sim65` stops it, so a
/// program that never ends fails its test instead of hanging it. The
/// slowest program takes about a tenth of this.
const MOST_CYCLES: &str = "2000000000";

/// The programs in `PROGRAMS` or `SLOW_ON_ZSDCC` that are built for each of
/// `MACHINES` but not run, and why.
const NOT_RUN: [(&str, &str); 2] = [
    (
        "channels",
        "a task waits on `clock`, which cc65's library for the simulator doesn't have",
    ),
    (
        "tasks",
        "a task waits on `clock`, which cc65's library for the simulator doesn't have",
    ),
];

/// Where cc65's programs are, `cl65` and `sim65`, and the `CC65_HOME` they
/// find their libraries through, if it's set.
struct Cc65 {
    /// The folder holding `cl65` and `sim65`, or nothing when they're on
    /// the `PATH`.
    bin: Option<PathBuf>,
    /// The `CC65_HOME` the tests were given.
    home: Option<PathBuf>,
}

impl Cc65 {
    /// A command running one of cc65's programs, such as `cl65`.
    fn command(&self, program: &str) -> Command {
        let mut command = match &self.bin {
            Some(bin) => Command::new(bin.join(program)),
            None => Command::new(program),
        };

        if let Some(home) = &self.home {
            command.env("CC65_HOME", home);
        }

        command
    }
}

/// The cc65 to test with: the one in `CC65_HOME`, or else `cl65` on the
/// `PATH`, or nothing when there's none, saying why on standard error.
///
/// A cc65 that `CC65_HOME` names was asked for, so it's an error when it
/// isn't there or is a release. A release found on the `PATH` is only
/// skipped, as a machine may have one installed for other work.
fn find_cc65() -> Option<Cc65> {
    let home = std::env::var_os("CC65_HOME").map(PathBuf::from);

    let cc65 = Cc65 {
        bin: home.as_ref().map(|home| home.join("bin")),
        home: home.clone(),
    };

    let Ok(asked) = cc65.command("cl65").arg("--version").output() else {
        if let Some(home) = home {
            panic!("CC65_HOME is {}, but it has no bin/cl65", home.display());
        }

        eprintln!("skipping: no cc65, in CC65_HOME or with cl65 on the PATH");
        return None;
    };

    // cl65 prints its version on standard error.
    let version = String::from_utf8_lossy(&asked.stderr).trim().to_string();

    if version.contains("Git") {
        return Some(cc65);
    }

    let refused = format!(
        "{version} is a cc65 release, and the releases pass a 4-byte struct by value \
         wrongly: build cc65 from github.com/cc65/cc65 and set CC65_HOME to it"
    );

    if home.is_some() {
        panic!("{refused}");
    }

    eprintln!("skipping: {refused}");
    None
}

/// Writes the C for one program and target into a fresh folder, as a 6502
/// target has it: its `max_length` is 65535, so its lengths have 16 bits.
fn generate_for_6502(folder: &Path, target: &str, name: &str) -> PathBuf {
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

/// Builds the C in `folder`, with the C files in `extra` too, for each of
/// `MACHINES`, and for the simulated 6502 as `program.sim6502` when it's to
/// be run there. It gives what cc65 said when a build fails.
fn build_with_cc65(cc65: &Cc65, folder: &Path, to_run: bool, extra: &[&str]) -> Result<(), String> {
    let simulator = to_run.then_some("sim6502");

    for machine in simulator.iter().chain(MACHINES.iter()) {
        let output = format!("program.{machine}");

        let built = cc65
            .command("cl65")
            .args(["-t", machine])
            .args(FLAGS)
            .args(["-o", &output, "croft_runtime.c", "program.c"])
            .args(extra)
            .current_dir(folder)
            .output()
            .expect("cl65 runs");

        if !built.status.success() {
            return Err(format!(
                "cl65 -t {machine}: {}{}",
                String::from_utf8_lossy(&built.stdout),
                String::from_utf8_lossy(&built.stderr)
            ));
        }
    }

    Ok(())
}

/// Runs the program `build_with_cc65` built in `folder` in `sim65` once for
/// each of `cases`, split at spaces into its arguments, giving how each run
/// exited and what it printed.
fn run_on_sim65(cc65: &Cc65, folder: &Path, cases: &[&str]) -> Vec<(Option<i32>, String)> {
    cases
        .iter()
        .map(|case| {
            let ran = cc65
                .command("sim65")
                .args(["-x", MOST_CYCLES, "program.sim6502"])
                .args(case.split_whitespace())
                .current_dir(folder)
                .output()
                .expect("sim65 runs");

            printed_and_exited(ran)
        })
        .collect()
}

/// Builds the C in `folder` with the system C compiler, with the C files in
/// `extra` too, and runs it once for each of `cases`, giving how each run
/// exited and what it printed.
fn run_on_desktop(folder: &Path, extra: &[&str], cases: &[&str]) -> Vec<(Option<i32>, String)> {
    let mut files = vec!["croft_runtime.c", "program.c"];
    files.extend(extra);
    files.extend(["-o", "program"]);

    let built = compile(folder, &files);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    cases
        .iter()
        .map(|case| {
            let ran = Command::new(folder.join("program"))
                .args(case.split_whitespace())
                .current_dir(folder)
                .output()
                .expect("it runs");

            printed_and_exited(ran)
        })
        .collect()
}

/// How a run exited, and what it printed on standard output and then
/// standard error, where a failed check's message goes.
fn printed_and_exited(ran: std::process::Output) -> (Option<i32>, String) {
    let printed = format!(
        "{}{}",
        String::from_utf8_lossy(&ran.stdout),
        String::from_utf8_lossy(&ran.stderr)
    );

    (ran.status.code(), printed.trim().to_string())
}

/// Runs `check` for each of `names` on as many threads as the machine has,
/// and fails with every message `check` gives back.
fn on_every_program<T: Sync>(names: &[T], check: impl Fn(&T) -> Result<(), String> + Sync) {
    let jobs = std::thread::available_parallelism().map_or(2, |n| n.get());
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());

    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Err(failed) = check(name) {
                        failures.lock().expect("the failures").push(failed);
                    }
                }
            });
        }
    });

    let failures = failures.into_inner().expect("the failures");
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// Each program's checks pass on a 6502, as they do on the desktop, and
/// each builds for a Commodore 64 and a Plus/4.
#[test]
fn runs_programs_on_a_6502() {
    let Some(cc65) = find_cc65() else {
        return;
    };

    let programs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs");

    // cc65 has no floating point type, so a program with a `Float` is left
    // out: cc65 stops at it with "Floating point type is currently
    // unsupported". Those are `float_conversions`, `float_ranges`,
    // `float_text`, `floats`, `format_codes`, `interpolation`, `list_set`
    // and `whole_floats`.
    let names: Vec<&str> = (PROGRAMS.iter().chain(SLOW_ON_ZSDCC.iter()))
        .copied()
        .filter(|name| !check_program(&programs.join(name)).uses_float())
        .collect();

    on_every_program(&names, |name| {
        let folder = programs.join(name);
        let output = generate_for_6502(&folder, "test", &format!("{name}_cc65"));
        let runs = !NOT_RUN.iter().any(|(not_run, _)| not_run == name);

        let ran = build_with_cc65(&cc65, &output, runs, &[]).map(|()| {
            if !runs {
                return (Some(0), String::new());
            }

            run_on_sim65(&cc65, &output, &[""]).remove(0)
        });

        fs::remove_dir_all(&output).ok();

        match ran {
            Ok((Some(0), _)) => Ok(()),
            Ok((code, printed)) => Err(format!(
                "{name}: a check failed, exit code {code:?}: {printed}"
            )),
            Err(failed) => Err(format!("{name}: {failed}")),
        }
    });
}

/// Nothing is written after a `loop` that never ends, so cc65 doesn't warn
/// that the program has code it can't reach.
#[test]
fn writes_nothing_after_a_loop_that_never_ends_for_a_6502() {
    let Some(cc65) = find_cc65() else {
        return;
    };

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/endless_loops");
    let output = generate_for_6502(&source, "test", "endless_loops_cc65");

    let built = cc65
        .command("cl65")
        .args(["-t", "c64"])
        .args(FLAGS)
        .args(["-c", "-o", "program.o", "program.c"])
        .current_dir(&output)
        .output()
        .expect("cl65 runs");

    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );

    fs::remove_dir_all(&output).ok();

    assert!(
        built.status.success() && !said.contains("Warning"),
        "{said}"
    );
}

/// A program run with arguments on a 6502 and on the desktop: its name in
/// `tests/programs`, the target, the C files linked with it, and the cases.
struct Compared {
    /// The program's folder in `tests/programs`.
    name: &'static str,
    /// The target in its croft.toml.
    target: &'static str,
    /// The C files of its own that go in with the generated C.
    natives: &'static [&'static str],
    /// The arguments for each run.
    cases: &'static [&'static str],
}

/// The programs z88dk.rs runs with arguments and compares with the desktop,
/// with the same arguments. `float_conversions` isn't among them, as cc65
/// has no floating point type, and neither is `open_files`, which z88dk.rs
/// runs against what it expects instead. `hashed_collections` runs only its
/// `full` target: its `test` target's maps don't fit in a 6502's 64 KB,
/// where it's 25 KB too large.
const COMPARED: [Compared; 32] = [
    on_its_own("arithmetic", &ARITHMETIC),
    on_its_own("byte_index_ends", &BYTE_INDEX_ENDS),
    on_its_own("repeat_counts", &REPEAT_COUNTS),
    on_its_own("debug", &[""]),
    on_its_own("escaped_text", &["x"]),
    on_its_own("byte_items", &BYTE_ITEMS),
    on_its_own("long_arguments", &LONG_ARGUMENTS),
    on_its_own("constraint_views", &CONSTRAINT_VIEWS),
    on_its_own("long_results", &LONG_RESULTS),
    on_its_own("let_sizes", &LET_SIZES),
    on_its_own("result_ranges", &RESULT_RANGES),
    on_its_own("inferred_results", &INFERRED_RESULTS),
    on_its_own("kept_ranges", &KEPT_RANGES),
    on_its_own("narrow_checks", &NARROW_CHECKS),
    on_its_own("narrow_results", &NARROW_RESULTS),
    on_its_own("proven_ranges", &PROVEN_RANGES),
    on_its_own("narrow_parameters", &NARROW_PARAMETERS),
    on_its_own("narrow_adapter_parameters", &NARROW_ADAPTER_PARAMETERS),
    on_its_own("lambda_ranges", &LAMBDA_RANGES),
    on_its_own("whole_text", &WHOLE_TEXT),
    Compared {
        name: "whole_text",
        target: "fast",
        natives: &[],
        cases: &WHOLE_TEXT,
    },
    Compared {
        name: "hashed_collections",
        target: "full",
        natives: &[],
        cases: &[""],
    },
    on_its_own("console_output", &["one two"]),
    on_its_own("quiet_failure", &[""]),
    Compared {
        name: "narrow_natives",
        target: "test",
        natives: &["natives.c"],
        cases: &[""],
    },
    Compared {
        name: "native_target_ranges",
        target: "test",
        natives: &["natives.c"],
        cases: &[""],
    },
    Compared {
        name: "native_target_ranges",
        target: "narrow",
        natives: &["natives.c"],
        cases: &[""],
    },
    Compared {
        name: "native_enums",
        target: "test",
        natives: &["natives.c"],
        cases: &[""],
    },
    Compared {
        name: "native_uses",
        target: "test",
        natives: &["natives.c"],
        cases: &[""],
    },
    Compared {
        name: "plain_natives",
        target: "test",
        natives: &["natives.c"],
        cases: &[""],
    },
    Compared {
        name: "native_lengths",
        target: "test",
        natives: &["natives.c"],
        cases: &[""],
    },
    Compared {
        name: "native_names",
        target: "test",
        natives: &["screen.c"],
        cases: &[""],
    },
];

/// A program with no C of its own, run with its `test` target.
const fn on_its_own(name: &'static str, cases: &'static [&'static str]) -> Compared {
    Compared {
        name,
        target: "test",
        natives: &[],
        cases,
    }
}

/// Each program run with arguments gives the same answers, and stops with
/// the same messages, on a 6502 as on the desktop, and each builds for a
/// Commodore 64 and a Plus/4.
#[test]
fn runs_programs_with_arguments_as_on_the_desktop_on_a_6502() {
    let Some(cc65) = find_cc65() else {
        return;
    };

    if !has_c_compiler() {
        eprintln!("skipping: no C compiler to compare with");
        return;
    }

    let programs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs");

    on_every_program(&COMPARED, |compared| {
        let Compared {
            name,
            target,
            natives,
            cases,
        } = compared;

        let source = programs.join(name);
        let desktop = generate(&source, target, &format!("{name}_cc65_desktop"));
        let mos6502 = generate_for_6502(&source, target, &format!("{name}_cc65"));

        // Each native's C comes with the header beside it that declares it.
        let headers = natives
            .iter()
            .map(|native| Path::new(native).with_extension("h"));
        let headers: Vec<_> = headers
            .filter(|header| source.join(header).exists())
            .collect();

        for native in natives
            .iter()
            .map(Path::new)
            .chain(headers.iter().map(|h| h.as_path()))
        {
            fs::copy(source.join(native), desktop.join(native)).expect("the natives");
            fs::copy(source.join(native), mos6502.join(native)).expect("the natives");
        }

        let compared = build_with_cc65(&cc65, &mos6502, true, natives).map(|()| {
            let expected = run_on_desktop(&desktop, natives, cases);
            let found = run_on_sim65(&cc65, &mos6502, cases);

            (cases.iter().zip(expected).zip(found))
                .filter(|((_, expected), found)| found != expected)
                .map(|((case, expected), found)| {
                    format!("`{case}`: the desktop gave {expected:?}, but the 6502 gave {found:?}")
                })
                .collect::<Vec<String>>()
        });

        fs::remove_dir_all(&desktop).ok();
        fs::remove_dir_all(&mos6502).ok();

        match compared {
            Ok(differences) if differences.is_empty() => Ok(()),
            Ok(differences) => Err(format!(
                "{name} ({target} target):\n{}",
                differences.join("\n")
            )),
            Err(failed) => Err(format!("{name} ({target} target): {failed}")),
        }
    });
}

/// The runtime builds without a warning for each Commodore, built for the
/// machine, as cc65 builds it, and for no machine in particular with the
/// machine named by hand, as Air builds it (`-t none -D__C64__`). Its
/// failure messages are turned into PETSCII only in the second, and the
/// test for that mustn't be a comparison cc65 can see is always true.
/// std.files's C compiles for a 6502, with its plain natives. A Commodore's
/// C library has no `lseek`, which `fseek` needs, so it's compiled there but
/// not linked.
#[test]
fn compiles_std_files_for_a_6502() {
    let Some(cc65) = find_cc65() else {
        return;
    };

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/file_parts");
    let output = generate_for_6502(&source, "test", "file_parts_cc65");

    for machine in ["sim6502"].iter().chain(MACHINES.iter()) {
        let built = cc65
            .command("cl65")
            .args(["-t", machine])
            .args(FLAGS)
            .args(["-c", "-o", "croft_files.o", "croft_files.c"])
            .current_dir(&output)
            .output()
            .expect("cl65 runs");

        assert!(
            built.status.success(),
            "cl65 -t {machine}: {}{}",
            String::from_utf8_lossy(&built.stdout),
            String::from_utf8_lossy(&built.stderr)
        );
    }

    fs::remove_dir_all(output).ok();
}

#[test]
fn builds_the_runtime_without_warnings_for_a_commodore() {
    let Some(cc65) = find_cc65() else {
        return;
    };

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/failing");
    let output = generate_for_6502(&source, "test", "failing_cc65_warnings");

    let builds: [&[&str]; 4] = [
        &["-t", "c64"],
        &["-t", "plus4"],
        &["-t", "none", "-D__C64__"],
        &["-t", "none", "-D__PLUS4__"],
    ];

    let warned: Vec<String> = (builds.iter())
        .filter_map(|machine| {
            let built = cc65
                .command("cl65")
                .args(*machine)
                .args(FLAGS)
                .args(["-c", "-o", "croft_runtime.o", "croft_runtime.c"])
                .current_dir(&output)
                .output()
                .expect("cl65 runs");

            let said = format!(
                "{}{}",
                String::from_utf8_lossy(&built.stdout),
                String::from_utf8_lossy(&built.stderr)
            );

            (!built.status.success() || said.contains("Warning"))
                .then(|| format!("cl65 {}: {said}", machine.join(" ")))
        })
        .collect();

    fs::remove_dir_all(&output).ok();

    assert!(warned.is_empty(), "{}", warned.join("\n"));
}

/// A native written in ca65's assembly builds with the C and runs on a
/// 6502. `croft_uses.inc` names the native the program calls in ca65's
/// syntax, and the assembly leaves out the routine it doesn't name, which
/// jumps to one nothing defines, so the program only links when it's left
/// out.
#[test]
fn runs_a_native_written_in_assembly_on_a_6502() {
    let Some(cc65) = find_cc65() else {
        return;
    };

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/assembly_natives");
    let output = generate_for_6502(&source, "sim6502", "assembly_natives_cc65");

    for file in ["sevens_6502.s", "natives.h"] {
        fs::copy(source.join(file), output.join(file)).expect("the assembly");
    }

    let uses = fs::read_to_string(output.join("croft_uses.inc")).expect("the uses file");

    let ran = build_with_cc65(&cc65, &output, true, &["sevens_6502.s"])
        .map(|()| run_on_sim65(&cc65, &output, &[""]).remove(0));

    fs::remove_dir_all(&output).ok();

    assert!(uses.ends_with("\nCROFT_USES_add_seven = 1\n"), "{uses}");
    assert_eq!(ran, Ok((Some(0), "12".to_string())));
}
