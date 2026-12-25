//! Operators: arithmetic, bits, comparison, `&&`, `||` and equality.

use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{BinaryOp, Expr, ExprKind};

use super::range::{combine, is_atom, Span, WHOLE_LOW};
use super::Writer;
use crate::types::bounds::{is_bytes, is_string, list_item};
use crate::types::constant::evaluate;

/// Every shift amount is below this: the bits in an `Int`.
const MAX_SHIFT: i64 = croft_analysis::MAX_SHIFT;

/// Whether `left op right`, for `+`, `-`, `*`, `/` and `%` on whole numbers
/// with these ranges, always has an answer in 32 bits, so it can be written
/// as plain C. Dividing is plain only when neither side is below zero, since
/// C89 leaves how a quotient below zero rounds up to the compiler.
pub(super) fn always_answers(op: BinaryOp, ranges: (Option<Span>, Option<Span>)) -> bool {
    let (Some(left), Some(right)) = ranges else {
        return false;
    };

    match op {
        BinaryOp::Divide | BinaryOp::Remainder => left.is_natural() && right.low >= 1,
        _ => combine(op, left, right).is_some_and(Span::fits_whole),
    }
}

/// `left op right` on whole numbers through the runtime function that
/// checks it goes past 32 bits or divides by zero: `croft_int_add(a, b)`.
pub(super) fn whole_arithmetic(op: BinaryOp, left: &str, right: &str) -> String {
    let name = match op {
        BinaryOp::Add => "add",
        BinaryOp::Subtract => "subtract",
        BinaryOp::Multiply => "multiply",
        BinaryOp::Divide => "divide",
        _ => "remainder",
    };

    format!("croft_int_{name}({left}, {right})")
}

/// Whether `c` is a C name or a place in one, such as `hero.level` or
/// `items[2]`, which can be read twice without working anything out again.
fn is_place(c: &str) -> bool {
    c.chars()
        .all(|ch| ch.is_ascii_alphanumeric() || "_.[]".contains(ch))
}

impl<'g, 'a> Writer<'g, 'a> {
    /// `left op right`, giving a value of `ty`.
    pub(super) fn binary(&mut self, op: BinaryOp, left: &Expr, right: &Expr, ty: &Type) -> String {
        use BinaryOp::*;

        if matches!(op, And | Or) {
            return self.logic(op == And, left, right);
        }

        if matches!(op, ShiftLeft | ShiftRight) {
            return self.shift(op == ShiftLeft, left, right);
        }

        if let Type::Decimal(places) = ty {
            return self.decimal_arithmetic(op, left, right, *places);
        }

        let left_type = self.type_of(left, None);

        // An enum compared with one that includes it is compared as that one.
        let left_type = match op {
            Equal | NotEqual => self.compared_enum(left_type, right),
            _ => left_type,
        };

        if is_string(&left_type) && matches!(op, Equal | NotEqual | Add) {
            return self.string_operator(op, left, right);
        }

        if is_bytes(&left_type) && op == Add {
            let (left, right, joined) = self.bytes_parts(left, right);
            let temp = self.temp(&joined);
            self.line(format!(
                "croft_bytes_join({left}, {right}, CROFT_BYTES_OUT({temp}));"
            ));
            return temp;
        }

        if is_bytes(&left_type) && matches!(op, Equal | NotEqual) {
            let (left, _) = self.bytes_place(left);
            let (right, _) = self.bytes_place(right);
            let equal = format!(
                "croft_bytes_equal({}, {})",
                self.bytes_view_of(&left),
                self.bytes_view_of(&right)
            );

            return match op {
                Equal => equal,
                _ => format!("(!{equal})"),
            };
        }

        if matches!(left_type, Type::List(_)) && op == Add {
            return self.join_lists(left, right, ty);
        }

        if matches!(left_type, Type::List(_)) && matches!(op, Equal | NotEqual) {
            let equal = self.equal_lists(left, right);

            return match op {
                Equal => equal,
                _ => format!("(!{equal})"),
            };
        }

        // An option, map, set or result is compared in a type with room for
        // both sides as each is kept, so neither is cut short to match the
        // other: one side may keep a header's value in 256 characters.
        if matches!(op, Equal | NotEqual)
            && matches!(
                left_type,
                Type::Option(_) | Type::Map(..) | Type::Set(_) | Type::Result(..)
            )
        {
            let (left_c, left_kept) = self.eval(left, Some(&left_type));
            let (right_c, right_kept) = self.eval(right, Some(&left_type));
            let both = self.gen.wider(&left_kept, &right_kept);
            let left_c = self.convert(left_c, &left_kept, &both);
            let right_c = self.convert(right_c, &right_kept, &both);
            let equal = self.equal(&left_c, &right_c, &both);

            return match op {
                Equal => equal,
                _ => format!("(!{equal})"),
            };
        }

        let left_c = self.value(left, &left_type);
        let right_c = self.value(right, &left_type);

        if left_type == Type::Int && matches!(op, Add | Subtract | Multiply | Divide | Remainder) {
            let ranges = (self.range_of(left), self.range_of(right));

            if !always_answers(op, ranges) {
                let sides = (left, right);

                if let Some(divided) = self.signed_division(op, sides, (&left_c, &right_c)) {
                    return divided;
                }

                return whole_arithmetic(op, &left_c, &right_c);
            }
        }

        let widened = self.widened_operation(op, left, right, left_c.clone());

        let (left, right) = match widened == left_c && left_type == Type::Int {
            true => self.int_operands(op, (left, right), (left_c, right_c)),
            false => (widened, right_c),
        };

        match op {
            Equal | NotEqual => {
                let equal = self.equal(&left, &right, &left_type);

                if op == Equal {
                    equal
                } else {
                    format!("(!{equal})")
                }
            }
            _ => {
                let symbol = match op {
                    Add => "+",
                    Subtract => "-",
                    Multiply => "*",
                    Divide => "/",
                    Remainder => "%",
                    Less => "<",
                    LessEqual => "<=",
                    Greater => ">",
                    GreaterEqual => ">=",
                    BitAnd => "&",
                    BitOr => "|",
                    BitXor => "^",
                    _ => unreachable!("handled above"),
                };

                format!("({left} {symbol} {right})")
            }
        }
    }

    /// `left / right` or `left % right` written inline, where the divisor is
    /// never zero and neither side can be the lowest whole number, but either
    /// can be below zero. C89 lets a compiler round a quotient below zero
    /// either way, so the magnitudes are divided and the sign put back after:
    /// the divisor's sign is known from its range, and the number divided is
    /// tested, which an 8-bit machine does far faster than a call. `None`
    /// when the runtime function is needed instead.
    fn signed_division(
        &mut self,
        op: BinaryOp,
        (left, right): (&Expr, &Expr),
        (left_c, right_c): (&str, &str),
    ) -> Option<String> {
        let (Some(dividend), Some(divisor)) = (self.range_of(left), self.range_of(right)) else {
            return None;
        };

        if !matches!(op, BinaryOp::Divide | BinaryOp::Remainder) {
            return None;
        }

        let positive = divisor.low >= 1;

        if !positive && divisor.high >= 0 {
            return None;
        }

        if dividend.low == WHOLE_LOW || divisor.low == WHOLE_LOW {
            return None;
        }

        let widened = self.widened_operation(op, left, right, left_c.to_string());

        // The number divided is read twice, so anything but a name or a
        // place is worked out once first.
        let number = if is_place(left_c) {
            widened
        } else {
            let c_type = if widened == left_c && !self.is_long(left, left_c) {
                "int"
            } else {
                "croft_int"
            };
            let number = self.raw_variable("number", c_type);
            self.line(format!("{number} = {widened};"));
            number
        };

        let magnitude = match (positive, is_atom(right_c)) {
            (true, _) => right_c.to_string(),
            (false, true) => format!("(-{right_c})"),
            (false, false) => format!("(-({right_c}))"),
        };

        let (below, above) = match op {
            BinaryOp::Divide if positive => (
                format!("(-((-{number}) / {magnitude}))"),
                self.divided(op, (left, right), (&number, &magnitude)),
            ),
            BinaryOp::Divide => (
                format!("((-{number}) / {magnitude})"),
                format!("(-({number} / {magnitude}))"),
            ),
            _ if positive => (
                format!("(-((-{number}) % {magnitude}))"),
                self.divided(op, (left, right), (&number, &magnitude)),
            ),
            _ => (
                format!("(-((-{number}) % {magnitude}))"),
                format!("({number} % {magnitude})"),
            ),
        };

        if dividend.is_natural() {
            return Some(above);
        }

        if dividend.high < 0 {
            return Some(below);
        }

        Some(format!("({number} < 0 ? {below} : {above})"))
    }

    /// `number / magnitude` or `number % magnitude`, for `signed_division`
    /// when the divisor is above zero, with one side cast to `int` when
    /// `int_operands` says so.
    fn divided(
        &self,
        op: BinaryOp,
        sides: (&Expr, &Expr),
        (number, magnitude): (&str, &str),
    ) -> String {
        let (number, magnitude) = self.int_operands(op, sides, (number.into(), magnitude.into()));
        let symbol = if op == BinaryOp::Divide { "/" } else { "%" };

        format!("({number} {symbol} {magnitude})")
    }

    /// `left_c` and `right_c`, the two sides of `*`, `/` or `%` on whole
    /// numbers worked out in an `int`, with one cast to `int` when both
    /// may be bytes of different signs. C works out a `signed char` times
    /// an `unsigned char` in an `int`, but z88dk's zsdcc, which keeps both
    /// in a byte, gets it wrong: -2 times 2 gives 508. It does the same
    /// with an `unsigned char` divided by a number below zero written out,
    /// such as -2, and stops with an internal error on a byte times -1. With
    /// one side an `int` it works the answer out right. Bytes of the same
    /// sign, and any side known to be wider, are left as they are.
    fn int_operands(
        &self,
        op: BinaryOp,
        (left, right): (&Expr, &Expr),
        (left_c, right_c): (String, String),
    ) -> (String, String) {
        if !matches!(
            op,
            BinaryOp::Multiply | BinaryOp::Divide | BinaryOp::Remainder
        ) {
            return (left_c, right_c);
        }

        let left_kept = self.number_kept_in(left, &left_c);
        let right_kept = self.number_kept_in(right, &right_c);

        if !left_kept.differs_from(right_kept) {
            return (left_c, right_c);
        }

        // The side that isn't a number written out is the one cast.
        match left_kept {
            Kept::BelowZero => (left_c, as_int(&right_c)),
            _ => (as_int(&left_c), right_c),
        }
    }

    /// What kind of C type `c`, the C for the whole number `value`, is
    /// kept in, as far as `int_operands` cares: a variable the function
    /// declared or a field by its own C type, a number written out by its
    /// value, and the answer of an operator always an `int` or wider.
    fn number_kept_in(&self, value: &Expr, c: &str) -> Kept {
        if let Some(c_type) = self.c_types.get(c) {
            return Kept::from_c_type(c_type);
        }

        if let Some(kept) = Kept::of_written(c) {
            return kept;
        }

        match &value.kind {
            ExprKind::Binary(..) | ExprKind::Unary(..) => return Kept::Wide,
            ExprKind::Field(inner, field)
                if self.gen.facts.meaning(value.id) == Some(&Meaning::Property) =>
            {
                if let Type::Named(owner) = self.type_of(inner, None) {
                    return match self.gen.narrow_field_type(&owner, &field.name) {
                        Some(c_type) => Kept::from_c_type(&c_type),
                        None => Kept::Wide,
                    };
                }
            }
            _ => {}
        }

        match evaluate(self.gen.program, &self.gen.model, &self.context, value) {
            Some(number) => Kept::from_number(number),
            None => Kept::Unknown,
        }
    }

    /// `&&` and `||` only work out their right side when it is needed.
    pub(super) fn logic(&mut self, is_and: bool, left: &Expr, right: &Expr) -> String {
        let left = self.value(left, &Type::Bool);
        let mark = self.mark();
        let right_value = self.value(right, &Type::Bool);
        let steps = self.take_since(mark);
        let symbol = if is_and { "&&" } else { "||" };

        if steps.is_empty() {
            return format!("({left} {symbol} {right_value})");
        }

        let temp = self.temp(&Type::Bool);
        self.line(format!("{temp} = {left};"));
        self.open(format!("if ({}{temp})", if is_and { "" } else { "!" }));
        self.put_back(steps);
        self.line(format!("{temp} = {right_value};"));
        self.close();

        temp
    }

    /// A shift. Left shifts go through `unsigned long`, so shifting a negative
    /// number is defined in C, and keep only 32 bits. C leaves shifting by too
    /// much undefined, so the program checks the amount unless it's known
    /// and from 0 to 31. `croft check` reports a known amount outside that,
    /// but an amount it can't work out may still be one here.
    fn shift(&mut self, is_left: bool, left: &Expr, right: &Expr) -> String {
        let value = self.value(left, &Type::Int);
        let constant = evaluate(self.gen.program, &self.gen.model, &self.context, right)
            .filter(|amount| (0..MAX_SHIFT).contains(amount));

        let amount = match constant {
            Some(amount) => amount.to_string(),
            None => self.shift_amount(right),
        };

        let name = if is_left {
            "CROFT_SHIFT_LEFT"
        } else {
            "CROFT_SHIFT_RIGHT"
        };

        format!("{name}({value}, {amount})")
    }

    /// A shift amount known only while running, kept in a variable. The
    /// program stops when it's outside 0 to 31.
    fn shift_amount(&mut self, right: &Expr) -> String {
        let amount = self.value(right, &Type::Int);
        let temp = self.temp(&Type::Int);
        self.line(format!("{temp} = {amount};"));

        self.line(format!(
            "CROFT_CHECK({temp} >= 0 && {temp} < {MAX_SHIFT}, \"shift by less than 0 or more than {}\");",
            MAX_SHIFT - 1
        ));

        temp
    }

    /// The two sides of `+` on `Bytes`, as views, and the type with room
    /// for both.
    pub(super) fn bytes_parts(&mut self, left: &Expr, right: &Expr) -> (String, String, Type) {
        let (left, left_type) = self.bytes_place(left);
        let (right, right_type) = self.bytes_place(right);
        let length = self.gen.bound(&left_type) + self.gen.bound(&right_type);

        (
            self.bytes_view_of(&left),
            self.bytes_view_of(&right),
            self.gen.joined_bytes_type(length),
        )
    }

    /// `first + second` on lists: the items of both, in a list with room
    /// for the strings of either, and for as many items as both hold.
    fn join_lists(&mut self, left: &Expr, right: &Expr, ty: &Type) -> String {
        let ((first, first_type), (second, second_type)) = self.list_pair(left, right, Some(ty));
        let wider = self.gen.wider(&first_type, &second_type);
        let length = self.gen.capacity(&first_type) + self.gen.capacity(&second_type);

        let joined = match list_item(&wider) {
            Some(item) => self.room_for(item.clone(), length),
            None => wider.clone(),
        };

        let joined = self.gen.keep_bound(&joined, ty);

        let (Some(item), Some(second_item)) = (list_item(&joined), list_item(&second_type)) else {
            return "0".to_string();
        };

        let (item, second_item) = (item.clone(), second_item.clone());
        let capacity = self.gen.capacity(&joined);
        let temp = self.temp(&joined);
        let index = self.index_variable();
        let slot = format!("{temp}.items[{temp}.length]");
        let full = self.full_message(&joined, capacity, "a list is full");

        let advice = format!(
            "Add to `{list}` where it's kept with `{list} = {list} + ...`, or give it a \
             smaller `Length`",
            list = left.text()
        );

        self.advising(None, advice, |writer| {
            writer.copy_into(&temp, &first, &first_type, &joined)
        });

        self.open(format!(
            "for ({index} = 0; {index} < {second}.length; {index}++)"
        ));

        self.line(format!("CROFT_CHECK({temp}.length < {capacity}, {full});"));

        let given = format!("{second}.items[{index}]");
        self.copy_into(&slot, &given, &second_item, &item);
        self.line(format!("{temp}.length++;"));
        self.close();

        temp
    }

    /// `list == ["a", "b"]`, where `list` is already worked out as `c`, of
    /// type `ty`, read as its length and then each item in place against
    /// each of `texts`, the string literals of `literal`. That's only when a
    /// list of the literals would hold other items than `list`, so comparing
    /// the two would copy one side item by item to match the other. Lists
    /// whose items match share one equality function instead, which is less
    /// code than reading each item in place.
    fn equal_to_literals(
        &mut self,
        (c, ty): (&str, &Type),
        literal: &Expr,
        texts: &[&String],
    ) -> Option<String> {
        let ExprKind::List(items) = &literal.kind else {
            return None;
        };

        let item = list_item(ty).filter(|item| is_string(item))?;

        // What a list of the literals would hold, made on its own.
        let made = self.type_of(literal, None);
        let made = self.room_for_literals(items.iter(), list_item(&made)?);

        if self.gen.c_type(&made) == self.gen.c_type(item) {
            return None;
        }

        let borrowed = matches!(item, Type::Borrowed(_));
        let mut tests = vec![format!("{c}.length == {}", texts.len())];

        for (index, text) in texts.iter().enumerate() {
            let item = format!("{c}.items[{index}]");

            let item = match borrowed {
                true => item,
                false => format!("CROFT_VIEW({item})"),
            };

            tests.push(format!(
                "croft_string_equal({item}, croft_string_view_from({}, {}))",
                self.gen.c_text(text),
                text.len()
            ));
        }

        Some(format!("({})", tests.join(" && ")))
    }

    /// Both sides of a list operator, worked out left first, as C and
    /// their types. A list of string literals on either side, such as
    /// `["a", "b"]`, is made with the other side's items when each literal
    /// fits them, so neither side is copied item by item to match the
    /// other. A list of literals does nothing when it's made, so the other
    /// side can be worked out first.
    fn list_pair(
        &mut self,
        left: &Expr,
        right: &Expr,
        want: Option<&Type>,
    ) -> ((String, Type), (String, Type)) {
        if string_literals(left).is_some() && string_literals(right).is_none() {
            let second = self.eval(right, want);
            let first = self.list_beside(left, &second.1, want);

            return (first, second);
        }

        let first = self.eval(left, want);
        let second = self.list_beside(right, &first.1, want);

        (first, second)
    }

    /// `value` as C and its type: a list of string literals with the items
    /// of `beside`, a list type, when each literal fits them without a
    /// check, and otherwise as it's worked out anywhere.
    fn list_beside(&mut self, value: &Expr, beside: &Type, want: Option<&Type>) -> (String, Type) {
        let (Some(texts), Some(item)) = (string_literals(value), list_item(beside)) else {
            return self.eval(value, want);
        };

        // A borrowed string has no room of its own to write a literal into.
        let fits = matches!(item, Type::String | Type::Text(_))
            && (texts.iter()).all(|text| text.len() as i64 <= self.gen.bound(item));

        let ExprKind::List(items) = &value.kind else {
            return self.eval(value, want);
        };

        if items.is_empty() || !fits {
            return self.eval(value, want);
        }

        let ty = self.room_for(item.clone(), items.len() as i64);
        let list = self.temp(&ty);
        self.fill_list(&list, items, &ty);

        (list, ty)
    }

    /// `first == second` on lists, whatever their sizes. Only when their
    /// items differ in the bounds of their strings is one copied, into a
    /// list that has room for either.
    fn equal_lists(&mut self, left: &Expr, right: &Expr) -> String {
        let literal = match (string_literals(left), string_literals(right)) {
            (None, Some(texts)) => Some((left, right, texts)),
            (Some(texts), None) => Some((right, left, texts)),
            _ => None,
        };

        // A list of literals does nothing when it's made, and which side
        // comes first makes no difference to `==`.
        let ((first, first_type), (second, second_type)) = match literal {
            Some((list, literal, texts)) => {
                let (c, ty) = self.eval(list, None);

                if let Some(equal) = self.equal_to_literals((&c, &ty), literal, &texts) {
                    return equal;
                }

                let made = self.list_beside(literal, &ty, None);
                ((c, ty), made)
            }
            None => self.list_pair(left, right, None),
        };

        let item_of = |writer: &Self, ty: &Type| list_item(ty).map(|item| writer.gen.c_type(item));

        if item_of(self, &first_type) == item_of(self, &second_type) {
            return self.equal(&first, &second, &first_type);
        }

        let both = self.gen.wider(&first_type, &second_type);
        let first = self.convert(first, &first_type, &both);
        let second = self.convert(second, &second_type, &both);

        self.equal(&first, &second, &both)
    }

    /// `==`, `!=` and `+` on strings, read through views so a literal on
    /// either side is never copied.
    fn string_operator(&mut self, op: BinaryOp, left: &Expr, right: &Expr) -> String {
        let (left, left_type) = self.bounded_view(left);
        let (right, right_type) = self.bounded_view(right);

        match op {
            BinaryOp::Add => {
                let length = self.gen.bound(&left_type) + self.gen.bound(&right_type);
                let joined = self.gen.joined_text_type(length);
                let temp = self.temp(&joined);
                self.line(format!(
                    "croft_string_join({left}, {right}, CROFT_OUT({temp}));"
                ));
                temp
            }
            BinaryOp::NotEqual => format!("(!croft_string_equal({left}, {right}))"),
            _ => format!("croft_string_equal({left}, {right})"),
        }
    }
}

/// What kind of C type the C for a whole number is kept in, as far as
/// `*`, `/` and `%` care (see `Writer::int_operands`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kept {
    /// An `int` or wider, or a number written out that zsdcc keeps in one.
    Wide,
    /// An `unsigned char`, such as `croft_u8`.
    Unsigned,
    /// A `signed char`, such as `croft_i8`.
    Signed,
    /// A number from -128 to -1 written out, which zsdcc keeps in a
    /// `signed char`.
    BelowZero,
    /// Any of these, as far as codegen knows.
    Unknown,
}

impl Kept {
    /// What a C variable or field of `c_type` is kept in. A
    /// `croft_ranged_u8` is a byte only where `int` has 16 bits, but
    /// it's taken as one everywhere, since a cast of an `int` to `int`
    /// costs nothing.
    fn from_c_type(c_type: &str) -> Kept {
        match c_type {
            "croft_u8" | "croft_ranged_u8" | "croft_bool" | "unsigned char" => Kept::Unsigned,
            "croft_i8" | "croft_ranged_i8" | "signed char" => Kept::Signed,
            _ => Kept::Wide,
        }
    }

    /// What zsdcc keeps the whole number `number` in when it's written
    /// out as an `int`.
    fn from_number(number: i64) -> Kept {
        match (-128..0).contains(&number) {
            true => Kept::BelowZero,
            false => Kept::Wide,
        }
    }

    /// What `c` is kept in when it's a whole number written out, such as
    /// `12`, `-5`, `(-5)` or `40000L`, which is a `long`.
    fn of_written(c: &str) -> Option<Kept> {
        let inner = (c.strip_prefix('(').and_then(|c| c.strip_suffix(')'))).unwrap_or(c);

        if let Some(long) = inner.strip_suffix('L') {
            return long.parse::<i64>().is_ok().then_some(Kept::Wide);
        }

        inner.parse::<i64>().ok().map(Kept::from_number)
    }

    /// Whether zsdcc may get `*`, `/` or `%` wrong with one side kept in
    /// `self` and the other in `other`: both bytes, unless both are known
    /// to have the same sign.
    fn differs_from(self, other: Kept) -> bool {
        if self == Kept::Wide || other == Kept::Wide {
            return false;
        }

        !matches!(
            (self, other),
            (Kept::Unsigned, Kept::Unsigned) | (Kept::Signed, Kept::Signed)
        )
    }
}

/// `c` cast to `int`, in brackets unless it's a name, a place or already
/// in brackets, so the cast takes the whole of it.
fn as_int(c: &str) -> String {
    match is_atom(c) {
        true => format!("(int) {c}"),
        false => format!("(int) ({c})"),
    }
}

/// The string literals of `value` when it's a list of nothing else, such
/// as `["a", "b"]`, which does nothing when it's made.
fn string_literals(value: &Expr) -> Option<Vec<&String>> {
    let ExprKind::List(items) = &value.kind else {
        return None;
    };

    (items.iter())
        .map(|item| match &item.kind {
            ExprKind::String(text) => Some(text),
            _ => None,
        })
        .collect()
}
