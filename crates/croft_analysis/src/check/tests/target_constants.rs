//! Constants a target sets in `[target.<name>.constants]`: only exported
//! ones, named as the plan says, each value checked against the
//! constant's type and constraints, and every check that reads them done
//! again for the target.

use croft_syntax::{parse, SourceId};

use crate::manifest::Manifest;
use crate::program::Program;

/// A screen whose last column is worked out from its width, with a
/// constant it doesn't export, and a service that draws at column 35.
const SCREEN: &str = "context Screen {
  export { COLUMNS, LAST_COLUMN, FAST, TITLE, PRICE, Draw }

  const COLUMNS: Int where Range(1, 40) = 40
  const LAST_COLUMN: Int = COLUMNS - 1
  const FAST: Bool = false
  const TITLE: String where Length(0, 8) = \"Croft\"
  const PRICE: Float = 2.5
  const SPACE: Int = 32

  fn draw(column: Int where Range(0, LAST_COLUMN)): Int = column

  service Draw {
    fn run(): Int = draw(35)
  }
}
";

/// A croft.toml with a `wide` target that sets nothing and a `small` one
/// whose constants table is `constants`.
fn manifest(constants: &str) -> String {
    format!(
        "[package]\nname = \"screen\"\n\n[target.wide]\nmain = \"Draw.run\"\n\n[target.small]\nmain = \"Draw.run\"\n\n[target.small.constants]\n{constants}\n"
    )
}

/// The program `sources` make with `toml`, checked with the code's values.
fn checked(sources: &[&str], toml: &str) -> Program {
    let manifest = Manifest::parse(toml, SourceId(99)).unwrap_or_else(|e| panic!("{}", e.message));

    let files = (sources.iter().enumerate())
        .map(|(index, text)| parse(text, SourceId(index as u32)).expect("valid syntax"))
        .collect();

    crate::check(files, Some(manifest)).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

/// The errors checking `sources` for `target` gives, or none.
fn target_errors(sources: &[&str], toml: &str, target: &str) -> Vec<String> {
    let program = checked(sources, toml);

    match crate::check_for_target(&program, target) {
        Some(Err(errors)) => errors.into_iter().map(|error| error.message).collect(),
        _ => Vec::new(),
    }
}

/// The errors checking `SCREEN` for `small` gives, with `constants`.
fn small_errors(constants: &str) -> Vec<String> {
    target_errors(&[SCREEN], &manifest(constants), "small")
}

#[test]
fn checks_a_call_again_with_the_targets_constants() {
    assert_eq!(
        small_errors("COLUMNS = 32"),
        vec!["on target `small`, `draw` is given `35` for `column`, which breaks `Range(0, LAST_COLUMN)`, and `LAST_COLUMN` is 31 there"]
    );
}

#[test]
fn a_target_that_sets_nothing_is_built_as_checked() {
    let program = checked(&[SCREEN], &manifest("COLUMNS = 32"));

    assert!(crate::check_for_target(&program, "wide").is_none());
}

#[test]
fn a_constant_worked_out_from_others_is_worked_out_for_the_target() {
    let program = checked(&[SCREEN], &manifest("COLUMNS = 36"));

    let Some(Ok(small)) = crate::check_for_target(&program, "small") else {
        panic!("`small` should check");
    };

    let model = crate::Model::new(&small);
    let last = &small.contexts["Screen"].consts[1].value;

    assert_eq!(model.whole_number("Screen", last), Some(35));
}

#[test]
fn an_override_of_a_worked_out_constant_wins() {
    assert_eq!(
        small_errors("COLUMNS = 36\nLAST_COLUMN = 30"),
        vec!["on target `small`, `draw` is given `35` for `column`, which breaks `Range(0, LAST_COLUMN)`, and `LAST_COLUMN` is 30 there"]
    );
}

#[test]
fn sets_bool_and_string_constants() {
    assert!(small_errors("FAST = true\nTITLE = \"Spectrum\"").is_empty());
}

#[test]
fn a_value_must_keep_the_constants_constraints() {
    assert_eq!(
        small_errors("TITLE = \"ZX Spectrum\""),
        vec!["[target.small.constants] sets `TITLE` to \"ZX Spectrum\", but `TITLE` must satisfy `Length(0, 8)`"]
    );
}

#[test]
fn a_whole_number_must_keep_its_range() {
    let errors = small_errors("COLUMNS = 0");

    assert!(
        errors.contains(&"[target.small.constants] sets `COLUMNS` to 0, but `COLUMNS` must satisfy `Range(1, 40)`".to_string()),
        "{errors:#?}"
    );
}

#[test]
fn a_value_must_be_of_the_constants_type() {
    assert_eq!(
        small_errors("COLUMNS = \"wide\""),
        vec!["[target.small.constants] sets `COLUMNS` to \"wide\", but `COLUMNS` is an `Int`"]
    );
}

#[test]
fn only_int_bool_and_string_constants_can_be_set() {
    assert_eq!(
        small_errors("PRICE = 3"),
        vec!["[target.small.constants] sets `PRICE`, but `PRICE` is a `Float`, and croft.toml can only set `Int`, `Bool` and `String` constants for now"]
    );
}

#[test]
fn a_constant_that_isnt_exported_cant_be_set() {
    assert_eq!(
        small_errors("\"Screen.SPACE\" = 1"),
        vec!["[target.small.constants] sets `Screen.SPACE`, but `Screen` doesn't export `SPACE`, so croft.toml can't change it"]
    );
    assert_eq!(
        small_errors("SPACE = 1"),
        vec!["[target.small.constants] sets `SPACE`, but `Screen` doesn't export `SPACE`, so croft.toml can't change it"]
    );
}

#[test]
fn a_name_that_isnt_a_constant_says_the_nearest() {
    assert_eq!(
        small_errors("COLUMS = 32"),
        vec!["[target.small.constants] sets `COLUMS`, but no context exports a constant by that name. Did you mean `COLUMNS`?"]
    );
    assert_eq!(
        small_errors("\"Screen.WIDTH\" = 32"),
        vec!["[target.small.constants] sets `Screen.WIDTH`, but no context exports a constant by that name"]
    );
}

#[test]
fn a_constant_set_twice_is_an_error() {
    assert_eq!(
        small_errors("COLUMNS = 38\n\"Screen.COLUMNS\" = 39"),
        vec!["[target.small.constants] sets `Screen.COLUMNS` again: it's already set as `COLUMNS`, so give it one value"]
    );
}

/// A second context exporting its own `COLUMNS`.
const PANEL: &str = "context Panel {
  export { COLUMNS }

  const COLUMNS: Int = 20
}
";

#[test]
fn a_bare_name_two_contexts_export_needs_its_context() {
    let toml = manifest("COLUMNS = 32");

    assert_eq!(
        target_errors(&[SCREEN, PANEL], &toml, "small"),
        vec!["[target.small.constants] sets `COLUMNS`, but `Panel` and `Screen` both export a constant by that name. Write which one you mean, such as `\"Screen.COLUMNS\"`."]
    );

    let toml = manifest("\"Panel.COLUMNS\" = 10");

    assert!(target_errors(&[SCREEN, PANEL], &toml, "small").is_empty());
}

#[test]
fn reads_the_settings_in_croft_toml() {
    let toml = manifest("COLUMNS = 32\nFAST = true\n\"Air.Screen.TITLE\" = \"ZX\"");
    let manifest = Manifest::parse(&toml, SourceId(0)).unwrap();
    let small = manifest.target("small").unwrap();

    let written: Vec<(String, String)> = (small.constants.iter())
        .map(|setting| (setting.name.name.clone(), setting.value.written()))
        .collect();

    assert_eq!(
        written,
        [
            ("COLUMNS".to_string(), "32".to_string()),
            ("FAST".to_string(), "true".to_string()),
            ("Air.Screen.TITLE".to_string(), "\"ZX\"".to_string()),
        ]
    );
}

#[test]
fn a_value_croft_toml_cant_give_is_an_error() {
    let error = |constants: &str| {
        Manifest::parse(&manifest(constants), SourceId(0))
            .err()
            .map(|error| error.message)
    };

    assert_eq!(
        error("COLUMNS = [1, 2]").as_deref(),
        Some("[target.small.constants] sets `COLUMNS` to a list, but croft.toml can only give a constant a whole number, `true` or `false`, or text for now")
    );
    assert_eq!(
        error("COLUMNS = 5000000000").as_deref(),
        Some("[target.small.constants] sets `COLUMNS` to 5000000000, but an `Int` holds from -2147483648 to 2147483647")
    );
}

/// A map whose widest row the code leaves at 0, for targets to raise, with
/// a call at 64 that only fits a target that raises it that far, and a
/// third of it given to a call that takes 1 to 40.
const MAP: &str = "context Map {
  export { WIDEST, Draw }

  const WIDEST: Int where Range(0, 255) = 0

  fn draw(columns: Int where Range(1, WIDEST)): Int = columns
  fn fit(columns: Int where Range(1, 40)): Int = columns

  service Draw {
    fn run(): Int = draw(64) + fit(WIDEST / 3)
  }
}
";

/// A croft.toml whose `wide` target's constants table is `wide` and whose
/// `small` one's is `small`, each left out when it's empty.
fn two_targets(wide: &str, small: &str) -> String {
    let table = |name: &str, constants: &str| match constants.is_empty() {
        true => format!("[target.{name}]\nmain = \"Draw.run\"\n\n"),
        false => format!(
            "[target.{name}]\nmain = \"Draw.run\"\n\n[target.{name}.constants]\n{constants}\n\n"
        ),
    };

    format!(
        "[package]\nname = \"map\"\n\n{}{}",
        table("wide", wide),
        table("small", small)
    )
}

#[test]
fn a_target_can_raise_a_constant_past_the_codes_value() {
    let toml = two_targets("WIDEST = 96", "WIDEST = 64");
    let program = checked(&[MAP], &toml);

    for target in ["wide", "small"] {
        assert!(
            matches!(crate::check_for_target(&program, target), Some(Ok(_))),
            "{target}"
        );
    }
}

#[test]
fn each_target_checks_only_its_own_values() {
    let toml = two_targets("WIDEST = 96", "WIDEST = 32");

    assert!(target_errors(&[MAP], &toml, "wide").is_empty());
    assert_eq!(
        target_errors(&[MAP], &toml, "small"),
        vec!["on target `small`, `draw` is given `64` for `columns`, which breaks `Range(1, WIDEST)`, and `WIDEST` is 32 there"]
    );
}

#[test]
fn a_target_that_sets_nothing_checks_the_codes_values() {
    let toml = two_targets("WIDEST = 96", "");
    let program = checked(&[MAP], &toml);

    assert!(matches!(
        crate::check_for_target(&program, "wide"),
        Some(Ok(_))
    ));
    assert_eq!(
        target_errors(&[MAP], &toml, "small"),
        vec![
            "on target `small`, `draw` is given `64` for `columns`, which breaks `Range(1, WIDEST)`",
            "on target `small`, `fit` is given `0` for `columns`, which breaks `Range(1, 40)`"
        ]
    );
}

#[test]
fn a_value_worked_out_from_a_targets_constant_is_checked_on_that_target() {
    let toml = two_targets("WIDEST = 96", "WIDEST = 150");

    assert!(target_errors(&[MAP], &toml, "wide").is_empty());
    assert_eq!(
        target_errors(&[MAP], &toml, "small"),
        vec!["on target `small`, `fit` is given `50` for `columns`, which breaks `Range(1, 40)`"]
    );
}

#[test]
fn a_program_no_target_changes_is_checked_with_the_codes_values() {
    let manifest = Manifest::parse(&two_targets("", ""), SourceId(99)).expect("a croft.toml");
    let files = vec![parse(MAP, SourceId(0)).expect("valid syntax")];

    let Err(errors) = crate::check(files, Some(manifest)) else {
        panic!("`draw(64)` breaks `Range(1, WIDEST)` with WIDEST at 0");
    };

    let messages: Vec<String> = errors.into_iter().map(|error| error.message).collect();
    assert!(
        messages.contains(
            &"`draw` is given `64` for `columns`, which breaks `Range(1, WIDEST)`".to_string()
        ),
        "{messages:#?}"
    );
}
