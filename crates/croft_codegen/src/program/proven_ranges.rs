//! `Range` checks a function's callers have already made. A function checks
//! each argument against its parameter's constraints when it starts. When
//! every call to it passes whole numbers the caller already knows are inside
//! a parameter's `Range` (a loop counter, a `let` with a `Range`, a
//! constant, another function's checked result), that check can never fail
//! there, so the function leaves it out and checks only the rest. GCC and
//! Clang are still told the `Range` holds (`CROFT_ASSUME` in croft.h), since
//! a check let them use it, and losing that made spectral-norm 5% slower.
//!
//! Which calls prove their arguments is only known once every body is
//! written. So a function with a `Range` a call could prove starts with a
//! marker line, and a call that proves every such `Range` calls it as
//! `croft_proven_` and its C name. Once the whole program is written,
//! `settle_proven_ranges` puts the check back in place of the marker,
//! without those `Range`s when every call proved them, and calls the
//! function by its own name again. A function reached any other way (as a
//! value, from `main`, by a call that doesn't prove them) keeps its whole
//! check, at no cost to the calls that proved theirs.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::ConstraintUse;

use super::constraints::{CheckPlace, Checked};
use crate::function::has_contents_constraint;
use crate::function::range::Span;
use crate::names::{c_name, c_parameter};
use crate::types::constant::evaluate;
use crate::Generator;

/// What a call to a function is renamed to when it proves every `Range`
/// the function could leave out. No Croft name gives a C name starting
/// this way, since every one starts with its context's name.
pub const PROVEN: &str = "croft_proven_";

/// Marks the line a function's argument check goes on, around the check's
/// place in `Generator::proven_ranges`. User text can't hold it: strings
/// reach C with control characters written as octal codes.
const MARK: char = '\u{1}';

/// A function's argument check, written once every call is known.
#[derive(Clone, Debug)]
pub struct ProvenCheck {
    /// The function's C name.
    function: String,
    /// The call to its whole check.
    whole: String,
    /// The call to its check without the `Range`s calls can prove, if it
    /// has anything else to check.
    rest: Option<String>,
    /// Those `Range`s, as conditions the C compiler may take as true when
    /// every call proves them, as it would after a check.
    assumed: Vec<String>,
}

impl<'a> Generator<'a> {
    /// The constant `Range`s on whole-number parameters of `found` that a
    /// call could prove, by parameter: each one's place among the
    /// parameters and every such `Range` it has. Only plain functions,
    /// translations and operations count: a task's arguments are checked
    /// in steps, and a constraint's where it's used.
    pub fn provable_ranges(&self, found: &Resolved) -> Vec<(usize, Vec<Span>)> {
        let plain = matches!(
            found.kind,
            SymbolKind::Function | SymbolKind::Translation | SymbolKind::Operation
        );

        let task = self.facts.spawned.contains(found) || self.facts.stepped.contains(found);

        if !plain || task {
            return Vec::new();
        }

        let Some(decl) = self.function_decl(found) else {
            return Vec::new();
        };

        if decl.body.is_none() || !decl.type_parameters.is_empty() {
            return Vec::new();
        }

        let parameters = self.parameters_of(found);

        (decl
            .parameters
            .iter()
            .flatten()
            .zip(&parameters)
            .enumerate())
        .filter(|(_, (_, (_, ty)))| *ty == Type::Int)
        .filter_map(|(index, (parameter, _))| {
            let spans: Vec<Span> = (parameter.constraints.iter())
                .filter_map(|constraint| self.constant_range(&found.context, constraint))
                .collect();

            (!spans.is_empty()).then_some((index, spans))
        })
        .collect()
    }

    /// The `Range`s in `provable` (from `provable_ranges`) as C conditions on
    /// `found`'s parameters, leaving out an end at the edge of what an `Int`
    /// holds, which every value is inside anyway.
    pub fn assumed_ranges(&self, found: &Resolved, provable: &[(usize, Vec<Span>)]) -> Vec<String> {
        let parameters = self.parameters_of(found);

        (provable.iter())
            .filter_map(|(index, spans)| Some((c_parameter(&parameters.get(*index)?.0), spans)))
            .flat_map(|(name, spans)| {
                spans.iter().filter_map(move |span| {
                    let mut ends = Vec::new();

                    if span.low > i64::from(i32::MIN) {
                        ends.push(format!("{name} >= {}L", span.low));
                    }

                    if span.high < i64::from(i32::MAX) {
                        ends.push(format!("{name} <= {}L", span.high));
                    }

                    (!ends.is_empty()).then(|| ends.join(" && "))
                })
            })
            .collect()
    }

    /// The call to a check of `found`'s arguments without the constant
    /// `Range`s of its whole-number parameters, for when every call proves
    /// them, or `None` when that leaves nothing to check. `checked` is what
    /// its whole check checks.
    pub fn unproven_check(
        &self,
        found: &Resolved,
        place: &CheckPlace,
        checked: &[Checked],
    ) -> Option<String> {
        let left: Vec<Vec<ConstraintUse>> = (checked.iter())
            .map(|(_, ty, constraints, _)| {
                (constraints.iter())
                    .filter(|constraint| {
                        *ty != Type::Int
                            || self.constant_range(&found.context, constraint).is_none()
                    })
                    .cloned()
                    .collect()
            })
            .collect();

        // Parameters with nothing left to check aren't passed to it.
        let rest: Vec<Checked> = (checked.iter().zip(&left))
            .filter(|((_, _, _, written), left)| {
                !left.is_empty() || written.is_some_and(has_contents_constraint)
            })
            .map(|((name, ty, _, written), left)| {
                (name.clone(), ty.clone(), left.as_slice(), *written)
            })
            .collect();

        self.argument_check(&format!("rest_{}", c_name(found)), place, &rest)
    }

    /// The values `constraint`, written in `context`, allows, when it's the
    /// built-in `Range` with constant ends and no `or`.
    fn constant_range(&self, context: &str, constraint: &ConstraintUse) -> Option<Span> {
        let declared = (self.model.resolve(context, None, &constraint.name))
            .is_some_and(|found| found.kind == SymbolKind::Constraint);

        if constraint.each
            || constraint.error.is_some()
            || declared
            || constraint.name.text() != "Range"
        {
            return None;
        }

        let [low, high] = constraint.arguments.as_slice() else {
            return None;
        };

        let low = evaluate(self.program, &self.model, context, low)?;
        let high = evaluate(self.program, &self.model, context, high)?;

        Some(Span::new(low, high))
    }

    /// The line a function starts with in place of its argument check,
    /// `whole`, when some of it is `Range`s its calls could prove; `rest`
    /// is the check without them, if anything's left.
    pub fn proven_check_line(
        &self,
        function: &str,
        (whole, rest): (String, Option<String>),
        assumed: Vec<String>,
    ) -> String {
        let mut checks = self.proven_ranges.borrow_mut();

        checks.push(ProvenCheck {
            function: function.to_string(),
            whole,
            rest,
            assumed,
        });

        format!("{MARK}{}{MARK}", checks.len() - 1)
    }

    /// Puts each function's argument check in place of its marker in
    /// `texts`, every function written: without the `Range`s its calls
    /// prove when they all prove them, and otherwise whole. Calls renamed
    /// for proving them call the function by its own name again, and a
    /// check function nothing calls any more isn't written.
    pub fn settle_proven_ranges(&self, written: &mut [&mut String]) {
        let checks = std::mem::take(&mut *self.proven_ranges.borrow_mut());

        if checks.is_empty() {
            return;
        }

        // A check function can call a function too, working out a
        // constraint's arguments.
        let mut bodies: Vec<String> = (self.checks.borrow().iter())
            .map(|(_, body)| body.clone())
            .collect();

        let mut texts: Vec<&mut String> = written.iter_mut().map(|text| &mut **text).collect();
        texts.extend(bodies.iter_mut());

        let count = |texts: &[&mut String], name: &str| -> usize {
            texts.iter().map(|text| count_name(text, name)).sum()
        };

        let mut dropped = Vec::new();

        for (index, check) in checks.iter().enumerate() {
            let proven = count(&texts, &format!("{PROVEN}{}", check.function));

            // The function's own definition names it once.
            let others = count(&texts, &check.function).saturating_sub(1);

            let lines: Vec<String> = match proven > 0 && others == 0 {
                true => {
                    dropped.push(check_name(&check.whole));

                    (check.assumed.iter())
                        .map(|condition| format!("CROFT_ASSUME({condition});"))
                        .chain(check.rest.clone())
                        .collect()
                }
                false => {
                    dropped.extend(check.rest.as_deref().map(check_name));
                    vec![check.whole.clone()]
                }
            };

            let marker = format!("{MARK}{index}{MARK}");

            for text in texts.iter_mut() {
                if text.contains(&marker) {
                    **text = put_lines(text, &marker, &lines);
                }
            }
        }

        for text in texts.iter_mut() {
            if text.contains(PROVEN) {
                **text = text.replace(PROVEN, "");
            }
        }

        debug_assert!(texts.iter().all(|text| !text.contains(MARK)));

        // Each check function's own definition names it once.
        let unused: Vec<String> = (dropped.into_iter())
            .filter(|name| count(&texts, name) <= 1)
            .collect();

        let mut kept = self.checks.borrow_mut();

        for ((_, body), settled) in kept.iter_mut().zip(bodies) {
            *body = settled;
        }

        kept.retain(|(prototype, _)| {
            !unused
                .iter()
                .any(|name| prototype.contains(&format!(" {name}(")))
        });
    }
}

/// The name a check's call calls: `croft_check_X` in `croft_check_X(a, b);`.
fn check_name(call: &str) -> String {
    call.split('(').next().unwrap_or(call).trim().to_string()
}

/// `text` with the line holding `marker` set to `lines`, each at its
/// indent, or taken out when there are none.
fn put_lines(text: &str, marker: &str, lines: &[String]) -> String {
    let Some(at) = text.find(marker) else {
        return text.to_string();
    };

    let start = text[..at].rfind('\n').map_or(0, |found| found + 1);
    let end = text[at..]
        .find('\n')
        .map_or(text.len(), |found| at + found + 1);
    let indent = &text[start..at];

    let written: String = (lines.iter())
        .map(|line| format!("{indent}{line}\n"))
        .collect();

    format!("{}{written}{}", &text[..start], &text[end..])
}

/// How many times `name` is written in `text` as a whole C name.
fn count_name(text: &str, name: &str) -> usize {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';

    text.match_indices(name)
        .filter(|(at, _)| {
            let before = text[..*at].chars().next_back();
            let after = text[at + name.len()..].chars().next();

            !before.is_some_and(is_part) && !after.is_some_and(is_part)
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::{count_name, put_lines};

    #[test]
    fn counts_whole_names_only() {
        let text = "A_f(1); A_f2(2); croft_proven_A_f(3); x = A_f;";

        assert_eq!(count_name(text, "A_f"), 2);
        assert_eq!(count_name(text, "croft_proven_A_f"), 1);
    }

    #[test]
    fn puts_or_takes_out_the_marked_line() {
        let text = "{\n    \u{1}0\u{1}\n    f();\n}\n";
        let lines = ["a(p_a);".to_string(), "b(p_b);".to_string()];

        assert_eq!(
            put_lines(text, "\u{1}0\u{1}", &lines),
            "{\n    a(p_a);\n    b(p_b);\n    f();\n}\n"
        );
        assert_eq!(put_lines(text, "\u{1}0\u{1}", &[]), "{\n    f();\n}\n");
    }
}
