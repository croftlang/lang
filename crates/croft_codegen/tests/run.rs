//! Generates C for small Croft programs, builds it with the system C compiler
//! in strict C89 mode, and runs it. Each program's main service fails, and
//! so exits with 1, if any of its checks gives the wrong answer.

mod support;

use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use support::{compile, generate, has_c_compiler, run_program, run_program_at};

#[test]
fn runs_values_enums_lists_and_strings() {
    run_program("values");
}

/// Fields named with C's own words, names ending in `_` and names with
/// letters past ASCII, beside the names they used to share a C name with.
#[test]
fn gives_every_name_its_own_c_name() {
    run_program("c_names");
}

/// The C written for names with letters past ASCII is ASCII only: gcc and
/// z88dk can't build a name like `croft_check_field_Names_Box_año`, though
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

/// A domain calling one function, printing through the built-in `Console`.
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

/// Std.Files through StdioFiles: the file is written, read back and removed,
/// and reading it again stops the program with `NotFound`.
#[test]
fn reads_and_writes_files() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/files");
    let output = generate(&source, "test", "files");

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
    assert_eq!(String::from_utf8_lossy(&ran.stderr), "Std.Files.NotFound\n");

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
/// running, the program stops, naming `adapter`. Two runs straight after
/// each other draw different numbers.
fn rolls_through(folder: &Path, adapter: &str) {
    let rolled = run_in(folder, &[]);
    assert_eq!(String::from_utf8_lossy(&rolled.stdout), "ok\n");
    assert!(rolled.status.success());

    let once = run_in(folder, &["4", "4"]);
    assert_eq!(String::from_utf8_lossy(&once.stdout), "4\n");

    let reversed = run_in(folder, &["6", "1"]);
    assert_eq!(reversed.status.code(), Some(1));

    assert_eq!(
        String::from_utf8_lossy(&reversed.stderr),
        format!("{adapter}.between: low <= high must hold\n")
    );

    let first = run_in(folder, &["draw"]);
    let second = run_in(folder, &["draw"]);

    assert!(first.status.success());
    assert_eq!(String::from_utf8_lossy(&first.stdout).split(' ').count(), 3);
    assert_ne!(first.stdout, second.stdout);
}

/// Std.Random through SeededRandom, whose seed mixes in the process, so
/// runs in the same second still differ.
#[test]
fn rolls_within_range() {
    let Some(output) = build_random("test", "random", "croft_random.c", &[]) else {
        return;
    };

    rolls_through(&output, "SeededRandom");
    fs::remove_dir_all(output).ok();
}

/// Std.Random through SystemRandom, which reads the operating system's
/// random numbers.
#[test]
fn rolls_through_the_system() {
    let Some(output) = build_random("system", "random", "croft_system_random.c", &[]) else {
        return;
    };

    rolls_through(&output, "SystemRandom");
    fs::remove_dir_all(output).ok();
}

/// SystemRandom reads the file `CROFT_RANDOM_FILE` names when a build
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
        "SystemRandom.between: can't read random numbers from the system\n"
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

    rolls_through(&output, "SystemRandom");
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
    assert_eq!(String::from_utf8_lossy(&full.stderr), "Std.Files.NoRoom\n");

    let missing = run("missing");
    assert_eq!(missing.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&missing.stderr),
        "Std.Files.NotFound\n"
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

    // 200 + 1 + 100 bytes, past the longest path StdioFiles passes on.
    let deep = "d".repeat(200);
    fs::create_dir_all(output.join(&deep)).expect("a folder");
    fs::write(output.join(&deep).join("n".repeat(100)), "").expect("a file");

    let too_long = run(&deep);
    assert_eq!(
        String::from_utf8_lossy(&too_long.stderr),
        "Std.Files.Unreadable\n"
    );
    assert_eq!(too_long.status.code(), Some(1));

    // 600 bytes of UTF-8 in one name, which APFS takes and ext4 doesn't.
    fs::create_dir_all(output.join("wide")).expect("a folder");

    if fs::write(output.join("wide").join("日".repeat(200)), "").is_ok() {
        let wide = run("wide");
        assert_eq!(String::from_utf8_lossy(&wide.stderr), "Std.Files.NoRoom\n");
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
        "Std.Files.NotFound\n"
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
    // not tested: GCC warns the test is always true.
    let program = fs::read_to_string(output.join("program.c")).expect("the program");
    assert!(program.contains("CROFT_CHECK((p_offset >= 0L), "));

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
    let failed = |error: &str| (String::new(), format!("Std.Files.{error}\n"));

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

/// Std.Files's open files: a file is read in parts with one open, a closed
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

    let failed = |printed: &str, error: &str| (printed.to_string(), format!("Std.Files.{error}\n"));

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
            (String::new(), "Std.Files.Unreadable\n".to_string()),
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

    let failed = |error: &str| (String::new(), format!("Std.Files.{error}\n"));
    let there = |error: &str| ("there\n".to_string(), format!("Std.Files.{error}\n"));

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
        "Std.Files.Unreadable\n"
    );
    assert_eq!(with_nul.status.code(), Some(1));

    let too_long = run(&["a".repeat(300)]);
    assert_eq!(
        String::from_utf8_lossy(&too_long.stderr),
        "Std.Files.Unreadable\n"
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

/// A shelf saved through FileStorage comes back the same, a missing one is
/// `NotFound`, and a damaged file is `StorageDamaged`.
#[test]
fn saves_and_finds_aggregates_in_files() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/storage");
    let output = generate(&source, "test", "storage");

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

    assert_eq!(String::from_utf8_lossy(&ran.stdout), "ok\n");
    assert!(ran.status.success());
    fs::remove_dir_all(output).ok();
}

/// A saved file changed so that a number no longer fits its field, a tag
/// names no variant, a flag is neither true nor false, or a constraint or
/// invariant is broken loads as `StorageDamaged`, even with checks off.
#[test]
fn finds_damaged_aggregates_in_files() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/damaged_storage");

    for target in ["test", "unchecked"] {
        let output = generate(&source, target, "damaged_storage");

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

        assert_eq!(
            String::from_utf8_lossy(&ran.stdout),
            "ok\n",
            "{target}: {}",
            String::from_utf8_lossy(&ran.stderr)
        );
        assert!(ran.status.success());
        fs::remove_dir_all(output).ok();
    }
}

/// A key longer than the 8 characters a key holds stops the program, even
/// with checks off, instead of being cut short into another aggregate's key.
#[test]
fn stops_on_a_key_too_long_to_keep() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/storage_keys");

    for target in ["test", "unchecked"] {
        let output = generate(&source, target, "storage_keys");
        let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );

        let run = |arguments: &[&str]| {
            std::process::Command::new(output.join("program"))
                .args(arguments)
                .output()
                .expect("it runs")
        };

        let fits = run(&[]);
        assert_eq!(String::from_utf8_lossy(&fits.stdout), "1\n", "{target}");
        assert!(fits.status.success(), "{target}");

        let too_long = run(&["long"]);
        assert_eq!(String::from_utf8_lossy(&too_long.stdout), "", "{target}");
        assert_eq!(
            String::from_utf8_lossy(&too_long.stderr),
            "a key for `Boards` is longer than 8 characters: give `BoardId` a `Range` with fewer digits\n",
            "{target}"
        );
        assert_eq!(too_long.status.code(), Some(1), "{target}");

        fs::remove_dir_all(output).ok();
    }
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
        (String::new(), "Std.Files.Unreadable\n".to_string())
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
        (String::new(), "Std.Files.NotFound\n".to_string())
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
    let failed = |error: &str| (String::new(), format!("Std.Files.{error}\n"));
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
fn keeps_aggregates_through_adapters_of_the_programs_own() {
    run_program("repository_adapter");
}

#[test]
fn makes_an_instance_of_each_generic_for_each_type() {
    run_program("generics");
}

/// The domain body uses generics declared in a context, whose instances are
/// made in that context.
#[test]
fn makes_instances_the_domain_body_uses() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/domain_generics");
    let output = generate(&source, "test", "domain_generics");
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

/// Generic values used from other contexts and the domain body, each
/// instance made once in the context that declares its template.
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
/// from a context and from the domain body.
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
/// listed and kept in an aggregate.
#[test]
fn uses_generics_across_contexts() {
    run_program("generic_contexts");
}

/// Lists get room from the `Length` on a function's result and a command's
/// parameter, not only from fields.
#[test]
fn sizes_lists_from_results_and_command_parameters() {
    run_program("sizes");
}

#[test]
fn runs_commands_events_policies_and_repositories() {
    run_program("game");
}

/// A factory holds a new board to its invariant, and its event reaches the
/// policy only when the board is saved.
#[test]
fn makes_aggregates_through_factories() {
    run_program("factories");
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
        "channel `Orders` is full and no task is left that can take from it\n"
    );

    fs::remove_dir_all(output).ok();
}

/// A field left out of a record, an event or an error holds its starting value.
#[test]
fn fills_in_starting_values() {
    run_program("starting_values");
}

/// `with` changes only the fields it names: every other field keeps the
/// value it was copied with, not its starting value, on values, nested
/// values, generic instances, entities and aggregates in their factories and
/// commands, and a value's invariant still holds.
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

/// An error with a field that holds another error, an error set or an enum
/// of errors, two deep and in an aggregate's error: built, read with `.`,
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
        ("factory", "Board: points must satisfy Range(0, 100)"),
        ("command", "Board: points must satisfy Range(0, 100)"),
        ("entity", "Board.Piece: size must satisfy Range(0, 100)"),
        ("event", "Board.Scored: points must satisfy Range(0, 100)"),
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
        header.contains("} Visitors_Pair_String_where_Length_0_50_Int;"),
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
        header.contains(
            "typedef void (*Ferries_Fare)(CROFT_RANGED(croft_i16) p_miles, croft_int *out);"
        ),
        "{header}"
    );
    assert!(
        header.contains("void Ferries_hello(croft_string_view p_name, croft_text_40 *out);"),
        "{header}"
    );
    assert!(header.contains("    Ferries_Fare fare;"), "{header}");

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
        "croft_copy_Parts_Note",
        "croft_copy_option_Parts_Note",
        "croft_copy_Parts_Message",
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
            "typedef void (*Park_Kernel_Handler)(Park_DinosaurId p_id, croft_string *out);"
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
            "void Shop_noted(const Shop_Order *p_order, const croft_next *p_next, croft_result_int_error *out);"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "void Shop_Weigh_next(croft_string_view p_given0, CROFT_RANGED(croft_i16) p_given1, const croft_next *p_chain, croft_int *out);"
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
            "void Greet_hello_as_Greet_Greeting(const void *p_captured, croft_string_view p_name, croft_text_80 *out);"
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
            "Start.run: let short: each item must satisfy Length(2, 70)",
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

/// Each broken constraint stops the program with a message naming it, and a
/// target that sets `checks = false` doesn't check.
#[test]
fn checks_rules_in_every_build_by_default() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/constraints");
    let output = generate(&source, "test", "constraints");

    // No flags: a build checks its constraints unless its target turns them off.
    let checked = compile(&output, &["croft_runtime.c", "program.c", "-o", "checked"]);

    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );

    let unchecked_output = generate(&source, "unchecked", "constraints");
    let unchecked = compile(
        &unchecked_output,
        &["croft_runtime.c", "program.c", "-o", "unchecked"],
    );

    assert!(
        unchecked.status.success(),
        "{}",
        String::from_utf8_lossy(&unchecked.stderr)
    );

    let run = |program: &str, argument: &str| {
        let folder = if program == "unchecked" {
            &unchecked_output
        } else {
            &output
        };
        let ran = std::process::Command::new(folder.join(program))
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
        (Some(1), "count: numbers must satisfy each Even".to_string())
    );

    assert_eq!(
        run("checked", "contract"),
        (Some(1), "move_bed: from != to must hold".to_string())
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
            "Start.run: let doses must satisfy Length(0, 3)".to_string()
        )
    );
    assert_eq!(
        run("checked", "full"),
        (
            Some(1),
            "Start.run: let few must satisfy Length(0, 8)".to_string()
        )
    );

    assert_eq!(
        run("checked", "port"),
        (
            Some(1),
            "CountingPharmacy.dispense: amount must satisfy Range(1, 50)".to_string()
        )
    );

    assert_eq!(
        run("checked", "port_each"),
        (
            Some(1),
            "CountingPharmacy.dispense: doses must satisfy each Even".to_string()
        )
    );

    assert_eq!(
        run("checked", "repository"),
        (Some(1), "Beds.keep: bed must satisfy Made".to_string())
    );

    assert_eq!(
        run("checked", "event"),
        (
            Some(1),
            "Bed.Changed: sheets must satisfy Range(0, 100000)".to_string()
        )
    );

    assert_eq!(
        run("checked", "event_custom"),
        (Some(1), "Bed.Changed: turned must satisfy Even".to_string())
    );

    assert_eq!(run("unchecked", "argument"), (Some(0), String::new()));
    assert_eq!(run("unchecked", "invariant"), (Some(0), String::new()));
    assert_eq!(run("unchecked", "error_with"), (Some(0), String::new()));
    assert_eq!(run("unchecked", "variant"), (Some(0), String::new()));
    assert_eq!(run("unchecked", "variant_error"), (Some(0), String::new()));
    assert_eq!(run("unchecked", "backwards"), (Some(0), String::new()));
    assert_eq!(run("unchecked", "let"), (Some(0), String::new()));
    assert_eq!(run("unchecked", "full"), (Some(0), String::new()));
    assert_eq!(run("unchecked", "name"), (Some(0), String::new()));
    assert_eq!(run("unchecked", "port"), (Some(0), String::new()));
    assert_eq!(run("unchecked", "repository"), (Some(0), String::new()));
    assert_eq!(run("unchecked", "event"), (Some(0), String::new()));
    assert_eq!(run("unchecked", "event_custom"), (Some(0), String::new()));
    fs::remove_dir_all(output).ok();
    fs::remove_dir_all(unchecked_output).ok();
}

/// A `Bytes` field with no `Length` holds the target's `bytes_length`,
/// however long a `Length` elsewhere is, and one with a `Length` longer than
/// that is kept in a size of its own. A longer value going into one stops a
/// checked build, and is cut short when the target turns checks off. A
/// `let` that `set` changes keeps its inferred size instead.
#[test]
fn keeps_bytes_without_a_length_in_the_targets_size() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/unbounded_bytes");
    let output = generate(&source, "test", "unbounded_bytes");
    let unchecked_output = generate(&source, "unchecked", "unbounded_bytes");

    let runtime = fs::read_to_string(output.join("croft.h")).expect("croft.h");
    assert!(
        runtime.contains("#define CROFT_BYTES_CAPACITY 8"),
        "{runtime}"
    );

    let header = fs::read_to_string(output.join("program.h")).expect("program.h");
    assert!(header.contains("    croft_bytes_300 body;"), "{header}");

    for folder in [&output, &unchecked_output] {
        let built = compile(folder, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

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

    let stopped = (Some(1), "bytes hold at most 8".to_string());
    assert_eq!(run(&output, "none"), (Some(0), String::new()));
    assert_eq!(run(&output, "long"), stopped);
    assert_eq!(run(&output, "set"), (Some(0), String::new()));

    for argument in ["none", "long", "set"] {
        assert_eq!(run(&unchecked_output, argument), (Some(0), String::new()));
    }

    fs::remove_dir_all(output).ok();
    fs::remove_dir_all(unchecked_output).ok();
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

/// A string field with no `Length` holds the target's `strings_length`,
/// however long a `Length` elsewhere is, and one with a `Length` longer than
/// that is kept in a size of its own. A longer value going into one stops a
/// checked build, and is cut short when the target turns checks off. A
/// `let` that `set` changes keeps its inferred size instead.
#[test]
fn keeps_strings_without_a_length_in_the_targets_size() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/unbounded_strings");
    let output = generate(&source, "test", "unbounded_strings");
    let unchecked_output = generate(&source, "unchecked", "unbounded_strings");

    let runtime = fs::read_to_string(output.join("croft.h")).expect("croft.h");
    assert!(
        runtime.contains("#define CROFT_STRING_CAPACITY 8"),
        "{runtime}"
    );

    let header = fs::read_to_string(output.join("program.h")).expect("program.h");
    assert!(header.contains("    croft_text_300 text;"), "{header}");
    assert!(header.contains("    croft_string text;"), "{header}");

    for folder in [&output, &unchecked_output] {
        let built = compile(folder, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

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

    let stopped = (Some(1), "text is longer than 8 characters".to_string());
    assert_eq!(run(&output, "none"), (Some(0), String::new()));
    assert_eq!(run(&output, "long"), stopped);
    assert_eq!(run(&output, "set"), (Some(0), String::new()));

    for argument in ["none", "long", "set"] {
        assert_eq!(run(&unchecked_output, argument), (Some(0), String::new()));
    }

    fs::remove_dir_all(output).ok();
    fs::remove_dir_all(unchecked_output).ok();
}

/// Std.Http's URL takes up to 1024 characters, but is borrowed for the call,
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
    assert!(header.contains("void Std_Http_CurlHttp_get(croft_string_view p_url,"));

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
    assert_eq!(String::from_utf8_lossy(&ran.stderr), "Shop.Closed\n");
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

    let expected = r#"debug.croft:36: dose = Dose {
    mg: 250
    name: "aspirin"
    given: true
    checked: false
}
debug.croft:31: mg * 2 = 40
debug.croft:39: price = 1.25
debug.croft:40: "say \"hi\"" = "say \"hi\""
debug.croft:41: [Remedy.Rest, Remedy.Pills(count: 2, note: "after food")] = [
    Remedy.Rest,
    Remedy.Pills(count: 2, note: "after food")
]
debug.croft:43: stock = ["sword": 1, "shield": 2]
debug.croft:45: seen = [Side.North]
debug.croft:47: none = None
debug.croft:48: Some(more) = Some(41)
debug.croft:50: lost = Err(Overdosed { mg: 9000 })
debug.croft:51: Score(5) = Score(5)
debug.croft:53: code = [0x44, 0x4E]
debug.croft:55: empty = []
debug.croft:58: [dose, stronger, other] = [
    Dose { mg: 250, name: "aspirin", given: true, checked: false },
    Dose { mg: 500, name: "aspirin", given: true, checked: false },
    Dose { mg: 250, name: "ibuprofen", given: true, checked: false }
]
debug.croft:59: given.length() = 3
"#;

    assert_eq!(String::from_utf8_lossy(&ran.stderr), expected);
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "");
    assert_eq!(ran.status.code(), Some(1));
    fs::remove_dir_all(output).ok();
}

/// Text with trigraphs, `*/`, quotes and UTF-8 builds under `-Werror` and
/// prints as written. The C is plain ASCII, and a string's length counts
/// bytes, as the program sees it when it runs.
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
        "a??/b and ??= and ??' done\nq\"b\\s */ end\ntab\there\ncafé ünï 日本\n日本/\n5\ncafé\n"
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
        "debug.croft:31:28: `debug` is turned off for target `release`: take it out, or remove `debug = false` from `[target.release]`"
    );
}

#[test]
fn runs_the_logistics_fixture() {
    run_program_at(&logistics(), "logistics_run");
}

/// The folder of the Logistics fixture.
fn logistics() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/logistics")
}

/// The scripted reports take the cargo from Hong Kong to Helsinki along the
/// route Routing found. Each handling event registered reaches the cargo
/// through the `UpdateDelivery` policy, until it is claimed.
#[test]
fn ships_the_cargo_as_scripted() {
    if !has_c_compiler() {
        return;
    }

    let output = generate(&logistics(), "test", "logistics_outcome");
    let harness = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/harness/logistics_outcome.c");
    fs::copy(harness, output.join("outcome.c")).unwrap();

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
            "outcome.c",
            "program.o",
            "croft_runtime.c",
            "-o",
            "outcome",
        ],
    );

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let ran = std::process::Command::new(output.join("outcome"))
        .output()
        .expect("the harness runs");

    let printed = String::from_utf8_lossy(&ran.stdout);

    assert_eq!(
        printed,
        "Claimed at FIHEL\nRouted\nstatus 0\nlegs 2\nclaimed 1 at FIHEL\nmisdirected 0\nlast event 1 on day 10\n"
    );

    fs::remove_dir_all(output).ok();
}

#[test]
fn compiles_the_logistics_fixture_for_every_target() {
    if !has_c_compiler() {
        return;
    }

    let fixture = logistics();

    for target in ["test", "desktop"] {
        let output = generate(&fixture, target, "logistics");
        let mut files = vec!["-c", "croft_runtime.c", "program.c"];

        if target == "desktop" {
            fs::copy(fixture.join("platform/desktop.c"), output.join("desktop.c")).unwrap();
            files.extend(["croft_files.c", "desktop.c"]);
        }

        let built = compile(&output, &files);

        assert!(
            built.status.success(),
            "{target}: {}",
            String::from_utf8_lossy(&built.stderr)
        );

        fs::remove_dir_all(output).ok();
    }
}

/// Repositories that declare their own operations: finds, a save and a
/// remove that Storage provides, and a query an adapter written for the
/// repository answers.
#[test]
fn runs_operations_a_repository_declares() {
    run_program("repository_operations");
}

/// A repository that only saves, and one that only finds: each gets the
/// serializer it calls and no other, so the strict build has no unused
/// function to reject.
#[test]
fn builds_repositories_that_only_save_or_only_find() {
    run_program("one_way_repositories");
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

    let start = c.find("void Words_name_of(").expect("name_of");
    let body = &c[start..start + c[start..].find("\n}\n").expect("its end")];

    assert!(
        body.contains("croft_string_set(\"circle\", CROFT_OUT((*out)));"),
        "{body}"
    );

    assert!(!body.contains("croft_string t"), "{body}");
    assert!(c.contains("croft_string_view_from(\"square\", 6)"));

    fs::remove_dir_all(output).ok();
}

/// Two or more Bool fields packed into bits: read, set, compared and saved.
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
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/repository_operations");
    let program = support::check_program(&source);
    let report = croft_codegen::size_report(&program, "test").expect("a report");

    let shelf = report.types.iter().find(|ty| ty.name == "Shop.Shelf");

    assert!(
        shelf.is_some_and(|shelf| shelf.stored.is_some()),
        "{report:?}"
    );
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

    let start = c.find("void Words_words(").expect("words");
    let body = &c[start..start + c[start..].find("\n}\n").expect("its end")];

    // Each part is borrowed from the lowered line, and copied only to be
    // given back. A line of 12 characters splits into at most 13 parts.
    assert!(body.contains("croft_list13_string_view t"), "{body}");
    assert!(body.contains("croft_list13_text_12 *out"), "{body}");
    assert!(!body.contains("croft_string t"), "{body}");

    // Results are as long as what the body gives back, or their own `Length`.
    assert!(c.contains("void Words_noun_of(const Words_Command *p_given, croft_text_7 *out)"));
    assert!(c.contains("void Words_second(croft_string_view p_line, croft_text_23 *out)"));
    assert!(c.contains("void Words_code(croft_text_10 *out)"));
    fs::remove_dir_all(output).ok();
}

/// `Bytes` kept in the size they can need, through literals, `add`, `slice`,
/// fields, variants, options, `with`, `set`, and an aggregate saved and found.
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

    assert!(header.contains("void Packets_magic(croft_bytes_2 *out);"));
    assert!(header.contains("void Packets_framed(croft_bytes_view p_payload, croft_bytes_7 *out);"));
    assert!(header
        .contains("void Packets_token_of(const Packets_Message *p_given, croft_bytes_2 *out);"));
    assert!(header.contains("void Packets_body_length(croft_bytes_view p_body, croft_int *out);"));
    assert!(
        header.contains("void Packets_wrapped(croft_bytes_view p_payload, croft_bytes_6 *out);")
    );
    fs::remove_dir_all(output).ok();
}

/// A `Bytes` parameter borrows what it is given, so a short `Bytes` is never
/// copied into a full one to be passed. A save, and `MemoryStorage`, hold as
/// much as the aggregate's save needs, not as much as the longest `Bytes`.
#[test]
fn sizes_saves_and_arguments_by_what_they_hold() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/bounded_bytes");
    let output = generate(&source, "test", "bounded_bytes_saves_c");
    let c = fs::read_to_string(output.join("program.c")).expect("program.c");

    // The magic of a copied header goes to `body_length` where it is.
    assert!(
        c.contains("Packets_body_length(CROFT_BYTES_VIEW(t_43.magic), &t_45);"),
        "{c}"
    );

    // A mailbox saves in 13 bytes: its layout's hash, its identity and its
    // tag of up to 3, though a `Bytes` with no `Length` holds 64.
    let runtime = fs::read_to_string(output.join("croft.h")).expect("croft.h");
    assert!(runtime.contains("#define CROFT_BYTES_CAPACITY 64"));

    let start = c.find("void Packets_Mailboxes_save(").expect("save");
    let save = &c[start..start + c[start..].find("\n}\n").expect("its end")];
    assert!(save.contains("    croft_bytes_13 data;"), "{save}");
    assert!(!save.contains("croft_bytes data;"), "{save}");

    assert!(
        c.contains("static croft_bytes_13 croft_memory_values[8];"),
        "{c}"
    );
    fs::remove_dir_all(output).ok();
}

/// Lists kept in the size they can need, through literals, `add`, `+`,
/// `filter`, `map`, `split`, fields, variants, `with`, `set`, and an
/// aggregate saved and found.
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
/// a string, a map, a set and a sort hold more than 65535 items, with
/// checks on and off. The map's and the set's hash indexes have more than
/// 65536 slots, so they stay at most half full.
#[test]
fn holds_more_than_65535_items_where_lengths_have_32_bits() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/long_lengths");
    let program = support::check_program(&source);

    for target in ["test", "unchecked"] {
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
    let check = function_body(&program, "void Packing_Check_run(");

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
        header.contains("    croft_list3_Packing_Item items;"),
        "{header}"
    );
    assert!(header.contains("    croft_list4_int weights;"), "{header}");
    assert!(
        header.contains("            croft_list2_int coins;"),
        "{header}"
    );
    assert!(
        header.contains("    croft_list3_Packing_Item carrying;"),
        "{header}"
    );

    assert!(header.contains("void Packing_starter(croft_list2_Packing_Item *out);"));
    assert!(header.contains(
        "void Packing_with_flask(const croft_list3_Packing_Item *p_items, croft_list4_Packing_Item *out);"
    ));
    assert!(
        header.contains("void Packing_coins_of(const Packing_Bag *p_bag, croft_list2_int *out);")
    );
    assert!(header
        .contains("void Packing_heavy(const croft_list4_int *p_weights, croft_list4_int *out);"));
    assert!(header
        .contains("void Packing_joined(const croft_list2_int *p_first, croft_list5_int *out);"));
    assert!(
        header.contains("void Packing_words(croft_string_view p_line, croft_list10_text_9 *out);")
    );
    assert!(header.contains("void Packing_total(const croft_list_int *p_weights, croft_int *out);"));

    assert!(header
        .contains("croft_bool croft_equal_list_int(const croft_int *a, croft_length a_length,"));
    assert!(!header.contains("croft_equal_list4_int"), "{header}");
    fs::remove_dir_all(output).ok();
}

/// `set items = items.add(item)` and `set items = items + more` add to the
/// list being set: in a loop, from the list itself, and in a command.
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

/// `set` on lists of numbers, Floats, strings, values, enums and options,
/// as a copy and in place, over a list of 1000 items. A place the list
/// doesn't have stops a checked build, and an unchecked one leaves the
/// list as it was.
#[test]
fn sets_items_of_lists() {
    run_program("list_set");

    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/list_set");
    let checked_output = generate(&source, "wrong", "list_set_wrong");
    let unchecked_output = generate(&source, "unchecked", "list_set_unchecked");

    for output in [&checked_output, &unchecked_output] {
        let built = compile(output, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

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

        assert_eq!(
            run(&unchecked_output, argument),
            (Some(0), "1,2".to_string(), String::new())
        );
    }

    fs::remove_dir_all(checked_output).ok();
    fs::remove_dir_all(unchecked_output).ok();
}

/// `get` and `set` at places a list is known to have, from a `Length` or
/// the items it was made with, give the same answers as at places it may
/// not have, with checks on and off.
#[test]
fn reads_and_sets_known_places() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/known_places");

    for target in ["test", "unchecked"] {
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
}

/// A place a list is known to have is read with no option and no test that
/// it's there, and set with no guard. With checks off a `Length` isn't
/// checked, so only a list's own items count.
#[test]
fn reads_known_places_with_no_test() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/known_places");
    let checked = generate(&source, "test", "known_places_c");
    let unchecked = generate(&source, "unchecked", "known_places_c");
    let checked_c = fs::read_to_string(checked.join("program.c")).expect("program.c");
    let unchecked_c = fs::read_to_string(unchecked.join("program.c")).expect("program.c");

    let moved = function_body(&checked_c, "void Places_Check_moved(");
    assert!(moved.contains("t = v_bodies.items[v_i];"), "{moved}");
    assert!(moved.contains("v_bodies.items[at] = t_3;"), "{moved}");
    assert!(!moved.contains("no place to set at"), "{moved}");
    assert!(!moved.contains("croft_option"), "{moved}");

    // A counter past the fewest items still gives back the fallback.
    let total = function_body(&checked_c, "void Places_Check_total(");
    assert_eq!(total.matches(".length").count(), 1, "{total}");

    let field = function_body(&checked_c, "void Places_Check_named(");
    assert!(field.contains("= (*p_pair).items.items[0];"), "{field}");

    let moved = function_body(&unchecked_c, "void Places_Check_moved(");
    assert!(moved.contains("no place to set at"), "{moved}");

    for program in [&checked_c, &unchecked_c] {
        let doubled = function_body(program, "void Places_Check_doubled(");
        assert!(!doubled.contains("no place to set at"), "{doubled}");
        assert!(!doubled.contains("croft_option"), "{doubled}");
    }

    fs::remove_dir_all(checked).ok();
    fs::remove_dir_all(unchecked).ok();
}

/// `get` at a place a list can never have, past its room or below 0, gives
/// back `None`, and `drop` and `take` by a count that's at most 0 or at
/// least the room keep every item or none, with checks on and off, and
/// with lengths in 16 bits. Linux gcc fails the strict build over a read of
/// the array past its end, or a test that's always true, even in code that
/// never runs.
#[test]
fn reads_places_past_the_room() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/places_past_room");

    for target in ["test", "unchecked", "narrow"] {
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
        let asked = function_body(&program, "void Places_Check_asked(");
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
/// than the list of them has room for stop a checked build, and an
/// unchecked one keeps the groups that fit.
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

    assert_eq!(run("full"), (Some(1), "a list is full".to_string()));
    assert_eq!(run("unchecked"), (Some(0), String::new()));
}

/// A string split into exactly as many parts or lines as a list of strings
/// holds keeps them all. One more stops a checked build, rather than
/// dropping the rest, and an unchecked one keeps the parts that fit.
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

    let full = (Some(1), "a list is full".to_string());
    assert_eq!(run("split"), full);
    assert_eq!(run("lines"), full);
    assert_eq!(run("unchecked_split"), (Some(0), String::new()));
    assert_eq!(run("unchecked_lines"), (Some(0), String::new()));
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
        (
            "set 0",
            "Check.run: let held must satisfy Range(number, top)",
        ),
        (
            "each 3",
            "Check.run: let low must satisfy each AtLeast(number)",
        ),
        (
            "text 5",
            "Check.run: let wrong must satisfy StartsWith(prefix)",
        ),
        (
            "decimal -1",
            "Check.run: let cost must satisfy Range(0, number)",
        ),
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

/// Adding to the list being set copies no whole list, in a service or in a
/// command: the new items are written straight onto its end.
#[test]
fn copies_no_list_to_add_to_it() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/appends");
    let output = generate(&source, "test", "appends_c");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    let check = function_body(&program, "void Appends_Check_run(");

    assert!(
        check.contains("            t.items[t.length] = (v_i * 2);"),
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

    let pack = function_body(&program, "void Appends_Bag_Pack(");
    assert!(!pack.contains("croft_list"), "{pack}");
    assert!(
        pack.contains("self.names.items[self.names.length] = t;"),
        "{pack}"
    );

    fs::remove_dir_all(output).ok();
}

/// `set map = map.set(key, value)` and `set items = items.add(item)` on a
/// set change the map or set being set: in a loop, from itself, and in a
/// command.
#[test]
fn changes_a_map_or_set_in_place() {
    run_program("changes_in_place");
}

/// Setting a key of the map being set, or adding to the set being set,
/// copies no whole map or set, in a service or in a command.
#[test]
fn copies_no_map_or_set_to_change_it() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/changes_in_place");
    let output = generate(&source, "test", "changes_in_place_c");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    let check = function_body(&program, "void Changes_Check_run(");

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

    let stock = function_body(&program, "void Changes_Shelf_Stock(");

    for copy in [
        "= self.counts;",
        "= self.tags;",
        "self.counts = ",
        "self.tags = ",
    ] {
        assert!(!stock.contains(copy), "{stock}");
    }

    assert!(stock.contains("self.counts.values["), "{stock}");
    assert!(stock.contains("self.tags.items["), "{stock}");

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

    let start = c.find("void Orders_read(").expect("read");
    let body = &c[start..start + c[start..].find("\n}\n").expect("its end")];

    assert!(
        body.contains("(*out).value.tag = Orders_Order_Wait;"),
        "{body}"
    );
    assert!(!body.contains("Orders_Order t"), "{body}");
    fs::remove_dir_all(output).ok();
}

#[test]
fn works_out_narrow_numbers_as_if_they_had_32_bits() {
    run_program("narrow_numbers");
}

/// `repeat` and `pad_left` given any number up to either end of `Int` stop
/// with checks on when the text doesn't fit, and cut it short with them off.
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
    let unchecked = generate(&source, "unchecked", "repeat_counts_unchecked");

    for folder in [&checked, &unchecked] {
        let built = compile(
            folder,
            &["-ftrapv", "croft_runtime.c", "program.c", "-o", "program"],
        );

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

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

    // What each gives with checks on, and with them off.
    let cases = [
        ("repeat ab 3", fits("ababab"), fits("ababab")),
        ("repeat ab 6", fits("abababababab"), fits("abababababab")),
        ("repeat ab 7", too_long.clone(), fits("abababababab")),
        ("repeat abc 5", too_long.clone(), fits("abcabcabcabc")),
        (
            "repeat ab 1073741824",
            too_long.clone(),
            fits("abababababab"),
        ),
        (
            "repeat ab 2147483647",
            too_long.clone(),
            fits("abababababab"),
        ),
        ("repeat ab -2147483648", fits(""), fits("")),
        ("pad ab 5", fits("---ab"), fits("---ab")),
        ("pad ab -2147483648", fits("ab"), fits("ab")),
        ("pad ab 2147483647", padded_too_long, fits("------------")),
    ];

    for (arguments, with_checks, without_checks) in cases {
        assert_eq!(run(&checked, arguments), with_checks, "{arguments}");
        assert_eq!(
            run(&unchecked, arguments),
            without_checks,
            "{arguments} without checks"
        );
    }

    fs::remove_dir_all(checked).ok();
    fs::remove_dir_all(unchecked).ok();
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

/// Whole numbers have exactly 32 bits. With checks on, arithmetic past them
/// and dividing by zero stop the program; with them off the answer wraps
/// around in 32 bits and dividing by zero gives 0. So it is for `pow`, which
/// gives 0 for an exponent below zero, and `clamp`, which gives its low when
/// that is above its high; checked arithmetic gives `None` either way.
#[test]
fn works_out_whole_numbers_in_32_bits() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/arithmetic");
    let checked = generate(&source, "test", "arithmetic");
    let unchecked = generate(&source, "unchecked", "arithmetic_unchecked");

    // `-ftrapv` stops the program on any signed overflow, which `-O2` could
    // otherwise fold into an answer that happens to look right.
    for folder in [&checked, &unchecked] {
        let built = compile(
            folder,
            &["-ftrapv", "croft_runtime.c", "program.c", "-o", "program"],
        );

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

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

    // A small divisor that is never zero divides inline, with its sign tested.
    let body = fs::read_to_string(checked.join("program.c")).expect("the program");

    assert!(
        body.contains("(*out) = (p_a < 0 ? (-((-p_a) / p_b)) : (p_a / p_b));"),
        "{body}"
    );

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

    // What each gives with checks on, and with them off.
    let cases = [
        (
            "add 2147483646 1",
            (Some(0), "2147483647".to_string()),
            "2147483647",
        ),
        ("add 2147483647 1", too_big.clone(), "-2147483648"),
        ("subtract -2147483648 1", too_big.clone(), "2147483647"),
        (
            "multiply -65536 32768",
            (Some(0), "-2147483648".to_string()),
            "-2147483648",
        ),
        ("multiply 46341 46341", too_big.clone(), "-2147479015"),
        ("multiply 65536 65536", too_big.clone(), "0"),
        ("divide -7 2", (Some(0), "-3".to_string()), "-3"),
        ("divide 10 0", by_zero.clone(), "0"),
        ("divide -2147483648 -1", too_big.clone(), "-2147483648"),
        ("remainder -7 2", (Some(0), "-1".to_string()), "-1"),
        ("remainder 5 0", by_zero.clone(), "0"),
        ("remainder -2147483648 -1", (Some(0), "0".to_string()), "0"),
        ("negate -2147483648", too_big.clone(), "-2147483648"),
        ("abs -2147483648", too_big.clone(), "-2147483648"),
        (
            "shift 1 31",
            (Some(0), "-2147483648".to_string()),
            "-2147483648",
        ),
        ("sum 2147483647 1", too_big.clone(), "-2147483648"),
        ("small_divide -7 2", (Some(0), "-3".to_string()), "-3"),
        ("small_divide 7 2", (Some(0), "3".to_string()), "3"),
        (
            "small_divide_negative -7 -2",
            (Some(0), "3".to_string()),
            "3",
        ),
        (
            "small_divide_negative 7 -2",
            (Some(0), "-3".to_string()),
            "-3",
        ),
        ("small_remainder -7 -2", (Some(0), "-1".to_string()), "-1"),
        ("small_remainder 7 -2", (Some(0), "1".to_string()), "1"),
        (
            "decimal_add 21474836 1",
            decimal_too_big.clone(),
            "-21474835.96",
        ),
        (
            "decimal_add 30000000 0",
            decimal_too_big.clone(),
            "-12949672.96",
        ),
        (
            "decimal_subtract -21474836 1",
            decimal_too_big.clone(),
            "21474835.96",
        ),
        (
            "decimal_negate 5 2",
            (Some(0), "-3.00".to_string()),
            "-3.00",
        ),
        (
            "decimal_times 1000 -3",
            (Some(0), "-3000.00".to_string()),
            "-3000.00",
        ),
        ("decimal_times 21474836 2", decimal_too_big.clone(), "-0.96"),
        (
            "decimal_multiply 50000 50000",
            decimal_too_big.clone(),
            "8918968.32",
        ),
        (
            "decimal_multiply 40000 500",
            (Some(0), "20000000.00".to_string()),
            "20000000.00",
        ),
        (
            "decimal_multiply -3 7",
            (Some(0), "-21.00".to_string()),
            "-21.00",
        ),
        ("decimal_divide 1 3", (Some(0), "0.33".to_string()), "0.33"),
        ("decimal_divide 2 0", by_zero.clone(), "0.00"),
        // Two whole numbers where a decimal is expected are made decimals
        // first: 10 / 4 is 2.50 there, and 2 as a whole number. Each must
        // fit as a decimal, which holds less than a whole number does.
        ("whole_divide 10 4", (Some(0), "2.50".to_string()), "2.50"),
        ("divide 10 4", (Some(0), "2".to_string()), "2"),
        ("whole_divide -5 8", (Some(0), "-0.62".to_string()), "-0.62"),
        ("whole_divide 1 0", by_zero.clone(), "0.00"),
        (
            "whole_multiply 30000 1000",
            decimal_too_big.clone(),
            "-12949672.96",
        ),
        (
            "whole_subtract 30000000 29999999",
            decimal_too_big.clone(),
            "1.00",
        ),
        // Decimals with hundredths: rounding half to even, and the edges of
        // 32 bits, rounding included.
        (
            "hundredths_multiply 0.05 0.10",
            (Some(0), "0.00".to_string()),
            "0.00",
        ),
        (
            "hundredths_multiply 0.15 0.10",
            (Some(0), "0.02".to_string()),
            "0.02",
        ),
        (
            "hundredths_multiply -0.15 0.10",
            (Some(0), "-0.02".to_string()),
            "-0.02",
        ),
        (
            "hundredths_multiply 0.25 -0.10",
            (Some(0), "-0.02".to_string()),
            "-0.02",
        ),
        (
            "hundredths_multiply 21474836.47 1.00",
            (Some(0), "21474836.47".to_string()),
            "21474836.47",
        ),
        (
            "hundredths_multiply -21474836.48 1.00",
            (Some(0), "-21474836.48".to_string()),
            "-21474836.48",
        ),
        (
            "hundredths_multiply -21474836.48 -1.00",
            decimal_too_big.clone(),
            "-21474836.48",
        ),
        (
            "hundredths_multiply 3932.22 5461.25",
            decimal_too_big.clone(),
            "-21474836.48",
        ),
        (
            "hundredths_multiply -3932.22 5461.25",
            (Some(0), "-21474836.48".to_string()),
            "-21474836.48",
        ),
        (
            "hundredths_multiply 320.50 67004.17",
            decimal_too_big.clone(),
            "-21474836.48",
        ),
        (
            "hundredths_multiply -320.50 67004.17",
            (Some(0), "-21474836.48".to_string()),
            "-21474836.48",
        ),
        (
            "hundredths_multiply 5994.79 7164.50",
            decimal_too_big.clone(),
            "0.00",
        ),
        (
            "hundredths_multiply 21474836.47 21474836.47",
            decimal_too_big.clone(),
            "9878424.78",
        ),
        (
            "hundredths_divide 0.01 2.00",
            (Some(0), "0.00".to_string()),
            "0.00",
        ),
        (
            "hundredths_divide 0.03 2.00",
            (Some(0), "0.02".to_string()),
            "0.02",
        ),
        (
            "hundredths_divide -2.00 3.00",
            (Some(0), "-0.67".to_string()),
            "-0.67",
        ),
        (
            "hundredths_divide 21474836.47 -1.00",
            (Some(0), "-21474836.47".to_string()),
            "-21474836.47",
        ),
        (
            "hundredths_divide -21474836.48 1.00",
            (Some(0), "-21474836.48".to_string()),
            "-21474836.48",
        ),
        (
            "hundredths_divide 8589934.59 0.40",
            decimal_too_big.clone(),
            "-21474836.48",
        ),
        (
            "hundredths_divide -8589934.59 0.40",
            (Some(0), "-21474836.48".to_string()),
            "-21474836.48",
        ),
        (
            "hundredths_divide 21474836.47 0.01",
            decimal_too_big.clone(),
            "-1.00",
        ),
        ("hundredths_divide 1.00 0.00", by_zero.clone(), "0.00"),
        ("clamp 50 0 10", (Some(0), "10".to_string()), "10"),
        ("clamp -5 0 10", (Some(0), "0".to_string()), "0"),
        ("clamp 5 10 0", low_above_high.clone(), "10"),
        ("decimal_clamp 0 3", (Some(0), "0.50".to_string()), "0.50"),
        ("pow 3 4", (Some(0), "81".to_string()), "81"),
        ("pow 7 0", (Some(0), "1".to_string()), "1"),
        (
            "pow -2 31",
            (Some(0), "-2147483648".to_string()),
            "-2147483648",
        ),
        ("pow 2 31", too_big.clone(), "-2147483648"),
        ("pow 65536 2", too_big.clone(), "0"),
        ("pow 2 -1", below_zero.clone(), "0"),
        ("sign -9", (Some(0), "-1".to_string()), "-1"),
        ("sign 0", (Some(0), "0".to_string()), "0"),
        ("checked_add 2 3", (Some(0), "5".to_string()), "5"),
        ("checked_add 2147483647 1", none.clone(), "none"),
        ("checked_subtract -2147483648 1", none.clone(), "none"),
        ("checked_multiply 65536 32768", none.clone(), "none"),
        (
            "checked_multiply -65536 32768",
            (Some(0), "-2147483648".to_string()),
            "-2147483648",
        ),
        ("shift 1 40", shift_past.clone(), "256"),
        ("shift 1 -1", shift_past.clone(), "-2147483648"),
        ("shift_right -256 36", shift_past.clone(), "-16"),
        (
            "ranged_add 2000000000 2000000000",
            outside("ranged_add", "a", "Range(0, 1000000000)"),
            "-294967296",
        ),
        (
            "ranged_multiply 65535 65535",
            outside("ranged_multiply", "a", "Range(0, 46340)"),
            "-131071",
        ),
        (
            "ranged_negate -2147483648",
            outside("ranged_negate", "a", "Range(-2147483647, 2147483647)"),
            "-2147483648",
        ),
        (
            "ranged_abs -2147483648",
            outside("ranged_abs", "a", "Range(-2147483647, 2147483647)"),
            "-2147483648",
        ),
        (
            "ranged_get -5",
            outside("ranged_get", "at", "Range(0, 1000)"),
            "-1",
        ),
    ];

    for (arguments, with_checks, without) in cases {
        assert_eq!(run(&checked, arguments), with_checks, "{arguments}");

        assert_eq!(
            run(&unchecked, arguments),
            (Some(0), without.to_string()),
            "{arguments} without checks"
        );
    }

    fs::remove_dir_all(checked).ok();
    fs::remove_dir_all(unchecked).ok();
}

/// Std.Time's days_between and add_days, on every date a Date holds,
/// is_leap_year on every year, and a clock written in Croft.
#[test]
fn counts_days_on_the_calendar() {
    run_program("dates");
}

/// Std.Time's SystemClock reads the machine's clock, and a date past 9999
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

/// Std.Text's replace, index_of, lines, repeat, padding and join.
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

/// Std.Text's code_at, from_code, to_hex, from_hex, to_decimal and trim,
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
        let start = c.find(&format!("void Searches_{name}(")).expect(name);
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
        "searches.croft:22: n = 1\nsearches.croft:22: n = 2\nsearches.croft:22: n = 3\n"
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

    let by_key = body("Sorting_by_key");

    assert!(by_key.contains("croft_order_int(keys, "), "{by_key}");
    assert!(!by_key.contains("while"), "{by_key}");
    assert!(!c.contains("held"), "{c}");

    let in_order = body("Sorting_in_order");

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

    assert_eq!(frame("Sorting_by_key"), Some(5504), "{report:?}");
    assert_eq!(frame("Sorting_in_order"), Some(4004), "{report:?}");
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
            ("Layout.Flag", flag),
            ("Layout.Holder", holder),
            ("Layout.Mixed", mixed),
            ("Layout.Named", named),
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
/// `let`'s `Length`, stops a checked build. Unchecked, the item goes at the nearest end of the list,
/// and the set keeps the items it has room for.
#[test]
fn stops_at_a_missing_place_or_a_full_set() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/collection_mistakes");
    let checked_output = generate(&source, "test", "collection_mistakes");
    let unchecked_output = generate(&source, "unchecked", "collection_mistakes_unchecked");

    for output in [&checked_output, &unchecked_output] {
        let built = compile(output, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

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
    let full = "Start.run: let seen must satisfy Length(0, 2)".to_string();

    assert_eq!(
        run(&checked_output, "insert"),
        (Some(1), String::new(), missing.clone())
    );

    assert_eq!(
        run(&checked_output, "below"),
        (Some(1), String::new(), missing)
    );

    assert_eq!(run(&checked_output, "full"), (Some(1), String::new(), full));

    assert_eq!(
        run(&unchecked_output, "insert"),
        (Some(0), "1,2,3".to_string(), String::new())
    );

    assert_eq!(
        run(&unchecked_output, "below"),
        (Some(0), "3,1,2".to_string(), String::new())
    );

    assert_eq!(
        run(&unchecked_output, "full"),
        (Some(0), "2,3".to_string(), String::new())
    );

    fs::remove_dir_all(checked_output).ok();
    fs::remove_dir_all(unchecked_output).ok();
}

/// A `let` list, set or map grown past its `Length` one step at a time, in
/// place or through a copy, stops a checked build with the message a whole
/// new value breaking it gives, naming the service and the `let`. A list
/// or set grown in a function's result names that result instead.
/// Unchecked, each keeps the items it has room for.
#[test]
fn names_the_let_a_growing_step_breaks() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/let_lengths");
    let checked_output = generate(&source, "test", "let_lengths");
    let unchecked_output = generate(&source, "unchecked", "let_lengths_unchecked");

    for output in [&checked_output, &unchecked_output] {
        let built = compile(output, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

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
            format!("Start.run: let {name} must satisfy Length(0, 2)"),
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

    for argument in ["add", "set", "map"] {
        assert_eq!(
            run(&unchecked_output, argument),
            (Some(0), "2".to_string(), String::new()),
            "{argument}"
        );
    }

    fs::remove_dir_all(checked_output).ok();
    fs::remove_dir_all(unchecked_output).ok();
}

/// A `let` that `set` changes is kept in the size its `Length` gives it,
/// longer or shorter than the target's own, so it holds every value its
/// `Length` allows. One more stops a checked build, naming the `let` where
/// its own room runs out, and is cut short in an unchecked one.
#[test]
fn keeps_a_set_let_in_the_size_its_length_gives() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/let_sizes");
    let checked_output = generate(&source, "test", "let_sizes");
    let unchecked_output = generate(&source, "unchecked", "let_sizes_unchecked");

    for output in [&checked_output, &unchecked_output] {
        let built = compile(output, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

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
    assert_eq!(run(&unchecked_output, "text short data items"), filled);

    let broken = |name: &str, most: i64| {
        (
            Some(1),
            String::new(),
            format!("Start.run: let {name} must satisfy Length(0, {most})"),
        )
    };

    assert_eq!(run(&checked_output, "short more"), broken("short", 4));
    assert_eq!(run(&checked_output, "items more"), broken("items", 3));

    // The longest string and `Bytes` in the program stop where they're joined.
    assert_eq!(run(&checked_output, "text more").0, Some(1));
    assert_eq!(run(&checked_output, "data more").0, Some(1));

    let cut = |printed: &str| (Some(0), printed.to_string(), String::new());

    assert_eq!(run(&unchecked_output, "text more"), cut("12\n0\n0\n0"));
    assert_eq!(run(&unchecked_output, "short more"), cut("0\n4\n0\n0"));
    assert_eq!(run(&unchecked_output, "data more"), cut("0\n0\n20\n0"));
    assert_eq!(run(&unchecked_output, "items more"), cut("0\n0\n0\n3"));

    fs::remove_dir_all(checked_output).ok();
    fs::remove_dir_all(unchecked_output).ok();
}

/// A result, field or `let` grown, copied or given a list literal past its
/// `Length` stops a checked build with the message the result, field or
/// `let` check gives, for functions, services, values, `with`, factories,
/// commands and adapters. A list no `Length` names still says only that
/// it's full. Unchecked, each keeps the items it has room for.
#[test]
fn names_the_result_or_field_a_growing_step_breaks() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/result_field_lengths");
    let checked_output = generate(&source, "test", "result_field_lengths");
    let unchecked_output = generate(&source, "unchecked", "result_field_lengths_unchecked");

    for output in [&checked_output, &unchecked_output] {
        let built = compile(output, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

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
            "Gather.run: the result must satisfy Length(0, 2)",
        ),
        ("plain", "a list is full"),
        ("field", "Kit: items must satisfy Length(0, 2)"),
        ("with", "Kit: items must satisfy Length(0, 2)"),
        ("tray", "Tray: items must satisfy Length(0, 1)"),
        ("factory", "Pack: carrying must satisfy Length(0, 2)"),
        ("command", "Pack: carrying must satisfy Length(0, 2)"),
        ("swap", "Pack: latest must satisfy Length(0, 1)"),
        ("adapter", "ListShelf: items must satisfy Length(0, 2)"),
        ("latest", "ListShelf: latest must satisfy Length(0, 1)"),
        ("literal", "Kit: items must satisfy Length(0, 2)"),
        ("literal_with", "Kit: items must satisfy Length(0, 2)"),
        (
            "literal_factory",
            "Pack: carrying must satisfy Length(0, 2)",
        ),
        (
            "literal_command",
            "Pack: carrying must satisfy Length(0, 2)",
        ),
        (
            "literal_adapter",
            "ListShelf: items must satisfy Length(0, 2)",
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

    let kept = [
        ("result", "2"),
        ("copy", "1"),
        ("set", "2"),
        ("map", "2"),
        ("service", "2"),
        ("plain", "2"),
        ("field", "2"),
        ("tray", "1"),
        ("factory", "2"),
        ("command", "2"),
        ("adapter", "2"),
        ("literal", "2"),
        ("literal_with", "2"),
        ("literal_factory", "2"),
        ("literal_command", "2"),
        ("literal_adapter", "2"),
        ("literal_result", "2"),
        ("literal_let", "2"),
        ("literal_plain", "1"),
    ];

    for (argument, length) in kept {
        assert_eq!(
            run(&unchecked_output, argument),
            (Some(0), length.to_string(), String::new()),
            "{argument}"
        );
    }

    fs::remove_dir_all(checked_output).ok();
    fs::remove_dir_all(unchecked_output).ok();
}

/// An adapter's field starts with its starting value, whether the adapter
/// is for a port, a repository or `Storage`. Checked, a starting value
/// `croft check` can't work out that breaks the field's constraints stops
/// the program before it runs, with the field check's message. Unchecked,
/// the field keeps it.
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
            "LongShelf: items must satisfy Length(0, 1)",
        ),
        (
            "big",
            Some(1),
            "",
            "BigShelf: size must satisfy Range(0, 9)",
        ),
        (
            "stored",
            Some(1),
            "",
            "ListPacks: saved must satisfy Range(0, 9)",
        ),
        ("long_unchecked", Some(0), "2", ""),
        ("big_unchecked", Some(0), "12", ""),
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

/// Lists, sets and maps with room for one or two items, made empty, given
/// fewer items than they hold, or cut from a longer list, then copied whole.
/// Checked or not, the C builds without gcc warning that a slot past a
/// collection's length is used unset, and the program runs.
#[test]
fn copies_small_collections_without_unset_slots() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/small_collections");

    for (target, name) in [
        ("test", "small_collections"),
        ("unchecked", "small_collections_unchecked"),
    ] {
        let output = generate(&source, target, name);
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
        let start = c.find(&format!("void Fallbacks_{name}(")).expect(name);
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
        "fallbacks.croft:26: 5 = 5\nfallbacks.croft:28: n = 6\nfallbacks.croft:28: n = 7\nfallbacks.croft:28: n = 7\n"
    );

    assert_eq!(String::from_utf8_lossy(&ran.stdout), "printed\n");
    fs::remove_dir_all(output).ok();
}

/// An option's `map` keeps the string or `Bytes` its lambda gives in that
/// value's own size, with checks on and off: a one-letter field is copied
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
    let output = generate(&source, "unchecked", "option_map_sizes_unchecked");
    let c = fs::read_to_string(output.join("program.c")).expect("program.c");

    let start = c.find("void Maps_Check_line(").expect("line");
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

/// The domain passes up an enum of errors that includes an aggregate with none yet,
/// and services pass up that aggregate's factory and command results through it.
#[test]
fn passes_up_an_enum_of_errors_that_has_none_yet() {
    run_program("empty_errors");
}

/// A constraint with `or`, on a parameter or in the contract, fails the call
/// with its error, with checks on and with the target's checks turned off.
#[test]
fn fails_with_a_constraints_error() {
    run_program("failing_constraints");

    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/failing_constraints");
    let output = generate(&source, "unchecked", "failing_constraints_unchecked");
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
    fs::remove_dir_all(output).ok();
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
/// for byte, NUL and 255 included, with checks on and off.
#[test]
fn writes_text_and_bytes_without_new_lines() {
    if !has_c_compiler() {
        return;
    }

    for target in ["test", "unchecked"] {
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

/// With checks on, a line longer than a string and an exit code outside
/// 0 to 255 stop the program; with checks off, the line keeps what fits and
/// skips the rest, and the exit code keeps its lowest 8 bits.
#[test]
fn never_cuts_a_line_short_with_checks_on() {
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
    assert_eq!(
        said(&bad_code),
        "Process.exit: code must satisfy Range(0, 255)\n"
    );
    assert_eq!(bad_code.status.code(), Some(1));

    fs::remove_dir_all(checked).ok();

    let (unchecked, run) = console_input("unchecked", "long_lines");

    let kept = run(&long_line, &[]);
    let expected = format!("32\n{}\n2\nok\nthe end\n", "x".repeat(32));
    assert_eq!(String::from_utf8_lossy(&kept.stdout), expected);
    assert_eq!(kept.status.code(), Some(0));

    let wrapped = run("stop\n", &["300"]);
    assert_eq!(wrapped.status.code(), Some(300 & 255));

    fs::remove_dir_all(unchecked).ok();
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
/// None for one that isn't set or a name no variable can have. With checks
/// on, a value longer than a string stops the program; with checks off, it
/// keeps what fits.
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

    let (unchecked, run) = environment("unchecked", "environment_unchecked");

    let kept = run(&[("CROFT_LONG", &long)], &["CROFT_LONG"]);
    let expected = format!("32\n{}\n", "v".repeat(32));
    assert_eq!(String::from_utf8_lossy(&kept.stdout), expected);
    assert_eq!(kept.status.code(), Some(0));

    fs::remove_dir_all(unchecked).ok();
}

/// Std.Encoding's hex, base64 and percent-encoding there and back, and the
/// CRC-16/CCITT-FALSE and CRC-32 check values.
#[test]
fn encodes_and_decodes_hex_base64_and_percents() {
    run_program("encoding");
}

/// `from_hex` and `to_hex` read and write bytes in a context that imports
/// them from Std.Encoding, and whole numbers in one that imports them from
/// Std.Text, in the same program.
#[test]
fn reads_hex_as_each_context_imports_it() {
    run_program("hex_both");
}

/// Hex longer than the string it goes into stops a checked build, and is
/// cut short with `checks = false`, as any other string is.
#[test]
fn stops_on_hex_longer_than_a_string_holds() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/encoding_room");

    for (target, code, stdout, stderr) in [
        ("test", 1, "", "hex text is longer than a string can hold\n"),
        ("unchecked", 0, "0102030405060708090A0B0C0D0E0F10\n", ""),
    ] {
        let output = generate(&source, target, &format!("encoding_room_{target}"));
        let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );

        let ran = std::process::Command::new(output.join("program"))
            .output()
            .expect("it runs");

        assert_eq!(ran.status.code(), Some(code), "{target}");
        assert_eq!(String::from_utf8_lossy(&ran.stdout), stdout, "{target}");
        assert_eq!(String::from_utf8_lossy(&ran.stderr), stderr, "{target}");
        fs::remove_dir_all(output).ok();
    }
}

/// Methods and fields on constants.
#[test]
fn calls_methods_on_constants() {
    run_program("constant_methods");
}

/// Built-in standard types written with their standard context in front,
/// `Std.Collections.Map<String, Int>`, work wherever a type is written.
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

/// Standard names written in full, such as `Std.Time.Date` and
/// `Std.Files.FileError.NotFound`, build and run with no import, which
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

/// A byte worked out while the program runs stops a checked build when it
/// isn't from 0 to 255, in a literal as in `add` and `set`, and keeps only
/// its low bits when the target turns checks off.
#[test]
fn stops_at_a_byte_past_255() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/byte_items");
    let output = generate(&source, "test", "byte_items");
    let unchecked_output = generate(&source, "unchecked", "byte_items_unchecked");

    for folder in [&output, &unchecked_output] {
        let built = compile(folder, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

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
        assert_eq!(
            run(&unchecked_output, case),
            (Some(0), String::new()),
            "{case}"
        );
    }

    fs::remove_dir_all(output).ok();
    fs::remove_dir_all(unchecked_output).ok();
}

/// A save or a `Files.write` that fails part way, here because the program
/// may write no bytes at all (`ulimit -f 0`), leaves the copy that was
/// there before as it was, and no temporary file beside it.
#[cfg(unix)]
#[test]
fn keeps_the_old_copy_when_a_save_fails() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/failed_saves");
    let output = generate(&source, "test", "failed_saves");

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

    // The shell ignores the signal a write past the limit sends, and the
    // program it starts keeps ignoring it, so the write fails instead.
    let run = |limit: &str, step: &str| {
        let ran = std::process::Command::new("sh")
            .args([
                "-c",
                &format!("trap '' XFSZ; ulimit -f {limit}; exec ./program {step}"),
            ])
            .current_dir(&output)
            .output()
            .expect("it runs");

        (
            String::from_utf8_lossy(&ran.stdout).into_owned(),
            String::from_utf8_lossy(&ran.stderr).into_owned(),
        )
    };

    let kept = |before: &str| (format!("{before}500\nfirst\n"), String::new());

    assert_eq!(run("unlimited", "first"), kept("saved\n"));
    assert_eq!(
        run("0", "second"),
        kept("account not saved\nnote not written\n")
    );
    assert_eq!(run("unlimited", "check"), kept(""));

    let mut names: Vec<String> = fs::read_dir(&output)
        .expect("the folder")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| !name.ends_with(".c") && !name.ends_with(".h"))
        .collect();

    names.sort();

    assert_eq!(names, ["accoun1.dat", "note.txt", "program"]);
    fs::remove_dir_all(output).ok();
}

/// A string or `Bytes` longer than a parameter's size stops a checked build
/// at the call, and is cut to that size when checks are off, so the body of a
/// function or an adapter never works with more than it was written for. A
/// port the runtime supplies takes any length, and so does a constraint,
/// whose arithmetic on the length is checked for the length it's given.
#[test]
fn checks_values_longer_than_their_parameters() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/long_arguments");
    let mut programs = Vec::new();

    for target in ["test", "unchecked"] {
        let output = generate(&source, target, "long_arguments");
        let built = compile(&output, &["croft_runtime.c", "program.c", "-o", target]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );

        programs.push(output.join(target));
    }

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

    let (checked, unchecked) = (&programs[0], &programs[1]);
    let printed = |text: &str| (Some(0), text.to_string(), String::new());
    let stopped = |message: &str| (Some(1), String::new(), message.to_string());
    let fits = format!("1200000000\n{}", "x".repeat(20));

    assert_eq!(run(checked, "fits"), printed(&fits));
    assert_eq!(run(unchecked, "fits"), printed(&fits));

    assert_eq!(
        run(checked, "text"),
        stopped("scaled: s is longer than 32 characters")
    );
    assert_eq!(run(unchecked, "text"), printed("1920000000"));

    assert_eq!(
        run(checked, "kept"),
        stopped("keep: s is longer than 32 characters")
    );
    assert_eq!(run(unchecked, "kept"), printed(&"x".repeat(32)));

    assert_eq!(
        run(checked, "bytes"),
        stopped("weigh: b is longer than 64 bytes")
    );
    assert_eq!(run(unchecked, "bytes"), printed("1920000000"));

    assert_eq!(
        run(checked, "adapter"),
        stopped("CountedLog.weigh: text is longer than 32 characters")
    );
    assert_eq!(run(unchecked, "adapter"), printed("1920000000"));

    assert_eq!(
        run(checked, "limited"),
        stopped("limited: s must satisfy Length(0, 10)")
    );
    assert_eq!(run(unchecked, "limited"), printed("2000000000"));

    assert_eq!(
        run(checked, "constraint"),
        stopped("a whole number doesn't fit in 32 bits")
    );
    assert_eq!(run(unchecked, "constraint"), printed("40"));

    assert_eq!(run(checked, "print"), printed(&"x".repeat(40)));
    assert_eq!(run(unchecked, "print"), printed(&"x".repeat(40)));

    for program in &programs {
        fs::remove_dir_all(program.parent().unwrap()).ok();
    }
}

/// A string or `Bytes` longer than a result's size stops a checked build
/// naming what gave it back and how to give the result a `Length` that fits
/// it, or the result's own `Length` when it has one, and is cut to that size
/// when checks are off. Functions, early returns, services and adapters say
/// the same.
#[test]
fn names_what_gives_back_a_value_longer_than_its_result() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/long_results");
    let mut programs = Vec::new();

    for target in ["test", "unchecked"] {
        let output = generate(&source, target, "long_results");
        let built = compile(&output, &["croft_runtime.c", "program.c", "-o", target]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );

        programs.push(output.join(target));
    }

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

    let (checked, unchecked) = (&programs[0], &programs[1]);
    let printed = |text: &str| (Some(0), text.to_string(), String::new());
    let stopped = |message: &str| (Some(1), String::new(), message.to_string());
    let cut = "X".repeat(32);

    let longer = |owner: &str| {
        format!(
            "{owner}: the result is longer than 32 characters: give the result a Length, \
             such as `: String where Length(0, 100)`"
        )
    };

    assert_eq!(run(checked, "fits"), printed(&"X".repeat(20)));
    assert_eq!(run(unchecked, "fits"), printed(&"X".repeat(20)));

    for (case, owner) in [
        ("function", "shout"),
        ("early", "early"),
        ("service", "Notes.say"),
        ("adapter", "PlainEcho.echo"),
    ] {
        assert_eq!(run(checked, case), stopped(&longer(owner)), "{case}");
        assert_eq!(run(unchecked, case), printed(&cut), "{case}");
    }

    assert_eq!(
        run(checked, "bytes"),
        stopped(
            "raw: the result is longer than 64 bytes: give the result a Length, \
             such as `: Bytes where Length(0, 100)`"
        )
    );
    assert_eq!(run(unchecked, "bytes"), printed("64"));

    // A literal suggests room for all of it, though it's longer than any
    // `Length` in the program.
    assert_eq!(
        run(checked, "literal"),
        stopped(
            "greeting: the result is longer than 32 characters: give the result a Length, \
             such as `: String where Length(0, 108)`"
        )
    );
    assert_eq!(
        run(unchecked, "literal"),
        printed("Good evening, and welcome aboard")
    );

    assert_eq!(
        run(checked, "capped"),
        stopped("capped: the result must satisfy Length(0, 36)")
    );
    assert_eq!(run(unchecked, "capped"), printed(&"X".repeat(36)));

    for program in &programs {
        fs::remove_dir_all(program.parent().unwrap()).ok();
    }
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
    let mut programs = Vec::new();

    for target in ["test", "unchecked"] {
        let output = generate(&source, target, "constraint_views");
        let built = compile(&output, &["croft_runtime.c", "program.c", "-o", target]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );

        programs.push(output.join(target));
    }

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
    let quiet = format!("{loud}a");

    let cases = [
        ("shout", printed(&loud), printed(&loud)),
        (
            "long_shout",
            stopped("shout: note must satisfy Length(0, 100)"),
            printed(&"A".repeat(100)),
        ),
        (
            "quiet_shout",
            stopped("shout: note must satisfy Shouting"),
            printed(&quiet),
        ),
        ("memo", printed(&loud), printed(&loud)),
        (
            "quiet_memo",
            stopped("Memo: text must satisfy Shouting"),
            printed(&quiet),
        ),
        ("let", printed(&loud), printed(&loud)),
        ("result", printed(&loud), printed(&loud)),
        (
            "quiet_result",
            stopped("echo: the result must satisfy Shouting"),
            printed(&quiet),
        ),
        (
            "brief",
            stopped("Brief: text must satisfy Length(0, 10)"),
            printed(&loud),
        ),
        ("begins", printed(&loud), printed(&loud)),
        ("bytes", printed("84"), printed("84")),
        (
            "odd_bytes",
            stopped("Start.run: let data must satisfy Even"),
            printed("85"),
        ),
    ];

    for (case, checked, unchecked) in cases {
        assert_eq!(run(&programs[0], case), checked, "{case} with checks on");
        assert_eq!(run(&programs[1], case), unchecked, "{case} with checks off");
    }

    for program in &programs {
        fs::remove_dir_all(program.parent().unwrap()).ok();
    }
}

/// Float sums, products, quotients, comparisons and the number functions.
#[test]
fn works_out_floats() {
    run_program("floats");
}

/// The square root of a number below zero, only known while running, stops
/// the program when its checks are on. With them off, C's `sqrt` runs as it
/// is and the program carries on.
#[test]
fn stops_at_the_square_root_of_a_number_below_zero() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/floats");

    for (target, code, message) in [
        ("test", Some(1), "sqrt's number is below zero"),
        ("unchecked", Some(0), ""),
    ] {
        let output = generate(&source, target, &format!("floats_below_{target}"));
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

        assert_eq!(ran.status.code(), code, "{target}");
        assert_eq!(
            String::from_utf8_lossy(&ran.stderr).trim(),
            message,
            "{target}"
        );
        fs::remove_dir_all(output).ok();
    }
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

    let source = "context Probe\n\
                  \n\
                  fn exact(): Float = 16777218 + 0x1000000 - 16777216\n\
                  \n\
                  fn far(x: Float): Float = x * -16777217\n\
                  \n\
                  service Start {\n  fn run(): Unit = {\n    let near = far(exact())\n  }\n}\n";

    let manifest = "[package]\nname = \"float_digits\"\n\n\
                    [target.desktop]\nmain = \"Start.run\"\n\n\
                    [target.zx]\nmain = \"Start.run\"\ncc = \"zcc +zx -compiler=sdcc\"\n";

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

    let source = "context Probe\n\
                  \n\
                  fn far(x: Float): Float = x * -1.6777217e7 + 1e9\n\
                  \n\
                  service Start {\n  fn run(): Unit = {\n    let near = far(2.5)\n  }\n}\n";

    let manifest = "[package]\nname = \"float_exponent\"\n\n\
                    [target.zx]\nmain = \"Start.run\"\ncc = \"zcc +zx -compiler=sdcc\"\n";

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
    ("let", "Start.run: let span must satisfy Narrow"),
    ("let_call", "Start.run: let span must satisfy Narrow"),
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
        .find(|line| line.trim_start().starts_with("Moves_step(&"))
        .expect("a call to `step`");

    let arguments: Vec<&str> = (step.trim().trim_end_matches(");"))
        .trim_start_matches("Moves_step(")
        .split(", ")
        .collect();

    assert_eq!(arguments.first(), arguments.last(), "{step}");

    let body = (program.split("void Moves_step(").nth(1))
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("the body of `step`");

    assert!(!body.contains("Moves_State t"), "{body}");

    let unchecked_output = generate(&source, "unchecked", "records_in_place");

    for folder in [&output, &unchecked_output] {
        let built = compile(folder, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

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
    assert_eq!(run(&unchecked_output, ""), (Some(0), String::new()));

    for (case, message) in RECORDS_IN_PLACE {
        assert_eq!(run(&output, case), (Some(1), message.to_string()), "{case}");

        assert_eq!(
            run(&unchecked_output, case),
            (Some(0), String::new()),
            "{case}"
        );
    }

    fs::remove_dir_all(output).ok();
    fs::remove_dir_all(unchecked_output).ok();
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
/// or its field's room stops a checked build with the message copying it
/// there gives, and an unchecked one keeps what fits, letters added one at
/// a time too.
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
        stopped("text is longer than 32 characters")
    );

    assert_eq!(
        run("grow", "short"),
        stopped("Grow.run: let short must satisfy Length(0, 10)")
    );

    assert_eq!(
        run("grow", "field"),
        stopped("Note: text is longer than 12 characters")
    );

    assert_eq!(run("grow", "bytes"), stopped("bytes hold at most 64"));

    assert_eq!(
        run("grow", "marks"),
        stopped("Note: marks holds at most 6 bytes")
    );

    assert_eq!(
        run("grow", "letters"),
        stopped("Grow.run: let short must satisfy Length(0, 10)")
    );

    let kept = |text: &str| (Some(0), text.to_string(), String::new());

    assert_eq!(
        run("grow_unchecked", "plain"),
        kept("1,2,3,4,5,6,7,8,9,10,11,12,13,14")
    );

    // Kept in the 10 characters its `Length` gives it, like the field below.
    assert_eq!(run("grow_unchecked", "short"), kept("1,2,3,4,5,"));

    assert_eq!(run("grow_unchecked", "field"), kept("1.2.3.4.5.6."));
    assert_eq!(run("grow_unchecked", "bytes"), kept("64"));
    assert_eq!(run("grow_unchecked", "marks"), kept("6"));
    assert_eq!(run("grow_unchecked", "letters"), kept("aaaaaaaaaa"));
}

/// `set text = text + ...` joins nothing into a new string or `Bytes` to
/// copy back, in a service or a command, and a string nothing sets
/// afterwards is split into parts that borrow from it.
#[test]
fn copies_no_string_to_add_to_it() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/string_appends");
    let output = generate(&source, "test", "string_appends_c");
    let program = fs::read_to_string(output.join("program.c")).expect("program.c");

    let check = function_body(&program, "void Appending_Check_run(");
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

    let write = function_body(&program, "void Appending_Note_Write(");
    assert!(!write.contains("croft_string_join("), "{write}");
    assert!(!write.contains("croft_text"), "{write}");

    let mark = function_body(&program, "void Appending_Note_Mark(");
    assert!(!mark.contains("croft_bytes_join("), "{mark}");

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
        "context Sums\n\n\
         error WrongAnswer\n\n\
         {constants}\n\
         fn sum(x: Int where Range(0, 9)): Int = {sum} + SQUARE_0\n\n\
         fn check(ok: Bool): Result<Unit, WrongAnswer> = {{\n  \
           if ok {{\n    Ok(Unit)\n  }}\n  \
           Err(WrongAnswer)\n\
         }}\n\n\
         service Check {{\n  \
           fn run(): Result<Unit, WrongAnswer> = check(sum(9) == 18064)\n\
         }}\n"
    );

    fs::write(folder.join("sums.croft"), source).unwrap();
    fs::write(
        folder.join("croft.toml"),
        "[package]\nname = \"long_sums\"\n\n[target.test]\nmain = \"Check.run\"\n",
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
/// string, record and enum keys, and a map read back from `Storage`, whose
/// index isn't saved but filled again from the entries read.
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

    let check = function_body(&program, "void Hashed_Check_colliding(");
    assert!(check.contains("CROFT_SLOT("), "{check}");

    let read = function_body(
        &program,
        "croft_read_map_int_int(croft_bytes_view in, croft_length *at, croft_map_int_int *value)\n{",
    );
    assert!(read.contains("croft_index_map_int_int(value);"), "{read}");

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

/// One key more than a large map's `Length` allows stops a checked build
/// with the `let`'s rule. Unchecked, the map keeps the 64 keys it has room
/// for, and still finds them.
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
            "Overfill.run: let marks must satisfy Length(0, 64)".to_string()
        )
    );

    assert_eq!(
        run("full_unchecked"),
        (Some(0), "64 yes no".to_string(), String::new())
    );
}

/// Removing a key from a map keeps the other keys in the order they were
/// added, from the start, the middle and the end, in a small map and in a
/// large one with a hash index, which still finds every key it holds. A map
/// saved and read back keeps that order too.
#[test]
fn keeps_the_order_of_a_map_after_a_remove() {
    run_program("map_order");
}

/// A literal longer than a string or `Bytes` with no `Length` holds keeps
/// its own size in a `let` that nothing sets, in a loop and inside `Some`,
/// so it's never cut short, checked or not, and so does a private
/// function's parameter it's passed to.
#[test]
fn keeps_long_literals_whole() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/long_literals");
    let mut programs = Vec::new();

    for target in ["test", "unchecked"] {
        let output = generate(&source, target, "long_literals");
        let built = compile(&output, &["croft_runtime.c", "program.c", "-o", target]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );

        programs.push(output.join(target));
    }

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

    let (checked, unchecked) = (&programs[0], &programs[1]);
    let printed = |text: &str| (Some(0), text.to_string(), String::new());
    let line = "Good evening, and welcome aboard the late ferry to the islands.";

    for (case, expected) in [
        ("let", format!("{line}\n63")),
        ("loop", "63\n63".to_string()),
        ("some", line.to_string()),
        ("bytes", "70".to_string()),
        ("argument", line.to_string()),
    ] {
        assert_eq!(run(checked, case), printed(&expected), "{case}");
        assert_eq!(run(unchecked, case), printed(&expected), "{case}");
    }

    for program in &programs {
        fs::remove_dir_all(program.parent().unwrap()).ok();
    }
}

/// A `let` that `set` changes, a private function's result and parameter,
/// a context function that isn't exported, text joined from literals, a
/// list of literals and a `match` giving literals are kept in their inferred size, so none is cut to the 8 characters a
/// string with no `Length` holds, checked or not. A string set from itself
/// in a loop has no end the compiler can see, so it keeps the target's 8
/// and stops a checked build past them.
#[test]
fn keeps_values_in_their_inferred_size() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/inferred_sizes");
    let checked_output = generate(&source, "test", "inferred_sizes");
    let unchecked_output = generate(&source, "unchecked", "inferred_sizes_unchecked");

    for output in [&checked_output, &unchecked_output] {
        let built = compile(output, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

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
    assert_eq!(run(&unchecked_output, &["a"]), fits);

    let stopped = run(&checked_output, &["a", "b"]);
    assert_eq!(stopped.0, Some(1));
    assert_eq!(stopped.2, "text is longer than 8 characters\n");

    let cut = run(&unchecked_output, &["a", "b"]);
    assert_eq!(cut.0, Some(0));
    assert!(
        cut.1
            .ends_with("Welcome to Leith, where the late ferry ties up for the night.\nabababab\n"),
        "{}",
        cut.1
    );

    fs::remove_dir_all(checked_output).ok();
    fs::remove_dir_all(unchecked_output).ok();
}

/// A `let` that nothing sets is kept in its written `Length` when its value
/// can be longer: a checked build stops on a longer value with the `let`'s
/// own message, and an unchecked one cuts it short to the `Length`.
#[test]
fn keeps_a_let_in_its_written_length() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/written_lengths");
    let checked_output = generate(&source, "test", "written_lengths");
    let unchecked_output = generate(&source, "unchecked", "written_lengths_unchecked");

    for output in [&checked_output, &unchecked_output] {
        let built = compile(output, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }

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
    assert_eq!(run(&unchecked_output, "abc"), fits);

    let stopped = run(&checked_output, "abcdefghijkl");
    assert_eq!(stopped.0, Some(1));
    assert_eq!(
        stopped.2,
        "Start.run: let more must satisfy Length(0, 10)\n"
    );

    let cut = (Some(0), "abcdefghij\n10\n".to_string(), String::new());
    assert_eq!(run(&unchecked_output, "abcdefghijkl"), cut);

    fs::remove_dir_all(checked_output).ok();
    fs::remove_dir_all(unchecked_output).ok();
}

/// Constants with constraints: a `Length` sizes a string or list constant,
/// so text longer than a string holds is kept whole.
#[test]
fn keeps_constants_in_their_lengths() {
    run_program("constant_constraints");
}

/// A constant whose value `croft check` can't work out is checked against
/// its constraints when the program starts, with the constraint's message.
/// Unchecked, a string too long for its `Length` is cut short.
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
            "",
        ),
        (
            "code",
            "Length(0, 8) = ",
            "Length(0, 6) = ",
            "CODE must satisfy Length(0, 6)",
            "Constants.WrongAnswer",
        ),
    ];

    for (name, from, to, checked, unchecked) in cases {
        let folder = std::env::temp_dir().join(format!(
            "croft_constant_constraints_{name}_{}",
            std::process::id()
        ));

        fs::create_dir_all(&folder).unwrap();
        fs::copy(program.join("croft.toml"), folder.join("croft.toml")).unwrap();
        fs::write(folder.join("constants.croft"), source.replace(from, to)).unwrap();

        for (target, message) in [("test", checked), ("unchecked", unchecked)] {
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

            let code = if message.is_empty() { 0 } else { 1 };

            assert_eq!(
                (
                    ran.status.code(),
                    String::from_utf8_lossy(&ran.stderr).trim()
                ),
                (Some(code), message),
                "{name} on {target}"
            );

            fs::remove_dir_all(output).ok();
        }

        fs::remove_dir_all(folder).ok();
    }
}

/// An identity made from a number worked out while the program runs, in its
/// own context, is checked against its `Range` then, and another context
/// reads its number with `.value`.
#[test]
fn makes_identities_from_numbers() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/identity_numbers");
    let output = generate(&source, "test", "identity_numbers");
    let built = compile(&output, &["croft_runtime.c", "program.c", "-o", "program"]);

    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    let cases = [
        (vec!["a"], Some(0), "Invoice for cargo 300\n", ""),
        (vec!["a", "b", "c"], Some(0), "Invoice for cargo 900\n", ""),
        (
            vec!["a", "b", "c", "d"],
            Some(1),
            "",
            "TrackingId: value must satisfy Range(1, 999)\n",
        ),
    ];

    for (arguments, code, printed, message) in cases {
        let ran = run_in(&output, &arguments);

        assert_eq!(
            (
                ran.status.code(),
                String::from_utf8_lossy(&ran.stdout).as_ref(),
                String::from_utf8_lossy(&ran.stderr).as_ref(),
            ),
            (code, printed, message),
            "{arguments:?}"
        );
    }

    fs::remove_dir_all(output).ok();
}

/// `to_float`, `round` and `floor`, with halves and numbers below zero.
#[test]
fn turns_whole_numbers_into_floats_and_back() {
    run_program("float_conversions");
}

/// `round` and `floor` give a whole number only when it fits in 32 bits.
/// With checks on, one that doesn't, an infinity, or a Float that isn't a
/// number stops the program. With them off it gives the nearest end of
/// `Int`, or 0 for one that isn't a number, since C leaves converting it
/// undefined. Neither needs the C maths library to link.
#[test]
fn rounds_floats_to_whole_numbers_in_32_bits() {
    if !has_c_compiler() {
        return;
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/float_conversions");
    let checked = generate(&source, "edges", "float_conversions_edges");
    let unchecked = generate(&source, "edges_unchecked", "float_conversions_unchecked");

    for folder in [&checked, &unchecked] {
        let built = compile(folder, &["croft_runtime.c", "program.c", "-o", "program"]);

        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );

        let program = fs::read_to_string(folder.join("program.c")).expect("the program");
        assert!(!program.contains("math.h"), "{program}");
    }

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

    // What each gives with checks on, and with them off.
    let cases = [
        ("round 5 2", gives("2"), "2"),
        ("round 7 2", gives("4"), "4"),
        ("round -3 2", gives("-2"), "-2"),
        ("round -5 2", gives("-2"), "-2"),
        ("floor -5 2", gives("-3"), "-3"),
        ("floor 5 2", gives("2"), "2"),
        ("round 2147483647 1", gives("2147483647"), "2147483647"),
        ("floor -2147483648 1", gives("-2147483648"), "-2147483648"),
        ("round_times 65536 32768", too_big.clone(), "2147483647"),
        ("floor_times -65536 32769", too_big.clone(), "-2147483648"),
        ("round 1 0", too_big.clone(), "2147483647"),
        ("floor -1 0", too_big.clone(), "-2147483648"),
        ("round 0 0", too_big.clone(), "0"),
    ];

    for (arguments, expected, without_checks) in cases {
        assert_eq!(run(&checked, arguments), expected, "{arguments}");
        assert_eq!(
            run(&unchecked, arguments),
            gives(without_checks),
            "{arguments} without checks"
        );
    }

    fs::remove_dir_all(checked).ok();
    fs::remove_dir_all(unchecked).ok();
}

/// On a target whose lengths have 32 bits, values over 64 KiB are kept in
/// static storage: three lists of a million numbers in one operation fit
/// the default 1 MiB stack, `croft size` names each, and operations and
/// functions called many times, in loops, start each call from their own
/// values, with checks on and off.
#[test]
fn keeps_values_over_64_kib_in_static_storage() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/static_values");
    let program = support::check_program(&source);

    for target in ["test", "unchecked"] {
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
            .filter(|value| value.function == "Kept_Check_sums")
            .map(|value| value.holds.as_str())
            .collect();

        assert_eq!(sums.len(), 3, "{:?}", report.static_values);
        assert!(sums.iter().all(|holds| holds.contains(" at ")), "{sums:?}");
        assert!(sums[0].starts_with("`a` at ") && sums[0].ends_with("main.croft:30"));

        run_target_with_indexes_checked("static_values", target);
    }
}

/// A value over 64 KiB stays on the stack where a call of its function can
/// start while another is going: in a step that a chain lists twice, and in
/// an operation of a program that spawns tasks. A function that never runs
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

    assert!(body("Again_tripled_sum").contains("    static croft_list_int t;"));

    for name in ["Again_doubling", "Again_Checks_count", "Again_Checks_run"] {
        let function = body(name);

        assert!(function.contains("    croft_list_int t"), "{function}");
        assert!(!function.contains("    static "), "{function}");
    }

    fs::remove_dir_all(output).ok();
    run_target_with_indexes_checked("static_values_reentry", "test");
}

/// An event over 64 KiB, on a target whose lengths have 32 bits: the copy
/// a command fills in and the copy being handed to policies are kept in
/// static storage, and each event reaches its policy whole.
#[test]
fn keeps_a_large_event_in_static_storage() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/static_events");
    let output = generate(&source, "test", "static_events_c");
    let c = fs::read_to_string(output.join("program.c")).unwrap();

    assert_eq!(c.matches("    static croft_event event;").count(), 2, "{c}");
    fs::remove_dir_all(output).ok();

    let program = support::check_program(&source);
    let report = croft_codegen::size_report(&program, "test").unwrap();
    let holds: Vec<&str> = (report.static_values.iter())
        .map(|value| value.holds.as_str())
        .collect();

    assert!(holds.contains(&"the event it raises"), "{holds:?}");
    assert!(
        holds.contains(&"the event being handed to policies"),
        "{holds:?}"
    );

    run_target_with_indexes_checked("static_events", "test");
}
