//! `croft add <address> [path]`: adds a package fetched with git to the
//! project's `[dependencies]`, at the newest version its repository tags,
//! fetches it and locks it. Then it says whether the package carries native
//! C, since pure Croft can only reach the world through ports the program
//! binds, while native C can do anything.

use std::fs;
use std::path::{Path, PathBuf};

use croft_analysis::manifest::{is_fetchable_address, Manifest};
use croft_analysis::MANIFEST_FILE;
use croft_syntax::SourceId;
use toml_edit::{DocumentMut, InlineTable, Item, Table};

use crate::fetch::newest_version;
use crate::project::{Package, Project};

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

    for line in what_they_run(&name, &project.packages) {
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
/// native C, which adapters it's for and which C libraries they link.
fn what_they_run(name: &str, packages: &[Package]) -> Vec<String> {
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
        .filter_map(|package| native_c(package).map(|adapters| (package, adapters)))
        .map(|(package, adapters)| {
            format!(
                "{} has native C for these adapters: {adapters}. Native C can do anything the program can, so read it before you bind one.",
                package.name
            )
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

/// The adapters of `package` that carry native C, with the libraries they
/// link, or `None` when it has none.
fn native_c(package: &Package) -> Option<String> {
    let adapters: Vec<String> = (package.adapters.iter())
        .filter(|adapter| {
            let machines = (adapter.machines.iter())
                .any(|machine| !machine.native.is_empty() || !machine.libraries.is_empty());

            !adapter.native.is_empty() || !adapter.libraries.is_empty() || machines
        })
        .map(|adapter| {
            let mut libraries: Vec<&str> = Vec::new();

            // A library one of its machines links is listed too, once.
            let machines = adapter
                .machines
                .iter()
                .flat_map(|machine| &machine.libraries);

            for library in adapter.libraries.iter().chain(machines) {
                if !libraries.contains(&library.name.as_str()) {
                    libraries.push(&library.name);
                }
            }

            match libraries[..] {
                [] => format!("`{}`", adapter.name.name),
                _ => format!("`{}`, linking {}", adapter.name.name, libraries.join(", ")),
            }
        })
        .collect();

    (!adapters.is_empty()).then(|| adapters.join("; "))
}

/// Writes `text` to the file at `path`.
fn write(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|error| format!("can't write `{}`: {error}", path.display()))
}

/// Tests for editing croft.toml.
#[cfg(test)]
mod tests {
    use super::*;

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
