//! A program with the contexts of a package it uses: imported with the
//! package's prefix, renamed for the program, and only those it reaches.

use croft_syntax::{parse, SourceId};

use crate::manifest::{package_prefix, Manifest, PackageSource};
use crate::program::Program;

/// The package `money`: `Pricing` uses `Rates` plainly, and `Unused`
/// would fail to check if it were read.
const MONEY: [&str; 3] = [
    "module rates\n\n@export\nfn rate(): Int { 5 }\n",
    "module pricing\nimport { rate } from rates\n\n@export\nstruct Price { pence: Int }\n\n@export\nfn price(count: Int): Price { Price { pence: count * rate() } }\n",
    "module unused\nfn broken(): Int { \"not a number\" }\n",
];

/// A program that imports `price` from `money.pricing`.
fn shop() -> String {
    "module till\nimport { price } from money.pricing\n\n@export\nfn total(): Int { price(3).pence }\n\nmodule shop\nimport { total } from till\n@io\nfn run(): Unit {\nlet pence = total()\n} \n"
    .to_string()
}

/// Checks the program's own `files` with the package `money` made of
/// `package`, giving the program or the errors.
fn check_with_package(files: &[&str], package: &[&str]) -> Result<Program, Vec<String>> {
    let own = files.iter().map(|text| (*text, None));
    let theirs = package
        .iter()
        .map(|text| (*text, Some("money".to_string())));

    let parsed = (own.chain(theirs))
        .flat_map(|(text, prefix)| {
            (super::split_modules(text).into_iter()).map(move |text| (text, prefix.clone()))
        })
        .enumerate()
        .map(|(index, (text, prefix))| {
            let mut file = parse(&text, SourceId(index as u32)).expect("valid syntax");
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
    let program =
        check_with_package(&[&shop()], &MONEY).unwrap_or_else(|errors| panic!("{errors:?}"));

    let names: Vec<&str> = (program.contexts.keys().map(String::as_str))
        .filter(|name| !name.starts_with("std."))
        .collect();

    assert_eq!(names, ["money.pricing", "money.rates", "shop", "till"]);
    assert_eq!(program.contexts["money.pricing"].package(), Some("money"));
    assert_eq!(program.contexts["till"].package(), None);
    assert_eq!(program.contexts["std.console"].package(), None);
}

/// Inside a package, a name written with its context in front finds the
/// package's own context, which the program then reaches too.
#[test]
fn a_package_names_its_own_contexts_without_its_prefix() {
    let pricing = MONEY[1]
        .replace("  import { rate } from rates\n", "")
        .replace("count * rate()", "count * rates.rate()");

    let program = check_with_package(&[&shop()], &[MONEY[0], &pricing])
        .unwrap_or_else(|errors| panic!("{errors:?}"));

    assert!(program.contexts.contains_key("money.rates"));
}

/// The program can name a package's export in full, with no import.
#[test]
fn the_program_can_name_a_package_export_in_full() {
    let till = "module till\n\n@export\nfn total(): Int { money.pricing.price(3).pence }\n\nmodule shop\nimport { total } from till\n@io\nfn run(): Unit {\nlet pence = total()\n} \n";

    assert_eq!(errors_with_money(&[till]), Vec::<String>::new());
}

/// Only what a package's context exports can be imported from it.
#[test]
fn imports_only_what_a_package_exports() {
    let till = shop().replace("import { price }", "import { price, rate }");

    assert_eq!(
        errors_with_money(&[&till]),
        ["module `money.pricing` doesn't export `rate`"]
    );
}

/// The program can't name a module of its own like a package, or `std`,
/// since `money.pricing` would then have two meanings.
#[test]
fn a_module_cant_take_a_package_name_or_std() {
    for name in ["money", "std"] {
        let program = shop();
        let own = format!("module {name}\n\nfn one(): Int {{ 1 }}\n");

        let expected = match name {
            "std" => "a module can't be called `std`, because the standard modules are imported by that name",
            _ => "a module can't be called `money`, because the program uses a package by that name",
        };

        assert_eq!(errors_with_money(&[&program, &own]), [expected]);
    }
}

/// A package's module of adapters that a target's adapters table names
/// brings its module in, though nothing imports from it.
#[test]
fn reads_the_context_of_an_adapter_croft_toml_binds() {
    let clock = "module clocks\n\n@export\n@port\nfn now(): Int\n\nmodule fixed_clock\n\n@adapter(clocks.now)\nfn now(): Int { 42 }\n";
    let till = "module till\n\n@export\n@io\nfn now(): Int { money.clocks.now() }\n\n\
                module shop\nimport { now } from till\n@io\nfn main(): Unit {\nlet now = now()\n}\n";
    let toml =
        "[package]\nname = \"shop\"\n\n[target.desktop.adapters]\nmoney.clocks.now = \"money.fixed_clock.now\"\n";

    let manifest = Manifest::parse(toml, SourceId(9)).unwrap();
    let mut files = super::parse_modules(till, 10);

    for mut package in super::parse_modules(clock, 1) {
        package.package = Some("money".to_string());
        files.push(package);
    }

    let program =
        crate::check::check(files, Some(manifest)).unwrap_or_else(|errors| panic!("{errors:?}"));

    assert!(program.contexts.contains_key("money.clocks"));
}

/// A package's name gives its prefix in snake_case, and a name that can't
/// make one has none.
#[test]
fn makes_a_prefix_from_a_package_name() {
    assert_eq!(package_prefix("money").as_deref(), Some("money"));
    assert_eq!(package_prefix("my-money").as_deref(), Some("my_money"));
    assert_eq!(package_prefix("my_money2").as_deref(), Some("my_money2"));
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

/// A package whose `database` module has a port function, with a module of
/// adapters calling the native function `native` and one that calls nothing.
fn database(native: &str) -> String {
    format!(
        "module database\n\n@export\n@port\nfn version(): Int\n\nmodule libpq_database\n\n@adapter(database.version)\nfn version(): Int {{ native {native}() }}\nmodule no_database\n\n@adapter(database.version)\nfn version(): Int {{ 0 }}\n"
    )
}

/// A program calling `version` from the package's `database`, with its own
/// adapter calling the native function `native`, filling the port from the
/// module of adapters `bound`.
fn checked_with_database(native: &str, bound: &str) -> Result<Program, Vec<String>> {
    let till = format!(
        "module till\n\n@export\n@io\nfn version(): Int {{ money.database.version() }}\n\n\
         module shop\nimport {{ version }} from till\n@io\nfn main(): Unit {{\nlet found = version()\n}}\n\
         module fixed\n\n@adapter(money.database.version)\nfn version(): Int {{ native {native}() }}\n"
    );
    let toml =
        format!("[package]\nname = \"shop\"\n\n[target.desktop.adapters]\nmoney.database.version = \"{bound}.version\"\n");

    let manifest = Manifest::parse(&toml, SourceId(9)).unwrap();
    let mut files = super::parse_modules(&till, 10);

    for mut package in super::parse_modules(&database("pg_version"), 1) {
        package.package = Some("money".to_string());
        files.push(package);
    }

    crate::check::check(files, Some(manifest))
        .map_err(|errors| errors.into_iter().map(|error| error.message).collect())
}

/// A package's module of adapters is named with the package in front.
#[test]
fn names_a_module_of_adapters_with_its_package_in_front() {
    let program = checked_with_database("own_version", "money.libpq_database");

    assert!(program.is_ok(), "{program:?}");
}

/// A package and the program can't both call a native function of one
/// name, since each defines it in its own C.
#[test]
fn a_native_function_belongs_to_one_package() {
    let errors = checked_with_database("pg_version", "money.libpq_database").unwrap_err();

    assert_eq!(
        errors,
        ["`pg_version` is already a native function of the program, and the C can't have two functions with one name: give one of them another name"]
    );
}

/// `[adapter.<name>]` lists an adapter's C files, inside the project, and
/// the libraries they call.
#[test]
fn reads_the_c_an_adapter_needs() {
    let text = "[package]\nname = \"postgres\"\n\n[adapter.libpq_database]\nnative = [\"c/libpq.c\"]\nlibraries = [\"pq\"]\n";
    let manifest = Manifest::parse(text, SourceId(1)).unwrap();
    let table = &manifest.adapters[0];

    assert_eq!(table.name.name, "libpq_database");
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
        let text = format!("[package]\nname = \"postgres\"\n\n[adapter.libpq_database]\n{line}\n");
        let error = Manifest::parse(&text, SourceId(1)).unwrap_err();

        assert_eq!(
            (error.span.line, error.message.as_str()),
            (5, message),
            "{text}"
        );
    }
}

/// An `[adapter.<name>]` table names one of the program's own modules of
/// adapters.
#[test]
fn an_adapter_table_names_an_adapter_of_the_program() {
    let source = database("pg_version");
    let toml = "[package]\nname = \"postgres\"\n\n[adapter.libpq_database]\nlibraries = [\"pq\"]\n\n[adapter.pq_database]\nlibraries = [\"pq\"]\n";

    let manifest = Manifest::parse(toml, SourceId(9)).unwrap();
    let files = super::parse_modules(&source, 0);

    let errors: Vec<String> = match crate::check::check(files, Some(manifest)) {
        Ok(_) => Vec::new(),
        Err(errors) => errors.into_iter().map(|error| error.message).collect(),
    };

    assert_eq!(
        errors,
        ["croft.toml has `[adapter.pq_database]`, but the program has no module called `pq_database` with `@adapter` functions"]
    );
}
