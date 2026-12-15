//! `where` clauses and the constraints they apply.

use croft_syntax::ast::{ConstraintUse, Expr, ExprKind, TypeExpr, UnaryOp};

use super::evaluate::Bindings;
use super::known::Known;
use super::{Checker, Scope};
use crate::facts::BuiltinName;
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

/// How many arguments each built-in constraint takes, after the value it checks.
const BUILTIN_CONSTRAINTS: [(&str, &[usize]); 2] = [("Range", &[2]), ("Length", &[1, 2])];

/// Where a `where` clause is written, which decides whether its constraints
/// may end with `or Error`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ConstraintPlace {
    /// A parameter of a function, service, command or factory: the call can
    /// fail with the error.
    Parameter,
    /// A parameter of a port operation or of a constraint, which has no body
    /// of its own to fail.
    Declaration,
    Field,
    Result,
    Identity,
    LoopCounter,
    /// A `let` name in a body, which must keep its constraints whatever
    /// `set` changes it to.
    Let,
    /// A constant, whose value is known when the program is compiled.
    Constant,
}

impl ConstraintPlace {
    /// Why a constraint here cannot fail with an error, or `None` when it can.
    fn without_errors(self) -> Option<&'static str> {
        match self {
            ConstraintPlace::Parameter => None,
            ConstraintPlace::Declaration => {
                Some("this parameter belongs to a declaration with no body to fail")
            }
            ConstraintPlace::Field => Some("a field is part of a value that is always made"),
            ConstraintPlace::Result => Some("a result is given back by the function itself"),
            ConstraintPlace::Identity => Some("an identity is always made"),
            ConstraintPlace::LoopCounter => {
                Some("a loop counter only takes the values its constraints allow")
            }
            ConstraintPlace::Let => Some("a `let` name has nowhere to fail"),
            ConstraintPlace::Constant => {
                Some("a constant's value is known when the program is compiled")
            }
        }
    }
}

impl<'a> Checker<'a> {
    /// Checks the constraints of a `where` clause: `each` only on a list, and
    /// `or Error` only where `place` allows it.
    pub(super) fn check_constraints(
        &mut self,
        scope: &Scope,
        constraints: &[ConstraintUse],
        ty: Option<&TypeExpr>,
        place: ConstraintPlace,
    ) {
        let is_list = ty.is_some_and(|ty| ty.path.text() == "List");

        for constraint in constraints {
            if constraint.each && !is_list {
                self.error("`each` can only be used on a list", constraint.name.span());
            }

            self.check_constraint_use(scope, constraint);
        }

        self.reject_constraint_errors(constraints, place);
    }

    /// Reports each `or Error` on a constraint written where nothing can fail.
    pub(super) fn reject_constraint_errors(
        &mut self,
        constraints: &[ConstraintUse],
        place: ConstraintPlace,
    ) {
        let Some(reason) = place.without_errors() else {
            return;
        };

        for constraint in constraints {
            let Some(error) = &constraint.error else {
                continue;
            };

            let message = format!(
                "only a parameter's constraint can fail with an error: {reason}, so `{}` must hold",
                constraint.text()
            );

            self.error(message, error.span);
        }
    }

    /// A constraint's first parameter is the value it checks, so a use has one
    /// argument fewer than the constraint has parameters.
    pub(super) fn check_constraint_use(&mut self, scope: &Scope, used: &ConstraintUse) {
        let name = used.name.text();

        let expected: Vec<usize> = match self.resolve(scope, &used.name) {
            Some(found) if found.kind == SymbolKind::Constraint => {
                let parameters = self.constraint_parameter_count(&found.context, &found.name);
                vec![parameters.saturating_sub(1)]
            }
            None if BUILTIN_CONSTRAINTS
                .iter()
                .any(|(builtin, _)| *builtin == name) =>
            {
                let (_, counts) = BUILTIN_CONSTRAINTS
                    .iter()
                    .find(|(b, _)| *b == name)
                    .unwrap();

                self.facts.builtins.push(BuiltinName {
                    span: used.name.span(),
                    name: name.clone(),
                    from: None,
                });

                counts.to_vec()
            }
            _ => {
                let kinds = [SymbolKind::Constraint];
                self.expect_kind(scope, &used.name, &kinds, "a constraint");
                return;
            }
        };

        for number in used.arguments.iter().filter_map(whole_literal_past_32_bits) {
            let message = format!("`{number}` doesn't fit in 32 bits, the size of an `Int`");
            self.error(message, used.name.span());
        }

        if used.names.iter().any(Option::is_some) {
            self.check_constraint_names(scope, used);
            return;
        }

        let found = used.arguments.len();

        if !expected.contains(&found) {
            let expected: Vec<String> = expected.iter().map(|count| count.to_string()).collect();
            let expected = crate::naming::counted(expected.join(" or "), "argument");
            let message = format!("`{name}` takes {expected} here, found {found}");
            self.error(message, used.name.span());
        }
    }

    /// Reports `constraint` used on a value of type `ty` that it doesn't
    /// check: a named constraint checks the type of its first parameter, and
    /// `Range` and `Length` check numbers and things with a length. An
    /// identity counts as the `Int` or `String` it is built on. A type not
    /// known, after a mistake or from a type parameter, isn't reported.
    pub(super) fn check_constrained_type(
        &mut self,
        scope: &Scope,
        constraint: &ConstraintUse,
        ty: &Type,
    ) {
        let value = match (constraint.each, ty) {
            (true, Type::List(item)) => item.as_ref().clone(),
            // `each` on something other than a list is reported already.
            (true, _) => return,
            (false, ty) => ty.clone(),
        };

        if mentions_unknown(&value) {
            return;
        }

        // An identity is also the `Int` or `String` it is built on.
        let mut values = vec![value.clone()];
        values.extend(self.identity_base(&value));

        let name = constraint.name.text();

        let found = self.find_path(scope, &constraint.name);
        let is_builtin = found.is_none();

        let checked = match found {
            Some(found) if found.kind == SymbolKind::Constraint => {
                self.constraint_checks(&found, &values)
            }
            Some(_) => return,
            None => match builtin_checks(&name, &values) {
                Some(checked) => checked,
                None => return,
            },
        };

        let Checked::Not(checks) = checked else {
            if is_builtin && name == "Length" {
                self.check_length_limit(scope, constraint, &values);
            }

            return;
        };

        let found = with_article(&value.to_string());
        let message = format!("`{name}` checks {checks} and can't be used on {found}");

        self.error(message, constraint.name.span());
    }

    /// Reports a built-in `Length` whose most, when it's known, is more than
    /// the first of `values` with a length can hold. Each keeps its length
    /// in 16 bits, so none holds more than 65535; a most known only while
    /// the program runs is left alone.
    fn check_length_limit(&mut self, scope: &Scope, constraint: &ConstraintUse, values: &[Type]) {
        let Some((value, counts)) = values
            .iter()
            .find_map(|value| Some((value, counted(value)?)))
        else {
            return;
        };

        let Some(most) = constraint.arguments.last() else {
            return;
        };

        let Some(Known::Number { units, places: 0 }) =
            self.known_value(scope, &Bindings::new(), most)
        else {
            return;
        };

        if units <= i128::from(LENGTH_LIMIT) {
            return;
        }

        let message = format!(
            "`{}` is longer than {} can be: it holds at most {LENGTH_LIMIT} {counts}",
            constraint.text(),
            with_article(&value.to_string()),
        );

        self.error(message, constraint.name.span());
    }

    /// The `Int` or `String` an identity is built on, or `None` when `ty`
    /// isn't an identity.
    fn identity_base(&self, ty: &Type) -> Option<Type> {
        let named = ty.named(&[SymbolKind::Identity])?;
        let scope = self.scope_of(named);

        let identity = (scope.context.identities.iter()).find(|i| i.name.name == named.name)?;

        Some(self.lower_type(&scope, &identity.ty))
    }

    /// Whether the constraint `found` checks one of `values`: whether its
    /// first parameter takes one of them, in any of the types it may have.
    fn constraint_checks(&self, found: &Resolved, values: &[Type]) -> Checked {
        let scope = self.scope_of(found);

        let declared = (scope.context.constraints.iter()).find(|c| c.name.name == found.name);

        // A constraint with no parameter is reported where it is declared.
        let Some(parameter) = declared.and_then(|declared| declared.parameters.first()) else {
            return Checked::Takes;
        };

        let mut checks = Vec::new();

        for written in &parameter.types {
            let ty = self.lower_type(&scope, written);

            let takes =
                mentions_unknown(&ty) || values.iter().any(|value| self.accepts(&ty, value));

            if takes {
                return Checked::Takes;
            }

            checks.push(with_article(&ty.to_string()));
        }

        if checks.is_empty() {
            return Checked::Takes;
        }

        Checked::Not(checks.join(" or "))
    }

    /// How many parameters the constraint `name` in `context` declares, or 0
    /// when there is no such constraint.
    fn constraint_parameter_count(&self, context: &str, name: &str) -> usize {
        let constraints = &self.program.contexts[context].constraints;

        let constraint = constraints
            .iter()
            .find(|constraint| constraint.name.name == name);

        constraint.map_or(0, |constraint| constraint.parameters.len())
    }
}

/// Whether a constraint checks a value's type.
enum Checked {
    /// It checks values of that type, or the type isn't known well enough to say.
    Takes,
    /// It checks something else, described for a message, such as "a `String`".
    Not(String),
}

/// Whether the built-in constraint `name` checks one of `values`, or `None` when
/// there is no such built-in constraint.
fn builtin_checks(name: &str, values: &[Type]) -> Option<Checked> {
    let (takes, checks): (fn(&Type) -> bool, &str) = match name {
        "Range" => (
            |value| matches!(value, Type::Int | Type::Float | Type::Decimal(_)),
            "an `Int`, `Float` or `Decimal`",
        ),
        "Length" => (
            |value| {
                matches!(
                    value,
                    Type::String | Type::Bytes | Type::List(_) | Type::Set(_) | Type::Map(..)
                )
            },
            "a `String`, `Bytes`, `List`, `Set` or `Map`",
        ),
        _ => return None,
    };

    if values.iter().any(takes) {
        return Some(Checked::Takes);
    }

    Some(Checked::Not(checks.to_string()))
}

/// The most a string, `Bytes`, list, map or set holds: each keeps its length
/// in 16 bits.
const LENGTH_LIMIT: u32 = crate::manifest::MAX_LENGTH;

/// What a `Length` on `ty` counts, for a message, or `None` when `ty` has no
/// length.
fn counted(ty: &Type) -> Option<&'static str> {
    match ty {
        Type::String => Some("characters"),
        Type::Bytes => Some("values"),
        Type::List(_) | Type::Set(_) => Some("items"),
        Type::Map(..) => Some("entries"),
        _ => None,
    }
}

/// Whether `ty` isn't known, or holds a type that isn't known, such as
/// the `T` of `List<T>`.
fn mentions_unknown(ty: &Type) -> bool {
    match ty {
        Type::Unknown => true,
        Type::List(item) | Type::Set(item) | Type::Option(item) => mentions_unknown(item),
        Type::Map(key, value) | Type::Result(key, value) => {
            mentions_unknown(key) || mentions_unknown(value)
        }
        _ => false,
    }
}

/// A type written for a message with its article, such as "an `Int`".
fn with_article(written: &str) -> String {
    let vowel = written.starts_with(['A', 'E', 'I', 'O'])
        || (written.starts_with('U') && !written.starts_with("Uni"));

    if vowel {
        return format!("an `{written}`");
    }

    format!("a `{written}`")
}

/// A whole-number literal argument, such as the `4000000000` in
/// `Range(0, 4000000000)`, that doesn't fit in 32 bits. `-2147483648` does.
pub(super) fn whole_literal_past_32_bits(argument: &Expr) -> Option<i128> {
    let number = match &argument.kind {
        ExprKind::Int(number) => i128::from(*number),
        ExprKind::Unary(UnaryOp::Negate, operand) => match operand.kind {
            ExprKind::Int(number) => -i128::from(number),
            _ => return None,
        },
        _ => return None,
    };

    (!super::known::fits(number)).then_some(number)
}
