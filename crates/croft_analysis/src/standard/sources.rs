//! Adding the standard contexts written in Croft to a program, and naming the
//! import a missing standard name needs.

use croft_syntax::ast::{ContextItem, File, Path};
use croft_syntax::{parse, SourceId};

use super::{standard_source, CONSOLE_CONTEXT};

/// The source id of a standard context: counting down from the top, so no
/// project file has one, and each context's expressions are told apart.
pub fn standard_source_id(context: &str) -> SourceId {
    let index = croft_std::CONTEXTS
        .iter()
        .position(|standard| standard.name == context);

    SourceId(u32::MAX - index.unwrap_or(0) as u32)
}

/// Adds the standard contexts written in Croft that the program needs:
/// `std.console` always, those any file imports from, or writes in front of
/// a name, as in `std.time.Date`, any standard adapter module a target in
/// croft.toml lists, such as `std.stdio_files`, and those these import.
pub fn add_standard_sources(files: &mut Vec<File>, bound: &[String]) {
    let mut imported: Vec<String> = vec![CONSOLE_CONTEXT.to_string()];

    for module in bound {
        if standard_source(module).is_some() {
            imported.push(module.clone());
        }
    }

    for file in files.iter() {
        let context_imports = file
            .contexts
            .iter()
            .flat_map(|c| &c.items)
            .filter_map(|item| match item {
                ContextItem::Import(import) => Some(import),
                _ => None,
            });

        let uses = context_imports.map(|import| &import.from);

        for from in uses {
            let from = from.text();

            if standard_source(&from).is_some() && !imported.contains(&from) {
                imported.push(from);
            }
        }

        // A name written in full, such as `std.time.Date`, needs no import,
        // so its context joins the program too.
        for name in &file.dotted_names {
            if let Some(context) = standard_context_in_front(name) {
                imported.push(context);
            }
        }
    }

    imported.sort();
    imported.dedup();

    let mut added: Vec<String> = Vec::new();

    while let Some(name) = imported.pop() {
        if added.contains(&name) {
            continue;
        }

        added.push(name.clone());

        let source = standard_source(&name).unwrap_or_default();

        let Ok(mut file) = parse(source, standard_source_id(&name)) else {
            continue;
        };

        for context in &mut file.contexts {
            context.name.name = name.clone();

            // A standard module may import another, as `std.stdio_files`
            // imports `std.files`, whose ports it fills.
            for item in &context.items {
                if let ContextItem::Import(import) = item {
                    let from = import.from.text();

                    if standard_source(&from).is_some() && !added.contains(&from) {
                        imported.push(from);
                    }
                }
            }
        }

        files.push(file);
    }
}

/// The standard context written in Croft in front of `name`, such as
/// `std.time` for `std.time.Date` or `std.time.days_between`, if one is.
fn standard_context_in_front(name: &Path) -> Option<String> {
    (1..name.segments.len()).rev().find_map(|end| {
        let context: Vec<&str> = (name.segments[..end].iter())
            .map(|segment| segment.name.as_str())
            .collect();

        let context = context.join(".");

        standard_source(&context).map(|_| context)
    })
}

/// The standard context written in Croft that exports `name`, if one does,
/// so a missing import can be named in the error.
pub fn standard_context_exporting(name: &str) -> Option<&'static str> {
    croft_std::CONTEXTS.iter().find_map(|standard| {
        let context = standard.name;
        let file = parse(standard.source, standard_source_id(context)).ok()?;

        let exports = file.contexts.iter().flat_map(|c| &c.items).any(|item| {
            matches!(item, ContextItem::Export(paths) if paths.iter().any(|p| p.text() == name))
        });

        exports.then_some(context)
    })
}

/// "can't find ..." for a name that wasn't found, or the import it needs
/// when a standard context exports it.
pub fn not_found_message(expected: &str, name: &str) -> String {
    match standard_context_exporting(name) {
        Some(context) => format!("`{name}` needs `import {{ {name} }} from {context}`"),
        None => format!("can't find {expected} named `{name}`"),
    }
}
