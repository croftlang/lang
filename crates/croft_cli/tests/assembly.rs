//! The assembly an adapter names in its decorator, `@adapter(port,
//! assembly: [...])`: `croft compile` copies it beside the C with the
//! headers and include files beside it, and writes `croft_uses.inc`, which
//! names each native the program calls in the syntax of the assembler the
//! target's `cc` runs. `croft run` and `croft size` hand the assembly to
//! the target's `cc` with the C. Runs where the system's `cc` assembles
//! x86-64 or arm64 assembly.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The port module: `seven` adds seven to a number, and `silence` is never
/// called.
const GAME: &str = "\
module game

import { print } from std.console

@export
@port
fn seven(n: Int): Int

@export
@port
fn silence()

@io
fn run() {
  let given = seven(5)

  print(\"{given}\")
}
";

/// The adapters, whose natives are written in assembly alone.
const SOUND: &str = "\
module sound

@adapter(game.seven, assembly: \"../asm/seven.S\")
fn seven(n: Int): Int { native add_seven(n) }

@adapter(game.silence, assembly: \"../asm/seven.S\")
fn silence() { native silence() }
";

/// The header that declares the natives, beside the assembly.
const SEVEN_H: &str = "long add_seven(long n);\nvoid silence(void);\n";

/// `add_seven` for x86-64 and arm64, in gas's syntax with C's preprocessor
/// in front, as a `.S` file has it. Each routine is left out unless
/// `croft_uses.inc` says the program calls it, and `silence` jumps to a
/// routine nothing defines, so the program only links when it's left out.
const SEVEN_S: &str = "\
#if defined(__APPLE__)
#define NAME(name) _##name
#else
#define NAME(name) name
#endif

    .include \"croft_uses.inc\"
    .include \"shared.inc\"
    .text

.ifdef CROFT_USES_add_seven
    .globl NAME(add_seven)
NAME(add_seven):
#if defined(__x86_64__)
    leaq SEVEN(%rdi), %rax
    ret
#elif defined(__aarch64__)
    add x0, x0, #SEVEN
    ret
#endif
.endif

.ifdef CROFT_USES_silence
    .globl NAME(silence)
NAME(silence):
#if defined(__x86_64__)
    jmp NAME(missing_routine)
#elif defined(__aarch64__)
    b NAME(missing_routine)
#endif
.endif

#if defined(__linux__)
    .section .note.GNU-stack,\"\",%progbits
#endif
";

/// An include file beside the assembly, which `seven.S` includes.
const SHARED_INC: &str = ".set SEVEN, 7\n";

/// The croft.toml: `desktop` builds with the system's `cc`, as does
/// `measured`, which names it so `croft size` builds the code, and each other
/// target names a compiler whose assembler Croft writes `croft_uses.inc`
/// for. `croft compile` never runs those compilers, so they needn't be
/// installed.
const MANIFEST: &str = "\
[package]
name = \"beeper\"

[target.desktop]
main = \"game.run\"

[target.desktop.adapters]
game.\"*\" = \"sound.*\"

[target.measured]
main = \"game.run\"
cc = \"cc\"

[target.measured.adapters]
game.\"*\" = \"sound.*\"

[target.c64]
main = \"game.run\"
cc = \"cl65 -t c64\"
pointer_size = 2
alignment = 1
struct_alignment = 1

[target.c64.adapters]
game.\"*\" = \"sound.*\"

[target.zx]
main = \"game.run\"
cc = \"zcc +zx -compiler=sdcc\"

[target.zx.adapters]
game.\"*\" = \"sound.*\"

[target.atari_st]
main = \"game.run\"
cc = \"m68k-atari-mint-gcc\"

[target.atari_st.adapters]
game.\"*\" = \"sound.*\"

[target.unknown]
main = \"game.run\"
cc = \"tcc\"
pointer_size = 8
alignment = 8
struct_alignment = 1

[target.unknown.adapters]
game.\"*\" = \"sound.*\"
";

/// A fresh project folder holding the program, its assembly and `files`,
/// each a path inside it and its text.
fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("croft_cli_assembly_{name}_{}", std::process::id()));
    fs::remove_dir_all(&root).ok();

    let program = [
        ("croft.toml", MANIFEST),
        ("src/game.croft", GAME),
        ("src/sound.croft", SOUND),
        ("asm/seven.S", SEVEN_S),
        ("asm/seven.h", SEVEN_H),
        ("asm/shared.inc", SHARED_INC),
    ];

    for (file, text) in program.iter().chain(files) {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    root
}

/// Runs `croft` with `arguments` on `folder`, with `CC` unset and no
/// pkg-config.
fn croft(command: &str, folder: &Path, target: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_croft"))
        .arg(command)
        .arg(folder)
        .args(["--target", target])
        .env_remove("CC")
        .env("PKG_CONFIG", folder.join("no-pkg-config"))
        .output()
        .expect("croft runs")
}

/// What a command wrote to standard output and standard error.
fn printed(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// Whether the system's `cc` builds for a machine `SEVEN_S` is written for.
fn assembles_here() -> bool {
    let machine = std::env::consts::ARCH;
    let builds = Command::new("cc")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success());

    builds && (machine == "x86_64" || machine == "aarch64")
}

/// The file names in `target/croft/<target>` that Croft copied there, or
/// wrote for the assembly, leaving out its C.
fn copied_files(folder: &Path, target: &str) -> Vec<String> {
    let mut files: Vec<String> = fs::read_dir(folder.join("target/croft").join(target))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|file| {
            [".S", ".h", ".inc", ".s", ".asm"]
                .iter()
                .any(|e| file.ends_with(e))
        })
        .filter(|file| !["croft.h", "program.h"].contains(&file.as_str()))
        .collect();

    files.sort();
    files
}

/// `croft run` hands the assembly to the system's `cc` with the C, and the
/// program calls its native in it. The routine the program never calls is
/// left out through `croft_uses.inc`, or the program wouldn't link.
/// `croft size` builds it the same way.
#[test]
fn runs_a_native_written_in_assembly() {
    if !assembles_here() {
        eprintln!("skipping: no cc for x86-64 or arm64");
        return;
    }

    let root = project("runs", &[]);

    let ran = croft("run", &root, "desktop");
    let (out, errors) = printed(&ran);

    assert!(ran.status.success(), "{errors}");
    assert_eq!(out, "12\n");

    let sized = croft("size", &root, "measured");
    let (out, errors) = printed(&sized);

    assert!(sized.status.success(), "{errors}");
    assert!(!out.contains("not built"), "{out}");

    fs::remove_dir_all(root).ok();
}

/// `croft compile` copies the assembly with the header and include file
/// beside it, and writes `croft_uses.inc` in the syntax of the assembler
/// each target's `cc` runs, naming only the native the program calls. A
/// `cc` Croft doesn't know gets no uses file.
#[test]
fn writes_the_uses_file_for_each_assembler() {
    let root = project("uses", &[]);

    let what = "The natives the program calls, so assembly can leave out the rest with `.ifdef`.";

    let cases = [
        (
            "desktop",
            Some(format!("/* {what} */\n.set CROFT_USES_add_seven, 1\n")),
        ),
        (
            "atari_st",
            Some(format!("/* {what} */\n.set CROFT_USES_add_seven, 1\n")),
        ),
        ("c64", Some(format!("; {what}\nCROFT_USES_add_seven = 1\n"))),
        (
            "zx",
            Some(format!("; {what}\nDEFC CROFT_USES_add_seven = 1\n")),
        ),
        ("unknown", None),
    ];

    for (target, uses) in cases {
        let compiled = croft("compile", &root, target);
        let (_, errors) = printed(&compiled);

        assert!(compiled.status.success(), "{target}: {errors}");

        let folder = root.join("target/croft").join(target);
        let written = fs::read_to_string(folder.join("croft_uses.inc")).ok();

        assert_eq!(written, uses, "{target}");

        let mut expected = vec!["seven.S", "seven.h", "shared.inc"];

        if uses.is_some() {
            expected.insert(0, "croft_uses.inc");
        }

        assert_eq!(copied_files(&root, target), expected, "{target}");
    }

    fs::remove_dir_all(root).ok();
}

/// A uses file from a build whose target had assembly is taken away when
/// the target no longer builds any, so it can't name natives the program
/// stopped calling.
#[test]
fn removes_a_uses_file_left_from_an_earlier_build() {
    let root = project("stale", &[]);

    let compiled = croft("compile", &root, "c64");
    assert!(compiled.status.success(), "{}", printed(&compiled).1);

    let uses = root.join("target/croft/c64/croft_uses.inc");
    assert!(uses.exists());

    let plain = SOUND
        .replace(
            ", assembly: \"../asm/seven.S\")\nfn seven(n: Int): Int { native add_seven(n) }",
            ")\nfn seven(n: Int): Int { n + 7 }",
        )
        .replace(
            ", assembly: \"../asm/seven.S\")\nfn silence() { native silence() }",
            ")\nfn silence() { }",
        );

    fs::write(root.join("src/sound.croft"), plain).unwrap();

    let compiled = croft("compile", &root, "c64");
    assert!(compiled.status.success(), "{}", printed(&compiled).1);
    assert!(!uses.exists());

    fs::remove_dir_all(root).ok();
}

/// An assembly file can't build to the object file of a C file the target
/// builds, nor take the name of the uses file.
#[test]
fn reports_files_that_would_build_to_one_object() {
    let both = SOUND.replace(
        "@adapter(game.seven, assembly: \"../asm/seven.S\")",
        "@adapter(game.seven, native: \"../c/seven.c\", assembly: \"../asm/seven.S\")",
    );

    let root = project(
        "clash",
        &[
            ("src/sound.croft", &both),
            ("c/seven.c", "long add_seven(long n) { return n + 7; }\n"),
        ],
    );

    let compiled = croft("compile", &root, "c64");
    let (_, errors) = printed(&compiled);

    assert!(!compiled.status.success());
    assert!(
        errors.contains("c/seven.c` and `")
            && errors.contains(
                "asm/seven.S` would both build to `seven.o` in `target/croft/c64`: rename one"
            ),
        "{errors}"
    );

    fs::remove_dir_all(root).ok();

    let root = project("uses_name", &[("asm/croft_uses.inc", "; mine\n")]);

    let compiled = croft("compile", &root, "c64");
    let (_, errors) = printed(&compiled);

    assert!(!compiled.status.success());
    assert!(
        errors.contains("asm/croft_uses.inc` would replace Croft's own `croft_uses.inc` in `target/croft/c64`: rename it"),
        "{errors}"
    );

    fs::remove_dir_all(root).ok();
}
