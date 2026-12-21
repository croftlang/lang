//! The modules of the packages a program uses, read with the program's own.
//!
//! A package's files name its modules plainly, as `module pricing`, and
//! import from each other by those names. Its root module, its files
//! without a header line, goes by the package's name, `money`. The program
//! imports the others with that name in front, as `money.pricing`. So
//! before checking, each package module is renamed with its prefix, and
//! each `import ... from` and `calls ... from` in a package that names
//! another module of the same package gets the prefix too. A name written
//! in full inside a package, such as `rates.Rate`, is found through its
//! module's package when it's checked (`Checker::split_context`).
//!
//! Only the package modules the program reaches are kept: those its own
//! files import from, call ports from or name in full, those holding an
//! adapter `croft.toml` binds, and whatever those reach in turn.
//!
//! A package can use packages of its own. The program and each package may
//! only use the packages their own croft.toml lists: one a package reaches
//! through another isn't theirs to import, so it can be dropped or moved
//! without breaking them.

use std::collections::{BTreeSet, HashMap};

use croft_syntax::ast::{ContextItem, File, FunctionDecl, Identifier, Path};
use croft_syntax::{Diagnostic, Span};

use crate::manifest::{package_prefix, Manifest, DEFAULT_MANIFEST_SOURCE};
use crate::standard::STANDARD_PREFIX;

/// The root module's name when there's no croft.toml to name it after.
pub const DEFAULT_ROOT_MODULE: &str = "main";

/// The name of the program's root module, the one its files without a
/// header line are part of: its package's name, or `main` when it has no
/// croft.toml.
pub fn root_module(manifest: Option<&Manifest>) -> String {
    (manifest.filter(|manifest| manifest.name.span.source != DEFAULT_MANIFEST_SOURCE))
        .and_then(|manifest| package_prefix(&manifest.name.name))
        .unwrap_or_else(|| DEFAULT_ROOT_MODULE.to_string())
}

/// Names the module of each file without a header line: the package's
/// root module for a package's files, and `root` for the program's own.
pub fn name_root_modules(files: &mut [File], root: &str) {
    for file in files.iter_mut() {
        let name = file.package.clone().unwrap_or_else(|| root.to_string());

        for module in &mut file.contexts {
            if module.name.name.is_empty() {
                module.name.name = name.clone();
            }
        }
    }
}

/// Renames the package contexts in `files` with their packages' prefixes,
/// drops the package contexts the program doesn't reach, and reports a
/// context that takes a package's prefix, or `std`, as its name, and a
/// package used by a file whose croft.toml doesn't list it. `bound` holds
/// the adapters `croft.toml` binds.
pub fn add_package_contexts(files: &mut Vec<File>, bound: &[String]) -> Vec<Diagnostic> {
    let mut own: HashMap<String, BTreeSet<String>> = HashMap::new();

    for file in files.iter() {
        let Some(prefix) = &file.package else {
            continue;
        };

        let names = file.contexts.iter().map(|c| c.name.name.clone());
        own.entry(prefix.clone()).or_default().extend(names);
    }

    let mut errors = clashing_names(files, &own);

    if own.is_empty() {
        return errors;
    }

    errors.extend(unlisted_packages(files, &own));

    for file in files.iter_mut() {
        let Some(prefix) = file.package.clone() else {
            continue;
        };

        let mine = &own[&prefix];

        for context in &mut file.contexts {
            context.name.name = prefixed(&prefix, &context.name.name);

            for from in froms(&mut context.items) {
                let text = from.text();

                if mine.contains(&text) && text != prefix {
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

/// The full name of the package module `name`: the package's own name for
/// its root module, `money`, and `money.pricing` for another.
fn prefixed(prefix: &str, name: &str) -> String {
    if name == prefix {
        return name.to_string();
    }

    format!("{prefix}.{name}")
}

/// A module named like a package, or `std`: `money.pricing` would then
/// name both a package's module and something inside the other `money`,
/// and their C names could clash. This holds in packages too, for every
/// package the program uses. A package's own root module has its name.
fn clashing_names(files: &[File], own: &HashMap<String, BTreeSet<String>>) -> Vec<Diagnostic> {
    let mut errors = Vec::new();

    for file in files {
        for context in &file.contexts {
            let name = &context.name.name;

            let message = if name == STANDARD_PREFIX {
                format!("a module can't be called `{name}`, because the standard modules are imported by that name")
            } else if own.contains_key(name) && file.package.as_deref() != Some(name) {
                format!("a module can't be called `{name}`, because the program uses a package by that name")
            } else {
                continue;
            };

            errors.push(Diagnostic::new(message, context.name.span));
        }
    }

    errors
}

/// Each name in a file that reaches into a package its croft.toml doesn't
/// list in `[dependencies]`. A file's own package is always its to use.
fn unlisted_packages(files: &[File], own: &HashMap<String, BTreeSet<String>>) -> Vec<Diagnostic> {
    let mut errors = Vec::new();

    for file in files {
        let Some(uses) = &file.uses_packages else {
            continue;
        };

        // A name can be found twice, as an import's `from` and as a name
        // written with dots, so each place is reported once.
        let mut seen: Vec<(String, Span)> = Vec::new();

        for (text, span) in named_where(file) {
            if seen.contains(&(text.clone(), span)) {
                continue;
            }

            seen.push((text.clone(), span));

            let Some((prefix, _)) = text.split_once('.') else {
                continue;
            };

            let is_package = own.contains_key(prefix);
            let allowed =
                file.package.as_deref() == Some(prefix) || uses.iter().any(|used| used == prefix);

            // A name inside the file's own package, such as `Rates.Rate`,
            // starts with one of its contexts, not a prefix.
            let inside = (file.package.as_ref())
                .and_then(|mine| own.get(mine))
                .is_some_and(|mine| mine.contains(prefix));

            if !is_package || allowed || inside {
                continue;
            }

            let message = match &file.package {
                Some(package) => format!("`{text}` is in a package that the croft.toml of `{package}` doesn't list in [dependencies]. Add it there to use it"),
                None => format!("`{text}` is in a package that this project's croft.toml doesn't list in [dependencies]. Add it there to use it"),
            };

            errors.push(Diagnostic::new(message, span));
        }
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
        .flat_map(|(prefix, names)| names.iter().map(move |name| prefixed(prefix, name)))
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
/// from, calls ports from and names in full.
fn named(file: &File) -> Vec<String> {
    named_where(file)
        .into_iter()
        .map(|(text, _)| text)
        .collect()
}

/// The names `named` gives, each with where it's written.
fn named_where(file: &File) -> Vec<(String, Span)> {
    let mut items: Vec<ContextItem> = (file.contexts.iter())
        .flat_map(|context| context.items.clone())
        .collect();

    let written = |path: &Path| (path.text(), path.span());

    let mut names: Vec<(String, Span)> = froms(&mut items)
        .into_iter()
        .map(|from| written(from))
        .collect();

    names.extend(file.dotted_names.iter().map(written));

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
