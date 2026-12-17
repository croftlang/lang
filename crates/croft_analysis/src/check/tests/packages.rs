//! A program with the contexts of a package it uses: imported with the
//! package's prefix, renamed for the program, and only those it reaches.

use croft_syntax::{parse, SourceId};

use crate::manifest::{package_prefix, Manifest};
use crate::program::Program;

/// The package `money`: `Pricing` uses `Rates` plainly, and `Unused`
/// would fail to check if it were read.
const MONEY: [&str; 3] = [
    "context Rates {\n  export { rate }\n\n  fn rate(): Int = 5\n}\n",
    "context Pricing {\n  import { rate } from Rates\n  export { Price, price }\n\n  value Price { pence: Int }\n\n  fn price(count: Int): Price = Price { pence: count * rate() }\n}\n",
    "context Unused {\n  fn broken(): Int = \"not a number\"\n}\n",
];

/// A program that imports `price` from `Money.Pricing`, with `map` as its
/// domain's context map.
fn shop(map: &str) -> String {
    format!(
        "context Till {{\n  import {{ price }} from Money.Pricing\n  export {{ total }}\n\n  fn total(): Int = price(3).pence\n}}\n\n\
         domain Shop {{\n  contexts {{\n    {map}\n  }}\n\n  import {{ total }} from Till\n}} = {{\n  let pence = total()\n}}\n"
    )
}

/// Checks the program's own `files` with the package `money` made of
/// `package`, giving the program or the errors.
fn check_with_package(files: &[&str], package: &[&str]) -> Result<Program, Vec<String>> {
    let own = files.iter().map(|text| (*text, None));
    let theirs = package
        .iter()
        .map(|text| (*text, Some("Money".to_string())));

    let parsed = (own.chain(theirs))
        .enumerate()
        .map(|(index, (text, prefix))| {
            let mut file = parse(text, SourceId(index as u32)).expect("valid syntax");
            file.package = prefix;
            file
        })
        .collect();

    crate::check::check(parsed, None)
        .map_err(|errors| errors.into_iter().map(|error| error.message).collect())
}

/// The errors from checking the program's own `files` with `money`.
fn errors_with_money(files: &[&str]) -> Vec<String> {
    check_with_package(files, &MONEY).err().unwrap_or_default()
}

/// The package's contexts take its prefix, its own imports find each other
/// without it, and only the contexts the program reaches are read.
#[test]
fn reads_the_package_contexts_the_program_reaches() {
    let program = check_with_package(&[&shop("Till uses Money.Pricing")], &MONEY)
        .unwrap_or_else(|errors| panic!("{errors:?}"));

    let names: Vec<&str> = (program.contexts.keys().map(String::as_str))
        .filter(|name| !name.starts_with("Std."))
        .collect();

    assert_eq!(names, ["Money.Pricing", "Money.Rates", "Shop", "Till"]);
    assert_eq!(program.contexts["Money.Pricing"].package(), Some("Money"));
    assert_eq!(program.contexts["Till"].package(), None);
    assert_eq!(program.contexts["Std.Console"].package(), None);
}

/// Inside a package, a name written with its context in front finds the
/// package's own context, which the program then reaches too.
#[test]
fn a_package_names_its_own_contexts_without_its_prefix() {
    let pricing = MONEY[1]
        .replace("  import { rate } from Rates\n", "")
        .replace("count * rate()", "count * Rates.rate()");

    let program = check_with_package(&[&shop("Till uses Money.Pricing")], &[MONEY[0], &pricing])
        .unwrap_or_else(|errors| panic!("{errors:?}"));

    assert!(program.contexts.contains_key("Money.Rates"));
}

/// The program can name a package's export in full, with no import.
#[test]
fn the_program_can_name_a_package_export_in_full() {
    let till = "context Till {\n  export { total }\n\n  fn total(): Int = Money.Pricing.price(3).pence\n}\n\n\
                domain Shop {\n  contexts {\n    Till uses Money.Pricing\n  }\n\n  import { total } from Till\n} = {\n  let pence = total()\n}\n";

    assert_eq!(errors_with_money(&[till]), Vec::<String>::new());
}

/// The program's own contexts need a `uses` line for a package's context,
/// like any other, but the package's contexts are never listed.
#[test]
fn the_context_map_lists_what_the_program_uses_from_a_package() {
    assert_eq!(
        errors_with_money(&[&shop("Till")]),
        ["`Till` can't use `Money.Pricing` until `contexts` says so: add `Till uses Money.Pricing`"]
    );
}

/// Only what a package's context exports can be imported from it.
#[test]
fn imports_only_what_a_package_exports() {
    let till =
        shop("Till uses Money.Pricing").replace("import { price }", "import { price, rate }");

    assert_eq!(
        errors_with_money(&[&till]),
        ["context `Money.Pricing` doesn't export `rate`"]
    );
}

/// The program can't name a context of its own like a package's prefix,
/// or `Std`, since `Money.Pricing` would then have two meanings.
#[test]
fn a_context_cant_take_a_package_prefix_or_std() {
    for name in ["Money", "Std"] {
        let program = shop(&format!("Till uses Money.Pricing\n    {name}"));
        let own = format!("context {name} {{\n  fn one(): Int = 1\n}}\n");

        let expected = match name {
            "Std" => "a context can't be called `Std`, because the standard contexts are imported by that name",
            _ => "a context can't be called `Money`, because the program imports a package by that name",
        };

        assert_eq!(errors_with_money(&[&program, &own]), [expected]);
    }
}

/// A package's domain is never read.
#[test]
fn ignores_a_package_domain() {
    let domain = "domain Money {\n  contexts { Rates }\n} = {\n  let five = 5\n}\n";
    let package = [MONEY[0], MONEY[1], domain];

    assert!(check_with_package(&[&shop("Till uses Money.Pricing")], &package).is_ok());
}

/// A package's adapter that croft.toml binds brings its context in, though
/// nothing imports from it.
#[test]
fn reads_the_context_of_an_adapter_croft_toml_binds() {
    let clock = "context Clocks {\n  export { Clock, FixedClock }\n\n  port Clock {\n    fn now(): Int\n  }\n\n  adapter FixedClock for Clock {\n    fn now() = 42\n  }\n}\n";
    let till = "context Till {\n  export { Read }\n\n  service Read {\n    export { run }\n\n    fn run(): Int {\n      calls { Clock } from Money.Clocks\n    } = Clock.now()\n  }\n}\n\n\
                domain Shop {\n  contexts {\n    Till uses Money.Clocks\n  }\n\n  import { Read } from Till\n} = {\n  let now = Read.run()\n}\n";
    let toml = "[package]\nname = \"shop\"\n\n[target.desktop]\n\n[target.desktop.adapters]\nClock = \"FixedClock\"\n";

    let manifest = Manifest::parse(toml, SourceId(9)).unwrap();
    let mut files = vec![parse(till, SourceId(0)).unwrap()];
    let mut package = parse(clock, SourceId(1)).unwrap();
    package.package = Some("Money".to_string());
    files.push(package);

    let program =
        crate::check::check(files, Some(manifest)).unwrap_or_else(|errors| panic!("{errors:?}"));

    assert!(program.contexts.contains_key("Money.Clocks"));
}

/// A package's name gives its prefix in PascalCase, and a name that can't
/// make one has none.
#[test]
fn makes_a_prefix_from_a_package_name() {
    assert_eq!(package_prefix("money").as_deref(), Some("Money"));
    assert_eq!(package_prefix("my-money").as_deref(), Some("MyMoney"));
    assert_eq!(package_prefix("my_money2").as_deref(), Some("MyMoney2"));
    assert_eq!(package_prefix("2d"), None);
    assert_eq!(package_prefix("-x"), None);
}

/// `[dependencies]` names each package and the folder it's in. Packages
/// can't be fetched with git yet.
#[test]
fn reads_the_packages_croft_toml_lists() {
    let text = "[package]\nname = \"shop\"\n\n[dependencies]\nmoney = { path = \"../money\" }\nmy-tax = { path = \"vendor/tax\" }\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();

    let listed: Vec<(&str, &str)> = (manifest.dependencies.iter())
        .map(|d| (d.name.name.as_str(), d.path.name.as_str()))
        .collect();

    assert_eq!(listed, [("money", "../money"), ("my-tax", "vendor/tax")]);

    let wrong = [
        (
            "money = { git = \"https://github.com/croftlang/money\", version = \"0.1.0\" }",
            "Croft can't fetch packages with `git` yet, so give `money` the `path` of a folder that holds it",
        ),
        (
            "money = {}",
            "package `money` needs the `path` of the folder that holds it, such as `money = { path = \"../money\" }`",
        ),
        (
            "2d = { path = \"../2d\" }",
            "`2d` can't be imported as a package: a package's name starts with a letter, and is made of ASCII letters, digits, `_` and `-`, such as `money`",
        ),
        ("money = { path = \"\" }", "package `money` has an empty `path`"),
    ];

    for (line, message) in wrong {
        let text = format!("[package]\nname = \"shop\"\n\n[dependencies]\n{line}\n");
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!(
            (error.span.line, error.message.as_str()),
            (5, message),
            "{text}"
        );
    }
}
