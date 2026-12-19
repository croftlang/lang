//! The standard contexts: built-in names a context imports before using,
//! such as `import { trim, split } from Std.Text`. The core types, list and
//! option methods, `Range` and `Length` need no import, and nor do the names
//! of `Std.Storage` and `Std.Console`.

use croft_syntax::ast::Path;

/// Each standard context and the names it provides.
pub const STANDARD_CONTEXTS: [(&str, &[&str]); 4] = [
    (
        TEXT_CONTEXT,
        &[
            "code_at",
            "contains",
            "ends_with",
            "from_code",
            "from_hex",
            "index_of",
            "join",
            "lines",
            "pad_left",
            "pad_right",
            "repeat",
            "replace",
            "slice",
            "split",
            "starts_with",
            "to_decimal",
            "to_hex",
            "to_int",
            "to_bytes",
            "to_text",
            "to_lower",
            "to_upper",
            "trim",
        ],
    ),
    (
        "Std.Numbers",
        &[
            "Decimal",
            "abs",
            "checked_add",
            "checked_multiply",
            "checked_subtract",
            "clamp",
            "max",
            "min",
            "pow",
            "sign",
            "sqrt",
        ],
    ),
    ("Std.Collections", &["Map", "Set"]),
    (
        ENCODING_CONTEXT,
        &[
            "crc16",
            "crc32",
            "from_base64",
            "from_hex",
            "percent_decode",
            "percent_encode",
            "to_base64",
            "to_hex",
        ],
    ),
];

/// The standard context of hex, base64, percent-encoding and checksums.
pub const ENCODING_CONTEXT: &str = "Std.Encoding";

/// The standard context of strings and character codes.
pub const TEXT_CONTEXT: &str = "Std.Text";

/// The functions two standard contexts both provide, such as `from_hex`,
/// which reads an `Int` in `Std.Text` and `Bytes` in `Std.Encoding`. A
/// method may share a name, since the receiver's type picks one, but a
/// function has nothing to pick by, so a context imports each of these
/// from one context only, and that import decides what it means there.
pub const SHARED_FUNCTIONS: [&str; 1] = ["from_hex"];

/// The names a standard context provides, if `context` is one.
pub fn standard_names(context: &str) -> Option<&'static [&'static str]> {
    STANDARD_CONTEXTS
        .iter()
        .find(|(name, _)| *name == context)
        .map(|(_, names)| *names)
}

/// The standard context called `context`, as the compiler names it, if
/// `context` is one of those whose names are built in.
pub fn standard_context_named(context: &str) -> Option<&'static str> {
    (STANDARD_CONTEXTS.iter())
        .map(|(name, _)| *name)
        .find(|name| *name == context)
}

/// The standard context that provides `name`, if one does: the first, when
/// more than one does.
pub fn standard_context_of(name: &str) -> Option<&'static str> {
    standard_contexts_of(name).next()
}

/// Every standard context that provides `name`. Two can, for methods of
/// different types, such as `to_hex` on `Bytes` from `Std.Encoding` and on
/// `Int` from `Std.Text`.
pub fn standard_contexts_of(name: &str) -> impl Iterator<Item = &'static str> + '_ {
    STANDARD_CONTEXTS
        .iter()
        .filter(move |(_, names)| names.contains(&name))
        .map(|(context, _)| *context)
}

/// Whether a name a standard context provides is a type: the types,
/// `Decimal`, `Map` and `Set`, are the names that start with a capital.
fn is_type_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
}

/// The built-in type `text` names with its standard context in front, such
/// as `Map` for `Std.Collections.Map`, if it names one.
pub fn standard_type(text: &str) -> Option<&'static str> {
    let (context, name) = text.rsplit_once('.')?;
    let names = standard_names(context)?;

    names
        .iter()
        .copied()
        .find(|n| *n == name && is_type_name(n))
}

/// The name a written type goes by: `Map` for `Std.Collections.Map`, a
/// built-in type with its standard context in front, and the path as
/// written for any other type.
pub fn type_name(path: &Path) -> String {
    let text = path.text();

    standard_type(&text).map_or(text, str::to_string)
}

/// Why a type written with a standard context in front isn't one, such as
/// `Std.Files.Map`, `Std.Collections.Mapp` or `Std.Time.Datee`, listing the
/// types that context has. `exported_types` gives those of a standard
/// context written in Croft, read from its source. `None` for a path that
/// doesn't start with a standard context.
pub fn wrong_standard_type_message(
    text: &str,
    exported_types: impl Fn(&str) -> Vec<String>,
) -> Option<String> {
    let (context, name) = text.rsplit_once('.')?;
    let is_standard = standard_names(context).is_some() || standard_source(context).is_some();

    if !is_standard {
        return None;
    }

    let home = standard_contexts_of(name).find(|_| is_type_name(name));

    if let Some(home) = home.filter(|home| *home != context) {
        return Some(format!(
            "`{context}` has no type `{name}`: it's in `{home}`, so write `{home}.{name}`"
        ));
    }

    let types: Vec<String> = match standard_names(context) {
        Some(names) => (names.iter())
            .filter(|n| is_type_name(n))
            .map(|n| n.to_string())
            .collect(),
        None => exported_types(context),
    };

    let types: Vec<String> = types.iter().map(|n| format!("`{n}`")).collect();

    match types.as_slice() {
        [] => Some(format!("`{context}` has no types")),
        [only] => Some(format!("`{context}` has no type `{name}`; it has {only}")),
        [rest @ .., last] => Some(format!(
            "`{context}` has no type `{name}`; it has {} and {last}",
            rest.join(", ")
        )),
    }
}

/// The standard context every program has, whose names need no import:
/// the `Console`, `Arguments`, `Environment` and `Process` ports, which
/// every target supplies.
pub const CONSOLE_CONTEXT: &str = "Std.Console";

/// The name in front of every standard context, as in `Std.Files`.
pub const STANDARD_PREFIX: &str = "Std";

/// The standard context every program with a repository has, whose names
/// need no import: `StorageError` and its errors.
pub const STORAGE_CONTEXT: &str = "Std.Storage";

/// The built-in adapter for `Storage` that keeps aggregates in memory: where
/// a repository keeps them when croft.toml names nothing else.
pub const MEMORY_STORAGE: &str = "MemoryStorage";
/// The built-in adapter for `Storage` that keeps aggregates in files.
pub const FILE_STORAGE: &str = "FileStorage";

/// The source of a standard context written in Croft, if `context` is one.
/// The sources are kept in `croft_std`, beside the C of their adapters; they
/// join the program only when something imports from them.
pub fn standard_source(context: &str) -> Option<&'static str> {
    croft_std::context(context).map(|context| context.source)
}

pub(crate) mod closest;
mod sources;

pub use closest::{standard_context_names, wrong_standard_context_message};
pub use sources::{
    add_standard_sources, not_found_message, standard_context_exporting, standard_source_id,
};
