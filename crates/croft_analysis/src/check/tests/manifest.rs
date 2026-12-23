//! Checking `croft.toml`: what each target runs, its adapters and its storage.

use croft_syntax::SourceId;

use crate::manifest::{
    builds_for_host, builds_for_wasi, LayoutSource, Manifest, Optimise, Processes, ServerSettings,
    TargetConfig,
};

/// A game module with two ports and three functions, and a module of
/// adapters for each port.
const GAME: &str = "module game\n\
    @export\n@port\nfn clear(): Unit\n@export\n@port\nfn tick(): Unit\n\n\
    @io\nfn run(): Unit { clear() }\n\
    @io\nfn turn(count: Int): Unit { Unit }\n@io\nfn reset(): Unit { Unit }\n\
    module test_screen\n\n@adapter(game.clear)\nfn clear(): Unit { Unit }\n\
    module test_clock\n\n@adapter(game.tick)\nfn tick(): Unit { Unit }\n";

/// Checks the game's modules with a `croft.toml`, giving each error with
/// its line in the file.
fn check_with(toml: &str) -> Vec<String> {
    check_source(GAME, toml)
}

/// `[package]`, then `extra` from line 4 on.
fn toml(extra: &str) -> String {
    format!("[package]\nname = \"game\"\n\n{extra}")
}

#[test]
fn accepts_a_target_that_fills_every_port() {
    let file = toml(
        "[target.test]\nmain = \"game.run\"\n\n[target.test.adapters]\ngame.clear = \"test_screen.clear\"\n",
    );
    assert_eq!(check_with(&file), Vec::<String>::new());
}

#[test]
fn reports_a_port_without_an_adapter() {
    let file = toml("[target.test]\nmain = \"game.run\"\n");

    assert_eq!(
        check_with(&file),
        vec!["4: target `test` doesn't say what fills port `game.clear`: add a line such as `game.clear = \"test_screen.clear\"` under `[target.test.adapters]`"]
    );
}

#[test]
fn an_adapter_for_another_port_doesnt_fill_it() {
    let file = toml(
        "[target.test]\nmain = \"game.run\"\n\n[target.test.adapters]\ngame.clear = \"test_clock.tick\"\n",
    );

    assert_eq!(
        check_with(&file),
        vec!["8: target `test` fills `game.clear` with `test_clock.tick`, but that adapter fills `game.tick`"]
    );
}

#[test]
fn checks_what_each_target_runs() {
    let adapters = "\n[target.test.adapters]\ngame.clear = \"test_screen.clear\"\n";
    let file = toml(&format!("[target.test]\nmain = \"game.turn\"\n{adapters}"));

    assert_eq!(
        check_with(&file),
        vec!["5: the main function `game.turn` must take no parameters"]
    );

    let file = toml(&format!("[target.test]\nmain = \"start\"\n{adapters}"));

    assert_eq!(
        check_with(&file),
        vec!["5: can't find a function named `start`"]
    );
}

#[test]
fn main_names_any_function() {
    let adapters = "\n[target.test.adapters]\ngame.clear = \"test_screen.clear\"\n";

    let file = toml(&format!("[target.test]\nmain = \"game\"\n{adapters}"));
    assert_eq!(
        check_with(&file),
        vec!["5: can't find a function named `game`"]
    );

    // `main` is where the program starts, not a caller, so it may name a
    // function its module doesn't export.
    let file = toml(&format!("[target.test]\nmain = \"game.reset\"\n{adapters}"));
    assert_eq!(check_with(&file), Vec::<String>::new());
}

#[test]
fn reports_unknown_keys_in_the_file() {
    let error = Manifest::parse(
        "[package]\nname = \"game\"\nmain = \"game.run\"\n",
        SourceId(1),
    )
    .unwrap_err();
    assert_eq!(error.span.line, 3);

    assert!(
        error.message.contains("unknown field `main`"),
        "{}",
        error.message
    );
}

/// Checks `source`, split into modules, with the croft.toml `toml`, giving
/// each error with its line in the file.
pub(super) fn check_source(source: &str, toml: &str) -> Vec<String> {
    let manifest = Manifest::parse(toml, SourceId(99)).unwrap_or_else(|e| panic!("{}", e.message));
    let files = super::parse_modules(source, 0);

    match crate::check(files, Some(manifest)) {
        Ok(_) => Vec::new(),
        Err(errors) => errors
            .into_iter()
            .map(|e| format!("{}: {}", e.span.line, e.message))
            .collect(),
    }
}

/// Checks `source` with a `croft.toml` whose test target runs `game.run`
/// and has `lines` in its adapters table, such as
/// `std.console.print = \"beeper.beep\"`.
pub(super) fn check_table(source: &str, lines: &str) -> Vec<String> {
    let table = match lines {
        "" => String::new(),
        _ => format!("\n[target.test.adapters]\n{lines}\n"),
    };

    let text = toml(&format!("[target.test]\nmain = \"game.run\"\n{table}"));

    check_source(source, &text)
}

#[test]
fn needs_no_adapter_for_the_standard_console() {
    let source = "module game\n\
        \nimport { print } from std.console\n@io\nfn run(): Unit { print(\"hi\") }\n";

    assert_eq!(check_table(source, ""), Vec::<String>::new());
}

#[test]
fn a_module_of_the_programs_own_replaces_the_standard_adapter() {
    let source = "module game\n\
        import { print } from std.console\n\n\
        @io\nfn run(): Unit { print(\"hi\") }\n\
        module beeper\n\n@adapter(std.console.print)\nfn beep(text: String): Unit { Unit }\n";

    assert_eq!(
        check_table(source, "std.console.print = \"beeper.beep\""),
        Vec::<String>::new()
    );
}

/// `checks` has been removed, whatever it's set to: a target that still
/// sets it is an error at the key, naming the target.
#[test]
fn reports_the_removed_checks_setting() {
    for value in ["false", "true", "\"off\""] {
        let text = format!(
            "[package]\nname = \"game\"\n\n[target.desktop]\n\n[target.spectrum_48k]\nmain = \"Main.run\"\n  checks = {value}\n"
        );
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!(
            error.message,
            "`checks` under `[target.spectrum_48k]` has been removed: Croft always checks its \
             constraints at run time where it can't at compile time, so delete this line"
        );
        assert_eq!((error.span.line, error.span.column), (8, 3));
    }
}

#[test]
fn a_target_allows_debug_unless_it_turns_it_off() {
    let text =
        "[package]\nname = \"game\"\n\n[target.desktop]\n\n[target.spectrum_48k]\ndebug = false\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();

    assert!(manifest.target("desktop").unwrap().debug);
    assert!(!manifest.target("spectrum_48k").unwrap().debug);
}

/// A failed check prints its whole message unless the target sets
/// `error_short_codes = true`.
#[test]
fn a_target_prints_whole_messages_unless_it_asks_for_short_codes() {
    let text = "[package]\nname = \"game\"\n\n[target.desktop]\n\n\
                [target.spectrum_48k]\nerror_short_codes = true\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();

    assert!(!manifest.target("desktop").unwrap().error_short_codes);
    assert!(manifest.target("spectrum_48k").unwrap().error_short_codes);
}

/// `strings_length` and `bytes_length` were removed: a value with no
/// `Length` takes its size from what it holds, so each is an error at the
/// key saying where a `Length` goes instead.
#[test]
fn the_old_length_settings_are_errors() {
    let cases = [
        (
            "strings_length = 64",
            "`strings_length` under `[target.desktop]` was removed from Croft: delete this line \
             and put a `Length` on each field or port that holds a `String`, such as `name: \
             String & Length(0, 64)`",
        ),
        (
            "bytes_length = 512",
            "`bytes_length` under `[target.desktop]` was removed from Croft: delete this line and \
             put a `Length` on each field or port that holds a `Bytes`, such as `name: Bytes & \
             Length(0, 512)`. For the bodies of the requests a server reads, set \
             `\"std.http.REQUEST_BODY_LENGTH\" = 512` under `[target.desktop.constants]`",
        ),
    ];

    for (setting, message) in cases {
        let text = format!("[package]\nname = \"game\"\n\n[target.desktop]\n{setting}\n");
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!(error.message, message);
        assert_eq!((error.span.line, error.span.column), (5, 1));
    }
}

/// Left out, `max_length` comes from the target's compiler: 65535 for
/// z88dk, SDCC, the 68000 and any compiler Croft doesn't know, and the
/// largest `Int` for the host's own compilers and the 32-bit and 64-bit
/// cross-compilers Croft knows.
#[test]
fn a_targets_max_length_comes_from_its_compiler() {
    let max_length = |cc: &str| {
        let text = format!("[package]\nname = \"game\"\n\n[target.t]\n{cc}");
        let manifest = Manifest::parse(&text, SourceId(1)).unwrap();

        manifest.target("t").unwrap().max_length
    };

    let short = [
        "cc = \"zcc +zx -compiler=sdcc\"\n",
        "cc = \"sdcc -mz80\"\n",
        "cc = \"docker run --rm -v .:/src z88dk/z88dk zcc +zx\"\n",
        "cc = \"m68k-atari-mint-gcc\"\n",
        "cc = \"clang --target=m68k-unknown-elf\"\n",
        "cc = \"cl65 -t c64\"\n",
    ];

    for cc in short {
        assert_eq!(max_length(cc), 65535, "{cc}");
    }

    let long = [
        "",
        "cc = \"cc\"\n",
        "cc = \"gcc-13 -O2\"\n",
        "cc = \"clang\"\n",
        "cc = \"x86_64-w64-mingw32-gcc\"\n",
        "cc = \"i686-linux-gnu-gcc\"\n",
        "cc = \"arm-none-eabi-gcc\"\n",
        "cc = \"clang --target=wasm32-wasi\"\n",
    ];

    for cc in long {
        assert_eq!(max_length(cc), 2147483647, "{cc}");
    }
}

/// A target may set `max_length` from 1 to the largest `Int`, whatever its
/// compiler, and every other number is an error at the number.
#[test]
fn a_target_sets_its_max_length() {
    let parse = |setting: &str| {
        let text = format!(
            "[package]\nname = \"game\"\n\n[target.zx]\ncc = \"zcc\"\nmax_length = {setting}\n"
        );

        Manifest::parse(&text, SourceId(1))
    };

    for (setting, most) in [
        ("1", 1),
        ("1000", 1000),
        ("100000", 100000),
        ("2147483647", 2147483647),
    ] {
        let manifest = parse(setting).unwrap();

        assert_eq!(manifest.target("zx").unwrap().max_length, most);
    }

    for wrong in ["0", "-1", "2147483648", "4294967296"] {
        let error = parse(wrong).unwrap_err();

        assert_eq!(
            error.message,
            format!(
                "`max_length` is {wrong}, but it's the most a string, `Bytes`, list, map or set holds, from 1 to 2147483647"
            )
        );
        assert_eq!((error.span.line, error.span.column), (6, 14));
    }
}

/// A target says how many tasks can run at once, 16 unless it sets
/// `tasks`, from 1 to 65535.
#[test]
fn a_target_says_how_many_tasks_run_at_once() {
    let text =
        "[package]\nname = \"game\"\n\n[target.desktop]\n\n[target.spectrum_48k]\ntasks = 4\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();

    assert_eq!(manifest.target("desktop").unwrap().tasks, 16);
    assert_eq!(manifest.target("spectrum_48k").unwrap().tasks, 4);

    for wrong in ["0", "65536", "-1"] {
        let text = format!("[package]\nname = \"game\"\n\n[target.desktop]\ntasks = {wrong}\n");
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!(
            error.message,
            format!("`tasks` is {wrong}, but a target runs from 1 to 65535 tasks at once")
        );
    }
}

/// A target's `server` table sets how long a server's client gets, in
/// seconds, how many bytes a response's body and characters a request's
/// path, its query and a header's value hold, and how many processes it
/// runs in, each with a default when it doesn't say.
#[test]
fn a_target_sets_its_servers_timeouts_lengths_and_processes() {
    let text = "[package]\nname = \"site\"\n\n[target.desktop]\n\n\
                [target.small]\n\n[target.small.server]\nidle_timeout = 5\nbody_length = 2048\npath_length = 64\nheader_length = 512\nprocesses = 4\n\n\
                [target.wide]\n\n[target.wide.server]\nprocesses = \"cores\"\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();

    assert_eq!(
        manifest.target("desktop").unwrap().server,
        ServerSettings {
            request: 30,
            idle: 60,
            send: 30,
            body_length: 16384,
            path_length: 1024,
            query_length: 1024,
            header_length: 256,
            processes: Processes::Count(1),
        }
    );
    assert_eq!(
        manifest.target("small").unwrap().server,
        ServerSettings {
            request: 30,
            idle: 5,
            send: 30,
            body_length: 2048,
            path_length: 64,
            query_length: 1024,
            header_length: 512,
            processes: Processes::Count(4),
        }
    );
    assert_eq!(
        manifest.target("wide").unwrap().server.processes,
        Processes::Cores
    );

    for wrong in ["0", "65536"] {
        let text = format!(
            "[package]\nname = \"site\"\n\n[target.desktop]\n\n[target.desktop.server]\nbody_length = {wrong}\n"
        );
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!(
            error.message,
            format!("`body_length` is {wrong}, but a response's body holds from 1 to 65535 bytes")
        );
    }

    for wrong in ["0", "1025", "\"many\""] {
        let text = format!(
            "[package]\nname = \"site\"\n\n[target.desktop]\n\n[target.desktop.server]\nprocesses = {wrong}\n"
        );
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!(
            error.message,
            format!(
                "`processes` is {wrong}, but a server runs in from 1 to 1024 processes, \
                 or in \"cores\" for one on each core"
            )
        );
    }
}

/// A target lays out memory as its C compiler does, for `croft size` and
/// hover sizes, and each of `pointer_size`, `alignment` and
/// `struct_alignment` it sets wins over the compiler's, one at a time.
#[test]
fn a_target_says_how_it_lays_out_memory() {
    let text = "[package]\nname = \"game\"\n\n[target.desktop]\n\n[target.atari_st]\npointer_size = 4\nalignment = 2\nstruct_alignment = 2\n\n[target.mixed]\ncc = \"m68k-atari-mint-gcc -O2\"\npointer_size = 8\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();
    let desktop = manifest.target("desktop").unwrap();
    let atari = manifest.target("atari_st").unwrap();
    let mixed = manifest.target("mixed").unwrap();

    assert_eq!(layout_of(desktop), host());
    assert_eq!(
        desktop.layout_source,
        LayoutSource {
            compiler: None,
            known: true,
            written: Vec::new(),
        }
    );
    assert_eq!(layout_of(atari), (4, 2, 2));
    assert_eq!(
        atari.layout_source.written,
        ["pointer_size", "alignment", "struct_alignment"]
    );
    assert_eq!(layout_of(mixed), (8, 2, 2));
    assert_eq!(
        mixed.layout_source,
        LayoutSource {
            compiler: Some("m68k-atari-mint-gcc".to_string()),
            known: true,
            written: vec!["pointer_size"],
        }
    );

    let wrong = [
        (
            "pointer_size = 3",
            "`pointer_size` is 3, but a pointer takes 2, 4 or 8 bytes",
        ),
        (
            "pointer_size = 1",
            "`pointer_size` is 1, but a pointer takes 2, 4 or 8 bytes",
        ),
        (
            "alignment = 0",
            "`alignment` is 0, but values are aligned to 1, 2, 4 or 8 bytes",
        ),
        (
            "struct_alignment = 16",
            "`struct_alignment` is 16, but structs are aligned to 1, 2, 4 or 8 bytes",
        ),
    ];

    for (setting, message) in wrong {
        let text = format!("[package]\nname = \"game\"\n\n[target.desktop]\n{setting}\n");
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!(error.message, message);
    }
}

/// A target's layout as `(pointer_size, alignment, struct_alignment)`.
fn layout_of(target: &TargetConfig) -> (u8, u8, u8) {
    (
        target.pointer_size,
        target.alignment,
        target.struct_alignment,
    )
}

/// How the machine running the tests lays out memory, worked out apart
/// from the compiler's code: a pointer, a 64-bit number's alignment, and
/// a C struct holding one byte.
fn host() -> (u8, u8, u8) {
    /// A C struct holding one byte, aligned as the host's C compiler would.
    #[repr(C)]
    struct OneByte(u8);

    (
        std::mem::size_of::<usize>() as u8,
        std::mem::align_of::<u64>() as u8,
        std::mem::align_of::<OneByte>() as u8,
    )
}

/// The host's own compilers, under any name or path and with any flags,
/// lay out memory as the machine Croft runs on does. Cross-compilers are
/// known by the machine at the front of their name or their `--target`,
/// and a compiler Croft doesn't know gets a Z80's layout. Each layout was
/// checked against the compiler's own `sizeof`.
#[test]
fn a_target_lays_out_memory_as_its_compiler_does() {
    let host = host();

    let compilers = [
        ("cc", Some(host)),
        (
            "cc $(sdl2-config --cflags --libs) -Wno-unused-command-line-argument",
            Some(host),
        ),
        ("clang -O2", Some(host)),
        ("/usr/bin/gcc -std=c89", Some(host)),
        ("gcc-13", Some(host)),
        ("aarch64-apple-darwin23-clang", Some((8, 8, 1))),
        ("CC=gcc ccache gcc", Some(host)),
        ("m68k-atari-mint-gcc -O2", Some((4, 2, 2))),
        ("~/opt/cross-mint/bin/m68k-atari-mint-gcc", Some((4, 2, 2))),
        ("m68k-elf-gcc", Some((4, 2, 2))),
        ("zcc +zx -compiler=sdcc -SO3", Some((2, 1, 1))),
        ("sdcc -mz80", Some((2, 1, 1))),
        (
            "docker run --rm -v \"$PWD\":/src -w /src z88dk/z88dk zcc +zx",
            Some((2, 1, 1)),
        ),
        ("x86_64-w64-mingw32-gcc", Some((8, 8, 1))),
        ("aarch64-linux-gnu-gcc", Some((8, 8, 1))),
        ("i686-linux-gnu-gcc", Some((4, 4, 1))),
        ("i686-w64-mingw32-gcc", Some((4, 8, 1))),
        ("arm-none-eabi-gcc", Some((4, 8, 1))),
        ("clang --target=wasm32-wasi", Some((4, 8, 1))),
        ("clang -target wasm32-unknown-wasi -O2", Some((4, 8, 1))),
        ("tcc-6502", None),
        ("vbcc", None),
    ];

    for (cc, expected) in compilers {
        let text = format!("[package]\nname = \"game\"\n\n[target.desktop]\ncc = {cc:?}\n");
        let manifest = Manifest::parse(&text, SourceId(1)).unwrap();
        let target = manifest.target("desktop").unwrap();

        assert_eq!(target.layout_source.known, expected.is_some(), "{cc}");
        assert_eq!(layout_of(target), expected.unwrap_or((2, 1, 1)), "{cc}");
    }
}

/// The 64-bit machines Croft is built on lay out memory as clang and gcc
/// do there: 8-byte pointers, 8-byte numbers on 8-byte boundaries, and no
/// padding in a struct of one byte.
#[cfg(target_pointer_width = "64")]
#[test]
fn a_target_without_a_compiler_is_laid_out_as_a_64_bit_desktop() {
    let text = "[package]\nname = \"game\"\n\n[target.desktop]\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();

    assert_eq!(layout_of(manifest.target("desktop").unwrap()), (8, 8, 1));
}

/// A target may say how much memory the program has to fit in and which C
/// compiler builds it, for `croft size`; neither has a default.
#[test]
fn a_target_says_its_memory_and_compiler() {
    let text = "[package]\nname = \"game\"\n\n[target.desktop]\n\n[target.spectrum_48k]\nmemory = 32000\ncc = \"zcc +zx -compiler=sdcc\"\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();
    let desktop = manifest.target("desktop").unwrap();
    let spectrum = manifest.target("spectrum_48k").unwrap();

    assert_eq!((desktop.memory, desktop.cc.as_deref()), (None, None));
    assert_eq!(
        (spectrum.memory, spectrum.cc.as_deref()),
        (Some(32000), Some("zcc +zx -compiler=sdcc"))
    );

    let wrong = [
        (
            "memory = 0",
            "`memory` is 0, but it's the bytes the program has to fit in, from 1 to 4294967295",
        ),
        (
            "memory = -1",
            "`memory` is -1, but it's the bytes the program has to fit in, from 1 to 4294967295",
        ),
        (
            "cc = \" \"",
            "`cc` is empty, but it names the C compiler for this target, such as `cc = \"m68k-atari-mint-gcc\"`",
        ),
    ];

    for (setting, message) in wrong {
        let text = format!("[package]\nname = \"game\"\n\n[target.desktop]\n{setting}\n");
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!(error.message, message);
    }
}

/// A target may say whether its C is built for speed or for size; one
/// that doesn't says nothing, and is built as before.
#[test]
fn a_target_says_what_to_optimise_for() {
    let text = "[package]\nname = \"game\"\n\n[target.desktop]\n\n[target.fast]\noptimise = \"speed\"\n\n[target.spectrum_48k]\noptimise = \"size\"\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();
    let optimise = |name: &str| manifest.target(name).unwrap().optimise;

    assert_eq!(optimise("desktop"), None);
    assert_eq!(optimise("fast"), Some(Optimise::Speed));
    assert_eq!(optimise("spectrum_48k"), Some(Optimise::Size));

    for wrong in ["\"fast\"", "\"Size\"", "3", "true"] {
        let text =
            format!("[package]\nname = \"game\"\n\n[target.spectrum_48k]\noptimise = {wrong}\n");
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!(
            error.message,
            format!(
                "`optimise` is {wrong} under `[target.spectrum_48k]`, but it's \"speed\" \
                 for faster code or \"size\" for smaller code"
            )
        );
        assert_eq!((error.span.line, error.span.column), (5, 12));
    }
}

/// A program's own adapter keeps its name when a standard context has an
/// adapter called the same, such as `SystemClock` in `Std.Time`: binding it
/// doesn't bring the standard context, and its `Clock`, in.
#[test]
fn binds_a_programs_own_adapter_named_like_a_standard_one() {
    let source = GAME.replace("module test_clock", "module system_clock");
    let text = toml(
        "[target.test]\nmain = \"game.run\"\n\n[target.test.adapters]\ngame.clear = \"test_screen.clear\"\ngame.tick = \"system_clock.tick\"\n",
    );

    assert_eq!(check_source(&source, &text), Vec::<String>::new());
}

/// A mistake in `croft.toml` says nothing about the program's bodies, so
/// they're still checked: their errors are reported with it, and editors
/// still know what each name in them is.
#[test]
fn checks_bodies_when_only_the_manifest_is_wrong() {
    let source = GAME.replace("fn run(): Unit { clear() }", "fn run(): Unit { clear(1) }");
    let files = super::parse_modules(&source, 0);
    let manifest = Manifest::parse(&toml("[target.test]\nmain = \"game.run\"\n"), SourceId(1))
        .expect("a valid croft.toml");

    let analysis = crate::analyze(files, Some(manifest));
    let errors: Vec<&str> = (analysis.diagnostics.iter())
        .map(|e| e.message.as_str())
        .collect();

    assert!(
        errors.contains(&"target `test` doesn't say what fills port `game.clear`: add a line such as `game.clear = \"test_screen.clear\"` under `[target.test.adapters]`"),
        "{errors:?}"
    );
    assert_eq!(errors.len(), 2, "{errors:?}");

    let members = &analysis.program.facts.members;
    assert!(members.iter().any(|m| m.name == "clear"), "{members:?}");
}

/// The package name and target names end up in file names and in the shell
/// line that builds the C, so they're ASCII letters, digits, `_` and `-`,
/// and a native file's name is too, with `.` as well. Each mistake is
/// reported on its line in `croft.toml`.
#[test]
fn names_in_the_file_are_plain() {
    let text = "[package]\nname = \"ship-2_b\"\n\n[target.zx-48k_b]\nnative = [\"platform/desktop.c\", \"z80.h\"]\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();

    assert_eq!(manifest.name.name, "ship-2_b");
    assert_eq!(manifest.target("zx-48k_b").unwrap().native.len(), 2);

    let package = |name: &str| {
        format!("`{name}` can't be the package name: use only ASCII letters, digits, `_` and `-`, not starting with `-`, such as `name = \"shipping\"`")
    };

    let target = |name: &str| {
        format!("`{name}` can't be a target name: use only ASCII letters, digits, `_` and `-`, not starting with `-`, such as `[target.desktop]`")
    };

    let native = |path: &str| {
        format!("native file `{path}` needs a name of ASCII letters, digits, `_`, `-` and `.`, not starting with `-` or `.`, such as `platform/desktop.c`")
    };

    let wrong = [
        ("name = \"../../../x\"\n", 2, package("../../../x")),
        ("name = \"a$HOME-b\"\n", 2, package("a$HOME-b")),
        ("name = \"my prog\"\n", 2, package("my prog")),
        ("name = \"-o\"\n", 2, package("-o")),
        ("name = \"caf\u{e9}\"\n", 2, package("caf\u{e9}")),
        (
            "name = \"\"\n",
            2,
            "the package name is empty: use ASCII letters, digits, `_` and `-`, such as `name = \"shipping\"`".to_string(),
        ),
        ("name = \"p\"\n\n[target.\"a*/b\"]\n", 4, target("a*/b")),
        ("name = \"p\"\n\n[target.\"../../../x\"]\n", 4, target("../../../x")),
        ("name = \"p\"\n\n[target.-x]\n", 4, target("-x")),
        (
            "name = \"p\"\n\n[target.\"\"]\n",
            4,
            "the target name is empty: use ASCII letters, digits, `_` and `-`, such as `[target.desktop]`".to_string(),
        ),
        ("name = \"p\"\n\n[target.desktop]\nnative = [\".\"]\n", 5, native(".")),
        ("name = \"p\"\n\n[target.desktop]\nnative = [\"lib/..\"]\n", 5, native("lib/..")),
        ("name = \"p\"\n\n[target.desktop]\nnative = [\"a b.c\"]\n", 5, native("a b.c")),
        ("name = \"p\"\n\n[target.desktop]\nnative = [\"c/$x.c\"]\n", 5, native("c/$x.c")),
        ("name = \"p\"\n\n[target.desktop]\nnative = [\"-x.c\"]\n", 5, native("-x.c")),
        ("name = \"p\"\n\n[target.desktop]\nnative = [\"lib/\"]\n", 5, native("lib/")),
    ];

    for (rest, line, message) in wrong {
        let text = format!("[package]\n{rest}");
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!((error.span.line, error.message), (line, message), "{text}");
    }
}

/// A native file is copied into the target's folder under its own name, so
/// one named like a file Croft writes there would replace Croft's own. It's
/// reported on its line, whatever its case, since macOS and Windows file
/// systems don't tell `Program.c` from `program.c`.
#[test]
fn native_files_cant_take_the_names_croft_writes() {
    let text = "[package]\nname = \"p\"\n\n[target.desktop]\nnative = [\"lib/program_keys.c\", \"croft_keys.h\"]\n";
    assert!(Manifest::parse(text, SourceId(1)).is_ok());

    let wrong = [
        ("program.c", "program.c"),
        ("lib/program.c", "program.c"),
        ("lib\\\\PROGRAM.H", "program.h"),
        ("platform/croft.h", "croft.h"),
        ("croft_runtime.c", "croft_runtime.c"),
        ("lib/croft_files.c", "croft_files.c"),
        ("Croft_Http.c", "croft_http.c"),
        ("croft_random.c", "croft_random.c"),
        ("croft_time.c", "croft_time.c"),
    ];

    for (path, generated) in wrong {
        let text = format!(
            "[package]\nname = \"p\"\n\n[target.desktop]\nnative = [\"keys.c\",\n  \"{path}\"]\n"
        );
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();
        let written = path.replace("\\\\", "\\");

        let message = format!(
            "native file `{written}` would replace Croft's own `{generated}` in `target/croft/desktop`: rename it"
        );

        assert_eq!((error.span.line, error.message), (6, message), "{text}");
    }
}

/// Native files are copied into one folder under their own names, so two
/// with the same name in different folders would overwrite each other.
/// The second is reported on its line, whatever its case, and the same name
/// in two targets is fine, since each target has its own folder.
#[test]
fn native_files_in_a_target_have_different_names() {
    let text = "[package]\nname = \"p\"\n\n[target.desktop]\nnative = [\"a/x.c\", \"b/y.c\"]\n\n[target.zx]\nnative = [\"zx/x.c\"]\n";
    assert!(Manifest::parse(text, SourceId(1)).is_ok());

    let wrong = [
        ("a/x.c", "b/x.c"),
        ("a/x.c", "b/X.C"),
        ("x.c", "lib\\\\x.c"),
        ("a/keys.h", "keys.h"),
    ];

    for (first, second) in wrong {
        let text = format!(
            "[package]\nname = \"p\"\n\n[target.desktop]\nnative = [\"{first}\", \"keys.c\",\n  \"{second}\"]\n"
        );
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();
        let written = second.replace("\\\\", "\\");

        let message = format!(
            "native files `{first}` and `{written}` would overwrite each other in `target/croft/desktop`: rename one"
        );

        assert_eq!((error.span.line, error.message), (6, message), "{text}");
    }
}

/// A target may say how many bytes its stack may take; one that doesn't
/// gets 1 MiB, the smallest main stack of the desktops.
#[test]
fn a_target_says_how_much_stack_it_has() {
    let text =
        "[package]\nname = \"game\"\n\n[target.desktop]\n\n[target.spectrum_48k]\nstack = 2048\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();
    let desktop = manifest.target("desktop").unwrap();
    let spectrum = manifest.target("spectrum_48k").unwrap();

    assert_eq!((desktop.stack, desktop.stack_limit()), (None, 1_048_576));
    assert_eq!((spectrum.stack, spectrum.stack_limit()), (Some(2048), 2048));

    let wrong = [
        (
            "stack = 0",
            "`stack` is 0, but it's the bytes the program's stack may take, from 1 to 4294967295",
        ),
        (
            "stack = 4294967296",
            "`stack` is 4294967296, but it's the bytes the program's stack may take, from 1 to 4294967295",
        ),
    ];

    for (setting, message) in wrong {
        let text = format!("[package]\nname = \"game\"\n\n[target.desktop]\n{setting}\n");
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!(error.message, message);
    }
}

/// A target lists the C libraries it links by the linker's name for each,
/// and may say which folders hold them.
#[test]
fn a_target_lists_its_c_libraries_and_their_folders() {
    let text = "[package]\nname = \"shop\"\n\n[target.desktop]\nlibraries = [\"pq\", \"stdc++\", \"gtk-3.0\"]\ninclude_folders = [\"/opt/pq/include\"]\nlibrary_folders = [\"vendor/lib\"]\n\n[target.spectrum]\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();
    let desktop = manifest.target("desktop").unwrap();
    let spectrum = manifest.target("spectrum").unwrap();

    let names = |list: &[croft_syntax::ast::Identifier]| -> Vec<String> {
        list.iter().map(|name| name.name.clone()).collect()
    };

    assert_eq!(names(&desktop.libraries), ["pq", "stdc++", "gtk-3.0"]);
    assert_eq!(names(&desktop.include_folders), ["/opt/pq/include"]);
    assert_eq!(names(&desktop.library_folders), ["vendor/lib"]);
    assert!(spectrum.libraries.is_empty());
    assert!(spectrum.include_folders.is_empty());
}

/// A library's name ends up on the shell line that links the C, so it's
/// plain. One written as the linker's option is told the name to write.
#[test]
fn c_library_names_are_plain() {
    let plain = |name: &str| {
        format!("library `{name}` needs a name of ASCII letters, digits, `_`, `-`, `.` and `+`, not starting with `-` or `.`, such as `\"pq\"` for libpq")
    };

    let wrong = [
        ("libraries = [\"-lpq\"]", "library `-lpq` is written without `-l`: use `\"pq\"`".to_string()),
        ("libraries = [\"pq $(rm x)\"]", plain("pq $(rm x)")),
        ("libraries = [\"\"]", plain("")),
        ("libraries = [\"-o\"]", plain("-o")),
        ("libraries = [\".pq\"]", plain(".pq")),
        ("libraries = [\"pq;ls\"]", plain("pq;ls")),
        (
            "include_folders = [\" \"]",
            "`include_folders` has an empty folder: name one, such as `\"/opt/homebrew/opt/libpq/lib\"`".to_string(),
        ),
        (
            "library_folders = [\"\"]",
            "`library_folders` has an empty folder: name one, such as `\"/opt/homebrew/opt/libpq/lib\"`".to_string(),
        ),
    ];

    for (setting, message) in wrong {
        let text = format!("[package]\nname = \"shop\"\n\n[target.desktop]\n{setting}\n");
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!((error.span.line, error.message), (5, message), "{text}");
    }
}

/// pkg-config describes this machine's libraries, so it's asked only when
/// the target's compiler builds for this machine.
#[test]
fn tells_which_compilers_build_for_this_machine() {
    let host = [
        None,
        Some("cc"),
        Some("gcc-13 -O2"),
        Some("/usr/bin/clang"),
        Some("ccache cc"),
    ];
    let other = [
        "zcc +zx -compiler=sdcc",
        "m68k-atari-mint-gcc",
        "clang --target=wasm32-wasi",
        "docker run --rm -v \"$PWD\":/src gcc:14 gcc",
        "x86_64-w64-mingw32-gcc",
    ];

    for cc in host {
        assert!(builds_for_host(cc), "{cc:?}");
    }

    for cc in other {
        assert!(!builds_for_host(Some(cc)), "{cc}");
    }
}

/// `std.random`'s port is filled by default, by `std.system_random` on
/// a target built for this machine or for WASI and by `std.seeded_random`
/// on any other, and a line in the target's adapters table picks either.
#[test]
fn fills_std_random_from_the_seeded_or_the_system_generator() {
    let source = "module game\n\
        import { between } from std.random\n\n\
        @io\nfn run(): Int { between(1, 6) }\n";

    for (settings, filled) in [
        ("", "std.system_random"),
        ("cc = \"zcc +zx\"\n", "std.seeded_random"),
        ("cc = \"clang --target=wasm32-wasi\"\n", "std.system_random"),
        (
            "\n[target.test.adapters]\nstd.random.between = \"std.seeded_random.between\"\n",
            "std.seeded_random",
        ),
    ] {
        let text = toml(&format!("[target.test]\nmain = \"game.run\"\n{settings}"));

        assert_eq!(
            bound(source, &text, "test"),
            [(
                "std.random.between".to_string(),
                format!("{filled}.between")
            )],
            "{settings}"
        );
    }
}

/// The ports `target` binds when `source` is checked with `toml`, each with
/// its adapter, both named in full.
pub(super) fn bound(source: &str, toml: &str, target: &str) -> Vec<(String, String)> {
    let manifest = Manifest::parse(toml, SourceId(99)).unwrap_or_else(|e| panic!("{}", e.message));
    let files = super::parse_modules(source, 0);

    let program = crate::check(files, Some(manifest)).unwrap_or_else(|errors| {
        let messages: Vec<String> = errors.into_iter().map(|e| e.message).collect();
        panic!("{messages:?}")
    });

    let mut bound: Vec<(String, String)> = (program.facts.bindings[target].iter())
        .map(|(port, adapter)| {
            (
                format!("{}.{}", port.context, port.name),
                format!("{}.{}", adapter.context, adapter.name),
            )
        })
        .collect();

    bound.sort();
    bound
}

/// A game whose root `main` clears the screen, and a `rules` module that
/// ticks the clock: a target starting at `rules.run` needs the clock's
/// adapter only.
const ROOTED: &str = "module screen\n\n\
    @export\n@port\nfn clear(): Unit\n@export\n@port\nfn tick(): Unit\n\
    module game\n\nimport { clear } from screen\nimport { run } from rules\n\n\
    @io\nfn main(): Unit {\n  clear()\n  run()\n}\n\
    module rules\n\nimport { tick } from screen\n\n@export\n@io\nfn run(): Unit { tick() }\n\
    module test_screen\n\n@adapter(screen.clear)\nfn clear(): Unit { Unit }\n\
    module test_clock\n\n@adapter(screen.tick)\nfn tick(): Unit { Unit }\n";

#[test]
fn needs_adapters_only_for_the_ports_a_targets_main_reaches() {
    let file = toml(
        "[target.rules]\nmain = \"rules.run\"\n\n[target.rules.adapters]\nscreen.tick = \"test_clock.tick\"\n",
    );
    assert_eq!(check_source(ROOTED, &file), Vec::<String>::new());

    let file = toml("[target.rules]\nmain = \"rules.run\"\n");

    assert_eq!(
        check_source(ROOTED, &file),
        vec!["4: target `rules` doesn't say what fills port `screen.tick`: add a line such as `screen.tick = \"test_clock.tick\"` under `[target.rules.adapters]`"]
    );
}

#[test]
fn a_target_without_main_needs_adapters_for_what_the_root_main_reaches() {
    let file = toml("[target.desktop.adapters]\nscreen.tick = \"test_clock.tick\"\n");

    assert_eq!(
        check_source(ROOTED, &file),
        vec!["4: target `desktop` doesn't say what fills port `screen.clear`: add a line such as `screen.clear = \"test_screen.clear\"` under `[target.desktop.adapters]`"]
    );
}

/// An adapter that calls a port needs that port's adapter on the target too.
#[test]
fn needs_adapters_for_the_ports_an_adapter_calls() {
    let source = "module game\n\n\
        @export\n@port\nfn clear(): Unit\n@export\n@port\nfn tick(): Unit\n\n\
        @io\nfn run(): Unit { tick() }\n\
        module test_screen\n\n@adapter(game.clear)\nfn clear(): Unit { Unit }\n\
        module loud_clock\n\nimport { clear } from game\n\n\
        @adapter(game.tick)\nfn tick(): Unit { clear() }\n";

    assert_eq!(
        check_table(source, "game.tick = \"loud_clock.tick\""),
        vec!["4: target `test` doesn't say what fills port `game.clear`: add a line such as `game.clear = \"test_screen.clear\"` under `[target.test.adapters]`"]
    );

    assert_eq!(
        check_table(
            source,
            "game.tick = \"loud_clock.tick\"\ngame.clear = \"test_screen.clear\""
        ),
        Vec::<String>::new()
    );
}

/// A target may name an adapter for a port the program never uses, such
/// as `std.random.between` in a program that never imports `std.random`:
/// it fills nothing the target reaches.
#[test]
fn a_target_lists_adapters_for_ports_the_program_never_uses() {
    let source = "module game\n\n@io\nfn run(): Unit { Unit }\n";

    assert_eq!(
        check_table(source, "std.random.between = \"std.seeded_random.between\""),
        Vec::<String>::new()
    );

    let own = "module game\n\n@io\nfn run(): Unit { Unit }\n\
        module fixed_random\n\n\
        @adapter(std.random.between)\nfn between(low: Int, high: Int): Int { low }\n";

    assert_eq!(
        check_table(own, "std.random.between = \"fixed_random.between\""),
        Vec::<String>::new()
    );
}

/// A line of an adapters table as `(port, adapter, key line and column,
/// value line and column)`.
type WrittenLine = (String, String, (u32, u32), (u32, u32));

/// Each line of a target's adapters table, with where its key and value are.
fn adapter_lines(text: &str, target: &str) -> Vec<WrittenLine> {
    let manifest = Manifest::parse(text, SourceId(1)).unwrap_or_else(|e| panic!("{}", e.message));

    (manifest.target(target).unwrap().adapters.iter())
        .map(|line| {
            (
                line.port.name.clone(),
                line.adapter.name.clone(),
                (line.port.span.line, line.port.span.column),
                (line.adapter.span.line, line.adapter.span.column),
            )
        })
        .collect()
}

/// A port's full name can be written as a dotted key, with a part in
/// quotes, as one key in quotes, or under a table of its module, and each
/// is read as one name with its parts joined by `.`.
#[test]
fn reads_every_spelling_of_a_port_in_the_adapters_table() {
    let text = "[package]\nname = \"game\"\n\n\
                [target.desktop.adapters]\n\
                engine.screen_setup = \"engine.desktop_screen_setup\"\n\
                engine.\"screen_*\" = \"engine.desktop_screen_*\"\n\
                \"engine.screen_clear\" = \"engine.quiet_screen_clear\"\n\
                std.files.\"*\" = \"recorded.*\"\n\n\
                [target.desktop.adapters.sound]\n\
                beep = \"sound.loud_beep\"\n";

    let line = |port: &str, adapter: &str, key: (u32, u32), value: (u32, u32)| {
        (port.to_string(), adapter.to_string(), key, value)
    };

    assert_eq!(
        adapter_lines(text, "desktop"),
        [
            line(
                "engine.screen_setup",
                "engine.desktop_screen_setup",
                (5, 1),
                (5, 24)
            ),
            line(
                "engine.screen_*",
                "engine.desktop_screen_*",
                (6, 1),
                (6, 22)
            ),
            line(
                "engine.screen_clear",
                "engine.quiet_screen_clear",
                (7, 2),
                (7, 26)
            ),
            line("std.files.*", "recorded.*", (8, 1), (8, 18)),
            line("sound.beep", "sound.loud_beep", (11, 1), (11, 9)),
        ]
    );

    let manifest = Manifest::parse(text, SourceId(1)).unwrap();
    let wildcard = &manifest.target("desktop").unwrap().adapters[1];

    assert!(wildcard.is_wildcard());
    assert_eq!(wildcard.port_parts(), ("engine", "screen_*"));
    assert_eq!(
        wildcard.written(),
        "engine.\"screen_*\" = \"engine.desktop_screen_*\""
    );
}

/// Each line's value is the adapter's full name in quotes; anything else is
/// an error at the value saying what a line looks like.
#[test]
fn a_line_whose_value_isnt_text_is_an_error() {
    let cases = [
        ("3", "a whole number"),
        ("[\"engine.desktop_screen_setup\"]", "a list"),
        ("{ adapter = \"engine.desktop_screen_setup\" }", "a table"),
        ("true", "`true` or `false`"),
    ];

    for (value, kind) in cases {
        let text = format!(
            "[package]\nname = \"game\"\n\n[target.desktop.adapters]\nengine.screen_setup = {value}\n"
        );
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!(
            error.message,
            format!("`engine.screen_setup` under `[target.desktop.adapters]` is set to {kind}, but each line there names the adapter function that fills a port, in quotes, such as `engine.screen_setup = \"engine.desktop_screen_setup\"`")
        );
        assert_eq!((error.span.line, error.span.column), (5, 23), "{value}");
    }
}

/// Both sides of a line name something in full, and a `*` goes only in the
/// last part of each, once, on both sides or neither.
#[test]
fn reports_a_line_written_the_wrong_way() {
    let cases = [
        (
            "screen_setup = \"engine.desktop_screen_setup\"",
            "`screen_setup` under `[target.desktop.adapters]` needs its module in front, since each key there is a port's full name, such as `engine.screen_setup = \"engine.desktop_screen_setup\"`",
        ),
        (
            "engine.screen_setup = \"desktop_screen_setup\"",
            "`\"desktop_screen_setup\"` needs its module in front, since each line under `[target.desktop.adapters]` names the adapter function in full, such as `engine.screen_setup = \"engine.desktop_screen_setup\"`",
        ),
        (
            "\"std.*.read\" = \"recorded.read\"",
            "only the last part of `std.*.read` can hold a `*`, as in `engine.\"screen_*\" = \"engine.desktop_screen_*\"`",
        ),
        (
            "engine.\"*_*\" = \"engine.desktop_*\"",
            "`engine.*_*` holds more than one `*`, but a line can match only one part of each name, as in `engine.\"screen_*\" = \"engine.desktop_screen_*\"`",
        ),
        (
            "engine.\"screen_*\" = \"engine.desktop_screen\"",
            "`engine.\"screen_*\"` names ports with a `*`, so its adapter needs one `*` too, standing for the same text, such as `engine.\"screen_*\" = \"engine.desktop_screen_*\"`",
        ),
        (
            "engine.screen_setup = \"engine.desktop_*\"",
            "`\"engine.desktop_*\"` holds a `*`, but `engine.screen_setup` names one port, so name the one adapter that fills it, such as `engine.screen_setup = \"engine.desktop_screen_setup\"`",
        ),
    ];

    for (line, expected) in cases {
        let text = format!("[package]\nname = \"game\"\n\n[target.desktop.adapters]\n{line}\n");
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!(error.message, expected, "{line}");
        assert_eq!(error.span.line, 5, "{line}");
    }
}

/// `adapters` under `[target.<name>]` is the table of ports, or else the
/// old list of modules, which `croft check` reports.
#[test]
fn keeps_the_old_list_of_modules_for_the_check_to_report() {
    let text = "[package]\nname = \"game\"\n\n[target.desktop]\n  adapters = [\"engine\", \"std.stdio_files\"]\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();
    let list = manifest
        .target("desktop")
        .unwrap()
        .adapter_list
        .clone()
        .unwrap();

    let modules: Vec<&str> = list.modules.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(modules, ["engine", "std.stdio_files"]);
    assert_eq!((list.key.line, list.key.column), (5, 3));

    let text = "[package]\nname = \"game\"\n\n[target.desktop]\nadapters = \"engine\"\n";
    let error = Manifest::parse(text, SourceId(1)).unwrap_err();

    assert_eq!(
        error.message,
        "`adapters` under `[target.desktop]` is a table of its own, `[target.desktop.adapters]`, whose lines each name a port and the adapter that fills it, such as `engine.screen_setup = \"engine.desktop_screen_setup\"`"
    );
}

/// A target picks its default standard adapters by the kind of machine its
/// `cc` builds for.
#[test]
fn tells_which_compilers_build_for_wasi() {
    for cc in [
        "clang --target=wasm32-wasi",
        "/opt/wasi-sdk/bin/clang",
        "wasm32-wasi-clang -O2",
        "clang -target wasm32-wasip1",
    ] {
        assert!(builds_for_wasi(Some(cc)), "{cc}");
    }

    for cc in [
        None,
        Some("cc"),
        Some("zcc +zx"),
        Some("clang --target=wasm32"),
    ] {
        assert!(!builds_for_wasi(cc), "{cc:?}");
    }
}
