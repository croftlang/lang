//! The names each context declares, and what kind of thing each one is.
//!
//! Members of an aggregate are listed under the aggregate's name, so the
//! `Enemy` entity of `Room` is `Room.Enemy`. `Room.Error` names all of the
//! aggregate's errors at once. An instance of a generic value is named with
//! its type arguments, which can name other contexts, as `Pair<Ward.Beds, Int>`
//! does, so a full name is split only at dots outside type arguments.

mod build;
mod kind;

use std::collections::HashMap;

use croft_syntax::ast::Identifier;
use croft_syntax::{Diagnostic, Span};

pub use build::build_table;
pub use kind::SymbolKind;

/// What kind of thing a declared name is, and where it is declared.
#[derive(Debug, Clone, Copy)]
pub struct Symbol {
    pub kind: SymbolKind,
    pub span: Span,
}

/// Every name one context declares, by full name, such as `Room.Enemy`.
#[derive(Debug, Default)]
pub struct SymbolTable {
    pub symbols: HashMap<String, Symbol>,
    /// The names declared more than once, which are reported once.
    pub repeated: std::collections::HashSet<String>,
}

impl SymbolTable {
    /// The symbol for a name, if the context declares it.
    pub fn get(&self, name: &str) -> Option<Symbol> {
        self.symbols.get(name).copied()
    }

    /// Adds a name, reporting it if the context already declares it.
    fn add(&mut self, name: String, kind: SymbolKind, span: Span, errors: &mut Vec<Diagnostic>) {
        if self.symbols.contains_key(&name) {
            errors.push(Diagnostic::new(
                format!("`{name}` is declared more than once"),
                span,
            ));

            self.repeated.insert(name);
            return;
        }

        self.symbols.insert(name, Symbol { kind, span });
    }

    /// Adds each name with `prefix` in front, such as `Room.` for an aggregate's members.
    fn add_all<'a>(
        &mut self,
        names: impl IntoIterator<Item = &'a Identifier>,
        prefix: &str,
        kind: SymbolKind,
        errors: &mut Vec<Diagnostic>,
    ) {
        for name in names {
            self.add(format!("{prefix}{}", name.name), kind, name.span, errors);
        }
    }
}

/// The parts of a full name, split at each dot outside type arguments:
/// `Room` and `Enemy` for `Room.Enemy`, but `Pair<Ward.Beds, Int>` whole,
/// since its dot belongs to a type argument.
pub fn name_parts(name: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;

    for (index, c) in name.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            '.' if depth == 0 => {
                parts.push(&name[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }

    parts.push(&name[start..]);

    parts
}

/// A full name split at its first dot outside type arguments: `Room` and
/// `Enemy` for `Room.Enemy`, or `None` for a name of one part, such as
/// `Pair<Ward.Beds, Int>`.
pub fn split_name(name: &str) -> Option<(&str, &str)> {
    let first = name_parts(name)[0];

    if first.len() == name.len() {
        return None;
    }

    Some((first, &name[first.len() + 1..]))
}

/// The last part of a full name: `Enemy` for `Room.Enemy`, and
/// `Pair<Ward.Beds, Int>` for itself.
pub fn last_part(name: &str) -> &str {
    name_parts(name).last().copied().unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::{last_part, name_parts, split_name};

    /// A member of an aggregate splits at its dot.
    #[test]
    fn splits_a_member() {
        assert_eq!(name_parts("Room.Enemy"), vec!["Room", "Enemy"]);
        assert_eq!(split_name("Room.Enemy"), Some(("Room", "Enemy")));
        assert_eq!(last_part("Room.Enemy"), "Enemy");
    }

    /// The dots inside an instance's type arguments don't split it.
    #[test]
    fn keeps_type_arguments_whole() {
        let name = "Pair<Ward.Beds, Box<Ward.Beds>>";

        assert_eq!(name_parts(name), vec![name]);
        assert_eq!(split_name(name), None);
        assert_eq!(last_part(name), name);
        assert_eq!(
            split_name("Front.Pair<Ward.Beds, Int>"),
            Some(("Front", "Pair<Ward.Beds, Int>"))
        );
    }
}
