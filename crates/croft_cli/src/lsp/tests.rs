//! The server's answers for the logistics fixture, as an editor would ask.

use std::path::{Path, PathBuf};

use super::lookup::{self, Found};
use super::session::{ProjectState, Session};

/// The folder of the logistics fixture.
fn logistics() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/logistics")
}

/// Checks the logistics fixture with `file` changed to `text` when given.
fn checked(file: &str, text: Option<&str>) -> (Session, PathBuf) {
    let root = logistics().canonicalize().expect("the example exists");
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
fn hover_shows_a_commands_signature_and_doc() {
    let (session, path) = checked("shipping/booking.croft", None);
    let state = session.project_for(&path).expect("checked");
    let found = found_at(state, &path, "issue AssignToRoute", "AssignToRoute")
        .expect("AssignToRoute is found");
    let hover = lookup::hover(state, &found).expect("a hover");

    assert!(
        hover.contains("command AssignToRoute(chosen: Itinerary)"),
        "{hover}"
    );

    assert!(hover.contains("Plans the cargo's legs"), "{hover}");

    let (span, _) = lookup::definition(state, &found).expect("a definition");
    let file = state.file(span.source).expect("a project file");
    assert!(file.path.ends_with("shipping/cargo/commands.croft"));
}

#[test]
fn a_called_port_goes_to_its_port() {
    let (session, path) = checked("shipping/booking.croft", None);
    let state = session.project_for(&path).expect("checked");
    let found = found_at(state, &path, "Clock.today()", "Clock").expect("Clock is found");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    let file = state.file(span.source).expect("a project file");
    assert!(file.path.ends_with("shipping/ports.croft"));
}

#[test]
fn a_service_shows_what_it_exports() {
    let (session, path) = checked("shipping/booking.croft", None);
    let state = session.project_for(&path).expect("checked");
    let hover = hover_at(state, &path, "service Handling", "Handling");
    assert!(
        hover.starts_with(
            "```croft\nservice Handling {\n  export { register_reports }\n  fn register_reports("
        ),
        "{hover}"
    );

    let hover = hover_at(state, &path, "Some(report) ->", "register");
    assert!(hover.contains("fn register("), "{hover}");
}

#[test]
fn a_name_a_service_exports_goes_to_its_operation() {
    let (session, path) = checked("shipping/booking.croft", None);
    let state = session.project_for(&path).expect("checked");
    let line = "export { register_reports }";

    let hover = hover_at(state, &path, line, "register_reports");
    assert!(hover.contains("fn register_reports()"), "{hover}");

    let found = found_at(state, &path, line, "register_reports").expect("found");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    assert_eq!(span.line, path_line(&path, "fn register_reports("));
}

/// The line, counted from 1, of the first line of `path` that contains `text`.
fn path_line(path: &Path, text: &str) -> u32 {
    let source = std::fs::read_to_string(path).unwrap();
    let index = source.lines().position(|l| l.contains(text)).unwrap();
    index as u32 + 1
}

#[test]
fn a_file_that_stops_parsing_keeps_its_last_tree() {
    let (mut session, path) = checked("shipping/booking.croft", None);
    let broken = std::fs::read_to_string(&path).unwrap() + "\nfn broken(";
    session.open(path.clone(), broken);
    session.refresh(&path).expect("the project loads");

    let state = session.project_for(&path).expect("checked");
    assert_eq!(state.diagnostics.len(), 1, "only the syntax error");

    let found = found_at(state, &path, "Some(report) ->", "register");
    assert!(found.is_some(), "register is still found");
}

#[test]
fn errors_point_at_the_file_they_are_in() {
    let original = std::fs::read_to_string(logistics().join("shipping/booking.croft")).unwrap();
    let text = original.replace("Cargos.save(routed)?", "Cargos.save(rotued)?");
    let (session, path) = checked("shipping/booking.croft", Some(&text));
    let state = session.project_for(&path).expect("checked");
    let file = state.file_at(&path).expect("booking.croft is checked");

    let messages: Vec<_> = state
        .diagnostics
        .iter()
        .filter(|d| d.span.source == file.id)
        .map(|d| d.message.as_str())
        .collect();

    assert_eq!(messages, ["can't find `rotued` here"]);
}

/// A project whose `croft.toml` names `site.croft` as its `domain`, which
/// lists only `Greeter`, with a sample program beside it in `samples`,
/// written to a fresh folder.
fn project_with_samples() -> PathBuf {
    let folder = std::env::temp_dir().join(format!("croft_lsp_domain_{}", std::process::id()));
    std::fs::remove_dir_all(&folder).ok();

    let files = [
        ("croft.toml", "[package]\nname = \"site\"\ndomain = \"site.croft\"\n\n[target.desktop]\n"),
        ("site.croft", "domain Application {\n  contexts { Greeter }\n} = {\n}\n"),
        ("app/greeter.croft", "context Greeter {\n  fn one(): Int = 1\n}\n"),
        ("samples/showcase.croft", "context Sample {\n  fn two(): Int = 2\n}\n\ndomain Showcase {\n  contexts { Sample }\n} = {\n}\n"),
    ];

    for (path, text) in files {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).unwrap();
        std::fs::write(path, text).unwrap();
    }

    folder.canonicalize().expect("written")
}

#[test]
fn a_file_outside_the_domains_program_is_checked_on_its_own() {
    let root = project_with_samples();
    let greeter = root.join("app/greeter.croft");
    let sample = root.join("samples/showcase.croft");
    let mut session = Session::new(Some(root.clone()));

    // Open in the editor, the sample isn't pulled into the project.
    session.open(sample.clone(), std::fs::read_to_string(&sample).unwrap());

    assert_eq!(session.refresh(&greeter).expect("the project loads"), root);
    assert_eq!(
        session.project_for(&greeter).expect("checked").diagnostics,
        []
    );

    assert_eq!(session.refresh(&sample).expect("the sample loads"), sample);
    assert_eq!(
        session.project_for(&sample).expect("checked").diagnostics,
        []
    );

    // A new file declaring a context the domain lists joins the program.
    let unsaved = root.join("app/later.croft");
    session.open(
        unsaved.clone(),
        "context Greeter {\n  fn three(): Int = 3\n}\n".to_string(),
    );

    assert_eq!(session.project_key(&unsaved), root);

    std::fs::remove_dir_all(root).ok();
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
    let (session, path) = checked("shipping/booking.croft", None);
    let state = session.project_for(&path).expect("checked");
    let line = "Console.print(transport_text(cargo.delivery))";
    let hover = hover_at(state, &path, line, "delivery");
    assert!(hover.contains("delivery: Delivery"), "{hover}");

    assert!(
        hover.contains("*A field of `Cargo` in `Shipping`*"),
        "{hover}"
    );

    let file = definition_file(state, &path, line, "delivery");
    assert!(file.ends_with("shipping/cargo/cargo.croft"), "{file:?}");

    let line = "completed_on: Clock.today()";
    let hover = hover_at(state, &path, line, "today");
    assert!(hover.contains("fn today("), "{hover}");
    assert!(hover.contains("*An operation of `Clock`"), "{hover}");

    let file = definition_file(state, &path, line, "today");
    assert!(file.ends_with("shipping/ports.croft"), "{file:?}");

    // `find` is the repository's own, with nowhere to go.
    let hover = hover_at(
        state,
        &path,
        "let cargo = Cargos.find(tracking_id)?",
        "find",
    );

    assert!(hover.contains("fn find(…): Result<Cargo,"), "{hover}");
}

#[test]
fn an_aggregate_is_shown_with_what_it_holds() {
    let (session, path) = checked("shipping/booking.croft", None);
    let state = session.project_for(&path).expect("checked");
    let line = "let cargo = Cargo.Book(tracking_id: SAMPLE_CARGO, route: route)?";
    let hover = hover_at(state, &path, line, "Cargo");

    assert!(
        hover.starts_with("```croft\naggregate Cargo {\n"),
        "{hover}"
    );

    assert!(hover.contains("\n  delivery: Delivery\n"), "{hover}");

    // Commands are written in another file, and shown without their bodies.
    assert!(
        hover.contains("\n  command AssignToRoute(chosen: Itinerary)\n"),
        "{hover}"
    );

    assert!(!hover.contains("set itinerary"), "{hover}");

    // Factories come before commands, also without their bodies.
    assert!(
        hover.contains("\n  factory Book(tracking_id: TrackingId, route: RouteSpecification)\n"),
        "{hover}"
    );

    assert!(!hover.contains("misdirected: false"), "{hover}");
}

#[test]
fn a_field_where_it_is_declared() {
    let path = logistics()
        .canonicalize()
        .unwrap()
        .join("shipping/cargo/cargo.croft");

    let (session, _) = checked("shipping/cargo/cargo.croft", None);
    let state = session.project_for(&path).expect("checked");
    let hover = hover_at(state, &path, "delivery: Delivery", "delivery");

    assert!(
        hover.contains("*A field of `Cargo` in `Shipping`*"),
        "{hover}"
    );
}

#[test]
fn a_standard_declaration_opens_a_file_of_its_own() {
    let (session, path) = checked("shipping/booking.croft", None);
    let state = session.project_for(&path).expect("checked");
    let file = definition_file(state, &path, "include StorageError", "StorageError");
    assert!(file.ends_with("Std.Storage.croft"), "{file:?}");

    let text = std::fs::read_to_string(&file).expect("the file is written");
    assert!(text.contains("port Storage"));
    assert!(super::standard::source_at(&file).is_some());
}

/// Another user can't plant or change the standard files: their folder is
/// a real folder of this user's, and nobody else can write in it.
#[cfg(unix)]
#[test]
fn the_standard_files_are_in_a_private_folder() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let (session, path) = checked("shipping/booking.croft", None);
    let state = session.project_for(&path).expect("checked");
    let file = definition_file(state, &path, "include StorageError", "StorageError");
    let folder = file.parent().expect("a folder");
    let metadata = std::fs::symlink_metadata(folder).expect("the folder is there");

    assert!(metadata.is_dir(), "{folder:?}");
    assert_eq!(metadata.permissions().mode() & 0o777, 0o700, "{folder:?}");

    let mine = std::fs::metadata(std::env::current_exe().unwrap()).unwrap();
    assert_eq!(metadata.uid(), mine.uid(), "{folder:?}");

    let shared = std::env::temp_dir().join(format!("croft-{}-standard", env!("CARGO_PKG_VERSION")));
    assert_ne!(folder, shared);
}

/// What is offered at the end of `typed`, written on a new line after `after`.
fn completions(after: &str, typed: &str) -> Vec<String> {
    let original = std::fs::read_to_string(logistics().join("shipping/booking.croft")).unwrap();
    let text = original.replacen(after, &format!("{after}\n    {typed}"), 1);
    // The file parsed when it was opened, before the typing began.
    let (mut session, path) = checked("shipping/booking.croft", None);
    session.open(path.clone(), text.clone());
    session.refresh(&path).expect("the project loads");

    let state = session.project_for(&path).expect("checked");
    let file = state.file_at(&path).expect("booking.croft is checked");

    let index = text
        .lines()
        .position(|l| l == format!("    {typed}"))
        .unwrap();

    let column = typed.chars().count() as u32 + 5;

    super::completion::complete(state, file.id, &text, index as u32 + 1, column)
        .into_iter()
        .map(|item| item.label)
        .collect()
}

/// Another service is offered only the operations a service exports, while
/// the service's own operations see them all.
#[test]
fn offers_only_the_operations_a_service_exports() {
    let offered = completions("Console.print(transport_text(cargo.delivery))", "Handling.");
    assert_eq!(offered, ["register_reports"]);

    let offered = completions("let cargo = Cargos.find(report.tracking_id)?", "Handling.");
    let mut offered = offered;
    offered.sort();
    assert_eq!(offered, ["register", "register_reports"]);
}

#[test]
fn completes_what_comes_after_a_dot() {
    let after = "Console.print(transport_text(cargo.delivery))";
    let offered = completions(after, "cargo.");

    for name in ["route", "itinerary", "delivery"] {
        assert!(offered.iter().any(|o| o == name), "{name} in {offered:?}");
    }

    let offered = completions(after, "cargo.route.dest");
    assert!(offered.iter().any(|o| o == "destination"), "{offered:?}");

    let offered = completions(after, "Cargos.");
    assert_eq!(offered, ["find", "save"]);

    let offered = completions(after, "Console.");
    assert!(offered.iter().any(|o| o == "print"), "{offered:?}");

    let offered = completions(after, "HandlingType.");
    assert_eq!(offered, ["Receive", "Load", "Unload", "Claim"]);

    let offered = completions(after, "Cargo.");

    for name in ["AssignToRoute", "RecordHandling", "NotFound"] {
        assert!(offered.iter().any(|o| o == name), "{name} in {offered:?}");
    }
}

#[test]
fn completes_names_in_scope() {
    let offered = completions("Console.print(transport_text(cargo.delivery))", "ca");

    for name in [
        "cargo",
        "Cargos",
        "tracking_id",
        "Console",
        "transport_text",
        "Cargo",
        "let",
        "match",
        "Some",
    ] {
        assert!(offered.iter().any(|o| o == name), "{name} in {offered:?}");
    }
}

#[test]
fn offers_only_the_words_the_parser_reads() {
    let offered = completions("Console.print(transport_text(cargo.delivery))", "");

    for word in [
        "from", "as", "on", "for", "in", "when", "include", "contexts", "uses",
    ] {
        assert!(offered.iter().any(|o| o == word), "{word} in {offered:?}");
    }

    for word in ["start", "target", "private"] {
        assert!(!offered.iter().any(|o| o == word), "{word} in {offered:?}");
    }
}

#[test]
fn a_context_shows_what_it_exports_and_goes_to_its_declaration() {
    let (session, path) = checked("logistics.croft", None);
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "from Shipping", "Shipping");
    assert!(
        hover.starts_with("```croft\ncontext Shipping {\n"),
        "{hover}"
    );
    assert!(hover.contains("Booking"), "{hover}");
    assert!(hover.contains("*A context*"), "{hover}");
    assert!(
        hover.contains("Shipping: booking cargo, routing it"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "Shipping uses Routing", "Routing");
    assert!(hover.contains("context Routing"), "{hover}");
    assert!(hover.contains("Used by `Shipping`"), "{hover}");

    let file = definition_file(state, &path, "from Shipping", "Shipping");
    assert!(file.starts_with(logistics().canonicalize().unwrap().join("shipping")));
}

#[test]
fn a_built_in_port_is_shown_as_if_declared() {
    let text = std::fs::read_to_string(logistics().join("logistics.croft")).unwrap();

    let text = text
        .replace(
            "} from Shipping\n",
            "} from Shipping\n\n  calls { Console }\n",
        )
        .replace(
            "  Tracking.track(SAMPLE_CARGO)?\n",
            "  Tracking.track(SAMPLE_CARGO)?\n  Console.print(\"done\")\n",
        );

    let (session, path) = checked("logistics.croft", Some(&text));
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "calls { Console }", "Console");

    assert!(
        hover.contains(
            "port Console {\n  fn print(text: String): Unit\n  \
             fn write(text: String): Unit\n  \
             fn write_bytes(bytes: Bytes): Unit\n  \
             fn print_error(text: String): Unit\n  \
             fn read_line(): Option<String>\n}"
        ),
        "{hover}"
    );

    assert!(
        hover.contains("Text to and from whoever runs the program."),
        "{hover}"
    );
    assert!(hover.contains("in `Std.Console`*"), "{hover}");

    let file = definition_file(state, &path, "calls { Console }", "Console");
    assert!(file.ends_with("Std.Console.croft"), "{}", file.display());

    let hover = hover_at(state, &path, "Console.print", "print");
    assert!(hover.contains("fn print(text: String): Unit"), "{hover}");
    assert!(
        hover.contains("Prints the text and starts a new line."),
        "{hover}"
    );

    let hover = hover_at(state, &path, "Console.print", "Console");
    assert!(
        hover.contains("Text to and from whoever runs the program."),
        "{hover}"
    );
}

#[test]
fn a_domain_is_shown_as_the_domain() {
    let (session, path) = checked("logistics.croft", None);
    let state = session.project_for(&path).expect("checked");
    let hover = hover_at(state, &path, "domain Logistics", "Logistics");

    assert!(
        hover
            .starts_with("```croft\ndomain Logistics {\n  contexts {\n    Shipping uses Routing\n"),
        "{hover}"
    );

    assert!(hover.contains("  import { Booking,"), "{hover}");
    assert!(
        hover.contains("A shipping company's cargo system"),
        "{hover}"
    );
    assert!(hover.contains("*The domain*"), "{hover}");
    assert!(!hover.contains("service"), "{hover}");
}

#[test]
fn a_built_in_constraint_or_function_says_what_it_does() {
    let (session, path) = checked("routing/routing.croft", None);
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "voyage: String where Length(4)", "Length");
    assert!(
        hover.contains("constraint Length(items: String or List<T>, low: Int, high: Int)"),
        "{hover}"
    );
    assert!(
        hover.contains("with one argument, means exactly 4"),
        "{hover}"
    );
    assert!(hover.contains("*Built in: it needs no import*"), "{hover}");

    let hover = hover_at(
        state,
        &path,
        "departs: Int where Range(0, MAX_DAY)",
        "Range",
    );
    assert!(
        hover.contains("constraint Range(number: Number, low: Number, high: Number)"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "-> Some(Path", "Some(Path");
    assert!(hover.contains("fn Some(value: T): Option<T>"), "{hover}");

    let found = found_at(state, &path, "departs: Int where Range", "Range").expect("found");
    assert!(lookup::definition(state, &found).is_none());
}

#[test]
fn a_core_type_says_what_it_is() {
    let (session, path) = checked("routing/routing.croft", None);
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "voyage: String where Length(4)", "String");
    assert!(hover.starts_with("```croft\nString\n```"), "{hover}");
    assert!(
        hover.contains("A string with a `Length` holds that many"),
        "{hover}"
    );
    assert!(hover.contains("*Built in: it needs no import*"), "{hover}");

    let hover = hover_at(state, &path, "departs: Int where Range", "Int");
    assert!(
        hover.contains("A whole number of at least 32 bits."),
        "{hover}"
    );

    let hover = hover_at(state, &path, "edges: List<Edge>", "List");
    assert!(hover.starts_with("```croft\nList<T>\n```"), "{hover}");

    let line = "fn find_path(start: String, end: String, deadline: Int): Option<Path>";
    let hover = hover_at(state, &path, line, "Option");
    assert!(hover.contains("`Some(value)` or `None`"), "{hover}");

    // The type an argument names is still its own declaration.
    let hover = hover_at(state, &path, "edges: List<Edge>", "Edge>");
    assert!(hover.contains("value Edge {"), "{hover}");
}

#[test]
fn some_and_none_in_a_match_say_what_they_are() {
    let (session, path) = checked("routing/routing.croft", None);
    let state = session.project_for(&path).expect("checked");

    // The pattern, then the call after the arrow.
    let hover = hover_at(state, &path, "Some(edge) -> Some(Path", "Some(edge)");
    assert!(hover.contains("fn Some(value: T): Option<T>"), "{hover}");

    let hover = hover_at(state, &path, "Some(edge) -> Some(Path", "Some(Path");
    assert!(hover.contains("fn Some(value: T): Option<T>"), "{hover}");

    // `None -> None`: the pattern, then the value.
    let file = state.file_at(&path).expect("open");

    let (index, line) = (file.text.lines().enumerate())
        .find(|(_, l)| l.trim() == "None -> None")
        .expect("the line");

    for column in [line.find("None"), line.rfind("None")] {
        let column = column.expect("None") as u32 + 2;
        let found = lookup::find_at(state, file.id, index as u32 + 1, column).expect("found");
        let hover = lookup::hover(state, &found).expect("a hover");
        assert!(hover.contains("An `Option` that holds nothing."), "{hover}");
    }
}

#[test]
fn an_error_named_inside_err_goes_to_the_error() {
    let original = std::fs::read_to_string(logistics().join("shipping/booking.croft")).unwrap();

    let text = original
        + "\nfn code(found: Result<Int, ShippingError>): Int = match found {\n\
           \x20   Ok(n) -> n\n\
           \x20   Err(ShippingError.NoRoute) -> 1\n\
           \x20   Err(other) -> 2\n}\n";

    let (session, path) = checked("shipping/booking.croft", Some(&text));
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "Err(ShippingError.NoRoute)", "NoRoute");
    assert!(hover.contains("error NoRoute"), "{hover}");

    let hover = hover_at(state, &path, "Err(ShippingError.NoRoute)", "Err");
    assert!(hover.contains("fn Err(error: E): Result<T, E>"), "{hover}");

    let file = definition_file(state, &path, "Err(ShippingError.NoRoute)", "NoRoute");
    assert!(
        file.ends_with("shipping/shipping.croft"),
        "{}",
        file.display()
    );
}

#[test]
fn a_built_in_method_shows_what_it_takes_and_does() {
    let path = logistics()
        .canonicalize()
        .unwrap()
        .join("shipping/itinerary.croft");
    let (session, _) = checked("shipping/itinerary.croft", None);
    let state = session.project_for(&path).expect("checked");
    let hover = hover_at(state, &path, "Load -> itinerary.legs.any(", "any");

    assert!(hover.contains("fn any(test: Leg -> Bool): Bool"), "{hover}");
    assert!(hover.contains("for at least one item"), "{hover}");
    assert!(hover.contains("*A method of `List<Leg>`*"), "{hover}");

    // What a lambda gives back is filled in from the call.
    let hover = hover_at(
        state,
        &path,
        "Receive -> itinerary.legs.first().map(",
        "map",
    );
    assert!(
        hover.contains("fn map(change: Leg -> Bool): Option<Bool>"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "if itinerary.legs.is_empty()", "is_empty");
    assert!(hover.contains("fn is_empty(): Bool"), "{hover}");
    assert!(hover.contains("Whether it has no items."), "{hover}");
    assert!(hover.contains("*A method of `List<Leg>`*"), "{hover}");

    let hover = hover_at(state, &path, "Receive -> itinerary.legs.first()", "first");
    assert!(hover.contains("fn first(): Option<Leg>"), "{hover}");
}

#[test]
fn a_method_from_a_standard_context_says_so() {
    let text = "context Words {\n    import { split } from Std.Text\n\n    \
                fn words(line: String): List<String> = line.split(\" \")\n}\n";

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
        hover.contains("*A method of `String`, from `Std.Text`*"),
        "{hover}"
    );
}

/// A mistake in `croft.toml` leaves the bodies checked, so what's in them
/// still has a hover.
#[test]
fn hovers_in_bodies_when_croft_toml_is_wrong() {
    let toml = std::fs::read_to_string(logistics().join("croft.toml")).unwrap();
    let broken = toml.replace("Clock = \"FixedClock\"\n", "");
    assert_ne!(toml, broken);

    let root = logistics().canonicalize().unwrap();
    let path = root.join("shipping/booking.croft");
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
            .any(|m| m.contains("no adapter for port `Clock`")),
        "{messages:?}"
    );

    let hover = hover_at(state, &path, "completed_on: Clock.today()", "today");
    assert!(hover.contains("fn today("), "{hover}");
    assert!(hover.contains("*An operation of `Clock`"), "{hover}");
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
    let original = std::fs::read_to_string(logistics().join("shipping/booking.croft")).unwrap();
    let after =
        "let place = delivery.last_location.map(location -> location.value).unwrap_or(\"?\")";
    let typed = "place.";
    let text = original.replacen(after, &format!("{after}\n    {typed}"), 1);
    let (mut session, path) = checked("shipping/booking.croft", None);
    session.open(path.clone(), text.clone());
    session.refresh(&path).expect("the project loads");

    let state = session.project_for(&path).expect("checked");
    let file = state.file_at(&path).expect("booking.croft is checked");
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
    let after = "Console.print(transport_text(cargo.delivery))";
    let offered = completions(after, "cargo.itinerary.legs.first().");

    for name in ["is_some", "map", "unwrap_or"] {
        assert!(offered.iter().any(|o| o == name), "{name} in {offered:?}");
    }
}

/// The signature help for `typed`, written as a line of its own in
/// `transport_text`, with the cursor at its `|`.
fn signature_at(typed: &str) -> Option<lsp_types::SignatureHelp> {
    let original = std::fs::read_to_string(logistics().join("shipping/booking.croft")).unwrap();
    let after = "fn transport_text(delivery: Delivery): String = {";
    let line = typed.replace('|', "");
    let text = original.replacen(after, &format!("{after}\n    {line}"), 1);
    let (mut session, path) = checked("shipping/booking.croft", None);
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
    let help = signature_at("let t = routing_text(|").expect("a signature");
    assert_eq!(
        shown(&help),
        (
            "fn routing_text(status: RoutingStatus): String".to_string(),
            Some("status: RoutingStatus".to_string())
        )
    );
}

#[test]
fn shows_nothing_outside_a_call() {
    assert_eq!(signature_at("let t = (1 + |"), None);
}

/// A name in `export { ... }` is shown as the declaration it exports, and
/// goes to it, as a name in `import { ... }` does.
#[test]
fn an_exported_name_shows_and_goes_to_its_declaration() {
    let (session, path) = checked("routing/routing.croft", None);
    let state = session.project_for(&path).expect("checked");
    let line = "export { Edge, Path, find_path }";

    let hover = hover_at(state, &path, line, "Edge");
    assert!(hover.contains("value Edge {"), "{hover}");
    assert!(hover.contains("*A value in `Routing`*"), "{hover}");

    let hover = hover_at(state, &path, line, "find_path");
    assert!(hover.contains("fn find_path("), "{hover}");

    let file = definition_file(state, &path, line, "Edge");
    assert!(file.ends_with("routing/routing.croft"), "{file:?}");

    // A header context's export list, one name to a line.
    let (session, path) = checked("shipping/shipping.croft", None);
    let state = session.project_for(&path).expect("checked");
    let hover = hover_at(state, &path, "  SAMPLE_CARGO,", "SAMPLE_CARGO");
    assert!(
        hover.contains("const SAMPLE_CARGO: TrackingId = 1"),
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

/// A header line names the context, aggregate or service again in each of
/// its files, and each one shows what it names.
#[test]
fn a_header_line_shows_what_it_names() {
    let (session, path) = checked("shipping/cargo/commands.croft", None);
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "context Shipping", "Shipping");
    assert!(hover.contains("*A context*"), "{hover}");

    let hover = hover_at(state, &path, "aggregate Cargo", "Cargo");
    assert!(hover.contains("aggregate Cargo"), "{hover}");
    assert!(hover.contains("*An aggregate in `Shipping`*"), "{hover}");

    let file = definition_file(state, &path, "aggregate Cargo", "Cargo");
    assert!(file.ends_with("shipping/cargo/cargo.croft"), "{file:?}");

    let hover = hover_at(state, &path, "emit Routed", "Routed");
    assert!(hover.contains("event Routed"), "{hover}");

    let (session, folder) = scratch(
        "service-header",
        &[
            ("counter.croft", "context Ledger\n\nexport { Counter }\n\n// Counts.\nservice Counter\n\nfn one(): Int = 1\n"),
            ("more.croft", "context Ledger\nservice Counter\n\nfn two(): Int = 2\n"),
        ],
    );

    let path = folder.0.join("more.croft");
    let state = session.project_for(&path).expect("checked");
    let hover = hover_at(state, &path, "service Counter", "Counter");
    assert!(hover.contains("fn two(): Int"), "{hover}");
    assert!(hover.contains("Counts."), "{hover}");

    let hover = hover_at(state, &path, "context Ledger", "Ledger");
    assert!(hover.contains("*A context*"), "{hover}");
}

/// An adapter written as a header line, and split across files, shows all
/// of itself from any part, and each part's header line goes to the first.
#[test]
fn a_split_adapter_shows_every_part() {
    let (session, folder) = scratch(
        "adapter-header-line",
        &[
            (
                "clock.croft",
                "context Time\n\nport Clock {\n  fn now(): Int\n  fn later(): Int\n}\n",
            ),
            (
                "fixed.croft",
                "context Time\n\n// Always the same time.\nadapter Frozen for Clock\n\nstart: Int = 3\n\nfn now() = start\n",
            ),
            (
                "more.croft",
                "context Time\nadapter Frozen for Clock\n\nfn later(): Int = start + 1\n",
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

    let hover = hover_at(state, &path, "adapter Frozen", "Frozen");

    let outline = "adapter Frozen for Clock {\n  start: Int = 3\n  fn now()\n  fn later(): Int\n}";
    assert!(hover.contains(outline), "{hover}");
    assert!(hover.contains("Always the same time."), "{hover}");
    assert!(hover.contains("*An adapter in `Time`*"), "{hover}");

    let file = definition_file(state, &path, "adapter Frozen", "Frozen");
    assert!(file.ends_with("fixed.croft"), "{file:?}");

    let file = definition_file(state, &path, "adapter Frozen for Clock", "Clock");
    assert!(file.ends_with("clock.croft"), "{file:?}");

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
                "context Doors\n\n// Something's in the way.\nerror Blocked { reason: String, at: Int }\n",
            ),
            (
                "open.croft",
                "context Doors\n\nfn open(): Result<Int, Blocked> = Ok(1)\n\n\
                 fn tried(): Int = match open() {\n  Ok(n) -> n\n  Err(Blocked { reason: why, at }) -> at + why.length()\n}\n",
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
    let source = "context Words {\n    import { split, to_hex } from Std.Text\n    import { Map } from Std.Collections\n    import { max } from Std.Numbers\n\n    \
                  fn words(line: String): List<String> = line.split(\" \")\n}\n";

    let (session, folder) = scratch("standard-imports", &[("words.croft", source)]);
    let path = folder.0.join("words.croft");
    let state = session.project_for(&path).expect("checked");
    let line = "import { split, to_hex } from Std.Text";

    let hover = hover_at(state, &path, line, "split");
    assert!(
        hover.contains("fn split(separator: String): List<String>"),
        "{hover}"
    );
    assert!(
        hover.contains("*A method of `String`, from `Std.Text`*"),
        "{hover}"
    );

    // `to_hex` from `Std.Text` is `Int`'s, not `Bytes`'s, which is `Std.Encoding`'s.
    let hover = hover_at(state, &path, line, "to_hex");
    assert!(
        hover.contains("*A method of `Int`, from `Std.Text`*"),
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
    let tally = "context Ledger {\n    export { Tally, Counter }\n\n    // Keeps a total.\n    port Tally {\n        fn add(n: Int): Int\n    }\n\n    \
                 service Counter {\n        calls { Tally as tally }\n\n        fn total(): Int = {\n            let sum: Int = 0\n            set sum = tally.add(1)\n            sum\n        }\n    }\n}\n";

    let checks = "context Checks {\n    import { Counter as counter } from Ledger\n}\n";

    let (session, folder) = scratch(
        "aliases",
        &[("ledger.croft", tally), ("checks.croft", checks)],
    );
    let path = folder.0.join("ledger.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "set sum", "sum");
    assert!(hover.contains("sum: Int"), "{hover}");

    let hover = hover_at(state, &path, "calls { Tally as tally }", "tally");
    assert!(hover.contains("port Tally"), "{hover}");
    assert!(hover.contains("Keeps a total."), "{hover}");

    let path = folder.0.join("checks.croft");
    let hover = hover_at(state, &path, "Counter as counter", "counter");
    assert!(hover.contains("service Counter"), "{hover}");
}

/// A Clinic project with an enum whose variant has fields, an error with
/// fields, an aggregate with a factory and a command, and a function, each
/// given named arguments.
const CLINIC: &str = "context Clinic

error WrongAnswer

// What a patient is given.
enum Remedy {
    Rest
    // Some pills to take.
    Pills(
        // How many.
        count: Int,
        label: String,
    )
}

// What's missing.
error Shortfall {
    amount: Int
}

identity BedId for Bed: Int where Range(1, 9)

aggregate Bed {
    id: BedId
    sheets: Int

    error NotFound

    // Makes a bed.
    factory Open(
        // The bed's number.
        id: BedId,
        sheets: Int,
    ) = Bed { id, sheets }

    command Strip(by: Int) = {
        set sheets = sheets - by
    }
}

repository Beds for Bed

// How many pills a remedy gives.
fn pills_in(remedy: Remedy, extra: Int): Int = match remedy {
    Remedy.Pills(count, label) -> count + extra
    Remedy.Rest -> extra
}

fn short(): Shortfall = Shortfall { amount: 2 }

fn check(ok: Bool): Result<Unit, WrongAnswer> = {
    if ok {
        Ok(Unit)
    }
    Err(WrongAnswer)
}

service Ward {
    fn run(): Result<Unit, WrongAnswer> {
        calls { Beds }
    } = {
        let remedy = Remedy.Pills(count: 2, label: \"pills\")
        check(pills_in(remedy: remedy, extra: 1) == 3 && pills_in(Remedy.Rest, 0) == 0)?
        let bed = Bed.Open(id: 1, sheets: 4)
        check(short().amount == 2)
    }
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
        hover.contains("*A field of `Remedy.Pills` in `Clinic`*"),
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
        hover.contains("*A parameter of `pills_in` in `Clinic`*"),
        "{hover}"
    );
    assert!(!hover.contains("How many pills"), "{hover}");

    // A factory's parameter, on a line of its own with its doc.
    let line = "Bed.Open(id: 1";
    let hover = hover_at(state, &path, line, "id:");
    assert!(hover.contains("id: BedId"), "{hover}");
    assert!(hover.contains("The bed's number."), "{hover}");
    assert!(
        hover.contains("*A parameter of `Bed.Open` in `Clinic`*"),
        "{hover}"
    );

    let found = found_at(state, &path, line, "sheets:").expect("sheets is found");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    assert_eq!(span.line, 33, "the parameter's line");
}

/// A `/* */` comment directly above a declaration is its doc, the same as
/// `//` lines, shown without its stars.
#[test]
fn hover_shows_a_block_comment_as_doc() {
    let source = "/**
 * Pills and beds.
 */
context Clinic

/*
 * How many pills a day.
 *
 * Never more than four.
 */
const MOST: Int = 4

/* Counts the pills. */
fn pills(/* each day */ days: Int): Int = days * MOST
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

    let hover = hover_at(state, &path, "context Clinic", "Clinic");
    assert!(hover.contains("Pills and beds."), "{hover}");
}

/// A named argument to a constraint shows the parameter it gives a value
/// for: a declared constraint's as declared, and `Range`'s from the compiler.
#[test]
fn a_named_argument_to_a_constraint_shows_its_parameter() {
    let source = "context Stock

constraint Between(number: Int, low: Int, high: Int) = number >= low && number <= high

value Shelf {
    count: Int where Between(high: 9, low: 1)
    size: Int where Range(high: 99, low: 0)
}
";

    let (session, folder) = scratch("constraint-arguments", &[("stock.croft", source)]);
    let path = folder.0.join("stock.croft");
    let state = session.project_for(&path).expect("checked");
    assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);

    let line = "count: Int where Between(high: 9";
    let hover = hover_at(state, &path, line, "high:");
    assert!(hover.contains("```croft\nhigh: Int\n```"), "{hover}");
    assert!(
        hover.contains("*A parameter of `Between` in `Stock`*"),
        "{hover}"
    );

    let found = found_at(state, &path, line, "low:").expect("low is found");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    assert_eq!(span.line, 3, "the constraint's line");

    let hover = hover_at(state, &path, "size: Int where Range(", "low:");
    assert!(hover.contains("```croft\nlow: Number\n```"), "{hover}");
    assert!(hover.contains("*A parameter of `Range`*"), "{hover}");
}

/// A command's parameter and a port operation's, named where they're given.
#[test]
fn a_named_argument_to_a_command_or_port_shows_its_parameter() {
    let source = "context Ledger

port Tally {
    fn add(amount: Int): Int
}

adapter CountingTally for Tally {
    fn add(amount) = amount
}

identity PackId for Pack: Int where Range(1, 9)

aggregate Pack {
    id: PackId
    count: Int

    error NotFound

    factory Open(id: PackId) = Pack { id, count: 0 }

    command Grow(by: Int) = {
        set count = count + by
    }
}

service Run {
    fn run(): Result<Unit, Pack.Error> {
        calls { Tally }
    } = {
        let opened = Pack.Open(id: 1)?
        let grown = (issue Grow(by: 2) on opened)?
        let total = Tally.add(amount: 3)
        Ok(Unit)
    }
}
";

    let (session, folder) = scratch("command-arguments", &[("ledger.croft", source)]);
    let path = folder.0.join("ledger.croft");
    let state = session.project_for(&path).expect("checked");
    assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);

    let hover = hover_at(state, &path, "issue Grow(by: 2)", "by:");
    assert!(hover.contains("```croft\nby: Int\n```"), "{hover}");
    assert!(
        hover.contains("*A parameter of `Pack.Grow` in `Ledger`*"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "Tally.add(amount: 3)", "amount:");
    assert!(hover.contains("```croft\namount: Int\n```"), "{hover}");
    assert!(
        hover.contains("*A parameter of `Tally.add` in `Ledger`*"),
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
        hover.contains("*A variant of `Remedy` in `Clinic`*"),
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
    let ledger = "context Ledger

export { Counter }

// Counts.
service Counter {
    export { one }
    fn one(): Int = 1
}
";

    let checks = "context Checks

import { Counter } from Ledger

fn missing(): Result<Int, Std.Files.FileError> = Err(Std.Files.FileError.NotFound)

fn code(error: Std.Files.FileError): Int = match error {
    Std.Files.FileError.NotFound -> 1
    _ -> 2
}

service Sums {
    fn sum(): Int = Ledger.Counter.one()
}

fn priced(): Std.Collections.Map<String, Std.Numbers.Decimal<2>> = [\"tea\": 1.25]
";

    let (session, folder) = scratch(
        "qualified-parts",
        &[("ledger.croft", ledger), ("checks.croft", checks)],
    );
    let path = folder.0.join("checks.croft");
    let state = session.project_for(&path).expect("checked");
    assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);

    let line = "    fn sum(): Int = Ledger.Counter.one()";
    let hover = hover_at(state, &path, line, "Ledger");
    assert!(hover.contains("*A context*"), "{hover}");
    let file = definition_file(state, &path, line, "Ledger");
    assert!(file.ends_with("ledger.croft"), "{file:?}");

    let hover = hover_at(state, &path, line, "Counter");
    assert!(hover.contains("service Counter"), "{hover}");

    let line = "    Std.Files.FileError.NotFound -> 1";
    let hover = hover_at(state, &path, line, "Std");
    assert!(hover.contains("context Std.Files"), "{hover}");
    let hover = hover_at(state, &path, line, "Files");
    assert!(hover.contains("context Std.Files"), "{hover}");

    let line = "= Err(Std.Files.FileError.NotFound)";
    let hover = hover_at(state, &path, line, "Std.Files.FileError.NotFound)");
    assert!(hover.contains("context Std.Files"), "{hover}");

    let line = "fn priced()";
    let hover = hover_at(state, &path, line, "Std");
    assert!(hover.contains("Std.Collections"), "{hover}");
    let hover = hover_at(state, &path, line, "Collections");
    assert!(hover.contains("Std.Collections"), "{hover}");
    let hover = hover_at(state, &path, line, "Map");
    assert!(hover.contains("Map<K, V>"), "{hover}");
    let hover = hover_at(state, &path, line, "Decimal");
    assert!(hover.contains("Decimal"), "{hover}");
    assert!(hover.contains("Std.Numbers"), "{hover}");
}

/// A variant's own name, where its enum declares it, shows the variant as it
/// does where it's used, and goes to itself.
#[test]
fn a_variant_where_it_is_declared_shows_the_variant() {
    let source = "context Shop {\n    enum Direction { North, South }\n\n    enum Discount {\n        Plain\n        // Off by a share.\n        Sale(percent: Int where Range(1, 90))\n    }\n\n    \
                  fn first(): Discount = Discount.Plain\n}\n";

    let (session, folder) = scratch("variant-declarations", &[("shop.croft", source)]);
    let path = folder.0.join("shop.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "enum Direction", "South");
    assert!(
        hover.contains("*A variant of `Direction` in `Shop`*"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "        Plain", "Plain");
    assert!(
        hover.contains("*A variant of `Discount` in `Shop`*"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "Sale(percent", "Sale");
    assert!(
        hover.contains("Sale(percent: Int where Range(1, 90))"),
        "{hover}"
    );
    assert!(hover.contains("Off by a share."), "{hover}");

    let found = found_at(state, &path, "Sale(percent", "Sale").expect("found");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    assert_eq!((span.line, span.column), (7, 9));
}

/// In an identity's line, the aggregate or entity after `for` and the type
/// it's built on show what they are.
#[test]
fn an_identity_line_shows_what_it_names() {
    let source = "context Games {\n    identity BoardId for Board: Int where Range(1, 9)\n    \
                  identity TileId for Board.Tile: String where Length(1, 4)\n\n    \
                  // A board of tiles.\n    aggregate Board {\n        id: BoardId\n\n        \
                  entity Tile {\n            id: TileId\n        }\n    }\n}\n";

    let (session, folder) = scratch("identity-lines", &[("games.croft", source)]);
    let path = folder.0.join("games.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "identity BoardId", "Board:");
    assert!(hover.contains("aggregate Board"), "{hover}");
    assert!(hover.contains("A board of tiles."), "{hover}");

    let hover = hover_at(state, &path, "identity BoardId", "Int");
    assert!(hover.contains("Int"), "{hover}");

    let hover = hover_at(state, &path, "identity TileId", "Tile:");
    assert!(hover.contains("entity Tile"), "{hover}");

    let hover = hover_at(state, &path, "identity TileId", "Board.");
    assert!(hover.contains("aggregate Board"), "{hover}");

    let hover = hover_at(state, &path, "identity TileId", "String");
    assert!(hover.contains("String"), "{hover}");

    let found = found_at(state, &path, "identity BoardId", "Board:").expect("found");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    assert_eq!((span.line, span.column), (6, 15));
}

/// A repository's operations and the parameters of a port's or repository's
/// operations, where they're declared.
#[test]
fn repository_operations_and_parameters_where_they_are_declared() {
    let source = "context Shop {\n    identity ShelfId for Shelf: Int where Range(1, 99)\n\n    \
                  aggregate Shelf {\n        id: ShelfId\n    }\n\n    \
                  repository Shelves for Shelf {\n        // Finds a shelf.\n        \
                  fn find(id: ShelfId): Result<Option<Shelf>, StorageError>\n    }\n\n    \
                  port Clock {\n        fn after(seconds: Int): Int\n    }\n}\n";

    let (session, folder) = scratch("repository-operations", &[("shop.croft", source)]);
    let path = folder.0.join("shop.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "fn find", "find");
    assert!(
        hover.contains("fn find(id: ShelfId): Result<Option<Shelf>, StorageError>"),
        "{hover}"
    );
    assert!(hover.contains("Finds a shelf."), "{hover}");
    assert!(
        hover.contains("*An operation of `Shelves` in `Shop`*"),
        "{hover}"
    );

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
    let source = "context Clinic {\n    export { give }\n\n    error Overdosed\n    constraint Overdose(mg: Int, most: Int) = mg <= most\n\n    \
                  fn give(mg: Int): Result<Int, Overdosed> {\n        mg where Overdose(4000) or Overdosed\n    } = mg\n}\n\n\
                  domain Ward {\n    contexts { Clinic }\n\n    calls { Files as files } from Std.Files\n} = {\n    Unit\n}\n";

    let (session, folder) = scratch("calls-from", &[("ward.croft", source)]);
    let path = folder.0.join("ward.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "} from Std.Files", "Std");
    assert!(hover.contains("Files"), "{hover}");
    assert!(hover.contains("*A standard context*"), "{hover}");

    let hover = hover_at(state, &path, "mg where Overdose(4000)", "mg");
    assert!(hover.contains("mg: Int"), "{hover}");

    let found = found_at(state, &path, "mg where Overdose(4000)", "mg").expect("mg is found");
    let (span, _) = lookup::definition(state, &found).expect("a definition");
    assert_eq!((span.line, span.column), (7, 13));
}

/// `debug` and `debug_stop` show what they do, and completion offers them.
#[test]
fn debug_shows_what_it_does() {
    let source = "context Ward {\n    fn doubled(mg: Int): Int = debug(mg * 2)\n    fn stopped(mg: Int): Int = debug_stop(mg)\n}\n";

    let (session, folder) = scratch("debug", &[("ward.croft", source)]);
    let path = folder.0.join("ward.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "debug(mg * 2)", "debug");
    assert!(hover.contains("fn debug(value: T): T"), "{hover}");
    assert!(hover.contains("error output"), "{hover}");

    let hover = hover_at(state, &path, "debug_stop(mg)", "debug_stop");
    assert!(hover.contains("fn debug_stop(value: T): T"), "{hover}");
}

/// Targets that keep strings of different sizes: 64 characters on
/// `desktop` and `atari_st`, and the default 32 on `spectrum_48k`. Neither
/// `desktop` nor `atari_st` names a compiler, so both are laid out as this
/// machine, while z88dk gives `spectrum_48k` 2-byte pointers.
const TARGETS: &str = "[package]\nname = \"notes\"\nversion = \"0.1.0\"\n\n\
                       [target.desktop]\nmain = \"Start.run\"\nstrings_length = 64\n\n\
                       [target.atari_st]\nmain = \"Start.run\"\nstrings_length = 64\n\n\
                       [target.spectrum_48k]\nmain = \"Start.run\"\ncc = \"zcc +zx\"\n";

/// A program with sized fields, `let`s, parameters and results.
const NOTES: &str = "context Notes

export { label, shout }

value Note {
  text: String where Length(0, 40)
  tag: String
  count: Int where Range(0, 200)
}

fn label(): String = \"Hi \" + \"there\"

fn shout(words: String): String = words + \"!\"

service Start {
  fn run(): Unit {
    calls { Console }
  } = {
    let greeting = \"Good evening\"
    let names: List<String> where Length(0, 12) = []
    set names = names.add(greeting)
    let note = Note { text: \"a\", tag: \"b\", count: 3 }
    Console.print(shout(greeting) + label())
    Console.print(names.length().to_string() + note.tag)
    Console.print(echo(greeting))
  }

  fn echo(text: String): String = text
}
";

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

    let hover = hover_at(state, &path, "text: String where", "text");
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
        hover
            .contains("up to 64 characters, 68 bytes on desktop and atari_st, from strings_length"),
        "{hover}"
    );
    assert!(
        hover.contains("up to 32 characters, 34 bytes on spectrum_48k, from strings_length"),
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
        hover.contains("up to 32 characters, 34 bytes on spectrum_48k, from strings_length"),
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

    let hover = hover_at(state, &path, "let names", "names");
    assert!(
        hover.contains("12 items, 820 bytes on desktop and atari_st, from your Length"),
        "{hover}"
    );
    assert!(
        hover.contains("12 items, 410 bytes on spectrum_48k, from your Length"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "fn label()", "label");
    assert!(
        hover.contains("up to 8 characters, 12 bytes on desktop and atari_st, from the body"),
        "{hover}"
    );
    assert!(
        hover.contains("up to 8 characters, 10 bytes on spectrum_48k, from the body"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "shout(greeting)", "shout");
    assert!(
        hover.contains("up to 32 characters, 34 bytes on spectrum_48k, from strings_length"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "fn shout(words", "words");
    assert!(
        hover.contains(
            "up to 64 characters, borrowed (16 bytes) on desktop and atari_st, from strings_length"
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
                    [target.desktop]\nmain = \"Start.run\"\n";
    let (session, folder) = scratch(
        "desktop-pointers",
        &[("notes.croft", NOTES), ("croft.toml", manifest)],
    );
    let path = folder.0.join("notes.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "fn shout(words", "words");
    assert!(
        hover.contains("up to 32 characters, borrowed (16 bytes), from strings_length"),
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
    // Every target laid out alike, so only `strings_length` tells them apart.
    let targets = TARGETS.replace(
        "strings_length = 64\n",
        "strings_length = 64\ncc = \"zcc\"\n",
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
             `atari_st`; `Length(0, 1)` would save 63 bytes per `Note`"
                .to_string()
        )),
        "{messages:#?}"
    );
    assert!(
        messages.contains(&(
            7,
            "size hint: `Note.tag` never holds more than 1 character on `spectrum_48k`; \
             `Length(0, 1)` would save 31 bytes per `Note`"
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
    let source = "context Shop {\n  const MOST: Int = 9\n  \
                  const MAX_N: Int where Range(0, MOST) = 3\n\n  \
                  fn twice(): Int = MAX_N * 2\n}\n";

    let (session, folder) = scratch("constant-constraints", &[("shop.croft", source)]);
    let path = folder.0.join("shop.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "MAX_N * 2", "MAX_N");
    assert!(
        hover.contains("const MAX_N: Int where Range(0, MOST) = 3"),
        "{hover}"
    );

    let hover = hover_at(state, &path, "Range(0, MOST)", "MOST");
    assert!(hover.contains("const MOST: Int = 9"), "{hover}");
}

/// An identity's `value` is the number it's built on, and its hover says so.
#[test]
fn an_identity_value_shows_its_type() {
    let source = "context Shipping {\n  \
                  identity TrackingId for Cargo: Int where Range(1, 999)\n  \
                  aggregate Cargo { id: TrackingId }\n\n  \
                  fn next(id: TrackingId): TrackingId = TrackingId(id.value + 1)\n}\n";

    let (session, folder) = scratch("identity-value", &[("shipping.croft", source)]);
    let path = folder.0.join("shipping.croft");
    let state = session.project_for(&path).expect("checked");

    let hover = hover_at(state, &path, "id.value + 1", "value");
    assert!(hover.contains("value: Int"), "{hover}");
    assert!(hover.contains("*A field of `TrackingId`*"), "{hover}");

    let hover = hover_at(state, &path, "= TrackingId(id.value", "TrackingId");
    assert!(hover.contains("identity TrackingId for Cargo"), "{hover}");
}

/// Two targets with the same settings, so a size that's the same on both
/// is given once, for every target.
const TWO_TARGETS: &str = "[package]\nname = \"kinds\"\nversion = \"0.1.0\"\n\n\
                           [target.desktop]\nmain = \"Start.run\"\npointer_size = 8\nalignment = 8\n\n\
                           [target.desktop.adapters]\nSay = \"QuietSay\"\n\n\
                           [target.laptop]\nmain = \"Start.run\"\npointer_size = 8\nalignment = 8\n\n\
                           [target.laptop.adapters]\nSay = \"QuietSay\"\n";

/// A program with a value of every kind a hover sizes: enums with and
/// without fields, an identity, packed flags, a port and an adapter whose
/// parameters have no types written, and operations that give back `Unit`.
const KINDS: &str = "context Probe

export { level, shade, Spot }

import { trim } from Std.Text

value Spot { x: Int, y: Int }

value Flags { lit: Bool, shut: Bool }

enum Direction { North, East, South, West }

enum Shape {
  Dot
  Circle(radius: Int)
  Box(width: Int, height: Int)
}

identity CrateId for Crate: Int where Range(1, 9)

aggregate Crate {
  id: CrateId
}

port Say {
  fn write(text: String where Length(0, 40))
  fn go(direction: Int where Range(0, 3), at: Spot): Int
  fn take(most: Int where Range(1, 100)): Bytes where Length(0, most)
}

adapter QuietSay for Say {
  fn write(text) = native quiet_write(text)
  fn go(direction, at) = native quiet_go(direction, at)
  fn take(most) = native quiet_take(most)
}

fn level(step: Int where Range(0, 99)): Int = step + 1

fn shade(shape: Shape, facing: Direction): Int = match shape {
  Shape.Dot -> 0
  Shape.Circle(radius) -> radius
  Shape.Box(width, height) -> width * height
}

service Start {
  fn run() {
    calls { Console, Say }
  } = {
    let spot = Spot { x: 1, y: 2 }
    set spot = spot with { x: 3 }
    let shape = Shape.Circle(4)
    let trimmed = \" hi \".trim()
    Console.print(trimmed)
    Say.write(\"a\")
    Console.print(Say.go(level(1), spot).to_string() + shade(shape, Direction.North).to_string())
    Console.print(Say.take(100).length().to_string())
    tell()
  }

  fn tell() {
    calls { Console }
  } = Console.print(\"x\")
}
";

/// The hover for `word` in `KINDS`, on the first line containing `line`.
fn kinds_hover(name: &str, line: &str, word: &str) -> String {
    let (session, folder) = scratch(name, &[("kinds.croft", KINDS), ("croft.toml", TWO_TARGETS)]);
    let path = folder.0.join("kinds.croft");
    let state = session.project_for(&path).expect("checked");

    hover_at(state, &path, line, word)
}

/// Something that gives back `Unit` has no size worth showing.
#[test]
fn a_unit_result_shows_no_size() {
    for (line, word) in [
        ("Console.print(trimmed)", "print"),
        ("fn write(text: String", "write"),
        ("fn write(text)", "write"),
        ("fn tell()", "tell"),
        ("    tell()", "tell"),
    ] {
        let hover = kinds_hover("unit-results", line, word);
        assert!(!hover.contains("byte"), "{word}: {hover}");
    }
}

/// An adapter's parameter written without a type shows what the port's
/// parameter shows: the C function takes the port's types.
#[test]
fn an_adapter_parameter_shows_the_ports_size() {
    let hover = kinds_hover("adapter-text", "fn write(text)", "text");
    assert!(
        hover.contains("up to 40 characters, borrowed (16 bytes), from your Length (every target)"),
        "{hover}"
    );

    let hover = kinds_hover("adapter-number", "fn go(direction, at)", "direction");
    assert!(hover.contains("4 bytes (every target)"), "{hover}");

    let hover = kinds_hover("adapter-record", "fn go(direction, at)", "at");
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
    let hover = kinds_hover("record-let", "let spot", "spot");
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

/// An identity, a packed `Bool` and a `let` that borrows its text say why
/// they're as small as they are.
#[test]
fn small_sizes_say_why() {
    let hover = kinds_hover("identity-size", "  id: CrateId", "id");
    assert!(
        hover.contains("1 byte, from the Range on `CrateId` (every target)"),
        "{hover}"
    );

    let hover = kinds_hover("packed-bool", "value Flags", "lit");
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
                "context Parcels\n\nfn summary(parcel: Parcel): String = \"weighs {parcel.weight},\n  {label(parcel)}\"\n",
            ),
            (
                "parcels.croft",
                "context Parcels\n\nvalue Parcel {\n  weight: Int\n}\n\nfn label(parcel: Parcel): String = \"parcel\"\n",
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
            "context Energy\n\nfn shown(energy: Float, bay: Int): String = \"{energy:.9} {bay:+05}\"\n\nfn padded(bay: Int): String = bay.format(\"*^8x\")\n",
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
const PROBE: &str = "context Probe {
  fn work(items: List<String> where Length(0, 200)): Int = items.reverse().length()

  service Start {
    fn run(): Unit {
      calls { Arguments, Console }
    } = {
      Console.print(debug(work(Arguments.all())).to_string())
    }
  }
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
    let manifest = "[package]\nname = \"probe\"\n\n[target.desktop]\nmain = \"Start.run\"\n\n\
                    [target.release]\nmain = \"Start.run\"\ndebug = false\n\n\
                    [target.spectrum_48k]\nmain = \"Start.run\"\ndebug = false\n";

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
                8,
                "`debug` is turned off for target `release`: take it out, or remove \
                 `debug = false` from `[target.release]`"
                    .to_string()
            ),
            (
                8,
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
    let source = "context Probe {
  fn far(x: Float): Float = x * -16777217

  service Start {
    fn run(): Unit {
      calls { Console }
    } = {
      Console.print(far(2.0).to_string())
    }
  }
}
";
    let manifest = "[package]\nname = \"probe\"\n\n[target.desktop]\nmain = \"Start.run\"\n\n\
                    [target.zx]\nmain = \"Start.run\"\ncc = \"zcc +zx -compiler=sdcc\"\n";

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
            2,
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
    let source = PROBE.replace("debug(work(Arguments.all()))", "work(Arguments.all())");
    let manifest =
        "[package]\nname = \"probe\"\n\n[target.small]\nmain = \"Start.run\"\nstack = 4000\n\n\
                    [target.roomy]\nmain = \"Start.run\"\nstack = 100000\n\n\
                    [target.tiny]\nmain = \"Start.run\"\nstack = 3000\n";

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

/// A file with a domain and no croft.toml gets the `desktop` target
/// `croft check` gives it: its rules are applied, and what's reported about
/// it shows at the domain's name with the note `croft check` prints.
#[test]
fn a_project_without_croft_toml_checks_its_desktop_target() {
    let folder = std::env::temp_dir().join(format!("croft-lsp-no-manifest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let folder = ScratchFolder(folder.canonicalize().unwrap());

    // `work` keeps twenty lists of up to 1800 strings, each under 64 KiB,
    // so they stay on the stack and take more than its 1 MiB.
    let source = "context Probe {
  export { Start, Talk }

  port Talk {
    fn say(text: String)
  }

  fn work(items: List<String> where Length(0, 1800)): Int = items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length() + items.reverse().length()

  service Start {
    export { run }

    fn run(): Unit {
      calls { Arguments, Console }
    } = {
      Console.print(work(Arguments.all()).to_string())
    }
  }
}

domain Big {
  contexts { Probe }
  import { Start } from Probe
} = {
  Start.run()
}
";

    let path = folder.0.join("big.croft");
    std::fs::write(&path, source).unwrap();

    let mut session = Session::new(Some(folder.0.clone()));
    session.refresh(&path).expect("the project loads");
    let state = session.project_for(&path).expect("checked");

    assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);

    let built = super::built_diagnostics(&state.analysis.program, &state.target_diagnostics);
    let messages = lines_and_messages(&built);

    assert_eq!(messages.len(), 1, "{messages:#?}");
    assert_eq!(messages[0].0, 21, "{messages:#?}");
    assert!(
        messages[0]
            .1
            .starts_with("the deepest stack on `desktop` takes at least "),
        "{messages:#?}"
    );

    // A port with no adapter on the target it gets is shown at the domain.
    let calls_talk = source.replace(
        "calls { Arguments, Console }",
        "calls { Arguments, Console, Talk }",
    );
    session.open(
        path.clone(),
        calls_talk.replace("Console.print(", "Talk.say(\"hi\")\n      Console.print("),
    );
    session.refresh(&path).expect("the project loads");
    let state = session.project_for(&path).expect("checked");
    let domain = (state.analysis.program.domains.first()).map(|domain| domain.name.span);

    let placed: Vec<_> = (state.diagnostics.iter())
        .filter_map(|diagnostic| super::placed(diagnostic, domain))
        .map(|(span, message)| (span.line, message))
        .collect();

    assert_eq!(
        placed,
        vec![(
            22,
            "target `desktop` has no adapter for port `Talk`\nnote: there is no croft.toml, so \
             the program runs its domain on one `desktop` target with no adapters; add a \
             croft.toml to change that"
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
        ("money/pricing.croft", "context Pricing {\n  export { price }\n\n  fn price(count: Int): Int = count * 5\n}\n"),
        ("shop/croft.toml", "[package]\nname = \"shop\"\n\n[dependencies]\nmoney = { path = \"../money\" }\n\n[target.desktop]\n"),
        ("shop/shop.croft", "context Till {\n  import { price } from Money.Pricing\n  export { total }\n\n  fn total(): Int = price(3)\n}\n\ndomain Shop {\n  contexts {\n    Till uses Money.Pricing\n  }\n\n  import { total } from Till\n} = {\n  let pence = total()\n}\n"),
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
    let path = shop.join("shop.croft");
    let mut session = Session::new(Some(shop.clone()));
    session.refresh(&path).expect("the project loads");

    let state = session.project_for(&path).expect("checked");
    assert_eq!(state.diagnostics, []);

    let pricing = money.join("pricing.croft");
    let file = definition_file(state, &path, "fn total(): Int = price(3)", "price");
    assert_eq!(file.canonicalize().unwrap(), pricing);

    let file = definition_file(state, &path, "from Money.Pricing", "Pricing");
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
        ("pricing.croft", "context Pricing {\n  export { price }\n\n  fn price(count: Int): Int = count * 5\n}\n"),
        ("examples/demo/croft.toml", "[package]\nname = \"demo\"\n\n[dependencies]\nmoney = { path = \"../..\" }\n\n[target.desktop]\n"),
        ("examples/demo/demo.croft", "context Till {\n  import { price } from Money.Pricing\n  export { total }\n\n  fn total(): Int = price(3)\n}\n\ndomain Shop {\n  contexts {\n    Till uses Money.Pricing\n  }\n\n  import { total } from Till\n} = {\n  let pence = total()\n}\n"),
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
    let program = demo.join("demo.croft");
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

    let file = definition_file(state, &program, "fn total(): Int = price(3)", "price");
    assert_eq!(file.canonicalize().unwrap(), pricing);

    // The package's own file still belongs to the package's project.
    let state = session.project_for(&pricing).expect("checked");
    assert!(state.file_at(&program).is_none());

    std::fs::remove_dir_all(money).ok();
}

/// The editor reads the adapter tables of a package too, so a target that
/// binds a package's adapter without saying which machine it's for shows
/// the error at the binding in croft.toml.
#[test]
fn a_package_adapter_needs_the_target_machine() {
    let folder = std::env::temp_dir().join(format!("croft_lsp_machine_{}", std::process::id()));
    std::fs::remove_dir_all(&folder).ok();

    let files = [
        ("freight/croft.toml", "[package]\nname = \"freight\"\n\n[adapter.NativeDisplay]\nnative = [\"c/board.c\"]\n\n[adapter.NativeDisplay.desktop]\nnative = [\"c/desktop.c\"]\n\n[adapter.NativeDisplay.spectrum]\nnative = [\"c/spectrum.c\"]\n"),
        ("freight/dispatch.croft", "context Dispatch {\n  export { Display, NativeDisplay }\n\n  port Display {\n    fn bay(): Int\n  }\n\n  adapter NativeDisplay for Display {\n    fn bay() = native board_bay()\n  }\n}\n"),
        ("yard/croft.toml", "[package]\nname = \"yard\"\n\n[dependencies]\nfreight = { path = \"../freight\" }\n\n[target.zx]\n\n[target.zx.adapters]\nDisplay = \"NativeDisplay\"\n"),
        ("yard/yard.croft", "context Gate {\n  export { Report }\n\n  service Report {\n    export { run }\n\n    fn run(): Int {\n      calls { Display } from Freight.Dispatch\n    } = Display.bay()\n  }\n}\n\ndomain Yard {\n  contexts {\n    Gate uses Freight.Dispatch\n  }\n\n  import { Report } from Gate\n} = {\n  let bay = Report.run()\n}\n"),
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
            10,
            "`NativeDisplay` has C for the machines `desktop` and `spectrum`, but target `zx` doesn't say which machine it's for: add one under `[target.zx]`, such as `machine = \"desktop\"`".to_string()
        )]
    );

    std::fs::remove_dir_all(folder).ok();
}

/// A screen whose width two targets set in croft.toml, drawn on at a
/// column only the narrower one doesn't have.
const SCREEN: &str = "context Screen {
  export { COLUMNS, LAST_COLUMN, Draw }

  const COLUMNS: Int = 40
  const LAST_COLUMN: Int = COLUMNS - 1

  fn draw(column: Int where Range(0, LAST_COLUMN)): Int = column

  service Draw {
    fn run(): Int = draw(34)
  }
}
";

/// `SCREEN`'s croft.toml: `desktop` keeps the code's width, `spectrum` sets
/// 32 and `amstrad` 36.
const SCREEN_TARGETS: &str = "[package]\nname = \"screen\"\n\n[target.desktop]\nmain = \"Draw.run\"\n\n\
     [target.spectrum]\nmain = \"Draw.run\"\n\n[target.spectrum.constants]\nCOLUMNS = 32\n\n\
     [target.amstrad]\nmain = \"Draw.run\"\n\n[target.amstrad.constants]\n\"Screen.COLUMNS\" = 36\n";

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
