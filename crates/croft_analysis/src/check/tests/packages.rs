//! A program with the contexts of a package it uses: imported with the
//! package's prefix, renamed for the program, and only those it reaches.

use croft_syntax::{parse, SourceId};

use crate::manifest::{package_prefix, Manifest, PackageSource};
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

/// `[dependencies]` names each package and where it comes from: a folder
/// by `path`, or a repository by `git` and `version`.
#[test]
fn reads_the_packages_croft_toml_lists() {
    let text = "[package]\nname = \"shop\"\n\n[dependencies]\nmoney = { path = \"../money\" }\nmy-tax = { git = \"https://github.com/croftlang/tax\", version = \"1.2.0\" }\nrates = { git = \"git@github.com:croftlang/rates.git\", version = \"0.1.0\" }\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();

    let listed: Vec<(&str, String)> = (manifest.dependencies.iter())
        .map(|d| {
            let from = match &d.source {
                PackageSource::Path(path) => path.name.clone(),
                PackageSource::Git { address, version } => {
                    format!("{} {}", address.name, version.name)
                }
            };

            (d.name.name.as_str(), from)
        })
        .collect();

    assert_eq!(
        listed,
        [
            ("money", "../money".to_string()),
            (
                "my-tax",
                "https://github.com/croftlang/tax 1.2.0".to_string()
            ),
            (
                "rates",
                "git@github.com:croftlang/rates.git 0.1.0".to_string()
            ),
        ]
    );

    let wrong = [
        (
            "money = { git = \"https://github.com/croftlang/money\" }",
            "package `money` needs the `version` to fetch with its `git` address, such as `version = \"0.1.0\"`",
        ),
        (
            "money = { git = \"ext::helper\", version = \"0.1.0\" }",
            "package `money` has the `git` address `ext::helper`, but Croft only fetches from `https://` and `ssh://` addresses, or ones such as `git@github.com:croftlang/money.git`",
        ),
        (
            "money = { git = \"ssh://-oProxyCommand=x/money\", version = \"0.1.0\" }",
            "package `money` has the `git` address `ssh://-oProxyCommand=x/money`, but Croft only fetches from `https://` and `ssh://` addresses, or ones such as `git@github.com:croftlang/money.git`",
        ),
        (
            "money = { git = \"https://github.com/croftlang/money\", version = \"1.2\" }",
            "package `money` has the `version` `1.2`, but a version is three whole numbers, such as `\"0.1.0\"`",
        ),
        (
            "money = { path = \"../money\", git = \"https://github.com/croftlang/money\", version = \"0.1.0\" }",
            "package `money` has both a `path` and a `git` address: give it one, a `path` for a folder on this machine or `git` and `version` to fetch it",
        ),
        (
            "money = {}",
            "package `money` needs the `path` of the folder that holds it, such as `money = { path = \"../money\" }`, or a `git` address and `version` to fetch it",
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

/// A package whose `Database` context has a port, an adapter calling the
/// native function `native`, and one that calls nothing.
fn database(native: &str) -> String {
    format!(
        "context Database {{\n  export {{ Server, LibpqDatabase, NoDatabase }}\n\n  port Server {{\n    fn version(): Int\n  }}\n\n  adapter LibpqDatabase for Server {{\n    fn version() = native {native}()\n  }}\n\n  adapter NoDatabase for Server {{\n    fn version() = 0\n  }}\n}}\n"
    )
}

/// A program calling `Server` from the package's `Database`, with its own
/// adapter calling the native function `native`, binding `Server` to `bound`.
fn checked_with_database(native: &str, bound: &str) -> Result<Program, Vec<String>> {
    let till = format!(
        "context Till {{\n  export {{ Report }}\n\n  adapter Fixed for Money.Database.Server {{\n    fn version() = native {native}()\n  }}\n\n  service Report {{\n    export {{ run }}\n\n    fn run(): Int {{\n      calls {{ Server }} from Money.Database\n    }} = Server.version()\n  }}\n}}\n\n\
         domain Shop {{\n  contexts {{\n    Till uses Money.Database\n  }}\n\n  import {{ Report }} from Till\n}} = {{\n  let version = Report.run()\n}}\n"
    );
    let toml = format!("[package]\nname = \"shop\"\n\n[target.desktop]\n\n[target.desktop.adapters]\nServer = \"{bound}\"\n");

    let manifest = Manifest::parse(&toml, SourceId(9)).unwrap();
    let mut package = parse(&database("pg_version"), SourceId(1)).unwrap();
    package.package = Some("Money".to_string());

    let files = vec![parse(&till, SourceId(0)).unwrap(), package];

    crate::check::check(files, Some(manifest))
        .map_err(|errors| errors.into_iter().map(|error| error.message).collect())
}

/// An adapter written in full, with its package's context in front, is
/// found, although that context's name has a dot in it.
#[test]
fn binds_an_adapter_named_with_its_package_context() {
    let program = checked_with_database("own_version", "Money.Database.LibpqDatabase");

    assert!(program.is_ok(), "{program:?}");
}

/// A package and the program can't both call a native function of one
/// name, since each defines it in its own C.
#[test]
fn a_native_function_belongs_to_one_package() {
    let errors = checked_with_database("pg_version", "LibpqDatabase").unwrap_err();

    assert_eq!(
        errors,
        ["`pg_version` is already a native function of the package imported as `Money`, and the C can't have two functions with one name: give one of them another name"]
    );
}

/// `[adapter.<name>]` lists an adapter's C files, inside the project, and
/// the libraries they call.
#[test]
fn reads_the_c_an_adapter_needs() {
    let text = "[package]\nname = \"postgres\"\n\n[adapter.LibpqDatabase]\nnative = [\"c/libpq.c\"]\nlibraries = [\"pq\"]\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();
    let table = &manifest.adapters[0];

    assert_eq!(table.name.name, "LibpqDatabase");
    assert_eq!(table.native[0].name, "c/libpq.c");
    assert_eq!(table.libraries[0].name, "pq");

    let wrong = [
        (
            "native = [\"../shared/libpq.c\"]",
            "native file `../shared/libpq.c` isn't inside the project: an adapter's C files must be, so they go wherever the project does",
        ),
        (
            "native = [\"/usr/src/libpq.c\"]",
            "native file `/usr/src/libpq.c` isn't inside the project: an adapter's C files must be, so they go wherever the project does",
        ),
        (
            "native = [\"lib pq.c\"]",
            "native file `lib pq.c` needs a name of ASCII letters, digits, `_`, `-` and `.`, not starting with `-` or `.`, such as `platform/desktop.c`",
        ),
        ("libraries = [\"-lpq\"]", "library `-lpq` is written without `-l`: use `\"pq\"`"),
    ];

    for (line, message) in wrong {
        let text = format!("[package]\nname = \"postgres\"\n\n[adapter.LibpqDatabase]\n{line}\n");
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!(
            (error.span.line, error.message.as_str()),
            (5, message),
            "{text}"
        );
    }
}

/// An `[adapter.<name>]` table names one of the program's own adapters.
#[test]
fn an_adapter_table_names_an_adapter_of_the_program() {
    let source = database("pg_version");
    let toml = "[package]\nname = \"postgres\"\n\n[adapter.LibpqDatabase]\nlibraries = [\"pq\"]\n\n[adapter.PqDatabase]\nlibraries = [\"pq\"]\n";

    let manifest = Manifest::parse(toml, SourceId(9)).unwrap();
    let files = vec![parse(&source, SourceId(0)).unwrap()];

    let errors: Vec<String> = match crate::check::check(files, Some(manifest)) {
        Ok(_) => Vec::new(),
        Err(errors) => errors.into_iter().map(|error| error.message).collect(),
    };

    assert_eq!(
        errors,
        ["croft.toml has `[adapter.PqDatabase]`, but the program declares no adapter called `PqDatabase`"]
    );
}
