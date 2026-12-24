//! The C an adapter names in its decorator, `@adapter(port, native: [...],
//! assembly: [...], libraries: [...])`: paths read from the adapter's own
//! file, which must stay inside its project and exist, and the C and
//! assembly each target builds. Also
//! the errors for the places C was named before: a target's `native` and
//! `libraries`, and `[adapter.<module>]` tables.

use std::fs;
use std::path::PathBuf;

use croft_syntax::ast::FileLocation;
use croft_syntax::{parse, SourceId};

use crate::manifest::Manifest;
use crate::program::Program;

/// The engine's ports, a desktop module whose adapters call SDL through
/// two C files, and a Spectrum module whose adapter calls its own C.
const ENGINE: &str = "module engine
\n@export\n@port
fn screen_clear(color: Int)
\n@io\nfn main() { screen_clear(1) }
";

const DESKTOP: &str = "module desktop_screen
\n@adapter(engine.screen_clear, native: [\"../../platform/rendering/desktop_croft.c\", \"../../platform/rendering/desktop.c\"], libraries: [\"sdl3\"])
fn clear(color: Int) { native desktop_screen_clear(color) }
";

const SPECTRUM: &str = "module spectrum_screen
\n@adapter(engine.screen_clear, native: \"../../platform/spectrum.c\")
fn clear(color: Int) { native spectrum_screen_clear(color) }
";

/// A croft.toml with a `desktop` target taking the desktop adapter and a
/// `spectrum` target taking the Spectrum one.
const TWO_TARGETS: &str = "[package]\nname = \"sam\"\n\n\
[target.desktop]\nmain = \"engine.main\"\n\n[target.desktop.adapters]\nengine.screen_clear = \"desktop_screen.clear\"\n\n\
[target.spectrum]\nmain = \"engine.main\"\n\n[target.spectrum.adapters]\nengine.screen_clear = \"spectrum_screen.clear\"\n";

/// What each header in a test's folder holds: the natives the tests call.
const HEADER: &str = "void desktop_screen_clear(long color);
void spectrum_screen_clear(long color);
void desktop_clear(void);
void desktop_present(void);
long read_rate(void);
";

/// A fresh project folder holding `files`: each `.c` file plain C, and each
/// `.h` file declaring the natives the tests call.
fn folder(name: &str, files: &[&str]) -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "croft_analysis_adapter_c_{name}_{}",
        std::process::id()
    ));

    fs::remove_dir_all(&folder).ok();

    for file in files {
        let path = folder.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // A header declares every native these tests call.
        let text = match file.ends_with(".h") {
            true => HEADER,
            false => "/* C */\n",
        };

        fs::write(path, text).unwrap();
    }

    folder
}

/// Checks `sources`, each a path inside `root` and its text, with `toml`
/// as croft.toml. A path starting `money/` is in the package `money`,
/// whose folder is `root/money`.
fn check_at(
    root: Option<&PathBuf>,
    sources: &[(&str, &str)],
    toml: &str,
) -> Result<Program, Vec<String>> {
    let mut files = Vec::new();

    for (index, (path, text)) in sources.iter().enumerate() {
        let mut file = parse(text, SourceId(index as u32)).expect("valid syntax");

        let (package, path, folder) = match path.strip_prefix("money/") {
            Some(inside) => (
                Some("money".to_string()),
                inside,
                root.map(|r| r.join("money")),
            ),
            None => (None, *path, root.cloned()),
        };

        file.package = package;
        file.location = Some(FileLocation {
            path: path.to_string(),
            folder,
        });

        files.push(file);
    }

    let source = SourceId(sources.len() as u32);
    let manifest = Manifest::parse(toml, source).unwrap_or_else(|e| panic!("{}", e.message));

    crate::check(files, Some(manifest))
        .map_err(|errors| errors.into_iter().map(|error| error.message).collect())
}

/// The errors of a check that must fail.
trait Errors {
    fn errors(self) -> Vec<String>;
}

impl Errors for Result<Program, Vec<String>> {
    fn errors(self) -> Vec<String> {
        match self {
            Ok(_) => panic!("expected errors"),
            Err(errors) => errors,
        }
    }
}

/// The three modules, laid out as Sam lays out his game.
fn sam(root: Option<&PathBuf>, toml: &str) -> Result<Program, Vec<String>> {
    check_at(
        root,
        &[
            ("src/engine/engine.croft", ENGINE),
            ("src/engine/rendering/desktop.croft", DESKTOP),
            ("src/engine/rendering/spectrum.croft", SPECTRUM),
        ],
        toml,
    )
}

/// The C files and libraries `target` builds, as paths from their folder.
fn built(program: &Program, target: &str) -> (Vec<String>, Vec<String>) {
    let c = program.target_c(target);
    let files = c.native.iter().map(|file| file.path.clone()).collect();

    (files, c.libraries)
}

/// A path is read from the adapter's own file, and a target builds the C
/// of the adapters it takes only, each file once, with their libraries.
#[test]
fn builds_the_c_of_the_adapters_a_target_takes() {
    let root = folder(
        "takes",
        &[
            "src/platform/rendering/desktop.c",
            "src/platform/rendering/desktop_croft.c",
            "src/platform/rendering/renderer.h",
            "src/platform/spectrum.c",
            "src/platform/spectrum.h",
        ],
    );

    let program = sam(Some(&root), TWO_TARGETS).unwrap_or_else(|errors| panic!("{errors:?}"));

    assert_eq!(
        built(&program, "desktop"),
        (
            vec![
                "src/platform/rendering/desktop_croft.c".to_string(),
                "src/platform/rendering/desktop.c".to_string(),
            ],
            vec!["sdl3".to_string()],
        )
    );

    assert_eq!(
        built(&program, "spectrum"),
        (vec!["src/platform/spectrum.c".to_string()], Vec::new())
    );

    fs::remove_dir_all(&root).ok();
}

/// A file several adapters name is built once, and so is a library.
#[test]
fn builds_a_file_several_adapters_name_once() {
    let root = folder("once", &["platform/desktop.c", "platform/desktop.h"]);

    let screen = "module engine
\n@export\n@port\nfn clear()\n\n@export\n@port\nfn present()
\n@io\nfn main() {\n  clear()\n  present()\n}
";

    let adapters = "module desktop
\n@adapter(engine.clear, native: \"../platform/desktop.c\", libraries: \"sdl3\")
fn clear() { native desktop_clear() }
\n@adapter(engine.present, native: [\"../platform/desktop.c\"], libraries: [\"sdl3\"])
fn present() { native desktop_present() }
";

    let toml = "[package]\nname = \"game\"\n\n[target.desktop]\nmain = \"engine.main\"\n\n\
                [target.desktop.adapters]\nengine.\"*\" = \"desktop.*\"\n";

    let program = check_at(
        Some(&root),
        &[
            ("engine/engine.croft", screen),
            ("engine/desktop.croft", adapters),
        ],
        toml,
    )
    .unwrap_or_else(|errors| panic!("{errors:?}"));

    assert_eq!(
        built(&program, "desktop"),
        (
            vec!["platform/desktop.c".to_string()],
            vec!["sdl3".to_string()]
        )
    );

    fs::remove_dir_all(&root).ok();
}

/// A file that isn't there is an error at its string, naming where the
/// path led.
#[test]
fn reports_a_native_file_that_doesnt_exist() {
    let root = folder("missing", &["src/platform/rendering/desktop.c"]);

    assert_eq!(
        sam(Some(&root), TWO_TARGETS).errors(),
        [
            "native file `src/platform/rendering/desktop_croft.c` doesn't exist: `../../platform/rendering/desktop_croft.c` is read from the folder of `src/engine/rendering/desktop.croft`, the file the adapter is in",
            "native file `src/platform/spectrum.c` doesn't exist: `../../platform/spectrum.c` is read from the folder of `src/engine/rendering/spectrum.croft`, the file the adapter is in",
        ]
    );

    fs::remove_dir_all(&root).ok();
}

/// A path that leaves the project, or starts at the top of the disk, is
/// an error, as it was for the tables the decorator replaced.
#[test]
fn reports_a_native_file_outside_the_project() {
    let cases = [
        (
            "\"../../../../outside.c\"",
            "native file `../../../../outside.c` isn't inside the project: an adapter's C files must be, so they go wherever the project does. The path is read from the folder of `src/engine/rendering/desktop.croft`, the file the adapter is in",
        ),
        (
            "\"/usr/lib/outside.c\"",
            "native file `/usr/lib/outside.c` isn't inside the project: an adapter's C files must be, so they go wherever the project does. The path is read from the folder of `src/engine/rendering/desktop.croft`, the file the adapter is in",
        ),
        (
            "\"renderer.h\"",
            "native file `renderer.h` is a header: `native:` names only `.c` files, and Croft copies every `.h` in the folder of a C file it builds",
        ),
        (
            "\"desktop.cpp\"",
            "native file `desktop.cpp` isn't a C file: `native:` names the `.c` files that hold an adapter's natives",
        ),
        (
            "\"my desktop.c\"",
            "native file `my desktop.c` needs a name of ASCII letters, digits, `_`, `-` and `.`, not starting with `-` or `.`, such as `platform/desktop.c`",
        ),
        (
            "\"program.c\"",
            "native file `program.c` would replace Croft's own `program.c` in each target's folder: rename it",
        ),
    ];

    for (path, message) in cases {
        let desktop = DESKTOP.replace(
            "[\"../../platform/rendering/desktop_croft.c\", \"../../platform/rendering/desktop.c\"]",
            path,
        );

        let errors = check_at(
            None,
            &[
                ("src/engine/engine.croft", ENGINE),
                ("src/engine/rendering/desktop.croft", &desktop),
                ("src/engine/rendering/spectrum.croft", SPECTRUM),
            ],
            TWO_TARGETS,
        )
        .errors();

        assert_eq!(errors, [message], "{path}");
    }
}

/// A library has a plain name, as it had in croft.toml.
#[test]
fn reports_a_library_written_as_the_linkers_option() {
    let desktop = DESKTOP.replace("[\"sdl3\"]", "[\"-lsdl3\"]");

    let errors = check_at(
        None,
        &[
            ("src/engine/engine.croft", ENGINE),
            ("src/engine/rendering/desktop.croft", &desktop),
            ("src/engine/rendering/spectrum.croft", SPECTRUM),
        ],
        TWO_TARGETS,
    )
    .errors();

    assert_eq!(
        errors,
        ["library `-lsdl3` is written without `-l`: use `\"sdl3\"`"]
    );
}

/// A package's adapter reads its paths from its own file, inside the
/// package's folder, and the program builds that C when a target takes the
/// adapter.
#[test]
fn reads_a_package_adapters_c_from_the_package() {
    let root = folder("package", &["money/c/rates.c", "money/c/rates.h"]);

    let rates = "module rates\n\n@export\n@port\nfn rate(): Int\n";
    let native = "module native_rates\n\n@adapter(rates.rate, native: \"../c/rates.c\", libraries: \"m\")\nfn rate(): Int { native read_rate() }\n";
    let shop =
        "module shop\nimport { rate } from money.rates\n\n@io\nfn main() { let given = rate() }\n";

    let toml = "[package]\nname = \"shop\"\n\n[target.desktop]\nmain = \"shop.main\"\n\n\
                [target.desktop.adapters]\nmoney.rates.rate = \"money.native_rates.rate\"\n";

    let program = check_at(
        Some(&root),
        &[
            ("shop.croft", shop),
            ("money/rates.croft", rates),
            ("money/adapters/native_rates.croft", native),
        ],
        toml,
    )
    .unwrap_or_else(|errors| panic!("{errors:?}"));

    let c = program.target_c("desktop");
    let files: Vec<(&str, Option<&str>)> = (c.native.iter())
        .map(|file| (file.path.as_str(), file.package.as_deref()))
        .collect();

    assert_eq!(files, [("c/rates.c", Some("money"))]);
    assert_eq!(c.native[0].folder, Some(root.join("money")));
    assert_eq!(c.libraries, ["m"]);

    let outside = native.replace("../c/rates.c", "../../shop.c");
    let errors = check_at(
        None,
        &[
            ("shop.croft", shop),
            ("money/rates.croft", rates),
            ("money/adapters/native_rates.croft", &outside),
        ],
        toml,
    )
    .errors();

    assert_eq!(
        errors,
        ["native file `../../shop.c` isn't inside package `money`: an adapter's C files must be, so they go wherever the package does. The path is read from the folder of `adapters/native_rates.croft`, the file the adapter is in"]
    );

    fs::remove_dir_all(&root).ok();
}

/// A target's `native` and `libraries` are errors that show the decorator
/// to write, built from what the target listed and a port it maps, with
/// paths from that adapter's file.
#[test]
fn reports_a_targets_native_and_libraries() {
    let plain = DESKTOP.replace(
        ", native: [\"../../platform/rendering/desktop_croft.c\", \"../../platform/rendering/desktop.c\"], libraries: [\"sdl3\"]",
        "",
    );

    let toml = "[package]\nname = \"sam\"\n\n[target.desktop]\nmain = \"engine.main\"\n\
                native = [\n  \"src/platform/rendering/desktop.c\",\n  \"src/platform/rendering/desktop_croft.c\",\n  \"src/platform/rendering/renderer.h\",\n]\n\
                libraries = [\"sdl3\"]\n\n[target.desktop.adapters]\nengine.screen_clear = \"desktop_screen.clear\"\n";

    let errors = check_at(
        None,
        &[
            ("src/engine/engine.croft", ENGINE),
            ("src/engine/rendering/desktop.croft", &plain),
        ],
        toml,
    )
    .errors();

    assert_eq!(
        errors,
        ["`native` and `libraries` don't go under `[target.desktop]` any more: an adapter names its own C, and a target builds the C of the adapters it takes. Put each file on the adapters that call its natives, such as `@adapter(engine.screen_clear, native: [\"../../platform/rendering/desktop.c\", \"../../platform/rendering/desktop_croft.c\"], libraries: [\"sdl3\"])` above `fn clear` in `src/engine/rendering/desktop.croft`, since a path is read from the folder of the adapter's file. Croft copies every `.h` beside a C file it builds, so `src/platform/rendering/renderer.h` needs no line."]
    );

    // A target with only libraries is told the same, with no files.
    let toml = "[package]\nname = \"sam\"\n\n[target.desktop]\nmain = \"engine.main\"\nlibraries = [\"sdl3\"]\n\n\
                [target.desktop.adapters]\nengine.screen_clear = \"desktop_screen.clear\"\n";

    let errors = check_at(
        None,
        &[
            ("src/engine/engine.croft", ENGINE),
            ("src/engine/rendering/desktop.croft", &plain),
        ],
        toml,
    )
    .errors();

    assert_eq!(
        errors,
        ["`native` and `libraries` don't go under `[target.desktop]` any more: an adapter names its own C, and a target builds the C of the adapters it takes. Put each library on the adapters whose C calls it, such as `@adapter(engine.screen_clear, libraries: [\"sdl3\"])` above `fn clear` in `src/engine/rendering/desktop.croft`."]
    );
}

/// An `[adapter.<module>]` table, and a machine's table in it, are errors
/// that show the decorator to write on that module's adapter.
#[test]
fn reports_an_adapter_table() {
    let plain = DESKTOP.replace(
        ", native: [\"../../platform/rendering/desktop_croft.c\", \"../../platform/rendering/desktop.c\"], libraries: [\"sdl3\"]",
        "",
    );

    let toml = "[package]\nname = \"sam\"\n\n[adapter.desktop_screen]\nnative = [\"src/platform/desktop.c\", \"src/platform/desktop.h\"]\nlibraries = [\"sdl3\"]\n\n\
                [adapter.desktop_screen.mac]\nnative = [\"src/platform/mac.c\"]\n\n\
                [target.desktop]\nmain = \"engine.main\"\n\n[target.desktop.adapters]\nengine.screen_clear = \"desktop_screen.clear\"\n";

    let errors = check_at(
        None,
        &[
            ("src/engine/engine.croft", ENGINE),
            ("src/engine/rendering/desktop.croft", &plain),
        ],
        toml,
    )
    .errors();

    assert_eq!(
        errors,
        [
            "croft.toml doesn't take `[adapter.desktop_screen]` any more: an adapter names its own C, as in `@adapter(engine.screen_clear, native: [\"../../platform/desktop.c\"], libraries: [\"sdl3\"])` above `fn clear` in `src/engine/rendering/desktop.croft`, since a path is read from the folder of the adapter's file. A target builds that C when it takes the adapter, and Croft copies every `.h` beside it.",
            "croft.toml doesn't take `[adapter.desktop_screen.mac]` any more: C for one machine goes on an adapter of its own, such as one in a module `desktop_screen_mac` that names `native: [\"../../platform/mac.c\"]`, and the adapters table of the machine's target takes that adapter.",
        ]
    );
}

/// An `[adapter.<module>]` table that holds only machines' tables gets
/// the error for each machine alone, since there's no C of its own to put
/// in a decorator.
#[test]
fn reports_an_adapter_table_of_machines_only() {
    let plain = DESKTOP.replace(
        ", native: [\"../../platform/rendering/desktop_croft.c\", \"../../platform/rendering/desktop.c\"], libraries: [\"sdl3\"]",
        "",
    );

    let toml = "[package]\nname = \"sam\"\n\n[adapter.desktop_screen.mac]\nnative = [\"src/platform/mac.c\"]\n\n\
                [target.desktop]\nmain = \"engine.main\"\n\n[target.desktop.adapters]\nengine.screen_clear = \"desktop_screen.clear\"\n";

    let errors = check_at(
        None,
        &[
            ("src/engine/engine.croft", ENGINE),
            ("src/engine/rendering/desktop.croft", &plain),
        ],
        toml,
    )
    .errors();

    assert_eq!(
        errors,
        ["croft.toml doesn't take `[adapter.desktop_screen.mac]` any more: C for one machine goes on an adapter of its own, such as one in a module `desktop_screen_mac` that names `native: [\"../../platform/mac.c\"]`, and the adapters table of the machine's target takes that adapter."]
    );
}

/// A port module and an adapter module calling `body` from `screen.c`,
/// checked in a folder holding `screen.c` and, when there's one, a
/// `screen.h` holding `header`.
fn screen_natives(name: &str, header: Option<&str>, body: &str) -> Vec<String> {
    screen_natives_giving(name, header, body, "Result<Int, Missing>")
}

/// `screen_natives`, with the port `score` and its adapter giving back
/// `result`.
fn screen_natives_giving(
    name: &str,
    header: Option<&str>,
    body: &str,
    result: &str,
) -> Vec<String> {
    let root = folder(name, &["platform/screen.c"]);

    if let Some(header) = header {
        fs::write(root.join("platform/screen.h"), header).unwrap();
    }

    let game = format!(
        "module game\n\n@export\nerror Missing\n\n@export\n@port\nfn wide(a: Int, b: Int)\n\n\
         @export\n@port\nfn title()\n\n@export\n@port\nfn score(): {result}\n\n\
         @io\nfn main() {{\n  wide(1, 2)\n  title()\n  let given = score()\n}}\n"
    );

    let adapters = format!(
        "module spectrum\n\nimport {{ Missing }} from game\n\n\
         @adapter(game.wide, native: \"../platform/screen.c\")\nfn wide(a: Int, b: Int) {{ native screen_wide(a, b) }}\n\n\
         @adapter(game.title, native: \"../platform/screen.c\")\nfn title() {{ native screen_title(\"Sam\") }}\n\n\
         @adapter(game.score, native: \"../platform/screen.c\")\nfn score(): {result} {{\n{body}\n}}\n"
    );

    let toml = "[package]\nname = \"game\"\n\n[target.zx]\nmain = \"game.main\"\n\n\
                [target.zx.adapters]\ngame.\"*\" = \"spectrum.*\"\n";

    let errors = check_at(
        Some(&root),
        &[
            ("game/game.croft", &game),
            ("game/spectrum.croft", &adapters),
        ],
        toml,
    )
    .err()
    .unwrap_or_default();

    fs::remove_dir_all(&root).ok();
    errors
}

/// The header for `screen_natives` that declares every native plainly.
const SCREEN_H: &str = "/* The screen. */\n#ifndef SCREEN_H\n#define SCREEN_H\n\
                        void screen_wide(long a, long b);\nvoid screen_title(const char *title);\n\
                        long screen_score(void);\n#endif\n";

/// The adapter's body for `score` that makes its `Result` from a plain value.
const SCORE: &str = "  let score: Int = native screen_score()\n  Ok(score)";

/// Natives the header beside their C declares plainly are all right.
#[test]
fn takes_natives_a_header_declares() {
    assert_eq!(
        screen_natives("declared", Some(SCREEN_H), SCORE),
        Vec::<String>::new()
    );
}

/// A native no header declares is an error naming the headers Croft
/// looked in, with a declaration to paste.
#[test]
fn reports_a_native_no_header_declares() {
    let header = SCREEN_H.replace("void screen_wide(long a, long b);\n", "");

    assert_eq!(
        screen_natives("undeclared", Some(&header), SCORE),
        ["no header declares `native screen_wide`: Croft looked in `screen.h`, beside the C files the adapter names. Declare it in a header beside its C file, such as `void screen_wide(long a, long b);`"]
    );

    let errors = screen_natives("no_header", None, SCORE);

    assert_eq!(
        errors[0],
        "no header declares `native screen_wide`: there's no header beside the C files the adapter names, so add one, such as `screen.h` beside `screen.c`, with `void screen_wide(long a, long b);` in it"
    );
    assert_eq!(errors.len(), 3, "{errors:?}");
}

/// A header declaring a native the way they were written before Croft
/// 0.20 is an error showing the plain declaration.
#[test]
fn reports_a_native_declared_the_old_way() {
    let header = SCREEN_H.replace(
        "void screen_title(const char *title);",
        "void screen_title(croft_string_view title, croft_unit *out);",
    );

    assert_eq!(
        screen_natives("old", Some(&header), SCORE),
        ["`screen.h` declares `screen_title` the way natives were written before Croft 0.20: `void screen_title(croft_string_view title, croft_unit *out);`. A native now takes plain C values and gives back its result, so declare it as `void screen_title(const char *argument_1);` and change its C to match"]
    );
}

/// A `Result` straight from `native` is an error saying the adapter's body
/// makes it, and nothing more about its header.
#[test]
fn reports_a_result_from_a_native() {
    assert_eq!(
        screen_natives("result", Some(SCREEN_H), "  native screen_score()"),
        ["`native screen_score` can't give back `Result<Int, Missing>`: C gives back a plain value, and the adapter's body makes the `Result` from it, such as `let value: Int = native screen_score()` followed by `Ok(value)`"]
    );
}

/// A `Result<Unit, _>` straight from `native` is an error whose example
/// keeps C's answer in a `let` and makes the `Result` from it, rather than
/// calling C and giving back `Ok(Unit)` whatever it said.
#[test]
fn reports_a_unit_result_from_a_native_keeping_c_s_answer() {
    assert_eq!(
        screen_natives_giving("unit_result", Some(SCREEN_H), "  native screen_score()", "Result<Unit, Missing>"),
        ["`native screen_score` can't give back `Result<Unit, Missing>`: C gives back a plain value, and the adapter's body makes the `Result` from it. Have C give back a number that says how it went, such as `let code: Int = native screen_score()`, then give back `Ok(Unit)` when `code` says it worked and `Err` with a `Missing` when it didn't"]
    );
}

/// An `@extern` function's C name is the one C outside the program calls
/// it by, so Croft can't rename it the way it renames its other C names.
/// When a header beside an adapter's C declares that name too, as a native
/// or as anything else, it's an error naming both.
#[test]
fn reports_an_extern_function_whose_c_name_a_header_declares() {
    let root = folder("extern_clash", &["platform/screen.c"]);

    let header = "#ifndef SCREEN_H\n#define SCREEN_H\nvoid screen_wide(long a, long b);\n\
                  extern long game_ticks;\nvoid game_tick(void);\n#endif\n";

    fs::write(root.join("platform/screen.h"), header).unwrap();

    let game = "module game\n\n@export\n@port\nfn wide(a: Int, b: Int)\n\n\
                @export, @extern, @io\nfn tick() {\n  wide(1, 2)\n}\n\n\
                @export, @extern\nfn ticks(): Int {\n  3\n}\n\n\
                @export, @extern\nfn tock(): Int {\n  4\n}\n\n\
                @io\nfn main() {\n  tick()\n}\n";

    let adapters = "module spectrum\n\n\
                    @adapter(game.wide, native: \"../platform/screen.c\")\nfn wide(a: Int, b: Int) { native screen_wide(a, b) }\n";

    let toml = "[package]\nname = \"game\"\n\n[target.zx]\nmain = \"game.main\"\n\n\
                [target.zx.adapters]\ngame.\"*\" = \"spectrum.*\"\n";

    let errors = check_at(
        Some(&root),
        &[("game/game.croft", game), ("game/spectrum.croft", adapters)],
        toml,
    )
    .err()
    .unwrap_or_default();

    fs::remove_dir_all(&root).ok();

    assert_eq!(
        errors,
        [
            "`tick` is `@extern`, so C outside the program calls it by its C name, `game_tick`, and `screen.h` declares `game_tick` too. Croft can't give an `@extern` function another C name, so rename `tick` or the `game_tick` in `screen.h`",
            "`ticks` is `@extern`, so C outside the program calls it by its C name, `game_ticks`, and `screen.h` declares `game_ticks` too. Croft can't give an `@extern` function another C name, so rename `ticks` or the `game_ticks` in `screen.h`",
        ]
    );
}

/// A port module and a sound module whose adapter names `assembly`, with
/// `native` in front when it's given, checked in a folder holding `files`.
fn sound(
    name: &str,
    files: &[&str],
    native: Option<&str>,
    assembly: &str,
) -> Result<Program, Vec<String>> {
    let root = folder(&format!("sound_{name}"), files);

    let game = "module game\n\n@export\n@port\nfn beep(pitch: Int)\n\n@io\nfn main() { beep(3) }\n";

    let named = match native {
        Some(native) => format!("native: {native}, assembly: {assembly}"),
        None => format!("assembly: {assembly}"),
    };

    let adapters = format!(
        "module sound\n\n@adapter(game.beep, {named})\nfn beep(pitch: Int) {{ native desktop_screen_clear(pitch) }}\n"
    );

    let toml = "[package]\nname = \"game\"\n\n[target.zx]\nmain = \"game.main\"\n\n\
                [target.zx.adapters]\ngame.beep = \"sound.beep\"\n";

    let checked = check_at(
        Some(&root),
        &[("game/game.croft", game), ("game/sound.croft", &adapters)],
        toml,
    );

    fs::remove_dir_all(&root).ok();
    checked
}

/// An adapter can name only assembly, whose native a header beside it
/// declares, and a target builds the assembly of the adapters it takes,
/// with the C, each file once, in the order written.
#[test]
fn builds_the_assembly_of_the_adapters_a_target_takes() {
    let program = sound(
        "assembly",
        &["platform/beep.s", "platform/beep.h"],
        None,
        "\"../platform/beep.s\"",
    )
    .unwrap_or_else(|errors| panic!("{errors:?}"));

    let c = program.target_c("zx");
    let assembly: Vec<&str> = c.assembly.iter().map(|file| file.path.as_str()).collect();

    assert_eq!(assembly, ["platform/beep.s"]);
    assert!(c.native.is_empty());

    let program = sound(
        "assembly_and_c",
        &[
            "platform/c64.c",
            "platform/c64_cells.S",
            "platform/c64_map.asm",
            "platform/c64.h",
        ],
        Some("\"../platform/c64.c\""),
        "[\"../platform/c64_cells.S\", \"../platform/c64_map.asm\", \"../platform/c64_cells.S\"]",
    )
    .unwrap_or_else(|errors| panic!("{errors:?}"));

    let c = program.target_c("zx");
    let assembly: Vec<&str> = c.assembly.iter().map(|file| file.path.as_str()).collect();
    let native: Vec<&str> = c.native.iter().map(|file| file.path.as_str()).collect();

    assert_eq!(assembly, ["platform/c64_cells.S", "platform/c64_map.asm"]);
    assert_eq!(native, ["platform/c64.c"]);
}

/// A native declared in no header beside the assembly is an error that
/// says where Croft looked, as it is beside C.
#[test]
fn reports_a_native_no_header_beside_the_assembly_declares() {
    let errors = sound(
        "no_header",
        &["platform/beep.s"],
        None,
        "\"../platform/beep.s\"",
    )
    .errors();

    assert_eq!(
        errors,
        ["no header declares `native desktop_screen_clear`: there's no header beside the assembly files the adapter names, so add one, such as `beep.h` beside `beep.s`, with `void desktop_screen_clear(long pitch);` in it"]
    );
}

/// Each file in `assembly:` ends in `.s`, `.S` or `.asm`, and has the
/// path rules of `native:`. A `.s` in `native:` is told to go in
/// `assembly:`, and a `.c` in `assembly:` to go in `native:`.
#[test]
fn reports_assembly_files_written_wrongly() {
    let cases = [
        (
            None,
            "\"../platform/beep.c\"",
            "assembly file `../platform/beep.c` is C: `assembly:` names only `.s`, `.S` and `.asm` files, so put it in `native:`, as in `@adapter(game.beep, native: \"../platform/beep.c\")`",
        ),
        (
            Some("\"../platform/beep.s\""),
            "\"../platform/beep.S\"",
            "native file `../platform/beep.s` is assembly: `native:` names only `.c` files, so put it in `assembly:`, as in `@adapter(game.beep, assembly: \"../platform/beep.s\")`",
        ),
        (
            Some("\"../platform/beep.asm\""),
            "\"../platform/beep.S\"",
            "native file `../platform/beep.asm` is assembly: `native:` names only `.c` files, so put it in `assembly:`, as in `@adapter(game.beep, assembly: \"../platform/beep.asm\")`",
        ),
        (
            None,
            "\"../platform/shared.inc\"",
            "assembly file `../platform/shared.inc` is an include file: `assembly:` names only `.s`, `.S` and `.asm` files, and Croft copies every `.h` and `.inc` in the folder of a file it builds",
        ),
        (
            None,
            "\"../platform/beep.h\"",
            "assembly file `../platform/beep.h` is a header: `assembly:` names only `.s`, `.S` and `.asm` files, and Croft copies every `.h` and `.inc` in the folder of a file it builds",
        ),
        (
            None,
            "\"../platform/beep.a65\"",
            "assembly file `../platform/beep.a65` needs to end in `.s`, `.S` or `.asm`, the endings a target's `cc` hands to its assembler: rename it",
        ),
        (
            None,
            "\"../platform/my beep.s\"",
            "assembly file `../platform/my beep.s` needs a name of ASCII letters, digits, `_`, `-` and `.`, not starting with `-` or `.`, such as `platform/desktop.s`",
        ),
        (
            None,
            "\"../../outside.s\"",
            "assembly file `../../outside.s` isn't inside the project: an adapter's assembly files must be, so they go wherever the project does. The path is read from the folder of `game/sound.croft`, the file the adapter is in",
        ),
        (
            None,
            "\"../platform/missing.s\"",
            "assembly file `platform/missing.s` doesn't exist: `../platform/missing.s` is read from the folder of `game/sound.croft`, the file the adapter is in",
        ),
        (
            None,
            "\"../platform/program.s\"",
            "assembly file `../platform/program.s` has the same name as Croft's own `program.c`, and both would build to `program.o` in each target's folder: rename it",
        ),
        (
            None,
            "\"../platform/Croft_Runtime.asm\"",
            "assembly file `../platform/Croft_Runtime.asm` has the same name as Croft's own `croft_runtime.c`, and both would build to `croft_runtime.o` in each target's folder: rename it",
        ),
    ];

    let files = [
        "platform/beep.s",
        "platform/beep.S",
        "platform/beep.asm",
        "platform/beep.h",
        "platform/program.s",
        "platform/Croft_Runtime.asm",
    ];

    for (native, assembly, message) in cases {
        let errors = sound("wrongly", &files, native, assembly).errors();

        assert_eq!(errors, [message], "{native:?} {assembly}");
    }
}
