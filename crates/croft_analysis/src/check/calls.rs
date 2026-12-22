//! The ports a service lists with `calls { ... }`, perhaps from
//! another context and perhaps under another name.

use croft_syntax::ast::CalledPort;

use super::{Checker, Scope};
use crate::standard::standard_names;
use crate::types::Resolved;

impl<'a> Checker<'a> {
    /// What a `calls` entry names: looked up in the context after `from`
    /// when there is one, otherwise from where the service is.
    pub(super) fn find_called(&self, scope: &Scope, called: &CalledPort) -> Option<Resolved> {
        let path = &called.name.path;

        let Some(from) = &called.from else {
            return self.find_path(scope, path);
        };

        let (from, text) = (from.text(), path.text());
        let provided = standard_names(&from).is_some_and(|names| names.contains(&text.as_str()));

        if !provided && !self.is_exported(&from, &text) {
            return None;
        }

        self.lookup(&from, &text)
    }
}
