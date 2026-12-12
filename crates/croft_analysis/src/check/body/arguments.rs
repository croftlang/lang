//! Matching call arguments to parameters.

use croft_syntax::ast::{Argument, ExprKind, Identifier};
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
        if !require_names && is_mixed(arguments.iter().map(|a| a.name.is_some())) {
            let names: Vec<Option<&str>> = (arguments.iter())
                .map(|a| a.name.as_ref().map(|n| n.name.as_str()))
                .collect();
            let values: Vec<String> = arguments.iter().map(|a| a.value.text()).collect();
            let parameters: Vec<&str> = parameters.iter().map(|(p, _)| p.as_str()).collect();

            let message = mixed(callee, &names, &values, &parameters);
            self.error(message, first_other_way(arguments));

            for argument in arguments {
                self.expr(&argument.value, None);
            }

            return;
        }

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

            let next = matches!(parameters[index].1, Type::Next(_));
            self.passing_next = next && matches!(argument.value.kind, ExprKind::Name(_));
            self.expect(&argument.value, &parameters[index].1);
            self.passing_next = false;
        }

        for (index, (name, _)) in parameters.iter().enumerate() {
            if !given[index] {
                self.error(format!("`{callee}` needs a value for `{name}`"), span);
            }
        }
    }
}

/// Whether some of the arguments, each named or not, are named and others
/// aren't. Arguments are all named or all written by place.
pub(crate) fn is_mixed(named: impl Iterator<Item = bool>) -> bool {
    let (mut some_named, mut some_not) = (false, false);

    for is_named in named {
        some_named |= is_named;
        some_not |= !is_named;
    }

    some_named && some_not
}

/// Where the first argument written the other way from the first one is:
/// its name, or its value when it has none.
fn first_other_way(arguments: &[Argument]) -> Span {
    let first_named = arguments[0].name.is_some();

    let other = (arguments.iter()).find(|a| a.name.is_some() != first_named);

    match other {
        Some(Argument {
            name: Some(name), ..
        }) => name.span,
        Some(argument) => argument.value.span,
        None => arguments[0].value.span,
    }
}

/// The message for arguments to `callee` where some are named and some
/// aren't, each written as `values`. When each of `parameters` gets one
/// argument, it shows the call with every argument named:
/// "name every argument to `add` or none of them: `add(a: 2, b: 3)`".
pub(crate) fn mixed(
    callee: &str,
    names: &[Option<&str>],
    values: &[String],
    parameters: &[&str],
) -> String {
    let message = format!("name every argument to `{callee}` or none of them");

    let mut given: Vec<Option<&String>> = vec![None; parameters.len()];

    // Named arguments go to their parameters, then the others fill the
    // parameters left, in order.
    for (name, value) in names.iter().zip(values) {
        let Some(name) = name else {
            continue;
        };

        let Some(index) = parameters.iter().position(|p| p == name) else {
            return message;
        };

        if given[index].replace(value).is_some() {
            return message;
        }
    }

    for (_, value) in (names.iter().zip(values)).filter(|(name, _)| name.is_none()) {
        let Some(slot) = given.iter_mut().find(|slot| slot.is_none()) else {
            return message;
        };

        *slot = Some(value);
    }

    let named: Option<Vec<String>> = (parameters.iter().zip(&given))
        .map(|(parameter, value)| Some(format!("{parameter}: {}", (*value)?)))
        .collect();

    match named {
        Some(named) => format!("{message}: `{callee}({})`", named.join(", ")),
        None => message,
    }
}

/// The message for a call to `callee`, which takes `count` arguments, given
/// `found`: "`weigh` takes 1 argument, not 4".
pub(crate) fn too_many(callee: &str, count: usize, found: usize) -> String {
    match count {
        0 => format!("`{callee}` takes no arguments, not {found}"),
        1 => format!("`{callee}` takes 1 argument, not {found}"),
        _ => format!("`{callee}` takes {count} arguments, not {found}"),
    }
}
