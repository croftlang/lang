//! Storage keys: what an aggregate kept through `Storage` is saved under,
//! such as `rooms12` for room 12. A key starts with its repository's name,
//! cut short to leave room for the identity's digits, so two repositories
//! can start their keys the same way and overwrite each other's aggregates.

use croft_syntax::ast::{BinaryOp, Expr, ExprKind, Identifier, Path, UnaryOp};

use super::{Checker, Resolved, Scope};
use crate::symbols::SymbolKind;
use crate::types::Type;

/// Keys fit the eight characters of a FAT file name.
pub const KEY_LENGTH: usize = 8;

/// How many digits an identity is taken to have when nothing says.
const USUAL_DIGITS: usize = 5;

impl<'a> Checker<'a> {
    /// The start of each key a repository keeps its aggregates under: its
    /// name in lower case, short enough to leave room for the largest
    /// identity. Saved keys depend on it, so it must never change.
    /// A letter outside ASCII is `?`, one byte, as keys have always been saved.
    pub(super) fn storage_key_prefix(&self, repository: &Resolved) -> String {
        let digits = (self.repository_aggregate(repository))
            .map_or(USUAL_DIGITS, |aggregate| self.identity_digits(&aggregate));

        let room = KEY_LENGTH.saturating_sub(digits).max(1);

        (repository.name.to_lowercase().chars())
            .map(|c| if c.is_ascii() { c } else { '?' })
            .take(room)
            .collect()
    }

    /// How many digits the largest identity has, from the top of its
    /// `Range`, or five when it has none.
    fn identity_digits(&self, aggregate: &Resolved) -> usize {
        let Type::Named(identity) = self.identity_of(aggregate) else {
            return USUAL_DIGITS;
        };

        let context = &self.program.contexts[&identity.context];

        let declared = (context.identities.iter()).find(|i| i.name.name == identity.name);

        let scope = Scope {
            context,
            aggregate: None,
            service: None,
            arguments: &[],
            instance: None,
        };

        let high = declared.and_then(|decl| {
            let range = decl.constraints.iter().find(|c| c.name.text() == "Range")?;
            self.whole_number(&scope, range.arguments.last()?)
        });

        high.map_or(USUAL_DIGITS, |high| high.unsigned_abs().to_string().len())
    }

    /// The value of a whole-number expression made of literals and
    /// constants, looked up from `scope`, or `None` when it isn't one or
    /// goes past the 32 bits of an `Int`.
    pub(super) fn whole_number(&self, scope: &Scope, value: &Expr) -> Option<i64> {
        match &value.kind {
            ExprKind::Int(number) => Some(*number),
            ExprKind::Unary(UnaryOp::Negate, operand) => whole(-self.whole_number(scope, operand)?),
            ExprKind::Unary(UnaryOp::BitNot, operand) => Some(!self.whole_number(scope, operand)?),
            ExprKind::Binary(op, left, right) => {
                let (left, right) = (
                    self.whole_number(scope, left)?,
                    self.whole_number(scope, right)?,
                );

                match op {
                    BinaryOp::Add => whole(left.checked_add(right)?),
                    BinaryOp::Subtract => whole(left.checked_sub(right)?),
                    BinaryOp::Multiply => whole(left.checked_mul(right)?),
                    BinaryOp::Divide => whole(left.checked_div(right)?),
                    BinaryOp::Remainder => left.checked_rem(right),
                    BinaryOp::BitAnd => Some(left & right),
                    BinaryOp::BitOr => Some(left | right),
                    BinaryOp::BitXor => Some(left ^ right),
                    BinaryOp::ShiftLeft => shifted(left, right, i32::wrapping_shl),
                    BinaryOp::ShiftRight => shifted(left, right, i32::wrapping_shr),
                    _ => None,
                }
            }
            ExprKind::Name(name) => {
                let path = Path {
                    segments: vec![Identifier {
                        name: name.clone(),
                        span: value.span,
                    }],
                };

                let found = self
                    .find_path(scope, &path)
                    .filter(|f| f.kind == SymbolKind::Const)?;

                let owner = &self.program.contexts[&found.context];
                let constant = owner.consts.iter().find(|c| c.name.name == found.name)?;

                let scope = Scope {
                    context: owner,
                    aggregate: None,
                    service: None,
                    arguments: &[],
                    instance: None,
                };

                self.whole_number(&scope, &constant.value)
            }
            _ => None,
        }
    }
}

/// Whether a key that starts `first` can be the same as one that starts
/// `second`: when one start is the other followed only by characters a
/// number can fill in, such as `ord` and `ord1`.
pub(super) fn keys_can_meet(first: &str, second: &str) -> bool {
    let (shorter, longer) = if first.len() <= second.len() {
        (first, second)
    } else {
        (second, first)
    };

    let Some(rest) = longer.strip_prefix(shorter) else {
        return false;
    };

    rest.chars().all(|c| c.is_ascii_digit() || c == '-')
}

/// `number` when it fits the 32 bits of an `Int`. Arithmetic that goes past
/// them is an error `croft check` reports, so it has no value here.
fn whole(number: i64) -> Option<i64> {
    i32::try_from(number).ok().map(i64::from)
}

/// `value` shifted by `amount` as the 32 bits of an `Int` are, through
/// `shift`; `None` for an amount outside 0 to 31.
fn shifted(value: i64, amount: i64, shift: fn(i32, u32) -> i32) -> Option<i64> {
    let amount = u32::try_from(amount).ok().filter(|amount| *amount < 32)?;

    Some(i64::from(shift(i32::try_from(value).ok()?, amount)))
}
