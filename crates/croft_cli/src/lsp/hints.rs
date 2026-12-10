//! Size hints in the editor: each one on the line of the field, function
//! or target it's for, at the quiet `HINT` severity. A size hint that reads
//! the same on every target shows once; one that differs shows once for
//! each group of targets it reads the same on, naming them.

use croft_codegen::SizeHint;
use croft_syntax::Span;

use super::session::ProjectState;
use super::sizes::listed;

/// Each size hint for the project on every target in `croft.toml`, as the
/// name it's for and its message, worked out once for this check.
pub fn hint_messages(state: &ProjectState) -> Vec<(Span, String)> {
    let targets = state.sizes();
    let mut groups: Vec<(&SizeHint, String, Vec<&str>)> = Vec::new();

    for (target, _, hints) in targets {
        for hint in hints {
            let message = hint.message(None);

            let found = (groups.iter_mut())
                .find(|(kept, kept_message, _)| kept.span == hint.span && *kept_message == message);

            match found {
                Some((_, _, on)) => on.push(target),
                None => groups.push((hint, message, vec![target])),
            }
        }
    }

    (groups.into_iter())
        .map(|(hint, message, on)| {
            let message = match on.len() == targets.len() {
                true => message,
                false => {
                    let named: Vec<String> =
                        on.iter().map(|target| format!("`{target}`")).collect();
                    let named: Vec<&str> = named.iter().map(String::as_str).collect();

                    hint.message(Some(&listed(&named)))
                }
            };

            (hint.span, format!("size hint: {message}"))
        })
        .collect()
}
