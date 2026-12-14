//! Expressions whose work can be left out without anyone seeing.
//!
//! A function can't call ports, but an operation or a lambda written in a
//! service can, `debug` can go around any expression, and a runtime check
//! can stop the program. So a value is only left out, such as the items
//! after the one `find` gives back, when it's one of a few shapes that
//! can't do any of those.

use croft_analysis::builtin_members::zero_argument_method;
use croft_analysis::symbols::SymbolKind;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Argument, BinaryOp, Expr, ExprKind, FieldValue, UnaryOp};

use super::Writer;

/// How deep `can_skip` follows calls to functions, so one that calls
/// itself is given up on.
const MOST_CALLS: usize = 8;

impl<'g, 'a> Writer<'g, 'a> {
    /// Whether working out `value` can be skipped with nothing a user could
    /// see changing: it calls no port, writes nothing with `debug` and can't
    /// stop the program at a check. Only literals, names, fields, comparing
    /// values with no conversion, `!`, `&&`, `||`, the built-in methods of
    /// lists and options that only read, a record of numbers with nothing
    /// to check, and a call to a function with no checks of its own whose
    /// body is one of these count. Anything else, such as arithmetic, which
    /// can overflow, is taken to have an effect.
    pub(super) fn can_skip(&self, value: &Expr) -> bool {
        self.skips(value, 0)
    }

    /// `can_skip`, inside `calls` calls to functions.
    fn skips(&self, value: &Expr, calls: usize) -> bool {
        let meaning = self.gen.facts.meaning(value.id);

        match &value.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::String(_) | ExprKind::Bool(_) => true,
            ExprKind::Name(_) => matches!(
                meaning,
                Some(
                    Meaning::Local
                        | Meaning::OwnField
                        | Meaning::Const(_)
                        | Meaning::Variant(..)
                        | Meaning::Unit
                        | Meaning::NoneValue
                )
            ),
            ExprKind::Field(inner, _) => match meaning {
                Some(Meaning::Const(_) | Meaning::Variant(..)) => true,
                Some(Meaning::Property) => self.skips(inner, calls),
                _ => false,
            },
            ExprKind::Unary(UnaryOp::Not, inner) => self.skips(inner, calls),
            ExprKind::Unary(UnaryOp::Negate, _) => is_number(value),
            ExprKind::Binary(op, left, right) => {
                self.compares_quietly(*op, left, right)
                    && self.skips(left, calls)
                    && self.skips(right, calls)
            }
            ExprKind::Record(_, fields) => self.makes_quietly(value, fields),
            ExprKind::Call(callee, arguments) => match meaning {
                Some(Meaning::Method) => self.reads_only(callee, arguments, calls),
                Some(Meaning::Declared(_)) => self.calls_quietly(value, arguments, calls),
                _ => false,
            },
            _ => false,
        }
    }

    /// Whether `left op right` is `&&`, `||` or a comparison with no
    /// conversion that could check: `==` or `!=` on two values of the same
    /// type, or an order on two whole numbers or two `Float`s.
    fn compares_quietly(&self, op: BinaryOp, left: &Expr, right: &Expr) -> bool {
        use BinaryOp::*;

        if matches!(op, And | Or) {
            return true;
        }

        let types = (
            self.gen.facts.type_of(left.id),
            self.gen.facts.type_of(right.id),
        );

        match op {
            Equal | NotEqual => types.0 == types.1 && !matches!(types.0, Type::Unknown),
            Less | LessEqual | Greater | GreaterEqual => {
                matches!(types, (Type::Int, Type::Int) | (Type::Float, Type::Float))
            }
            _ => false,
        }
    }

    /// Whether `callee(arguments)`, a method call, is a built-in method that
    /// only reads its value, given arguments and lambdas that can be skipped
    /// too: the methods without arguments, such as `length` and `last`, a
    /// list's `get`, `find`, `any` and `all`, and an option's `map` and
    /// `unwrap_or`.
    fn reads_only(&self, callee: &Expr, arguments: &[Argument], calls: usize) -> bool {
        let ExprKind::Field(receiver, method) = &callee.kind else {
            return false;
        };

        let receiver_type = self.gen.facts.type_of(receiver.id);
        let name = method.name.as_str();

        let reads = match receiver_type {
            _ if arguments.is_empty() => zero_argument_method(receiver_type, name).is_some(),
            Type::List(_) | Type::SizedList(..) => matches!(name, "get" | "find" | "any" | "all"),
            Type::Option(_) => matches!(name, "map" | "unwrap_or"),
            _ => false,
        };

        let skipped = |argument: &Argument| match &argument.value.kind {
            ExprKind::Lambda(_, body) => self.skips(body, calls),
            _ => self.skips(&argument.value, calls),
        };

        reads && self.skips(receiver, calls) && arguments.iter().all(skipped)
    }

    /// Whether `record`, a record literal of `fields`, is made with no
    /// check: its type has no constraint or invariant to test, and each
    /// field it's given is a number, a `Bool` or such a record.
    fn makes_quietly(&self, record: &Expr, fields: &[FieldValue]) -> bool {
        let Type::Named(named) = self.gen.facts.type_of(record.id) else {
            return false;
        };

        if self.gen.has_field_checks(named) {
            return false;
        }

        fields.iter().all(|field| match &field.value {
            Some(value) => match &value.kind {
                ExprKind::Record(_, inner) => self.makes_quietly(value, inner),
                ExprKind::Bool(_) => true,
                _ => is_number(value),
            },
            None => false,
        })
    }

    /// Whether `call`, a call to a function declared in Croft, can be
    /// skipped: a function or translation with no type parameters and no
    /// constraint on its parameters or result, given arguments that can be
    /// skipped, whose body can be skipped too.
    fn calls_quietly(&self, call: &Expr, arguments: &[Argument], calls: usize) -> bool {
        let Some(Meaning::Declared(found)) = self.gen.facts.meaning(call.id) else {
            return false;
        };

        let is_function = matches!(found.kind, SymbolKind::Function | SymbolKind::Translation);

        let Some(decl) = self.gen.function_decl(found).filter(|_| is_function) else {
            return false;
        };

        let parameters = decl.parameters.as_deref().unwrap_or(&[]);

        let unchecked = decl.type_parameters.is_empty()
            && decl.preconditions.is_empty()
            && decl.return_constraints.is_empty()
            && parameters.iter().all(|p| p.constraints.is_empty());

        let given = (arguments.iter()).all(|argument| self.skips(&argument.value, calls));

        calls < MOST_CALLS
            && unchecked
            && given
            && (decl.body.as_ref()).is_some_and(|body| self.skips(body, calls + 1))
    }
}

/// Whether `value` is a number written out, or one with `-` before it.
fn is_number(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Int(_) | ExprKind::Float(_) => true,
        ExprKind::Unary(UnaryOp::Negate, inner) => {
            matches!(inner.kind, ExprKind::Int(_) | ExprKind::Float(_))
        }
        _ => false,
    }
}
