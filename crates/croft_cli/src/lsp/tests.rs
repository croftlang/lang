//! The server's answers for the snake fixture, as an editor would ask.

use std::path::{Path, PathBuf};

use super::lookup::{self, Found};
use super::session::{ProjectState, Session};

/// The folder of the snake fixture.
fn snake() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/snake")
}

/// Checks the snake fixture with `file` changed to `text` when given.
fn checked(file: &str, text: Option<&str>) -> (Session, PathBuf) {
    let root = snake().canonicalize().expect("the example exists");
    let path = root.join(file);
    let mut session = Session::new(Some(root));

    if let Some(text) = text {
        session.open(path.clone(), text.to_string());
    }

    session.refresh(&path).expect("the project loads");

    (session, path)
}

/// What is under the first `word` on the first line containing `line`.
fn found_at<'a>(state: &'a ProjectState, path: &Path, line: &str, word: &str) -> Option<Found<'a>> {
    let file = state.file_at(path)?;

    let (index, text) = file
        .text
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains(line))?;

    let column = text.find(word)? as u32 + 2;

    lookup::find_at(state, file.id, index as u32 + 1, column)
}

#[test]
fn hover_shows_a_functions_signature_and_doc() {
    let (session, path) = checked("snake/game.croft", None);
    let state = session.project_for(&path).expect("checked");
    let found =
        found_at(state, &path, "let moved = move(game.snake)?", "move(").expect("move is found");
    let hover = lookup::hover(state, &found).expect("a hover");

    assert!(
        hover.contains("fn move(snake: Snake): Result<Snake, Crash>"),
        "{hover}"
    );

    assert!(hover.contains("Moves the snake one cell"), "{hover}");

    let (span, _) = lookup::definition(state, &found).expect("a definition");
    let file = state.file(span.source).expect("a project file");
    assert!(file.path.ends_with("snake/snake.croft"));
}

#[test]
fn hover_shows_a_named_signature_with_its_decorators() {
    let original = std::fs::read_to_string(snake().join("snake/game.croft")).unwrap();
    let text = format!(
        "{original}\n// Counts something up.\n@export, @io\nsignature Ticker(count: Int): Int\n\n\
         fn ticked(ticker: Ticker): Int {{\n  1\n}}\n"
    );
    let (session, path) = checked("snake/game.croft", Some(&text));
    let state = session.project_for(&path).expect("checked");
    let hover = hover_at(state, &path, "fn ticked(ticker: Ticker)", "Ticker");

    assert!(
        hover.starts_with("```croft\n@io\nsignature Ticker(count: Int): Int\n```"),
        "{hover}"
    );
    assert!(hover.contains("Counts something up."), "{hover}");

    let hover = hover_at(state, &path, "signature Ticker", "Ticker");
    assert!(
        hover.contains("signature Ticker(count: Int): Int"),
        "{hover}"
    );
}

#[test]
fn a_called_port_goes_to_its_port() {
    let (session, path) = checked("snake/play.croft", None);
    let state = session.project_for(&path).expect("checked");
    let found = found_at(state, &path, "let key = pressed()", "pressed").expect("pressed is found");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    let file = state.file(span.source).expect("a project file");
    assert!(file.path.ends_with("snake/ports.croft"));
}

#[test]
fn an_io_function_shows_its_decorator() {
    let (session, path) = checked("snake/play.croft", None);
    let state = session.project_for(&path).expect("checked");
    let hover = hover_at(state, &path, "fn draw(game: Game)", "draw");
    assert!(hover.starts_with("```croft\n@io\nfn draw"), "{hover}");

    let hover = hover_at(state, &path, "game = with_food(game)", "with_food");
    assert!(hover.contains("fn with_food("), "{hover}");
}

/// An `@extern` function shows its decorator, since it says C outside the
/// program calls it, while `@export` is left out.
#[test]
fn an_extern_function_shows_its_decorator() {
    let worker = "module worker\n\n@export\n@extern\nfn add(a: Int, b: Int): Int {\n  a + b\n}\n\nfn main() {\n  let sum = add(1, 2)\n}\n";

    let (session, folder) = scratch("extern", &[("worker.croft", worker)]);
    let path = folder.0.join("worker.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "  let sum = add(1, 2)", "add");
    assert!(hover.starts_with("```croft\n@extern\nfn add("), "{hover}");
}

#[test]
fn a_function_goes_to_itself() {
    let (session, path) = checked("snake/play.croft", None);
    let state = session.project_for(&path).expect("checked");
    let line = "fn main() {";

    let hover = hover_at(state, &path, line, "main");
    assert!(hover.contains("fn main()"), "{hover}");

    let found = found_at(state, &path, line, "main").expect("found");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    assert_eq!(span.line, path_line(&path, "fn main("));
}

/// The line, counted from 1, of the first line of `path` that contains `text`.
fn path_line(path: &Path, text: &str) -> u32 {
    let source = std::fs::read_to_string(path).unwrap();
    let index = source.lines().position(|l| l.contains(text)).unwrap();
    index as u32 + 1
}

#[test]
fn a_file_that_stops_parsing_keeps_its_last_tree() {
    let (mut session, path) = checked("snake/play.croft", None);
    let broken = std::fs::read_to_string(&path).unwrap() + "\nfn broken(";
    session.open(path.clone(), broken);
    session.refresh(&path).expect("the project loads");

    let state = session.project_for(&path).expect("checked");
    assert_eq!(state.diagnostics.len(), 1, "only the syntax error");

    let found = found_at(state, &path, "game = with_food(game)", "with_food");
    assert!(found.is_some(), "with_food is still found");
}

#[test]
fn errors_point_at_the_file_they_are_in() {
    let original = std::fs::read_to_string(snake().join("snake/play.croft")).unwrap();
    let text = original.replace("steer_by(game, key)", "steer_by(gaem, key)");
    let (session, path) = checked("snake/play.croft", Some(&text));
    let state = session.project_for(&path).expect("checked");
    let file = state.file_at(&path).expect("play.croft is checked");

    let messages: Vec<_> = state
        .diagnostics
        .iter()
        .filter(|d| d.span.source == file.id)
        .map(|d| d.message.as_str())
        .collect();

    assert_eq!(messages, ["can't find `gaem` here"]);
}

/// The hover text for the first `word` on the first line containing `line`.
fn hover_at(state: &ProjectState, path: &Path, line: &str, word: &str) -> String {
    let found = found_at(state, path, line, word).unwrap_or_else(|| panic!("{word} is found"));
    lookup::hover(state, &found).expect("a hover")
}

/// The file where the first `word` on the first line containing `line` is declared.
fn definition_file(state: &ProjectState, path: &Path, line: &str, word: &str) -> PathBuf {
    let found = found_at(state, path, line, word).unwrap_or_else(|| panic!("{word} is found"));
    let (span, _) = lookup::definition(state, &found).expect("a definition");

    match state.file(span.source) {
        Some(file) => file.path.clone(),
        None => super::standard::path_of(span.source).expect("a standard file"),
    }
}

#[test]
fn fields_and_operations_after_a_dot() {
    let (session, path) = checked("snake/play.croft", None);
    let state = session.project_for(&path).expect("checked");
    let line = "over(\"Stopped\", game.score)";
    let hover = hover_at(state, &path, line, "score)");
    assert!(hover.contains("score: Int"), "{hover}");

    assert!(hover.contains("*A field of `Game` in `snake`*"), "{hover}");

    let file = definition_file(state, &path, line, "score)");
    assert!(file.ends_with("snake/game.croft"), "{file:?}");

    let line = "let key = pressed()";
    let hover = hover_at(state, &path, line, "pressed");
    assert!(hover.contains("fn pressed("), "{hover}");
    assert!(hover.contains("*A port in `snake`"), "{hover}");

    let file = definition_file(state, &path, line, "pressed");
    assert!(file.ends_with("snake/ports.croft"), "{file:?}");
}

#[test]
fn a_value_is_shown_with_what_it_holds() {
    let (session, path) = checked("snake/play.croft", None);
    let state = session.project_for(&path).expect("checked");
    let hover = hover_at(state, &path, "fn with_food(game: Game)", "Game)");

    assert!(hover.starts_with("```croft\nstruct Game {\n"), "{hover}");
    assert!(hover.contains("\n  snake: Snake\n"), "{hover}");
}

#[test]
fn a_field_where_it_is_declared() {
    let path = snake().canonicalize().unwrap().join("snake/game.croft");

    let (session, _) = checked("snake/game.croft", None);
    let state = session.project_for(&path).expect("checked");
    let hover = hover_at(state, &path, "score: Int &", "score");

    assert!(hover.contains("*A field of `Game` in `snake`*"), "{hover}");
}

#[test]
fn a_standard_declaration_opens_a_file_of_its_own() {
    let (session, path) = checked("snake/play.croft", None);
    let state = session.project_for(&path).expect("checked");
    let file = definition_file(
        state,
        &path,
        "import { between } from std.random",
        "between",
    );
    assert!(file.ends_with("std.random.croft"), "{file:?}");

    let text = std::fs::read_to_string(&file).expect("the file is written");
    assert!(text.contains("fn between("));
    assert!(super::standard::source_at(&file).is_some());
}

/// Another user can't plant or change the standard files: their folder is
/// a real folder of this user's, and nobody else can write in it.
#[cfg(unix)]
#[test]
fn the_standard_files_are_in_a_private_folder() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let (session, path) = checked("snake/play.croft", None);
    let state = session.project_for(&path).expect("checked");
    let file = definition_file(
        state,
        &path,
        "import { between } from std.random",
        "between",
    );
    let folder = file.parent().expect("a folder");
    let metadata = std::fs::symlink_metadata(folder).expect("the folder is there");

    assert!(metadata.is_dir(), "{folder:?}");
    assert_eq!(metadata.permissions().mode() & 0o777, 0o700, "{folder:?}");

    let mine = std::fs::metadata(std::env::current_exe().unwrap()).unwrap();
    assert_eq!(metadata.uid(), mine.uid(), "{folder:?}");

    let shared = std::env::temp_dir().join(format!("croft-{}-standard", env!("CARGO_PKG_VERSION")));
    assert_ne!(folder, shared);
}

/// What is offered at the end of `typed`, written on a new line after
/// `after` in `file`.
fn completions_in(file: &str, after: &str, typed: &str) -> Vec<String> {
    let original = std::fs::read_to_string(snake().join(file)).unwrap();
    let text = original.replacen(after, &format!("{after}\n    {typed}"), 1);
    // The file parsed when it was opened, before the typing began.
    let (mut session, path) = checked(file, None);
    session.open(path.clone(), text.clone());
    session.refresh(&path).expect("the project loads");

    let state = session.project_for(&path).expect("checked");
    let checked_file = state.file_at(&path).expect("the file is checked");

    let index = text
        .lines()
        .position(|l| l == format!("    {typed}"))
        .unwrap();

    let column = typed.chars().count() as u32 + 5;

    super::completion::complete(state, checked_file.id, &text, index as u32 + 1, column)
        .into_iter()
        .map(|item| item.label)
        .collect()
}

/// What is offered at the end of `typed`, written on a new line after
/// `after` in the game loop.
fn completions(after: &str, typed: &str) -> Vec<String> {
    completions_in("snake/play.croft", after, typed)
}

/// Another module is offered only what a module exports.
#[test]
fn offers_only_what_a_module_exports() {
    let offered = completions_in(
        "platform/fixed_random.croft",
        "let next = numbers.first().unwrap_or(low)",
        "snake.",
    );

    for name in ["clear", "pressed", "Key", "Tile"] {
        assert!(offered.iter().any(|o| o == name), "{name} in {offered:?}");
    }

    assert!(!offered.iter().any(|o| o == "with_food"), "{offered:?}");
}

#[test]
fn completes_what_comes_after_a_dot() {
    let after = "let key = pressed()";
    let offered = completions(after, "game.");

    for name in ["snake", "food", "score"] {
        assert!(offered.iter().any(|o| o == name), "{name} in {offered:?}");
    }

    let offered = completions(after, "game.snake.hea");
    assert!(offered.iter().any(|o| o == "heading"), "{offered:?}");

    let offered = completions(after, "Key.");
    assert_eq!(offered, ["Nothing", "Up", "Down", "Left", "Right", "Quit"]);
}

#[test]
fn completes_names_in_scope() {
    let offered = completions("let key = pressed()", "ga");

    for name in [
        "game", "key", "pressed", "over", "new_game", "Game", "let", "match", "Some",
    ] {
        assert!(offered.iter().any(|o| o == name), "{name} in {offered:?}");
    }
}

#[test]
fn offers_only_the_words_the_parser_reads() {
    let offered = completions("let key = pressed()", "");

    for word in [
        "from",
        "as",
        "for",
        "in",
        "when",
        "error",
        "channel",
        "signature",
    ] {
        assert!(offered.iter().any(|o| o == word), "{word} in {offered:?}");
    }

    for word in [
        "domain", "target", "private", "on", "contexts", "uses", "include",
    ] {
        assert!(!offered.iter().any(|o| o == word), "{word} in {offered:?}");
    }
}

#[test]
fn a_context_shows_what_it_exports_and_goes_to_its_declaration() {
    let (session, path) = checked("platform/text_screen.croft", None);
    let state = session.project_for(&path).expect("checked");
    let line = "import { Tile } from snake";

    let hover = hover_at(state, &path, line, "snake");
    assert!(hover.starts_with("```croft\nmodule snake\n"), "{hover}");
    assert!(hover.contains("Game"), "{hover}");
    assert!(hover.contains("*A module*"), "{hover}");

    let file = definition_file(state, &path, line, "snake");
    assert!(file.starts_with(snake().canonicalize().unwrap().join("snake")));
}

#[test]
fn a_built_in_port_is_shown_as_if_declared() {
    let text = std::fs::read_to_string(snake().join("snake/play.croft")).unwrap();

    let text = text
        .replace(
            "import { between } from std.random\n",
            "import { between } from std.random\nimport { print } from std.console\n",
        )
        .replace("  show()\n", "  show()\n  print(\"done\")\n");

    let (session, path) = checked("snake/play.croft", Some(&text));
    let state = session.project_for(&path).expect("checked");

    let line = "import { print } from std.console";
    let hover = hover_at(state, &path, line, "print");

    assert!(hover.contains("fn print(text: String): Unit"), "{hover}");
    assert!(
        hover.contains("Prints the text to whoever runs the program and starts a new line."),
        "{hover}"
    );
    assert!(hover.contains("in `std.console`*"), "{hover}");

    let file = definition_file(state, &path, line, "print");
    assert!(file.ends_with("std.console.croft"), "{}", file.display());

    let hover = hover_at(state, &path, "print(\"done\")", "print");
    assert!(hover.contains("fn print(text: String): Unit"), "{hover}");
}

#[test]
fn a_built_in_constraint_or_function_says_what_it_does() {
    let (session, path) = checked("snake/snake.croft", None);
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "body: List<Position> & Length", "Length");
    assert!(
        hover.contains(
            "@constraint\nfn Length(items: String or List<T>, low: Int, high: Int): Bool"
        ),
        "{hover}"
    );
    assert!(
        hover.contains("with one argument, means exactly 4"),
        "{hover}"
    );
    assert!(hover.contains("*Built in: it needs no import*"), "{hover}");

    let hover = hover_at(state, &path, "growing: Int & Range(0, 9)", "Range");
    assert!(
        hover.contains("@constraint\nfn Range(number: Number, low: Number, high: Number): Bool"),
        "{hover}"
    );

    let (session, path) = checked("snake/grid.croft", None);
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "Some(Position { column, row })", "Some");
    assert!(hover.contains("fn Some(value: T): Option<T>"), "{hover}");

    let found = found_at(state, &path, "column: Int & Range", "Range").expect("found");
    assert!(lookup::definition(state, &found).is_none());
}

#[test]
fn a_core_type_says_what_it_is() {
    let (session, path) = checked("snake/ports.croft", None);
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "fn over(message: String", "String");
    assert!(hover.starts_with("```croft\nString\n```"), "{hover}");
    assert!(
        hover.contains("A string with a `Length` holds that many"),
        "{hover}"
    );
    assert!(hover.contains("*Built in: it needs no import*"), "{hover}");

    let (session, path) = checked("snake/grid.croft", None);
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "column: Int & Range", "Int");
    assert!(
        hover.contains("A whole number of at least 32 bits."),
        "{hover}"
    );

    let line = "fn next_to(position: Position, direction: Direction): Option<Position>";
    let hover = hover_at(state, &path, line, "Option");
    assert!(hover.contains("`Some(value)` or `None`"), "{hover}");

    let (session, path) = checked("snake/snake.croft", None);
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "body: List<Position>", "List");
    assert!(hover.starts_with("```croft\nList<T>\n```"), "{hover}");

    // The type an argument names is still its own declaration.
    let hover = hover_at(state, &path, "body: List<Position>", "Position>");
    assert!(hover.contains("struct Position {"), "{hover}");
}

#[test]
fn some_and_none_in_a_match_say_what_they_are() {
    let (session, path) = checked("snake/game.croft", None);
    let state = session.project_for(&path).expect("checked");

    // The patterns.
    let hover = hover_at(state, &path, "Some(spot) -> spot", "Some(spot)");
    assert!(hover.contains("fn Some(value: T): Option<T>"), "{hover}");

    let hover = hover_at(state, &path, "None -> false", "None");
    assert!(hover.contains("An `Option` that holds nothing."), "{hover}");

    // The values.
    let (session, path) = checked("snake/grid.croft", None);
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "Some(Position { column, row })", "Some");
    assert!(hover.contains("fn Some(value: T): Option<T>"), "{hover}");

    let file = state.file_at(&path).expect("open");

    let (index, line) = (file.text.lines().enumerate())
        .find(|(_, l)| l.trim() == "None")
        .expect("the line");

    let column = line.find("None").expect("None") as u32 + 2;
    let found = lookup::find_at(state, file.id, index as u32 + 1, column).expect("found");
    let hover = lookup::hover(state, &found).expect("a hover");
    assert!(hover.contains("An `Option` that holds nothing."), "{hover}");
}

#[test]
fn an_error_named_inside_err_goes_to_the_error() {
    let (session, path) = checked("snake/play.croft", None);
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "Err(HitWall { at })", "HitWall");
    assert!(hover.contains("error HitWall {"), "{hover}");

    let hover = hover_at(state, &path, "Err(HitWall { at })", "Err");
    assert!(hover.contains("fn Err(error: E): Result<T, E>"), "{hover}");

    let file = definition_file(state, &path, "Err(HitWall { at })", "HitWall");
    assert!(file.ends_with("snake/snake.croft"), "{}", file.display());
}

#[test]
fn a_built_in_method_shows_what_it_takes_and_does() {
    let original = std::fs::read_to_string(snake().join("snake/game.croft")).unwrap();
    let text = original
        + "\nfn rows(game: Game): Option<Int> { game.snake.body.first().map(cell -> cell.row) }\n";

    let (session, path) = checked("snake/game.croft", Some(&text));
    let state = session.project_for(&path).expect("checked");
    let hover = hover_at(
        state,
        &path,
        "if game.snake.body.contains(position)",
        "contains",
    );

    assert!(
        hover.contains("fn contains(item: Position): Bool"),
        "{hover}"
    );
    assert!(hover.contains("*A method of `List<Position>`*"), "{hover}");

    // What a lambda gives back is filled in from the call.
    let hover = hover_at(state, &path, "body.first().map(cell", "map");
    assert!(
        hover.contains("fn map(change: Position -> Int): Option<Int>"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "body.first().map(cell", "first");
    assert!(hover.contains("fn first(): Option<Position>"), "{hover}");
}

#[test]
fn a_method_from_a_standard_context_says_so() {
    let text = "module words\n    import { split } from std.text\n\n    \
                fn words(line: String): List<String> { line.split(\" \") }\n";

    let folder = std::env::temp_dir().join(format!("croft-lsp-standard-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("words.croft");
    std::fs::write(&path, text).unwrap();

    let mut session = Session::new(Some(folder.clone()));
    session.refresh(&path).expect("the project loads");
    let state = session.project_for(&path).expect("checked");
    let hover = hover_at(state, &path, "line.split", "split");
    let _ = std::fs::remove_dir_all(&folder);

    assert!(
        hover.contains("fn split(separator: String): List<String>"),
        "{hover}"
    );
    assert!(
        hover.contains("*A method of `String`, from `std.text`*"),
        "{hover}"
    );
}

/// A mistake in `croft.toml` leaves the bodies checked, so what's in them
/// still has a hover.
#[test]
fn hovers_in_bodies_when_croft_toml_is_wrong() {
    let toml = std::fs::read_to_string(snake().join("croft.toml")).unwrap();
    let broken = toml.replace("snake.pressed = \"scripted_controls.pressed\"\n", "");
    assert_ne!(toml, broken);

    let root = snake().canonicalize().unwrap();
    let path = root.join("snake/play.croft");
    let mut session = Session::new(Some(root.clone()));
    session.open(root.join("croft.toml"), broken);
    session.refresh(&path).expect("the project loads");

    let state = session.project_for(&path).expect("checked");
    let messages: Vec<&str> = (state.diagnostics.iter())
        .map(|d| d.message.as_str())
        .collect();
    assert!(
        messages
            .iter()
            .any(|m| m.contains("doesn't say what fills port `snake.pressed`")),
        "{messages:?}"
    );

    let hover = hover_at(state, &path, "let key = pressed()", "pressed");
    assert!(hover.contains("fn pressed("), "{hover}");
    assert!(hover.contains("*A port in `snake`"), "{hover}");
}

/// A target that still sets `checks`, which has been removed, shows the
/// error in croft.toml at the key, as `croft check` reports it.
#[test]
fn shows_the_removed_checks_setting_in_croft_toml() {
    let manifest = "[package]\nname = \"probe\"\n\n[target.desktop]\nchecks = false\n";
    let (session, folder) = scratch(
        "removed-checks",
        &[("probe.croft", PROBE), ("croft.toml", manifest)],
    );
    let path = folder.0.join("probe.croft");
    let state = session.project_for(&path).expect("checked");
    let manifest = state
        .file_at(&folder.0.join("croft.toml"))
        .expect("croft.toml");

    let found: Vec<(u32, u32, &str)> = (state.diagnostics.iter())
        .filter(|diagnostic| diagnostic.span.source == manifest.id)
        .map(|d| (d.span.line, d.span.column, d.message.as_str()))
        .collect();

    assert_eq!(
        found,
        vec![(
            5,
            1,
            "`checks` under `[target.desktop]` has been removed: Croft always checks its \
             constraints at run time where it can't at compile time, so delete this line"
        )]
    );
}

#[test]
fn completes_built_in_methods_with_their_signature_and_doc() {
    let original = std::fs::read_to_string(snake().join("snake/play.croft")).unwrap();
    let after = "let key = pressed()";
    let typed = "words.";
    let named = original.replacen(after, &format!("{after}\n    let words = \"snake\""), 1);
    let text = named.replacen(
        "let words = \"snake\"",
        &format!("let words = \"snake\"\n    {typed}"),
        1,
    );

    // The file parsed with `words` in it, before the typing began.
    let (mut session, path) = checked("snake/play.croft", Some(&named));
    session.open(path.clone(), text.clone());
    session.refresh(&path).expect("the project loads");

    let state = session.project_for(&path).expect("checked");
    let file = state.file_at(&path).expect("play.croft is checked");
    let index = text
        .lines()
        .position(|l| l == format!("    {typed}"))
        .unwrap();
    let column = typed.chars().count() as u32 + 5;
    let items = super::completion::complete(state, file.id, &text, index as u32 + 1, column);

    let pad = items
        .iter()
        .find(|item| item.label == "pad_left")
        .expect("pad_left");
    assert_eq!(
        pad.detail.as_deref(),
        Some("fn pad_left(width: Int, fill: String): String")
    );

    let Some(lsp_types::Documentation::MarkupContent(doc)) = &pad.documentation else {
        panic!("a doc");
    };

    assert!(doc.value.contains("`fill`, over and over"), "{}", doc.value);

    // A method that takes nothing goes in with its brackets.
    let length = items
        .iter()
        .find(|item| item.label == "length")
        .expect("length");
    assert_eq!(length.detail.as_deref(), Some("fn length(): Int"));
    assert_eq!(length.insert_text.as_deref(), Some("length()"));
    assert_eq!(pad.insert_text, None);
}

#[test]
fn completes_after_a_method_that_takes_nothing() {
    let offered = completions("let key = pressed()", "game.snake.body.first().");

    for name in ["is_some", "map", "unwrap_or"] {
        assert!(offered.iter().any(|o| o == name), "{name} in {offered:?}");
    }
}

/// The signature help for `typed`, written as a line of its own in
/// `with_food`, with the cursor at its `|`.
fn signature_at(typed: &str) -> Option<lsp_types::SignatureHelp> {
    let original = std::fs::read_to_string(snake().join("snake/play.croft")).unwrap();
    let after = "fn with_food(game: Game): Game {";
    let line = typed.replace('|', "");
    let text = original.replacen(after, &format!("{after}\n    {line}"), 1);
    let (mut session, path) = checked("snake/play.croft", None);
    session.open(path.clone(), text.clone());
    session.refresh(&path).expect("the project loads");

    let index = text
        .lines()
        .position(|l| l == format!("    {line}"))
        .unwrap();
    let column = typed.find('|').unwrap() as u32 + 5;

    super::signature::help(&mut session, &path, index as u32 + 1, column)
}

/// The label of the one signature, and the parameter picked out.
fn shown(help: &lsp_types::SignatureHelp) -> (String, Option<String>) {
    let signature = &help.signatures[0];
    let parameters = signature.parameters.as_deref().unwrap_or_default();

    let active = help
        .active_parameter
        .map(|index| match parameters[index as usize].label {
            lsp_types::ParameterLabel::LabelOffsets([start, end]) => {
                signature.label[start as usize..end as usize].to_string()
            }
            lsp_types::ParameterLabel::Simple(ref label) => label.clone(),
        });

    (signature.label.clone(), active)
}

#[test]
fn shows_what_a_built_in_method_takes_while_it_is_typed() {
    // Neither of these parses yet.
    let help = signature_at("let n = [\"a\", \"b\"].fold(|").expect("a signature");
    assert_eq!(
        shown(&help),
        (
            "fn fold<A>(start: A, step: (A, String) -> A): A".to_string(),
            Some("start: A".to_string())
        )
    );

    let help = signature_at("let n = [\"a\", \"b\"].fold(0, (total, |").expect("a signature");
    assert_eq!(shown(&help).1.as_deref(), Some("step: (A, String) -> A"));

    let doc = match &help.signatures[0].documentation {
        Some(lsp_types::Documentation::MarkupContent(doc)) => doc.value.clone(),
        _ => String::new(),
    };

    assert!(doc.contains("Builds a total"), "{doc}");
}

#[test]
fn shows_what_a_declared_function_takes() {
    let help = signature_at("let t = tile_at(|").expect("a signature");
    assert_eq!(
        shown(&help),
        (
            "fn tile_at(game: Game, position: Position): Tile".to_string(),
            Some("game: Game".to_string())
        )
    );
}

#[test]
fn shows_nothing_outside_a_call() {
    assert_eq!(signature_at("let t = (1 + |"), None);
}

/// A declaration written with `@export` shows itself on hover, and a name
/// that uses it goes to it.
#[test]
fn an_exported_name_shows_and_goes_to_its_declaration() {
    let (session, path) = checked("snake/grid.croft", None);
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "struct Position {", "Position");
    assert!(hover.contains("struct Position {"), "{hover}");
    assert!(hover.contains("*A struct in `snake`*"), "{hover}");

    let hover = hover_at(state, &path, "fn next_to(", "next_to");
    assert!(hover.contains("fn next_to("), "{hover}");

    let file = definition_file(state, &path, "fn next_to(position: Position", "Position");
    assert!(file.ends_with("snake/grid.croft"), "{file:?}");

    let hover = hover_at(state, &path, "const COLUMNS", "COLUMNS");
    assert!(
        hover.contains("const COLUMNS: Int & Range(4, 40) = 10"),
        "{hover}"
    );
}

/// A project of `files`, each a path and its text, written with a
/// `croft.toml` to a folder of its own and checked. Gives the session and the folder, removed on drop.
fn scratch(name: &str, files: &[(&str, &str)]) -> (Session, ScratchFolder) {
    let folder = std::env::temp_dir().join(format!("croft-lsp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);

    // Without a `croft.toml`, each file would be a project of its own.
    let manifest = (
        "croft.toml",
        "[package]\nname = \"scratch\"\nversion = \"0.1.0\"\n",
    );

    let has_manifest = files.iter().any(|(path, _)| *path == "croft.toml");
    let manifest = (!has_manifest).then_some(&manifest);

    for (path, text) in files.iter().chain(manifest) {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    }

    let folder = ScratchFolder(folder.canonicalize().unwrap());
    let mut session = Session::new(Some(folder.0.clone()));
    let first = folder.0.join(files[0].0);
    session.refresh(&first).expect("the project loads");

    (session, folder)
}

/// A folder removed when the test ends.
struct ScratchFolder(PathBuf);

impl Drop for ScratchFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A header line names the context or service again in each of its files,
/// and each one shows what it names.
#[test]
fn a_header_line_shows_what_it_names() {
    let (session, path) = checked("platform/text_screen.croft", None);
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "module text_screen", "text_screen");
    assert!(hover.contains("*A module*"), "{hover}");

    let (session, folder) = scratch(
        "service-header",
        &[
            (
                "counter.croft",
                "module ledger\n\n// Counts.\n@io\nfn one(): Int { 1 }\n",
            ),
            ("more.croft", "module ledger\n@io\nfn two(): Int { 2 }\n"),
        ],
    );

    let path = folder.0.join("more.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "module ledger", "ledger");
    assert!(hover.contains("*A module*"), "{hover}");
}

/// A module of adapters split across files shows as a module from any
/// part, and its `let mut` goes to the file it's in.
#[test]
fn a_split_module_of_adapters_shows_every_part() {
    let (session, folder) = scratch(
        "adapter-module",
        &[
            (
                "clock.croft",
                "module time\n\n@export\n@port\nfn now(): Int\n\n@export\n@port\nfn later(): Int\n",
            ),
            (
                "fixed.croft",
                "// Always the same time.\nmodule frozen\n\nlet mut start: Int = 3\n\n@adapter(time.now)\nfn now(): Int { start }\n",
            ),
            (
                "more.croft",
                "module frozen\n\n@adapter(time.later)\nfn later(): Int { start + 1 }\n",
            ),
        ],
    );

    let path = folder.0.join("more.croft");
    let state = session.project_for(&path).expect("checked");
    assert!(
        state.analysis.diagnostics.is_empty(),
        "{:?}",
        state.analysis.diagnostics
    );

    let hover = hover_at(state, &path, "module frozen", "frozen");
    assert!(hover.contains("*A module*"), "{hover}");

    let hover = hover_at(state, &path, "start + 1", "start");
    assert!(hover.contains("start: Int"), "{hover}");

    let file = definition_file(state, &path, "start + 1", "start");
    assert!(file.ends_with("fixed.croft"), "{file:?}");
}

/// The fields a pattern names in braces, `Blocked { reason: why, at }`,
/// show the error's field and go to where it's declared.
#[test]
fn a_pattern_in_braces_shows_each_field() {
    let (session, folder) = scratch(
        "record-pattern",
        &[
            (
                "errors.croft",
                "module doors\n\n// Something's in the way.\nerror Blocked { reason: String & Length(0, 32), at: Int }\n",
            ),
            (
                "open.croft",
                "module doors\n\nfn open(): Result<Int, Blocked> { Ok(1) }\n\n\
                 fn tried(): Int {\n  match open() {\n    Ok(n) -> n\n    Err(Blocked { reason: why, at }) -> at + why.length()\n  }\n}\n",
            ),
        ],
    );

    let path = folder.0.join("open.croft");
    let state = session.project_for(&path).expect("checked");
    assert!(
        state.analysis.diagnostics.is_empty(),
        "{:?}",
        state.analysis.diagnostics
    );

    let line = "Err(Blocked { reason: why, at })";

    for word in ["reason", "at }"] {
        let hover = hover_at(state, &path, line, word);
        assert!(hover.contains("Blocked"), "{word}: {hover}");

        let file = definition_file(state, &path, line, word);
        assert!(file.ends_with("errors.croft"), "{word}: {file:?}");
    }

    let hover = hover_at(state, &path, line, "reason");
    assert!(hover.contains("reason: String"), "{hover}");

    let hover = hover_at(state, &path, line, "at }");
    assert!(hover.contains("at: Int"), "{hover}");
}

/// Names in `import { ... } from Std.Text` and the other built-in standard
/// contexts say what they are, as they do where they're used.
#[test]
fn a_standard_import_shows_what_it_provides() {
    let source = "module words\n    import { split, to_hex } from std.text\n    import { Map } from std.collections\n    import { max } from std.numbers\n\n    \
                  fn words(line: String): List<String> { line.split(\" \") }\n";

    let (session, folder) = scratch("standard-imports", &[("words.croft", source)]);
    let path = folder.0.join("words.croft");
    let state = session.project_for(&path).expect("checked");
    let line = "import { split, to_hex } from std.text";

    let hover = hover_at(state, &path, line, "split");
    assert!(
        hover.contains("fn split(separator: String): List<String>"),
        "{hover}"
    );
    assert!(
        hover.contains("*A method of `String`, from `std.text`*"),
        "{hover}"
    );

    // `to_hex` from `Std.Text` is `Int`'s, not `Bytes`'s, which is `Std.Encoding`'s.
    let hover = hover_at(state, &path, line, "to_hex");
    assert!(
        hover.contains("*A method of `Int`, from `std.text`*"),
        "{hover}"
    );
    assert!(!hover.contains("`Bytes`"), "{hover}");

    let hover = hover_at(state, &path, "import { Map }", "Map");
    assert!(hover.contains("Map<K, V>"), "{hover}");

    let hover = hover_at(state, &path, "import { max }", "max");
    assert!(hover.contains("max"), "{hover}");
}

/// What `set` changes, the alias a port is called by, and the alias of an
/// import each show what they name.
#[test]
fn set_targets_and_aliases_show_what_they_name() {
    let tally = "module ledger\n\n// Keeps a total.\n@export\n@port\nfn add(n: Int): Int\n\n@io\nfn total(): Int {\n  let mut sum: Int = 0\n  sum = add(1)\n  sum\n}\n";

    let checks = "module checks\nimport { add as tally } from ledger\n";

    let (session, folder) = scratch(
        "aliases",
        &[("ledger.croft", tally), ("checks.croft", checks)],
    );
    let path = folder.0.join("ledger.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "  sum = add(1)", "sum");
    assert!(hover.contains("sum: Int"), "{hover}");

    let path = folder.0.join("checks.croft");
    let hover = hover_at(state, &path, "add as tally", "tally");
    assert!(hover.contains("fn add(n: Int): Int"), "{hover}");
    assert!(hover.contains("Keeps a total."), "{hover}");
}

/// A Clinic project with an enum whose variant has fields, an error with
/// fields, and functions with a parameter on each line or all on one,
/// each given named arguments.
const CLINIC: &str = "module clinic

error WrongAnswer

// What a patient is given.
enum Remedy {
    Rest
    // Some pills to take.
    Pills(
        // How many.
        count: Int,
        label: String & Length(0, 32),
    )
}

// What's missing.
struct Shortfall {
    amount: Int
}

struct BedId: Int & Range(1, 9)

struct Bed {
    id: BedId
    sheets: Int
}

// Makes a bed.
fn open_bed(
    // The bed's number.
    id: BedId,
    sheets: Int,
): Bed { Bed { id, sheets } }

// How many pills a remedy gives.
fn pills_in(remedy: Remedy, extra: Int): Int {\n  match remedy {
      Remedy.Pills(count, label) -> count + extra
      Remedy.Rest -> extra\n  }
}

fn short(): Shortfall { Shortfall { amount: 2 } }

fn check(ok: Bool): Result<Unit, WrongAnswer> {
    if ok {
        Ok(Unit)
    }
    Err(WrongAnswer)
}

@io
fn run(): Result<Unit, WrongAnswer> {
    let remedy = Remedy.Pills(count: 2, label: \"pills\")
    check(pills_in(remedy: remedy, extra: 1) == 3 && pills_in(Remedy.Rest, 0) == 0)?
    let bed = open_bed(id: 1, sheets: 4)
    check(short().amount == 2)
}
";

/// The label of a named argument shows the parameter or field it fills,
/// as declared, and goes to it.
#[test]
fn a_named_argument_shows_what_it_fills() {
    let (session, folder) = scratch("named-arguments", &[("clinic.croft", CLINIC)]);
    let path = folder.0.join("clinic.croft");
    let state = session.project_for(&path).expect("checked");
    assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);

    // A variant's field.
    let line = "Remedy.Pills(count: 2";
    let hover = hover_at(state, &path, line, "count:");
    assert!(hover.contains("count: Int"), "{hover}");
    assert!(hover.contains("How many."), "{hover}");
    assert!(
        hover.contains("*A field of `Remedy.Pills` in `clinic`*"),
        "{hover}"
    );

    let found = found_at(state, &path, line, "label:").expect("label is found");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    assert_eq!(span.line, 12, "the field's line");

    // A function's parameter, on the function's own line.
    let line = "pills_in(remedy: remedy";
    let hover = hover_at(state, &path, line, "extra:");
    assert!(hover.contains("```croft\nextra: Int\n```"), "{hover}");
    assert!(
        hover.contains("*A parameter of `pills_in` in `clinic`*"),
        "{hover}"
    );
    assert!(!hover.contains("How many pills"), "{hover}");

    // A function's parameter, on a line of its own with its doc.
    let line = "open_bed(id: 1";
    let hover = hover_at(state, &path, line, "id:");
    assert!(hover.contains("id: BedId"), "{hover}");
    assert!(hover.contains("The bed's number."), "{hover}");
    assert!(
        hover.contains("*A parameter of `open_bed` in `clinic`*"),
        "{hover}"
    );

    let found = found_at(state, &path, line, "sheets:").expect("sheets is found");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    assert_eq!(span.line, 32, "the parameter's line");
}

/// A `/* */` comment directly above a declaration is its doc, the same as
/// `//` lines, shown without its stars.
#[test]
fn hover_shows_a_block_comment_as_doc() {
    let source = "/**
 * Pills and beds.
 */
module clinic

/*
 * How many pills a day.
 *
 * Never more than four.
 */
const MOST: Int = 4

/* Counts the pills. */
fn pills(/* each day */ days: Int): Int { days * MOST }
";

    let (session, folder) = scratch("block-comment-docs", &[("clinic.croft", source)]);
    let path = folder.0.join("clinic.croft");
    let state = session.project_for(&path).expect("checked");
    assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);

    let hover = hover_at(state, &path, "days * MOST", "MOST");
    assert!(
        hover.contains("How many pills a day.\n\nNever more than four."),
        "{hover}"
    );
    assert!(!hover.contains("/*"), "{hover}");

    let hover = hover_at(state, &path, "fn pills(", "pills");
    assert!(hover.contains("fn pills(days: Int): Int"), "{hover}");
    assert!(hover.contains("Counts the pills."), "{hover}");

    let hover = hover_at(state, &path, "module clinic", "clinic");
    assert!(hover.contains("Pills and beds."), "{hover}");
}

/// A constraint function's hover shows its decorator and says it's a
/// constraint function, where it's used in a type and where a body calls it.
#[test]
fn hover_shows_a_constraint_function() {
    let source = "module stock

// At least `low`.
@export
@constraint
fn AtLeast(value: Int, low: Int): Bool {
  value >= low
}

fn restock(count: Int & AtLeast(1)): Bool {
  AtLeast(count, 10)
}
";

    let (session, folder) = scratch("constraint-function", &[("stock.croft", source)]);
    let path = folder.0.join("stock.croft");
    let state = session.project_for(&path).expect("checked");
    assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);

    for line in ["count: Int & AtLeast(1)", "AtLeast(count, 10)"] {
        let hover = hover_at(state, &path, line, "AtLeast");

        assert!(
            hover.starts_with("```croft\n@constraint\nfn AtLeast(value: Int, low: Int): Bool\n```"),
            "{hover}"
        );
        assert!(hover.contains("At least `low`."), "{hover}");
        assert!(
            hover.contains("*A constraint function in `stock`*"),
            "{hover}"
        );
    }
}

/// A named argument to a constraint shows the parameter it gives a value
/// for: a declared constraint's as declared, and `Range`'s from the compiler.
#[test]
fn a_named_argument_to_a_constraint_shows_its_parameter() {
    let source = "module stock

@constraint
fn Between(number: Int, low: Int, high: Int): Bool { number >= low && number <= high }

struct Shelf {
    count: Int & Between(high: 9, low: 1)
    size: Int & Range(high: 99, low: 0)
}
";

    let (session, folder) = scratch("constraint-arguments", &[("stock.croft", source)]);
    let path = folder.0.join("stock.croft");
    let state = session.project_for(&path).expect("checked");
    assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);

    let line = "count: Int & Between(high: 9";
    let hover = hover_at(state, &path, line, "high:");
    assert!(hover.contains("```croft\nhigh: Int\n```"), "{hover}");
    assert!(
        hover.contains("*A parameter of `Between` in `stock`*"),
        "{hover}"
    );

    let found = found_at(state, &path, line, "low:").expect("low is found");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    assert_eq!(span.line, 4, "the constraint's line");

    let hover = hover_at(state, &path, "size: Int & Range(", "low:");
    assert!(hover.contains("```croft\nlow: Number\n```"), "{hover}");
    assert!(hover.contains("*A parameter of `Range`*"), "{hover}");
}

/// A function's parameter and a port operation's, named where they're given.
#[test]
fn a_named_argument_to_a_function_or_port_shows_its_parameter() {
    let source = "module ledger

@export
@port\nfn add(amount: Int): Int

fn grow(count: Int, by: Int): Int { count + by }

@io
fn run(): Int {
    let grown = grow(count: 1, by: 2)
    add(amount: grown)
}
";
    let tally =
        "module counting_tally\n\n@adapter(ledger.add)\nfn add(amount: Int): Int { amount }\n";

    let files = [("ledger.croft", source), ("tally.croft", tally)];
    let (session, folder) = scratch("function-arguments", &files);
    let path = folder.0.join("ledger.croft");
    let state = session.project_for(&path).expect("checked");
    assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);

    let hover = hover_at(state, &path, "grow(count: 1, by: 2)", "by:");
    assert!(hover.contains("```croft\nby: Int\n```"), "{hover}");
    assert!(
        hover.contains("*A parameter of `grow` in `ledger`*"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "add(amount: grown)", "amount:");
    assert!(hover.contains("```croft\namount: Int\n```"), "{hover}");
    assert!(
        hover.contains("*A parameter of `add` in `ledger`*"),
        "{hover}"
    );
}

/// A variant written after its enum shows the variant and goes to it.
#[test]
fn a_variant_after_its_enum_shows_the_variant() {
    let (session, folder) = scratch("variants-after-enums", &[("clinic.croft", CLINIC)]);
    let path = folder.0.join("clinic.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "let remedy = Remedy.Pills", "Pills");
    assert!(hover.contains("Some pills to take."), "{hover}");
    assert!(
        hover.contains("*A variant of `Remedy` in `clinic`*"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "let remedy = Remedy.Pills", "Remedy");
    assert!(hover.contains("enum Remedy"), "{hover}");

    let found = found_at(state, &path, "pills_in(Remedy.Rest, 0)", "Rest").expect("Rest");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    assert_eq!(span.line, 7, "the variant's line");
}

/// Each part of a name written in full shows what it names: the context,
/// the declaration, or the built-in type.
#[test]
fn each_part_of_a_qualified_name_shows_what_it_names() {
    let ledger = "module ledger

// Counts.
@export\n@io
fn one(): Int { 1 }
";

    let checks = "module checks

import { one } from ledger

fn missing(): Result<Int, std.files.FileError> { Err(std.files.FileError.NotFound) }

fn code(error: std.files.FileError): Int {\n  match error {
      std.files.FileError.NotFound -> 1
      _ -> 2\n  }
}

@io
fn sum(): Int { ledger.one() + one() }

fn priced(): std.collections.Map<String, std.numbers.Decimal<2>> { [\"tea\": 1.25] }
";

    let (session, folder) = scratch(
        "qualified-parts",
        &[("ledger.croft", ledger), ("checks.croft", checks)],
    );
    let path = folder.0.join("checks.croft");
    let state = session.project_for(&path).expect("checked");
    assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);

    let line = "fn sum(): Int { ledger.one() + one() }";
    let hover = hover_at(state, &path, line, "ledger");
    assert!(hover.contains("*A module*"), "{hover}");
    let file = definition_file(state, &path, line, "ledger");
    assert!(file.ends_with("ledger.croft"), "{file:?}");

    let hover = hover_at(state, &path, line, "one()");
    assert!(hover.contains("fn one(): Int"), "{hover}");

    let line = "    std.files.FileError.NotFound -> 1";
    let hover = hover_at(state, &path, line, "std");
    assert!(hover.contains("module std.files\n"), "{hover}");
    let hover = hover_at(state, &path, line, "files");
    assert!(hover.contains("module std.files\n"), "{hover}");

    let line = "{ Err(std.files.FileError.NotFound) }";
    let hover = hover_at(state, &path, line, "std.files.FileError.NotFound)");
    assert!(hover.contains("module std.files\n"), "{hover}");

    let line = "fn priced()";
    let hover = hover_at(state, &path, line, "std");
    assert!(hover.contains("std.collections"), "{hover}");
    let hover = hover_at(state, &path, line, "collections");
    assert!(hover.contains("std.collections"), "{hover}");
    let hover = hover_at(state, &path, line, "Map");
    assert!(hover.contains("Map<K, V>"), "{hover}");
    let hover = hover_at(state, &path, line, "Decimal");
    assert!(hover.contains("Decimal"), "{hover}");
    assert!(hover.contains("std.numbers"), "{hover}");
}

/// A variant's own name, where its enum declares it, shows the variant as it
/// does where it's used, and goes to itself.
#[test]
fn a_variant_where_it_is_declared_shows_the_variant() {
    let source = "module shop\n    @export\n    enum Direction { North, South }\n\n    enum Discount {\n        Plain\n        // Off by a share.\n        Sale(percent: Int & Range(1, 90))\n    }\n\n    \
                  fn first(): Discount { Discount.Plain }\n";

    let (session, folder) = scratch("variant-declarations", &[("shop.croft", source)]);
    let path = folder.0.join("shop.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "enum Direction", "South");
    assert!(
        hover.contains("*A variant of `Direction` in `shop`*"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "        Plain", "Plain");
    assert!(
        hover.contains("*A variant of `Discount` in `shop`*"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "Sale(percent", "Sale");
    assert!(
        hover.contains("Sale(percent: Int & Range(1, 90))"),
        "{hover}"
    );
    assert!(hover.contains("Off by a share."), "{hover}");

    let found = found_at(state, &path, "Sale(percent", "Sale").expect("found");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    assert_eq!((span.line, span.column), (8, 9));
}

/// A port's operations and their parameters, where they're declared.
#[test]
fn port_operations_and_parameters_where_they_are_declared() {
    let source = "module shop\n    struct ShelfId: Int & Range(1, 99)\n\n    \
                  struct Shelf {\n        id: ShelfId\n    }\n\n    \
                      // Finds a shelf.\n    @port\n        \
                  fn find(id: ShelfId): Option<Shelf>\n\n    \
                  @port\n        fn after(seconds: Int): Int\n";

    let (session, folder) = scratch("port-operations", &[("shop.croft", source)]);
    let path = folder.0.join("shop.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "fn find", "find");
    assert!(
        hover.contains("fn find(id: ShelfId): Option<Shelf>"),
        "{hover}"
    );
    assert!(hover.contains("Finds a shelf."), "{hover}");
    assert!(hover.contains("*A port in `shop`*"), "{hover}");

    let hover = hover_at(state, &path, "fn find", "id");
    assert!(hover.contains("id: ShelfId"), "{hover}");

    let hover = hover_at(state, &path, "fn after", "seconds");
    assert!(hover.contains("seconds: Int"), "{hover}");

    let found = found_at(state, &path, "fn find", "id").expect("found");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    assert_eq!((span.line, span.column), (10, 17));
}

/// The context after `from` in `calls` shows the context, as it does in an
/// `import`, and a parameter named again in a contract line shows the
/// parameter and goes to it.
#[test]
fn calls_from_and_contract_names_show_what_they_name() {
    let clinic = "module clinic\n\n    error Overdosed\n    @constraint\n    fn Overdose(mg: Int, most: Int): Bool { mg <= most }\n\n    @export\n    fn give(mg: Int & Overdose(4000) or Overdosed): Result<Int, Overdosed> { mg }\n";
    let source =
        "module ward\n import { FileError } from std.files\n@io\nfn run(): Unit {\n   Unit\n} \n";

    let (session, folder) = scratch(
        "calls-from",
        &[("clinic.croft", clinic), ("ward.croft", source)],
    );
    let path = folder.0.join("ward.croft");
    let clinic = folder.0.join("clinic.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "} from std.files", "std");
    assert!(hover.contains("FileError"), "{hover}");
    assert!(hover.contains("*A standard module*"), "{hover}");

    let hover = hover_at(state, &clinic, "mg: Int & Overdose(4000)", "mg");
    assert!(hover.contains("mg: Int"), "{hover}");

    let found = found_at(state, &clinic, "mg: Int & Overdose(4000)", "mg").expect("mg is found");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    assert_eq!((span.line, span.column), (8, 13));
}

/// `debug` and `debug_stop` show what they do, and completion offers them.
#[test]
fn debug_shows_what_it_does() {
    let source = "module ward\n    fn doubled(mg: Int): Int { debug(mg * 2) }\n    fn stopped(mg: Int): Int { debug_stop(mg) }\n";

    let (session, folder) = scratch("debug", &[("ward.croft", source)]);
    let path = folder.0.join("ward.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "debug(mg * 2)", "debug");
    assert!(hover.contains("fn debug(value: T): T"), "{hover}");
    assert!(hover.contains("error output"), "{hover}");

    let hover = hover_at(state, &path, "debug_stop(mg)", "debug_stop");
    assert!(hover.contains("fn debug_stop(value: T): T"), "{hover}");
}

/// Targets that keep `Note.tag` in different sizes: 64 characters on
/// `desktop` and `atari_st`, and 32 on `spectrum_48k`, which sets `TAG`.
/// Neither `desktop` nor `atari_st` names a compiler, so both are laid out
/// as this machine, while z88dk gives `spectrum_48k` 2-byte pointers.
const TARGETS: &str = "[package]\nname = \"notes\"\nversion = \"0.1.0\"\n\n\
                       [target.desktop]\nmain = \"notes.run\"\n\n\
                       [target.atari_st]\nmain = \"notes.run\"\n\n\
                       [target.spectrum_48k]\nmain = \"notes.run\"\ncc = \"zcc +zx\"\n\n\
                       [target.spectrum_48k.constants]\n\"notes.TAG\" = 32\n";

/// A program with sized fields, `let`s, parameters and results.
const NOTES: &str = "module notes\n\nimport { print } from std.console

struct Note {
  text: String & Length(0, 40)
  tag: String & Length(0, TAG)
  count: Int & Range(0, 200)
}

@export\nfn label(): String { \"Hi \" + \"there\" }

@export\nfn shout(words: String): String { words + \"!\" }

@io
fn run(): Unit {
  let greeting = \"Good evening\"
  let mut names: List<String> & Length(0, 12) = []
  names = names.add(greeting)
  let note = Note { text: \"a\", tag: \"b\", count: 3 }
  print(shout(greeting) + label())
  print(names.length().to_string() + note.tag)
  print(echo(greeting))
}

@io\nfn echo(text: String): String { text }
\n@export\nconst TAG: Int = 64\n";

/// Hovering a field shows what it holds, the bytes it takes and where its
/// size comes from on every target, one line when they agree, and what its
/// type takes in all.
#[test]
fn a_field_shows_its_size_on_every_target() {
    let (session, folder) = scratch(
        "field-sizes",
        &[("notes.croft", NOTES), ("croft.toml", TARGETS)],
    );
    let path = folder.0.join("notes.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "text: String &", "text");
    assert!(
        hover.contains("up to 40 characters, 44 bytes on desktop and atari_st, from your Length"),
        "{hover}"
    );
    assert!(
        hover.contains("up to 40 characters, 42 bytes on spectrum_48k, from your Length"),
        "{hover}"
    );
    assert!(
        hover.contains("Note takes 116 bytes on desktop and atari_st, 77 on spectrum_48k"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "tag: String", "tag");
    assert!(
        hover.contains("up to 64 characters, 68 bytes on desktop and atari_st, from your Length"),
        "{hover}"
    );
    assert!(
        hover.contains("up to 32 characters, 34 bytes on spectrum_48k, from your Length"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "count: Int", "count");
    assert!(
        hover.contains("1 byte, from your Range (every target)"),
        "{hover}"
    );

    // A field used after a value shows the same.
    let hover = hover_at(state, &path, "+ note.tag", "tag");
    assert!(
        hover.contains("up to 32 characters, 34 bytes on spectrum_48k, from your Length"),
        "{hover}"
    );
}

/// Hovering a `let`, a parameter or a function shows the size of the value,
/// the view a parameter is borrowed through, or the result.
#[test]
fn lets_parameters_and_results_show_their_sizes() {
    let (session, folder) = scratch(
        "value-sizes",
        &[("notes.croft", NOTES), ("croft.toml", TARGETS)],
    );
    let path = folder.0.join("notes.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "let greeting", "greeting");
    assert!(
        hover.contains("up to 12 characters, 16 bytes on desktop and atari_st, from the value"),
        "{hover}"
    );
    assert!(
        hover.contains("up to 12 characters, 14 bytes on spectrum_48k, from the value"),
        "{hover}"
    );

    // Where it's used shows the same as where it's declared.
    let hover = hover_at(state, &path, "shout(greeting)", "greeting");
    assert!(hover.contains("up to 12 characters, 14 bytes"), "{hover}");

    let hover = hover_at(state, &path, "let mut names", "names");
    assert!(
        hover.contains("12 items, 436 bytes on desktop and atari_st, from your Length"),
        "{hover}"
    );
    assert!(
        hover.contains("12 items, 410 bytes on spectrum_48k, from your Length"),
        "{hover}"
    );

    // An exported function's sizes are inferred like a private one's: every
    // call to it is in sight, whichever module makes it.
    let hover = hover_at(state, &path, "fn label()", "label");
    assert!(
        hover.contains("up to 8 characters, 12 bytes on desktop and atari_st, inferred size"),
        "{hover}"
    );
    assert!(
        hover.contains("up to 8 characters, 10 bytes on spectrum_48k, inferred size"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "shout(greeting)", "shout");
    assert!(
        hover.contains("up to 13 characters, 15 bytes on spectrum_48k, inferred size"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "fn shout(words", "words");
    assert!(
        hover.contains(
            "up to 12 characters, borrowed (16 bytes) on desktop and atari_st, inferred size"
        ),
        "{hover}"
    );

    // A private function's parameter and result are kept in their
    // inferred size: the longest any call passes, and what it gives back.
    let hover = hover_at(state, &path, "fn echo(text", "text");
    assert!(
        hover.contains(
            "up to 12 characters, borrowed (16 bytes) on desktop and atari_st, inferred size"
        ),
        "{hover}"
    );
    assert!(
        hover.contains("up to 12 characters, borrowed (4 bytes) on spectrum_48k, inferred size"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "fn echo(text", "echo");
    assert!(
        hover.contains("up to 12 characters, 16 bytes on desktop and atari_st, inferred size"),
        "{hover}"
    );
    assert!(
        hover.contains("up to 12 characters, 14 bytes on spectrum_48k, inferred size"),
        "{hover}"
    );
}

/// A target with no `cc` and no layout settings is sized as the machine
/// running Croft, so a 64-bit desktop's borrowed string is an 8-byte
/// pointer and its length, padded to 16 bytes.
#[cfg(target_pointer_width = "64")]
#[test]
fn a_desktop_is_sized_with_its_compilers_pointers() {
    let manifest = "[package]\nname = \"notes\"\nversion = \"0.1.0\"\n\n\
                    [target.desktop]\nmain = \"notes.run\"\n";
    let (session, folder) = scratch(
        "desktop-pointers",
        &[("notes.croft", NOTES), ("croft.toml", manifest)],
    );
    let path = folder.0.join("notes.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "fn shout(words", "words");
    assert!(
        hover.contains("up to 12 characters, borrowed (16 bytes), inferred size"),
        "{hover}"
    );
}

/// A project that doesn't check shows no sizes, since nothing can be
/// generated for it, but still shows the rest.
#[test]
fn a_project_with_errors_shows_no_sizes() {
    let broken = NOTES.replace("count: 3", "count: 300");
    let (session, folder) = scratch(
        "broken-sizes",
        &[("notes.croft", &broken), ("croft.toml", TARGETS)],
    );
    let path = folder.0.join("notes.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "let greeting", "greeting");
    assert!(hover.contains("greeting: String"), "{hover}");
    assert!(!hover.contains("bytes"), "{hover}");
}

/// Size hints show on the line of the field they're for: once when every
/// target agrees, and once for each group of targets that don't, naming
/// them.
#[test]
fn size_hints_show_once_when_every_target_agrees() {
    // Every target laid out alike, so only `TAG` tells them apart.
    let targets = TARGETS.replace(
        "main = \"notes.run\"\n\n",
        "main = \"notes.run\"\ncc = \"zcc\"\n\n",
    );
    let (session, folder) = scratch(
        "size-hints",
        &[("notes.croft", NOTES), ("croft.toml", &targets)],
    );
    let path = folder.0.join("notes.croft");
    let state = session.project_for(&path).expect("checked");

    let messages: Vec<(u32, String)> = (super::hints::hint_messages(state).into_iter())
        .map(|(span, message)| (span.line, message))
        .collect();

    assert!(
        messages.contains(&(
            6,
            "size hint: `Note.text` never holds more than 1 character; `Length(0, 1)` instead \
             of `Length(0, 40)` would save 39 bytes per `Note`"
                .to_string()
        )),
        "{messages:#?}"
    );
    assert!(
        messages.contains(&(
            7,
            "size hint: `Note.tag` never holds more than 1 character on `desktop` and \
             `atari_st`; `Length(0, 1)` instead of `Length(0, TAG)` would save 63 bytes per \
             `Note`"
                .to_string()
        )),
        "{messages:#?}"
    );
    assert!(
        messages.contains(&(
            7,
            "size hint: `Note.tag` never holds more than 1 character on `spectrum_48k`; \
             `Length(0, 1)` instead of `Length(0, TAG)` would save 31 bytes per `Note`"
                .to_string()
        )),
        "{messages:#?}"
    );
    assert_eq!(messages.len(), 3, "{messages:#?}");
}

/// A project with errors gets no size hints, since nothing can be written
/// for it.
#[test]
fn a_project_with_errors_gets_no_size_hints() {
    let broken = NOTES.replace("count: 3", "count: 300");
    let (session, folder) = scratch(
        "broken-hints",
        &[("notes.croft", &broken), ("croft.toml", TARGETS)],
    );
    let path = folder.0.join("notes.croft");
    let state = session.project_for(&path).expect("checked");

    assert!(super::hints::hint_messages(state).is_empty());
}

/// A constant's hover shows the constraints written on it, and a name in
/// them says what it is.
#[test]
fn a_constant_shows_its_constraints() {
    let source = "module shop\n  const MOST: Int = 9\n  \
                  const MAX_N: Int & Range(0, MOST) = 3\n\n  \
                  fn twice(): Int { MAX_N * 2 }\n";

    let (session, folder) = scratch("constant-constraints", &[("shop.croft", source)]);
    let path = folder.0.join("shop.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "MAX_N * 2", "MAX_N");
    assert!(
        hover.contains("const MAX_N: Int & Range(0, MOST) = 3"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "Range(0, MOST)", "MOST");
    assert!(hover.contains("const MOST: Int = 9"), "{hover}");
}

/// Two targets with the same settings, so a size that's the same on both
/// is given once, for every target.
const TWO_TARGETS: &str = "[package]\nname = \"kinds\"\nversion = \"0.1.0\"\n\n\
                           [target.desktop]\nmain = \"probe.run\"\npointer_size = 8\nalignment = 8\n\n\
                           [target.desktop.adapters]\nprobe.\"*\" = \"quiet_say.*\"\n\n\
                           [target.laptop]\nmain = \"probe.run\"\npointer_size = 8\nalignment = 8\n\n\
                           [target.laptop.adapters]\nprobe.\"*\" = \"quiet_say.*\"\n";

/// A program with a value of every kind a hover sizes: enums with and
/// without fields, a value of one number, packed flags, a port and an adapter whose
/// parameters have no types written, and operations that give back `Unit`.
const KINDS: &str = "module probe

import { trim } from std.text
import { print } from std.console\n
@export\nstruct Spot { x: Int, y: Int }

struct Flags { lit: Bool, shut: Bool }

@export\nenum Direction { North, East, South, West }

@export
enum Shape {
  Dot
  Circle(radius: Int)
  Box(width: Int, height: Int)
}

struct CrateId: Int & Range(1, 9)

struct Crate {
  id: CrateId
}

@export
@port\nfn write(text: String & Length(0, 40))
\n@export\n@port\nfn go(direction: Int & Range(0, 3), at: Spot): Int
\n@export\n@port\nfn take(most: Int & Range(1, 100)): Bytes & Length(0, most)

@export\nfn level(step: Int & Range(0, 99)): Int { step + 1 }

@export\nfn shade(shape: Shape, facing: Direction): Int {\n  match shape {
    Shape.Dot -> 0
    Shape.Circle(radius) -> radius
    Shape.Box(width, height) -> width * height
  }\n}

@io
fn run() {
  let mut spot = Spot { x: 1, y: 2 }
  spot = { ..spot, x: 3 }
  let shape = Shape.Circle(4)
  let trimmed = \" hi \".trim()
  print(trimmed)
  write(\"a\")
  print(go(level(1), spot).to_string() + shade(shape, Direction.North).to_string())
  print(take(100).length().to_string())
  tell()
}

@io\nfn tell() { print(\"x\") }
module quiet_say\n\nimport { trim } from std.text
import { Spot } from probe\n\n@adapter(probe.write, native: \"quiet.c\")\nfn write(text: String & Length(0, 40)) { native quiet_write(text) }\n\n@adapter(probe.go, native: \"quiet.c\")\nfn go(direction: Int & Range(0, 3), at: Spot): Int { native quiet_go(direction, at) }\n\n@adapter(probe.take, native: \"quiet.c\")\nfn take(most: Int & Range(1, 100)): Bytes & Length(0, most) { native quiet_take(most) }\n";

/// The header declaring the natives `KINDS`'s adapters call.
const QUIET_H: &str = "void quiet_write(const char *text);\nlong quiet_go(int direction, const probe_Spot *at);\nlong quiet_take(long most, unsigned char *out, long room);\n";

/// The hover for `word` in `KINDS`, on the first line containing `line`.
fn kinds_hover(name: &str, line: &str, word: &str) -> String {
    let (kinds, adapters) = KINDS.split_at(KINDS.find("module quiet_say").expect("adapters"));
    let files = [
        ("kinds.croft", kinds),
        ("quiet_say.croft", adapters),
        ("quiet.c", "/* C */\n"),
        ("quiet.h", QUIET_H),
        ("croft.toml", TWO_TARGETS),
    ];
    let (session, folder) = scratch(name, &files);

    // A line only the adapters have is looked for in their file.
    let file = match kinds.contains(line) {
        true => "kinds.croft",
        false => "quiet_say.croft",
    };

    let path = folder.0.join(file);
    let state = session.project_for(&path).expect("checked");

    hover_at(state, &path, line, word)
}

/// Something that gives back `Unit` has no size worth showing.
#[test]
fn a_unit_result_shows_no_size() {
    for (line, word) in [
        ("  print(trimmed)", "print"),
        ("fn write(text: String", "write"),
        ("fn tell()", "tell"),
        ("  tell()", "tell"),
    ] {
        let hover = kinds_hover("unit-results", line, word);
        assert!(!hover.contains("byte"), "{word}: {hover}");
    }
}

/// An adapter's parameter shows what the port's parameter shows: the C
/// function takes the port's types.
#[test]
fn an_adapter_parameter_shows_the_ports_size() {
    let hover = kinds_hover(
        "adapter-text",
        "fn write(text: String & Length(0, 40)) { native",
        "text",
    );
    assert!(
        hover.contains("up to 40 characters, borrowed (16 bytes), from your Length (every target)"),
        "{hover}"
    );

    let hover = kinds_hover(
        "adapter-number",
        "Spot): Int { native quiet_go",
        "direction",
    );
    assert!(hover.contains("4 bytes (every target)"), "{hover}");

    let hover = kinds_hover("adapter-record", "Spot): Int { native quiet_go", "at:");
    assert!(
        hover.contains("borrowed (8 bytes) (every target)"),
        "{hover}"
    );
}

/// A parameter is passed as a whole `Int` whatever its `Range`: a port
/// operation's since native code never sees narrow types, and a function's
/// so the check on the way in sees the number as it was given.
#[test]
fn a_parameter_range_never_narrows_it() {
    let hover = kinds_hover("port-range", "fn go(direction: Int", "direction");
    assert!(hover.contains("4 bytes (every target)"), "{hover}");

    let hover = kinds_hover("function-range", "fn level(step", "step");
    assert!(hover.contains("4 bytes (every target)"), "{hover}");
    assert!(!hover.contains("from your Range"), "{hover}");
}

/// A record kept in a `let` that `set` changes takes its bytes, with no
/// setting named, since nothing but its type sizes it.
#[test]
fn a_record_let_names_no_setting() {
    let hover = kinds_hover("record-let", "let mut spot", "spot");
    assert!(hover.contains("8 bytes (every target)"), "{hover}");
    assert!(!hover.contains("from"), "{hover}");
}

/// An enum's size says where it comes from: one byte for an enum whose
/// variants carry nothing, or room for its largest variant and the tag.
#[test]
fn an_enum_size_says_why() {
    let hover = kinds_hover("plain-enum", "facing: Direction", "facing");
    assert!(
        hover.contains("1 byte, one of 4 variants (every target)"),
        "{hover}"
    );

    let hover = kinds_hover("enum-with-fields", "let shape", "shape");
    assert!(
        hover.contains("12 bytes, its largest variant and a tag (every target)"),
        "{hover}"
    );

    // A parameter passed by pointer takes the pointer, whatever it points to.
    let hover = kinds_hover("borrowed-enum", "fn shade(shape", "shape");
    assert!(
        hover.contains("borrowed (8 bytes) (every target)"),
        "{hover}"
    );
    assert!(!hover.contains("variant"), "{hover}");
}

/// A value of one ranged number, a packed `Bool` and a `let` that borrows
/// its text say why they're as small as they are.
#[test]
fn small_sizes_say_why() {
    let hover = kinds_hover("ranged-value-size", "  id: CrateId", "id");
    assert!(
        hover.contains("1 byte, from the Range on `CrateId` (every target)"),
        "{hover}"
    );

    let hover = kinds_hover("packed-bool", "struct Flags", "lit");
    assert!(
        hover.contains("1 bit, packed with other Bool fields (every target)"),
        "{hover}"
    );

    let hover = kinds_hover("borrowed-let", "let trimmed", "trimmed");
    assert!(
        hover.contains("up to 4 characters, borrowed (16 bytes), from the value (every target)"),
        "{hover}"
    );
}

/// A port operation's result sized by a parameter is kept in the most any
/// call asks for, and says so.
#[test]
fn a_result_sized_by_a_parameter_names_it() {
    let hover = kinds_hover("result-per-call", "fn take(most: Int", "take");
    assert!(
        hover.contains(
            "up to 100 values, 104 bytes, from the largest `most` a call passes (every target)"
        ),
        "{hover}"
    );
}

/// Names in a string's braces, `"{parcel.weight}"`, show what they are and
/// go to where they're declared, as they do outside a string, on any line
/// of a string written over several lines.
#[test]
fn names_in_a_strings_braces_show_what_they_are() {
    let (session, folder) = scratch(
        "interpolation-names",
        &[
            (
                "summary.croft",
                "module parcels\n\nfn summary(parcel: Parcel): String {\n  \"weighs {parcel.weight},\n    {label(parcel)}\"\n}\n",
            ),
            (
                "parcels.croft",
                "module parcels\n\nstruct Parcel {\n  weight: Int\n}\n\nfn label(parcel: Parcel): String { \"parcel\" }\n",
            ),
        ],
    );

    let path = folder.0.join("summary.croft");
    let state = session.project_for(&path).expect("checked");
    assert!(
        state.analysis.diagnostics.is_empty(),
        "{:?}",
        state.analysis.diagnostics
    );

    let hover = hover_at(state, &path, "weighs {parcel.weight}", "weight");
    assert!(hover.contains("weight: Int"), "{hover}");

    let file = definition_file(state, &path, "weighs {parcel.weight}", "weight");
    assert!(file.ends_with("parcels.croft"), "{file:?}");

    let hover = hover_at(state, &path, "{label(parcel)}", "label");
    assert!(
        hover.contains("fn label(parcel: Parcel): String"),
        "{hover}"
    );

    let file = definition_file(state, &path, "{label(parcel)}", "label");
    assert!(file.ends_with("parcels.croft"), "{file:?}");
}

/// `format` shows its signature and what it does, and format codes, in a
/// string's braces or given to `format`, say what they do to the value.
#[test]
fn format_codes_say_what_they_do() {
    let (session, folder) = scratch(
        "format-codes",
        &[(
            "energy.croft",
            "module energy\n\nfn shown(energy: Float, bay: Int): String { \"{energy:.9} {bay:+05}\" }\n\nfn padded(bay: Int): String { bay.format(\"*^8x\") }\n",
        )],
    );

    let path = folder.0.join("energy.croft");
    let state = session.project_for(&path).expect("checked");
    assert!(
        state.analysis.diagnostics.is_empty(),
        "{:?}",
        state.analysis.diagnostics
    );

    let hover = hover_at(state, &path, "bay.format(", "format");
    assert!(
        hover.contains("fn format(codes: String): String"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "{energy:.9}", ".9");
    assert!(
        hover.contains("Writes the `Float` with 9 places after its point."),
        "{hover}"
    );

    let hover = hover_at(state, &path, "{bay:+05}", "+05");
    assert!(
        hover.contains("Writes the `Int` with a `+` at or above zero, padded with zeros after its sign to 5 characters."),
        "{hover}"
    );

    let hover = hover_at(state, &path, "bay.format(", "*^8x");
    assert!(
        hover.contains(
            "Writes the `Int` in hexadecimal, padded with `*` on both sides to 8 characters."
        ),
        "{hover}"
    );
}

/// A program that calls `debug`, and whose `work` keeps a copy of a list of
/// up to 200 strings on the stack, for the rules targets set.
const PROBE: &str = "module probe\n\nimport { arguments, print } from std.console
  fn work(items: List<String> & Length(0, 200)): Int { items.reverse().length() }

  fn run(): Unit {
    print(debug(work(arguments())).to_string())
  }
";

/// The messages of `diagnostics`, each after the line it's on.
fn lines_and_messages(diagnostics: &[croft_syntax::Diagnostic]) -> Vec<(u32, String)> {
    (diagnostics.iter())
        .map(|diagnostic| (diagnostic.span.line, diagnostic.message.clone()))
        .collect()
}

/// A call to `debug` shows an error for each target that turns it off, as
/// you type, naming the target.
#[test]
fn debug_turned_off_shows_for_each_target_as_you_type() {
    let manifest = "[package]\nname = \"probe\"\n\n[target.desktop]\nmain = \"probe.run\"\n\n\
                    [target.release]\nmain = \"probe.run\"\ndebug = false\n\n\
                    [target.spectrum_48k]\nmain = \"probe.run\"\ndebug = false\n";

    let (session, folder) = scratch(
        "debug-off",
        &[("probe.croft", PROBE), ("croft.toml", manifest)],
    );
    let path = folder.0.join("probe.croft");
    let state = session.project_for(&path).expect("checked");
    let file = state.file_at(&path).expect("the file");

    assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);
    assert!(
        (state.target_diagnostics.iter()).all(|diagnostic| diagnostic.span.source == file.id),
        "{:?}",
        state.target_diagnostics
    );
    assert_eq!(
        lines_and_messages(&state.target_diagnostics),
        vec![
            (
                7,
                "`debug` is turned off for target `release`: take it out, or remove \
                 `debug = false` from `[target.release]`"
                    .to_string()
            ),
            (
                7,
                "`debug` is turned off for target `spectrum_48k`: take it out, or remove \
                 `debug = false` from `[target.spectrum_48k]`"
                    .to_string()
            ),
        ]
    );

    // Nothing more needs the C.
    assert!(
        super::built_diagnostics(&state.analysis.program, &state.target_diagnostics).is_empty()
    );
}

/// A whole number used as a `Float` that z88dk's `Float` can't hold shows
/// an error at the number as you type, for the z88dk target only.
#[test]
fn a_float_z88dk_cant_hold_shows_for_its_targets_as_you_type() {
    let source = "module probe\n\nimport { print } from std.console
  fn far(x: Float): Float { x * -16777217 }

  fn run(): Unit {
    print(far(2.0).to_string())
  }
";
    let manifest = "[package]\nname = \"probe\"\n\n[target.desktop]\nmain = \"probe.run\"\n\n\
                    [target.zx]\nmain = \"probe.run\"\ncc = \"zcc +zx -compiler=sdcc\"\n";

    let (session, folder) = scratch(
        "inexact-float",
        &[("probe.croft", source), ("croft.toml", manifest)],
    );
    let path = folder.0.join("probe.croft");
    let state = session.project_for(&path).expect("checked");
    let file = state.file_at(&path).expect("the file");

    assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);
    assert!(
        (state.target_diagnostics.iter()).all(|diagnostic| diagnostic.span.source == file.id),
        "{:?}",
        state.target_diagnostics
    );
    assert_eq!(
        lines_and_messages(&state.target_diagnostics),
        vec![(
            4,
            "`16777217` can't be held exactly by a `Float` on target `zx`, since z88dk gives a \
             `Float` 24 bits for its digits: use a number nearer 0, or write `16777217.0` if the \
             nearest `Float` will do"
                .to_string()
        )]
    );
}

/// A stack over a target's budget needs the C, so it's worked out on open
/// and save, and shows at each target it's over in croft.toml.
#[test]
fn a_stack_too_deep_shows_at_each_target_it_is_over() {
    let source = PROBE.replace(
        "import { arguments } from std.console\n\ndebug(work(arguments()))",
        "import { arguments } from std.console\n\nwork(arguments())",
    );
    let manifest =
        "[package]\nname = \"probe\"\n\n[target.small]\nmain = \"probe.run\"\nstack = 4000\n\n\
                    [target.roomy]\nmain = \"probe.run\"\nstack = 100000\n\n\
                    [target.tiny]\nmain = \"probe.run\"\nstack = 3000\n";

    let (session, folder) = scratch(
        "stack-budget",
        &[("probe.croft", &source), ("croft.toml", manifest)],
    );
    let path = folder.0.join("probe.croft");
    let state = session.project_for(&path).expect("checked");
    let manifest = state
        .file_at(&folder.0.join("croft.toml"))
        .expect("croft.toml");

    assert!(
        state.target_diagnostics.is_empty(),
        "{:?}",
        state.target_diagnostics
    );

    let built = super::built_diagnostics(&state.analysis.program, &state.target_diagnostics);
    let messages = lines_and_messages(&built);

    assert_eq!(messages.len(), 2, "{messages:#?}");
    assert!(built
        .iter()
        .all(|diagnostic| diagnostic.span.source == manifest.id));
    assert_eq!(messages[0].0, 4, "{messages:#?}");
    assert!(
        messages[0]
            .1
            .starts_with("the deepest stack on `small` takes at least "),
        "{messages:#?}"
    );
    assert_eq!(messages[1].0, 12, "{messages:#?}");
    assert!(
        messages[1]
            .1
            .starts_with("the deepest stack on `tiny` takes at least "),
        "{messages:#?}"
    );
}

/// A file with no croft.toml gets the `desktop` target `croft check` gives
/// it, and what's reported about it shows at the first context's name with
/// the note `croft check` prints.
#[test]
fn a_project_without_croft_toml_checks_its_desktop_target() {
    let folder = std::env::temp_dir().join(format!("croft-lsp-no-manifest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let folder = ScratchFolder(folder.canonicalize().unwrap());

    let source = "module probe\n
import { arguments, print } from std.console\n\n  @export\n  @port
    fn talk_say(text: String & Length(0, 65535))

  fn work(items: List<String> & Length(0, 1800)): Int { items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() }

  @export\n  @io\n  fn run(): Unit {
    print(work(arguments()).to_string())
  }

";

    let path = folder.0.join("big.croft");
    std::fs::write(&path, source).unwrap();

    let mut session = Session::new(Some(folder.0.clone()));
    session.refresh(&path).expect("the project loads");
    let state = session.project_for(&path).expect("checked");

    assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);

    // A port with no adapter on the target it gets is shown at the first context.
    session.open(
        path.clone(),
        source.replace(
            "    print(work(arguments()).to_string())",
            "    talk_say(\"hi\")\n    print(work(arguments()).to_string())",
        ),
    );
    session.refresh(&path).expect("the project loads");
    let state = session.project_for(&path).expect("checked");
    let first_context = state.analysis.program.first_context();

    let placed: Vec<_> = (state.diagnostics.iter())
        .filter_map(|diagnostic| super::placed(diagnostic, first_context))
        .map(|(span, message)| (span.line, message))
        .collect();

    assert_eq!(
        placed,
        vec![(
            1,
            "target `desktop` doesn't say what fills port `probe.talk_say`: add a line such as \
             `probe.talk_say = \"<module>.<adapter>\"` under `[target.desktop.adapters]`\nnote: \
             there's no croft.toml, so the program has one `desktop` target that starts at `main` \
             and fills standard ports with the standard adapters; add a croft.toml to change that"
                .to_string()
        )]
    );
}

/// A project using the package `money` from a folder beside it, written to
/// a fresh folder: the shop's folder, then the package's.
fn project_with_a_package() -> (PathBuf, PathBuf) {
    let folder = std::env::temp_dir().join(format!("croft_lsp_package_{}", std::process::id()));
    std::fs::remove_dir_all(&folder).ok();

    let files = [
        ("money/croft.toml", "[package]\nname = \"money\"\n"),
        ("money/pricing.croft", "module pricing\n\n  @export\nfn price(count: Int): Int { count * 5 }\n"),
        ("shop/croft.toml", "[package]\nname = \"shop\"\n\n[dependencies]\nmoney = { path = \"../money\" }\n\n[target.desktop]\n"),
        ("shop/till.croft", "module till\n\nimport { price } from money.pricing\n\n@export\nfn total(): Int { price(3) }\n"),
        ("shop/shop.croft", "import { total } from till\n\n@io\nfn run(): Unit {\n let pence = total()\n} \n"),
    ];

    for (path, text) in files {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).unwrap();
        std::fs::write(path, text).unwrap();
    }

    let folder = folder.canonicalize().expect("written");

    (folder.join("shop"), folder.join("money"))
}

#[test]
fn a_package_name_goes_to_the_package_file() {
    let (shop, money) = project_with_a_package();
    let path = shop.join("till.croft");
    let mut session = Session::new(Some(shop.clone()));
    session.refresh(&path).expect("the project loads");

    let state = session.project_for(&path).expect("checked");
    assert_eq!(state.diagnostics, []);

    let pricing = money.join("pricing.croft");
    let file = definition_file(state, &path, "fn total(): Int { price(3) }", "price");
    assert_eq!(file.canonicalize().unwrap(), pricing);

    let file = definition_file(state, &path, "from money.pricing", "pricing");
    assert_eq!(file.canonicalize().unwrap(), pricing);

    std::fs::remove_dir_all(shop.parent().expect("the folder")).ok();
}

/// The package `money` with an example program in `examples/demo` that has
/// its own `croft.toml` and uses the package by `path = "../.."`, written to
/// a fresh folder: the package's folder, then the example's.
fn package_with_an_example() -> (PathBuf, PathBuf) {
    let folder = std::env::temp_dir().join(format!("croft_lsp_nested_{}", std::process::id()));
    std::fs::remove_dir_all(&folder).ok();

    let files = [
        ("croft.toml", "[package]\nname = \"money\"\n"),
        ("pricing.croft", "module pricing\n\n  @export\nfn price(count: Int): Int { count * 5 }\n"),
        ("examples/demo/croft.toml", "[package]\nname = \"demo\"\n\n[dependencies]\nmoney = { path = \"../..\" }\n\n[target.desktop]\n"),
        ("examples/demo/till.croft", "module till\n\nimport { price } from money.pricing\n\n@export\nfn total(): Int { price(3) }\n"),
        ("examples/demo/demo.croft", "import { total } from till\n\n@io\nfn run(): Unit {\n let pence = total()\n} \n"),
    ];

    for (path, text) in files {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).unwrap();
        std::fs::write(path, text).unwrap();
    }

    let folder = folder.canonicalize().expect("written");
    let demo = folder.join("examples/demo");

    (folder, demo)
}

#[test]
fn a_folder_with_its_own_croft_toml_is_a_project_of_its_own() {
    let (money, demo) = package_with_an_example();
    let pricing = money.join("pricing.croft");
    let program = demo.join("till.croft");
    let mut session = Session::new(Some(money.clone()));

    // The package doesn't read the example's files.
    assert_eq!(session.refresh(&pricing).expect("the package loads"), money);

    let state = session.project_for(&pricing).expect("checked");
    assert_eq!(state.diagnostics, []);
    assert!(state.file_at(&program).is_none());

    // The example is its own project, with the package's files in it.
    assert_eq!(session.refresh(&program).expect("the example loads"), demo);

    let state = session.project_for(&program).expect("checked");
    assert_eq!(state.diagnostics, []);

    let file = definition_file(state, &program, "fn total(): Int { price(3) }", "price");
    assert_eq!(file.canonicalize().unwrap(), pricing);

    // The package's own file still belongs to the package's project.
    let state = session.project_for(&pricing).expect("checked");
    assert!(state.file_at(&program).is_none());

    std::fs::remove_dir_all(money).ok();
}

/// The editor reads the paths in a package adapter's decorator from the
/// package's own file, so a C file that isn't there shows at its string.
#[test]
fn reports_a_missing_c_file_in_a_package_adapter() {
    let folder = std::env::temp_dir().join(format!("croft_lsp_native_{}", std::process::id()));
    std::fs::remove_dir_all(&folder).ok();

    let files = [
        ("freight/croft.toml", "[package]\nname = \"freight\"\n"),
        ("freight/dispatch.croft", "module dispatch\n\n@export\n@port\nfn display_bay(): Int\n"),
        ("freight/adapters/native_display.croft", "module native_display\n\n@adapter(dispatch.display_bay, native: [\"../c/board.c\", \"../c/desktop.c\"])\nfn display_bay(): Int { native board_bay() }\n"),
        ("freight/c/board.c", "/* The board. */\n"),
        ("yard/croft.toml", "[package]\nname = \"yard\"\n\n[dependencies]\nfreight = { path = \"../freight\" }\n\n[target.zx.adapters]\nfreight.dispatch.display_bay = \"freight.native_display.display_bay\"\n"),
        ("yard/gate.croft", "module gate\n\nimport { display_bay } from freight.dispatch\n\n@export\n@io\nfn bay(): Int { display_bay() }\n"),
        ("yard/yard.croft", "import { bay } from gate\n\nfn main(): Unit {\n  let found = bay()\n}\n"),
    ];

    for (path, text) in files {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).unwrap();
        std::fs::write(path, text).unwrap();
    }

    let yard = folder.canonicalize().expect("written").join("yard");
    let path = yard.join("yard.croft");
    let mut session = Session::new(Some(yard.clone()));
    session.refresh(&path).expect("the project loads");

    let state = session.project_for(&path).expect("checked");

    assert_eq!(
        lines_and_messages(&state.diagnostics),
        [(
            3,
            "native file `c/desktop.c` doesn't exist: `../c/desktop.c` is read from the folder of `adapters/native_display.croft`, the file the adapter is in".to_string()
        )]
    );

    std::fs::remove_dir_all(folder).ok();
}

/// Go to definition on a path in `native:` opens the C file it names, read
/// from the adapter's own folder, and hover shows where that is.
#[test]
fn goes_to_the_c_file_a_native_path_names() {
    let (session, folder) = scratch(
        "native-path",
        &[
            (
                "adapters/desktop.croft",
                "module desktop\n\n@adapter(screen.clear, native: [\"../c/desktop.c\"])\nfn clear() { native desktop_clear() }\n",
            ),
            (
                "screen.croft",
                "module screen\n\n@export\n@port\nfn clear()\n\n@io\nfn main() { clear() }\n",
            ),
            ("c/desktop.c", "/* The desktop. */\n"),
            (
                "croft.toml",
                "[package]\nname = \"scratch\"\n\n[target.desktop]\nmain = \"screen.main\"\n\n[target.desktop.adapters]\nscreen.clear = \"desktop.clear\"\n",
            ),
        ],
    );

    let path = folder.0.join("adapters/desktop.croft");
    let state = session.project_for(&path).expect("checked");
    let line = "@adapter(screen.clear";

    let found = found_at(state, &path, line, "\"../c/desktop.c\"").expect("the path is found");

    let lookup::Found::Native(file) = &found else {
        panic!("expected a native file");
    };

    assert_eq!(file.on_disk(), Some(folder.0.join("c/desktop.c")));

    // The closing quote is part of it too.
    assert!(found_at(state, &path, line, "c\"])")
        .is_some_and(|found| matches!(found, lookup::Found::Native(_))));

    let hover = hover_at(state, &path, line, "\"../c/desktop.c\"");
    let shown = folder.0.join("c/desktop.c").display().to_string();

    assert_eq!(
        hover,
        format!("```\n{shown}\n```\n\nThe C file `c/desktop.c` from the project's folder. A target that takes this adapter builds it, with every `.h` beside it.")
    );
}

/// A screen whose width two targets set in croft.toml, drawn on at a
/// column only the narrower one doesn't have.
const SCREEN: &str = "module screen\n
  @export\n  const COLUMNS: Int = 40
  @export\n  const LAST_COLUMN: Int = COLUMNS - 1

  fn draw(column: Int & Range(0, LAST_COLUMN)): Int { column }

  fn run(): Int { draw(34) }
";

/// `SCREEN`'s croft.toml: `desktop` keeps the code's width, `spectrum` sets
/// 32 and `amstrad` 36.
const SCREEN_TARGETS: &str = "[package]\nname = \"screen\"\n\n[target.desktop]\nmain = \"screen.run\"\n\n\
     [target.spectrum]\nmain = \"screen.run\"\n\n[target.spectrum.constants]\nCOLUMNS = 32\n\n\
     [target.amstrad]\nmain = \"screen.run\"\n\n[target.amstrad.constants]\n\"screen.COLUMNS\" = 36\n";

/// Hovering over a constant some targets set shows the value in the code
/// and what each of those targets sets.
#[test]
fn hover_shows_what_each_target_sets_a_constant_to() {
    let (session, folder) = scratch(
        "target-constants",
        &[("screen.croft", SCREEN), ("croft.toml", SCREEN_TARGETS)],
    );
    let path = folder.0.join("screen.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "const LAST_COLUMN", "COLUMNS - 1");
    assert!(hover.contains("const COLUMNS: Int = 40"), "{hover}");
    assert!(
        hover.contains(
            "Every other target uses the value in the code. On `spectrum`, croft.toml sets it to `32`. On `amstrad`, croft.toml sets it to `36`."
        ),
        "{hover}"
    );

    let hover = hover_at(state, &path, "const LAST_COLUMN", "LAST_COLUMN");
    assert!(!hover.contains("croft.toml sets it"), "{hover}");
}

/// A call that breaks only on a target that sets a constant shows as you
/// type, naming the target.
#[test]
fn a_call_a_targets_constants_break_shows_as_you_type() {
    let (session, folder) = scratch(
        "target-constants-call",
        &[("screen.croft", SCREEN), ("croft.toml", SCREEN_TARGETS)],
    );
    let path = folder.0.join("screen.croft");
    let state = session.project_for(&path).expect("checked");

    assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);
    assert_eq!(
        lines_and_messages(&state.target_diagnostics),
        vec![(
            10,
            "on target `spectrum`, `draw` is given `34` for `column`, which breaks `Range(0, LAST_COLUMN)`, and `LAST_COLUMN` is 31 there".to_string()
        )]
    );
}
