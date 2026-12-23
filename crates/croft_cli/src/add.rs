//! `croft add <address> [path]`: adds a package fetched with git to the
//! project's `[dependencies]`, at the newest version its repository tags,
//! fetches it and locks it. Then it says whether the package carries native
//! C, since pure Croft can only reach the world through ports the program
//! fills, while native C can do anything, and gives the lines of an adapters
//! table that take its adapters.

use std::fs;
use std::path::{Path, PathBuf};

use croft_analysis::manifest::{is_fetchable_address, written_line, Manifest};
use croft_analysis::MANIFEST_FILE;
use croft_syntax::SourceId;
use toml_edit::{DocumentMut, InlineTable, Item, Table};

use crate::fetch::newest_version;
use crate::project::{Package, Project, SourceFile};

/// Adds the package at the address in `arguments` to the project at the
/// path after it, or the current folder.
pub fn add(arguments: &[String]) -> Result<(), String> {
    let (address, folder) = match arguments {
        [address] => (address, PathBuf::from(".")),
        [address, folder] => (address, PathBuf::from(folder)),
        _ => return Err("`croft add` needs a git address, such as `croft add https://github.com/croftlang/postgres`".to_string()),
    };

    if !is_fetchable_address(address) {
        return Err(format!(
            "Croft only fetches from `https://` and `ssh://` addresses, or ones such as `git@github.com:croftlang/postgres.git`, not `{address}`"
        ));
    }

    let manifest_path = folder.join(MANIFEST_FILE);
    let before = fs::read_to_string(&manifest_path).map_err(|_| {
        format!(
            "`{}` has no croft.toml to add the package to",
            folder.display()
        )
    })?;

    let (version, package_text) = newest_version(address)?;

    let package = Manifest::parse(&package_text, SourceId(0)).map_err(|error| {
        format!(
            "the croft.toml of `{address}` at `v{version}` doesn't read: {}",
            error.message
        )
    })?;

    let name = package.name.name.clone();
    let after = with_dependency(&before, &name, address, &version)?;

    write(&manifest_path, &after)?;

    // Loading the project fetches the package and locks it. If anything
    // about it is wrong, croft.toml goes back to how it was.
    let project = match Project::load(&folder) {
        Ok(project) => project,
        Err(error) => {
            write(&manifest_path, &before)?;
            return Err(error);
        }
    };

    println!("Added {name} {version} from {address}");

    for line in what_they_run(&name, &project.packages, &project.files) {
        println!("{line}");
    }

    Ok(())
}

/// `text`, a project's croft.toml, with `name` added to `[dependencies]`,
/// keeping everything else as written.
fn with_dependency(text: &str, name: &str, address: &str, version: &str) -> Result<String, String> {
    let mut document: DocumentMut = text
        .parse()
        .map_err(|error| format!("croft.toml doesn't read: {error}"))?;

    if !document.contains_key("dependencies") {
        add_dependencies_table(&mut document);
    }

    let dependencies = document
        .entry("dependencies")
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut()
        .ok_or("`dependencies` in croft.toml isn't a table")?;

    if dependencies.contains_key(name) {
        return Err(format!("croft.toml already has `{name}` in [dependencies]"));
    }

    let mut package = InlineTable::new();
    package.insert("git", address.into());
    package.insert("version", version.into());

    dependencies.insert(name, toml_edit::value(package));

    Ok(document.to_string())
}

/// Adds an empty `[dependencies]` table straight after `[package]`, before
/// any `[target]` or `[adapter]` table, where people expect to find it.
fn add_dependencies_table(document: &mut DocumentMut) {
    let after = (document.get("package"))
        .and_then(Item::as_table)
        .and_then(Table::position)
        .unwrap_or(0);

    // Tables are written in position order, so make room after `[package]`.
    shift_tables_after(document.as_table_mut(), after);

    let mut table = Table::new();
    table.set_position(after + 1);
    document.insert("dependencies", Item::Table(table));
}

/// Moves every table in `table`, and the tables inside them, such as
/// `[target.desktop]` inside `target`, one place later when it comes after
/// `after`.
fn shift_tables_after(table: &mut Table, after: usize) {
    for (_, item) in table.iter_mut() {
        let Some(inner) = item.as_table_mut() else {
            continue;
        };

        if let Some(position) = inner.position().filter(|position| *position > after) {
            inner.set_position(position + 1);
        }

        shift_tables_after(inner, after);
    }
}

/// Says whether the package `name`, or any package it uses, carries
/// native C, which modules of adapters it's for and which C libraries they
/// link, with the lines of a target's adapters table that take them.
fn what_they_run(name: &str, packages: &[Package], files: &[SourceFile]) -> Vec<String> {
    let mut waiting = vec![name.to_string()];
    let mut reached: Vec<&Package> = Vec::new();

    while let Some(next) = waiting.pop() {
        let Some(package) = packages.iter().find(|p| p.name == next || p.prefix == next) else {
            continue;
        };

        if reached.iter().any(|seen| seen.name == package.name) {
            continue;
        }

        reached.push(package);
        waiting.extend(package.uses.iter().cloned());
    }

    reached.sort_by(|a, b| a.name.cmp(&b.name));

    let lines: Vec<String> = (reached.iter())
        .filter_map(|package| native_c(package, files).map(|adapters| (package, adapters)))
        .map(|(package, adapters)| {
            let mut said = format!(
                "{} has native C for these modules of adapters: {adapters}. Native C can do anything the program can, so read it before a target takes an adapter from one.",
                package.name
            );

            let lines = table_lines(package, files);

            if !lines.is_empty() {
                said.push_str(" A target takes them with lines such as these under `[target.<name>.adapters]`:");

                for line in lines {
                    said.push_str(&format!("\n  {line}"));
                }
            }

            said
        })
        .collect();

    match (lines.is_empty(), reached.len()) {
        (false, _) => lines,
        (true, 0 | 1) => vec![format!("{name} is all Croft. It has no native C.")],
        (true, _) => vec![format!(
            "{name} and the packages it uses are all Croft. None of them has native C."
        )],
    }
}

/// The modules of adapters of `package` that carry native C, with the
/// libraries they link, or `None` when it has none.
fn native_c(package: &Package, files: &[SourceFile]) -> Option<String> {
    let modules: Vec<String> = (native_modules(package, files).iter())
        .map(|(module, libraries)| match libraries[..] {
            [] => format!("`{module}`"),
            _ => format!("`{module}`, linking {}", libraries.join(", ")),
        })
        .collect();

    (!modules.is_empty()).then(|| modules.join("; "))
}

/// Each module of `package` with an adapter that names C files or
/// libraries in its decorator, in the order they're found, with the
/// libraries its adapters link, each once.
fn native_modules(package: &Package, files: &[SourceFile]) -> Vec<(String, Vec<String>)> {
    let mut modules: Vec<(String, Vec<String>)> = Vec::new();

    for (context, function) in package_adapters(package, files) {
        let Some(decorator) = function.decorator("adapter") else {
            continue;
        };

        let native = decorator.texts("native");
        let libraries = decorator.texts("libraries");

        if native.is_empty() && libraries.is_empty() {
            continue;
        }

        let at = match (modules.iter()).position(|(module, _)| *module == context) {
            Some(at) => at,
            None => {
                modules.push((context.clone(), Vec::new()));
                modules.len() - 1
            }
        };

        for library in libraries {
            if !modules[at].1.contains(&library.name) {
                modules[at].1.push(library.name);
            }
        }
    }

    modules
}

/// Every `@adapter` function in `package`'s files, with the name of its
/// module as the package writes it.
fn package_adapters(
    package: &Package,
    files: &[SourceFile],
) -> Vec<(String, croft_syntax::ast::FunctionDecl)> {
    let own = files
        .iter()
        .filter(|file| file.package.as_ref() == Some(&package.prefix));

    let mut found = Vec::new();

    for file in own {
        let Ok(parsed) = croft_syntax::parse(&file.text, SourceId(0)) else {
            continue;
        };

        for context in parsed.contexts {
            for item in context.items {
                let croft_syntax::ast::ContextItem::Function(function) = item else {
                    continue;
                };

                if function.adapted_port().is_some() {
                    found.push((context.name.name.clone(), function));
                }
            }
        }
    }

    found
}

/// The lines of an adapters table that fill ports with the adapters of
/// `package`'s modules that carry native C, each named in full as the
/// program names them, in the order they're written.
fn table_lines(package: &Package, files: &[SourceFile]) -> Vec<String> {
    let native: Vec<String> = (native_modules(package, files).into_iter())
        .map(|(module, _)| module)
        .collect();

    let prefix = &package.prefix;

    // A name inside the package has the package's name in front for the
    // program, unless it's standard or already has it.
    let in_full = |name: &str| {
        let has_prefix = name == prefix || name.starts_with(&format!("{prefix}."));

        match name.starts_with("std.") || has_prefix {
            true => name.to_string(),
            false => format!("{prefix}.{name}"),
        }
    };

    let mut lines = Vec::new();

    for (module, function) in package_adapters(package, files) {
        if !native.contains(&module) {
            continue;
        }

        let Some(port) = function.adapted_port() else {
            continue;
        };

        let adapter = format!("{module}.{}", function.name.name);
        lines.push(written_line(&in_full(&port.text()), &in_full(&adapter)));
    }

    lines
}

/// Writes `text` to the file at `path`.
fn write(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|error| format!("can't write `{}`: {error}", path.display()))
}

/// Tests for editing croft.toml.
#[cfg(test)]
mod tests {
    use super::*;

    /// A package's module of adapters with native C is taken with lines
    /// naming its adapters and their ports as the program names them, and
    /// said to link the libraries its adapters name.
    #[test]
    fn gives_the_table_lines_for_a_packages_native_adapters() {
        let package = Package {
            name: "freight".to_string(),
            folder: PathBuf::from("freight"),
            prefix: "freight".to_string(),
            uses: Vec::new(),
        };

        let file = |text: &str, package: Option<&str>| SourceFile {
            path: PathBuf::from("file.croft"),
            text: text.to_string(),
            package: package.map(str::to_string),
            uses_packages: Vec::new(),
        };

        let files = [
            file(
                "module native_display\n\n@adapter(dispatch.bay, native: \"board.c\", libraries: \"m\")\nfn bay(): Int { native board_bay() }\n\n\
                 @adapter(std.console.print, native: \"board.c\")\nfn show(text: String) { native board_show(text) }\n",
                Some("freight"),
            ),
            file(
                "module plain_display\n\n@adapter(dispatch.bay)\nfn bay(): Int { 1 }\n",
                Some("freight"),
            ),
            file("module native_display\n", None),
        ];

        assert_eq!(
            table_lines(&package, &files),
            [
                "freight.dispatch.bay = \"freight.native_display.bay\"",
                "std.console.print = \"freight.native_display.show\"",
            ]
        );

        assert_eq!(
            native_c(&package, &files).as_deref(),
            Some("`native_display`, linking m")
        );
    }

    #[test]
    fn adds_a_package_keeping_the_rest_as_written() {
        let text = "[package]\nname = \"shop\" # the shop\n\n[target.desktop]\n";
        let added = with_dependency(text, "money", "https://example.com/money", "0.2.0").unwrap();

        assert_eq!(
            added,
            "[package]\nname = \"shop\" # the shop\n\n[dependencies]\nmoney = { git = \"https://example.com/money\", version = \"0.2.0\" }\n\n[target.desktop]\n"
        );

        let again = with_dependency(&added, "money", "https://example.com/money", "0.2.0");
        assert_eq!(
            again.unwrap_err(),
            "croft.toml already has `money` in [dependencies]"
        );
    }
}
