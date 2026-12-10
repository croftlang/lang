//! Named arguments to a constraint, as in `Range(low: 0, high: 99)`. Each
//! name matches one of the constraint's parameters after the value it
//! checks, as names in a call do, with the same messages, and the
//! arguments are all named or none are. Before checking, named arguments
//! are put in the order of the parameters, so everything after reads a
//! constraint's arguments by place.

use std::collections::HashMap;

use croft_syntax::ast::{each_constraint_use, ConstraintUse, File, Parameter};
use croft_syntax::Span;

use super::{Checker, Scope};
use crate::facts::{Member, MemberKind};
use crate::manifest::Manifest;
use crate::program::Program;
use crate::symbols::{build_table, SymbolKind};
use crate::types::{Resolved, Type};

/// What a name before an argument to `Range` or `Length` can be: the ends
/// of what it allows. A one-argument `Length(4)` has no name for its one end.
const BUILT_IN_PARAMETERS: [&str; 2] = ["low", "high"];

/// A mistake in matching a constraint's arguments to its parameters, by
/// place in each list.
enum Mismatch {
    /// A name no parameter has.
    NoParameter { argument: usize },
    /// The first argument past the last parameter.
    TooMany { argument: usize },
    /// A parameter given a second value.
    GivenAgain { parameter: usize, argument: usize },
    /// A parameter given no value.
    Missing { parameter: usize },
}

/// Which argument gives each parameter its value, and the mistakes, as a
/// call matches them: a name goes to its parameter, and each argument
/// without one to the next place. Each kind of mistake is reported once,
/// except a missing value, which is reported for each parameter.
fn match_names(names: &[Option<&str>], parameters: &[&str]) -> (Vec<Option<usize>>, Vec<Mismatch>) {
    let mut given: Vec<Option<usize>> = vec![None; parameters.len()];
    let mut given_again = vec![false; parameters.len()];
    let mut mismatches = Vec::new();
    let mut position = 0;
    let mut too_many_reported = false;

    for (argument, name) in names.iter().enumerate() {
        let index = match name {
            Some(name) => parameters.iter().position(|parameter| parameter == name),
            None => {
                position += 1;
                (position <= parameters.len()).then_some(position - 1)
            }
        };

        let Some(index) = index else {
            if name.is_some() {
                mismatches.push(Mismatch::NoParameter { argument });
            } else if !too_many_reported {
                mismatches.push(Mismatch::TooMany { argument });
                too_many_reported = true;
            }

            continue;
        };

        if given[index].is_some() && !given_again[index] {
            mismatches.push(Mismatch::GivenAgain {
                parameter: index,
                argument,
            });
            given_again[index] = true;
        }

        given[index].get_or_insert(argument);
    }

    for (parameter, argument) in given.iter().enumerate() {
        if argument.is_none() {
            mismatches.push(Mismatch::Missing { parameter });
        }
    }

    (given, mismatches)
}

/// The names written before `used`'s arguments, one for each.
fn written_names(used: &ConstraintUse) -> Vec<Option<&str>> {
    (0..used.arguments.len())
        .map(|index| {
            let name = used.names.get(index).and_then(Option::as_ref);
            name.map(|name| name.name.as_str())
        })
        .collect()
}

/// Whether any argument to `used` is named.
fn has_names(used: &ConstraintUse) -> bool {
    used.names.iter().any(Option::is_some)
}

/// The parameters a constraint's arguments give values for.
struct Parameters<'a> {
    /// The constraint: a declared one, or `Range` or `Length` with no context.
    owner: Resolved,
    names: Vec<&'a str>,
    /// Each parameter as declared, for a declared constraint.
    declared: Vec<&'a Parameter>,
}

impl<'a> Checker<'a> {
    /// The parameters after the checked value of the constraint `used`
    /// names, or `None` when it isn't a constraint.
    fn constraint_parameters(&self, scope: &Scope, used: &ConstraintUse) -> Option<Parameters<'a>> {
        let name = used.name.text();

        let Some(found) = self.find_path(scope, &used.name) else {
            if name != "Range" && name != "Length" {
                return None;
            }

            let owner = Resolved {
                context: String::new(),
                name,
                kind: SymbolKind::Constraint,
            };

            let names = BUILT_IN_PARAMETERS.to_vec();

            return Some(Parameters {
                owner,
                names,
                declared: Vec::new(),
            });
        };

        if found.kind != SymbolKind::Constraint {
            return None;
        }

        let program: &'a Program = self.program;
        let declared = (program.contexts.get(&found.context)).and_then(|context| {
            context
                .constraints
                .iter()
                .find(|c| c.name.name == found.name)
        })?;

        let declared: Vec<&'a Parameter> = declared.parameters.iter().skip(1).collect();
        let names = declared.iter().map(|p| p.name.name.as_str()).collect();

        Some(Parameters {
            owner: found,
            names,
            declared,
        })
    }

    /// Reports each name on an argument to `used` that its constraint has
    /// no parameter for, a parameter given more than once or not at all,
    /// and arguments past the last parameter, with the messages a call
    /// gives. Notes each name as the parameter it gives a value for, for
    /// editors.
    pub(super) fn check_constraint_names(&mut self, scope: &Scope, used: &ConstraintUse) {
        let Some(parameters) = self.constraint_parameters(scope, used) else {
            return;
        };

        let callee = used.name.text();
        let names = written_names(used);

        if super::body::is_mixed(names.iter().map(Option::is_some)) {
            let values: Vec<String> = used.arguments.iter().map(|a| a.text()).collect();
            let message = super::body::mixed(&callee, &names, &values, &parameters.names);
            let first_named = names[0].is_some();
            let other = (names.iter()).position(|name| name.is_some() != first_named);
            let span = other.map_or(used.name.span(), |argument| {
                (used.names[argument].as_ref()).map_or(used.arguments[argument].span, |n| n.span)
            });

            self.error(message, span);
            self.note_constraint_names(used, &parameters);

            return;
        }

        let (_, mismatches) = match_names(&names, &parameters.names);

        let name_span = |argument: usize| -> Span {
            match used.names.get(argument).and_then(Option::as_ref) {
                Some(name) => name.span,
                None => used.arguments[argument].span,
            }
        };

        for mismatch in mismatches {
            let (message, span) = match mismatch {
                Mismatch::NoParameter { argument } => (
                    format!(
                        "`{callee}` has no parameter `{}`",
                        names[argument].unwrap_or("")
                    ),
                    name_span(argument),
                ),
                Mismatch::TooMany { argument } => (
                    super::body::too_many(&callee, parameters.names.len(), names.len()),
                    used.arguments[argument].span,
                ),
                Mismatch::GivenAgain {
                    parameter,
                    argument,
                } => (
                    format!("`{}` is given more than once", parameters.names[parameter]),
                    used.arguments[argument].span,
                ),
                Mismatch::Missing { parameter } => (
                    format!(
                        "`{callee}` needs a value for `{}`",
                        parameters.names[parameter]
                    ),
                    used.name.span(),
                ),
            };

            self.error(message, span);
        }

        self.note_constraint_names(used, &parameters);
    }

    /// Notes each name on an argument to `used` as the parameter it gives a
    /// value for, so editors show the parameter and go to it.
    fn note_constraint_names(&mut self, used: &ConstraintUse, parameters: &Parameters) {
        let scope =
            (!parameters.owner.context.is_empty()).then(|| self.scope_of(&parameters.owner));

        for name in used.names.iter().flatten() {
            let Some(index) = parameters.names.iter().position(|p| *p == name.name) else {
                continue;
            };

            let declared = parameters.declared.get(index);
            let ty = match (&scope, declared) {
                (Some(scope), Some(declared)) => self.parameter_type(scope, declared),
                _ => Type::Unknown,
            };

            self.facts.members.push(Member {
                span: name.span,
                name: name.name.clone(),
                receiver: Type::Named(parameters.owner.clone()),
                ty,
                kind: MemberKind::Parameter,
                defined: declared.map(|declared| declared.name.span),
            });
        }
    }
}

/// Where a constraint use is written: its name's source, line and column.
type Place = (u32, u32, u32);

/// The place of `used`, to find it again.
fn place(used: &ConstraintUse) -> Place {
    let span = used.name.span();
    (span.source.0, span.line, span.column)
}

/// Puts the named arguments of every constraint use in `files` in the
/// order of the constraint's parameters, so `Range(high: 99, low: 0)` is
/// read as `Range(low: 0, high: 99)`. A use whose names don't match its
/// parameters is left as written, and checking reports it.
pub(crate) fn order_constraint_arguments(files: &mut [File], manifest: &Option<Manifest>) {
    let mut named: Vec<(String, ConstraintUse)> = Vec::new();

    for file in files.iter_mut() {
        each_constraint_use(file, &mut |context, used| {
            if has_names(used) {
                named.push((context.to_string(), used.clone()));
            }
        });
    }

    if named.is_empty() {
        return;
    }

    let orders = orders_of(files, manifest, &named);

    if orders.is_empty() {
        return;
    }

    for file in files.iter_mut() {
        each_constraint_use(file, &mut |_, used| {
            let Some(order) = orders.get(&place(used)) else {
                return;
            };

            let mut arguments = std::mem::take(&mut used.arguments);
            let mut names = std::mem::take(&mut used.names);
            names.resize(arguments.len(), None);

            let mut taken: Vec<_> = (arguments.drain(..).zip(names.drain(..)))
                .map(Some)
                .collect();

            for &index in order {
                let Some((argument, name)) = taken[index].take() else {
                    continue;
                };

                used.arguments.push(argument);
                used.names.push(name);
            }
        });
    }
}

/// For each of the `named` constraint uses whose names match its
/// parameters, which argument goes in each place, by where it's written.
fn orders_of(
    files: &[File],
    manifest: &Option<Manifest>,
    named: &[(String, ConstraintUse)],
) -> HashMap<Place, Vec<usize>> {
    let mut program = Program::from_files(files.to_vec());

    for (name, context) in &mut program.contexts {
        context.is_standard = crate::standard::standard_source(name).is_some();
    }

    program.manifest = manifest.clone();

    let mut errors = Vec::new();
    let tables = (program.contexts.iter())
        .map(|(name, context)| (name.clone(), build_table(context, &mut errors)))
        .collect();

    let checker = Checker::new(&program, tables, errors);
    let mut orders = HashMap::new();

    for (context, used) in named {
        let Some(context) = program.contexts.get(context) else {
            continue;
        };

        let scope = Scope {
            context,
            aggregate: None,
            service: None,
            arguments: &[],
            instance: None,
        };

        let Some(parameters) = checker.constraint_parameters(&scope, used) else {
            continue;
        };

        let names = written_names(used);
        let (given, mismatches) = match_names(&names, &parameters.names);

        if !mismatches.is_empty() || super::body::is_mixed(names.iter().map(Option::is_some)) {
            continue;
        }

        let order: Vec<usize> = given.into_iter().flatten().collect();
        orders.insert(place(used), order);
    }

    orders
}

#[cfg(test)]
mod tests {
    use super::{match_names, Mismatch};

    #[test]
    fn names_go_to_their_parameters_and_the_rest_by_place() {
        let (given, mismatches) = match_names(&[Some("high"), None], &["low", "high"]);

        assert_eq!(given, vec![Some(1), Some(0)]);
        assert!(mismatches.is_empty());
    }

    #[test]
    fn a_missing_parameter_is_a_mismatch() {
        let (_, mismatches) = match_names(&[Some("high")], &["low", "high"]);

        assert!(matches!(
            mismatches.as_slice(),
            [Mismatch::Missing { parameter: 0 }]
        ));
    }
}
