//! The contexts of the packages a program uses, read with the program's own.
//!
//! A package's files name its contexts plainly, as `context Pricing`, and
//! import from each other by those names. The program imports them with the
//! package's prefix in front, as `Money.Pricing`. So before checking, each
//! package context is renamed with its prefix, and each `import ... from`
//! and `calls ... from` in a package that names another context of the same
//! package gets the prefix too. A name written in full inside a package,
//! such as `Rates.Rate`, is found through its context's package when it's
//! checked (`Checker::split_context`).
//!
//! Only the package contexts the program reaches are kept: those its own
//! files import from, call ports from or name in full, those holding an
//! adapter `croft.toml` binds, and whatever those reach in turn. A package's
//! `domain` is never read.

use std::collections::{BTreeSet, HashMap};

use croft_syntax::ast::{ContextItem, File, FunctionDecl, Identifier, Path};
use croft_syntax::Diagnostic;

use crate::standard::STANDARD_PREFIX;

/// Renames the package contexts in `files` with their packages' prefixes,
/// drops the package contexts the program doesn't reach, and reports a
/// context of the program's own that takes a package's prefix, or `Std`,
/// as its name. `bound` holds the adapters `croft.toml` binds.
pub fn add_package_contexts(files: &mut Vec<File>, bound: &[String]) -> Vec<Diagnostic> {
    let mut own: HashMap<String, BTreeSet<String>> = HashMap::new();

    for file in files.iter() {
        let Some(prefix) = &file.package else {
            continue;
        };

        let names = file.contexts.iter().map(|c| c.name.name.clone());
        own.entry(prefix.clone()).or_default().extend(names);
    }

    let errors = clashing_names(files, &own);

    if own.is_empty() {
        return errors;
    }

    for file in files.iter_mut() {
        let Some(prefix) = file.package.clone() else {
            continue;
        };

        file.domains.clear();

        let mine = &own[&prefix];

        for context in &mut file.contexts {
            context.name.name = format!("{prefix}.{}", context.name.name);

            for from in froms(&mut context.items) {
                if mine.contains(&from.text()) {
                    from.segments.insert(0, in_front(&prefix, from));
                }
            }
        }
    }

    let reached = reached(files, &own, bound);

    for file in files.iter_mut().filter(|file| file.package.is_some()) {
        file.contexts
            .retain(|context| reached.contains(&context.name.name));
    }

    files.retain(|file| file.package.is_none() || !file.contexts.is_empty());

    errors
}

/// A context of the program's own named like a package's prefix, or `Std`:
/// `Money.Pricing` would then name both a package's context and something
/// inside the program's `Money`, and their C names would clash.
fn clashing_names(files: &[File], own: &HashMap<String, BTreeSet<String>>) -> Vec<Diagnostic> {
    let program_contexts = (files.iter())
        .filter(|file| file.package.is_none())
        .flat_map(|file| &file.contexts);

    let mut errors = Vec::new();

    for context in program_contexts {
        let name = &context.name.name;

        let message = if name == STANDARD_PREFIX {
            format!("a context can't be called `{name}`, because the standard contexts are imported by that name")
        } else if own.contains_key(name) {
            format!("a context can't be called `{name}`, because the program imports a package by that name")
        } else {
            continue;
        };

        errors.push(Diagnostic::new(message, context.name.span));
    }

    errors
}

/// The package contexts the program reaches, by their full names.
fn reached(
    files: &[File],
    own: &HashMap<String, BTreeSet<String>>,
    bound: &[String],
) -> BTreeSet<String> {
    let every: BTreeSet<String> = (own.iter())
        .flat_map(|(prefix, names)| names.iter().map(move |name| format!("{prefix}.{name}")))
        .collect();

    // The package context a name written in full starts with, if any.
    let context_in = |text: &str| {
        (every.iter())
            .filter(|context| text == context.as_str() || text.starts_with(&format!("{context}.")))
            .max_by_key(|context| context.len())
            .cloned()
    };

    let mut reached = BTreeSet::new();
    let mut waiting: Vec<String> = Vec::new();

    for file in files.iter().filter(|file| file.package.is_none()) {
        waiting.extend(named(file).iter().filter_map(|text| context_in(text)));
    }

    // A package's adapter that `croft.toml` binds brings its context, as a
    // standard adapter does.
    for file in files.iter().filter(|file| file.package.is_some()) {
        for context in &file.contexts {
            let binds = (context.items.iter()).any(|item| match item {
                ContextItem::Adapter(adapter) => bound.iter().any(|name| {
                    *name == adapter.name.name
                        || *name == format!("{}.{}", context.name.name, adapter.name.name)
                }),
                _ => false,
            });

            if binds {
                waiting.push(context.name.name.clone());
            }
        }
    }

    while let Some(context) = waiting.pop() {
        if !reached.insert(context.clone()) {
            continue;
        }

        let prefix = context.split('.').next().unwrap_or_default();

        for file in files
            .iter()
            .filter(|file| file.package.as_deref() == Some(prefix))
        {
            if !file.contexts.iter().any(|c| c.name.name == context) {
                continue;
            }

            for text in named(file) {
                let full = format!("{prefix}.{text}");

                waiting.extend(context_in(&text).or_else(|| context_in(&full)));
            }
        }
    }

    reached
}

/// Every name in `file` that can lead to another context: what it imports
/// from, calls ports from, names in full, and its domain's context map.
fn named(file: &File) -> Vec<String> {
    let mut items: Vec<ContextItem> = (file.contexts.iter())
        .flat_map(|context| context.items.clone())
        .collect();

    let mut names: Vec<String> = froms(&mut items)
        .into_iter()
        .map(|from| from.text())
        .collect();

    names.extend(file.dotted_names.iter().map(Path::text));

    for domain in &file.domains {
        let calls = domain
            .calls
            .iter()
            .filter_map(|called| called.from.as_ref());

        names.extend(domain.imports.iter().map(|import| import.from.text()));
        names.extend(calls.map(Path::text));
        names.extend(domain.contexts.iter().map(|context| context.name.clone()));
    }

    names
}

/// The context each `import ... from` and `calls ... from` in `items` names.
fn froms(items: &mut [ContextItem]) -> Vec<&mut Path> {
    let mut found = Vec::new();

    for item in items {
        match item {
            ContextItem::Import(import) => found.push(&mut import.from),
            ContextItem::Function(function) => found.extend(called_from(function)),
            ContextItem::Service(service) => {
                let shared = service.calls.iter_mut().filter_map(|c| c.from.as_mut());
                found.extend(shared);

                for operation in &mut service.operations {
                    found.extend(called_from(operation));
                }
            }
            ContextItem::Adapter(adapter) => {
                for operation in &mut adapter.operations {
                    found.extend(called_from(operation));
                }
            }
            _ => {}
        }
    }

    found
}

/// The `from` of each port `function` calls, where it names one.
fn called_from(function: &mut FunctionDecl) -> impl Iterator<Item = &mut Path> {
    function
        .calls
        .iter_mut()
        .filter_map(|called| called.from.as_mut())
}

/// The package's prefix as a name to put in front of `path`, placed where
/// `path` starts, so editors still point at what was written.
fn in_front(prefix: &str, path: &Path) -> Identifier {
    Identifier {
        name: prefix.to_string(),
        span: path.span(),
    }
}
