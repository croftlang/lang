//! Matching call arguments to parameters.

use croft_syntax::ast::{Argument, Identifier};
use croft_syntax::Span;

use super::BodyChecker;
use crate::facts::MemberKind;
use crate::types::{Resolved, Type};

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// Notes each named argument as the parameter or field it gives a value
    /// for, for editors: `id` in `Bed.Open(id: 1)` is `Open`'s parameter.
    /// `declared` is each parameter's or field's name where it's declared,
    /// in the order of `parameters`, and `owner` what declares them.
    pub(super) fn note_argument_names(
        &mut self,
        arguments: &[Argument],
        declared: &[&Identifier],
        parameters: &[(String, Type)],
        owner: Resolved,
        kind: MemberKind,
    ) {
        let owner = Type::Named(owner);

        for name in arguments
            .iter()
            .filter_map(|argument| argument.name.as_ref())
        {
            let Some(index) = declared.iter().position(|d| d.name == name.name) else {
                continue;
            };

            let ty = parameters
                .get(index)
                .map_or(Type::Unknown, |(_, ty)| ty.clone());
            let defined = Some(declared[index].span);
            self.note_member(name, &owner, &ty, kind, defined);
        }
    }

    /// Matches arguments, positional or named, to parameters, each exactly once.
    /// Each kind of mistake is reported once per call, however many arguments
    /// repeat it, so a call with thousands of arguments gives one error.
    pub(super) fn check_arguments(
        &mut self,
        arguments: &[Argument],
        parameters: &[(String, Type)],
        callee: &str,
        span: Span,
        require_names: bool,
    ) {
        let mut given = vec![false; parameters.len()];
        let mut given_again = vec![false; parameters.len()];
        let mut position = 0;
        let mut unnamed_reported = false;
        let mut too_many_reported = false;

        for argument in arguments {
            let index = match &argument.name {
                Some(name) => parameters
                    .iter()
                    .position(|(parameter, _)| parameter == &name.name),
                None => {
                    if require_names && !unnamed_reported {
                        let message =
                            format!("arguments to `{callee}` are always named: `name: value`");
                        self.error(message, argument.value.span);
                        unnamed_reported = true;
                    }

                    position += 1;

                    (position <= parameters.len()).then_some(position - 1)
                }
            };

            let Some(index) = index else {
                if let Some(name) = &argument.name {
                    self.error(
                        format!("`{callee}` has no parameter `{}`", name.name),
                        name.span,
                    );
                } else if !too_many_reported {
                    let message = too_many(callee, parameters.len(), arguments.len());
                    self.error(message, argument.value.span);
                    too_many_reported = true;
                }

                self.expr(&argument.value, None);
                continue;
            };

            if given[index] && !given_again[index] {
                self.error(
                    format!("`{}` is given more than once", parameters[index].0),
                    argument.value.span,
                );
                given_again[index] = true;
            }

            given[index] = true;
            self.expect(&argument.value, &parameters[index].1);
        }

        for (index, (name, _)) in parameters.iter().enumerate() {
            if !given[index] {
                self.error(format!("`{callee}` needs a value for `{name}`"), span);
            }
        }
    }
}

/// The message for a call to `callee`, which takes `count` arguments, given
/// `found`: "`weigh` takes 1 argument, not 4".
fn too_many(callee: &str, count: usize, found: usize) -> String {
    match count {
        0 => format!("`{callee}` takes no arguments, not {found}"),
        1 => format!("`{callee}` takes 1 argument, not {found}"),
        _ => format!("`{callee}` takes {count} arguments, not {found}"),
    }
}
