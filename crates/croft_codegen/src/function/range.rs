//! Which whole numbers an expression can be. Code generation works out a
//! range for each `Int` it can: from literals and constants, the `Range` of a
//! field, parameter or loop counter, the `Range` on the result of a function
//! or port operation it calls, the length of a string or list, and the
//! arithmetic that joins them. A `let` with no type that nothing `set`s has
//! the range of its value. A number with no range is a full `croft_int`.
//!
//! Arithmetic whose operands and result all fit a C `int`, which has at
//! least 16 bits, is written in `int`, which an 8-bit machine works out far
//! faster than a `long`. Arithmetic on narrow numbers whose result may not
//! fit is widened to `croft_int`, of exactly 32 bits, first. A range is only
//! ever one 32 bits can hold: arithmetic that may go past them is worked out
//! by a runtime function that checks it doesn't, so its result has no range.
//!
//! A `Range` on a parameter or a field always holds, since every value is
//! checked against it on the way in.

use croft_analysis::builtin_members::zero_argument_method;
use croft_analysis::types::Resolved;
use croft_analysis::{whole_binary, whole_unary, Meaning, Type};
use croft_syntax::ast::{Argument, BinaryOp, ConstraintUse, Expr, ExprKind, FunctionDecl, UnaryOp};

use super::block::is_plain_read;
use super::{Returns, Writer};
use crate::types::bounds::is_string;
use crate::types::constant::evaluate;
use crate::types::width::declared_range;

/// The lowest value a C `int` holds on every machine: `INT_MIN` with 16
/// bits, leaving out -32768, which one's complement machines cannot hold.
const INT_LOW: i64 = -32767;
/// The highest value a C `int` holds on every machine: `INT_MAX` with 16 bits.
const INT_HIGH: i64 = 32767;

/// The lowest whole number: an `Int` has exactly 32 bits.
pub const WHOLE_LOW: i64 = i32::MIN as i64;
/// The highest whole number.
pub const WHOLE_HIGH: i64 = i32::MAX as i64;

/// A whole number as a C literal: an `int` when it fits one, else a `long`.
/// The lowest is written as one more, less one, since `2147483648L` alone
/// is past a 32-bit `long`.
pub fn c_number(number: i64) -> String {
    if (INT_LOW..=INT_HIGH).contains(&number) {
        number.to_string()
    } else if number < -WHOLE_HIGH {
        format!("({}L - 1)", number + 1)
    } else {
        format!("{number}L")
    }
}

/// `c` cast to `croft_int`, in brackets unless it is a name, a call, a
/// place or already in brackets, so the cast takes the whole of it.
fn as_long(c: &str) -> String {
    if is_atom(c) {
        format!("(croft_int) {c}")
    } else {
        format!("(croft_int) ({c})")
    }
}

/// `c` put in `c_type`, a C integer type from `width_for` or `ranged_width`,
/// cast to it when it's narrower than `croft_int` and `c` is worked out
/// from other values. zsdcc warns of an overflow when a `long` constant
/// worked out from others, such as `(WIDTH - 8)`, goes in a narrower type
/// with no cast, even one it fits. A number or a name alone needs none.
pub(crate) fn narrowed(c: &str, c_type: &str) -> String {
    if c_type == "croft_int" || is_number(c) || is_plain_read(c) {
        return c.to_string();
    }

    match is_atom(c) {
        true => format!("({c_type}) {c}"),
        false => format!("({c_type}) ({c})"),
    }
}

/// Whether `c` is a whole number written out, such as `12`, `-5`, `(-5)`
/// or `40000L`.
fn is_number(c: &str) -> bool {
    let inner = match c.strip_prefix('(').and_then(|c| c.strip_suffix(')')) {
        Some(inner) => inner,
        None => c,
    };

    let digits = inner.strip_prefix('-').unwrap_or(inner);
    let digits = digits.strip_suffix('L').unwrap_or(digits);

    !digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_digit())
}

/// Whether `c` needs no brackets to be cast whole: a name, a place or one
/// bracketed group.
pub(super) fn is_atom(c: &str) -> bool {
    if c.chars()
        .all(|ch| ch.is_ascii_alphanumeric() || "_.[]".contains(ch))
    {
        return true;
    }

    // One bracketed group, such as `(a + b)`.
    let mut depth = 0;

    for (at, ch) in c.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }

        if depth == 0 && at + 1 < c.len() {
            return false;
        }
    }

    c.starts_with('(')
}

/// The lowest and highest values a whole number can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub low: i64,
    pub high: i64,
}

impl Span {
    /// The values from `low` to `high`.
    pub fn new(low: i64, high: i64) -> Span {
        Span { low, high }
    }

    /// Whether every value fits a C `int` on every machine.
    pub fn fits_int(self) -> bool {
        self.low >= INT_LOW && self.high <= INT_HIGH
    }

    /// Whether every value fits the 32 bits of a whole number, so the
    /// arithmetic that gives them never goes past those bits.
    pub fn fits_whole(self) -> bool {
        self.low >= WHOLE_LOW && self.high <= WHOLE_HIGH
    }

    /// Whether no value is below zero.
    pub fn is_natural(self) -> bool {
        self.low >= 0
    }

    /// The values both `self` and `other` hold, or `None` when there are none.
    pub fn within(self, other: Span) -> Option<Span> {
        let span = Span::new(self.low.max(other.low), self.high.min(other.high));

        (span.low <= span.high).then_some(span)
    }

    /// Whether every value of `self` is one of `other`'s.
    pub fn is_inside(self, other: Span) -> bool {
        self.low >= other.low && self.high <= other.high
    }

    /// The values from the lowest of either to the highest of either.
    pub fn union(self, other: Span) -> Span {
        Span::new(self.low.min(other.low), self.high.max(other.high))
    }

    /// The largest distance from zero of any value.
    fn magnitude(self) -> i64 {
        self.low.unsigned_abs().max(self.high.unsigned_abs()) as i64
    }

    /// The range of `a op b` for every `a` in `self` and `b` in `other`, from
    /// the four corners, or `None` when one overflows.
    fn corners(self, other: Span, op: fn(i64, i64) -> Option<i64>) -> Option<Span> {
        let values = [
            op(self.low, other.low)?,
            op(self.low, other.high)?,
            op(self.high, other.low)?,
            op(self.high, other.high)?,
        ];

        Some(Span::new(
            *values.iter().min().expect("four values"),
            *values.iter().max().expect("four values"),
        ))
    }
}

/// What's known of a whole-number expression's values: their range, and
/// the one value it has when it's worked out as the program is compiled.
#[derive(Debug, Clone, Copy)]
pub(super) struct Known {
    span: Span,
    constant: Option<i64>,
}

/// The range of `left op right`, for an operator giving a number.
pub fn combine(op: BinaryOp, left: Span, right: Span) -> Option<Span> {
    use BinaryOp::*;

    match op {
        Add => left.corners(right, i64::checked_add),
        Subtract => left.corners(right, i64::checked_sub),
        Multiply => left.corners(right, i64::checked_mul),
        // C rounds a quotient toward zero, so it is never further from zero
        // than the number divided.
        Divide => {
            let most = left.magnitude();

            if left.is_natural() && right.is_natural() {
                Some(Span::new(0, left.high))
            } else {
                Some(Span::new(-most, most))
            }
        }
        // A remainder is nearer zero than the divisor, and has the sign of
        // the number divided.
        Remainder => {
            let most = (right.magnitude() - 1).max(0).min(left.magnitude());

            if left.is_natural() {
                Some(Span::new(0, most))
            } else {
                Some(Span::new(-most, most))
            }
        }
        BitAnd if left.is_natural() || right.is_natural() => {
            let high = match (left.is_natural(), right.is_natural()) {
                (true, true) => left.high.min(right.high),
                (true, false) => left.high,
                _ => right.high,
            };

            Some(Span::new(0, high))
        }
        BitOr | BitXor if left.is_natural() && right.is_natural() => {
            let bits = 64 - left.high.max(right.high).leading_zeros();
            Some(Span::new(0, (1i64 << bits) - 1))
        }
        _ => None,
    }
}

impl<'g, 'a> Writer<'g, 'a> {
    /// The values a whole-number expression can be, when they are known.
    pub fn range_of(&self, value: &Expr) -> Option<Span> {
        Some(self.known(value)?.span)
    }

    /// What's known of `value`, worked out once for each expression until
    /// names or ranges change, so a sum of a thousand terms is read once
    /// rather than again for every `+` in it.
    fn known(&self, value: &Expr) -> Option<Known> {
        if let Some(known) = self.known_ranges.borrow().get(&value.id) {
            return *known;
        }

        let known = self.work_out_known(value);
        self.known_ranges.borrow_mut().insert(value.id, known);

        known
    }

    /// The one value `value` has, when it's made of literals and constants.
    pub(super) fn constant(&self, value: &Expr) -> Option<i64> {
        self.known(value)?.constant
    }

    /// What's known of `value`, from what's known of the expressions in it.
    /// Its value is worked out as `croft check` works it out, one operator
    /// at a time.
    fn work_out_known(&self, value: &Expr) -> Option<Known> {
        // Whole numbers worked out as a `Decimal`, such as `10 / 4` where
        // one is expected, have no whole-number range.
        if matches!(self.type_of(value, None), Type::Decimal(_)) {
            return None;
        }

        let constant = match &value.kind {
            ExprKind::Int(number) => Some(*number),
            ExprKind::Name(_) => evaluate(self.gen.program, &self.gen.model, &self.context, value),
            ExprKind::Unary(op, operand) => {
                (self.constant(operand)).and_then(|operand| whole_unary(*op, operand))
            }
            ExprKind::Binary(op, left, right) => (self.constant(left))
                .zip(self.constant(right))
                .and_then(|(left, right)| whole_binary(*op, left, right)),
            _ => None,
        };

        if let Some(constant) = constant {
            return Some(Known {
                span: Span::new(constant, constant),
                constant: Some(constant),
            });
        }

        if self.type_of(value, None) != Type::Int {
            return None;
        }

        let span = match &value.kind {
            ExprKind::Name(name) => {
                let (c, _) = self.lookup(name)?;
                self.ranges.get(&c).copied()
            }
            ExprKind::Field(inner, field) => {
                if self.gen.facts.meaning(value.id) != Some(&Meaning::Property) {
                    return None;
                }

                let Type::Named(owner) = self.type_of(inner, None) else {
                    return None;
                };

                self.gen.field_range(&owner, &field.name)
            }
            ExprKind::Call(callee, arguments) => {
                if let Some(Meaning::Builtin(name)) = self.gen.facts.meaning(value.id) {
                    return self.builtin_range(name, arguments).map(|span| Known {
                        span,
                        constant: None,
                    });
                }

                // A function's result keeps to its `Range`, or to the
                // numbers its body can give back when it has none.
                if let Some(Meaning::Declared(found)) = self.gen.facts.meaning(value.id) {
                    let range = (self.gen.result_range(found))
                        .or_else(|| self.gen.inferred_result_range(found));

                    return range.map(|span| Known {
                        span,
                        constant: None,
                    });
                }

                if self.gen.facts.meaning(value.id) != Some(&Meaning::Method) {
                    return None;
                }

                let ExprKind::Field(inner, method) = &callee.kind else {
                    return None;
                };

                let ty = self.type_of(inner, None);

                // A port operation's result keeps to the port's `Range`.
                if let Type::Port(port) = &ty {
                    return (self.gen.operation_result_range(port, &method.name)).map(|span| {
                        Known {
                            span,
                            constant: None,
                        }
                    });
                }

                if !arguments.is_empty() {
                    return None;
                }

                if method.name != "length" || zero_argument_method(&ty, "length").is_none() {
                    return None;
                }

                Some(Span::new(0, self.most_held(&self.held_as(inner, ty))?))
            }
            ExprKind::Unary(UnaryOp::Negate, operand) => {
                let inner = self.range_of(operand)?;
                Some(Span::new(-inner.high, -inner.low)).filter(|span| span.fits_whole())
            }
            ExprKind::Unary(UnaryOp::BitNot, operand) => {
                let inner = self.range_of(operand)?;
                Some(Span::new(-inner.high - 1, -inner.low - 1))
            }
            ExprKind::Binary(op, left, right) => {
                combine(*op, self.range_of(left)?, self.range_of(right)?)
                    .filter(|span| span.fits_whole())
            }
            _ => None,
        };

        span.map(|span| Known {
            span,
            constant: None,
        })
    }

    /// The values `max`, `min`, `abs` or `clamp` gives back, from the
    /// ranges of the numbers it's given. `clamp`'s result is from its low to
    /// its high even when the number has no range, since a low above the
    /// high stops the program first.
    fn builtin_range(&self, name: &str, arguments: &[Argument]) -> Option<Span> {
        let range = |index: usize| {
            let argument = arguments.get(index)?;
            self.range_of(&argument.value)
        };

        match name {
            "max" => {
                let (left, right) = (range(0)?, range(1)?);
                Some(Span::new(
                    left.low.max(right.low),
                    left.high.max(right.high),
                ))
            }
            "min" => {
                let (left, right) = (range(0)?, range(1)?);
                Some(Span::new(
                    left.low.min(right.low),
                    left.high.min(right.high),
                ))
            }
            "abs" => {
                let number = range(0).filter(|number| number.low > WHOLE_LOW)?;

                if number.low >= 0 {
                    return Some(number);
                }

                if number.high <= 0 {
                    return Some(Span::new(-number.high, -number.low));
                }

                Some(Span::new(0, number.magnitude()))
            }
            "clamp" => {
                let (low, high) = (range(1)?, range(2)?);

                let Some(number) = range(0) else {
                    return Some(Span::new(low.low, high.high));
                };

                Some(Span::new(
                    number.low.min(high.low).max(low.low),
                    number.high.min(high.high).max(low.high),
                ))
            }
            _ => None,
        }
    }

    /// Forgets what's known of every expression, when a name or the range
    /// of a C variable changes what it would be.
    pub(super) fn forget_ranges(&self) {
        self.known_ranges.borrow_mut().clear();
    }

    /// The type `value`, which the checker gave `ty`, is kept in, as far as
    /// it's known before its C is written: a name's own bounded type, such as
    /// a constraint's parameter that reads a longer string, and otherwise,
    /// for a string or `Bytes`, the longest one the program has. A literal is
    /// as long as it is, which may be longer still.
    fn held_as(&self, value: &Expr, ty: Type) -> Type {
        if let ExprKind::Name(name) = &value.kind {
            if let Some((_, bounded)) = self.lookup(name) {
                return bounded;
            }
        }

        if let ExprKind::String(text) = &value.kind {
            return self.gen.exact_text_type(text.len() as i64);
        }

        match ty {
            Type::String => Type::Text(self.gen.longest_text() as u32),
            Type::Bytes => Type::SizedBytes(self.gen.longest_bytes() as u32),
            other => other,
        }
    }

    /// The most items or characters a value of `ty` holds.
    pub(super) fn most_held(&self, ty: &Type) -> Option<i64> {
        let sizes = &self.gen.sizes;

        match ty {
            ty if is_string(ty) => Some(self.gen.bound(ty)),
            Type::Bytes | Type::SizedBytes(_) => Some(self.gen.bound(ty)),
            Type::List(_) | Type::SizedList(..) => Some(self.gen.capacity(ty)),
            Type::Map(..) => Some(sizes.map_capacity(ty)),
            Type::Set(_) => Some(sizes.set_capacity(ty)),
            _ => None,
        }
    }

    /// A counter for the items of a list, a map or a string, which has no
    /// more than a `croft_length` can count.
    pub fn index_variable(&mut self) -> String {
        self.raw_variable("index", "croft_length")
    }

    /// The type that says how long `text`, a view of a string kept as
    /// `held`, can be. A parameter's view is as long as its `Length` lets
    /// it be. A string with no size of its own can be any string the
    /// program has, so it's as long as the longest of them.
    pub(super) fn text_held(&self, text: &str, held: Type) -> Type {
        if let Some(most) = self.string_lengths.get(text) {
            return Type::Text(*most as u32);
        }

        match held {
            Type::String => {
                let longest = self.gen.longest_text().max(self.gen.bound(&Type::String));
                Type::Text(longest as u32)
            }
            held => held,
        }
    }

    /// The length of a string, list, map or `Bytes` as a number. It is read
    /// as an `int` when every length it can be fits one.
    pub fn length_of(&self, c: &str, ty: &Type) -> String {
        match self.most_held(ty) {
            Some(most) if most <= INT_HIGH => format!("((int) {c}.length)"),
            _ => format!("((croft_int) {c}.length)"),
        }
    }

    /// `c`, the left of `left op right`, as a `croft_int` when the
    /// operation must be widened to one. A number with no known range is a
    /// `croft_int` already, so the work is done in 32 bits anyway. Otherwise
    /// both sides are narrow and C works in `int`, which is too small unless
    /// both sides fit one, and the result does too. A side that's a
    /// `croft_int` already isn't cast again.
    pub fn widened_operation(&self, op: BinaryOp, left: &Expr, right: &Expr, c: String) -> String {
        let (Some(left_range), Some(right_range)) = (self.range_of(left), self.range_of(right))
        else {
            return c;
        };

        let compares = matches!(
            op,
            BinaryOp::Equal
                | BinaryOp::NotEqual
                | BinaryOp::Less
                | BinaryOp::LessEqual
                | BinaryOp::Greater
                | BinaryOp::GreaterEqual
        );

        let fits = left_range.fits_int()
            && right_range.fits_int()
            && (compares || combine(op, left_range, right_range).is_some_and(Span::fits_int));

        if fits || self.is_long(left, &c) {
            c
        } else {
            as_long(&c)
        }
    }

    /// `c`, the operand of `-` or `~` in `whole`, as a `croft_int` when the
    /// operand is narrow and the result may not fit an `int`.
    pub fn widened(&self, c: String, whole: &Expr, operand: &Expr) -> String {
        match (self.range_of(operand), self.range_of(whole)) {
            (None, _) => c,
            (Some(_), Some(result)) if result.fits_int() => c,
            _ if self.is_long(operand, &c) => c,
            _ => as_long(&c),
        }
    }

    /// Whether `c`, the C for the whole number `value`, is a `croft_int`
    /// already, so casting it to one changes nothing: a variable declared
    /// as one, or arithmetic whose answer may not fit an `int`, which is
    /// always worked out in a `croft_int`. zsdcc works out a cast around a
    /// difference less a number, such as `(croft_int) (a - 2147483647L) -
    /// 1` with `a` narrow, as one sum, and it gets the lowest `Int` wrong
    /// there (croftlang/lang#359), so the cast is left out.
    pub(super) fn is_long(&self, value: &Expr, c: &str) -> bool {
        if self
            .c_types
            .get(c)
            .is_some_and(|c_type| c_type == "croft_int")
        {
            return true;
        }

        let arithmetic = match &value.kind {
            ExprKind::Binary(op, ..) => matches!(
                op,
                BinaryOp::Add
                    | BinaryOp::Subtract
                    | BinaryOp::Multiply
                    | BinaryOp::Divide
                    | BinaryOp::Remainder
            ),
            ExprKind::Unary(op, _) => matches!(op, UnaryOp::Negate | UnaryOp::BitNot),
            _ => false,
        };

        arithmetic && self.range_of(value).is_some_and(|range| !range.fits_int())
    }

    /// The values a whole-number `let` with `constraints` may hold, from
    /// its `Range` when both ends are constants. They hold only once its
    /// check has run.
    pub fn declared_let_range(&self, constraints: &[ConstraintUse]) -> Option<Span> {
        let (low, high) = declared_range(
            self.gen.program,
            &self.gen.model,
            &self.context,
            constraints,
        )?;

        Span::new(low, high).within(Span::new(WHOLE_LOW, WHOLE_HIGH))
    }

    /// Notes the range of `value`, a whole number the function gives back,
    /// for the range of everything it can give back (`given_back`). One
    /// kept in a `let` the body changes isn't followed, so its range isn't
    /// known.
    pub fn see_given_back(&mut self, value: &Expr) {
        if !matches!(self.returns, Returns::Value(Type::Int)) {
            return;
        }

        let range = match self.result_let.is_some() {
            true => None,
            false => self.range_of(value),
        };

        self.given_back = Some(match self.given_back {
            None => range,
            Some(earlier) => earlier.zip(range).map(|(earlier, range)| {
                Span::new(earlier.low.min(range.low), earlier.high.max(range.high))
            }),
        });
    }

    /// Records that the C variable or parameter `c` holds a whole number
    /// whose own `Range`, `written`, has constant ends, for natives given it.
    pub fn note_written_range(&mut self, c: &str, written: Option<Span>) {
        match written {
            Some(written) => self.written_ranges.insert(c.to_string(), written),
            None => self.written_ranges.remove(c),
        };
    }

    /// Records the values a C variable or parameter can hold.
    pub fn note_range(&mut self, c: &str, range: Span) {
        self.forget_ranges();
        self.ranges.insert(c.to_string(), range);
    }
}

impl<'a> crate::Generator<'a> {
    /// The declaration of `function` when a call to it gives back only
    /// what its result's constraints allow, by the rule `croft check` uses
    /// (`Model::checked_result`). A function running as a task gives back
    /// its result in steps, so it's left out here too.
    pub fn checked_result(&self, function: &Resolved) -> Option<&'a FunctionDecl> {
        let task = self.facts.spawned.contains(function) || self.facts.stepped.contains(function);

        if task {
            return None;
        }

        self.model.checked_result(function)
    }

    /// The values a call to `function` can give back, from its result's
    /// `Range`, when its result is checked (`checked_result`), so the caller
    /// only ever sees values inside it.
    pub fn result_range(&self, function: &Resolved) -> Option<Span> {
        let decl = self.checked_result(function)?;

        let (low, high) = declared_range(
            self.program,
            &self.model,
            &function.context,
            &decl.return_constraints,
        )?;

        Span::new(low, high).within(Span::new(WHOLE_LOW, WHOLE_HIGH))
    }

    /// The values a call to `operation` of `port` can give back, from the
    /// `Range` on the port operation's result. The adapter the target binds
    /// to the port checks its result against it before giving it back, so
    /// the caller only ever sees values inside it. Which operations keep to
    /// it is `croft check`'s rule (`Model::operation_result_constraints`).
    pub fn operation_result_range(&self, port: &Resolved, operation: &str) -> Option<Span> {
        if !self.bindings.contains_key(port) {
            return None;
        }

        let constraints = self.model.operation_result_constraints(port, operation)?;
        let (low, high) = declared_range(self.program, &self.model, &port.context, constraints)?;

        Span::new(low, high).within(Span::new(WHOLE_LOW, WHOLE_HIGH))
    }

    /// The values a whole-number field can hold, from its `Range`.
    pub fn field_range(&self, owner: &Resolved, field: &str) -> Option<Span> {
        let fields = self.model.fields(owner);
        let (_, ty, declared) = fields.into_iter().find(|(name, _, _)| name == field)?;

        if ty != Type::Int {
            return None;
        }

        let (low, high) = declared_range(
            self.program,
            &self.model,
            &owner.context,
            &declared.constraints,
        )?;

        Some(Span::new(low, high))
    }

    /// The `Range` a module's `let mut`, `found`, is declared with, when it's
    /// a whole number that has one.
    pub fn module_let_range(&self, found: &Resolved) -> Option<Span> {
        let context = self.program.contexts.get(&found.context)?;
        let decl = (context.consts.iter()).find(|c| c.mutable && c.name.name == found.name)?;

        if self.model.lower_type(&found.context, None, &decl.ty) != Type::Int {
            return None;
        }

        let (low, high) =
            declared_range(self.program, &self.model, &found.context, &decl.constraints)?;

        Some(Span::new(low, high))
    }
}
