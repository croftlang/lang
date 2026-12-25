//! Generates C for small Croft programs, builds it with the system C compiler
//! in strict C89 mode, and runs it. Each program's main service fails, and
//! so exits with 1, if any of its checks gives the wrong answer.

mod support;

use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use support::{check_program_for, compile, generate, has_c_compiler, run_program, run_program_at};

#[test]
fn runs_values_enums_lists_and_strings() {
    run_program("values");
}

/// Constraint functions called in bodies as plain `Bool` functions, beside
/// the same constraints used in types: one written into each place that
/// tests it, one of more lines and the standard `AtLeast` and `AtMost`.
#[test]
fn calls_constraint_functions_in_bodies() {
    run_program("constraint_calls");
}

/// Fields named with C's own words, names ending in `_` and names with
/// letters past ASCII, beside the names they used to share a C name with.
#[test]
fn gives_every_name_its_own_c_name() {
    run_program("c_names");
}

/// The C written for names with letters past ASCII is ASCII only: gcc and
/// z88dk can't build a name like `croft_check_field_names_Box_año`, though
/// clang can.
#[test]
fn writes_c_names_in_ascii() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/c_names");
    let output = generate(&source, "test", "c_names_ascii");

    for file in ["program.c", "program.h"] {
        let written = fs::read_to_string(output.join(file)).unwrap();

        let past_ascii: Vec<&str> = (written.lines()).filter(|line| !line.is_ascii()).collect();

        assert!(past_ascii.is_empty(), "{file}: {past_ascii:#?}");
    }

    fs::remove_dir_all(output).ok();
}

/// A program calling one function, printing through the built-in `Console`.
#[test]
fn prints_through_the_console() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/hello");
    let output = generate(&source, "test", "hello");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(String::from_utf8_lossy(&ran.stdout), "5\n");
    fs::remove_dir_all(output).ok();
}

/// std.files through StdioFiles: the file is written, read back and removed,
/// and reading it again stops the program with `NotFound`.
#[test]
fn reads_and_writes_files() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/files");
    let output = generate(&source, "test", "files");
    let program = fs::read_to_string(output.join("program.c")).unwrap();

    for line in [
        // `exists` is written where it's called, and its path is worked
        // out once for both its characters and its length.
        "    v = croft_string_view_from(\"notes.txt\", 9);\n    t_17 = (croft_files_exists((const unsigned char *) v.text, ((int) v.length)) != 0);\n",
        // `done` writes all of its result, so it isn't cleared first.
        "    t = croft_files_write((const unsigned char *) p_path.text, ((int) p_path.length), p_data.items, ((int) p_data.length));\n    std_stdio_files_done(t, &(*out));\n}\n",
    ] {
        assert!(program.contains(line), "{line} in:\n{program}");
    }

    let built = compile(
        &output,
        &[
            "croft_runtime.c",
            "croft_files.c",
            "program.c",
            "-o",
            "program",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .current_dir(&output)
        .output()
        .expect("it runs");

    assert_eq!(ran.status.code(), Some(1));

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "first line, then more\n70\nlonger than 50\n"
    );
    assert_eq!(String::from_utf8_lossy(&ran.stderr), "std.files.NotFound\n");

    assert!(!output.join("notes.txt").exists());
    fs::remove_dir_all(output).ok();
}

/// Builds the `random` program for `target` in its own folder, called
/// after `name`, with its adapter's C in `adapter` and any `extra` options
/// for the C compiler. Gives the folder, and `None` without a C compiler.
fn build_random(target: &str, name: &str, adapter: &str, extra: &[&str]) -> Option<PathBuf> {
    if !has_c_compiler() {
        return None;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/random");
    let output = generate(&source, target, name);

    let mut arguments = vec!["croft_runtime.c", adapter, "program.c", "-o", "program"];
    arguments.extend_from_slice(extra);

    let built = compile(&output, &arguments);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    Some(output)
}

/// Runs the program built in `folder` with `arguments`.
fn run_in(folder: &Path, arguments: &[&str]) -> std::process::Output {
    std::process::Command::new(folder.join("program"))
        .args(arguments)
        .output()
        .expect("it runs")
}

/// Thousands of rolls each land in their range, whole range included, and
/// every side of a die comes up. With `low` above `high`, known only while
/// running, the program stops, naming the port. Two runs straight after
/// each other draw different numbers.
fn rolls_through(folder: &Path) {
    let rolled = run_in(folder, &[]);
    assert_eq!(String::from_utf8_lossy(&rolled.stdout), "ok\n");
    assert!(rolled.status.success());

    let once = run_in(folder, &["4", "4"]);
    assert_eq!(String::from_utf8_lossy(&once.stdout), "4\n");

    let reversed = run_in(folder, &["6", "1"]);
    assert_eq!(reversed.status.code(), Some(1));

    assert_eq!(
        String::from_utf8_lossy(&reversed.stderr),
        "between: high must satisfy AtLeast(low)\n"
    );

    let first = run_in(folder, &["draw"]);
    let second = run_in(folder, &["draw"]);

    assert!(first.status.success());
    assert_eq!(String::from_utf8_lossy(&first.stdout).split(' ').count(), 3);
    assert_ne!(first.stdout, second.stdout);
}

/// std.random through SeededRandom, whose seed mixes in the process, so
/// runs in the same second still differ.
#[test]
fn rolls_within_range() {
    let Some(output) = build_random("test", "random", "croft_random.c", &[]) else {
        return;
    };

    rolls_through(&output);
    fs::remove_dir_all(output).ok();
}

/// std.random through std.system_random, which reads the operating system's
/// random numbers.
#[test]
fn rolls_through_the_system() {
    let Some(output) = build_random("system", "random", "croft_system_random.c", &[]) else {
        return;
    };

    rolls_through(&output);
    fs::remove_dir_all(output).ok();
}

/// std.system_random reads the file `CROFT_RANDOM_FILE` names when a build
/// defines it, and stops the program when it can't read it, since it has
/// no number to give.
#[test]
fn stops_when_the_system_has_no_random_numbers() {
    let Some(output) = build_random(
        "system",
        "random_missing",
        "croft_system_random.c",
        &["-DCROFT_RANDOM_FILE=\"no_such_random_file\""],
    ) else {
        return;
    };

    let ran = run_in(&output, &["1", "6"]);
    assert_eq!(ran.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "");

    assert_eq!(
        String::from_utf8_lossy(&ran.stderr),
        "between: can't read random numbers from the system\n"
    );

    fs::remove_dir_all(output).ok();

    if !Path::new("/dev/urandom").exists() {
        return;
    }

    let Some(output) = build_random(
        "system",
        "random_file",
        "croft_system_random.c",
        &["-DCROFT_RANDOM_FILE=\"/dev/urandom\""],
    ) else {
        return;
    };

    rolls_through(&output);
    fs::remove_dir_all(output).ok();
}

/// `Files.list` through StdioFiles: the names in a folder in order, each
/// folder's ending in `/`; `NoRoom` for more names than a list holds, and
/// `NotFound` for a folder that isn't there.
#[test]
fn lists_the_names_in_a_folder() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/folders");
    let output = generate(&source, "test", "folders");

    let built = compile(
        &output,
        &[
            "croft_runtime.c",
            "croft_files.c",
            "program.c",
            "-o",
            "program",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let pages = output.join("pages");
    fs::create_dir_all(pages.join("drafts")).expect("a folder");

    for name in ["b.md", "a.md", "Z.md"] {
        fs::write(pages.join(name), "").expect("a file");
    }

    // One more than a `List<String>` holds.
    let many = output.join("many");
    fs::create_dir_all(&many).expect("a folder");

    for index in 0..17 {
        fs::write(many.join(format!("{index}.md")), "").expect("a file");
    }

    let run = |folder: &str| {
        std::process::Command::new(output.join("program"))
            .arg(folder)
            .current_dir(&output)
            .output()
            .expect("it runs")
    };

    let listed = run("pages");
    assert_eq!(listed.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&listed.stdout),
        "Z.md\na.md\nb.md\ndrafts/\n"
    );

    let full = run("many");
    assert_eq!(full.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&full.stderr), "std.files.NoRoom\n");

    let missing = run("missing");
    assert_eq!(missing.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&missing.stderr),
        "std.files.NotFound\n"
    );

    fs::remove_dir_all(output).ok();
}

/// `Files.list` through StdioFiles never joins a folder and a name past the
/// longest path it passes on: a folder whose path with a name in it is too
/// long is `Unreadable`, like any path that's too long, and a name longer
/// than a string holds is `NoRoom` before it's joined to anything. Only some
/// file systems take a name over 255 bytes, so that part is skipped where
/// one can't be made.
#[test]
fn lists_folders_with_long_names() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/long_names");
    let output = generate(&source, "test", "long_names");

    let built = compile(
        &output,
        &[
            "croft_runtime.c",
            "croft_files.c",
            "program.c",
            "-o",
            "program",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |folder: &str| {
        std::process::Command::new(output.join("program"))
            .arg(folder)
            .current_dir(&output)
            .output()
            .expect("it runs")
    };

    // 200 + 1 + 4 bytes, well under the longest path.
    let fits = "f".repeat(200);
    fs::create_dir_all(output.join(&fits).join("docs")).expect("a folder");
    fs::write(output.join(&fits).join("a.md"), "").expect("a file");

    let listed = run(&fits);
    assert_eq!(String::from_utf8_lossy(&listed.stderr), "");
    assert_eq!(String::from_utf8_lossy(&listed.stdout), "a.md\ndocs/\n");
    assert_eq!(listed.status.code(), Some(0));

    // 240 + 1 + 20 bytes, past the longest path StdioFiles passes on, with
    // a name short enough for the strings `list` gives back.
    let deep = "d".repeat(240);
    fs::create_dir_all(output.join(&deep)).expect("a folder");
    fs::write(output.join(&deep).join("n".repeat(20)), "").expect("a file");

    let too_long = run(&deep);
    assert_eq!(
        String::from_utf8_lossy(&too_long.stderr),
        "std.files.Unreadable\n"
    );
    assert_eq!(too_long.status.code(), Some(1));

    // 600 bytes of UTF-8 in one name, which APFS takes and ext4 doesn't.
    fs::create_dir_all(output.join("wide")).expect("a folder");

    if fs::write(output.join("wide").join("日".repeat(200)), "").is_ok() {
        let wide = run("wide");
        assert_eq!(String::from_utf8_lossy(&wide.stderr), "std.files.NoRoom\n");
        assert_eq!(wide.status.code(), Some(1));
    }

    fs::remove_dir_all(output).ok();
}

/// `Files.make_folder` makes each folder on the way and leaves one that is
/// already there, and `Files.copy` copies a file longer than a `Bytes`
/// holds; copying one that isn't there is `NotFound`.
#[test]
fn makes_folders_and_copies_files() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/copies");
    let output = generate(&source, "test", "copies");
    let program = fs::read_to_string(output.join("program.c")).unwrap();

    // The names `list` gets from C are in a list that can't hold more than
    // their `Length`s, so they aren't checked against them.
    assert!(!program.contains("let names"), "{program}");

    let built = compile(
        &output,
        &[
            "croft_runtime.c",
            "croft_files.c",
            "program.c",
            "-o",
            "program",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let big: Vec<u8> = (0..1000).map(|index| (index % 251) as u8).collect();
    fs::write(output.join("big.bin"), &big).expect("a file");

    let run = |file: &str| {
        std::process::Command::new(output.join("program"))
            .arg(file)
            .current_dir(&output)
            .output()
            .expect("it runs")
    };

    let built_site = run("big.bin");
    assert_eq!(built_site.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&built_site.stdout),
        "big.bin,posts/\n"
    );
    assert_eq!(
        fs::read(output.join("site/blog/big.bin")).expect("the copy"),
        big
    );

    let missing = run("missing.bin");
    assert_eq!(missing.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&missing.stderr),
        "std.files.NotFound\n"
    );

    fs::remove_dir_all(output).ok();
}

/// `Files.size` gives how many bytes a file holds, `Files.read_part` gives
/// the bytes from an offset, as many as its length asks even past what a
/// `Bytes` without a `Length` holds, fewer at the end and none past it, and
/// `Files.rename` moves a file; each fails with `NotFound` when there is
/// nothing at the path, `rename` when there is no folder to move it into,
/// and `size` with `Unreadable` for a folder.
#[test]
fn sizes_reads_parts_of_and_renames_files() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/file_parts");
    let output = generate(&source, "test", "file_parts");

    // An `Int` is never past 2147483647, so that end of `offset`'s range is
    // left out: GCC warns a test of it is always true. Every call passes a
    // number inside the `Range`, so the adapter takes it as holding rather
    // than checking it.
    let program = fs::read_to_string(output.join("program.c")).expect("the program");
    assert!(program.contains("CROFT_ASSUME(p_offset >= 0L);"));

    let built = compile(
        &output,
        &[
            "croft_runtime.c",
            "croft_files.c",
            "program.c",
            "-o",
            "program",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    fs::write(output.join("hello.txt"), "hello world").expect("a file");
    fs::write(output.join("short.txt"), "hello wo").expect("a file");
    fs::write(output.join("empty.txt"), "").expect("a file");
    fs::write(output.join("long.txt"), "x".repeat(200)).expect("a file");
    fs::write(output.join("tail.txt"), "x".repeat(120)).expect("a file");
    fs::create_dir_all(output.join("folder")).expect("a folder");

    let run = |operation: &str, path: &str| {
        let ran = std::process::Command::new(output.join("program"))
            .args([operation, path])
            .current_dir(&output)
            .output()
            .expect("it runs");

        (
            String::from_utf8_lossy(&ran.stdout).into_owned(),
            String::from_utf8_lossy(&ran.stderr).into_owned(),
        )
    };

    let printed = |text: &str| (format!("{text}\n"), String::new());
    let failed = |error: &str| (String::new(), format!("std.files.{error}\n"));

    assert_eq!(run("size", "hello.txt"), printed("11"));
    assert_eq!(run("size", "empty.txt"), printed("0"));
    assert_eq!(run("size", "missing.txt"), failed("NotFound"));
    assert_eq!(run("size", "folder"), failed("Unreadable"));
    assert_eq!(run("exists", "hello.txt"), printed("true"));
    assert_eq!(run("exists", "folder"), printed("true"));
    assert_eq!(run("exists", "missing.txt"), printed("false"));

    assert_eq!(run("part", "hello.txt"), printed("wor"));
    assert_eq!(run("part", "short.txt"), printed("wo"));
    assert_eq!(run("part", "empty.txt"), printed(""));
    assert_eq!(run("long", "long.txt"), printed("100"));
    assert_eq!(run("long", "tail.txt"), printed("70"));
    assert_eq!(run("past", "hello.txt"), printed("0"));
    assert_eq!(run("part", "missing.txt"), failed("NotFound"));

    assert_eq!(run("rename", "hello.txt"), printed("renamed"));
    assert!(!output.join("hello.txt").exists());
    assert_eq!(
        fs::read(output.join("moved.txt")).expect("the moved file"),
        b"hello world"
    );
    assert_eq!(run("rename", "missing.txt"), failed("NotFound"));
    assert_eq!(run("rename_to", "missing/inner.txt"), failed("NotFound"));

    fs::remove_dir_all(output).ok();
}

/// std.files's open files: a file is read in parts with one open, a closed
/// `File` reads nothing even once another file takes its place, and `open`
/// fails with `NoRoom` once the adapter has all the files open it keeps.
#[test]
fn reads_open_files_in_parts() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/open_files");
    let output = generate(&source, "test", "open_files");

    let built = compile(
        &output,
        &[
            "croft_runtime.c",
            "croft_files.c",
            "program.c",
            "-o",
            "program",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    fs::write(output.join("hello.txt"), "hello world").expect("a file");
    fs::write(output.join("empty.txt"), "").expect("a file");

    let run = |operation: &str, path: &str| {
        let ran = std::process::Command::new(output.join("program"))
            .args([operation, path])
            .current_dir(&output)
            .output()
            .expect("it runs");

        (
            String::from_utf8_lossy(&ran.stdout).into_owned(),
            String::from_utf8_lossy(&ran.stderr).into_owned(),
        )
    };

    let failed = |printed: &str, error: &str| (printed.to_string(), format!("std.files.{error}\n"));

    assert_eq!(
        run("parts", "hello.txt"),
        ("hell\no wo\nrld\n2\n".to_string(), String::new())
    );
    assert_eq!(
        run("parts", "empty.txt"),
        ("2\n".to_string(), String::new())
    );
    assert_eq!(run("parts", "missing.txt"), failed("", "NotFound"));
    assert_eq!(run("closed", "hello.txt"), failed("", "Unreadable"));
    assert_eq!(run("reused", "hello.txt"), failed("hell\n", "Unreadable"));
    assert_eq!(run("full", "hello.txt"), failed("", "NoRoom"));

    fs::remove_dir_all(output).ok();
}

/// StdioFiles never opens a FIFO, where fopen would wait for something to
/// write to it, or read from it: `exists` gives false, and every operation
/// that would open it fails with `Unreadable`.
#[cfg(unix)]
#[test]
fn never_opens_a_fifo() {
    use std::process::{Command, Stdio};
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/file_parts");
    let output = generate(&source, "test", "file_parts_fifo");

    let built = compile(
        &output,
        &[
            "croft_runtime.c",
            "croft_files.c",
            "program.c",
            "-o",
            "program",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let made = Command::new("mkfifo")
        .arg(output.join("pipe"))
        .status()
        .expect("mkfifo runs");

    assert!(made.success(), "mkfifo made the FIFO");

    // A file to copy onto the FIFO, so only the FIFO can make `copy_to` fail.
    fs::write(output.join("short.txt"), "short").expect("a file");

    // Stopped after a few seconds, so a program waiting on the FIFO fails
    // the test instead of hanging it.
    let run = |operation: &str| {
        let mut child = Command::new(output.join("program"))
            .args([operation, "pipe"])
            .current_dir(&output)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("it runs");

        let started = Instant::now();

        while child.try_wait().expect("it can be waited on").is_none() {
            if started.elapsed() > Duration::from_secs(10) {
                child.kill().ok();
                child.wait().ok();

                panic!("`{operation}` waited on the FIFO");
            }

            sleep(Duration::from_millis(20));
        }

        let ran = child.wait_with_output().expect("its output");

        (
            String::from_utf8_lossy(&ran.stdout).into_owned(),
            String::from_utf8_lossy(&ran.stderr).into_owned(),
        )
    };

    assert_eq!(run("exists"), ("false\n".to_string(), String::new()));

    for operation in ["size", "read", "part", "copy", "copy_to", "write", "append"] {
        assert_eq!(
            run(operation),
            (String::new(), "std.files.Unreadable\n".to_string()),
            "`{operation}` on the FIFO"
        );
    }

    // `write` moves a new file over the path: the FIFO must still be there.
    let pipe = fs::symlink_metadata(output.join("pipe")).expect("the FIFO");

    assert!(
        std::os::unix::fs::FileTypeExt::is_fifo(&pipe.file_type()),
        "the FIFO is still a FIFO"
    );

    fs::remove_dir_all(output).ok();
}

/// StdioFiles fails with `NotFound` only when there is nothing at the path,
/// or no folder to write a file into, and with `Unreadable` for a file or
/// folder that is there but can't be opened, which `exists` still finds.
#[cfg(unix)]
#[test]
fn tells_a_missing_file_from_one_it_may_not_open() {
    use std::os::unix::fs::PermissionsExt;

    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/file_errors");
    let output = generate(&source, "test", "file_errors");

    let built = compile(
        &output,
        &[
            "croft_runtime.c",
            "croft_files.c",
            "program.c",
            "-o",
            "program",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    fs::write(output.join("open.txt"), "x").expect("a file");
    fs::write(output.join("locked.txt"), "x").expect("a file");
    fs::create_dir_all(output.join("locked")).expect("a folder");

    let locked = fs::Permissions::from_mode(0o000);
    fs::set_permissions(output.join("locked.txt"), locked.clone()).expect("locked");
    fs::set_permissions(output.join("locked"), locked).expect("locked");

    let run = |operation: &str, path: &str| {
        let ran = std::process::Command::new(output.join("program"))
            .args([operation, path])
            .current_dir(&output)
            .output()
            .expect("it runs");

        (
            String::from_utf8_lossy(&ran.stdout).into_owned(),
            String::from_utf8_lossy(&ran.stderr).into_owned(),
        )
    };

    let failed = |error: &str| (String::new(), format!("std.files.{error}\n"));
    let there = |error: &str| ("there\n".to_string(), format!("std.files.{error}\n"));

    assert_eq!(
        run("read", "open.txt"),
        ("there\nread\n".to_string(), String::new())
    );
    assert_eq!(run("read", "missing.txt"), failed("NotFound"));
    assert_eq!(run("read", "missing/inner.txt"), failed("NotFound"));
    assert_eq!(run("read", "open.txt/inner.txt"), failed("NotFound"));
    assert_eq!(run("copy", "missing.txt"), failed("NotFound"));
    assert_eq!(run("list", "missing"), failed("NotFound"));
    assert_eq!(run("write", "missing/inner.txt"), failed("NotFound"));
    assert_eq!(run("append", "missing/inner.txt"), failed("NotFound"));
    assert_eq!(run("copy_to", "missing/inner.txt"), failed("NotFound"));
    assert_eq!(
        run("write", "written.txt"),
        ("written\nread\n".to_string(), String::new())
    );
    assert_eq!(
        run("append", "written.txt"),
        ("there\nappended\nread\n".to_string(), String::new())
    );

    // Someone allowed to open anything, such as root, can't see this.
    if fs::read(output.join("locked.txt")).is_err() {
        assert_eq!(run("read", "locked.txt"), there("Unreadable"));
        assert_eq!(run("copy", "locked.txt"), there("Unreadable"));
        assert_eq!(run("list", "locked"), there("Unreadable"));
        assert_eq!(run("write", "locked.txt"), there("Unreadable"));
        assert_eq!(run("append", "locked.txt"), there("Unreadable"));
        assert_eq!(run("copy_to", "locked.txt"), there("Unreadable"));
    }

    let open = fs::Permissions::from_mode(0o755);
    fs::set_permissions(output.join("locked.txt"), open.clone()).ok();
    fs::set_permissions(output.join("locked"), open).ok();
    fs::remove_dir_all(output).ok();
}

/// StdioFiles never cuts a path short: one longer than it can pass on, or
/// with a NUL byte in it, is not there and can't be written, even when the
/// file it would be cut to is. An argument longer than a string, or more
/// arguments than a list holds, stop the program.
#[test]
fn fails_instead_of_cutting_paths_and_arguments_short() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/paths");
    let output = generate(&source, "test", "paths");

    let built = compile(
        &output,
        &[
            "croft_runtime.c",
            "croft_files.c",
            "program.c",
            "-o",
            "program",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let cut = "a".repeat(255);
    fs::write(output.join("a"), "kept").expect("a file");
    fs::write(output.join(&cut), "kept").expect("a file");

    let run = |arguments: &[String]| {
        std::process::Command::new(output.join("program"))
            .args(arguments)
            .current_dir(&output)
            .output()
            .expect("it runs")
    };

    let fits = run(&["b".repeat(20)]);
    assert_eq!(String::from_utf8_lossy(&fits.stdout), "written\n");
    assert_eq!(fits.status.code(), Some(0));

    let with_nul = run(&[]);
    assert_eq!(
        String::from_utf8_lossy(&with_nul.stderr),
        "std.files.Unreadable\n"
    );
    assert_eq!(with_nul.status.code(), Some(1));

    let too_long = run(&["a".repeat(300)]);
    assert_eq!(
        String::from_utf8_lossy(&too_long.stderr),
        "std.files.Unreadable\n"
    );
    assert_eq!(too_long.status.code(), Some(1));

    assert_eq!(fs::read_to_string(output.join("a")).unwrap(), "kept");
    assert_eq!(fs::read_to_string(output.join(&cut)).unwrap(), "kept");

    let long_argument = run(&["c".repeat(301)]);
    assert_eq!(
        String::from_utf8_lossy(&long_argument.stderr),
        "an argument is longer than a string can hold\n"
    );
    assert_eq!(long_argument.status.code(), Some(1));

    let many: Vec<String> = (0..17).map(|index| format!("{index}.txt")).collect();
    let too_many = run(&many);
    assert_eq!(
        String::from_utf8_lossy(&too_many.stderr),
        "there are more arguments than a list can hold\n"
    );
    assert_eq!(too_many.status.code(), Some(1));

    fs::remove_dir_all(output).ok();
}

/// `Files.write` never replaces a file already at its temporary name,
/// writes through a symbolic link to the file it points to, leaving the
/// link, and keeps the old file's permissions.
#[cfg(unix)]
#[test]
fn writes_files_safely_beside_others() {
    use std::os::unix::fs::{symlink, PermissionsExt};

    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/written_files");
    let output = generate(&source, "test", "written_files");

    let built = compile(
        &output,
        &[
            "croft_runtime.c",
            "croft_files.c",
            "program.c",
            "-o",
            "program",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    // A known umask, so a new file's permissions and a lost 0666 show.
    let run = |path: &str| {
        let ran = std::process::Command::new("sh")
            .args(["-c", &format!("umask 022; exec ./program {path} new")])
            .current_dir(&output)
            .output()
            .expect("it runs");

        (
            String::from_utf8_lossy(&ran.stdout).into_owned(),
            String::from_utf8_lossy(&ran.stderr).into_owned(),
        )
    };

    let written = ("written\n".to_string(), String::new());
    let read = |name: &str| fs::read_to_string(output.join(name)).expect("a file");
    let mode = |name: &str| {
        fs::metadata(output.join(name))
            .expect("a file")
            .permissions()
            .mode()
            & 0o777
    };

    fs::write(output.join("note.txt"), "old").expect("a file");
    fs::write(output.join("note.tx~"), "mine").expect("a file");
    assert_eq!(
        run("note.txt"),
        (String::new(), "std.files.Unreadable\n".to_string())
    );
    assert_eq!(read("note.txt"), "old");
    assert_eq!(read("note.tx~"), "mine");

    fs::write(output.join("real.txt"), "old").expect("a file");
    symlink("real.txt", output.join("link.txt")).expect("a link");
    assert_eq!(run("link.txt"), written);
    assert!(fs::symlink_metadata(output.join("link.txt"))
        .expect("the link")
        .file_type()
        .is_symlink());
    assert_eq!(read("real.txt"), "new");
    assert!(!output.join("link.tx~").exists());
    assert!(!output.join("real.tx~").exists());

    symlink("gone.txt", output.join("dangling.txt")).expect("a link");
    assert_eq!(
        run("dangling.txt"),
        (String::new(), "std.files.NotFound\n".to_string())
    );
    assert!(!output.join("gone.txt").exists());
    assert!(fs::symlink_metadata(output.join("dangling.txt")).is_ok());

    for kept in [0o600, 0o666] {
        fs::write(output.join("secret.txt"), "old").expect("a file");
        fs::set_permissions(output.join("secret.txt"), fs::Permissions::from_mode(kept))
            .expect("permissions");
        assert_eq!(run("secret.txt"), written);
        assert_eq!(read("secret.txt"), "new");
        assert_eq!(mode("secret.txt"), kept);
    }

    assert_eq!(run("fresh.txt"), written);
    assert_eq!(mode("fresh.txt"), 0o644);
    fs::remove_dir_all(output).ok();
}

/// `Files.copy` leaves a file copied onto itself as it was, through any
/// path, link or hard link to it, refuses a folder before it makes or
/// changes anything at the copy's path, and writes a temporary file first,
/// so a copy that fails part way leaves the file it would replace as it
/// was. It writes through a symbolic link, leaving the link, and keeps the
/// old file's permissions.
#[cfg(unix)]
#[test]
fn copies_files_safely_onto_others() {
    use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};

    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/copied_files");
    let output = generate(&source, "test", "copied_files");

    let built = compile(
        &output,
        &[
            "croft_runtime.c",
            "croft_files.c",
            "program.c",
            "-o",
            "program",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    // The shell ignores the signal a write past the limit sends, so the
    // write fails instead, and a known umask shows a new file's permissions.
    let run_limited = |limit: &str, from: &str, to: &str| {
        let ran = std::process::Command::new("sh")
            .args([
                "-c",
                &format!("trap '' XFSZ; ulimit -f {limit}; umask 022; exec ./program {from} {to}"),
            ])
            .current_dir(&output)
            .output()
            .expect("it runs");

        (
            String::from_utf8_lossy(&ran.stdout).into_owned(),
            String::from_utf8_lossy(&ran.stderr).into_owned(),
        )
    };

    let run = |from: &str, to: &str| run_limited("unlimited", from, to);
    let copied = ("copied\n".to_string(), String::new());
    let failed = |error: &str| (String::new(), format!("std.files.{error}\n"));
    let read = |name: &str| fs::read_to_string(output.join(name)).expect("a file");
    let mode = |name: &str| {
        fs::metadata(output.join(name))
            .expect("a file")
            .permissions()
            .mode()
            & 0o777
    };

    fs::write(output.join("kept.txt"), "kept").expect("a file");
    fs::hard_link(output.join("kept.txt"), output.join("hard.txt")).expect("a hard link");
    symlink("kept.txt", output.join("link.txt")).expect("a link");

    for to in ["kept.txt", "./kept.txt", "hard.txt", "link.txt"] {
        assert_eq!(run("kept.txt", to), copied, "onto {to}");
        assert_eq!(read("kept.txt"), "kept", "onto {to}");
    }

    assert_eq!(run("link.txt", "kept.txt"), copied);
    assert_eq!(read("kept.txt"), "kept");
    assert_eq!(
        fs::metadata(output.join("kept.txt")).expect("a file").ino(),
        fs::metadata(output.join("hard.txt")).expect("a file").ino()
    );

    fs::create_dir(output.join("folder")).expect("a folder");
    assert_eq!(run("folder", "made.txt"), failed("Unreadable"));
    assert!(!output.join("made.txt").exists());
    fs::write(output.join("old.txt"), "old").expect("a file");
    assert_eq!(run("folder", "old.txt"), failed("Unreadable"));
    assert_eq!(read("old.txt"), "old");

    assert_eq!(run_limited("0", "kept.txt", "old.txt"), failed("NoRoom"));
    assert_eq!(read("old.txt"), "old");

    fs::write(output.join("real.txt"), "old").expect("a file");
    symlink("real.txt", output.join("to_real.txt")).expect("a link");
    assert_eq!(run("kept.txt", "to_real.txt"), copied);
    assert!(fs::symlink_metadata(output.join("to_real.txt"))
        .expect("the link")
        .file_type()
        .is_symlink());
    assert_eq!(read("real.txt"), "kept");

    fs::write(output.join("secret.txt"), "old").expect("a file");
    fs::set_permissions(output.join("secret.txt"), fs::Permissions::from_mode(0o600))
        .expect("permissions");
    assert_eq!(run("kept.txt", "secret.txt"), copied);
    assert_eq!(read("secret.txt"), "kept");
    assert_eq!(mode("secret.txt"), 0o600);

    assert_eq!(run("kept.txt", "fresh.txt"), copied);
    assert_eq!(read("fresh.txt"), "kept");
    assert_eq!(mode("fresh.txt"), 0o644);

    let mut names: Vec<String> = fs::read_dir(&output)
        .expect("the folder")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| name.ends_with('~') || name.ends_with('!'))
        .collect();

    names.sort();

    assert!(names.is_empty(), "temporary files left: {names:?}");
    fs::remove_dir_all(output).ok();
}

#[test]
fn makes_an_instance_of_each_generic_for_each_type() {
    run_program("generics");
}

/// A service in another context uses generics declared in a context, whose
/// instances are made in that context.
#[test]
fn makes_instances_a_service_in_another_context_uses() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/called_generics");
    let output = generate(&source, "test", "called_generics");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(String::from_utf8_lossy(&ran.stdout), "4\n7\na\n5\n42\n");
    fs::remove_dir_all(output).ok();
}

/// Generic values filled with types imported from another context are made,
/// copied, matched, nested and passed between contexts.
#[test]
fn makes_instances_of_types_imported_from_another_context() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/imported_generics");
    let output = generate(&source, "test", "imported_generics");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(String::from_utf8_lossy(&ran.stdout), "19\n5\n8\n");
    fs::remove_dir_all(output).ok();
}

/// Another context uses generics whose bodies use names their own context
/// doesn't export, with its own private type as a type argument.
#[test]
fn makes_instances_another_context_uses() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/context_generics");
    let output = generate(&source, "test", "context_generics");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(String::from_utf8_lossy(&ran.stdout), "8\n9\n7\n");
    fs::remove_dir_all(output).ok();
}

/// Generic values used from other contexts and the service the program
/// starts at, each instance made once in the context that declares its
/// template.
#[test]
fn makes_one_instance_of_a_generic_value_for_the_whole_program() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/value_instances");
    let output = generate(&source, "test", "value_instances");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(String::from_utf8_lossy(&ran.stdout), "7\n3\n7\n9\n4\n");
    fs::remove_dir_all(output).ok();
}

/// Standard types are the type arguments of generic functions and values,
/// from a context and from the service the program starts at.
#[test]
fn makes_instances_for_standard_types() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/std_type_arguments");
    let output = generate(&source, "test", "std_type_arguments");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(String::from_utf8_lossy(&ran.stdout), "1\n2\n4\n");
    fs::remove_dir_all(output).ok();
}

/// Generics across contexts: templates used from their own context, another
/// that imports them and a third, filled with private, imported, standard
/// and generic types, named with a context in front, and compared, copied,
/// listed and kept in another value.
#[test]
fn uses_generics_across_contexts() {
    run_program("generic_contexts");
}

/// A list sized from its own values, such as text split into parts, a
/// literal, an item added or two lists joined, keeps every item beside a
/// smaller `Length` on another type whose lists hold the same items.
#[test]
fn keeps_lists_sized_from_their_values_beside_other_lengths() {
    run_program("lists_beside_lengths");
}

/// A result or constant with no `Length` on the strings it holds is sized
/// from its body or value, even with a `Length` on the list holding them.
#[test]
fn sizes_results_and_constants_from_their_bodies() {
    run_program("sized_from_bodies");
}

/// A constant or `let` with a `Length` on its list or map but none on the
/// strings in it has room for the strings its value holds, nested too.
#[test]
fn sizes_the_strings_in_lists_with_lengths_from_their_values() {
    run_program("long_strings_in_sized_lists");
}

/// A list parameter with no `Length` has room for every list its calls
/// pass, such as one `map` or `filter` made, in generic functions too.
#[test]
fn sizes_list_parameters_from_the_lists_passed() {
    run_program("generic_list_parameters");
}

/// Lists get room from the `Length` on a function's result and parameter,
/// not only from fields.
#[test]
fn sizes_lists_from_results_and_parameters() {
    run_program("sizes");
}

/// A service split across two files, with `calls` and an `export` for each
/// file, operations it keeps to itself, and operations called from another
/// context, in full and through an import.
#[test]
fn runs_the_operations_of_services() {
    run_program("services");
}

/// Tasks take turns, each pausing before a port call. `spawn` copies its
/// arguments, waits for a slot when every one is in use, and an operation
/// that spawns waits for its tasks wherever it returns.
#[test]
fn takes_turns_between_tasks() {
    run_program("tasks");
}

/// A check that fails inside a task ends only that task: its message is
/// printed, the other task carries on to the end, and the program then
/// exits with status 1.
#[test]
fn ends_only_the_task_whose_check_fails() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/failing_tasks");
    let output = generate(&source, "test", "failing_tasks");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .arg("one")
        .output()
        .expect("the program runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "a 1\nb 9\na 2\na done\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&ran.stderr),
        "shown: number must satisfy Range(0, 9)\n"
    );
    assert_eq!(ran.status.code(), Some(1));

    fs::remove_dir_all(output).ok();
}

/// A program that prints nothing of its own still prints a failed check on
/// the desktop. Its runtime sends z88dk's console through the ROM on a
/// Spectrum, which a program whose `Console` port prints doesn't.
#[test]
fn prints_a_failed_check_without_the_console() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/quiet_failure");
    let output = generate(&source, "test", "quiet_failure");
    let runtime = fs::read_to_string(output.join("croft_runtime.c")).expect("the runtime");

    assert!(runtime.contains("#pragma redirect fputc_cons=fputc_cons_rom_rst"));

    let printing = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/failing_tasks");
    let printing = generate(&printing, "test", "quiet_failure_printing");
    let printing_runtime =
        fs::read_to_string(printing.join("croft_runtime.c")).expect("the runtime");

    assert!(!printing_runtime.contains("#pragma"));
    fs::remove_dir_all(printing).ok();

    if !has_c_compiler() {
        return;
    }

    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("the program runs");

    assert_eq!(String::from_utf8_lossy(&ran.stdout), "");
    assert_eq!(
        String::from_utf8_lossy(&ran.stderr),
        "halved: number must satisfy Range(0, 9)\n"
    );
    assert_eq!(ran.status.code(), Some(1));

    fs::remove_dir_all(output).ok();
}

/// Tasks pass values through a channel in the order they were sent,
/// waiting while it's full or empty, and get None once no task is left
/// that could send. Code outside a task sends and receives too.
#[test]
fn passes_values_through_channels() {
    run_program("channels");
}

/// A send to a full channel with no task left that could take from it
/// stops the program, naming the channel.
#[test]
fn stops_on_a_full_channel_nothing_takes_from() {
    if !has_c_compiler() {
        return;
    }

    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/channels");
    let output = generate(&folder, "full", "channels_full");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(ran.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&ran.stderr),
        "channel `orders` is full and no task is left that can take from it\n"
    );

    fs::remove_dir_all(output).ok();
}

/// A field left out of a record or an error holds its starting value.
#[test]
fn fills_in_starting_values() {
    run_program("starting_values");
}

/// `with` changes only the fields it names: every other field keeps the
/// value it was copied with, not its starting value, on values, nested
/// values, generic instances and values made by functions, and a value's
/// invariant still holds.
#[test]
fn with_keeps_the_fields_it_leaves_out() {
    run_program("with_keeps_fields");
}

/// An error's fields read with `.` and changed with `with`, as any value's.
#[test]
fn reads_and_changes_error_fields() {
    run_program("error_fields");
}

/// `Ok(...)`, `Err(...)`, `Some(...)` and a variant's brackets holding a
/// variant to match, with its own fields bound, tried in order.
#[test]
fn matches_variants_inside_variants() {
    run_program("nested_patterns");
}

/// Whole numbers as patterns, on an `Int`, on one whose `Range` has an arm
/// for every number, and inside `Some(...)`, a variant's brackets and an
/// error's braces.
#[test]
fn matches_whole_numbers() {
    run_program("number_patterns");
}

/// A `match` whose arms each give back a constant gives the same answers
/// read from a table: strings, whole numbers, `Bool`s and variants, on an
/// enum, on one that takes in another's variants, and on an `Int` with
/// gaps, numbers below 0 and numbers past the arms.
#[test]
fn matches_constants_from_tables() {
    run_program("match_tables");
}

/// Those matches are written as a lookup in a table, tested first only
/// where the subject can be past the numbers the arms name, and a match
/// with three arms or numbers far apart stays a chain of tests.
#[test]
fn writes_matches_of_constants_as_tables() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/match_tables");
    let output = generate(&source, "test", "match_table_shapes");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c is written");

    let body = |name: &str| {
        let start = (program.find(&format!("\nvoid depot_{name}(")))
            .unwrap_or_else(|| panic!("`{name}` is written"));
        let end = program[start + 1..].find("\n}\n").expect("it ends") + start + 1;

        program[start..end].to_string()
    };

    let label = body("label");
    assert!(
        label.contains("static const char *const croft_table[10] = {")
            && label.contains("croft_string_set(croft_table[p_crate], CROFT_OUT((*out)));")
            && !label.contains("if ("),
        "{label}"
    );

    let price = body("price");
    assert!(
        price.contains("static const croft_int croft_table[8] = {")
            && price.contains("70000L, -3, 12, 4, 9, 9, 9, 0")
            && price.contains("(*out) = croft_table[p_crate - 1];")
            && price.contains("if (p_crate >= 1 && p_crate <= 8) {"),
        "{price}"
    );

    // Every variant the arms name gives back `true`, so only the test is left.
    let sour = body("sour");
    assert!(
        !sour.contains("croft_table") && sour.contains("if (p_crate >= 2 && p_crate <= 5) {"),
        "{sour}"
    );

    assert!(body("turned").contains("static const depot_Heading croft_table[4] = {"));
    assert!(body("steps").contains("(*out) = croft_table[p_move];"));

    let crate_at = body("crate_at");
    assert!(
        crate_at.contains("if ((unsigned long) p_n <= 8UL) {")
            && crate_at.contains("(*out) = croft_table[(int) p_n];"),
        "{crate_at}"
    );

    let shelf = body("shelf");
    assert!(
        shelf.contains("11, 12, 99, 14, 15, 99, 17")
            && shelf.contains("croft_table[(int) p_n - 1]"),
        "{shelf}"
    );

    assert!(body("tilt").contains("croft_table[v_n + 2]"));

    let dock = body("dock");
    assert!(
        dock.contains("(*out) = croft_table[v_bay - 1];") && !dock.contains("if ("),
        "{dock}"
    );

    for chain in ["few", "far"] {
        let chain = body(chain);
        assert!(
            !chain.contains("croft_table") && chain.contains("else if ("),
            "{chain}"
        );
    }

    fs::remove_dir_all(output).ok();
}

/// A value of an included enum keeps its variant wherever it becomes the
/// enum that includes it, which numbers its variants another way: results,
/// arguments, `let`s, fields, list items, `match` arms, `Some`, `Ok` and
/// `==`, with fields kept, and an error enum's own variant passed up.
#[test]
fn keeps_variants_of_included_enums() {
    run_program("included_enums");
}

/// An error with a field that holds another error, an enum that includes
/// errors or an enum of errors, and two deep: built, read with `.`,
/// changed with `with`, matched inside patterns and passed up.
#[test]
fn keeps_errors_in_the_fields_of_errors() {
    run_program("error_fields_of_errors");
}

/// A whole-number field whose `Range` fits a `croft_u8` or `croft_u16` is
/// checked against that `Range` before a value is cut down to fit, however
/// the field is filled: 356 cut down to a `croft_u8` would be 100 and pass.
#[test]
fn checks_narrow_fields_before_cutting_values_down() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/narrow_fields");
    let output = generate(&source, "test", "narrow_fields");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |argument: &str| {
        let ran = std::process::Command::new(output.join("program"))
            .arg(argument)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    assert_eq!(run("none"), (Some(0), String::new()));

    let cases = [
        ("literal", "Pos: y must satisfy Range(0, 100)"),
        ("with", "Pos: y must satisfy Range(0, 100)"),
        ("single", "Level: value must satisfy Range(0, 1000)"),
        ("board", "Board: points must satisfy Range(0, 100)"),
        ("board_with", "Board: points must satisfy Range(0, 100)"),
        ("piece", "Piece: size must satisfy Range(0, 100)"),
    ];

    for (argument, message) in cases {
        assert_eq!(
            run(argument),
            (Some(1), message.to_string()),
            "filling a field by {argument}"
        );
    }

    fs::remove_dir_all(output).ok();
}

/// A constraint on a type argument keeps what the type holds in its own
/// size, on a field, a parameter, a result, a `let` and a generic value's
/// instance, so nothing longer than a string with no `Length` is cut short.
#[test]
fn keeps_what_a_type_holds_in_the_size_its_arguments_give() {
    run_program("type_argument_constraints");

    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/type_argument_constraints");
    let output = generate(&source, "test", "type_argument_constraints_c");
    let header = fs::read_to_string(output.join("program.h")).expect("program.h");

    assert!(
        header.contains("    croft_map_text_16_text_120 headers;"),
        "{header}"
    );
    assert!(
        header.contains("    croft_list3_text_40 names;"),
        "{header}"
    );
    assert!(
        header.contains("} visitors_Pair_String_Length_0_50_Int;"),
        "{header}"
    );

    fs::remove_dir_all(output).ok();
}

/// Functions held as values of a signature, named or written as lambdas,
/// in a constant, a field, a variant, a list and a parameter, and called
/// through each. Every function that fits a signature is written with the
/// signature's C type, so one pointer type calls them all.
#[test]
fn calls_functions_held_as_values() {
    run_program("signatures");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/signatures");
    let output = generate(&source, "test", "signatures_c");
    let header = fs::read_to_string(output.join("program.h")).expect("program.h");

    assert!(
        header.contains("typedef void (*ferries_Fare)(croft_int p_miles, croft_int *out);"),
        "{header}"
    );
    assert!(
        header.contains("void ferries_hello(croft_string_view p_name, croft_text_40 *out);"),
        "{header}"
    );
    assert!(header.contains("    ferries_Fare fare;"), "{header}");

    fs::remove_dir_all(output).ok();
}

/// A function makes its result where the caller wants it, but never in a
/// place one of its arguments reads from, so `set pair = swapped(pair)`
/// and a record that reads the variable it's set into come out right.
#[test]
fn makes_results_where_they_are_wanted() {
    run_program("results_in_place");
}

/// Values put in strings, `"Hello, {name}"`, come out as `+` and
/// `to_string` would make them: every kind of number, text, calls, fields,
/// sums, a string with braces of its own inside, escaped braces, escaped
/// quotes and a string written over several lines.
#[test]
fn puts_values_in_strings() {
    run_program("interpolation");
}

/// Values written as their format codes say: widths, fills, alignment,
/// signs, zeros after the sign, hexadecimal and binary, places on a
/// `Float`, text cut short, `format`, and a `:` inside a call, a record or
/// a map that doesn't start any codes.
#[test]
fn writes_values_as_their_format_codes_say() {
    run_program("format_codes");
}

/// What C's printf writes for each number and codes `format_floats` prints,
/// line by line.
const PRINTF_FLOATS: &str = r#"#include <float.h>
#include <stdio.h>

int main(void)
{
    printf("%.9f\n", -0.1690751638);
    printf("%.9f\n", -0.169059907);
    printf("%.9f\n", 1.274224153);
    printf("%20.9f\n", -0.1690751638);
    printf("%015.9f\n", -0.1690751638);
    printf("%+.9f\n", 1.274224153);
    printf("%+015.3f\n", 1.274224153);
    printf("%.0f\n", 0.0);
    printf("%.3f\n", 0.0);
    printf("%.2f\n", 0.0 * -1.0);
    printf("%.0f\n", 2.5);
    printf("%.0f\n", 3.5);
    printf("%.2f\n", 0.125);
    printf("%.2f\n", 0.375);
    printf("%.2f\n", 1.005);
    printf("%.2f\n", 2.675);
    printf("%.17f\n", 1.0 / 3.0);
    printf("%.16f\n", 2.0 / 3.0);
    printf("%.3f\n", 123456.789);
    printf("%.17f\n", 0.000000001);
    printf("%.0f\n", 0.5);
    printf("%.0f\n", -0.5);
    printf("%.1f\n", 10000000000000000000000.0);
    printf("%.2f\n", DBL_MAX);
    printf("%.17f\n", -DBL_MAX);
    printf("%.0f\n", -DBL_MAX);
    return 0;
}
"#;

/// A `Float` with places is written exactly as C's printf writes it with
/// `%.Nf`, rounding and all, with a width, a `+` and zeros too, up to the
/// largest a `Float` can be, whose 328 characters are the longest places
/// can give.
#[test]
fn writes_floats_with_places_as_printf_does() {
    let Some(printed) = printed_beside_printf("format_floats", PRINTF_FLOATS) else {
        return;
    };

    assert_eq!(printed.lines().count(), 26);
    assert_eq!(printed.lines().map(str::len).max(), Some(328));
}

/// What C's printf writes for each literal `format_exponents` prints, line
/// by line, written in C just as it is in Croft.
const PRINTF_EXPONENTS: &str = r#"#include <stdio.h>

int main(void)
{
    printf("%.17f\n", 1.66007664274403694e-03);
    printf("%.17f\n", 4.84143144246472090e+00);
    printf("%.17f\n", 9.54791938424326609e-04 * 3.94784176043574344e+01);
    printf("%.17f\n", -1.16032004402742839e+00 * 365.24);
    printf("%.1f\n", 6.02E23);
    printf("%.0f\n", 1e9);
    printf("%.3f\n", 2.5e+00);
    printf("%.4f\n", 1000.5e-2);
    printf("%.17f\n", 1.5e-3);
    printf("%.0f\n", 1.7976931348623157e308);
    printf("%.17f\n", 4.9e-324 * 1e300);
    printf("%.2f\n", 0e5);
    return 0;
}
"#;

/// A `Float` written with an exponent is the number C reads from the same
/// literal: the nbody constants keep every digit, and a capital `E`, a `+`,
/// no point and `_` in the digits each give what C gives.
#[test]
fn reads_exponents_as_c_does() {
    let Some(printed) = printed_beside_printf("format_exponents", PRINTF_EXPONENTS) else {
        return;
    };

    assert_eq!(printed.lines().count(), 12);
    assert_eq!(printed.lines().next(), Some("0.00166007664274404"));
}

/// What the test program `name` prints, once it's checked to be the same
/// as what the C program `printf` prints, or `None` with no C compiler.
fn printed_beside_printf(name: &str, printf: &str) -> Option<String> {
    if !has_c_compiler() {
        return None;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/programs")
        .join(name);
    let output = generate(&source, "test", name);
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    fs::write(output.join("printf.c"), printf).expect("the C is written");
    let printf = compile(&output, &["printf.c", "-o", "printf"]);

    assert!(
        printf.status.success(),
        "{}",
        String::from_utf8_lossy(&printf.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");
    let expected = std::process::Command::new(output.join("printf"))
        .output()
        .expect("printf runs");

    let printed = String::from_utf8_lossy(&ran.stdout).into_owned();

    assert_eq!(printed, String::from_utf8_lossy(&expected.stdout));
    fs::remove_dir_all(output).ok();

    Some(printed)
}

/// Constants made from other constants are set after them, whatever their
/// names: joined strings, a string with a constant put in it, a list of
/// records naming a constant, a constant a function makes from another,
/// and one reading a constant of another context.
#[test]
fn sets_constants_after_those_they_read() {
    run_program("constant_order");
}

/// The constants a target sets in croft.toml have its values when the
/// program runs, and so does one worked out from them, with the `Range` it
/// gives a parameter.
#[test]
fn gives_constants_the_values_the_target_sets() {
    run_program("target_constants");
}

/// Text longer than the 509 characters C90 compilers must take in one
/// string literal builds under `-pedantic` and keeps every byte: a page over
/// several lines, a constant, text around values, a `match` answer, `==` on
/// strings and lists, and text past ASCII.
#[test]
fn keeps_text_longer_than_one_c_literal() {
    run_program("long_text");
}

/// Items longer than a string with no `Length` holds keep all of it: what
/// `map` gives back has room for what its lambda makes, put together in
/// the lambda or from a function's result, and each part `split` gives
/// has room for the whole text it comes from.
#[test]
fn keeps_long_items_of_map_and_split() {
    run_program("long_items");
}

/// Large values are copied only as far as they're in use: records,
/// options, results, enum variants, lists and maps come out the same as
/// they went in, through a copy function for each type that needs one.
#[test]
fn copies_large_values_in_parts() {
    run_program("copied_in_parts");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/copied_in_parts");
    let output = generate(&source, "test", "copied_in_parts_c");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    for copy in [
        "croft_copy_parts_Note",
        "croft_copy_option_parts_Note",
        "croft_copy_parts_Message",
    ] {
        assert!(
            program.contains(&format!("void {copy}(")),
            "{copy} is missing"
        );
    }

    fs::remove_dir_all(output).ok();
}

/// A named signature written in a service holds operations of other
/// services, which call their own ports, and lambdas that call services;
/// in C it's a pointer to a function, as any other is.
#[test]
fn calls_operations_held_as_values() {
    run_program("service_signatures");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/service_signatures");
    let output = generate(&source, "test", "service_signatures_c");
    let header = fs::read_to_string(output.join("program.h")).expect("program.h");

    assert!(
        header.contains(
            "typedef void (*park_Handler)(const park_DinosaurId *p_id, croft_string *out);"
        ),
        "{header}"
    );

    fs::remove_dir_all(output).ok();
}

/// A list of a named signature that takes a `Next` runs as a chain: each
/// function is given the rest as a `const croft_next *`, and one C function
/// for each chain's named signature runs the next item or the chain's end,
/// passing the values along as they came.
#[test]
fn runs_lists_as_chains() {
    run_program("chains");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/chains");
    let output = generate(&source, "test", "chains_c");
    let header = fs::read_to_string(output.join("program.h")).expect("program.h");

    assert!(
        header.contains(
            "void shop_noted(const shop_Order *p_order, const croft_next *p_next, croft_result_int_error *out);"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "void shop_Weigh_next(croft_string_view p_given0, croft_int p_given1, const croft_next *p_chain, croft_int *out);"
        ),
        "{header}"
    );

    fs::remove_dir_all(output).ok();
}

/// A lambda given as a value that reads names from around it copies them
/// into the value, which for a named signature with closures is a struct of
/// the function and room for the largest closure's copies. A named function
/// given as one is called through a function that takes the copies first.
#[test]
fn copies_what_closures_read() {
    run_program("closures");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/closures");
    let output = generate(&source, "test", "closures_c");
    let header = fs::read_to_string(output.join("program.h")).expect("program.h");

    assert!(
        header.contains(
            "    void (*call)(const void *p_captured, croft_string_view p_name, croft_text_80 *out);"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "void greet_hello_as_greet_Greeting(const void *p_captured, croft_string_view p_name, croft_text_80 *out);"
        ),
        "{header}"
    );
    assert!(header.contains("    croft_text_20 greeting;"), "{header}");

    fs::remove_dir_all(output).ok();
}

/// A value that breaks a type argument's constraint while the program runs
/// stops it, with a message that says which part of the place broke it.
#[test]
fn checks_what_a_type_holds_against_its_arguments_constraints() {
    if !has_c_compiler() {
        return;
    }

    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/type_argument_constraints");
    let output = generate(&source, "test", "type_argument_constraints_broken");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |argument: &str| {
        let ran = std::process::Command::new(output.join("program"))
            .arg(argument)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    assert_eq!(run("none"), (Some(0), String::new()));

    let cases = [
        ("field", "Visitor: seat: its value must satisfy Range(1, 9)"),
        (
            "key",
            "Visitor: headers: each key must satisfy Length(1, 16)",
        ),
        (
            "let",
            "run: let short: each item must satisfy Length(2, 70)",
        ),
    ];

    for (argument, message) in cases {
        assert_eq!(
            run(argument),
            (Some(1), message.to_string()),
            "breaking it by {argument}"
        );
    }

    // Longer than the parameter's items have room for: cut short, and stopped.
    let (code, _) = run("parameter");
    assert_eq!(code, Some(1));

    fs::remove_dir_all(output).ok();
}

/// A constraint whose body is one line, with arithmetic and comparisons a C
/// `int` holds, is written straight into each check that uses it, with no
/// function of its own. One with more lines, or with wider numbers, stays a
/// function that its checks call.
#[test]
fn writes_a_one_line_constraint_into_its_check() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/constraints");
    let output = generate(&source, "test", "constraint_lines");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");
    let check = function_body(&program, "void croft_check_clinic_Dosage(");

    assert!(
        check.contains(
            "CROFT_CHECK(((*p_value).least <= (*p_value).most), \"Dosage must satisfy Ordered\");"
        ),
        "{check}"
    );
    assert!(check.contains("clinic_Gentle(&(*p_value), &t);"), "{check}");
    assert!(!program.contains("clinic_Ordered("), "{program}");

    // Comparing two whole `croft_int`s costs more at each use than a call.
    let span = function_body(&program, "void clinic_span(");
    assert!(
        span.contains("clinic_AtLeast(p_high, p_low, &t);"),
        "{span}"
    );

    fs::remove_dir_all(output).ok();
}

/// Each broken constraint stops the program with a message naming it.
#[test]
fn checks_rules_in_every_build_by_default() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/constraints");
    let output = generate(&source, "test", "constraints");

    // No flags: every build checks its constraints.
    let checked = compile(&output, &["croft_runtime.c", "program.c", "-o", "checked"]);

    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );

    let run = |program: &str, argument: &str| {
        let ran = std::process::Command::new(output.join(program))
            .arg(argument)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    assert_eq!(run("checked", "none"), (Some(0), String::new()));

    assert_eq!(
        run("checked", "argument"),
        (
            Some(1),
            "heal: amount must satisfy Range(1, 50)".to_string()
        )
    );

    assert_eq!(
        run("checked", "result"),
        (Some(1), "half: the result must satisfy Even".to_string())
    );

    assert_eq!(
        run("checked", "field"),
        (
            Some(1),
            "Dose: amount must satisfy Range(1, 50)".to_string()
        )
    );

    assert_eq!(
        run("checked", "error"),
        (
            Some(1),
            "Overdose: amount must satisfy Range(1, 50)".to_string()
        )
    );

    assert_eq!(
        run("checked", "error_with"),
        (
            Some(1),
            "Overdose: amount must satisfy Range(1, 50)".to_string()
        )
    );

    assert_eq!(
        run("checked", "variant"),
        (
            Some(1),
            "Remedy.Pills: count must satisfy Range(1, 9)".to_string()
        )
    );

    assert_eq!(
        run("checked", "variant_plain"),
        (
            Some(1),
            "Remedy.Pills: count must satisfy Range(1, 9)".to_string()
        )
    );

    assert_eq!(
        run("checked", "variant_text"),
        (
            Some(1),
            "Remedy.Pills: label must satisfy Length(1, 8)".to_string()
        )
    );

    assert_eq!(
        run("checked", "variant_some"),
        (
            Some(1),
            "Remedy.Pills: count must satisfy Range(1, 9)".to_string()
        )
    );

    assert_eq!(
        run("checked", "variant_argument"),
        (
            Some(1),
            "Remedy.Pills: count must satisfy Range(1, 9)".to_string()
        )
    );

    assert_eq!(
        run("checked", "variant_error"),
        (
            Some(1),
            "Shortfall.Missing: doses must satisfy Range(1, MOST_DOSES)".to_string()
        )
    );

    assert_eq!(
        run("checked", "variant_included"),
        (
            Some(1),
            "Overdose: amount must satisfy Range(1, 50)".to_string()
        )
    );

    assert_eq!(
        run("checked", "invariant"),
        (Some(1), "Dosage must satisfy Ordered".to_string())
    );

    assert_eq!(
        run("checked", "with"),
        (Some(1), "Dosage must satisfy Ordered".to_string())
    );

    assert_eq!(
        run("checked", "each"),
        (
            Some(1),
            "count: numbers: each item must satisfy Even".to_string()
        )
    );

    assert_eq!(
        run("checked", "contract"),
        (
            Some(1),
            "move_bed: to must satisfy Differs(from)".to_string()
        )
    );

    assert_eq!(
        run("checked", "score"),
        (
            Some(1),
            "Score: value must satisfy Range(0, 999)".to_string()
        )
    );

    assert_eq!(
        run("checked", "pay"),
        (
            Some(1),
            "pay: amount must satisfy Range(0.01, 99.99)".to_string()
        )
    );

    assert_eq!(
        run("checked", "between"),
        (
            Some(1),
            "span: middle must satisfy Range(low, high)".to_string()
        )
    );

    assert_eq!(
        run("checked", "backwards"),
        (Some(1), "span: high must satisfy AtLeast(low)".to_string())
    );

    assert_eq!(
        run("checked", "shift"),
        (Some(1), "shift by less than 0 or more than 31".to_string())
    );

    assert_eq!(
        run("checked", "folded"),
        (Some(1), "shift by less than 0 or more than 31".to_string())
    );

    assert_eq!(
        run("checked", "name"),
        (
            Some(1),
            "Patient: name is longer than 8 characters".to_string()
        )
    );

    // Joined text is kept in a size of its own, however long.
    assert_eq!(run("checked", "join"), (Some(0), String::new()));

    assert_eq!(
        run("checked", "let"),
        (
            Some(1),
            "run: let doses must satisfy Length(0, 3)".to_string()
        )
    );
    assert_eq!(
        run("checked", "full"),
        (
            Some(1),
            "run: let few must satisfy Length(0, 8)".to_string()
        )
    );

    assert_eq!(
        run("checked", "port"),
        (
            Some(1),
            "dispense: amount must satisfy Range(1, 50)".to_string()
        )
    );

    assert_eq!(
        run("checked", "port_each"),
        (
            Some(1),
            "dispense: doses: each item must satisfy Even".to_string()
        )
    );

    assert_eq!(
        run("checked", "port_result"),
        (
            Some(1),
            "dispense: the result must satisfy Range(0, 52)".to_string()
        )
    );

    fs::remove_dir_all(output).ok();
}

/// A `Bytes` field holds what its own `Length` says, however long a
/// `Length` elsewhere is, shorter or longer than the shared size. A longer
/// value going into one stops the program, naming the field. A `let` that
/// `set` changes keeps its inferred size instead.
#[test]
fn keeps_bytes_fields_in_their_own_length() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/unbounded_bytes");
    let output = generate(&source, "test", "unbounded_bytes");

    let header = fs::read_to_string(output.join("program.h")).expect("program.h");
    assert!(header.contains("    croft_bytes_300 body;"), "{header}");
    assert!(header.contains("    croft_bytes_8 body;"), "{header}");

    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |folder: &Path, argument: &str| {
        let ran = std::process::Command::new(folder.join("program"))
            .arg(argument)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    let stopped = (Some(1), "Packet: body holds at most 8 bytes".to_string());
    assert_eq!(run(&output, "none"), (Some(0), String::new()));
    assert_eq!(run(&output, "long"), stopped);
    assert_eq!(run(&output, "set"), (Some(0), String::new()));

    fs::remove_dir_all(output).ok();
}

/// An index at either end of `Int` reads nothing from `Bytes`. The bounds
/// checks never add to the index, so `-ftrapv`, which stops a program on any
/// signed overflow, never fires.
#[test]
fn reads_nothing_at_the_ends_of_int() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/byte_index_ends");
    let output = generate(&source, "test", "byte_index_ends");
    let built = compile(
        &output,
        &["-ftrapv", "croft_runtime.c", "program.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    for index in ["2147483647", "2147483646", "-2147483648", "4"] {
        let ran = std::process::Command::new(output.join("program"))
            .arg(index)
            .output()
            .expect("it runs");

        assert_eq!(
            (
                ran.status.code(),
                String::from_utf8_lossy(&ran.stderr).trim()
            ),
            (Some(0), ""),
            "at {index}"
        );
    }

    fs::remove_dir_all(output).ok();
}

/// A string field holds what its own `Length` says, however long a
/// `Length` elsewhere is, shorter or longer than the shared size. A longer
/// value going into one stops the program, naming the field. A `let` that
/// `set` changes keeps its inferred size instead.
#[test]
fn keeps_string_fields_in_their_own_length() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/unbounded_strings");
    let output = generate(&source, "test", "unbounded_strings");

    let header = fs::read_to_string(output.join("program.h")).expect("program.h");
    assert!(header.contains("    croft_text_300 text;"), "{header}");
    assert!(header.contains("    croft_text_8 text;"), "{header}");

    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |folder: &Path, argument: &str| {
        let ran = std::process::Command::new(folder.join("program"))
            .arg(argument)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    let stopped = (
        Some(1),
        "Note: text is longer than 8 characters".to_string(),
    );
    assert_eq!(run(&output, "none"), (Some(0), String::new()));
    assert_eq!(run(&output, "long"), stopped);
    assert_eq!(run(&output, "set"), (Some(0), String::new()));

    fs::remove_dir_all(output).ok();
}

/// std.http's URL takes up to 1024 characters, but is borrowed for the call,
/// so every other string, the headers of a `Response` among them, keeps the
/// target's `strings_length`.
#[test]
fn keeps_strings_short_beside_a_long_url() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/http");
    let output = generate(&source, "test", "http_strings");

    let runtime = fs::read_to_string(output.join("croft.h")).expect("croft.h");
    assert!(
        runtime.contains("#define CROFT_STRING_CAPACITY 32"),
        "{runtime}"
    );

    let header = fs::read_to_string(output.join("program.h")).expect("program.h");
    assert!(!header.contains("croft_text_1024"), "{header}");
    assert!(header.contains("void std_curl_http_get(croft_string_view p_url,"));

    fs::remove_dir_all(output).ok();
}

#[test]
fn stops_with_the_error_when_the_domain_fails() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/failing");
    let output = generate(&source, "test", "failing");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("the program runs");

    assert_eq!(ran.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&ran.stderr), "shop.Closed\n");
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "");
    fs::remove_dir_all(output).ok();
}

/// `debug` writes each value to the error output as it would be written in
/// Croft, after the file, line and expression, and gives the value back.
/// A value too long for the line it starts on puts each part on a line of
/// its own: a list's ended with `,`, a record's fields with nothing.
/// `debug_stop` writes its value and stops the program.
#[test]
fn writes_out_values_with_debug() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/debug");
    let output = generate(&source, "test", "debug");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("the program runs");

    let expected = r#"debug.croft:37: dose = Dose {
    mg: 250
    name: "aspirin"
    given: true
    checked: false
}
debug.croft:32: mg * 2 = 40
debug.croft:40: price = 1.25
debug.croft:41: "say \"hi\"" = "say \"hi\""
debug.croft:42: [Remedy.Rest, Remedy.Pills(count: 2, note: "after food")] = [
    Remedy.Rest,
    Remedy.Pills(count: 2, note: "after food")
]
debug.croft:44: stock = ["sword": 1, "shield": 2]
debug.croft:46: seen = [Side.North]
debug.croft:48: none = None
debug.croft:49: Some(more) = Some(41)
debug.croft:51: lost = Err(Overdosed { mg: 9000 })
debug.croft:52: Score(5) = Score(5)
debug.croft:54: code = [0x44, 0x4E]
debug.croft:56: empty = []
debug.croft:59: [dose, stronger, other] = [
    Dose { mg: 250, name: "aspirin", given: true, checked: false },
    Dose { mg: 500, name: "aspirin", given: true, checked: false },
    Dose { mg: 250, name: "ibuprofen", given: true, checked: false }
]
debug.croft:60: given.length() = 3
"#;

    assert_eq!(String::from_utf8_lossy(&ran.stderr), expected);
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "");
    assert_eq!(ran.status.code(), Some(1));
    fs::remove_dir_all(output).ok();
}

/// Text with trigraphs, `*/`, quotes and tabs builds under `-Werror` and
/// prints as written, and a string's length counts its bytes, as the
/// program sees it when it runs.
#[test]
fn prints_text_as_written() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/escaped_text");
    let output = generate(&source, "test", "escaped_text");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    assert!(program.is_ascii(), "{program}");

    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("the program runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "a??/b and ??= and ??' done\nq\"b\\s */ end\ntab\there\ncreme brulee ??!\na/ b/\n5\ncrepe\n"
    );
    assert_eq!(ran.status.code(), Some(0));

    let longer = std::process::Command::new(output.join("program"))
        .arg("x")
        .output()
        .expect("the program runs");

    assert_eq!(longer.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&longer.stderr).trim(),
        "keep: name must satisfy Length(0, 5)"
    );
    fs::remove_dir_all(output).ok();
}

/// A target with `debug = false` can't be built while the program calls `debug`.
#[test]
fn a_target_that_turns_debug_off_is_not_built_with_one() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/debug");
    let program = support::check_program(&source);

    let error = croft_codegen::generate(&program, "release")
        .err()
        .expect("an error");

    assert_eq!(
        error,
        "debug.croft:32:3: `debug` is turned off for target `release`: take it out, or remove `debug = false` from `[target.release]`"
    );
}

/// The Snake fixture's test target plays a scripted game: the snake eats
/// two pieces of food, then runs into itself.
#[test]
fn runs_the_snake_fixture() {
    if !has_c_compiler() {
        return;
    }

    let fixture = snake();
    let output = generate(&fixture, "test", "snake_run");
    fs::copy(
        fixture.join("platform/terminal.c"),
        output.join("terminal.c"),
    )
    .unwrap();
    fs::copy(
        fixture.join("platform/terminal.h"),
        output.join("terminal.h"),
    )
    .unwrap();

    let built = compile(
        &output,
        &[
            "croft_runtime.c",
            "program.c",
            "terminal.c",
            "-o",
            "program",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("the game runs");

    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );

    let printed = String::from_utf8_lossy(&ran.stdout);

    assert!(
        printed.ends_with("\nHit itself. Final score 2\n"),
        "{printed}"
    );

    fs::remove_dir_all(output).ok();
}

/// The folder of the Snake fixture.
fn snake() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/snake")
}

#[test]
fn compiles_the_snake_fixture_for_every_target() {
    if !has_c_compiler() {
        return;
    }

    let fixture = snake();

    for target in ["test", "desktop"] {
        let output = generate(&fixture, target, "snake");
        fs::copy(
            fixture.join("platform/terminal.c"),
            output.join("terminal.c"),
        )
        .unwrap();
        fs::copy(
            fixture.join("platform/terminal.h"),
            output.join("terminal.h"),
        )
        .unwrap();

        let built = compile(
            &output,
            &["-c", "croft_runtime.c", "program.c", "terminal.c"],
        );

        assert!(
            built.status.success(),
            "{target}: {}",
            String::from_utf8_lossy(&built.stderr)
        );

        fs::remove_dir_all(output).ok();
    }
}

/// Literals and string parameters passed as borrowed views, and copied only
/// when kept.
#[test]
fn borrows_strings_passed_into_functions() {
    run_program("borrowed_strings");
}

/// A `match` of string literals writes each straight into the result, with
/// no temporary string for any arm.
#[test]
fn writes_string_literals_straight_into_results() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/borrowed_strings");
    let output = generate(&source, "test", "borrowed_strings_c");
    let c = fs::read_to_string(output.join("program.c")).expect("program.c");

    let start = c.find("void words_name_of(").expect("name_of");
    let body = &c[start..start + c[start..].find("\n}\n").expect("its end")];

    assert!(
        body.contains("croft_string_set(\"circle\", CROFT_OUT((*out)));"),
        "{body}"
    );

    assert!(!body.contains("croft_string t"), "{body}");
    assert!(c.contains("croft_string_view_from(\"square\", 6)"));

    fs::remove_dir_all(output).ok();
}

/// Two or more Bool fields packed into bits: read, set and compared.
#[test]
fn packs_bool_fields_into_bits() {
    run_program("flags");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/flags");
    let output = generate(&source, "test", "flags_c");
    let header = fs::read_to_string(output.join("program.h")).expect("program.h");

    assert!(header.contains("croft_u8 croft_flags[2];"), "{header}");
    assert!(!header.contains("croft_bool has_key;"), "{header}");

    fs::remove_dir_all(output).ok();
}

/// `croft size`: what each kept type takes and the largest frames.
#[test]
fn reports_sizes_for_a_target() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/size_hints");
    let program = support::check_program(&source);
    let report = croft_codegen::size_report(&program, "test").expect("a report");

    let note = report.types.iter().find(|ty| ty.name == "hints.Note");

    assert!(note.is_some_and(|note| note.in_memory > 0), "{report:?}");
    assert!(!report.frames.is_empty(), "{report:?}");
}

/// Strings get the room they can need, and keep their values through
/// lists, options, matches, variants and `set`.
#[test]
fn keeps_strings_in_the_size_they_can_need() {
    run_program("bounded_strings");
}

/// `split` borrows each part from the string it splits, a function gives
/// back a string as long as it can need, and a parameter's `Length` sizes
/// what is made from it.
#[test]
fn sizes_strings_from_where_they_come_from() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/bounded_strings");
    let output = generate(&source, "test", "bounded_strings_c");
    let c = fs::read_to_string(output.join("program.c")).expect("program.c");

    let start = c.find("void words_words(").expect("words");
    let body = &c[start..start + c[start..].find("\n}\n").expect("its end")];

    // Each part is borrowed from the lowered line, and copied only to be
    // given back. A line of 12 characters splits into at most 13 parts.
    assert!(body.contains("croft_list13_string_view t"), "{body}");
    assert!(body.contains("croft_list13_text_12 *out"), "{body}");
    assert!(!body.contains("croft_string t"), "{body}");

    // Results are as long as what the body gives back, or their own `Length`.
    assert!(c.contains("void words_noun_of(const words_Command *p_given, croft_text_7 *out)"));
    assert!(c.contains("void words_second(croft_string_view p_line, croft_text_23 *out)"));
    assert!(c.contains("void words_code(croft_text_10 *out)"));
    fs::remove_dir_all(output).ok();
}

/// `Bytes` kept in the size they can need, through literals, `add`, `slice`,
/// fields, variants, options, `with` and `set`.
#[test]
fn keeps_bytes_in_the_size_they_can_need() {
    run_program("bounded_bytes");
}

/// A `Bytes` field, parameter or result with a `Length` of its own is a
/// `croft_bytes_N`, and one with nothing to bound it a full `croft_bytes`.
#[test]
fn sizes_bytes_from_where_they_come_from() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/bounded_bytes");
    let output = generate(&source, "test", "bounded_bytes_c");
    let header = fs::read_to_string(output.join("program.h")).expect("program.h");

    assert!(header.contains("    croft_bytes_4 magic;"), "{header}");
    assert!(
        header.contains("            croft_bytes_2 token;"),
        "{header}"
    );
    assert!(header.contains("    croft_bytes_3 tag;"), "{header}");

    assert!(header.contains("void packets_magic(croft_bytes_2 *out);"));
    assert!(header.contains("void packets_framed(croft_bytes_view p_payload, croft_bytes_7 *out);"));
    assert!(header
        .contains("void packets_token_of(const packets_Message *p_given, croft_bytes_2 *out);"));
    assert!(header.contains("void packets_body_length(croft_bytes_view p_body, croft_int *out);"));
    assert!(
        header.contains("void packets_wrapped(croft_bytes_view p_payload, croft_bytes_6 *out);")
    );
    fs::remove_dir_all(output).ok();
}

/// A `Bytes` parameter borrows what it is given, so a short `Bytes` is never
/// copied into a full one to be passed.
#[test]
fn sizes_arguments_by_what_they_hold() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/bounded_bytes");
    let output = generate(&source, "test", "bounded_bytes_arguments_c");
    let c = fs::read_to_string(output.join("program.c")).expect("program.c");

    // The magic of a copied header goes to `body_length` where it is.
    assert!(
        c.contains("packets_body_length(CROFT_BYTES_VIEW(t_43.magic), &t_45);"),
        "{c}"
    );

    // A `Bytes` with no `Length` holds 64, which no field here needs.
    let runtime = fs::read_to_string(output.join("croft.h")).expect("croft.h");
    assert!(runtime.contains("#define CROFT_BYTES_CAPACITY 64"));
    fs::remove_dir_all(output).ok();
}

/// Lists kept in the size they can need, through literals, `add`, `+`,
/// `filter`, `map`, `split`, fields, variants, `with` and `set`.
/// A `let` list that a loop adds to gets room from its `Length`, not the 16
/// items a list with nothing to bound it holds.
#[test]
fn grows_a_let_list_to_its_length() {
    run_program("growing_lists");
}

#[test]
fn keeps_lists_in_the_size_they_can_need() {
    run_program("bounded_lists");
}

/// Builds a program in `tests/programs` with every index into an array of
/// known size checked, stopping it at once on one past the end, and runs
/// it. A write past a list's items can land in other variables without
/// changing what the program prints, so its own checks alone can't show it.
fn run_with_indexes_checked(name: &str) {
    run_target_with_indexes_checked(name, "test");
}

/// As `run_with_indexes_checked`, for the program's `target`.
fn run_target_with_indexes_checked(name: &str, target: &str) {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/programs")
        .join(name);

    let output = generate(&source, target, name);

    let built = compile(
        &output,
        &[
            "-fsanitize=bounds",
            "-fsanitize-undefined-trap-on-error",
            "croft_runtime.c",
            "program.c",
            "-o",
            "program",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert!(
        ran.status.success(),
        "{name} stopped ({:?}): {}",
        ran.status,
        String::from_utf8_lossy(&ran.stderr)
    );

    fs::remove_dir_all(output).ok();
}

/// On a target whose `max_length` is past 65535, as a desktop's is, a list,
/// a string, a map, a set and a sort hold more than 65535 items. The map's and the set's hash indexes have more than
/// 65536 slots, so they stay at most half full.
#[test]
fn holds_more_than_65535_items_where_lengths_have_32_bits() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/long_lengths");
    let program = support::check_program(&source);

    let target = "test";
    let output = generate(&source, target, &format!("long_lengths_c_{target}"));
    let header = fs::read_to_string(output.join("croft.h")).unwrap();
    let types = fs::read_to_string(output.join("program.h")).unwrap();

    assert!(
        header.contains("typedef croft_int croft_length;"),
        "{header}"
    );
    assert!(types.contains("    croft_length slots[262144];"), "{types}");
    assert!(program
        .manifest
        .as_ref()
        .unwrap()
        .target(target)
        .unwrap()
        .has_32_bit_lengths());

    fs::remove_dir_all(output).ok();
    run_target_with_indexes_checked("long_lengths", target);
}

/// `map` over a map's `keys` has room for every key, though lists of what
/// the lambda gives hold fewer by default.
#[test]
fn maps_every_key_of_a_map() {
    run_with_indexes_checked("mapped_map_keys");
}

/// `map` over a map's `values` has room for every value.
#[test]
fn maps_every_value_of_a_map() {
    run_with_indexes_checked("mapped_map_values");
}

/// `map` over a set's `items` has room for every item.
#[test]
fn maps_every_item_of_a_set() {
    run_with_indexes_checked("mapped_set_items");
}

/// `map` over a list longer than lists of what the lambda gives has room
/// for every item, and the answer goes on into fields, parameters, results
/// and other list methods.
#[test]
fn maps_every_item_of_a_long_list() {
    run_with_indexes_checked("mapped_lists");
}

/// A map's `keys` and `values` have room for every entry, though a `Length`
/// elsewhere keeps lists of the same items shorter than the map.
#[test]
fn gives_every_key_past_a_shorter_list_length() {
    run_with_indexes_checked("map_keys_past_list_length");
}

/// A set's `items` has room for every item, though a `Length` elsewhere
/// keeps lists of the same items shorter than the set.
#[test]
fn gives_every_item_past_a_shorter_list_length() {
    run_with_indexes_checked("set_items_past_list_length");
}

/// A list literal joined to a list takes that list's items when its
/// literals fit them, and one compared with a list of strings is read
/// item by item in place, so no list is copied to make their items match.
#[test]
fn copies_no_list_to_match_a_list_literal() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/bounded_lists");
    let output = generate(&source, "test", "bounded_lists_literals_c");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");
    let check = function_body(&program, "void packing_run(");

    // `words("up the") + ["ma"]`: the words' items, whole.
    assert!(check.contains("croft_list1_text_9 "), "{check}");
    assert!(!check.contains("croft_list11_string "), "{check}");

    // `words("up the ma") == ["up", "the", "ma"]`: no list of the literals.
    assert!(!check.contains("croft_list3_string "), "{check}");
    assert!(
        check.contains(".length == 3 && croft_string_equal(CROFT_VIEW("),
        "{check}"
    );

    fs::remove_dir_all(output).ok();

    // A list whose items are those of a list of the literals shares their
    // equality function, which is less code than reading each item.
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/appends");
    let output = generate(&source, "test", "appends_literals_c");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    assert!(program.contains("croft_equal_list_string("), "{program}");
    assert!(
        !program.contains(".length == 6 && croft_string_equal("),
        "{program}"
    );

    fs::remove_dir_all(output).ok();
}

/// A list field, parameter or result with a `Length` below the longest is a
/// `croft_listN_...`, one with nothing to bound it a full `croft_list_...`,
/// and lists of any size share one equality function for their items.
#[test]
fn sizes_lists_from_where_they_come_from() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/bounded_lists");
    let output = generate(&source, "test", "bounded_lists_c");
    let header = fs::read_to_string(output.join("program.h")).expect("program.h");

    assert!(
        header.contains("    croft_list3_packing_Item items;"),
        "{header}"
    );
    assert!(header.contains("    croft_list4_int weights;"), "{header}");
    assert!(
        header.contains("            croft_list2_int coins;"),
        "{header}"
    );
    assert!(
        header.contains("    croft_list3_packing_Item carrying;"),
        "{header}"
    );

    assert!(header.contains("void packing_starter(croft_list2_packing_Item *out);"));
    assert!(header.contains(
        "void packing_with_flask(const croft_list3_packing_Item *p_items, croft_list4_packing_Item *out);"
    ));
    assert!(
        header.contains("void packing_coins_of(const packing_Bag *p_bag, croft_list2_int *out);")
    );
    assert!(header
        .contains("void packing_heavy(const croft_list4_int *p_weights, croft_list4_int *out);"));
    assert!(header
        .contains("void packing_joined(const croft_list2_int *p_first, croft_list5_int *out);"));
    assert!(
        header.contains("void packing_words(croft_string_view p_line, croft_list10_text_9 *out);")
    );
    assert!(header.contains("void packing_total(const croft_list_int *p_weights, croft_int *out);"));

    assert!(header
        .contains("croft_bool croft_equal_list_int(const croft_int *a, croft_length a_length,"));
    assert!(!header.contains("croft_equal_list4_int"), "{header}");
    fs::remove_dir_all(output).ok();
}

/// `set items = items.add(item)` and `set items = items + more` add to the
/// list being set: in a loop, from the list itself, and in a field through
/// `with`.
#[test]
fn adds_to_a_list_in_place() {
    run_program("appends");
}

/// A counted loop runs its body only for the values every constraint on its
/// counter allows, with `break`, loops inside loops, and a counter that ends
/// at the highest `Int`.
#[test]
fn runs_a_loop_for_the_values_its_counter_allows() {
    run_program("loop_counters");
}

/// A `loop` with no `break` that ends it never finishes, so nothing is
/// written after it: zsdcc and cc65 warn that such code can't be reached.
/// A `break` in a loop inside it ends only that inner loop, and a function
/// ending in one gives back a record it never makes. The program stops
/// through `exit`.
#[test]
fn writes_nothing_after_a_loop_that_never_ends() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/endless_loops");
    let output = generate(&source, "test", "endless_loops_c");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    for start in ["void endless_loops_main(", "void endless_loops_tick("] {
        let body = function_body(&program, start);

        assert!(body.ends_with("\n    }"), "{body}");
        assert!(!body.contains("(*out) = 0;"), "{body}");
    }

    if has_c_compiler() {
        let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );

        let ran = std::process::Command::new(output.join("program"))
            .output()
            .expect("it runs");

        assert_eq!(ran.status.code(), Some(0));
        assert_eq!(String::from_utf8_lossy(&ran.stdout), "1\n2\n3\n5\n9\n13\n");
    }

    fs::remove_dir_all(output).ok();
}

/// `set` on lists of numbers, Floats, strings, values, enums and options,
/// as a copy and in place, over a list of 1000 items. A place the list
/// doesn't have stops the program.
#[test]
fn sets_items_of_lists() {
    run_program("list_set");

    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/list_set");
    let checked_output = generate(&source, "wrong", "list_set_wrong");

    let output = &checked_output;
    let built = compile(output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |output: &Path, argument: &str| {
        let ran = std::process::Command::new(output.join("program"))
            .arg(argument)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stdout).trim().to_string(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    let missing = "a list has no place to set at".to_string();

    for argument in ["past", "below"] {
        assert_eq!(
            run(&checked_output, argument),
            (Some(1), String::new(), missing.clone())
        );
    }

    fs::remove_dir_all(checked_output).ok();
}

/// `get` and `set` at places a list is known to have, from a `Length`, a
/// function's result `Length` or the items it was made with, give the same answers as at places it may
/// not have.
#[test]
fn reads_and_sets_known_places() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/known_places");

    let target = "test";
    let output = generate(&source, target, "known_places");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{target}: {}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert!(
        ran.status.success(),
        "{target}: {}",
        String::from_utf8_lossy(&ran.stderr)
    );

    fs::remove_dir_all(output).ok();
}

/// A single-value type or a value's fields made from a number `croft
/// check` works out, such as `Tile(SPACE)`, was checked against its
/// constraints by `croft check`, so the C doesn't check it again. The same
/// types made from a number given while the program runs are checked.
#[test]
fn makes_values_from_known_numbers_with_no_checks() {
    run_program("known_values");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/known_values");
    let checked = generate(&source, "test", "known_values_c");
    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");

    for known in [
        "known_space(",
        "known_last_but_space(",
        "known_small(",
        "known_pair(",
        "known_started(",
    ] {
        let body = function_body(&program, &format!("void {known}"));
        assert!(!body.to_lowercase().contains("check"), "{body}");
    }

    for given in ["known_any_tile(", "known_any_small(", "known_any_pair("] {
        let body = function_body(&program, &format!("void {given}"));
        assert!(body.to_lowercase().contains("check"), "{body}");
    }

    fs::remove_dir_all(checked).ok();
}

/// A constant whose whole value is known, such as a value of enum variants,
/// `Tile(SPACE)`, a string or `Bytes`, is a global with a C initialiser, so
/// nothing sets it as the program starts. One made by a call, or holding a
/// variant beside a field with a check, is still set by `croft_init`. Each reads back as written.
#[test]
fn fills_in_known_constant_values_with_initialisers() {
    run_program("constant_values");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/constant_values");
    let checked = generate(&source, "test", "constant_values_c");
    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");

    for line in [
        "constants_Tile constants_BRICK = { 128 };",
        "constants_Tile constants_ROOF = { 130 };",
        "constants_Paint constants_WALLS = { constants_Colour_Red, constants_Colour_Blue };",
        "constants_Paint constants_SAME = { constants_Colour_Red, constants_Colour_Blue };",
        "constants_Flags constants_FLAGS = { { 5 } };",
        "constants_Brush constants_BRUSH = { { constants_Colour_Red, constants_Colour_Blue }, { 128 }, 3, 250, { { 5 } } };",
        "constants_Area constants_WHOLE = { 4, 36 };",
        "croft_bool constants_ON = 1;",
        "constants_Colour constants_START = constants_Colour_Blue;",
        "constants_Paint constants_MADE;",
        "constants_Named constants_NAMED;",
        "constants_Label constants_LABEL = { { 3, \"Red\" }, 2 };",
        "croft_text_20 constants_TITLE = { 14, \"Crypt \\\"one\\\"\\? e\" };",
        "croft_text_5 constants_FULL = { 5, { 'H', 'e', 'l', 'l', 'o' } };",
        "croft_string constants_NOTHING = { 0, { 0 } };",
        "croft_bytes_20 constants_MAP = { 18, {\n    128, 128, 128, 128, 128, 128, 128, 128, 128, 129, 129, 129, 129, 129, 129, 128,\n    0, 255\n} };",
        "croft_bytes_20 constants_SAME_MAP = { 18, {",
        "croft_bytes constants_NO_BYTES = { 0, { 0 } };",
        "croft_text_20 constants_JOINED;",
    ] {
        assert!(program.contains(line), "{line}\n{program}");
    }

    let init = function_body(&program, "void croft_init(void)");
    assert!(init.contains("constants_MADE = "), "{init}");
    assert!(init.contains("constants_JOINED = "), "{init}");
    assert!(init.contains("constants_NAMED = "), "{init}");
    assert!(!init.contains("constants_LABEL"), "{init}");
    assert!(!init.contains("constants_TITLE"), "{init}");
    assert!(!init.contains("constants_MAP"), "{init}");
    assert!(!init.contains("constants_WALLS"), "{init}");
    assert!(!init.contains("constants_BRICK"), "{init}");
    assert!(!init.contains("constants_ROOF"), "{init}");

    fs::remove_dir_all(checked).ok();
}

/// A function or adapter whose every call passes values `croft check`
/// worked out and found keep its parameters' constraints doesn't check them
/// again: a single value made from a number or a constant, a whole number,
/// and bytes a function gives back. One also given a value worked out while
/// the program runs checks every call.
#[test]
fn leaves_out_checks_every_call_is_known_to_keep() {
    run_program("known_arguments");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/known_arguments");
    let checked = generate(&source, "test", "known_arguments_c");
    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");

    for known in [
        "void tiles_known_only(",
        "void tiles_even_only(",
        "void pictures_load_tile(",
    ] {
        let body = function_body(&program, known);
        assert!(!body.contains("CROFT_CHECK"), "{body}");
    }

    let body = function_body(&program, "void tiles_any_tile(");
    assert!(body.contains("OwnTile"), "{body}");

    fs::remove_dir_all(checked).ok();
}

/// A value `croft check` worked out and found keeps its constraints isn't
/// checked again while the program runs: a result given back at the end
/// or by a guard, a field given one in a copy, and `exit`'s code. zsdcc
/// warned that each such check could never fail. The same places given a
/// value worked out while the program runs are still checked.
#[test]
fn leaves_out_checks_of_values_known_to_keep_their_constraints() {
    run_program("known_results");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/known_results");
    let checked = generate(&source, "test", "known_results_c");
    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");

    for known in [
        "void spots_edge(",
        "void spots_side(",
        "void spots_to_edge(",
        "void spots_run(",
    ] {
        let body = function_body(&program, known);
        assert!(!body.contains("must satisfy"), "{body}");
        assert!(!body.contains("croft_check_"), "{body}");
    }

    let far = function_body(&program, "void spots_far(");
    assert!(
        far.contains("far: the result must satisfy Range(0, 255)"),
        "{far}"
    );

    let moved = function_body(&program, "void spots_moved(");
    assert!(
        moved.contains("Spot: x must satisfy Range(0, 255)"),
        "{moved}"
    );

    fs::remove_dir_all(checked).ok();
}

/// A `let` with no type given a call whose result has a `Range`, a port
/// operation's as well as a function's, takes that `Range` when nothing
/// `set`s it, so multiplying it needs no check that the answer fits in 32
/// bits. One that's `set` later takes none and is checked as before.
#[test]
fn takes_the_range_of_a_call_into_a_plain_let() {
    run_program("call_ranges");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/call_ranges");
    let checked = generate(&source, "test", "call_ranges_c");
    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");
    let run = function_body(&program, "void rolls_run(");

    assert!(run.contains("croft_u8 v_rolled;"), "{run}");
    assert!(
        run.contains("v_far = ((croft_int) (v_rolled * v_walked) * 1000000L);"),
        "{run}"
    );
    assert_eq!(run.matches("croft_int_multiply(").count(), 1, "{run}");

    fs::remove_dir_all(checked).ok();
}

/// A place a list is known to have is read with no option and no test that
/// it's there, and set with no guard.
#[test]
fn reads_known_places_with_no_test() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/known_places");
    let checked = generate(&source, "test", "known_places_c");
    let checked_c = fs::read_to_string(checked.join("program.c")).expect("program.c");

    let moved = function_body(&checked_c, "void places_moved(");
    assert!(moved.contains("t = v_bodies.items[v_i];"), "{moved}");
    assert!(moved.contains("v_bodies.items[at] = t_3;"), "{moved}");
    assert!(!moved.contains("no place to set at"), "{moved}");
    assert!(!moved.contains("croft_option"), "{moved}");

    // A counter past the fewest items still gives back the fallback.
    // Its argument check, written at its start, reads the length too.
    let total = function_body(&checked_c, "void places_total(");
    let tested = (total.lines())
        .filter(|line| !line.trim().starts_with("CROFT_CHECK("))
        .filter(|line| line.contains(".length"))
        .count();
    assert_eq!(tested, 1, "{total}");

    let field = function_body(&checked_c, "void places_named(");
    assert!(field.contains("= (*p_pair).items.items[0];"), "{field}");

    let doubled = function_body(&checked_c, "void places_doubled(");
    assert!(!doubled.contains("no place to set at"), "{doubled}");
    assert!(!doubled.contains("croft_option"), "{doubled}");

    // A list a function gave back has the places its result's `Length`
    // says; only the read past them keeps its option.
    let returned = function_body(&checked_c, "void places_returned(");
    assert!(!returned.contains("no place to set at"), "{returned}");
    assert_eq!(
        returned.matches("croft_option_int ").count(),
        1,
        "{returned}"
    );

    fs::remove_dir_all(checked).ok();
}

/// `get` at a place a list can never have, past its room or below 0, gives
/// back `None`, and `drop` and `take` by a count that's at most 0 or at
/// least the room keep every item or none, with lengths in 32 bits and in
/// 16 bits. Linux gcc fails the strict build over a read of
/// the array past its end, or a test that's always true, even in code that
/// never runs.
#[test]
fn reads_places_past_the_room() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/places_past_room");

    for target in ["test", "narrow"] {
        let output = generate(&source, target, &format!("places_past_room_{target}"));
        let program = fs::read_to_string(output.join("program.c")).expect("program.c");

        for read in [
            "items[10]",
            "items[12]",
            "items[-1]",
            "items[v_i]",
            ">= 0 &&",
            "< -1",
        ] {
            assert!(!program.contains(read), "{target}: {read}\n{program}");
        }

        // The port is still asked, though its answer isn't needed.
        let asked = function_body(&program, "void places_asked(");
        assert!(asked.contains("croft_argument_count()"), "{asked}");

        if has_c_compiler() {
            let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

            assert!(
                built.status.success(),
                "{target}: {}",
                String::from_utf8_lossy(&built.stderr)
            );

            let ran = std::process::Command::new(output.join("program"))
                .output()
                .expect("it runs");

            assert!(
                ran.status.success(),
                "{target}: {}",
                String::from_utf8_lossy(&ran.stderr)
            );
        }

        fs::remove_dir_all(output).ok();
    }
}

/// A list split at each matching item, keeping empty groups. More groups
/// than the list of them has room for stop the program.
#[test]
fn splits_lists_at_matching_items() {
    run_program("list_split");

    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/list_split");

    let run = |target: &str| {
        let output = generate(&source, target, &format!("list_split_{target}"));
        let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "split"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );

        let ran = std::process::Command::new(output.join("split"))
            .output()
            .expect("it runs");

        fs::remove_dir_all(output).ok();

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    assert_eq!(
        run("full"),
        (
            Some(1),
            "full: let groups must satisfy Length(0, 16)".to_string()
        )
    );
}

/// A port's list result keeps the room its own `Length` gives, 40 here,
/// without making the shared list of whole numbers, which a field's
/// `Length` sizes at 4, any larger. Counting the arguments reads how many
/// there are without making their list. A message longer than its
/// channel's `Length` stops the program when it's sent.
#[test]
fn keeps_sizes_where_they_are_written() {
    run_program("kept_sizes");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/kept_sizes");
    let output = generate(&source, "test", "kept_sizes_c");

    let header = fs::read_to_string(output.join("program.h")).expect("program.h");
    assert!(
        header.contains("    croft_int items[40];\n} croft_list40_int;"),
        "{header}"
    );
    assert!(
        header.contains("    croft_int items[4];\n} croft_list_int;"),
        "{header}"
    );

    let program = fs::read_to_string(output.join("program.c")).expect("program.c");
    let counted = function_body(&program, "void kept_counted(");
    assert!(counted.contains("croft_argument_count()"), "{counted}");
    assert!(!counted.contains("croft_argument("), "{counted}");

    if !has_c_compiler() {
        return;
    }

    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |argument: &str| {
        let ran = std::process::Command::new(output.join("program"))
            .arg(argument)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stdout).trim().to_string(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    assert_eq!(
        run("short"),
        (Some(0), "30 4 1\nsent short".to_string(), String::new())
    );
    assert_eq!(
        run("much too long"),
        (
            Some(1),
            "30 4 1".to_string(),
            "notes.send: message must satisfy Length(0, 8)".to_string()
        )
    );

    fs::remove_dir_all(output).ok();
}

/// A string split into exactly as many parts or lines as a `let`'s
/// `Length` allows keeps them all. One more stops the program, naming the
/// `let`, rather than dropping the rest.
#[test]
fn stops_when_a_string_splits_into_more_parts_than_a_list_holds() {
    run_program("string_split_full");

    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/string_split_full");

    let run = |target: &str| {
        let output = generate(&source, target, &format!("string_split_full_{target}"));
        let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "split"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );

        let ran = std::process::Command::new(output.join("split"))
            .output()
            .expect("it runs");

        fs::remove_dir_all(output).ok();

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    assert_eq!(
        run("split"),
        (
            Some(1),
            "split: let parts must satisfy Length(0, 16)".to_string()
        )
    );
    assert_eq!(
        run("lines"),
        (
            Some(1),
            "lines: let lines must satisfy Length(0, 16)".to_string()
        )
    );
}

/// A constraint whose arguments are only known while the program runs is
/// checked on a `let`, on the value each `set` gives it, against the
/// arguments as they were when it was named, and on a parameter whose
/// constraint reads a constant as well as another parameter. One reading a
/// constant that isn't a number is checked on a field and a result. With no
/// arguments the program's values keep them all; each case breaks one.
#[test]
fn checks_constraints_whose_arguments_are_only_known_while_running() {
    run_program("constraint_arguments");

    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/constraint_arguments");
    let output = generate(&source, "test", "constraint_arguments_broken");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let cases = [
        ("let 3", "above: let checked must satisfy AtLeast(low)"),
        ("set 0", "run: let held must satisfy Range(number, top)"),
        (
            "each 3",
            "run: let low: each item must satisfy AtLeast(number)",
        ),
        ("text 5", "run: let wrong must satisfy StartsWith(prefix)"),
        ("decimal -1", "run: let cost must satisfy Range(0, number)"),
        ("gap 0", "gap: high must satisfy AtLeast(low + STEP)"),
        (
            "named 5",
            "inside: number must satisfy Between(low: low, high: low + 2)",
        ),
        ("field 5", "Code: text must satisfy StartsWith(PREFIX)"),
        (
            "result 5",
            "coded: the result must satisfy StartsWith(PREFIX)",
        ),
    ];

    for (arguments, message) in cases {
        let ran = std::process::Command::new(output.join("program"))
            .args(arguments.split(' '))
            .output()
            .expect("it runs");

        assert_eq!(ran.status.code(), Some(1), "{arguments}");
        assert_eq!(
            String::from_utf8_lossy(&ran.stderr),
            format!("{message}\n"),
            "{arguments}"
        );
    }

    fs::remove_dir_all(output).ok();
}

/// Adding to the list being set copies no whole list in a service: the new
/// items are written straight onto its end.
#[test]
fn copies_no_list_to_add_to_it() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/appends");
    let output = generate(&source, "test", "appends_c");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    let check = function_body(&program, "void appends_main(");

    assert!(
        check.contains("        t.items[t.length] = (v_i * 2);"),
        "{check}"
    );

    // Every list the service keeps, and no line copying one into another.
    let lists: Vec<&str> = (check.lines())
        .filter_map(|line| line.trim().strip_prefix("croft_list"))
        .filter_map(|line| line.split_whitespace().nth(1)?.strip_suffix(';'))
        .collect();

    for line in check.lines() {
        let copied = (line.trim().strip_suffix(';'))
            .and_then(|line| line.split_once(" = "))
            .is_some_and(|(to, from)| lists.contains(&to) && lists.contains(&from));

        assert!(!copied, "{line}");
    }

    fs::remove_dir_all(output).ok();
}

/// `set map = map.set(key, value)` and `set items = items.add(item)` on a
/// set change the map or set being set: in a loop, from itself, and in a
/// field through `with`.
#[test]
fn changes_a_map_or_set_in_place() {
    run_program("changes_in_place");
}

/// Setting a key of the map being set, or adding to the set being set,
/// copies no whole map or set in a service.
#[test]
fn copies_no_map_or_set_to_change_it() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/changes_in_place");
    let output = generate(&source, "test", "changes_in_place_c");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    let check = function_body(&program, "void changes_run(");

    // Every map and set the service keeps, and no line copying one into another.
    let kept: Vec<&str> = (check.lines())
        .filter_map(|line| {
            let line = line.trim();
            line.strip_prefix("croft_map")
                .or_else(|| line.strip_prefix("croft_set"))
        })
        .filter_map(|line| line.split_whitespace().nth(1)?.strip_suffix(';'))
        .collect();

    assert!(kept.len() >= 2, "{check}");

    for line in check.lines() {
        let copied = (line.trim().strip_suffix(';'))
            .and_then(|line| line.split_once(" = "))
            .is_some_and(|(to, from)| kept.contains(&to) && kept.contains(&from));

        assert!(!copied, "{line}");
    }

    fs::remove_dir_all(output).ok();
}

/// The C of the function whose definition starts with `start`, to its
/// closing brace.
fn function_body<'p>(program: &'p str, start: &str) -> &'p str {
    let from = program.find(start).expect("the function");
    let length = program[from..].find("\n}\n").expect("its end");
    &program[from..from + length]
}

#[test]
fn writes_early_returns_straight_into_the_result() {
    run_program("early_returns");
}

/// Each early return builds its variant straight in the result, and the
/// returns share the temporaries they need.
#[test]
fn shares_temporaries_between_early_returns() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/early_returns");
    let output = generate(&source, "test", "early_returns_c");
    let c = fs::read_to_string(output.join("program.c")).expect("program.c");

    let start = c.find("void orders_read(").expect("read");
    let body = &c[start..start + c[start..].find("\n}\n").expect("its end")];

    assert!(
        body.contains("(*out).value.tag = orders_Order_Wait;"),
        "{body}"
    );
    assert!(!body.contains("orders_Order t"), "{body}");
    fs::remove_dir_all(output).ok();
}

#[test]
fn works_out_narrow_numbers_as_if_they_had_32_bits() {
    run_program("narrow_numbers");
}

/// `repeat` and `pad_left` given any number up to either end of `Int` stop
/// when the text doesn't fit.
/// Working out whether it fits never multiplies the count or takes the
/// text's length from the width, so `-ftrapv`, which stops a program on any
/// signed overflow, never fires.
#[test]
fn repeats_and_pads_text_by_any_number() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/repeat_counts");
    let checked = generate(&source, "test", "repeat_counts");

    let built = compile(
        &checked,
        &["-ftrapv", "croft_runtime.c", "program.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |folder: &Path, arguments: &str| {
        let ran = std::process::Command::new(folder.join("program"))
            .args(arguments.split(' '))
            .output()
            .expect("it runs");

        let printed = format!(
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );

        (ran.status.code(), printed.trim().to_string())
    };

    let fits = |text: &str| (Some(0), text.to_string());
    let too_long = (
        Some(1),
        "repeated text is longer than a string can hold".to_string(),
    );
    let padded_too_long = (
        Some(1),
        "padded text is longer than a string can hold".to_string(),
    );

    let cases = [
        ("repeat ab 3", fits("ababab")),
        ("repeat ab 16", fits("abababababababababababababababab")),
        ("repeat ab 17", too_long.clone()),
        ("repeat abc 11", too_long.clone()),
        ("repeat ab 1073741824", too_long.clone()),
        ("repeat ab 2147483647", too_long.clone()),
        ("repeat ab -2147483648", fits("")),
        ("pad ab 5", fits("---ab")),
        ("pad ab -2147483648", fits("ab")),
        ("pad ab 2147483647", padded_too_long),
    ];

    for (arguments, expected) in cases {
        assert_eq!(run(&checked, arguments), expected, "{arguments}");
    }

    fs::remove_dir_all(checked).ok();
}

/// The whole-number arithmetic a program uses is written into its own
/// `program.c`, so the C compiler can inline `croft_int_add` and the rest in
/// a loop, while the runtime keeps everything else. Functions the program
/// doesn't use stay out of both files.
#[test]
fn writes_whole_number_arithmetic_into_the_program() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/arithmetic");
    let output = generate(&source, "test", "arithmetic_in_program");
    let program = fs::read_to_string(output.join("program.c")).unwrap();
    let runtime = fs::read_to_string(output.join("croft_runtime.c")).unwrap();

    for function in [
        "croft_int croft_int_add(croft_int a, croft_int b)\n{",
        "croft_int croft_int_divide(croft_int a, croft_int b)\n{",
        "croft_int croft_int_from_bits(unsigned long bits)\n{",
        "croft_int croft_decimal_add(croft_int a, croft_int b)\n{",
    ] {
        assert!(program.contains(function), "program.c lacks {function}");
        assert!(
            !runtime.contains(function),
            "croft_runtime.c has {function}"
        );
    }

    assert!(runtime.contains("croft_decimal_to_string(croft_int value"));
    assert!(!program.contains("croft_float_clamp"));
    assert!(!runtime.contains("croft_float_clamp"));
    fs::remove_dir_all(output).ok();
}

/// `croft_clear` is written into the program's own `program.c` too, so the C
/// compiler can inline the clear before each Option that `list.get(i)` makes
/// in a loop, and drop the bytes that are set again straight after.
#[test]
fn writes_clearing_into_the_program() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/arithmetic");
    let output = generate(&source, "test", "clearing_in_program");
    let program = fs::read_to_string(output.join("program.c")).unwrap();
    let runtime = fs::read_to_string(output.join("croft_runtime.c")).unwrap();
    let clear = "void croft_clear(void *value, unsigned int size)\n{";

    assert!(
        program.contains("croft_clear(&t"),
        "the program clears an Option"
    );
    assert!(program.contains(clear), "program.c lacks croft_clear");
    assert!(!runtime.contains(clear), "croft_runtime.c has croft_clear");
    fs::remove_dir_all(output).ok();
}

/// A function giving back an `Option` doesn't clear the whole of it before
/// writing it: `Some(x)` writes the flag and the value, and `None` of a
/// plain value writes only the flag, since nothing reads the value of a
/// `None`. `Some` of a record of numbers writes both fields too. `None` of
/// a record still clears it, and so does a `Result`, whose `Ok` and `Err`
/// each leave a field unwritten.
#[test]
fn writes_an_option_result_without_clearing_it() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/option_results");
    let output = generate(&source, "test", "option_results");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    let function = |name: &str| {
        let start = program
            .find(&format!("void option_results_{name}("))
            .expect("the function");
        let end = program[start..].find("\n}\n").expect("its end");
        program[start..start + end].to_string()
    };

    for (name, value) in [("pick", "option_results_Key_B"), ("scale", "1.5")] {
        let body = function(name);

        assert!(!body.contains("croft_clear"), "{body}");
        assert!(
            body.contains(&format!(
                "        (*out).some = 1;\n        (*out).value = {value};\n        return;\n    }}\n    (*out).some = 0;"
            )),
            "{body}"
        );
        assert!(body.ends_with("(*out).some = 0;"), "{body}");
    }

    let spot = function("spot");
    assert_eq!(spot.matches("croft_clear").count(), 1, "{spot}");

    let tried = function("tried");
    assert_eq!(tried.matches("croft_clear").count(), 2, "{tried}");

    if !has_c_compiler() {
        return;
    }

    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    for (arguments, printed) in [
        (vec![], "none\nsame\nno scale\nno spot\nlost\n"),
        (vec!["a", "b", "c", "d"], "some\nsame\n1.5\n1 2\nok\n"),
    ] {
        let ran = std::process::Command::new(output.join("program"))
            .args(&arguments)
            .output()
            .expect("it runs");

        assert_eq!(String::from_utf8_lossy(&ran.stdout), printed);
        assert!(ran.status.success());
    }

    fs::remove_dir_all(output).ok();
}

/// `croft_string_code_at` and `croft_bytes_get` are written into the
/// program's own `program.c` too, so the C compiler can inline the read of
/// each character or byte in a loop over a long text.
#[test]
fn writes_character_and_byte_reads_into_the_program() {
    for (folder, call, read) in [
        (
            "text_codes",
            "croft_string_code_at(",
            "croft_bool croft_string_code_at(croft_string_view text, croft_int index, croft_int *out)\n{",
        ),
        (
            "byte_items",
            "croft_bytes_get(",
            "croft_bool croft_bytes_get(croft_bytes_view bytes, croft_int index, croft_int *out)\n{",
        ),
    ] {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs").join(folder);
        let output = generate(&source, "test", &format!("reads_in_program_{folder}"));
        let program = fs::read_to_string(output.join("program.c")).unwrap();
        let runtime = fs::read_to_string(output.join("croft_runtime.c")).unwrap();

        assert!(program.contains(call), "{folder} doesn't call {call}");
        assert!(program.contains(read), "{folder}'s program.c lacks {call}");
        assert!(!runtime.contains(read), "{folder}'s croft_runtime.c has {call}");
        fs::remove_dir_all(output).ok();
    }
}

/// Whole numbers have exactly 32 bits. Arithmetic past them and dividing by
/// zero stop the program, as do `pow` with an exponent below zero and
/// `clamp` with its low above its high. Checked arithmetic gives `None`.
#[test]
fn works_out_whole_numbers_in_32_bits() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/arithmetic");
    let checked = generate(&source, "test", "arithmetic");

    // `-ftrapv` stops the program on any signed overflow, which `-O2` could
    // otherwise fold into an answer that happens to look right.
    let built = compile(
        &checked,
        &["-ftrapv", "croft_runtime.c", "program.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |folder: &Path, arguments: &str| {
        let ran = std::process::Command::new(folder.join("program"))
            .args(arguments.split(' '))
            .output()
            .expect("it runs");

        // A failure prints nothing on standard output and its message on
        // standard error, so the two together are whichever there is.
        let printed = format!(
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );

        (ran.status.code(), printed.trim().to_string())
    };

    // A small divisor that is never zero divides inline, with its sign
    // tested, on copies of the parameters kept in their narrow types.
    let body = fs::read_to_string(checked.join("program.c")).expect("the program");

    assert!(
        body.contains("(*out) = (v_a < 0 ? (-((-v_a) / v_b)) : (v_a / v_b));"),
        "{body}"
    );

    // A `let`'s Range, once checked, keeps it in a narrow type and its
    // arithmetic plain, but for the sums that can still overflow. One
    // that's set keeps to its Range after each check.
    for line in [
        "croft_i16 v_small;",
        "croft_u16 v_big;",
        "CROFT_CHECK(((unsigned long) p_a + 1000UL <= 2000UL), \"ranged_let: let small must satisfy Range(-1000, 1000)\");\n    v_small = p_a;",
        "(*out) = croft_int_add(((croft_int) (v_small * 30) + ((croft_int) v_big * v_big)), 60000L);",
        "v_last = (((v_last * 3877) + 29573) % 139968L);",
        "v_total = croft_int_add((v_total + v_last), p_b);",
        "(*out) = (((croft_int) v_a - 2147483647L) - 1);",
        "t = croft_int_multiply(p_a, 2);\n    CROFT_CHECK(((unsigned long) t <= 200UL), \"ranged_twice: let twice must satisfy Range(0, 200)\");\n    v_twice = t;\n    (*out) = (v_twice * 100);",
    ] {
        assert!(body.contains(line), "program.c lacks {line}");
    }

    let too_big = (Some(1), "a whole number doesn't fit in 32 bits".to_string());
    let by_zero = (Some(1), "division by zero".to_string());
    let low_above_high = (Some(1), "clamp's low is above its high".to_string());
    let below_zero = (Some(1), "pow's exponent is below zero".to_string());
    let none = (Some(0), "none".to_string());
    let decimal_too_big = (Some(1), "a decimal doesn't fit in 32 bits".to_string());
    let shift_past = (Some(1), "shift by less than 0 or more than 31".to_string());
    let outside = |function: &str, parameter: &str, range: &str| {
        (
            Some(1),
            format!("{function}: {parameter} must satisfy {range}"),
        )
    };

    let cases = [
        ("add 2147483646 1", (Some(0), "2147483647".to_string())),
        ("add 2147483647 1", too_big.clone()),
        ("subtract -2147483648 1", too_big.clone()),
        (
            "multiply -65536 32768",
            (Some(0), "-2147483648".to_string()),
        ),
        ("multiply 46341 46341", too_big.clone()),
        ("multiply 65536 65536", too_big.clone()),
        ("divide -7 2", (Some(0), "-3".to_string())),
        ("divide 10 0", by_zero.clone()),
        ("divide -2147483648 -1", too_big.clone()),
        ("remainder -7 2", (Some(0), "-1".to_string())),
        ("remainder 5 0", by_zero.clone()),
        ("remainder -2147483648 -1", (Some(0), "0".to_string())),
        ("negate -2147483648", too_big.clone()),
        ("abs -2147483648", too_big.clone()),
        ("shift 1 31", (Some(0), "-2147483648".to_string())),
        ("sum 2147483647 1", too_big.clone()),
        ("small_divide -7 2", (Some(0), "-3".to_string())),
        ("small_divide 7 2", (Some(0), "3".to_string())),
        ("small_divide_negative -7 -2", (Some(0), "3".to_string())),
        ("small_divide_negative 7 -2", (Some(0), "-3".to_string())),
        ("small_remainder -7 -2", (Some(0), "-1".to_string())),
        ("small_remainder 7 -2", (Some(0), "1".to_string())),
        ("decimal_add 21474836 1", decimal_too_big.clone()),
        ("decimal_add 30000000 0", decimal_too_big.clone()),
        ("decimal_subtract -21474836 1", decimal_too_big.clone()),
        ("decimal_negate 5 2", (Some(0), "-3.00".to_string())),
        ("decimal_times 1000 -3", (Some(0), "-3000.00".to_string())),
        ("decimal_times 21474836 2", decimal_too_big.clone()),
        ("decimal_multiply 50000 50000", decimal_too_big.clone()),
        (
            "decimal_multiply 40000 500",
            (Some(0), "20000000.00".to_string()),
        ),
        ("decimal_multiply -3 7", (Some(0), "-21.00".to_string())),
        ("decimal_divide 1 3", (Some(0), "0.33".to_string())),
        ("decimal_divide 2 0", by_zero.clone()),
        // Two whole numbers where a decimal is expected are made decimals
        // first: 10 / 4 is 2.50 there, and 2 as a whole number. Each must
        // fit as a decimal, which holds less than a whole number does.
        ("whole_divide 10 4", (Some(0), "2.50".to_string())),
        ("divide 10 4", (Some(0), "2".to_string())),
        ("whole_divide -5 8", (Some(0), "-0.62".to_string())),
        ("whole_divide 1 0", by_zero.clone()),
        ("whole_multiply 30000 1000", decimal_too_big.clone()),
        ("whole_subtract 30000000 29999999", decimal_too_big.clone()),
        // Decimals with hundredths: rounding half to even, and the edges of
        // 32 bits, rounding included.
        (
            "hundredths_multiply 0.05 0.10",
            (Some(0), "0.00".to_string()),
        ),
        (
            "hundredths_multiply 0.15 0.10",
            (Some(0), "0.02".to_string()),
        ),
        (
            "hundredths_multiply -0.15 0.10",
            (Some(0), "-0.02".to_string()),
        ),
        (
            "hundredths_multiply 0.25 -0.10",
            (Some(0), "-0.02".to_string()),
        ),
        (
            "hundredths_multiply 21474836.47 1.00",
            (Some(0), "21474836.47".to_string()),
        ),
        (
            "hundredths_multiply -21474836.48 1.00",
            (Some(0), "-21474836.48".to_string()),
        ),
        (
            "hundredths_multiply -21474836.48 -1.00",
            decimal_too_big.clone(),
        ),
        (
            "hundredths_multiply 3932.22 5461.25",
            decimal_too_big.clone(),
        ),
        (
            "hundredths_multiply -3932.22 5461.25",
            (Some(0), "-21474836.48".to_string()),
        ),
        (
            "hundredths_multiply 320.50 67004.17",
            decimal_too_big.clone(),
        ),
        (
            "hundredths_multiply -320.50 67004.17",
            (Some(0), "-21474836.48".to_string()),
        ),
        (
            "hundredths_multiply 5994.79 7164.50",
            decimal_too_big.clone(),
        ),
        (
            "hundredths_multiply 21474836.47 21474836.47",
            decimal_too_big.clone(),
        ),
        ("hundredths_divide 0.01 2.00", (Some(0), "0.00".to_string())),
        ("hundredths_divide 0.03 2.00", (Some(0), "0.02".to_string())),
        (
            "hundredths_divide -2.00 3.00",
            (Some(0), "-0.67".to_string()),
        ),
        (
            "hundredths_divide 21474836.47 -1.00",
            (Some(0), "-21474836.47".to_string()),
        ),
        (
            "hundredths_divide -21474836.48 1.00",
            (Some(0), "-21474836.48".to_string()),
        ),
        ("hundredths_divide 8589934.59 0.40", decimal_too_big.clone()),
        (
            "hundredths_divide -8589934.59 0.40",
            (Some(0), "-21474836.48".to_string()),
        ),
        (
            "hundredths_divide 21474836.47 0.01",
            decimal_too_big.clone(),
        ),
        ("hundredths_divide 1.00 0.00", by_zero.clone()),
        ("clamp 50 0 10", (Some(0), "10".to_string())),
        ("clamp -5 0 10", (Some(0), "0".to_string())),
        ("clamp 5 10 0", low_above_high.clone()),
        ("decimal_clamp 0 3", (Some(0), "0.50".to_string())),
        ("pow 3 4", (Some(0), "81".to_string())),
        ("pow 7 0", (Some(0), "1".to_string())),
        ("pow -2 31", (Some(0), "-2147483648".to_string())),
        ("pow 2 31", too_big.clone()),
        ("pow 65536 2", too_big.clone()),
        ("pow 2 -1", below_zero.clone()),
        ("sign -9", (Some(0), "-1".to_string())),
        ("sign 0", (Some(0), "0".to_string())),
        ("checked_add 2 3", (Some(0), "5".to_string())),
        ("checked_add 2147483647 1", none.clone()),
        ("checked_subtract -2147483648 1", none.clone()),
        ("checked_multiply 65536 32768", none.clone()),
        (
            "checked_multiply -65536 32768",
            (Some(0), "-2147483648".to_string()),
        ),
        ("shift 1 40", shift_past.clone()),
        ("shift 1 -1", shift_past.clone()),
        ("shift_right -256 36", shift_past.clone()),
        (
            "ranged_add 2000000000 2000000000",
            outside("ranged_add", "a", "Range(0, 1000000000)"),
        ),
        (
            "ranged_multiply 65535 65535",
            outside("ranged_multiply", "a", "Range(0, 46340)"),
        ),
        (
            "ranged_negate -2147483648",
            outside("ranged_negate", "a", "Range(-2147483647, 2147483647)"),
        ),
        (
            "ranged_abs -2147483648",
            outside("ranged_abs", "a", "Range(-2147483647, 2147483647)"),
        ),
        (
            "ranged_get -5",
            outside("ranged_get", "at", "Range(0, 1000)"),
        ),
        ("ranged_lowest 0", (Some(0), "-2147483648".to_string())),
        ("ranged_lowest 100", (Some(0), "-2147483548".to_string())),
        (
            "ranged_lowest_in_steps 0",
            (Some(0), "-2147483648".to_string()),
        ),
        (
            "ranged_lowest_in_steps 100",
            (Some(0), "-2147483548".to_string()),
        ),
        (
            "ranged_let -1000 46340",
            (Some(0), "2147425600".to_string()),
        ),
        ("ranged_let 934 46340", (Some(0), "2147483620".to_string())),
        ("ranged_let 935 46340", too_big.clone()),
        (
            "ranged_let 1001 0",
            outside("ranged_let", "let small", "Range(-1000, 1000)"),
        ),
        (
            "ranged_let 0 46341",
            outside("ranged_let", "let big", "Range(0, 46340)"),
        ),
        ("steps 42 0", (Some(0), "652307".to_string())),
        ("steps 139967 0", (Some(0), "878113".to_string())),
        ("steps 0 -1", (Some(0), "700333".to_string())),
        (
            "steps 139968 0",
            outside("steps", "let last", "Range(0, 139967)"),
        ),
        (
            "steps 42 100000",
            outside("steps", "let total", "Range(0, 1000000)"),
        ),
        (
            "steps 0 -100000",
            outside("steps", "let total", "Range(0, 1000000)"),
        ),
        ("steps 42 2147483647", too_big.clone()),
        ("ranged_twice 100", (Some(0), "20000".to_string())),
        (
            "ranged_twice 101",
            outside("ranged_twice", "let twice", "Range(0, 200)"),
        ),
        (
            "ranged_twice 32868",
            outside("ranged_twice", "let twice", "Range(0, 200)"),
        ),
    ];

    for (arguments, expected) in cases {
        assert_eq!(run(&checked, arguments), expected, "{arguments}");
    }

    fs::remove_dir_all(checked).ok();
}

/// A function's result `Range` is checked at each `if` that gives back a
/// value early, as well as at its last line. So a call's result keeps to
/// it, and arithmetic on it is plain C where it can't go past 32 bits.
#[test]
fn checks_a_result_range_wherever_the_function_gives_it_back() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/result_ranges");
    let checked = generate(&source, "test", "result_ranges");

    // `-ftrapv` stops the program on any signed overflow the plain C
    // arithmetic might have.
    let built = compile(
        &checked,
        &["-ftrapv", "croft_runtime.c", "program.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");

    for line in [
        "ranges_capped(p_a, &t);\n    (*out) = ((t * 3000) + 1);",
        "ranges_capped(p_a, &t);\n    (*out) = croft_int_multiply(t, 300000000L);",
    ] {
        assert!(program.contains(line), "program.c lacks {line}");
    }

    let run = |arguments: &str| {
        let ran = std::process::Command::new(checked.join("program"))
            .args(arguments.split(' '))
            .output()
            .expect("it runs");

        let printed = format!(
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );

        (ran.status.code(), printed.trim().to_string())
    };

    let outside = (
        Some(1),
        "capped: the result must satisfy Range(0, 10)".to_string(),
    );

    let too_big = (Some(1), "a whole number doesn't fit in 32 bits".to_string());

    let cases = [
        ("capped 10", (Some(0), "10".to_string())),
        ("capped 0", (Some(0), "0".to_string())),
        ("capped 11", outside.clone()),
        ("capped -1", outside.clone()),
        ("scaled 10", (Some(0), "30001".to_string())),
        ("scaled 0", (Some(0), "1".to_string())),
        ("scaled 11", outside.clone()),
        ("huge 7", (Some(0), "2100000000".to_string())),
        ("huge 8", too_big.clone()),
    ];

    for (arguments, expected) in cases {
        assert_eq!(run(arguments), expected, "{arguments}");
    }

    fs::remove_dir_all(checked).ok();
}

/// std.time's days_between and add_days, on every date a Date holds,
/// is_leap_year on every year, and a clock written in Croft.
#[test]
fn counts_days_on_the_calendar() {
    run_program("dates");
}

/// std.time's SystemClock reads the machine's clock, and a date past 9999
/// or a day its month doesn't have stops the program.
#[test]
fn reads_the_system_clock() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/clock");
    let output = generate(&source, "test", "clock");

    let built = compile(
        &output,
        &[
            "croft_runtime.c",
            "croft_time.c",
            "program.c",
            "-o",
            "program",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(ran.status.code(), Some(0));

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "today is in 2026 or after\nthe time is in the day\n9999\n"
    );

    let past = std::process::Command::new(output.join("program"))
        .arg("one")
        .output()
        .expect("it runs");

    assert_eq!(past.status.code(), Some(1));

    assert_eq!(
        String::from_utf8_lossy(&past.stdout),
        "today is in 2026 or after\nthe time is in the day\n"
    );

    assert_eq!(
        String::from_utf8_lossy(&past.stderr),
        "date_from_day_number: number must satisfy Range(306, LAST_DAY)\n"
    );

    let february = std::process::Command::new(output.join("program"))
        .arg("february")
        .output()
        .expect("it runs");

    assert_eq!(february.status.code(), Some(1));

    assert_eq!(
        String::from_utf8_lossy(&february.stderr),
        "Date must satisfy DayInMonth\n"
    );

    fs::remove_dir_all(output).ok();
}

/// std.text's replace, index_of, lines, repeat, padding and join.
#[test]
fn runs_more_text_methods() {
    run_program("more_text");
}

/// to_int on text at the edges of Int's range, and past them.
#[test]
fn reads_numbers_only_as_far_as_int_reaches() {
    run_program("text_numbers");
}

/// Float's to_string, with six significant digits and an exponent past them.
#[test]
fn writes_floats_as_text() {
    run_program("float_text");
}

/// std.text's code_at, from_code, to_hex, from_hex, to_decimal and trim,
/// and a character code past 255 stopping the program.
#[test]
fn reads_and_writes_character_codes_and_hexadecimal() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/text_codes");
    let output = generate(&source, "test", "text_codes");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert!(
        ran.status.success(),
        "a check failed: {}",
        String::from_utf8_lossy(&ran.stderr)
    );

    let past = std::process::Command::new(output.join("program"))
        .arg("one")
        .output()
        .expect("it runs");

    assert_eq!(past.status.code(), Some(1));

    assert_eq!(
        String::from_utf8_lossy(&past.stderr),
        "a character code is from 0 to 255\n"
    );

    fs::remove_dir_all(output).ok();
}

/// sort, sort_by, reverse, index_of and `+` on lists.
#[test]
fn runs_more_list_methods() {
    run_program("more_lists");
}

/// find, any, all, contains and index_of stop looking once they have their
/// answer, and give back the first match as looking at every item would. A
/// lambda that writes with `debug` or calls a port still runs for every
/// item, so what it shows doesn't change.
#[test]
fn stops_searching_lists_at_the_answer() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/list_searches");
    let output = generate(&source, "test", "list_searches");
    let c = fs::read_to_string(output.join("program.c")).expect("program.c");

    let function = |name: &str| {
        let start = c.find(&format!("void searches_{name}(")).expect(name);
        let end = start + c[start..].find("\n}\n").expect("the function's end");
        c[start..end].to_string()
    };

    assert!(function("first_past").contains("CROFT_END_SEARCH;"));
    assert!(!function("seen_past").contains("CROFT_END_SEARCH;"));

    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("the program runs");

    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );

    assert_eq!(
        String::from_utf8_lossy(&ran.stderr),
        "searches.croft:27: n = 1\nsearches.croft:27: n = 2\nsearches.croft:27: n = 3\n"
    );

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "looked at 1\nlooked at 2\nlooked at 3\n"
    );

    fs::remove_dir_all(output).ok();
}

/// sort and sort_by on lists of 500 numbers, strings and values, with
/// items that share a key kept in the order they came.
#[test]
fn sorts_long_lists_in_a_stable_order() {
    run_program("sorting");
}

/// sort on whole numbers and decimals, which sorts them where they are, on
/// lists of every length up to 40, matching sort_by.
#[test]
fn sorts_numbers_where_they_are() {
    run_program("sorting_numbers");
}

/// Sorting calls one merge sort function for each C item type, shared by
/// every list of those items, and copies each item once: no item is moved
/// along a list one place at a time. Whole numbers are sorted where they
/// are, with no list of places.
#[test]
fn sorts_with_one_merge_sort_function_for_each_item_type() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/sorting");
    let output = generate(&source, "test", "sorting_c");
    let c = fs::read_to_string(output.join("program.c")).expect("program.c");

    for name in [
        "croft_sort_int",
        "croft_order_int",
        "croft_order_double",
        "croft_order_string",
    ] {
        let definition = format!("void {name}(");
        assert_eq!(c.matches(&definition).count(), 1, "{name}: {c}");
    }

    let body = |name: &str| {
        let start = c.find(&format!("void {name}(")).expect(name);
        c[start..start + c[start..].find("\n}\n").expect("its end")].to_string()
    };

    let by_key = body("sorting_by_key");

    assert!(by_key.contains("croft_order_int(keys, "), "{by_key}");
    assert!(!by_key.contains("while"), "{by_key}");
    assert!(!c.contains("held"), "{c}");

    let in_order = body("sorting_in_order");

    assert!(in_order.contains("croft_sort_int("), "{in_order}");
    assert!(!in_order.contains("croft_length order"), "{in_order}");

    fs::remove_dir_all(output).ok();
}

/// `croft size` counts the arrays a sort keeps in its function's frame:
/// two of item places and, for `sort_by`, one of keys, each as long as the
/// list. `by_key` sorts a list of 500 three-byte entries, so its frame holds
/// the list, an index, 2000 bytes of places and 2000 of keys. Whole numbers
/// sorted where they are take no more: `in_order` keeps the sorted list and
/// 2000 bytes of room, as long as the two lists of places would be.
#[test]
fn counts_the_arrays_a_sort_takes_in_the_frame() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/sorting");
    let program = support::check_program(&source);
    let report = croft_codegen::size_report(&program, "test").expect("a report");

    let frame = |function: &str| {
        report
            .frames
            .iter()
            .find(|frame| frame.function == function)
            .map(|frame| frame.bytes)
    };

    assert_eq!(frame("sorting_by_key"), Some(5504), "{report:?}");
    assert_eq!(frame("sorting_in_order"), Some(4004), "{report:?}");
}

/// `croft size` lays values out as the target says: packed with 2-byte
/// pointers when its settings say so, and on the 68000, which its compiler
/// names, with values of 2 bytes or more at even addresses and every struct
/// an even size. The 68000 sizes are what m68k-atari-mint-gcc gives for the
/// generated C.
#[test]
fn lays_out_values_as_the_target_says() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/memory_layout");
    let program = support::check_program(&source);

    let sizes = |target: &str| {
        let report = croft_codegen::size_report(&program, target).expect("a report");
        let mut types: Vec<(String, i64)> = (report.types.into_iter())
            .map(|ty| (ty.name, ty.in_memory))
            .collect();

        types.sort();
        (types, report.strings.default_bytes)
    };

    let expected = |flag, holder, mixed, named, string| {
        let types = [
            ("layout.Flag", flag),
            ("layout.Holder", holder),
            ("layout.Mixed", mixed),
            ("layout.Named", named),
        ];

        (
            types.map(|(name, size)| (name.to_string(), size)).to_vec(),
            string,
        )
    };

    assert_eq!(sizes("test"), expected(1, 6, 5, 7, 34));
    assert_eq!(sizes("atari_st"), expected(2, 8, 6, 8, 34));
}

/// Sets: literals, add, remove, contains, items and equality in any order,
/// and unique, insert and fold on lists.
#[test]
fn runs_sets_and_more_list_methods() {
    run_program("collections");
}

/// Inserting at a place a list doesn't have, or adding to a set past its
/// `let`'s `Length`, stops the program.
#[test]
fn stops_at_a_missing_place_or_a_full_set() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/collection_mistakes");
    let checked_output = generate(&source, "test", "collection_mistakes");

    let output = &checked_output;
    let built = compile(output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |output: &Path, argument: &str| {
        let ran = std::process::Command::new(output.join("program"))
            .arg(argument)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stdout).trim().to_string(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    let missing = "a list has no place to insert at".to_string();
    let full = "run: let seen must satisfy Length(0, 2)".to_string();

    assert_eq!(
        run(&checked_output, "insert"),
        (Some(1), String::new(), missing.clone())
    );

    assert_eq!(
        run(&checked_output, "below"),
        (Some(1), String::new(), missing)
    );

    assert_eq!(run(&checked_output, "full"), (Some(1), String::new(), full));

    fs::remove_dir_all(checked_output).ok();
}

/// A `let` list, set or map grown past its `Length` one step at a time, in
/// place or through a copy, stops the program with the message a whole
/// new value breaking it gives, naming the service and the `let`. A list
/// or set grown in a function's result names that result instead.
#[test]
fn names_the_let_a_growing_step_breaks() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/let_lengths");
    let checked_output = generate(&source, "test", "let_lengths");

    let output = &checked_output;
    let built = compile(output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |output: &Path, argument: &str| {
        let ran = std::process::Command::new(output.join("program"))
            .arg(argument)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stdout).trim().to_string(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    let broken = |name: &str| {
        (
            Some(1),
            String::new(),
            format!("run: let {name} must satisfy Length(0, 2)"),
        )
    };

    for argument in ["add", "plus", "join", "insert", "front", "twice"] {
        assert_eq!(
            run(&checked_output, argument),
            broken("items"),
            "{argument}"
        );
    }

    assert_eq!(run(&checked_output, "set"), broken("seen"));
    assert_eq!(run(&checked_output, "map"), broken("counts"));

    let result = |message: &str| (Some(1), String::new(), message.to_string());

    assert_eq!(
        run(&checked_output, "plain"),
        result("grow: the result must satisfy Length(0, 3)")
    );

    assert_eq!(
        run(&checked_output, "plain_set"),
        result("widen: the result must satisfy Length(0, 2)")
    );

    fs::remove_dir_all(checked_output).ok();
}

/// A `let` that `set` changes is kept in the size its `Length` gives it,
/// longer or shorter than the target's own, so it holds every value its
/// `Length` allows. One more stops the program, naming the `let` where its
/// own room runs out.
#[test]
fn keeps_a_set_let_in_the_size_its_length_gives() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/let_sizes");
    let checked_output = generate(&source, "test", "let_sizes");

    let output = &checked_output;
    let built = compile(output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |output: &Path, arguments: &str| {
        let ran = std::process::Command::new(output.join("program"))
            .args(arguments.split(' '))
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stdout).trim().to_string(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    let filled = (Some(0), "12\n4\n20\n3".to_string(), String::new());
    assert_eq!(run(&checked_output, "text short data items"), filled);

    let broken = |name: &str, most: i64| {
        (
            Some(1),
            String::new(),
            format!("run: let {name} must satisfy Length(0, {most})"),
        )
    };

    assert_eq!(run(&checked_output, "short more"), broken("short", 4));
    assert_eq!(run(&checked_output, "items more"), broken("items", 3));

    // The longest string and `Bytes` in the program stop where they're joined.
    assert_eq!(run(&checked_output, "text more").0, Some(1));
    assert_eq!(run(&checked_output, "data more").0, Some(1));

    fs::remove_dir_all(checked_output).ok();
}

/// A result, field or `let` grown, copied or given a list literal past its
/// `Length` stops the program with the message the result, field or `let`
/// check gives, for functions, services, values, `with` and adapters. An
/// item added to a parameter's list with no `Length` to keep to has room.
#[test]
fn names_the_result_or_field_a_growing_step_breaks() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/result_field_lengths");
    let checked_output = generate(&source, "test", "result_field_lengths");

    let output = &checked_output;
    let built = compile(output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |output: &Path, argument: &str| {
        let ran = std::process::Command::new(output.join("program"))
            .arg(argument)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stdout).trim().to_string(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    let stops = [
        ("result", "grow: the result must satisfy Length(0, 2)"),
        ("copy", "single: the result must satisfy Length(0, 1)"),
        ("set", "widen: the result must satisfy Length(0, 2)"),
        ("map", "mark: the result must satisfy Length(0, 2)"),
        (
            "service",
            "gather_run: the result must satisfy Length(0, 2)",
        ),
        ("field", "Kit: items must satisfy Length(0, 2)"),
        ("with", "Kit: items must satisfy Length(0, 2)"),
        ("tray", "Tray: items must satisfy Length(0, 1)"),
        ("adapter", "list_shelf.items must satisfy Length(0, 2)"),
        ("latest", "list_shelf.latest must satisfy Length(0, 1)"),
        ("literal", "Kit: items must satisfy Length(0, 2)"),
        ("literal_with", "Kit: items must satisfy Length(0, 2)"),
        (
            "literal_adapter",
            "list_shelf.items must satisfy Length(0, 2)",
        ),
        (
            "literal_result",
            "three: the result must satisfy Length(0, 2)",
        ),
        (
            "literal_let",
            "count_three: let numbers must satisfy Length(0, 2)",
        ),
        ("literal_plain", "a list has more than 2 items"),
    ];

    for (argument, message) in stops {
        assert_eq!(
            run(&checked_output, argument),
            (Some(1), String::new(), message.to_string()),
            "{argument}"
        );
    }

    // An item added to a parameter holding as many as its `Length` allows
    // makes a list of its own, which no `Length` cuts short.
    assert_eq!(
        run(&checked_output, "plain"),
        (Some(0), "3".to_string(), String::new())
    );

    fs::remove_dir_all(checked_output).ok();
}

/// An adapter operation nothing calls has no C function in program.c, and
/// nor do the checks of its arguments and contract or a function nothing
/// calls, exported or not, so a program pays only for what it can run. program.h has no
/// prototypes for them either.
#[test]
fn leaves_out_operations_and_functions_nothing_calls() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/unused_operations");
    let output = generate(&source, "test", "unused_operations");

    let program = fs::read_to_string(output.join("program.c")).expect("the program");
    let header = fs::read_to_string(output.join("program.h")).expect("the header");

    for name in [
        "harbour_crane_lower",
        "docks_lower",
        "croft_check_harbour_crane_lower",
        "croft_check_docks_lower",
        "croft_check_contract_harbour_crane_lower",
        "croft_check_contract_docks_lower",
        "croft_check_range_harbour_crane_lower",
        "docks_unloaded",
        "croft_check_docks_unloaded",
        "docks_zeroed",
        "docks_spare",
    ] {
        let defined = format!("{name}(");

        assert!(!program.contains(&defined), "{name} in {program}");
        assert!(!header.contains(&defined), "{name} in {header}");
    }

    assert!(program.contains("void harbour_crane_lift("), "{program}");
    // Its one call checks the weight itself, written where it calls.
    assert!(
        program.contains(
            "\"lift: weight must satisfy Range(1, 40)\");\n    harbour_crane_lift(v_weight, "
        ),
        "{program}"
    );
    assert!(!program.contains("croft_check_"), "{program}");

    fs::remove_dir_all(output).ok();
    run_program("unused_operations");
}

/// `@extern` functions stay in program.c and program.h though nothing in
/// Croft calls them, along with what they call, since C outside the
/// program may call them.
///
/// An `@extern` function's C name is an entry point that checks every
/// argument as a whole `croft_int`. Calls in Croft that prove the weight
/// fits call a version that takes it as a byte and doesn't check it, and
/// an `@extern` function nothing in Croft calls has no such version.
#[test]
fn keeps_extern_functions_nothing_in_croft_calls() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/unused_operations");
    let output = generate(&source, "test", "unused_operations_extern");

    let header = fs::read_to_string(output.join("program.h")).expect("the header");
    let program = fs::read_to_string(output.join("program.c")).expect("the program");

    let entry = "void docks_weigh(croft_int p_weight, croft_int *out)\n{\n    \
                 CROFT_CHECK(((unsigned long) p_weight - 1UL <= 39UL), \"weigh: weight must satisfy Range(1, 40)\");\n    \
                 croft_inside_docks_weigh(p_weight, out);\n}\n";
    assert!(program.contains(entry), "{program}");

    let inside = "void croft_inside_docks_weigh(croft_ranged_u8 p_weight, croft_int *out)\n{";
    let start = program.find(inside).expect("the version Croft calls");
    let end = start + program[start..].find("\n}\n").expect("its end");

    assert!(
        program[start..end].contains("CROFT_ASSUME(p_weight >= 1L && p_weight <= 40L);"),
        "{program}"
    );
    assert!(!program[start..end].contains("CROFT_CHECK"), "{program}");

    // `reading` proves the weight it passes, and knows `label`'s arguments.
    assert!(
        program.contains("croft_inside_docks_weigh(p_weight, &t);"),
        "{program}"
    );
    assert!(
        program.contains("croft_inside_docks_label(croft_string_view_from(\"ab\", 2), 3, &t_2);"),
        "{program}"
    );
    assert!(!program.contains("croft_inside_docks_reading"), "{program}");

    for name in [
        "docks_weigh(",
        "docks_label(",
        "docks_tared(",
        "docks_reading(",
    ] {
        assert!(header.contains(name), "{name} in {header}");
    }

    let harness = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/harness/extern_functions.c");
    fs::copy(harness, output.join("exported.c")).unwrap();

    let renamed = compile(&output, &["-c", "-Dmain=croft_program_main", "program.c"]);

    assert!(
        renamed.status.success(),
        "{}",
        String::from_utf8_lossy(&renamed.stderr)
    );

    let built = compile(
        &output,
        &[
            "-I.",
            "exported.c",
            "program.o",
            "croft_runtime.c",
            "-o",
            "exported",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("exported"))
        .output()
        .expect("the harness runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "42\nweigh 13\nreading 135\nlabel 5\n"
    );

    // Every call in Croft passes arguments that fit, yet each `@extern`
    // function still stops at one from outside that doesn't.
    for (argument, message) in [
        ("heavy", "weigh: weight must satisfy Range(1, 40)"),
        ("long", "label: name must satisfy Length(1, 4)"),
        ("seven", "label: weight must satisfy NotSeven"),
    ] {
        let ran = std::process::Command::new(output.join("exported"))
            .arg(argument)
            .output()
            .expect("the harness runs");

        let stdout = String::from_utf8_lossy(&ran.stdout);
        let stderr = String::from_utf8_lossy(&ran.stderr);

        assert!(!ran.status.success(), "{argument}: {stdout}");
        assert_eq!(stdout, "43\n", "{argument}");
        assert!(stderr.contains(message), "{argument}: {stderr}");
    }

    fs::remove_dir_all(output).ok();
}

/// What a standard context exports is for the Croft that uses it, so a
/// function of std.time the program never calls stays out of program.c.
#[test]
fn leaves_out_standard_functions_nothing_calls() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/std_type_arguments");
    let output = generate(&source, "test", "std_type_arguments_unused");

    let program = fs::read_to_string(output.join("program.c")).expect("the program");

    assert!(!program.contains("std_time_add_days("), "{program}");

    fs::remove_dir_all(output).ok();
}

/// An adapter's field starts with its starting value. A starting value
/// `croft check` can't work out that breaks the field's constraints stops
/// the program before it runs, with the field check's message.
#[test]
fn checks_adapter_starting_values() {
    if !has_c_compiler() {
        return;
    }

    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/adapter_starting_values");

    let targets = [
        ("test", Some(0), "5", ""),
        (
            "long",
            Some(1),
            "",
            "long_shelf.items must satisfy Length(0, 1)",
        ),
        (
            "big",
            Some(1),
            "",
            "big_shelf.size must satisfy Range(0, 9)",
        ),
    ];

    for (target, code, printed, message) in targets {
        let output = generate(
            &source,
            target,
            &format!("adapter_starting_values_{target}"),
        );
        let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );

        let ran = std::process::Command::new(output.join("program"))
            .output()
            .expect("it runs");

        assert_eq!(
            (
                ran.status.code(),
                String::from_utf8_lossy(&ran.stdout).trim(),
                String::from_utf8_lossy(&ran.stderr).trim(),
            ),
            (code, printed, message),
            "{target}"
        );

        fs::remove_dir_all(output).ok();
    }
}

/// A program with nothing to set when it starts has no `croft_init`, and
/// `main` doesn't call one, but program.h still lets C outside the program
/// call `croft_init()`. A program that sets a module's `let mut` from a
/// call keeps the function and the call.
#[test]
fn leaves_out_a_croft_init_with_nothing_to_set() {
    let programs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs");

    let empty = generate(&programs.join("arithmetic"), "test", "empty_croft_init");
    let header = fs::read_to_string(empty.join("program.h")).expect("program.h");
    let program = fs::read_to_string(empty.join("program.c")).expect("program.c");

    assert!(
        header.contains(
            "/* Nothing to set when the program starts, but C outside it may still call `croft_init()`. */\n\
             #define croft_init()\n"
        ),
        "{header}"
    );
    assert!(!header.contains("void croft_init(void);"), "{header}");
    assert!(!program.contains("croft_init"), "{program}");

    if has_c_compiler() {
        let outside = "#include \"program.h\"\n\nvoid outside(void)\n{\n    croft_init();\n}\n";
        fs::write(empty.join("outside.c"), outside).expect("outside.c");

        let built = compile(&empty, &["-c", "outside.c", "-o", "outside.o"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

    fs::remove_dir_all(empty).ok();

    let source = programs.join("adapter_starting_values");
    let set = generate(&source, "test", "set_croft_init");
    let header = fs::read_to_string(set.join("program.h")).expect("program.h");
    let program = fs::read_to_string(set.join("program.c")).expect("program.c");

    assert!(header.contains("void croft_init(void);\n"), "{header}");
    assert!(!header.contains("#define croft_init()"), "{header}");

    let init = function_body(&program, "void croft_init(void)\n{");
    assert!(init.contains("    shelves_twelve(&t_2);\n"), "{init}");

    let main = function_body(&program, "int main(int argc, char **argv)");
    assert!(
        main.contains("    croft_arguments_set(argc, argv);\n    croft_init();\n"),
        "{main}"
    );

    fs::remove_dir_all(set).ok();
}

/// Lists, sets and maps with room for one or two items, made empty, given
/// fewer items than they hold, or cut from a longer list, then copied whole.
/// The C builds without gcc warning that a slot past a
/// collection's length is used unset, and the program runs.
#[test]
fn copies_small_collections_without_unset_slots() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/small_collections");

    let target = "test";
    let output = generate(&source, target, "small_collections");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{target}: {}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert!(
        ran.status.success(),
        "{target}: {}",
        String::from_utf8_lossy(&ran.stderr)
    );

    fs::remove_dir_all(output).ok();
}

/// is_ok, is_err, map, map_err, unwrap_or and == on results.
#[test]
fn runs_result_methods() {
    run_program("results");
}

/// `unwrap_or` on an option or a result works a fallback out only when
/// there's no value, and gives back what it gave before. A fallback that
/// writes with `debug` or calls a port still runs when there's a value, so
/// what it shows doesn't change, and so does one for a place the list is
/// known to have.
#[test]
fn works_out_fallbacks_only_when_needed() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/lazy_fallbacks");
    let output = generate(&source, "test", "lazy_fallbacks");
    let c = fs::read_to_string(output.join("program.c")).expect("program.c");

    let function = |name: &str| {
        let start = c.find(&format!("void fallbacks_{name}(")).expect(name);
        let end = start + c[start..].find("\n}\n").expect("the function's end");
        c[start..end].to_string()
    };

    for name in ["named", "counted"] {
        let written = function(name);
        let otherwise = written.find("else").expect("an else");
        let first = written
            .find(".length > 0")
            .expect("the list's first or last");
        assert!(otherwise < first, "{written}");
    }

    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("the program runs");

    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );

    assert_eq!(
        String::from_utf8_lossy(&ran.stderr),
        "fallbacks.croft:31: 5 = 5\nfallbacks.croft:35: n = 6\nfallbacks.croft:35: n = 7\nfallbacks.croft:35: n = 7\n"
    );

    assert_eq!(String::from_utf8_lossy(&ran.stdout), "printed\n");
    fs::remove_dir_all(output).ok();
}

/// `set m = m.set(k, m.get(k).unwrap_or(0) + 1)` looks `k` up once, in a
/// map that goes through its keys and in one with a hash index, and counts
/// as two lookups did: with the key another lookup reads, in a fallback,
/// twice, through `contains`, around `debug`, in a map from a value's field, and
/// into a full map.
#[test]
fn looks_a_key_up_once_to_update_it() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/map_updates");
    let output = generate(&source, "test", "map_updates");
    let c = fs::read_to_string(output.join("program.c")).expect("program.c");

    let function = |name: &str| {
        let start = c.find(&format!("\nvoid updates_{name}(")).expect(name);
        let end = start + c[start..].find("\n}\n").expect("the function's end");
        c[start..end].to_string()
    };

    let mark = function("mark");
    assert_eq!(mark.matches("CROFT_SLOT(").count(), 1, "{mark}");

    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("the program runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "others 0 28\nothers 1 26\nothers 2 26\nothers 3 27\nothers 4 25\nothers 5 26\nothers 6 27\ncounted 5 41 7 50\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&ran.stderr),
        "updates.croft:59: small.get(\"a\") = Some(34)\nupdates.croft:60: small.get(\"f\") = None\n"
    );
    assert!(ran.status.success());
    fs::remove_dir_all(output).ok();

    // Only the `full` target calls `overfill`, so only its C has it.
    let output = generate(&source, "full", "map_updates_full");
    let c = fs::read_to_string(output.join("program.c")).expect("program.c");
    let start = c.find("\nvoid updates_overfill(").expect("overfill");
    let end = start + c[start..].find("\n}\n").expect("the function's end");
    let overfill = &c[start..end];

    assert_eq!(
        overfill.matches("croft_string_equal(").count(),
        1,
        "{overfill}"
    );
    assert_eq!(
        overfill.matches("croft_string_copy(").count(),
        1,
        "{overfill}"
    );

    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("the program runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stderr),
        "overfill: let small must satisfy Length(0, 8)\n"
    );
    assert_eq!(ran.status.code(), Some(1));
    fs::remove_dir_all(output).ok();
}

/// An option's `map` keeps the string or `Bytes` its lambda gives in that
/// value's own size: a one-letter field is copied
/// whole into a one-letter option, not into a full string through
/// `croft_string_copy`, and a field longer than a full string isn't cut to
/// 32 characters or stopped there.
#[test]
fn keeps_the_size_an_option_map_gives() {
    run_program("option_map_sizes");

    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/option_map_sizes");
    let output = generate(&source, "test", "option_map_sizes_c");
    let c = fs::read_to_string(output.join("program.c")).expect("program.c");

    let start = c.find("void maps_line(").expect("line");
    let end = start + c[start..].find("\n}\n").expect("the function's end");
    let line = &c[start..end];

    assert!(line.contains("croft_option_text_1 "), "{line}");
    assert!(!line.contains("croft_string_copy"), "{line}");

    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("the program runs");

    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );

    fs::remove_dir_all(output).ok();
}

/// A constraint with `or`, on a parameter or in the contract, fails the call
/// with its error.
#[test]
fn fails_with_a_constraints_error() {
    run_program("failing_constraints");
}

/// Builds the `console_input` program for a target, in a folder of its own
/// named after `folder`, and gives a way to run it with input and arguments.
fn console_input(
    target: &str,
    folder: &str,
) -> (
    std::path::PathBuf,
    impl Fn(&str, &[&str]) -> std::process::Output,
) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/console_input");
    let output = generate(&source, target, folder);
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let program = output.join("program");

    let run = move |input: &str, arguments: &[&str]| {
        let mut child = std::process::Command::new(&program)
            .args(arguments)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("it runs");

        // A program that stops early may not read all of it.
        let mut stdin = child.stdin.take().expect("its input");
        stdin.write_all(input.as_bytes()).ok();
        drop(stdin);

        child.wait_with_output().expect("it finishes")
    };

    (output, run)
}

/// `Console.read_line` gives each line without its "\n" or "\r\n", then
/// None at the end of the input; `Console.print_error` writes to the error
/// output; `Process.exit` stops the program with its code.
#[test]
fn reads_lines_prints_errors_and_exits() {
    if !has_c_compiler() {
        return;
    }

    let (output, run) = console_input("test", "read_lines");

    let lines = run("one\r\ntwo\n\nlast", &[]);
    assert_eq!(
        String::from_utf8_lossy(&lines.stdout),
        "3\none\n3\ntwo\n0\n\n4\nlast\nthe end\n"
    );
    assert_eq!(String::from_utf8_lossy(&lines.stderr), "an empty line\n");
    assert_eq!(lines.status.code(), Some(0));

    let nothing = run("", &[]);
    assert_eq!(String::from_utf8_lossy(&nothing.stdout), "the end\n");

    let lone_return = run("a\rb\n", &[]);
    assert_eq!(
        String::from_utf8_lossy(&lone_return.stdout),
        "3\na\rb\nthe end\n"
    );

    let stopped = run("go\nstop\nnever read\n", &["7"]);
    assert_eq!(String::from_utf8_lossy(&stopped.stdout), "2\ngo\n");
    assert_eq!(stopped.status.code(), Some(7));

    fs::remove_dir_all(output).ok();
}

/// Each line `Console.print` writes goes out as it's printed, even to a
/// pipe or a file, so a program that runs for a long time, such as a server
/// whose output goes to a log, never holds its lines back.
#[test]
fn prints_each_line_as_it_goes() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/console_input");
    let output = generate(&source, "test", "prints_as_it_goes");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let mut child = std::process::Command::new(output.join("program"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("it runs");

    // One line in, and the input kept open, so the program waits for more.
    let mut stdin = child.stdin.take().expect("its input");
    stdin.write_all(b"one\n").expect("a line written");
    stdin.flush().expect("the line sent");

    let stdout = child.stdout.take().expect("its output");
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut lines = std::io::BufReader::new(stdout).lines();
        let first = lines.next().and_then(Result::ok);
        let second = lines.next().and_then(Result::ok);
        sender.send((first, second)).ok();
    });

    let printed = receiver.recv_timeout(std::time::Duration::from_secs(10));

    child.kill().ok();
    child.wait().ok();
    drop(stdin);

    assert_eq!(
        printed.ok(),
        Some((Some("3".to_string()), Some("one".to_string()))),
        "the lines should come out while the program still runs"
    );

    fs::remove_dir_all(output).ok();
}

/// What the `console_output` program writes when it isn't asking, given
/// two arguments: `write` starts no line, `print` adds one in order with
/// it, and `write_bytes` writes bytes that aren't text, 0 and 255 among
/// them, as they are.
const CONSOLE_OUTPUT: &[u8] = b"one two three\n\
    2 arguments, and text longer than a string can usually hold\n\
    P4\n\x00\xff\r\n\x1a\x7f\x80\x02end\n\
    no new line at the end";

/// Builds the `console_output` program for a target, in a folder of its
/// own named after `folder`.
fn console_output(target: &str, folder: &str) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/console_output");
    let output = generate(&source, target, folder);
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    output
}

/// `Console.write` and `Console.write_bytes` write text and bytes as they
/// are, with no line started after them, to the same output as
/// `Console.print` and in the order they're called, so stdout matches byte
/// for byte, NUL and 255 included.
#[test]
fn writes_text_and_bytes_without_new_lines() {
    if !has_c_compiler() {
        return;
    }

    let target = "test";
    let output = console_output(target, &format!("writes_{target}"));

    let ran = std::process::Command::new(output.join("program"))
        .args(["one", "two"])
        .output()
        .expect("it runs");

    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    assert_eq!(ran.stdout, CONSOLE_OUTPUT, "for the {target} target");
    assert!(ran.stderr.is_empty(), "for the {target} target");

    fs::remove_dir_all(output).ok();
}

/// Text `Console.write` wrote goes out before `Console.read_line` waits
/// for input, so a question shows before its answer is typed, even into a
/// pipe.
#[test]
fn writes_a_question_before_reading_the_answer() {
    if !has_c_compiler() {
        return;
    }

    let output = console_output("test", "writes_a_question");

    let mut child = std::process::Command::new(output.join("program"))
        .arg("ask")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("it runs");

    // The input is kept open, so the program waits for the answer.
    let stdin = child.stdin.take().expect("its input");
    let mut stdout = child.stdout.take().expect("its output");
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut question = [0u8; 11];
        let read = std::io::Read::read_exact(&mut stdout, &mut question);
        sender.send(read.map(|_| question.to_vec())).ok();
    });

    let asked = receiver.recv_timeout(std::time::Duration::from_secs(10));

    child.kill().ok();
    child.wait().ok();
    drop(stdin);

    assert_eq!(
        asked.ok().and_then(Result::ok),
        Some(b"Your name? ".to_vec()),
        "the question should come out while the program waits for its answer"
    );

    fs::remove_dir_all(output).ok();
}

/// A line longer than a string and an exit code outside 0 to 255 stop the
/// program.
#[test]
fn never_cuts_a_line_short() {
    if !has_c_compiler() {
        return;
    }

    let long_line = format!("{}\nok\n", "x".repeat(300));
    let said = |ran: &std::process::Output| {
        String::from_utf8_lossy(&ran.stdout).to_string() + &String::from_utf8_lossy(&ran.stderr)
    };

    let (checked, run) = console_input("test", "long_lines");

    let too_long = run(&long_line, &[]);
    assert_eq!(said(&too_long), "a line is longer than a string can hold\n");
    assert_eq!(too_long.status.code(), Some(1));

    let bad_code = run("stop\n", &["300"]);
    assert_eq!(said(&bad_code), "exit: code must satisfy Range(0, 255)\n");
    assert_eq!(bad_code.status.code(), Some(1));

    fs::remove_dir_all(checked).ok();
}

/// The desktop runtime reads a line a part at a time: lines longer than a
/// part, a "\r\n" split between two parts, a "\r" just before the end of the
/// input and zero bytes all read as they did a character at a time.
#[test]
fn reads_lines_longer_than_a_part() {
    if !has_c_compiler() {
        return;
    }

    let (output, run) = console_input("long_lines", "line_parts");
    let echoed = |line: &str| format!("{}\n{line}\n", line.len());
    let x = |count: usize| "x".repeat(count);

    // Each line as it's written, ending in "\n" or "\r\n", and as it's read.
    let lines = [
        ("a\0b\n".to_string(), "a\0b".to_string()),
        ("a\0\n".to_string(), "a\0".to_string()),
        ("\0".repeat(300) + "\n", "\0".repeat(300)),
        (x(254) + "\r\n", x(254)),
        (x(254) + "\ry\n", x(254) + "\ry"),
        (x(255) + "\r\n", x(255)),
        (x(256) + "\n", x(256)),
        (x(511) + "\n", x(511)),
        (x(600) + "\n", x(600)),
        (
            "a\r\rb\r".to_string() + &x(300) + "\r\n",
            "a\r\rb\r".to_string() + &x(300),
        ),
        ("end\r".to_string(), "end\r".to_string()),
    ];
    let input: String = lines.iter().map(|(written, _)| written.as_str()).collect();
    let expected: String = lines
        .iter()
        .map(|(_, read)| echoed(read))
        .collect::<String>()
        + "the end\n";

    let ran = run(&input, &[]);
    assert_eq!(String::from_utf8_lossy(&ran.stdout), expected);
    assert_eq!(ran.status.code(), Some(0));

    let full = run(&(x(255) + "\n" + &x(255)), &[]);
    assert_eq!(
        String::from_utf8_lossy(&full.stdout),
        echoed(&x(255)) + &echoed(&x(255)) + "the end\n"
    );

    let ends_on_a_return = run(&(x(254) + "\r"), &[]);
    assert_eq!(
        String::from_utf8_lossy(&ends_on_a_return.stdout),
        echoed(&(x(254) + "\r")) + "the end\n"
    );

    let too_long = run(&(x(601) + "\nok\n"), &[]);
    assert!(too_long.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&too_long.stderr),
        "a line is longer than a string can hold\n"
    );

    let return_past_the_room = run(&(x(600) + "\ry\n"), &[]);
    assert_eq!(
        String::from_utf8_lossy(&return_past_the_room.stderr),
        "a line is longer than a string can hold\n"
    );

    let fits_before_its_return = run(&(x(600) + "\r\nok"), &[]);
    assert_eq!(
        String::from_utf8_lossy(&fits_before_its_return.stdout),
        echoed(&x(600)) + &echoed("ok") + "the end\n"
    );

    fs::remove_dir_all(output).ok();
}

/// Environment variables to run a program with, as names and values.
type Variables<'v> = &'v [(&'v str, &'v str)];

/// Builds the `environment` program for a target, in a folder of its own,
/// and gives a way to run it with environment variables and the names to
/// look up.
fn environment(
    target: &str,
    folder: &str,
) -> (
    std::path::PathBuf,
    impl Fn(Variables, &[&str]) -> std::process::Output,
) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/environment");
    let output = generate(&source, target, folder);
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let program = output.join("program");

    let run = move |variables: Variables, names: &[&str]| {
        std::process::Command::new(&program)
            .env_clear()
            .envs(variables.iter().copied())
            .args(names)
            .output()
            .expect("it runs")
    };

    (output, run)
}

/// `Environment.get` gives a variable's value, an empty one included, and
/// None for one that isn't set or a name no variable can have. A value
/// longer than a string stops the program.
#[test]
fn reads_environment_variables() {
    if !has_c_compiler() {
        return;
    }

    let long = "v".repeat(300);
    let (checked, run) = environment("test", "environment");

    let found = run(
        &[("CROFT_HOME", "/home/croft"), ("CROFT_EMPTY", "")],
        &["CROFT_HOME", "CROFT_EMPTY", "CROFT_MISSING"],
    );
    assert_eq!(
        String::from_utf8_lossy(&found.stdout),
        "11\n/home/croft\n0\n\nunset\n"
    );
    assert_eq!(found.status.code(), Some(0));

    let odd_names = run(&[("CROFT_HOME", "x=y")], &["", "CROFT_HOME=x"]);
    assert_eq!(String::from_utf8_lossy(&odd_names.stdout), "unset\nunset\n");

    let too_long = run(&[("CROFT_LONG", &long)], &["CROFT_LONG"]);
    assert_eq!(
        String::from_utf8_lossy(&too_long.stderr),
        "an environment value is longer than a string can hold\n"
    );
    assert_eq!(too_long.status.code(), Some(1));

    fs::remove_dir_all(checked).ok();
}

/// std.encoding's hex, base64 and percent-encoding there and back, and the
/// CRC-16/CCITT-FALSE and CRC-32 check values.
#[test]
fn encodes_and_decodes_hex_base64_and_percents() {
    run_program("encoding");
}

/// `from_hex` and `to_hex` read and write bytes in a context that imports
/// them from std.encoding, and whole numbers in one that imports them from
/// std.text, in the same program.
#[test]
fn reads_hex_as_each_context_imports_it() {
    run_program("hex_both");
}

/// Hex longer than the string it goes into stops the program, as any other
/// string does.
#[test]
fn stops_on_hex_longer_than_a_string_holds() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/encoding_room");

    let output = generate(&source, "test", "encoding_room");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(ran.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "");
    assert_eq!(
        String::from_utf8_lossy(&ran.stderr),
        "hex text is longer than a string can hold\n"
    );
    fs::remove_dir_all(output).ok();
}

/// Methods and fields on constants.
#[test]
fn calls_methods_on_constants() {
    run_program("constant_methods");
}

/// Built-in standard types written with their standard context in front,
/// `std.collections.Map<String, Int>`, work wherever a type is written.
#[test]
fn writes_built_in_standard_types_with_their_context_in_front() {
    if !has_c_compiler() {
        return;
    }

    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/qualified_builtin_types");
    let output = generate(&source, "test", "qualified_builtin_types");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(String::from_utf8_lossy(&ran.stdout), "2\n");
    fs::remove_dir_all(output).ok();
}

/// Standard names written in full, such as `std.time.Date` and
/// `std.files.FileError.NotFound`, build and run with no import, which
/// brings in the standard contexts written in Croft they name.
#[test]
fn runs_standard_names_written_in_full_with_no_import() {
    run_program("qualified_standard_names");
}

/// Parts of a string that start at or past its end are empty, wherever the
/// start is, up to the largest `Int`.
#[test]
fn takes_empty_parts_past_the_end_of_a_string() {
    run_program("string_part_ends");
}

/// A part starting past the end of its text still points inside the text,
/// at its end: C leaves a pointer more than one past the end of an array
/// undefined, and on a 16-bit machine it wraps round the address space.
#[test]
fn keeps_string_parts_inside_their_text() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/string_part_ends");
    let output = generate(&source, "test", "string_part_ends_harness");
    let harness = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/harness/string_part_ends.c");
    fs::copy(harness, output.join("parts.c")).unwrap();

    let built = compile(
        &output,
        &["-I.", "parts.c", "croft_runtime.c", "-o", "parts"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("parts"))
        .output()
        .expect("the harness runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "2 3\n5 0\n5 0\n5 0\n5 0\n"
    );

    fs::remove_dir_all(output).ok();
}

/// The runs of `byte_items`: where a byte goes into `Bytes`, the number given,
/// and whether a checked build stops there.
const BYTE_ITEMS: [(&str, bool); 9] = [
    ("literal 7", false),
    ("literal 300", true),
    ("literal -1", true),
    ("add 255", false),
    ("add 300", true),
    ("add -1", true),
    ("set 0", false),
    ("set 256", true),
    ("set -2147483648", true),
];

/// A byte worked out while the program runs stops the program when it isn't
/// from 0 to 255, in a literal as in `add` and `set`.
#[test]
fn stops_at_a_byte_past_255() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/byte_items");
    let output = generate(&source, "test", "byte_items");

    let folder = &output;
    let built = compile(folder, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |folder: &Path, case: &str| {
        let ran = std::process::Command::new(folder.join("program"))
            .args(case.split(' '))
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    for (case, stops) in BYTE_ITEMS {
        let expected = match stops {
            true => (Some(1), "a byte is from 0 to 255".to_string()),
            false => (Some(0), String::new()),
        };

        assert_eq!(run(&output, case), expected, "{case}");
    }

    fs::remove_dir_all(output).ok();
}

/// A string or `Bytes` longer than a parameter's size stops the program at
/// the call, so the body of a function or an adapter never works with more
/// than it was written for. A
/// port the runtime supplies takes any length, and so does a constraint,
/// whose arithmetic on the length is checked for the length it's given.
#[test]
fn checks_values_longer_than_their_parameters() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/long_arguments");
    let output = generate(&source, "test", "long_arguments");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let checked = output.join("program");

    let run = |program: &Path, case: &str| {
        let ran = std::process::Command::new(program)
            .arg(case)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stdout).trim().to_string(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    let printed = |text: &str| (Some(0), text.to_string(), String::new());
    let stopped = |message: &str| (Some(1), String::new(), message.to_string());
    let fits = format!("1200000000\n{}", "x".repeat(20));

    assert_eq!(run(&checked, "fits"), printed(&fits));

    assert_eq!(
        run(&checked, "text"),
        stopped("scaled: s is longer than 32 characters")
    );

    assert_eq!(
        run(&checked, "kept"),
        stopped("keep: s is longer than 32 characters")
    );

    assert_eq!(
        run(&checked, "bytes"),
        stopped("weigh: b is longer than 64 bytes")
    );

    assert_eq!(
        run(&checked, "adapter"),
        stopped("log_weigh: text is longer than 32 characters")
    );

    assert_eq!(
        run(&checked, "limited"),
        stopped("limited: s must satisfy Length(0, 10)")
    );

    assert_eq!(
        run(&checked, "constraint"),
        stopped("a whole number doesn't fit in 32 bits")
    );

    assert_eq!(run(&checked, "print"), printed(&"x".repeat(40)));

    fs::remove_dir_all(output).ok();
}

/// A function's result with no `Length` is as long as its body can give
/// back, even an `@extern` one's, so a long string or `Bytes` comes back
/// whole from a function, an early return and a literal. A result with a
/// `Length`, a port's included, stops the program when it's given more,
/// naming the function and its `Length`.
#[test]
fn names_what_gives_back_a_value_longer_than_its_result() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/long_results");
    let output = generate(&source, "test", "long_results");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let checked = output.join("program");

    let run = |program: &Path, case: &str| {
        let ran = std::process::Command::new(program)
            .arg(case)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stdout).trim().to_string(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    let printed = |text: &str| (Some(0), text.to_string(), String::new());
    let stopped = |message: &str| (Some(1), String::new(), message.to_string());

    assert_eq!(run(&checked, "fits"), printed(&"X".repeat(20)));

    for case in ["function", "early", "service"] {
        assert_eq!(run(&checked, case), printed(&"X".repeat(40)), "{case}");
    }

    assert_eq!(run(&checked, "bytes"), printed("80"));

    assert_eq!(
        run(&checked, "literal"),
        printed(
            "Good evening, and welcome aboard the late ferry to the islands. Please keep \
             your tickets ready for the crew."
        )
    );

    assert_eq!(
        run(&checked, "adapter"),
        stopped("echo: the result must satisfy Length(0, 32)")
    );

    assert_eq!(
        run(&checked, "capped"),
        stopped("capped: the result must satisfy Length(0, 36)")
    );

    fs::remove_dir_all(output).ok();
}

/// A constraint reads the string or `Bytes` it checks where it is, at any
/// length, wherever it's checked: on a parameter, a field, a `let` or a
/// result, and in its arguments. What its body makes from it is as long as
/// it needs to be, and a `Length` on its own parameter is checked too.
#[test]
fn checks_long_values_against_constraints_in_place() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/constraint_views");
    let output = generate(&source, "test", "constraint_views");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let checked = output.join("program");

    let run = |program: &Path, case: &str| {
        let ran = std::process::Command::new(program)
            .arg(case)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stdout).trim().to_string(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    let printed = |text: &str| (Some(0), text.to_string(), String::new());
    let stopped = |message: &str| (Some(1), String::new(), message.to_string());
    let loud = "A".repeat(42);

    let cases = [
        ("shout", printed(&loud)),
        (
            "long_shout",
            stopped("shout: note must satisfy Length(0, 100)"),
        ),
        ("quiet_shout", stopped("shout: note must satisfy Shouting")),
        ("memo", printed(&loud)),
        ("quiet_memo", stopped("Memo: text must satisfy Shouting")),
        ("let", printed(&loud)),
        ("result", printed(&loud)),
        (
            "quiet_result",
            stopped("echo: the result must satisfy Shouting"),
        ),
        ("brief", stopped("Brief: text must satisfy Length(0, 10)")),
        ("begins", printed(&loud)),
        ("bytes", printed("84")),
        ("odd_bytes", stopped("run: let data must satisfy Even")),
    ];

    for (case, expected) in cases {
        assert_eq!(run(&checked, case), expected, "{case}");
    }

    fs::remove_dir_all(output).ok();
}

/// Float sums, products, quotients, comparisons and the number functions.
#[test]
fn works_out_floats() {
    run_program("floats");
}

/// The square root of a number below zero, only known while running, stops
/// the program.
#[test]
fn stops_at_the_square_root_of_a_number_below_zero() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/floats");

    let output = generate(&source, "test", "floats_below");
    let built = compile(
        &output,
        &["croft_runtime.c", "program.c", "-o", "program", "-lm"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .arg("below")
        .output()
        .expect("it runs");

    assert_eq!(ran.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&ran.stderr).trim(),
        "sqrt's number is below zero"
    );
    fs::remove_dir_all(output).ok();
}

/// Whole numbers written where a `Float` is expected are written as C
/// `double`s, so `10 / 4` gives 2.5 there.
#[test]
fn works_out_whole_numbers_as_floats() {
    run_program("whole_floats");
}

/// Whole numbers where a `Decimal` is expected, literals and `Int` values
/// alike, are made `Decimal`s before the arithmetic, so `10 / 4` gives 2.50
/// there and 2 as an `Int`.
#[test]
fn works_out_whole_numbers_as_decimals() {
    run_program("whole_decimals");
}

/// A target built with z88dk, whose `Float` keeps 24 bits of digits, isn't
/// built with a whole number it can't hold exactly as a `Float`. Other
/// targets are, and so is a big number it holds exactly, such as 2^24 + 2.
#[test]
fn a_z88dk_target_is_not_built_with_a_whole_float_it_cant_hold() {
    let folder = std::env::temp_dir().join(format!("croft_float_digits_{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(&folder).unwrap();

    let source = "module probe\n\
                  \n\
                  fn exact(): Float { 16777218 + 0x1000000 - 16777216 }\n\
                  \n\
                  fn far(x: Float): Float { x * -16777217 }\n\
                  \n\
                  @io\nfn run(): Unit {\n  let near = far(exact())\n}\n";

    let manifest = "[package]\nname = \"float_digits\"\n\n\
                    [target.desktop]\nmain = \"probe.run\"\n\n\
                    [target.zx]\nmain = \"probe.run\"\ncc = \"zcc +zx -compiler=sdcc\"\n";

    fs::write(folder.join("main.croft"), source).unwrap();
    fs::write(folder.join("croft.toml"), manifest).unwrap();

    let program = support::check_program(&folder);
    fs::remove_dir_all(&folder).ok();

    assert!(croft_codegen::generate(&program, "desktop").is_ok());

    let error = croft_codegen::generate(&program, "zx")
        .err()
        .expect("an error");

    assert_eq!(
        error,
        "main.croft:5:32: `16777217` can't be held exactly by a `Float` on target `zx`, since z88dk gives a `Float` 24 bits for its digits: use a number nearer 0, or write `16777217.0` if the nearest `Float` will do"
    );
}

/// A number written with an exponent is written as a `Float`, as
/// `16777217.0` is, so a z88dk target takes the nearest `Float` to it even
/// when it's whole and the `Float` can't hold it exactly.
#[test]
fn a_z88dk_target_is_built_with_a_whole_float_written_with_an_exponent() {
    let folder = std::env::temp_dir().join(format!("croft_float_exponent_{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(&folder).unwrap();

    let source = "module probe\n\
                  \n\
                  fn far(x: Float): Float { x * -1.6777217e7 + 1e9 }\n\
                  \n\
                  @io\nfn run(): Unit {\n  let near = far(2.5)\n}\n";

    let manifest = "[package]\nname = \"float_exponent\"\n\n\
                    [target.zx]\nmain = \"probe.run\"\ncc = \"zcc +zx -compiler=sdcc\"\n";

    fs::write(folder.join("main.croft"), source).unwrap();
    fs::write(folder.join("croft.toml"), manifest).unwrap();

    let program = support::check_program(&folder);
    fs::remove_dir_all(&folder).ok();

    assert!(croft_codegen::generate(&program, "zx").is_ok());
}

/// `-` on a `Float` keeps its decimal places, and a `Range` on a `Float`
/// takes bounds with them: broken on a field, it stops the program.
#[test]
fn negates_and_ranges_floats() {
    run_program("float_ranges");

    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/float_ranges");
    let output = generate(&source, "test", "float_ranges_hot");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .arg("hot")
        .output()
        .expect("it runs");

    assert_eq!(ran.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&ran.stderr).trim(),
        "Reading: celsius must satisfy Range(COLDEST, HOTTEST)"
    );
    fs::remove_dir_all(output).ok();
}

/// The checks a `set` makes when its new value is copied over the old one,
/// each broken by one argument, for a `with` and for a call that write
/// straight into the `let`.
const RECORDS_IN_PLACE: [(&str, &str); 9] = [
    ("invariant", "State must satisfy Calm"),
    ("invariant_call", "State must satisfy Calm"),
    ("length", "State: first is longer than 8 characters"),
    ("length_call", "State: first is longer than 8 characters"),
    ("let", "run: let span must satisfy Narrow"),
    ("let_call", "run: let span must satisfy Narrow"),
    ("range", "State: level must satisfy Range(0, 200)"),
    ("range_call", "State: level must satisfy Range(0, 200)"),
    ("list", "State: seen must satisfy Length(0, 6)"),
];

/// `set state = step(state, n)` hands `step` the `let` itself to write its
/// result into, and `step`'s `with` changes the fields there, so neither
/// side copies the whole value. Every value still reads as it was before
/// the `set`, and every check the copying way makes still stops the program.
#[test]
fn writes_records_in_place() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/records_in_place");
    let output = generate(&source, "test", "records_in_place");
    let program = fs::read_to_string(output.join("program.c")).expect("the program");

    let step = (program.lines())
        .find(|line| line.trim_start().starts_with("moves_step(&"))
        .expect("a call to `step`");

    let arguments: Vec<&str> = (step.trim().trim_end_matches(");"))
        .trim_start_matches("moves_step(")
        .split(", ")
        .collect();

    assert_eq!(arguments.first(), arguments.last(), "{step}");

    let body = (program.split("void moves_step(").nth(1))
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("the body of `step`");

    assert!(!body.contains("moves_State t"), "{body}");

    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |folder: &Path, case: &str| {
        let ran = std::process::Command::new(folder.join("program"))
            .args([case].into_iter().filter(|case| !case.is_empty()))
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    assert_eq!(run(&output, ""), (Some(0), String::new()));

    for (case, message) in RECORDS_IN_PLACE {
        assert_eq!(run(&output, case), (Some(1), message.to_string()), "{case}");
    }

    fs::remove_dir_all(output).ok();
}

/// Adding to the end of the string or `Bytes` being set writes the new part
/// straight onto its end, and parts read from it itself see it as it was.
/// Split parts borrow from a string nothing sets while they're kept, and
/// are copied from one that changes.
#[test]
fn adds_to_a_string_in_place() {
    run_program("string_appends");
}

/// A string or `Bytes` grown in place past its room, its `let`'s `Length`
/// or its field's room stops the program with the message copying it there
/// gives, letters and bytes added one at a time too.
#[test]
fn stops_a_string_grown_in_place_past_its_room() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/string_appends");

    let run = |target: &str, argument: &str| {
        let output = generate(
            &source,
            target,
            &format!("string_appends_{target}_{argument}"),
        );
        let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );

        let ran = std::process::Command::new(output.join("program"))
            .arg(argument)
            .output()
            .expect("it runs");

        fs::remove_dir_all(output).ok();

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stdout).trim().to_string(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    let stopped = |message: &str| (Some(1), String::new(), message.to_string());

    assert_eq!(
        run("grow", "plain"),
        stopped("grow_run: let plain must satisfy Length(0, 32)")
    );

    assert_eq!(
        run("grow", "short"),
        stopped("grow_run: let short must satisfy Length(0, 10)")
    );

    assert_eq!(
        run("grow", "field"),
        stopped("Note: text is longer than 12 characters")
    );

    assert_eq!(
        run("grow", "bytes"),
        stopped("grow_run: let data must satisfy Length(0, 64)")
    );

    assert_eq!(
        run("grow", "marks"),
        stopped("Note: marks holds at most 6 bytes")
    );

    assert_eq!(
        run("grow", "letters"),
        stopped("grow_run: let short must satisfy Length(0, 10)")
    );

    assert_eq!(
        run("grow", "small"),
        stopped("grow_run: let small must satisfy Length(0, 10)")
    );

    assert_eq!(
        run("grow", "ticks"),
        stopped("Note: marks holds at most 6 bytes")
    );

    assert_eq!(run("grow", "big"), stopped("a byte is from 0 to 255"));
}

/// `set text = text + ...` and `set bytes = bytes.add(byte)` join nothing
/// into a new string or `Bytes` to copy back in a service, and a string nothing sets
/// afterwards is split into parts that borrow from it.
#[test]
fn copies_no_string_to_add_to_it() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/string_appends");
    let output = generate(&source, "test", "string_appends_c");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    let check = function_body(&program, "void appending_check_run(");
    let joins = check.matches("croft_string_join(").count();

    // Only `+`s that start with another string, or read the one being set,
    // join: `text + text`, `short`'s two, `"x" + short` and the two that
    // start with a number.
    assert_eq!(joins, 6, "{check}");
    assert!(check.contains("croft_string_append("), "{check}");

    // A part of at most one character, `","` or a letter's one-letter
    // `code`, is written straight onto the end while there's room.
    assert!(check.contains("] = \",\"[0];"), "{check}");
    assert!(check.contains(".length == 1)"), "{check}");

    // Only `log + log` joins `Bytes`.
    let bytes_joins = check.matches("croft_bytes_join(").count();
    assert_eq!(bytes_joins, 1, "{check}");
    assert!(check.contains("croft_bytes_append("), "{check}");

    // `parts` borrows. `before`, `split`, `pieces` and `first` are copied,
    // and so are the parts read outside a `let`: `short.slice(0, 1)` and
    // the second `words.split(" ")`.
    let borrowed = check.matches("] = croft_string_part(").count();
    let copied = check
        .matches("croft_string_copy(croft_string_part(")
        .count();
    assert_eq!((borrowed, copied), (1, 6), "{check}");

    // `add` writes its byte straight onto the end, with no copy of the
    // `Bytes`.
    assert!(!check.contains("croft_bytes_add("), "{check}");

    fs::remove_dir_all(output).ok();
}

/// A 2007-term sum of a ranged number, in nine bracketed chains so it stays
/// inside the nesting limit, and 41 constants that each read the next one
/// twice. Working each out again wherever it's read made the C take minutes,
/// or years for the constants, to write; it now takes well under a second.
#[test]
fn writes_long_sums_and_constants_that_read_each_other_quickly() {
    let folder = std::env::temp_dir().join(format!("croft_long_sums_{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();

    let chain = vec!["x"; 223].join(" + ");
    let sum = vec![format!("({chain})"); 9].join(" + ");

    let mut constants = String::from("const SQUARE_40: Int = 1\n");

    for at in 0..40 {
        let next = at + 1;
        constants.push_str(&format!(
            "const SQUARE_{at}: Int = SQUARE_{next} * SQUARE_{next}\n"
        ));
    }

    let source = format!(
        "module sums\n\n\
         error WrongAnswer\n\n\
         {constants}\n\
         fn sum(x: Int & Range(0, 9)): Int {{ {sum} + SQUARE_0 }}\n\n\
         fn check(ok: Bool): Result<Unit, WrongAnswer> {{\n  \
           if ok {{\n    Ok(Unit)\n  }}\n  \
           Err(WrongAnswer)\n\
         }}\n\n\
         @io\n\
           fn run(): Result<Unit, WrongAnswer> {{ check(sum(9) == 18064) }}\n\
         "
    );

    fs::write(folder.join("sums.croft"), source).unwrap();
    fs::write(
        folder.join("croft.toml"),
        "[package]\nname = \"long_sums\"\n\n[target.test]\nmain = \"sums.run\"\n",
    )
    .unwrap();

    let started = std::time::Instant::now();
    let output = generate(&folder, "test", "long_sums");
    let took = started.elapsed();

    assert!(took.as_secs() < 10, "writing the C took {took:?}");
    fs::remove_dir_all(output).ok();

    run_program_at(&folder, "long_sums");
    fs::remove_dir_all(folder).ok();
}

/// The decimal arithmetic a program uses is written into its own
/// `program.c` beside the whole-number arithmetic, so the C compiler can
/// inline a multiply or a divide in a loop. Turning a decimal into text or
/// back isn't done in a loop, so it stays in the runtime.
#[test]
fn writes_decimal_arithmetic_into_the_program() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/arithmetic");
    let output = generate(&source, "test", "decimal_arithmetic_in_program");
    let program = fs::read_to_string(output.join("program.c")).unwrap();
    let runtime = fs::read_to_string(output.join("croft_runtime.c")).unwrap();

    for function in [
        "croft_int croft_decimal_multiply(croft_int a, croft_int b, croft_int scale)\n{",
        "croft_int croft_decimal_divide(croft_int a, croft_int b, croft_int scale)\n{",
    ] {
        assert!(program.contains(function), "program.c lacks {function}");
        assert!(
            !runtime.contains(function),
            "croft_runtime.c has {function}"
        );
    }

    assert!(runtime.contains("void croft_decimal_to_string(croft_int value"));
    assert!(!program.contains("void croft_decimal_to_string(croft_int value"));
    fs::remove_dir_all(output).ok();
}

/// Maps and sets with room for more than 32 entries find keys through a
/// hash index kept beside their entries: keys whose hashes point to the
/// same slot, keys removed from the middle of such a run, a full map,
/// string, record and enum keys, and a map kept in a value's field.
#[test]
fn finds_keys_of_large_maps_and_sets_through_a_hash_index() {
    run_program("hashed_collections");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/hashed_collections");
    let output = generate(&source, "test", "hashed_collections_c");
    let header = fs::read_to_string(output.join("program.h")).expect("program.h");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    // A map with room for 64 entries has 128 slots, each a byte; a set with
    // room for 300 has 1024, each two.
    assert!(header.contains("croft_u8 slots[128];"), "{header}");
    assert!(header.contains("croft_u16 slots[1024];"), "{header}");

    let check = function_body(&program, "void hashed_colliding(");
    assert!(check.contains("CROFT_SLOT("), "{check}");

    fs::remove_dir_all(output).ok();
}

/// Maps and sets with room for 32 entries or fewer keep no hash index and
/// no hash functions, so on an 8-bit machine they cost what they did.
#[test]
fn keeps_no_hash_index_for_small_maps_and_sets() {
    for name in ["collections", "small_collections"] {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/programs")
            .join(name);
        let output = generate(&source, "test", &format!("{name}_unindexed"));

        for file in ["program.h", "program.c", "croft_runtime.c"] {
            let c = fs::read_to_string(output.join(file)).expect(file);

            for word in ["slots", "CROFT_SLOT(", "croft_index_", "_hash"] {
                assert!(!c.contains(word), "{name}: {file} has {word}");
            }
        }

        fs::remove_dir_all(output).ok();
    }
}

/// One key more than a large map's `Length` allows stops the program with
/// the `let`'s rule.
#[test]
fn stops_at_a_full_large_map() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/hashed_collections");

    let run = |target: &str| {
        let output = generate(&source, target, &format!("hashed_collections_{target}"));
        let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{target}: {}",
            String::from_utf8_lossy(&built.stderr)
        );

        let ran = std::process::Command::new(output.join("program"))
            .output()
            .expect("it runs");

        fs::remove_dir_all(output).ok();

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stdout).trim().to_string(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    assert_eq!(
        run("full"),
        (
            Some(1),
            String::new(),
            "overfill_run: let marks must satisfy Length(0, 64)".to_string()
        )
    );
}

/// Removing a key from a map keeps the other keys in the order they were
/// added, from the start, the middle and the end, in a small map and in a
/// large one with a hash index, which still finds every key it holds. Maps
/// in a value's fields keep that order too.
#[test]
fn keeps_the_order_of_a_map_after_a_remove() {
    run_program("map_order");
}

/// A literal longer than a string or `Bytes` with no `Length` holds keeps
/// its own size in a `let` that nothing sets, in a loop and inside `Some`,
/// so it's never cut short, and so does a private
/// function's parameter it's passed to.
#[test]
fn keeps_long_literals_whole() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/long_literals");
    let output = generate(&source, "test", "long_literals");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let checked = output.join("program");

    let run = |program: &Path, case: &str| {
        let ran = std::process::Command::new(program)
            .arg(case)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stdout).trim().to_string(),
            String::from_utf8_lossy(&ran.stderr).trim().to_string(),
        )
    };

    let printed = |text: &str| (Some(0), text.to_string(), String::new());
    let line = "Good evening, and welcome aboard the late ferry to the islands.";

    for (case, expected) in [
        ("let", format!("{line}\n63")),
        ("loop", "63\n63".to_string()),
        ("some", line.to_string()),
        ("bytes", "70".to_string()),
        ("argument", line.to_string()),
    ] {
        assert_eq!(run(&checked, case), printed(&expected), "{case}");
    }

    fs::remove_dir_all(output).ok();
}

/// A `let` that `set` changes, a private function's result and parameter,
/// a context function that isn't exported, text joined from literals, a
/// list of literals and a `match` giving literals are kept in their
/// inferred size, so none is cut to the 8 characters a string with no
/// `Length` holds. A string set from itself in a loop has no end the
/// compiler can see, so it keeps the target's 8 and stops the program past
/// them.
#[test]
fn keeps_values_in_their_inferred_size() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/inferred_sizes");
    let checked_output = generate(&source, "test", "inferred_sizes");

    let output = &checked_output;
    let built = compile(output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |output: &Path, arguments: &[&str]| {
        let ran = std::process::Command::new(output.join("program"))
            .args(arguments)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stdout).to_string(),
            String::from_utf8_lossy(&ran.stderr).to_string(),
        )
    };

    let whole = "Bartholomew Fitzwilliam of the Western Isles\n\
                 Good evening, and welcome aboard the late ferry to the islands.\n\
                 Good evening, and welcome aboard the late ferry 1\n\
                 Welcome to the harbour master's office\n\
                 Leith to Rotterdam, then on to Hamburg\n\
                 Leith to Rotterdam to Hamburg\n\
                 Leith\n\
                 Leith has the longest quay on the whole of the east coast\n\
                 Welcome to Leith, where the late ferry ties up for the night.\n";

    let fits = (Some(0), format!("{whole}ababab\n"), String::new());
    assert_eq!(run(&checked_output, &["a"]), fits);

    let stopped = run(&checked_output, &["a", "b"]);
    assert_eq!(stopped.0, Some(1));
    assert_eq!(stopped.2, "run: let report must satisfy Length(0, 8)\n");

    fs::remove_dir_all(checked_output).ok();
}

/// A `let` that nothing sets is kept in its written `Length` when its value
/// can be longer: a longer value stops the program with the `let`'s own
/// message.
#[test]
fn keeps_a_let_in_its_written_length() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/written_lengths");
    let checked_output = generate(&source, "test", "written_lengths");

    let output = &checked_output;
    let built = compile(output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let run = |output: &Path, word: &str| {
        let ran = std::process::Command::new(output.join("program"))
            .arg(word)
            .output()
            .expect("it runs");

        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stdout).to_string(),
            String::from_utf8_lossy(&ran.stderr).to_string(),
        )
    };

    let fits = (Some(0), "abc...!\n7\n".to_string(), String::new());
    assert_eq!(run(&checked_output, "abc"), fits);

    let stopped = run(&checked_output, "abcdefghijkl");
    assert_eq!(stopped.0, Some(1));
    assert_eq!(stopped.2, "run: let more must satisfy Length(0, 10)\n");

    fs::remove_dir_all(checked_output).ok();
}

/// A whole-number constant that fits a C `int` is written as one, so an
/// 8-bit machine works out sums with it in an `int`, and one that doesn't
/// is a `long`. Sums past what an `int` holds still come out right, with
/// constants alone, with numbers passed in and with one the target sets.
#[test]
fn writes_constants_that_fit_an_int_as_ints() {
    run_program("whole_constants");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/whole_constants");
    let output = generate(&source, "test", "whole_constants_c");
    let header = fs::read_to_string(output.join("program.h")).expect("program.h");

    for define in [
        "#define whole_SIDE (300)\n",
        "#define whole_STEP (8)\n",
        "#define whole_BELOW (-5)\n",
        "#define whole_SET (400)\n",
        "#define whole_WIDE (70000L)\n",
    ] {
        assert!(header.contains(define), "no `{define}` in:\n{header}");
    }

    fs::remove_dir_all(output).ok();
}

/// Whole numbers kept in narrow C types of different signs are multiplied,
/// divided and taken the remainder of with one side cast to `int`, since
/// z88dk's zsdcc gets a `signed char` times an `unsigned char` wrong.
/// Bytes of the same sign are left as they are.
#[test]
fn casts_one_side_of_mixed_sign_bytes_to_int() {
    run_program("mixed_signs");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/mixed_signs");
    let output = generate(&source, "test", "mixed_signs_c");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    let times = function_body(&program, "void signs_times(");
    assert!(times.contains("((int) v_step * v_passed)"), "{times}");

    let bounced = function_body(&program, "void signs_bounced(");
    assert!(bounced.contains("croft_i8 v_step_x;"), "{bounced}");
    assert!(bounced.contains("((int) v_step_x * v_passed)"), "{bounced}");

    let shared = function_body(&program, "void signs_shared(");
    assert!(shared.contains("((int) v_number / v_by)"), "{shared}");

    let left_over = function_body(&program, "void signs_left_over(");
    assert!(left_over.contains("((int) v_number % v_by)"), "{left_over}");

    let flipped = function_body(&program, "void signs_flipped(");
    assert!(flipped.contains("((int) v_step * -1)"), "{flipped}");

    let moved = function_body(&program, "void signs_moved(");
    assert!(
        moved.contains("((int) ((*p_ball).step) * (*p_ball).speed)"),
        "{moved}"
    );

    let scaled = function_body(&program, "void signs_scaled(");
    assert!(scaled.contains("(v_number * v_by)"), "{scaled}");

    let signed_pair = function_body(&program, "void signs_signed_pair(");
    assert!(signed_pair.contains("(v_step * v_by)"), "{signed_pair}");

    fs::remove_dir_all(output).ok();
}

/// `clamp` of numbers whose ranges fit a C `int`, with a low that can't be
/// above its high, is worked out in an `int` with nothing to check, and
/// `max` of narrow numbers is a narrow `let`. A `clamp` whose low and high
/// may cross is still checked by `croft_int_clamp`, and sums with the
/// results past what an `int` holds still come out right.
#[test]
fn clamps_narrow_numbers_in_an_int() {
    run_program("narrow_clamps");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/narrow_clamps");
    let output = generate(&source, "test", "narrow_clamps_c");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    let camera = function_body(&program, "void clamps_camera(");
    assert!(camera.contains("croft_i16 v_highest;"), "{camera}");
    assert!(
        camera.contains("CROFT_CLAMP(clamped, 0, v_highest)"),
        "{camera}"
    );
    assert!(!camera.contains("croft_int_clamp"), "{camera}");

    let kept = function_body(&program, "void clamps_kept(");
    assert!(kept.contains("croft_int_clamp("), "{kept}");

    fs::remove_dir_all(output).ok();
}

/// The answer of `min`, `max` or `clamp` given to a narrow field through a
/// pointer is held in a local first. cc65 with `-Cl` reads a narrow
/// parameter from the wrong place on its stack when C's `?:` stores its
/// answer straight through a pointer (croftlang/lang#433).
#[test]
fn holds_a_narrow_choice_in_a_local_before_a_field_takes_it() {
    run_program("narrow_choices");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/narrow_choices");
    let output = generate(&source, "test", "narrow_choices_c");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    let shown = function_body(&program, "void choices_shown(");
    assert!(
        shown.contains("chosen = (croft_u8) (CROFT_MIN(v_room, p_digits));"),
        "{shown}"
    );
    assert!(shown.contains("(*out).count = chosen;"), "{shown}");

    let kept = function_body(&program, "void choices_kept(");
    assert!(
        kept.contains("chosen = (croft_u8) (CROFT_CLAMP(p_digits, 0, v_room));"),
        "{kept}"
    );
    assert!(kept.contains("(*out).count = chosen;"), "{kept}");

    let wide = function_body(&program, "void choices_wide(");
    assert!(wide.contains("croft_i16 chosen;"), "{wide}");
    assert!(wide.contains("(*out).count = chosen;"), "{wide}");

    fs::remove_dir_all(output).ok();
}

/// Constants with constraints: a `Length` sizes a string or list constant,
/// so text longer than a string holds is kept whole. One made with `max`
/// or `clamp` is a number in the header, worked out when the program is
/// compiled, and so is a `Range` that reads it.
#[test]
fn keeps_constants_in_their_lengths() {
    run_program("constant_constraints");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/constant_constraints");
    let output = generate(&source, "test", "constant_constraints_c");
    let header = fs::read_to_string(output.join("program.h")).expect("program.h");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    assert!(
        header.contains("#define constants_WIDEST (300)"),
        "{header}"
    );
    assert!(header.contains("#define constants_LAST (320)"), "{header}");

    let init = function_body(&program, "void croft_init(void)");
    assert!(!init.contains("constants_WIDEST"), "{init}");
    assert!(!init.contains("constants_LAST"), "{init}");

    let at_most = function_body(&program, "void constants_at_most(");
    assert!(!at_most.contains("constants_WIDEST"), "{at_most}");

    fs::remove_dir_all(output).ok();
}

/// A constant whose value `croft check` can't work out is checked against
/// its constraints when the program starts, with the constraint's message.
#[test]
fn checks_constants_croft_check_cant_work_out() {
    if !has_c_compiler() {
        return;
    }

    let program = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/constant_constraints");
    let source = fs::read_to_string(program.join("constants.croft")).unwrap();

    let cases = [
        (
            "total",
            "Range(0, 200)",
            "Range(0, 100)",
            "TOTAL must satisfy Range(0, 100)",
        ),
        (
            "code",
            "Length(0, 8) = ",
            "Length(0, 6) = ",
            "CODE must satisfy Length(0, 6)",
        ),
    ];

    for (name, from, to, message) in cases {
        let folder = std::env::temp_dir().join(format!(
            "croft_constant_constraints_{name}_{}",
            std::process::id()
        ));

        fs::create_dir_all(&folder).unwrap();
        fs::copy(program.join("croft.toml"), folder.join("croft.toml")).unwrap();
        fs::write(folder.join("constants.croft"), source.replace(from, to)).unwrap();

        let target = "test";
        let output = generate(&folder, target, &format!("constant_constraints_{name}"));
        let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );

        let ran = std::process::Command::new(output.join("program"))
            .output()
            .expect("it runs");

        assert_eq!(
            (
                ran.status.code(),
                String::from_utf8_lossy(&ran.stderr).trim()
            ),
            (Some(1), message),
            "{name} on {target}"
        );

        fs::remove_dir_all(output).ok();

        fs::remove_dir_all(folder).ok();
    }
}

/// `to_float`, `round` and `floor`, with halves and numbers below zero.
#[test]
fn turns_whole_numbers_into_floats_and_back() {
    run_program("float_conversions");
}

/// `round` and `floor` give a whole number only when it fits in 32 bits.
/// One that doesn't, an infinity, or a Float that isn't a number stops the
/// program. Neither needs the C maths library to link.
#[test]
fn rounds_floats_to_whole_numbers_in_32_bits() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/float_conversions");
    let checked = generate(&source, "edges", "float_conversions_edges");

    let folder = &checked;
    let built = compile(folder, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let program = fs::read_to_string(folder.join("program.c")).expect("the program");
    assert!(!program.contains("math.h"), "{program}");

    let run = |folder: &Path, arguments: &str| {
        let ran = std::process::Command::new(folder.join("program"))
            .args(arguments.split(' '))
            .output()
            .expect("it runs");

        let printed = format!(
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );

        (ran.status.code(), printed.trim().to_string())
    };

    let gives = |answer: &str| (Some(0), answer.to_string());
    let too_big = (Some(1), "a whole number doesn't fit in 32 bits".to_string());

    let cases = [
        ("round 5 2", gives("2")),
        ("round 7 2", gives("4")),
        ("round -3 2", gives("-2")),
        ("round -5 2", gives("-2")),
        ("floor -5 2", gives("-3")),
        ("floor 5 2", gives("2")),
        ("round 2147483647 1", gives("2147483647")),
        ("floor -2147483648 1", gives("-2147483648")),
        ("round_times 65536 32768", too_big.clone()),
        ("floor_times -65536 32769", too_big.clone()),
        ("round 1 0", too_big.clone()),
        ("floor -1 0", too_big.clone()),
        ("round 0 0", too_big.clone()),
    ];

    for (arguments, expected) in cases {
        assert_eq!(run(&checked, arguments), expected, "{arguments}");
    }

    fs::remove_dir_all(checked).ok();
}

/// On a target whose lengths have 32 bits, values over 64 KiB are kept in
/// static storage: three lists of a million numbers in one operation fit
/// the default 1 MiB stack, `croft size` names each, and operations and
/// functions called many times, in loops, start each call from their own
/// values.
#[test]
fn keeps_values_over_64_kib_in_static_storage() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/static_values");
    let program = support::check_program(&source);

    let target = "test";
    let output = generate(&source, target, &format!("static_values_c_{target}"));
    let c = fs::read_to_string(output.join("program.c")).unwrap();

    assert!(c.contains("    static croft_list_int t_3;"), "{c}");
    fs::remove_dir_all(output).ok();

    let report = croft_codegen::size_report(&program, target).unwrap();

    let croft_codegen::Stack::Deepest { bytes, .. } = report.stack else {
        panic!("no recursion here");
    };

    assert!(bytes < 65536, "{bytes}");
    assert!(report.static_data > 3 * 4000000, "{}", report.static_data);

    let sums: Vec<&str> = (report.static_values.iter())
        .filter(|value| value.function == "kept_sums")
        .map(|value| value.holds.as_str())
        .collect();

    assert_eq!(sums.len(), 3, "{:?}", report.static_values);
    assert!(sums.iter().all(|holds| holds.contains(" at ")), "{sums:?}");
    assert!(sums[0].starts_with("`a` at ") && sums[0].ends_with("main.croft:30"));

    run_target_with_indexes_checked("static_values", target);
}

/// A value over 64 KiB stays on the stack where a call of its function can
/// start while another is going: in a step that a chain lists twice, and in
/// a function that can wait at a port in a program that spawns tasks. A function that never runs
/// twice at once keeps its value static, and every answer comes out right.
#[test]
fn keeps_values_on_the_stack_where_calls_overlap() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/static_values_reentry");
    let output = generate(&source, "test", "static_values_reentry_c");
    let c = fs::read_to_string(output.join("program.c")).unwrap();

    // The C of the function named `name`, from its signature to its end.
    let body = |name: &str| {
        let start = c.find(&format!("\nvoid {name}(")).expect(name);
        let end = c[start..].find("\n}\n").unwrap();

        c[start..start + end].to_string()
    };

    assert!(body("again_tripled_sum").contains("    static croft_list_int t;"));

    // `run` is where the program starts, so it never runs twice at once.
    assert!(body("again_run").contains("    static croft_list_int t"));

    for name in ["again_doubling", "again_count"] {
        let function = body(name);

        assert!(function.contains("    croft_list_int t"), "{function}");
        assert!(!function.contains("    static "), "{function}");
    }

    fs::remove_dir_all(output).ok();
    run_target_with_indexes_checked("static_values_reentry", "test");
}

/// A `let` over 64 KiB that an operation gives back is made straight in its
/// caller's place, so a sequence of ten million letters is kept once, not
/// twice, and its operation keeps nothing of its own. A map given back is
/// emptied by clearing only the slots its entries fill, round after round,
/// and a function that reads its argument before it starts its result can
/// be given the argument's own place.
#[test]
fn makes_a_large_result_in_its_callers_place() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/large_results");
    let output = generate(&source, "test", "large_results_c");
    let c = fs::read_to_string(output.join("program.c")).unwrap();

    // The C of the function named `name`, from its signature to its end.
    let body = |name: &str| {
        let start = c.find(&format!("\nvoid {name}(")).expect(name);
        let end = c[start..].find("\n}\n").unwrap();

        c[start..start + end].to_string()
    };

    for name in ["kept_sequence", "kept_dashes", "kept_tally"] {
        let function = body(name);

        assert!(!function.contains("static "), "{function}");
        assert!(!function.contains("croft_copy"), "{function}");
    }

    assert!(body("kept_tally").contains("croft_empty_map_int_int(&(*out));"));
    assert!(body("kept_run").contains("kept_dashes(CROFT_VIEW(t_"));
    fs::remove_dir_all(output).ok();

    let program = support::check_program(&source);
    let report = croft_codegen::size_report(&program, "test").unwrap();

    let sequences: Vec<&str> = (report.static_values.iter())
        .filter(|value| value.bytes >= 10000000)
        .map(|value| value.holds.as_str())
        .collect();

    assert_eq!(
        sequences,
        [
            "`letters` at main.croft:72, `same` at main.croft:75",
            "`short` at main.croft:87"
        ],
        "{:?}",
        report.static_values
    );

    assert!(report.static_data < 21000000, "{}", report.static_data);

    run_target_with_indexes_checked("large_results", "test");
}

/// The cases of the `proven_ranges` program, the same as its z88dk test
/// runs, with what each prints and how it exits.
const PROVEN_RANGES: [(&str, i32, &str); 14] = [
    ("square 3", 0, "385 9 9 49"),
    ("square 50", 0, "385 2500 2500 49"),
    ("square 51", 1, "run: let kept must satisfy Range(0, 50)"),
    ("square -5", 1, "run: let kept must satisfy Range(0, 50)"),
    ("square 200", 1, "run: let kept must satisfy Range(0, 50)"),
    ("halved 100", 0, "50 20"),
    ("halved 101", 1, "halved: n must satisfy Range(0, 100)"),
    ("halved -1", 1, "halved: n must satisfy Range(0, 100)"),
    ("second 2", 0, "20"),
    ("second 4", 0, "20"),
    ("second 1", 1, "second: items must satisfy Length(2, 4)"),
    ("second 0", 1, "second: items must satisfy Length(2, 4)"),
    ("tripled 100", 0, "300 15"),
    ("tripled 101", 1, "tripled: n must satisfy Range(0, 100)"),
];

/// A function leaves out the `Range` check every call to it has already
/// made, or checks before calling it, and keeps any check a call through a
/// value needs.
#[test]
fn leaves_out_range_checks_every_call_proves() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/proven_ranges");
    let checked = generate(&source, "test", "proven_ranges");
    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");

    // The C compiler is still told the `Range` holds, as a check would.
    let square = function_body(&program, "void proven_square(croft_ranged_u8 p_n");
    assert!(!square.contains("croft_check"), "{square}");
    assert!(
        square.contains("CROFT_ASSUME(p_n >= 0L && p_n <= 100L);"),
        "{square}"
    );
    assert!(!program.contains("croft_check_proven_square"), "{program}");
    assert!(!program.contains("croft_proven_"), "{program}");
    assert!(!program.contains("croft_checked_"), "{program}");

    // Given a number from the arguments once, which that call checks.
    let halved = function_body(&program, "void proven_halved(");
    assert!(!halved.contains("croft_check"), "{halved}");
    assert!(!program.contains("croft_check_proven_halved("), "{program}");

    // Each check one place calls is written in that place.
    for kept in [
        "CROFT_CHECK(((unsigned long) t_7 <= 100UL), \"halved: n must satisfy Range(0, 100)\");\n        proven_halved(t_7, ",
        "CROFT_CHECK(((*p_items).length >= 2 && (*p_items).length <= 4), \"second: items must satisfy Length(2, 4)\");",
        "CROFT_CHECK(((unsigned long) p_n <= 100UL), \"tripled: n must satisfy Range(0, 100)\");",
    ] {
        assert!(program.contains(kept), "program.c lacks {kept}");
    }

    // `capped`'s guards give back numbers known to keep its `Range`, so
    // only its last line is checked, in place.
    for inlined in [
        "range_proven_halved",
        "rest_proven_second",
        "proven_tripled",
        "result_proven_capped",
    ] {
        assert!(
            !program.contains(&format!("croft_check_{inlined}")),
            "{program}"
        );
    }

    let capped = function_body(&program, "void proven_capped(");
    assert_eq!(capped.matches("CROFT_CHECK(").count(), 1, "{capped}");

    if !has_c_compiler() {
        fs::remove_dir_all(checked).ok();
        return;
    }

    let built = compile(&checked, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    for (arguments, code, printed) in PROVEN_RANGES {
        let ran = std::process::Command::new(checked.join("program"))
            .args(arguments.split(' '))
            .output()
            .expect("it runs");

        let found = format!(
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );

        assert_eq!(
            (ran.status.code(), found.trim()),
            (Some(code), printed),
            "{arguments}"
        );
    }

    fs::remove_dir_all(checked).ok();
}

/// A failed check never comes back, so the C written after one doesn't
/// test the same thing again before writing: adding to a full list, set or
/// map, and copying a list into a smaller one, write straight after their
/// check.
#[test]
fn writes_straight_after_a_check() {
    for (name, target) in [
        ("collections", "test"),
        ("growing_lists", "test"),
        ("map_updates", "test"),
        ("more_lists", "test"),
        ("appends", "test"),
    ] {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/programs")
            .join(name);

        let output = generate(&source, target, &format!("checked_writes_{name}"));
        let program = fs::read_to_string(output.join("program.c")).expect("program.c");
        let lines: Vec<&str> = program.lines().map(str::trim).collect();

        for pair in lines.windows(2) {
            let Some(checked) = pair[0]
                .strip_prefix("CROFT_CHECK(")
                .and_then(|rest| rest.split(", ").next())
            else {
                continue;
            };

            for part in checked.split(" || ").flat_map(|part| part.split(" && ")) {
                let part = part.trim_matches(['(', ')']);

                assert!(
                    !pair[1].contains(part),
                    "{name}: {part} tested again after its check:\n{}\n{}",
                    pair[0],
                    pair[1]
                );
            }
        }

        fs::remove_dir_all(output).ok();
    }
}

/// A whole number worked out from constants and put in a narrower C type
/// than `croft_int` is cast to that type, in a `let`, a field, a field's
/// starting value, a loop counter's first value and a call that passes a
/// parameter's narrow type. zsdcc warns of an overflow at each without
/// one (`overflow in implicit constant conversion`).
#[test]
fn casts_constants_to_the_narrow_types_they_go_in() {
    run_program("narrowed_constants");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/narrowed_constants");
    let output = generate(&source, "test", "narrowed_constants_c");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    for cast in [
        "v_right = (croft_u8) (narrowed_WIDTH - 8);",
        ".x = (croft_u8) (narrowed_WIDTH - 9);",
        ".y = (croft_u8) (narrowed_WIDTH - 16);",
        "for (v_n = (croft_u8) (narrowed_WIDTH - 10); ",
        "narrowed_tripled((croft_ranged_u8) (narrowed_WIDTH - 8), ",
        "narrowed_tripled((croft_ranged_u8) ((narrowed_WIDTH + 8) - 16), ",
    ] {
        assert!(program.contains(cast), "no `{cast}` in:\n{program}");
    }

    fs::remove_dir_all(output).ok();
}

/// The cases of the `narrow_parameters` program, the same as its z88dk test
/// runs, with what each prints and how it exits.
const NARROW_PARAMETERS: [(&str, i32, &str); 16] = [
    ("next 3", 0, "7"),
    ("next 127", 0, "255"),
    ("next 128", 1, "next_byte: n must satisfy Range(0, 255)"),
    ("next 32868", 1, "next_byte: n must satisfy Range(0, 255)"),
    ("next -1", 1, "next_byte: n must satisfy Range(0, 255)"),
    ("sums 5", 0, "0 65280 1500"),
    ("sums -7", 0, "0 65280 -2100"),
    ("step 1000", 0, "30000"),
    ("step 1001", 1, "stepped: n must satisfy Range(0, 1000)"),
    ("step 65537", 1, "stepped: n must satisfy Range(0, 1000)"),
    ("lets 0", 0, "2000 2000"),
    ("lets 1", 1, "run: let more must satisfy Range(0, 2000)"),
    ("bytes 27", 0, "254"),
    ("bytes 28", 1, "run: let low must satisfy Range(0, 255)"),
    ("wide 60", 0, "60000"),
    ("wide 66", 1, "run: let wide must satisfy Range(0, 60000)"),
];

/// A whole-number parameter whose `Range` fits a narrower C type is checked
/// as it was given and then worked with in that type, and a function every
/// call to which proves the `Range`, or checks it before the call, takes
/// that type itself. A `let` or `set` whose value is already inside its
/// `Range` isn't checked again.
#[test]
fn works_with_a_checked_parameter_in_its_narrow_type() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/narrow_parameters");
    let checked = generate(&source, "test", "narrow_parameters");
    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");

    // Checked while it's a whole `croft_int`, then copied into a byte
    // (where `int` has 16 bits; see croft.h).
    let next = function_body(&program, "void narrow_next_byte(croft_int p_n");
    let check = next
        .find("CROFT_CHECK(((unsigned long) p_n <= 255UL), ")
        .expect(next);
    let copy = next.find("v_n = p_n;").expect(next);
    assert!(check < copy, "{next}");
    assert!(next.contains("croft_ranged_u8 v_n;"), "{next}");
    assert!(next.contains("(*out) = (v_n + 1);"), "{next}");

    // Called from a loop counter as well as with a number worked out from
    // the arguments, so it keeps a `croft_int` and its check.
    let scaled = function_body(&program, "void narrow_scaled(croft_int p_n");
    assert!(
        scaled.contains("CROFT_CHECK(((unsigned long) p_n + 100UL <= 200UL), "),
        "{scaled}"
    );
    assert!(scaled.contains("croft_ranged_i8 v_n;"), "{scaled}");
    assert!(scaled.contains("(*out) = (v_n * 300);"), "{scaled}");

    // Its one call checks the whole number before passing it.
    let stepped = function_body(&program, "void narrow_stepped(croft_ranged_i16 p_n");
    assert!(!stepped.contains("croft_check"), "{stepped}");
    assert!(
        stepped.contains("CROFT_ASSUME(p_n >= 0L && p_n <= 1000L);"),
        "{stepped}"
    );
    assert!(
        !program.contains("croft_check_narrow_stepped("),
        "{program}"
    );

    // Every call proves its `Range`.
    let doubled = function_body(&program, "void narrow_doubled(croft_ranged_u8 p_n");
    assert!(!doubled.contains("croft_check"), "{doubled}");
    assert!(!program.contains("croft_check_narrow_doubled"), "{program}");

    let run = function_body(&program, "void narrow_run(");
    let check = run
        .find("CROFT_CHECK(((unsigned long) t_7 <= 1000UL), ")
        .expect(run);
    let call = run.find("narrow_stepped(t_7, ").expect(run);
    assert!(check < call, "{run}");
    assert!(!run.contains("let twice must"), "{run}");
    assert!(!run.contains("let kept must"), "{run}");
    assert_eq!(run.matches("let more must").count(), 1, "{run}");

    // A `let` that's `set` is kept in its narrow type, and given each value
    // only once it's been checked whole.
    assert!(run.contains("croft_i16 v_kept;"), "{run}");
    assert!(run.contains("croft_i16 v_more;"), "{run}");
    assert!(run.contains("croft_u8 v_low;"), "{run}");
    assert!(run.contains("croft_u16 v_wide;"), "{run}");
    let check = run.find("let low must").expect(run);
    let given = run.rfind("v_low = ").expect(run);
    assert!(check < given, "{run}");

    if !has_c_compiler() {
        fs::remove_dir_all(checked).ok();
        return;
    }

    let built = compile(&checked, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    for (arguments, code, printed) in NARROW_PARAMETERS {
        let ran = std::process::Command::new(checked.join("program"))
            .args(arguments.split(' '))
            .output()
            .expect("it runs");

        let found = format!(
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );

        assert_eq!(
            (ran.status.code(), found.trim()),
            (Some(code), printed),
            "{arguments}"
        );
    }

    fs::remove_dir_all(checked).ok();
}

/// The cases of the `narrow_adapter_parameters` program, the same as its
/// z88dk test runs, with what each prints and how it exits.
const NARROW_ADAPTER_PARAMETERS: [(&str, i32, &str); 8] = [
    ("put", 0, "8372096"),
    ("step 1000", 0, "30000"),
    ("step 1001", 1, "step: steps must satisfy Range(0, 1000)"),
    ("step 65537", 1, "step: steps must satisfy Range(0, 1000)"),
    ("next 127", 0, "255"),
    ("next 128", 1, "next: n must satisfy Range(0, 255)"),
    ("next 32868", 1, "next: n must satisfy Range(0, 255)"),
    ("next -1", 1, "next: n must satisfy Range(0, 255)"),
];

/// An adapter operation takes a whole-number parameter whose `Range`, from
/// its port, fits a narrower C type the way a function does: in that type
/// itself when every call proves the `Range` or checks it before the call,
/// and otherwise checked as it was given and then worked with as a copy in
/// that type.
#[test]
fn gives_adapter_operations_narrow_numbers() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/narrow_adapter_parameters");
    let checked = generate(&source, "test", "narrow_adapter_parameters");
    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");

    // Every call gives it loop counters.
    let put = function_body(
        &program,
        "void croft_plotter_put(croft_ranged_u8 p_x, croft_ranged_u8 p_y",
    );
    assert!(!put.contains("croft_check"), "{put}");
    assert!(
        put.contains("CROFT_ASSUME(p_x >= 0L && p_x <= 255L);"),
        "{put}"
    );

    let header = fs::read_to_string(checked.join("program.h")).expect("program.h");
    let prototype =
        "void croft_plotter_put(croft_ranged_u8 p_x, croft_ranged_u8 p_y, croft_int *out);";
    assert!(header.contains(prototype), "{header}");

    assert!(
        !program.contains("croft_check_plotting_CroftPlotter_put"),
        "{program}"
    );
    assert!(!program.contains("croft_proven_"), "{program}");
    assert!(!program.contains("croft_checked_"), "{program}");

    // Its one call checks the whole number before passing it.
    let step = function_body(&program, "void croft_plotter_step(croft_ranged_i16 p_count");
    assert!(!step.contains("croft_check"), "{step}");
    assert!(
        !program.contains("croft_check_plotting_CroftPlotter_step("),
        "{program}"
    );

    let run = function_body(&program, "void plotting_run(");
    let check = run
        .find("CROFT_CHECK(((unsigned long) t_7 <= 1000UL), ")
        .expect(run);
    let call = run.find("croft_plotter_step(t_7, ").expect(run);
    assert!(check < call, "{run}");

    // Checked while it's a whole `croft_int`, then copied into a byte.
    let next = function_body(&program, "void croft_plotter_next(croft_int p_number");
    let check = next
        .find("CROFT_CHECK(((unsigned long) p_number <= 255UL), ")
        .expect(next);
    let copy = next.find("v_number = p_number;").expect(next);
    assert!(check < copy, "{next}");
    assert!(next.contains("croft_ranged_u8 v_number;"), "{next}");

    if !has_c_compiler() {
        fs::remove_dir_all(checked).ok();
        return;
    }

    let built = compile(&checked, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    for (arguments, code, printed) in NARROW_ADAPTER_PARAMETERS {
        let ran = std::process::Command::new(checked.join("program"))
            .args(arguments.split(' '))
            .output()
            .expect("it runs");

        let found = format!(
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );

        assert_eq!(
            (ran.status.code(), found.trim()),
            (Some(code), printed),
            "{arguments}"
        );
    }

    fs::remove_dir_all(checked).ok();
}

/// The cases of the `whole_text` program, the same as its z88dk test runs,
/// with what each prints and how it exits.
const WHOLE_TEXT: [(&str, i32, &str); 33] = [
    ("natural 0", 0, "0"),
    ("natural 9", 0, "9"),
    ("natural 10", 0, "10"),
    ("natural 10000", 0, "10000"),
    ("natural 65535", 0, "65535"),
    (
        "natural 65536",
        1,
        "natural: n must satisfy Range(0, 65535)",
    ),
    ("natural -1", 1, "natural: n must satisfy Range(0, 65535)"),
    ("signed -32767", 0, "[-32767]"),
    ("signed 32767", 0, "[32767]"),
    ("signed -10", 0, "[-10]"),
    ("signed -1", 0, "[-1]"),
    ("signed 0", 0, "[0]"),
    (
        "signed -32768",
        1,
        "signed: n must satisfy Range(-32767, 32767)",
    ),
    ("small -9", 0, "-9"),
    ("small 9", 0, "9"),
    ("small 0", 0, "0"),
    ("small 10", 1, "small: n must satisfy Range(-9, 9)"),
    ("wide 65536", 0, "65536"),
    ("wide 9", 0, "9"),
    ("whole 2147483647", 0, "2147483647"),
    ("whole -2147483648", 0, "-2147483648"),
    ("whole 1000000000", 0, "1000000000"),
    ("whole 0", 0, "0"),
    ("whole -1", 0, "-1"),
    ("whole -65536", 0, "-65536"),
    ("padded 42", 0, "<     42|42    |00042>"),
    ("padded 65535", 0, "<  65535|65535 |65535>"),
    ("count 7", 0, "Frame 84"),
    ("count 1234", 0, "Frame 4808"),
    ("mixed 0", 0, "0 to you, 1 left   !"),
    ("mixed -32767 me", 0, "-32767 to me, -66 left   !"),
    ("mixed 32767 them", 0, "32767 to them, 68 left   !"),
    ("mixed 5", 0, "5 to you, 6 left   !"),
];

/// A string with room for every part has a 16-bit number's digits added
/// straight onto its end, and its literal text copied in through
/// `croft_string_add`, so nothing goes through `croft_string_append`, on a
/// target built for size as well as one built for speed. A number turned
/// into text on its own has its digits added to an empty string, and one
/// whose `Range` doesn't fit 16 bits is turned into text in 32 bits. It
/// prints what the desktop prints.
#[test]
fn adds_text_and_narrow_numbers_onto_a_string() {
    for target in ["test", "fast"] {
        adds_text_and_narrow_numbers_for(target);
    }
}

/// `adds_text_and_narrow_numbers_onto_a_string` for the `whole_text`
/// target `target`.
fn adds_text_and_narrow_numbers_for(target: &str) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/whole_text");
    let checked = generate(&source, target, &format!("whole_text_{target}"));
    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");

    let natural = function_body(&program, "void digits_natural(");
    assert!(
        natural.contains("croft_u16_append((unsigned int) p_n, CROFT_END("),
        "{natural}"
    );
    assert!(natural.contains("croft_text_5 "), "{natural}");

    let signed = function_body(&program, "void digits_signed(");
    assert!(
        signed.contains("croft_i16_append((int) p_n, CROFT_END("),
        "{signed}"
    );
    assert!(
        signed.contains("croft_string_add(\"[\", 1, CROFT_END("),
        "{signed}"
    );
    assert!(!signed.contains("croft_string_append"), "{signed}");
    assert!(signed.contains("croft_text_8 "), "{signed}");

    let small = function_body(&program, "void digits_small(");
    assert!(
        small.contains("croft_i16_append((int) p_n, CROFT_END("),
        "{small}"
    );
    assert!(small.contains("croft_text_2 "), "{small}");

    for name in ["wide", "whole"] {
        let body = function_body(&program, &format!("void digits_{name}("));
        assert!(
            body.contains("croft_int_to_string(p_n, CROFT_OUT("),
            "{body}"
        );
        assert!(!body.contains("16_append"), "{body}");
    }

    let run = function_body(&program, "void digits_run(");
    assert!(
        run.contains("croft_u16_append((unsigned int) v_frames, CROFT_END("),
        "{run}"
    );
    assert!(
        run.contains("croft_string_add(\"Frame \", 6, CROFT_END("),
        "{run}"
    );
    assert!(!run.contains("croft_int_to_string"), "{run}");
    assert!(!run.contains("croft_string_view_from(\"Frame \""), "{run}");
    assert!(!program.contains("16_to_string"), "{program}");

    runs_whole_text_cases(&checked);
    fs::remove_dir_all(checked).ok();
}

/// Builds the `whole_text` C in `checked` and runs every case of
/// `WHOLE_TEXT` on it, when there's a C compiler.
fn runs_whole_text_cases(checked: &Path) {
    if !has_c_compiler() {
        return;
    }

    let built = compile(checked, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    for (arguments, code, printed) in WHOLE_TEXT {
        let ran = std::process::Command::new(checked.join("program"))
            .args(arguments.split(' '))
            .output()
            .expect("it runs");

        let found = format!(
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );

        assert_eq!(
            (ran.status.code(), found.trim()),
            (Some(code), printed),
            "{arguments}"
        );
    }
}

/// The cases of the `lambda_ranges` program, the same as its z88dk test
/// runs, with what each prints and how it exits.
const LAMBDA_RANGES: [(&str, i32, &str); 18] = [
    ("step 5", 0, "100000000 45"),
    ("step 100", 0, "2000000000 900"),
    ("step 101", 1, "Step: n must satisfy Range(0, 100)"),
    ("step 500", 1, "Step: n must satisfy Range(0, 100)"),
    ("step -1", 1, "Step: n must satisfy Range(0, 100)"),
    ("direct 5", 0, "100000000"),
    ("direct 500", 1, "Step: n must satisfy Range(0, 100)"),
    ("mix 3 5", 0, "300000005"),
    ("mix 3 2", 1, "Mix: high must satisfy AtLeast(low)"),
    ("mix 11 20", 1, "Mix: low must satisfy Range(0, 10)"),
    ("size abcde", 0, "5"),
    ("size abcdef", 1, "Size: text must satisfy Length(0, 5)"),
    ("half 5", 0, "10"),
    ("half 6", 1, "Half: the result must satisfy Range(0, 10)"),
    ("twice ab", 0, "abab"),
    (
        "twice abc",
        1,
        "Twice: the result must satisfy Length(0, 5)",
    ),
    ("capped 100", 0, "200"),
    ("capped 101", 0, "too big"),
];

/// A lambda given as a value of a named signature checks the signature's
/// constraints on its arguments when it starts and on its result before it
/// gives it back, as a named function that fits the signature does, so the
/// `Range` its arithmetic relies on holds. Every lambda of one signature
/// shares one check, and a call through the value doesn't check again.
#[test]
fn checks_a_lambdas_signature_constraints() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/lambda_ranges");
    let checked = generate(&source, "test", "lambda_ranges");
    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");

    // One check of `Step` for its three lambdas, each of which calls it
    // once before multiplying as plain C, which its `Range` allows.
    assert_eq!(
        program
            .matches("void croft_check_lambdas_Step(croft_int p_n)\n{")
            .count(),
        1,
        "{program}"
    );
    assert_eq!(
        program
            .matches("    croft_check_lambdas_Step(p_n);")
            .count(),
        3,
        "{program}"
    );

    let lambda = function_body(&program, "void lambdas_lambda_0_0_58_24(");
    let check = lambda.find("croft_check_lambdas_Step(p_n);").expect(lambda);
    let multiply = lambda
        .find("(*out) = ((croft_int) p_n * 20000000L);")
        .expect(lambda);
    assert!(check < multiply, "{lambda}");

    // A call through the value leaves the checks to the lambda.
    let step = function_body(&program, "void lambdas_step(");
    assert!(!step.contains("croft_check"), "{step}");

    // Its one call is from a lambda that checked `n`, so it proves the
    // `Range` and the function leaves out its own check.
    let tripled = function_body(&program, "void lambdas_tripled(");
    assert!(!tripled.contains("croft_check"), "{tripled}");

    // A signature only one lambda has gets its check written in that
    // lambda.
    for kept in [
        "\"Mix: high must satisfy AtLeast(low)\");",
        "\"Size: text must satisfy Length(0, 5)\");",
        "\"Half: the result must satisfy Range(0, 10)\");",
        "p_result = CROFT_VIEW((*out));",
    ] {
        assert!(program.contains(kept), "program.c lacks {kept}");
    }

    for inlined in [
        "lambdas_Mix",
        "lambdas_Size",
        "result_lambdas_Half",
        "result_lambdas_Twice",
    ] {
        assert!(
            !program.contains(&format!("croft_check_{inlined}")),
            "{program}"
        );
    }

    if !has_c_compiler() {
        fs::remove_dir_all(checked).ok();
        return;
    }

    let built = compile(&checked, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    for (arguments, code, printed) in LAMBDA_RANGES {
        let ran = std::process::Command::new(checked.join("program"))
            .args(arguments.split(' '))
            .output()
            .expect("it runs");

        let found = format!(
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );

        assert_eq!(
            (ran.status.code(), found.trim()),
            (Some(code), printed),
            "{arguments}"
        );
    }

    fs::remove_dir_all(checked).ok();
}

/// What the `narrow_natives` program prints, the same on every machine.
const NARROW_NATIVES_PRINT: &str = "95570\n-8 300\n8 -8\n270004\n6";

/// A native is given each whole number with a `Range` that fits 8 or 16
/// bits in the `croft_ranged_*` type that holds it, and any other in a
/// `croft_int`: one with no `Range`, one too wide, a literal or a sum. A
/// native called in two places takes the type that holds what both give.
/// Its result is still a `croft_int`.
#[test]
fn gives_natives_narrow_numbers() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/narrow_natives");
    let output = generate(&source, "test", "narrow_natives");

    let header = fs::read_to_string(output.join("program.h")).unwrap();
    let program = fs::read_to_string(output.join("program.c")).unwrap();

    // natives.h declares each native in its own C types, so program.h
    // names none of them, and C converts what Croft passes.
    for name in [
        "crane_lift(",
        "crane_mark(",
        "crane_count(",
        "crane_note(",
        "crane_row(",
    ] {
        assert!(
            !header.contains(&format!(" {name}")),
            "{name} in:\n{header}"
        );
    }

    for line in [
        "    (*out) = crane_lift(p_bay, p_tier, t, p_length);\n",
        "    t_5 = crane_mark(-4);\n",
        "    t_11 = crane_count(7);\n",
        "        t = crane_row(v_row, v_rows);\n",
    ] {
        assert!(program.contains(line), "{line} in:\n{program}");
    }

    if !has_c_compiler() {
        return;
    }

    fs::copy(source.join("natives.c"), output.join("natives.c")).unwrap();

    fs::copy(source.join("natives.h"), output.join("natives.h")).unwrap();

    let built = compile(
        &output,
        &["croft_runtime.c", "program.c", "natives.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout).trim(),
        NARROW_NATIVES_PRINT
    );

    fs::remove_dir_all(output).ok();
}

/// What the `native_target_ranges` program prints for each target.
const NATIVE_TARGET_RANGES: [(&str, &str); 2] = [("test", "495\n913"), ("narrow", "431\n721")];

/// Each whole number a native takes has a type in program.h named after
/// the native and the argument, or its place when the argument has no
/// name, and the prototype uses it. A `Range` that reads a constant the
/// target sets gives a different type on each target, and the same
/// natives.c builds for both by naming it.
#[test]
fn names_the_types_of_natives_whole_numbers() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/native_target_ranges");

    for (target, x) in [("test", "croft_ranged_i16"), ("narrow", "croft_ranged_u8")] {
        let output = generate(&source, target, "native_target_ranges");
        let header = fs::read_to_string(output.join("program.h")).unwrap();
        let program = fs::read_to_string(output.join("program.c")).unwrap();

        // One natives.h serves both targets: program.h declares no native,
        // and the adapter takes `x` in the type its target's `Range` needs.
        assert!(!header.contains(" screen_draw("), "{target}: {header}");
        assert!(!header.contains(" screen_mark("), "{target}: {header}");

        let mark = format!("void native_screen_mark({x} p_x, croft_int *out)");
        assert!(program.contains(&mark), "{target}: {mark} in:\n{program}");

        fs::remove_dir_all(output).ok();
    }

    if !has_c_compiler() {
        return;
    }

    for (target, printed) in NATIVE_TARGET_RANGES {
        let output = generate(&source, target, "native_target_ranges_built");

        fs::copy(source.join("natives.c"), output.join("natives.c")).unwrap();

        fs::copy(source.join("natives.h"), output.join("natives.h")).unwrap();

        let built = compile(
            &output,
            &["croft_runtime.c", "program.c", "natives.c", "-o", "program"],
        );

        assert!(
            built.status.success(),
            "{target}: {}",
            String::from_utf8_lossy(&built.stderr)
        );

        let ran = std::process::Command::new(output.join("program"))
            .output()
            .expect("it runs");

        assert_eq!(
            String::from_utf8_lossy(&ran.stdout).trim(),
            printed,
            "{target}"
        );

        fs::remove_dir_all(output).ok();
    }
}

/// A plain enum reaches native C as its variant's number in the enum's own
/// C type, a `croft_u8`, both as an argument and as a result, and
/// program.h names each number. An enum with fields comes by pointer.
#[test]
fn gives_natives_plain_enums_as_numbers() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/native_enums");
    let output = generate(&source, "test", "native_enums");

    let header = fs::read_to_string(output.join("program.h")).unwrap();

    let program = fs::read_to_string(output.join("program.c")).unwrap();

    for line in [
        "typedef croft_u8 signals_Light;",
        "#define signals_Light_Off 0",
        "#define signals_Light_Green 3",
    ] {
        assert!(header.contains(line), "{line} in:\n{header}");
    }

    // A plain enum goes as its number and comes back as one, cast to its
    // type, and an enum with fields goes by pointer.
    for line in [
        "    t_7 = lamp_show(signals_Light_Green, &t_6);\n",
        "    t_11 = (signals_Light) lamp_last();\n",
    ] {
        assert!(program.contains(line), "{line} in:\n{program}");
    }

    if !has_c_compiler() {
        return;
    }

    fs::copy(source.join("natives.c"), output.join("natives.c")).unwrap();

    fs::copy(source.join("natives.h"), output.join("natives.h")).unwrap();

    let built = compile(
        &output,
        &["croft_runtime.c", "program.c", "natives.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(String::from_utf8_lossy(&ran.stdout).trim(), "20\n33\ngreen");

    fs::remove_dir_all(output).ok();
}

/// A target that builds assembly gets `croft_uses.inc` beside the C, naming
/// the natives the program calls in its assembler's syntax, and one that
/// builds none gets no uses file. The desktop's adapter calls the same
/// natives in C.
#[test]
fn writes_the_uses_file_for_a_target_that_builds_assembly() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/assembly_natives");

    for (target, line) in [
        ("sim6502", "CROFT_USES_add_seven = 1"),
        ("z80", "DEFC CROFT_USES_add_seven = 1"),
    ] {
        let output = generate(&source, target, &format!("assembly_natives_{target}"));
        let uses = fs::read_to_string(output.join("croft_uses.inc")).unwrap();

        assert!(uses.ends_with(&format!("\n{line}\n")), "{target}: {uses}");
        assert!(!uses.contains("silence"), "{target}: {uses}");

        fs::remove_dir_all(output).ok();
    }

    let output = generate(&source, "test", "assembly_natives_test");
    assert!(!output.join("croft_uses.inc").exists());

    if !has_c_compiler() {
        fs::remove_dir_all(output).ok();
        return;
    }

    fs::copy(source.join("natives.c"), output.join("natives.c")).unwrap();
    fs::copy(source.join("natives.h"), output.join("natives.h")).unwrap();

    let built = compile(
        &output,
        &["croft_runtime.c", "program.c", "natives.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(String::from_utf8_lossy(&ran.stdout), "12\n");

    fs::remove_dir_all(output).ok();
}

/// program.h defines `CROFT_USES_` and a native's name for each native the
/// program calls, and none for one that only an unused adapter operation
/// calls, though it still declares both. natives.c wraps each native in
/// `#ifdef`, and the one it leaves out wouldn't build.
#[test]
fn defines_the_natives_the_program_calls() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/native_uses");
    let output = generate(&source, "test", "native_uses");

    let header = fs::read_to_string(output.join("program.h")).unwrap();
    let program = fs::read_to_string(output.join("program.c")).unwrap();

    // natives.h declares both; program.h only says which the program calls.
    assert!(
        header.contains("#define CROFT_USES_lamp_light\n"),
        "{header}"
    );
    assert!(!header.contains("CROFT_USES_lamp_dim"), "{header}");
    assert!(!header.contains(" lamp_light("), "{header}");
    assert!(
        program.starts_with(
            "/* Generated by Croft for target `test`. Do not edit. */\n#include \"program.h\"\n#include \"natives.h\"\n"
        ),
        "{program}"
    );

    // An adapter that only calls a native with plain values is written
    // where its port is called.
    assert!(program.contains("    t = lamp_light(7);\n"), "{program}");
    assert!(!program.contains("native_lamp_light("), "{program}");

    if !has_c_compiler() {
        return;
    }

    fs::copy(source.join("natives.c"), output.join("natives.c")).unwrap();

    fs::copy(source.join("natives.h"), output.join("natives.h")).unwrap();

    let built = compile(
        &output,
        &["croft_runtime.c", "program.c", "natives.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(String::from_utf8_lossy(&ran.stdout).trim(), "42");

    fs::remove_dir_all(output).ok();
}

/// With `error_short_codes = true`, a failed check prints its code and what
/// failed, and errors.txt beside the C lists every message by its code. The
/// same program built for a target without it prints the whole message.
#[test]
fn prints_short_codes_with_the_messages_beside_the_c() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/short_codes");
    let coded = generate(&source, "test", "short_codes");
    let whole = generate(&source, "whole", "short_codes_whole");

    let errors = fs::read_to_string(coded.join("errors.txt")).expect("errors.txt");

    assert_eq!(
        errors,
        "E1 halve: n must satisfy Range(0, 100)\n\
         E2 there are more arguments than a list can hold\n\
         E3 Span must satisfy Ordered\n\
         E4 fill: column must satisfy Range(0, 39)\n\
         E5 fill: width must satisfy Range(1, 40)\n\
         E6 fill: width must satisfy AtMost(40 - column)\n\
         E7 an argument is longer than a string can hold\n\
         E8 a whole number doesn't fit in 32 bits\n"
    );
    assert!(!whole.join("errors.txt").exists());

    let program = fs::read_to_string(coded.join("program.c")).expect("program.c");
    assert!(!program.contains("must satisfy"), "{program}");

    if !has_c_compiler() {
        fs::remove_dir_all(coded).ok();
        fs::remove_dir_all(whole).ok();
        return;
    }

    for folder in [&coded, &whole] {
        let built = compile(folder, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

    let cases = [
        ("none", "", ""),
        (
            "column",
            "E4 fill",
            "fill: column must satisfy Range(0, 39)",
        ),
        ("again", "E5 fill", "fill: width must satisfy Range(1, 40)"),
        (
            "contract",
            "E6 fill",
            "fill: width must satisfy AtMost(40 - column)",
        ),
        (
            "function",
            "E1 halve",
            "halve: n must satisfy Range(0, 100)",
        ),
        ("invariant", "E3 Span", "Span must satisfy Ordered"),
        ("overflow", "E8", "a whole number doesn't fit in 32 bits"),
    ];

    for (case, short, message) in cases {
        let coded_run = run_in(&coded, &[case]);
        let whole_run = run_in(&whole, &[case]);

        let failed = if short.is_empty() { Some(0) } else { Some(1) };

        assert_eq!(coded_run.status.code(), failed, "{case}");
        assert_eq!(whole_run.status.code(), failed, "{case}");
        assert_eq!(
            String::from_utf8_lossy(&coded_run.stderr).trim(),
            short,
            "{case}"
        );
        assert_eq!(
            String::from_utf8_lossy(&whole_run.stderr).trim(),
            message,
            "{case}"
        );
    }

    fs::remove_dir_all(coded).ok();
    fs::remove_dir_all(whole).ok();
}

/// `contains`, `index_of` and the lookups of maps and sets give back
/// nothing found for a value longer than any item can be, instead of
/// stopping the program when it doesn't fit an item's size.
#[test]
fn finds_nothing_longer_than_an_item() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/longer_searches");
    let output = generate(&source, "test", "longer_searches");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let cases: [&[&str]; 6] = [
        &["and"],
        &["then"],
        &["x"],
        &["abcdefghijkl"],
        &["and", "abcdefghijklmnopqrstuvwx"],
        &["a", "b", "c"],
    ];

    for arguments in cases {
        let ran = run_in(&output, arguments);

        assert!(
            ran.status.success(),
            "{arguments:?}: {}",
            String::from_utf8_lossy(&ran.stderr)
        );
    }

    fs::remove_dir_all(output).ok();
}

/// Every format code writes the same text for a value the compiler knows,
/// such as `let change = 3`, as for one read from the program's arguments:
/// `{change:+}` once gave `+`, with no room for the sign.
#[test]
fn formats_known_values_as_unknown_ones() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/known_formats");
    let output = generate(&source, "test", "known_formats");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    // In the order `run` reads them: whole numbers, decimals, then text.
    let given = [
        "0",
        "3",
        "42",
        "-5",
        "255",
        "1000",
        "2147483647",
        "-2147483648",
        "2.50",
        "-1.25",
        "0.00",
        "Ada",
        "",
        "abcdefghij",
    ];

    let ran = run_in(&output, &given);

    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );

    fs::remove_dir_all(output).ok();
}

/// An adapter counts as `@io`, so it calls ports: `shout` prints through
/// `std.console` under another name, and `loud` calls the port `shout`
/// fills.
#[test]
fn adapters_call_ports() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/adapter_ports");
    let output = generate(&source, "test", "adapter_ports");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(String::from_utf8_lossy(&ran.stdout), "4\n5\n");
    assert!(ran.status.success());

    fs::remove_dir_all(output).ok();
}

/// The cases of the `inferred_results` program, with what each prints and
/// how it exits.
const INFERRED_RESULTS: [(&str, i32, &str); 5] = [
    ("5", 0, "3 6"),
    ("12", 0, "9 13"),
    ("14", 0, "9 15"),
    ("15", 1, "run: let after must satisfy Range(0, 15)"),
    ("101", 1, "run: let walked must satisfy Range(0, 100)"),
];

/// A function whose whole-number result has no `Range` gives back only the
/// numbers its body can, so a `let` with a `Range` they all fit needs no
/// check. One worked out from a number of any size is still checked.
#[test]
fn knows_the_numbers_a_function_gives_back() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/inferred_results");
    let checked = generate(&source, "test", "inferred_results");
    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");

    let run = function_body(&program, "void pictures_run(");
    assert!(!run.contains("let shown must"), "{run}");
    assert!(run.contains("let after must"), "{run}");

    if !has_c_compiler() {
        fs::remove_dir_all(checked).ok();
        return;
    }

    let built = compile(&checked, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    for (arguments, code, printed) in INFERRED_RESULTS {
        let ran = std::process::Command::new(checked.join("program"))
            .arg(arguments)
            .output()
            .expect("it runs");

        let found = format!(
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );

        assert_eq!(ran.status.code(), Some(code), "{arguments}: {found}");
        assert_eq!(found.trim(), printed, "{arguments}");
    }

    fs::remove_dir_all(checked).ok();
}

/// The cases of the `inferred_ranges` program, with what each prints and
/// how it exits.
const INFERRED_RANGES: [(&str, i32, &str); 5] = [
    ("5 9 1", 0, "8 7 10"),
    ("-1000 2000 0", 0, "-997 1998 2000"),
    ("1000 0 -5", 0, "997 2 -5"),
    ("7 7 2147483640", 0, "7 7 2147483647"),
    ("7 7 2147483641", 1, "a whole number doesn't fit in 32 bits"),
];

/// A function whose whole-number parameters have no `Range` takes the
/// range every call passes, so its arithmetic is worked out in the narrow
/// types the ranges fit, without a 32-bit `croft_int_add`, and the calls
/// pass the numbers in those types too. One given a number of any size is
/// worked out in 32 bits, as before.
#[test]
fn works_out_a_function_in_the_ranges_its_calls_pass() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/inferred_ranges");
    let checked = generate(&source, "test", "inferred_ranges");
    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");

    assert!(
        program.contains(
            "void walk_towards(croft_ranged_i16 p_from, croft_ranged_i16 p_to, \
             croft_ranged_u8 p_step, croft_int *out)"
        ),
        "{program}"
    );
    assert!(
        program.contains("void walk_further(croft_int p_from, croft_int p_step, croft_int *out)"),
        "{program}"
    );

    let towards = function_body(&program, "void walk_towards(");
    assert!(towards.contains("croft_ranged_i16 v_from;"), "{towards}");
    assert!(towards.contains("croft_ranged_u8 v_step;"), "{towards}");
    assert!(!towards.contains("croft_int_add"), "{towards}");
    assert!(!towards.contains("croft_int_subtract"), "{towards}");

    let further = function_body(&program, "void walk_further(");
    assert!(
        further.contains("croft_int_add(p_from, p_step)"),
        "{further}"
    );

    if !has_c_compiler() {
        fs::remove_dir_all(checked).ok();
        return;
    }

    let built = compile(&checked, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    for (arguments, code, printed) in INFERRED_RANGES {
        let ran = std::process::Command::new(checked.join("program"))
            .args(arguments.split(' '))
            .output()
            .expect("it runs");

        let found = format!(
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );

        assert_eq!(
            (ran.status.code(), found.trim()),
            (Some(code), printed),
            "{arguments}"
        );
    }

    fs::remove_dir_all(checked).ok();
}

/// The cases of the `kept_ranges` program, with what each prints and how
/// it exits.
const KEPT_RANGES: [(&str, i32, &str); 6] = [
    ("0 0", 0, "300 1901 165 806"),
    ("300 50", 1, "draw: x must satisfy Range(0, 300)"),
    ("299 9", 0, "309 2200 165 966"),
    ("-2 0", 1, "draw: x must satisfy Range(0, 300)"),
    ("299 51", 1, "run: let far must satisfy Range(0, 50)"),
    ("0 10", 1, "place: row must satisfy Range(0, 24)"),
];

/// A `Range` every call passes a number inside is left out of a function's
/// check, and an adapter's, even when another parameter's isn't, and its
/// parameter takes the narrow C type the `Range` fits. The rest are still
/// checked, in a type that holds what every call passes.
#[test]
fn leaves_out_the_ranges_every_call_keeps() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/kept_ranges");
    let checked = generate(&source, "test", "kept_ranges");
    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");

    let place = function_body(&program, "void drawing_place(");
    assert!(
        place.contains("CROFT_ASSUME(p_column >= 0L && p_column <= 39L);"),
        "{place}"
    );
    assert!(place.contains("place: row must satisfy"), "{place}");
    assert!(!place.contains("place: column must satisfy"), "{place}");
    assert!(
        program.contains("void drawing_place(croft_ranged_u8 p_column, croft_ranged_u8 p_row,"),
        "{program}"
    );

    let draw = function_body(&program, "void croft_drawer_draw(");
    assert!(!draw.contains("draw: sprite must"), "{draw}");
    assert!(!draw.contains("draw: image must"), "{draw}");
    assert!(draw.contains("draw: x must satisfy"), "{draw}");
    assert!(
        program.contains(
            "void croft_drawer_draw(croft_ranged_u8 p_sprite, croft_ranged_u8 p_image, croft_int p_x,"
        ),
        "{program}"
    );

    if !has_c_compiler() {
        fs::remove_dir_all(checked).ok();
        return;
    }

    let built = compile(&checked, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    for (arguments, code, printed) in KEPT_RANGES {
        let ran = std::process::Command::new(checked.join("program"))
            .args(arguments.split(' '))
            .output()
            .expect("it runs");

        let found = format!(
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );

        assert_eq!(ran.status.code(), Some(code), "{arguments}: {found}");
        assert_eq!(found.trim(), printed, "{arguments}");
    }

    fs::remove_dir_all(checked).ok();
}

/// The cases of the `narrow_checks` program, with what each prints and
/// how it exits.
const NARROW_CHECKS: [(&str, i32, &str); 10] = [
    ("40", 0, "40 40 10 80"),
    ("50", 0, "50 50 12 100"),
    ("51", 1, "run: let any must satisfy Range(0, 100)"),
    ("100", 1, "run: let any must satisfy Range(0, 100)"),
    ("101", 1, "run: let below must satisfy Range(-1000, 100)"),
    ("-1", 1, "run: let level must satisfy Range(0, 100)"),
    ("500", 1, "run: let below must satisfy Range(-1000, 100)"),
    ("501", 1, "run: let wide must satisfy Range(-500, 500)"),
    ("-500", 1, "run: let level must satisfy Range(0, 100)"),
    ("-501", 1, "run: let wide must satisfy Range(-500, 500)"),
];

/// A `let`'s `Range` check leaves out an end the number it's given can't
/// go past, and compares the number as an `int` when all it can be fits
/// one. A number that can be anything is checked whole, in 32 bits.
#[test]
fn checks_a_let_in_an_int_when_its_number_fits_one() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/narrow_checks");
    let checked = generate(&source, "test", "narrow_checks");
    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");

    for check in [
        "CROFT_CHECK((((int) v_below) <= 100), ",
        "CROFT_CHECK((((int) v_wide) >= 0 && ((int) v_wide) <= 100), ",
        "CROFT_CHECK(((unsigned long) t_7 <= 100UL), ",
    ] {
        assert!(program.contains(check), "no `{check}` in:\n{program}");
    }

    if !has_c_compiler() {
        fs::remove_dir_all(checked).ok();
        return;
    }

    let built = compile(&checked, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    for (argument, code, printed) in NARROW_CHECKS {
        let ran = std::process::Command::new(checked.join("program"))
            .arg(argument)
            .output()
            .expect("it runs");

        let found = format!(
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );

        assert_eq!(ran.status.code(), Some(code), "{argument}: {found}");
        assert_eq!(found.trim(), printed, "{argument}");
    }

    fs::remove_dir_all(checked).ok();
}

/// The cases of the `narrow_results` program, with what each prints and
/// how it exits.
const NARROW_RESULTS: [(&str, i32, &str); 6] = [
    ("5", 0, "6 1 4 10"),
    ("50", 0, "51 2 49 100"),
    ("0", 1, "back: the result must satisfy Range(0, 98)"),
    ("99", 1, "doubled: the result must satisfy Range(0, 100)"),
    ("100", 1, "run: let frame must satisfy Range(0, 99)"),
    ("-1", 1, "run: let frame must satisfy Range(0, 99)"),
];

/// A result's `Range` check leaves out an end no number the function gives
/// back can go past, compares the result as an `int` when all it can be
/// fits one, and isn't written at all when every number is inside. One
/// worked out from a number that can be anything is checked whole.
#[test]
fn checks_a_result_in_an_int_when_its_numbers_fit_one() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/narrow_results");
    let checked = generate(&source, "test", "narrow_results");
    let program = fs::read_to_string(checked.join("program.c")).expect("program.c");

    for check in [
        "CROFT_CHECK((((int) (*out)) <= 99), \"next: the result",
        "CROFT_CHECK((((int) (*out)) >= 0), \"back: the result",
        "CROFT_CHECK(((unsigned long) ((*out)) <= 100UL), \"doubled: the result",
    ] {
        assert!(program.contains(check), "no `{check}` in:\n{program}");
    }

    let beat = function_body(&program, "void frames_beat(");
    assert!(!beat.contains("CROFT_CHECK"), "{beat}");

    if !has_c_compiler() {
        fs::remove_dir_all(checked).ok();
        return;
    }

    let built = compile(&checked, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    for (argument, code, printed) in NARROW_RESULTS {
        let ran = std::process::Command::new(checked.join("program"))
            .arg(argument)
            .output()
            .expect("it runs");

        let found = format!(
            "{}{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );

        assert_eq!(ran.status.code(), Some(code), "{argument}: {found}");
        assert_eq!(found.trim(), printed, "{argument}");
    }

    fs::remove_dir_all(checked).ok();
}

/// A target's adapters table fills ports through a wildcard, a line of its
/// own wins over it, and the clock, which has no line, takes the standard
/// adapter. Only the clock's standard C is written beside the program.
#[test]
fn fills_ports_through_a_wildcard_and_a_line_of_their_own() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/adapter_table");
    let output = generate(&source, "test", "adapter_table");

    let mut written: Vec<String> = fs::read_dir(&output)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    written.sort();

    assert_eq!(
        written,
        [
            "croft.h",
            "croft_runtime.c",
            "croft_time.c",
            "croft_time.h",
            "program.c",
            "program.h"
        ]
    );

    let built = compile(
        &output,
        &[
            "croft_runtime.c",
            "croft_time.c",
            "program.c",
            "-o",
            "program",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "30 400 5\nthe clock ran\n"
    );
    assert!(ran.status.success());

    fs::remove_dir_all(output).ok();
}

/// Ports filled by plain C, one for each kind of value a native takes or
/// gives back, as natives.h declares them: nothing, a flag, a whole
/// number, a plain enum, a string, a literal string, `Bytes` and a record.
/// An adapter that only calls a native with plain values is written where
/// its port is called. One that copies a string into a C string, or gives
/// back a string or `Bytes`, stays a function.
#[test]
fn calls_plain_c_for_each_kind_of_value() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/plain_natives");
    let output = generate(&source, "test", "plain_natives");

    let header = fs::read_to_string(output.join("program.h")).unwrap();
    let program = fs::read_to_string(output.join("program.c")).unwrap();

    // program.h declares no native: natives.h does, and program.c
    // includes it after program.h.
    assert!(!header.contains(" shelf_ready("), "{header}");
    assert!(
        program.starts_with(
            "/* Generated by Croft for target `test`. Do not edit. */\n#include <string.h>\n#include \"program.h\"\n#include \"natives.h\"\n"
        ),
        "{program}"
    );

    for line in [
        // Written where the port is called, with plain values.
        "    shelf_reset();\n",
        "    t = (shelf_ready() != 0);\n",
        "    t_3 = shelf_scaled(7);\n",
        "    t_7 = (shelf_Light) shelf_next_light(shelf_Light_Amber);\n",
        // A literal string is passed as it's written.
        "    t_13 = shelf_title_length(\"Sam and the Scientists\");\n",
        "    shelf_bigger(&t_37, &t_38);\n",
        // A literal handed whole to C is passed as it's written, where the
        // port is called, with no copy.
        "    t_9 = shelf_greet(\"Sam\");\n",
        // A string result is copied up to the result's `Length`.
        "    s = shelf_name();\n    n = s == 0 ? 0 : strlen(s);\n    if (n > sizeof ((*out).text)) {\n",
        // `Bytes` are written straight into the result, with as much room
        // as their `Length` allows, so that `Length` isn't checked after.
        "    room = argument < (long) sizeof ((*out).value.items) ? (long) argument : (long) sizeof ((*out).value.items);\n    n = shelf_fill(p_most, (*out).value.items, room);\n",
    ] {
        assert!(program.contains(line), "{line} in:\n{program}");
    }

    assert!(!program.contains("let data must satisfy"), "{program}");

    for function in [
        "native_shelf_scaled(",
        "native_shelf_ready(",
        "native_shelf_reset(",
    ] {
        assert!(!program.contains(function), "{function} in:\n{program}");
    }

    if !has_c_compiler() {
        return;
    }

    fs::copy(source.join("natives.c"), output.join("natives.c")).unwrap();
    fs::copy(source.join("natives.h"), output.join("natives.h")).unwrap();

    let built = compile(
        &output,
        &["croft_runtime.c", "program.c", "natives.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "ready\n7000\ngreen\n31\n22\nSam\nScie\n[]\n294\n5 15\nempty\n48 6\n"
    );

    fs::remove_dir_all(output).ok();
}

/// croftlang/lang#445: an adapter whose `String` result has a `Length` of
/// its own, filled by a native, builds and gives back what C gave it.
#[test]
fn copies_a_native_string_into_a_result_with_its_own_length() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/native_string_result");
    let output = generate(&source, "desktop", "native_string_result");

    fs::copy(source.join("platform/names.c"), output.join("names.c")).unwrap();
    fs::copy(source.join("platform/names.h"), output.join("names.h")).unwrap();

    let built = compile(
        &output,
        &["croft_runtime.c", "program.c", "names.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(String::from_utf8_lossy(&ran.stdout), "Sam\n");
    fs::remove_dir_all(output).ok();
}

/// What a native gives back, held in a place with a `Length` of its own,
/// gets that place's room: a `let`, one set later, an argument, a field, a
/// copy's field, a single-value type, a variant's field, `Some`, `Ok` and a
/// list item. C's 110-character line
/// is longer than the shared string and `Bytes`, so a place kept in either
/// shows it cut short. One longer than the place's `Length` is cut there,
/// as it is in a result.
#[test]
fn keeps_a_native_result_in_the_room_of_its_place() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/native_lengths");
    let output = generate(&source, "test", "native_lengths");

    if !has_c_compiler() {
        return;
    }

    fs::copy(source.join("natives.c"), output.join("natives.c")).unwrap();
    fs::copy(source.join("natives.h"), output.join("natives.h")).unwrap();

    let built = compile(
        &output,
        &["croft_runtime.c", "program.c", "natives.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    let line = "look under well and look under cart, and then a good deal more than that, so it runs past a hundred characters";

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        format!("{line}\n110 bytes\n{line}\nlook under\n{line}\n110\n110 bytes\n110 110 bytes\n110 110 bytes\n110\n110\n110\n110\n")
    );
    assert!(ran.status.success());

    fs::remove_dir_all(output).ok();
}

/// A string whose `Length` lets it be longer than an `int` holds where
/// `int` has 16 bits has its length read as a `croft_int`, both where
/// Croft compares it and where it's passed to a native, so 33000 letters
/// don't reach C or a comparison below 0 on zsdcc or cc65. On those
/// compilers `(int) 33000` is -32536, so the C is checked here, and the
/// desktop run shows the answers stay the same.
#[test]
fn reads_a_long_string_length_whole_where_int_has_16_bits() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/long_native_lengths");
    let output = generate(&source, "test", "long_native_lengths");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    assert!(
        program.contains(
            "told_length((const unsigned char *) p_text.text, ((croft_int) p_text.length))"
        ),
        "{program}"
    );
    assert!(!program.contains("((int) CROFT_VIEW("), "{program}");

    if !has_c_compiler() {
        return;
    }

    fs::copy(source.join("natives.c"), output.join("natives.c")).unwrap();
    fs::copy(source.join("natives.h"), output.join("natives.h")).unwrap();

    let built = compile(
        &output,
        &["croft_runtime.c", "program.c", "natives.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "33000 letters\nC was told 33000\n"
    );
    assert!(ran.status.success());

    fs::remove_dir_all(output).ok();
}

/// A record C fills through `T *out`, on its own or in a list, is checked
/// against its fields' constraints once C has written it, as any value from
/// outside is, however deep the field and whatever C type keeps it. With no
/// arguments C keeps every constraint. Each number of arguments has C break
/// another one, and the check stops the program.
#[test]
fn checks_records_c_fills() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/native_records");
    let output = generate(&source, "test", "native_records");

    if !has_c_compiler() {
        return;
    }

    fs::copy(source.join("natives.c"), output.join("natives.c")).unwrap();
    fs::copy(source.join("natives.h"), output.join("natives.h")).unwrap();

    let built = compile(
        &output,
        &["croft_runtime.c", "program.c", "natives.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "190 1000 9 100000\n2 boxes\n"
    );
    assert_eq!(ran.status.code(), Some(0));

    for (arguments, failed) in [
        (1, "Size: wide must satisfy Range(0, 191)\n"),
        (2, "Size: deep must satisfy Range(1, 1000)\n"),
        (3, "Box: count must satisfy Range(0, 100000)\n"),
        (4, "Box: label must satisfy Range(0, 9)\n"),
    ] {
        let ran = std::process::Command::new(output.join("program"))
            .args(vec!["x"; arguments])
            .output()
            .expect("it runs");

        assert_eq!(String::from_utf8_lossy(&ran.stderr), failed, "{arguments}");
        assert_eq!(ran.status.code(), Some(1), "{arguments}");
    }

    fs::remove_dir_all(output).ok();
}

/// A plain enum C gives back, on its own or as a field of a record C fills,
/// is checked to be one of its variants once C has given it back, since a
/// `match` on it can look it up in a table, also where an adapter is
/// written where its port is called. With no arguments C gives back
/// variants; with one, two or three it gives back a number past them, and
/// the check stops the program.
#[test]
fn checks_plain_enums_c_gives_back() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/native_variants");
    let output = generate(&source, "test", "native_variants");

    // `dial`'s adapter is written where its port is called, and its check
    // still names the adapter.
    let program = fs::read_to_string(output.join("program.c")).unwrap();
    let line = "CROFT_CHECK(t_8 < 4, \"dial: `native lamp_dial` gave back a number that isn't a `Light`\");";
    assert!(program.contains(line), "{line} in:\n{program}");

    if !has_c_compiler() {
        return;
    }

    fs::copy(source.join("natives.c"), output.join("natives.c")).unwrap();
    fs::copy(source.join("natives.h"), output.join("natives.h")).unwrap();

    let built = compile(
        &output,
        &["croft_runtime.c", "program.c", "natives.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "bright\ndim 40\noff\n"
    );
    assert_eq!(ran.status.code(), Some(0));

    for (arguments, failed) in [
        (
            1,
            "light: `native lamp_light` gave back a number that isn't a `Light`\n",
        ),
        (2, "Bulb: light holds a number that isn't a `Light`\n"),
        (
            3,
            "dial: `native lamp_dial` gave back a number that isn't a `Light`\n",
        ),
    ] {
        let ran = std::process::Command::new(output.join("program"))
            .args(vec!["x"; arguments])
            .output()
            .expect("it runs");

        assert_eq!(String::from_utf8_lossy(&ran.stderr), failed, "{arguments}");
        assert_eq!(ran.status.code(), Some(1), "{arguments}");
    }

    fs::remove_dir_all(output).ok();
}

/// A string passed to `native` whose most length isn't known is an error
/// asking for a `Length` on the port's parameter, since Croft copies it
/// into a C string with room for that many characters and a NUL.
#[test]
fn asks_for_the_length_of_a_string_passed_to_native() {
    let folder =
        std::env::temp_dir().join(format!("croft_codegen_no_length_{}", std::process::id()));
    fs::remove_dir_all(&folder).ok();
    fs::create_dir_all(&folder).unwrap();

    let files = [
        (
            "croft.toml",
            "[package]\nname = \"game\"\n\n[target.test]\nmain = \"game.run\"\n\n[target.test.adapters]\ngame.\"*\" = \"screen.*\"\n",
        ),
        (
            "game.croft",
            "module game\n\n@export\n@port\nfn setup(name: String)\n\n@export\nfn run() {\n  setup(\"Sam\")\n}\n",
        ),
        (
            "screen.croft",
            "module screen\n\n@adapter(game.setup, native: \"screen.c\")\nfn setup(name: String) {\n  native screen_setup(name)\n}\n",
        ),
        ("screen.c", "#include \"screen.h\"\n\nvoid screen_setup(const char *name)\n{\n    (void) name;\n}\n"),
        ("screen.h", "void screen_setup(const char *name);\n"),
    ];

    for (name, text) in files {
        fs::write(folder.join(name), text).unwrap();
    }

    let program = check_program_for(&folder, "test");
    let Err(errors) = croft_codegen::generate(&program, "test") else {
        panic!("a string with no most length is copied");
    };

    assert!(
        errors.ends_with("screen.croft:5:23: `name` is passed to `native screen_setup` as a C string, so Croft needs its most length to copy it: write `name: String & Length(0, 64)` on the port `game.setup`"),
        "{errors}"
    );

    fs::remove_dir_all(folder).ok();
}

/// An adapter whose body is one `native` call is written where its port is
/// called only while no call leaves it anything to check. `label` has a
/// call whose column it has to check, so its function is kept, and its
/// other call, whose column is known, calls the function too rather than
/// taking its string apart and reading its paint's fields again. `mark` is
/// never left anything to check, so both of its calls are written in place.
#[test]
fn calls_an_adapter_kept_for_a_check_at_every_call() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/kept_adapters");
    let output = generate(&source, "test", "kept_adapters");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    let start = program.find("void labels_run(").expect("run");
    let end = program[start..].find("\n}\n").expect("its end");
    let run = &program[start..start + end];

    assert!(
        run.contains(
            "native_labels_label(1, croft_string_view_from(\"Start\", 5), &labels_PLAIN, &t);"
        ),
        "{run}"
    );
    assert_eq!(run.matches("native_labels_label(").count(), 2, "{run}");
    assert!(!run.contains("show_label("), "{run}");
    assert_eq!(run.matches("show_mark(").count(), 2, "{run}");
    assert!(!program.contains("void native_labels_mark("), "{program}");

    if !has_c_compiler() {
        return;
    }

    fs::copy(source.join("natives.c"), output.join("natives.c")).unwrap();
    fs::copy(source.join("natives.h"), output.join("natives.h")).unwrap();

    let built = compile(
        &output,
        &["croft_runtime.c", "program.c", "natives.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .args(["a", "b", "c"])
        .output()
        .expect("it runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "label 1 Start 1 0\nmark 2 1 0\nlabel 30 Given 1 0\nmark 3 1 0\n"
    );
    assert!(ran.status.success());

    let past = std::process::Command::new(output.join("program"))
        .args(["a", "b", "c", "d"])
        .output()
        .expect("it runs");

    assert_eq!(
        String::from_utf8_lossy(&past.stdout),
        "label 1 Start 1 0\nmark 2 1 0\n"
    );
    assert!(
        String::from_utf8_lossy(&past.stderr).contains("label: column must satisfy Range(0, 39)"),
        "{}",
        String::from_utf8_lossy(&past.stderr)
    );
    assert!(!past.status.success());

    fs::remove_dir_all(output).ok();
}

/// A module named like the natives it calls, whose C names would be those
/// of its natives and of what screen.h declares: the adapters `setup`
/// (which copies its string, so it stays a function), `clear` (written
/// where it's called) and `frames`, the module's state `count`, its
/// constant `WIDTH`, its enum `Speed` and that enum's `Fast`. Croft renames
/// its own C names, so the C builds, each native gets what Croft passes
/// it, and an adapter written where it's called leaves no function behind.
/// desktop.h, beside screen.c, is for another machine and declares no
/// native the program calls, so program.c doesn't include it, and what it
/// declares renames nothing.
#[test]
fn keeps_croft_names_clear_of_the_natives() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/native_names");
    let output = generate(&source, "test", "native_names");

    let header = fs::read_to_string(output.join("program.h")).unwrap();
    let program = fs::read_to_string(output.join("program.c")).unwrap();

    // Only the header that declares a native the program calls.
    assert!(
        program.contains("#include \"program.h\"\n#include \"screen.h\"\n\n"),
        "{program}"
    );
    assert!(!program.contains("desktop.h"), "{program}");
    assert!(
        program.contains(" screen_speed = screen_Speed_Slow;\n"),
        "{program}"
    );
    assert!(!program.contains("croft_own_screen_speed"), "{program}");

    for line in [
        "    screen_clear(255);\n",
        "    screen_clear(7);\n",
        "    screen_setup(\"Sam\");\n",
        "void croft_own_screen_frames(croft_int *out)\n{\n",
        "croft_int croft_own_screen_count = 0;\n",
    ] {
        assert!(program.contains(line), "{line} in:\n{program}");
    }

    for line in [
        "#define croft_own_screen_WIDTH (256)\n",
        "typedef croft_u8 croft_own_screen_Speed;\n",
        "#define croft_own_screen_Speed_Fast 1\n",
        // Native C can still leave out what the program doesn't call.
        "#define CROFT_USES_screen_clear\n",
    ] {
        assert!(header.contains(line), "{line} in:\n{header}");
    }

    // `clear` is written where it's called, so its function is left out.
    for c in [&program, &header] {
        assert!(!c.contains("screen_clear(croft_int"), "{c}");
        assert!(!c.contains("croft_own_screen_clear"), "{c}");
    }

    if !has_c_compiler() {
        return;
    }

    fs::copy(source.join("screen.c"), output.join("screen.c")).unwrap();
    fs::copy(source.join("screen.h"), output.join("screen.h")).unwrap();
    fs::copy(source.join("desktop.h"), output.join("desktop.h")).unwrap();

    let built = compile(
        &output,
        &["croft_runtime.c", "program.c", "screen.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "setup Sam\nclear 255\nclear 7\npolled\nframes 1 257 42 9\n1\n"
    );

    fs::remove_dir_all(output).ok();
}

/// Single-value types made with the call form, `Line(text)`, from strings,
/// `Bytes`, lists of strings and records longer than a plain `String` or
/// `Bytes` has room for, keep the whole value, as the brace form does:
/// the call writes it straight into the type's `value`, never through a
/// temporary of the plain type's size.
#[test]
fn makes_single_value_types_in_their_own_room() {
    run_program("single_value_calls");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/single_value_calls");
    let output = generate(&source, "test", "single_value_calls_c");
    let program = fs::read_to_string(output.join("program.c")).expect("the program");

    assert!(!program.contains("longer than 32 characters"), "{program}");
    assert!(!program.contains("croft_string t"), "{program}");

    fs::remove_dir_all(output).ok();
}

/// A string literal is already a C string, so a port call passing one to an
/// adapter whose body only hands it to C calls C where the port is called,
/// with the literal as it's written: no copy into a buffer of its port's
/// `Length` and no check of a `Length` the literal is known to keep. A call
/// passing any other string, or leaving a `Range` for the adapter to check,
/// still calls the adapter's function, which copies and checks as before,
/// and an adapter only ever passed literals has no function left.
#[test]
fn passes_a_string_literal_to_c_with_no_copy() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/native_literals");
    let output = generate(&source, "test", "native_literals");

    let program = fs::read_to_string(output.join("program.c")).unwrap();

    for line in [
        // Literals go straight to C.
        "    terminal_write(\"Hello\\n\");\n",
        " = terminal_label(7, \"ab\");\n",
        "    terminal_set_key(\"#\", 35);\n",
        "    terminal_set_key(\".\", 46);\n",
        "    terminal_write(\"Goodbye\\n\");\n",
        // A string Croft made is copied in the adapter's function.
        "    native_terminal_write(CROFT_VIEW(",
        "void native_terminal_write(croft_string_view p_text, croft_unit *out)\n{\n    char s[2001];\n",
        // A count the call can't prove is checked in the adapter's function,
        // so that call keeps it, literal and all.
        "    native_terminal_label(t_",
        "CROFT_CHECK(((unsigned long) p_count <= 100UL), \"label: count must satisfy Range(0, 100)\");",
    ] {
        assert!(program.contains(line), "{line} in:\n{program}");
    }

    for left_out in [
        "native_terminal_write(croft_string_view_from(",
        "native_terminal_label(7,",
        "native_terminal_set_key",
    ] {
        assert!(!program.contains(left_out), "{left_out} in:\n{program}");
    }

    if !has_c_compiler() {
        return;
    }

    fs::copy(source.join("natives.c"), output.join("natives.c")).unwrap();
    fs::copy(source.join("natives.h"), output.join("natives.h")).unwrap();

    let built = compile(
        &output,
        &["croft_runtime.c", "program.c", "natives.c", "-o", "program"],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("program"))
        .output()
        .expect("it runs");

    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "Hello\n5 made\n702\n503\n#=35 1\n.=46 1\nGoodbye\n"
    );
    assert!(ran.status.success());

    fs::remove_dir_all(output).ok();
}
