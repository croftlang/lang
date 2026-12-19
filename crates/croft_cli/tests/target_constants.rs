//! Constants a target sets in `[target.<name>.constants]`: `croft check`
//! checks the program again for each target that sets any, a call that
//! only breaks on one target is reported there alone, and `croft compile`
//! writes each target's values into its `program.h`. A target can raise a
//! constant past the code's value, and builds checking only its own
//! values. A package's exported constant is set with its package and
//! context in front.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A screen whose last column is worked out from its width, drawn on at
/// the column given in `{column}`.
const SCREEN: &str = "context Screen {
  export { COLUMNS, LAST_COLUMN, Draw }

  const COLUMNS: Int where Range(1, 40) = 40
  const LAST_COLUMN: Int = COLUMNS - 1

  fn draw(column: Int where Range(0, LAST_COLUMN)): Int = column

  service Draw {
    fn run(): Int = draw({column})
  }
}
";

/// Two targets with screens of their own: `spectrum` 32 columns wide and
/// `amstrad` 36, and `desktop`, which keeps the 40 in the code.
const TARGETS: &str = "[package]
name = \"screen\"

[target.desktop]
main = \"Draw.run\"

[target.spectrum]
main = \"Draw.run\"

[target.spectrum.constants]
COLUMNS = 32

[target.amstrad]
main = \"Draw.run\"

[target.amstrad.constants]
COLUMNS = 36
";

/// Writes `files` to a fresh folder called `name`.
fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "croft_cli_target_constants_{name}_{}",
        std::process::id()
    ));

    fs::remove_dir_all(&folder).ok();

    for (file, text) in files {
        let path = folder.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    folder
}

/// The screen drawn on at `column`, with `TARGETS`.
fn screen(name: &str, column: u32) -> PathBuf {
    let source = SCREEN.replace("{column}", &column.to_string());

    project(name, &[("main.croft", &source), ("croft.toml", TARGETS)])
}

/// Runs `croft` with `arguments` in `folder`.
fn croft(folder: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_croft"))
        .args(arguments)
        .current_dir(folder)
        .output()
        .expect("croft runs")
}

/// The line of each error a command printed.
fn error_lines(output: &Output) -> Vec<String> {
    (String::from_utf8_lossy(&output.stderr).lines())
        .filter(|line| line.contains("error: "))
        .map(str::to_string)
        .collect()
}

#[test]
fn check_without_a_target_checks_each_targets_constants() {
    let folder = screen("each", 34);
    let output = croft(&folder, &["check"]);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        error_lines(&output),
        ["./main.croft:10:26: error: on target `spectrum`, `draw` is given `34` for `column`, which breaks `Range(0, LAST_COLUMN)`, and `LAST_COLUMN` is 31 there"]
    );
}

#[test]
fn check_with_a_target_checks_that_ones_constants() {
    let folder = screen("one", 34);

    assert!(croft(&folder, &["check", "--target", "amstrad"])
        .status
        .success());
    assert!(croft(&folder, &["check", "--target", "desktop"])
        .status
        .success());
    assert_eq!(
        croft(&folder, &["check", "--target", "spectrum"])
            .status
            .code(),
        Some(1)
    );
}

#[test]
fn compile_writes_each_targets_values_into_program_h() {
    let folder = screen("program_h", 30);

    for (target, columns, last) in [
        ("desktop", 40, 39),
        ("spectrum", 32, 31),
        ("amstrad", 36, 35),
    ] {
        let output = croft(&folder, &["compile", "--target", target]);
        assert!(output.status.success(), "{:?}", error_lines(&output));

        let header =
            fs::read_to_string(folder.join(format!("target/croft/{target}/program.h"))).unwrap();

        assert!(
            header.contains(&format!("#define Screen_COLUMNS ({columns}L)")),
            "{header}"
        );
        assert!(
            header.contains(&format!("#define Screen_LAST_COLUMN ({last}L)")),
            "{header}"
        );
    }
}

#[test]
fn compile_stops_on_a_call_the_target_breaks() {
    let folder = screen("compile", 34);
    let output = croft(&folder, &["compile", "--target", "spectrum"]);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("on target `spectrum`"),
        "{:?}",
        error_lines(&output)
    );
}

/// A screen 40 columns wide in the code, drawn on at column 64, with a
/// `wide` target that raises it to 80 and `desktop`, which keeps the 40.
const RAISED: [(&str, &str); 2] = [
    (
        "main.croft",
        "context Screen {
  export { COLUMNS, Draw }

  const COLUMNS: Int where Range(1, 80) = 40

  fn draw(column: Int where Range(0, COLUMNS)): Int = column

  service Draw {
    fn run(): Int = draw(64)
  }
}
",
    ),
    (
        "croft.toml",
        "[package]
name = \"screen\"

[target.desktop]
main = \"Draw.run\"

[target.wide]
main = \"Draw.run\"

[target.wide.constants]
COLUMNS = 80
",
    ),
];

#[test]
fn a_target_that_raises_a_constant_checks_only_its_own_values() {
    let folder = project("raised", &RAISED);

    let output = croft(&folder, &["compile", "--target", "wide"]);
    assert!(output.status.success(), "{:?}", error_lines(&output));
    assert!(croft(&folder, &["check", "--target", "wide"])
        .status
        .success());

    let output = croft(&folder, &["check"]);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        error_lines(&output),
        ["./main.croft:9:26: error: on target `desktop`, `draw` is given `64` for `column`, which breaks `Range(0, COLUMNS)`"]
    );
}

/// A package, `air`, whose `Screen` exports its width.
const AIR: [(&str, &str); 2] = [
    (
        "air/croft.toml",
        "[package]\nname = \"air\"\nversion = \"0.1.0\"\n",
    ),
    (
        "air/screen.croft",
        "context Screen {\n  export { COLUMNS, LAST_COLUMN, draw }\n\n  const COLUMNS: Int = 40\n  const LAST_COLUMN: Int = COLUMNS - 1\n\n  fn draw(column: Int where Range(0, LAST_COLUMN)): Int = column\n}\n",
    ),
];

/// A game drawing at column 35 with `air`.
const GAME: &str = "context Game {
  import { draw } from Air.Screen
  export { Play }

  service Play {
    fn run(): Int = draw(35)
  }
}
";

/// The game's croft.toml, setting `name` to 32 on `spectrum`.
fn game_manifest(name: &str) -> String {
    format!("[package]\nname = \"game\"\n\n[dependencies]\nair = {{ path = \"../air\" }}\n\n[target.desktop]\nmain = \"Play.run\"\n\n[target.spectrum]\nmain = \"Play.run\"\n\n[target.spectrum.constants]\n{name} = 32\n")
}

/// The game and `air` beside it, with `name` set on `spectrum`.
fn game(folder: &str, name: &str) -> PathBuf {
    let manifest = game_manifest(name);
    let mut files = AIR.to_vec();
    files.push(("game/game.croft", GAME));
    files.push(("game/croft.toml", &manifest));

    project(folder, &files).join("game")
}

#[test]
fn sets_a_packages_constant_by_its_full_name() {
    let folder = game("package", "\"Air.Screen.COLUMNS\"");
    let output = croft(&folder, &["check"]);

    assert_eq!(
        error_lines(&output),
        ["./game.croft:6:26: error: on target `spectrum`, `draw` is given `35` for `column`, which breaks `Range(0, LAST_COLUMN)`, and `LAST_COLUMN` is 31 there"]
    );
}

#[test]
fn a_packages_constant_by_its_bare_name_says_its_full_name() {
    let folder = game("bare", "COLUMNS");
    let output = croft(&folder, &["check"]);

    assert_eq!(
        error_lines(&output),
        ["./croft.toml:14:1: error: [target.spectrum.constants] sets `COLUMNS`, but no context exports a constant by that name. Did you mean `\"Air.Screen.COLUMNS\"`?"]
    );
}
