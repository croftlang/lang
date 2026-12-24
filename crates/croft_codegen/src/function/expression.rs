//! Turning an expression into C: statements for anything that needs them,
//! and a C expression for the value.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Expr, ExprKind, UnaryOp};

use super::list::holds_text;
use super::range::{c_number, WHOLE_LOW};
use super::Writer;
use crate::types::bounds::{is_bytes, is_string, list_item, unbounded};
use crate::types::constant::{evaluate, scale, scaled};

impl<'g, 'a> Writer<'g, 'a> {
    /// The value of `value`, as a C expression of the C type for `want`.
    pub fn value(&mut self, value: &Expr, want: &Type) -> String {
        // A value made for a place of its own owns its strings.
        let want = &self.gen.owned_type(want);

        // A literal, `[]` or `None` is written straight into the type wanted.
        if matches!(value.kind, ExprKind::String(_)) && is_string(want)
            || matches!(value.kind, ExprKind::List(_)) && list_item(want).is_some()
            || self.is_empty(value, want)
        {
            let temp = self.temp(want);
            self.assign(&temp, value, want);
            return temp;
        }

        // A whole number where a single-value type is expected is wrapped
        // knowing what it was worked out from.
        if let Some(inner) = self.gen.model.single_value_inner(want) {
            let made = self.type_of(value, Some(want));

            if inner == Type::Int && made == Type::Int {
                let c = self.value(value, &inner);
                return self.wrap_single_value(c, want, Some(value));
            }
        }

        let (c, ty) = self.eval(value, Some(want));
        self.convert(c, &ty, want)
    }

    /// The value of `value` for a place of `want`, and the type it's kept
    /// in: `want`, or, for a string or `Bytes` that can be longer than
    /// `want` holds, a size of its own with room for all of it, as a `let`
    /// of it would have. A place whose type is decided by this value, such
    /// as each item of what `map` gives back, uses it.
    pub fn value_with_room(&mut self, value: &Expr, want: &Type) -> (String, Type) {
        let want = self.gen.owned_type(want);
        let longer_literal = match &value.kind {
            ExprKind::String(text) => text.len() as i64 > self.gen.bound(&want),
            _ => false,
        };

        if !(is_string(&want) || is_bytes(&want))
            || matches!(value.kind, ExprKind::String(_)) && !longer_literal
        {
            return (self.value(value, &want), want);
        }

        let (c, made) = self.eval(value, Some(&want));
        let same_kind = is_string(&made) && is_string(&want) || is_bytes(&made) && is_bytes(&want);

        let kept = match same_kind && self.gen.bound(&made) > self.gen.bound(&want) {
            true => self.gen.owned_type(&made),
            false => want,
        };

        (self.convert(c, &made, &kept), kept)
    }

    /// The type the checker gave an expression, made concrete by `want` where
    /// the checker could not know it, as with `None`. A map or set literal
    /// is made in `want` when that's the same type with other sizes, so its
    /// entries are kept in the sizes the place it's for gives them.
    pub fn type_of(&self, value: &Expr, want: Option<&Type>) -> Type {
        let ty = self.gen.facts.type_of(value.id).clone();

        match want {
            Some(want) if has_unknown(&ty) => want.clone(),
            // A native's string or `Bytes`, alone or in `Some`, `Ok` or a
            // list, has no size of its own, so it's made in the room of the
            // place it's written into.
            Some(want) if unbounded(want) == unbounded(&ty) && self.holds_native(value) => {
                want.clone()
            }
            Some(want)
                if matches!(value.kind, ExprKind::Map(_) | ExprKind::List(_))
                    && matches!(want, Type::Map(..) | Type::Set(_))
                    && unbounded(want) == unbounded(&ty) =>
            {
                want.clone()
            }
            _ => ty,
        }
    }

    /// Whether `value` is a native call, or `Some`, `Ok` or a list literal
    /// holding one.
    fn holds_native(&self, value: &Expr) -> bool {
        match &value.kind {
            ExprKind::Native(..) => true,
            ExprKind::List(items) => items.iter().any(|item| self.holds_native(item)),
            ExprKind::Call(_, arguments) => {
                let wraps = matches!(
                    self.gen.facts.meaning(value.id),
                    Some(Meaning::Builtin(name)) if name == "Some" || name == "Ok"
                );

                wraps
                    && (arguments.first())
                        .is_some_and(|argument| self.holds_native(&argument.value))
            }
            _ => false,
        }
    }

    /// The value of an expression as a C expression, and its type, with the
    /// bounds of any strings it holds.
    pub fn eval(&mut self, value: &Expr, want: Option<&Type>) -> (String, Type) {
        let (c, ty) = self.eval_unbounded(value, want);
        let ty = self.bounded_type(&c, &ty);
        self.note_evaluated(value, &ty);

        (c, ty)
    }

    /// The value of an expression as a C expression, and the type the
    /// checker gave it, without the bounds of its strings.
    fn eval_unbounded(&mut self, value: &Expr, want: Option<&Type>) -> (String, Type) {
        let ty = self.type_of(value, want);

        let c = match &value.kind {
            ExprKind::Int(number) if ty == Type::Int => c_number(*number),
            // A whole number that's a `Float` is written as a C `double`, so
            // `10 / 4` there divides as floating point.
            ExprKind::Int(number) if ty == Type::Float => format!("{number}.0"),
            ExprKind::Int(number) => format!("{number}L"),
            ExprKind::Float(text) => match ty {
                Type::Decimal(places) => {
                    let units = scaled(text, places)
                        .expect("`croft check` reports a `Decimal` literal that doesn't fit");

                    format!("{units}L")
                }
                _ => text.clone(),
            },
            ExprKind::Bool(flag) => (if *flag { "1" } else { "0" }).to_string(),
            ExprKind::String(text) => {
                let literal = self.gen.exact_text_type(text.len() as i64);
                let temp = self.temp(&literal);
                self.line(format!(
                    "croft_string_set({}, CROFT_OUT({temp}));",
                    self.gen.c_text(text)
                ));
                temp
            }
            ExprKind::Name(name) => self.name(value, name, &ty),
            ExprKind::Field(inner, field) => match self.gen.facts.meaning(value.id) {
                Some(Meaning::Property) => self.property(inner, &field.name),
                _ => self.name(value, &field.name, &ty),
            },
            ExprKind::Call(callee, arguments) => self.call(value, callee, arguments, &ty, None),
            ExprKind::List(items) if matches!(ty, Type::Set(_)) => self.set_literal(items, &ty),
            ExprKind::List(items) => self.list_literal(items, &ty),
            ExprKind::Map(entries) => self.map_literal(entries, &ty),
            ExprKind::Record(_, fields) => self.record(&ty, fields),
            ExprKind::With(base_value, fields) => {
                let base = self.value(base_value, &ty);
                let temp = self.temp(&ty);
                let advice = with_advice(base_value);

                // A large record takes only the fields the `with` leaves as
                // they were; a small one is copied whole.
                match (self.gen.copied_in_parts(&ty), &ty) {
                    (true, Type::Named(named)) if named.kind != SymbolKind::Enum => {
                        let given: Vec<String> =
                            fields.iter().map(|f| f.name.name.clone()).collect();

                        self.advising(None, advice, |writer| {
                            writer.note_field_copies(&base, named, &given)
                        });

                        for copy in self.gen.field_copies(&temp, &base, named, &given) {
                            self.line(copy);
                        }
                    }
                    _ => self.advising(None, advice, |writer| writer.copy_whole(&temp, &base, &ty)),
                }

                self.set_given_fields(&temp, &ty, fields);
                self.check_fields(&temp, &ty);
                temp
            }
            ExprKind::Unary(UnaryOp::Not, operand) => {
                format!("(!{})", self.value(operand, &Type::Bool))
            }
            ExprKind::Unary(UnaryOp::Negate, operand) => self.negate(value, operand, &ty),
            ExprKind::Unary(UnaryOp::BitNot, operand) => {
                let inner = self.value(operand, &Type::Int);
                format!("(~{})", self.widened(inner, value, operand))
            }
            ExprKind::Binary(op, left, right) => self.binary(*op, left, right, &ty),
            ExprKind::OrElse(inner, error) => self.or_else(inner, error, &ty),
            ExprKind::Try(inner) => self.try_value(inner),
            ExprKind::Match(subject, arms) => self.check_match(subject, arms, &ty),
            ExprKind::Block(statements) => self.block(statements, &ty),
            ExprKind::If(condition, block) => {
                self.guard(condition, block);
                "0".to_string()
            }
            ExprKind::Native(function, arguments) => self.native(&function.name, arguments, want),
            ExprKind::Loop(counter, block) => self.repeat(counter.as_ref(), block),
            ExprKind::Break => {
                self.line("break;");
                "0".to_string()
            }
            ExprKind::Lambda(..) => match self.gen.facts.meaning(value.id).cloned() {
                Some(Meaning::LambdaValue(signature)) => self.lifted_lambda(value, &signature),
                _ => "0".to_string(),
            },
            ExprKind::Spawn(call) => self.spawn(call),
            ExprKind::Interpolated(parts) => self.interpolation(parts),
        };

        (c, ty)
    }

    /// `-operand`, which goes past 32 bits only for the lowest whole number.
    /// A constant is written as its value, so the lowest can be written at
    /// all; one whose range leaves out the lowest is plain C, and so is a
    /// `Float`, which can't go past its own end by negating.
    fn negate(&mut self, whole: &Expr, operand: &Expr, ty: &Type) -> String {
        if *ty == Type::Float {
            return format!("(-{})", self.value(operand, ty));
        }

        if *ty == Type::Int {
            if let Some(constant) =
                evaluate(self.gen.program, &self.gen.model, &self.context, whole)
            {
                return c_number(constant);
            }
        }

        let inner = self.value(operand, ty);

        match self.range_of(operand) {
            Some(range) if *ty == Type::Int && range.low > WHOLE_LOW => {
                format!("(-{})", self.widened(inner, whole, operand))
            }
            _ if matches!(ty, Type::Decimal(_)) => format!("croft_decimal_negate({inner})"),
            _ => format!("croft_int_negate({inner})"),
        }
    }

    /// Converts a value to another type with the same meaning: a plain value
    /// into a successful `Result`, or a value of an included enum into the
    /// enum that includes it. Every error is already `croft_error`.
    pub fn convert(&mut self, c: String, from: &Type, to: &Type) -> String {
        if let Some(translated) = self.translated_enum(&c, from, to) {
            return translated;
        }

        if let (Type::Decimal(places), Type::Int) = (to, from) {
            return format!("croft_decimal_scale({c}, {}L)", scale(*places));
        }

        if let Some(inner) = self.gen.model.single_value_inner(to) {
            if inner != *to && self.gen.c_type(from) != self.gen.c_type(to) {
                let value = self.convert(c, from, &inner);
                return self.wrap_single_value(value, to, None);
            }
        }

        if self.gen.c_type(from) == self.gen.c_type(to) {
            return c;
        }

        if unbounded(from) == unbounded(to) {
            let temp = self.temp(to);
            self.copy_into(&temp, &c, from, to);
            return temp;
        }

        match (to, from) {
            (Type::Result(value, _), from) if !matches!(from, Type::Result(..)) => {
                let inner = self.convert(c, from, value);
                let temp = self.temp(to);
                self.line(format!("{temp}.ok = 1;"));
                self.line(format!("{temp}.value = {inner};"));
                temp
            }
            _ => c,
        }
    }

    /// Works out `value` and writes it into `target`, a place of type `ty`.
    pub fn assign(&mut self, target: &str, value: &Expr, ty: &Type) {
        if let (ExprKind::String(text), true) = (&value.kind, is_string(ty)) {
            self.line(format!(
                "croft_string_set({}, CROFT_OUT({target}));",
                self.gen.c_text(text)
            ));

            let literal = self.gen.exact_text_type(text.len() as i64);
            self.note_result(target, &literal);

            let room = self.gen.bound(ty);

            if text.len() as i64 > room {
                let plain = format!(
                    "text is longer than {}",
                    croft_analysis::naming::counted(room, "character")
                );

                // The message asks for room for the whole literal, even one
                // longer than any string the program keeps.
                let whole = Type::Text(text.len().min(self.gen.max_length() as usize) as u32);
                let message = self.too_long_message(target, &whole, ty, &plain);

                self.line(format!("CROFT_CHECK(0, {message});"));
            }

            return;
        }

        if self.is_empty(value, ty) {
            // A large `None` only says it's empty: clearing all of it would
            // write every page of its room.
            if matches!(ty, Type::Option(_)) && self.gen.is_large(ty) {
                self.clear_unset(target, ty);
            } else if self.is_plain_option(ty) {
                // An option of a plain value is only read past its flag
                // when it's set: matching, comparing and hashing it all
                // test `some` first. So `None` writes only the flag, which
                // is smaller than a call that clears it.
                self.line(format!("{target}.some = 0;"));
            } else if matches!(ty, Type::Option(_)) {
                self.line(format!("croft_clear(&{target}, sizeof ({target}));"));
            } else {
                self.make_empty(target, ty);
                self.clear_unused(target, ty);
            }

            let empty = self.gen.narrowest(ty);
            self.note_result(target, &empty);
            return;
        }

        if let (ExprKind::List(items), Some(item)) = (&value.kind, list_item(ty)) {
            // A result is sized from what its body gives back, so strings
            // that aren't literals are worked out first, for their sizes.
            let worked_out = |value: &Expr| !matches!(value.kind, ExprKind::String(_));

            if target == "(*out)" && holds_text(item) && items.iter().any(worked_out) {
                let (c, from) = self.eval(value, Some(ty));
                self.store(target, c, &from, ty);
                return;
            }

            let room = self.room_for_items(items.iter(), item);
            let literal = self.room_for(room, items.len() as i64);
            self.fill_list(target, items, ty);
            self.note_result(target, &literal);
            return;
        }

        let (c, from) = self.eval(value, Some(ty));
        self.store(target, c, &from, ty);
    }

    /// Writes `c`, a value of type `from`, into `target`, a place of type `ty`.
    pub fn store(&mut self, target: &str, c: String, from: &Type, ty: &Type) {
        if c == target {
            return;
        }

        if unbounded(from) == unbounded(ty) {
            self.copy_into(target, &c, from, ty);
        } else {
            let c = self.convert(c, from, ty);
            self.note_result(target, ty);
            self.line(format!("{target} = {c};"));
        }
    }

    /// Whether `ty` is an option of a plain value C keeps as a number,
    /// flag or pointer, which nothing reads while it's `None`.
    fn is_plain_option(&self, ty: &Type) -> bool {
        let Type::Option(item) = ty else {
            return false;
        };

        self.gen.is_scalar(item) && !self.gen.model.is_error(item)
    }

    /// Whether `value` is `[]` for a list or set of `ty`, `[:]` for a map, or
    /// `None` for an option.
    fn is_empty(&self, value: &Expr, ty: &Type) -> bool {
        match (&value.kind, ty) {
            (ExprKind::List(items), Type::List(_) | Type::SizedList(..) | Type::Set(_)) => {
                items.is_empty()
            }
            (ExprKind::Map(entries), Type::Map(..)) => entries.is_empty(),
            (ExprKind::Name(_) | ExprKind::Field(..), Type::Option(_)) => {
                matches!(self.gen.facts.meaning(value.id), Some(Meaning::NoneValue))
            }
            _ => false,
        }
    }

    /// Copies `source` into `target`, two places of `ty` with the same C
    /// type: a large value only as far as it's in use.
    pub fn copy_whole(&mut self, target: &str, source: &str, ty: &Type) {
        // A value already where it's wanted, such as a `let` kept in the
        // result it's given back in, isn't copied over itself.
        if target == source {
            return;
        }

        self.note_copy(source, ty, ty);

        let copy = self.gen.copy_statement(target, source, ty);
        self.line(copy);
    }

    /// Writes `source`, of type `from`, into `target`, of type `to`, which
    /// differ at most in the bounds of their strings, `Bytes` and lists. A
    /// string, `Bytes` or list longer than `to` has room for stops the
    /// program.
    pub fn copy_into(&mut self, target: &str, source: &str, from: &Type, to: &Type) {
        self.note_result(target, from);

        if self.gen.c_type(from) == self.gen.c_type(to) {
            self.copy_whole(target, source, to);
            return;
        }

        self.note_copy(source, from, to);

        match (from, to) {
            (from, to) if is_string(from) && is_string(to) => {
                let view = self.view_of(source);
                let room = self.gen.bound(to);

                if self.gen.bound(from) <= room {
                    self.line(format!("croft_string_copy({view}, CROFT_OUT({target}));"));
                    return;
                }

                let plain = format!(
                    "text is longer than {}",
                    croft_analysis::naming::counted(room, "character")
                );
                let message = self.too_long_message(target, from, to, &plain);

                self.open(format!(
                    "if (!croft_string_copy({view}, CROFT_OUT({target})))"
                ));
                self.line(format!("CROFT_CHECK(0, {message});"));

                self.close();
            }
            (from, to) if is_bytes(from) && is_bytes(to) => {
                let view = format!("CROFT_BYTES_VIEW({source})");
                let room = self.gen.bound(to);

                if self.gen.bound(from) <= room {
                    self.line(format!(
                        "croft_bytes_copy({view}, CROFT_BYTES_OUT({target}));"
                    ));
                    return;
                }

                let plain = format!("bytes hold at most {room}");
                let message = self.too_long_message(target, from, to, &plain);

                self.open(format!(
                    "if (!croft_bytes_copy({view}, CROFT_BYTES_OUT({target})))"
                ));
                self.line(format!("CROFT_CHECK(0, {message});"));

                self.close();
            }
            (from_list, to_list)
                if list_item(from_list).is_some() && list_item(to_list).is_some() =>
            {
                self.copy_list(target, source, from_list, to_list);
            }
            (Type::Option(from), Type::Option(to)) => {
                self.line(format!("{target}.some = {source}.some;"));

                self.open(format!("if ({source}.some)"));
                let (target, source) = (format!("{target}.value"), format!("{source}.value"));
                self.copy_into(&target, &source, from, to);
                self.close();
            }
            (Type::Result(from, from_error), Type::Result(to, to_error)) => {
                self.line(format!("{target}.ok = {source}.ok;"));

                self.open(format!("if ({source}.ok)"));
                let (value, given) = (format!("{target}.value"), format!("{source}.value"));
                self.copy_into(&value, &given, from, to);
                self.close();

                self.open("else");
                let (error, given) = (format!("{target}.error"), format!("{source}.error"));
                self.copy_into(&error, &given, from_error, to_error);
                self.close();
            }
            (Type::Set(from), Type::Set(to)) => {
                let index = self.index_variable();
                self.line(format!("{target}.length = {source}.length;"));

                self.open(format!(
                    "for ({index} = 0; {index} < {source}.length; {index}++)"
                ));

                let (target, source) = (
                    format!("{target}.items[{index}]"),
                    format!("{source}.items[{index}]"),
                );

                self.copy_into(&target, &source, from, to);
                self.close();
            }
            (Type::Map(from_key, from_value), Type::Map(to_key, to_value)) => {
                let index = self.index_variable();
                self.line(format!("{target}.length = {source}.length;"));

                self.open(format!(
                    "for ({index} = 0; {index} < {source}.length; {index}++)"
                ));

                for (part, from, to) in
                    [("keys", from_key, to_key), ("values", from_value, to_value)]
                {
                    let (target, source) = (
                        format!("{target}.{part}[{index}]"),
                        format!("{source}.{part}[{index}]"),
                    );

                    self.copy_into(&target, &source, from, to);
                }

                self.close();
            }
            _ => self.line(format!("{target} = {source};")),
        }

        // A large map or set copied entry by entry needs its index filled.
        self.fill_index(target, to);

        // A list, set or map copied item by item has room past its length.
        self.clear_unused(target, to);
    }

    /// Copies a list item by item into one of another size, or with items
    /// of other bounds. Items past the room `to` has stop the program.
    fn copy_list(&mut self, target: &str, source: &str, from: &Type, to: &Type) {
        let (Some(from_item), Some(to_item)) = (list_item(from), list_item(to)) else {
            return;
        };

        let (from_item, to_item) = (from_item.clone(), to_item.clone());
        let room = self.gen.capacity(to);
        let index = self.index_variable();

        let length = if self.gen.capacity(from) <= room {
            format!("{source}.length")
        } else {
            let plain = format!(
                "a list holds at most {}",
                croft_analysis::naming::counted(room, "item")
            );
            let message = self.full_message(to, room, &plain);
            self.line(format!(
                "CROFT_CHECK({source}.length <= {room}, {message});"
            ));

            format!("{source}.length")
        };

        self.line(format!("{target}.length = {length};"));

        self.open(format!(
            "for ({index} = 0; {index} < {target}.length; {index}++)"
        ));

        let (target, source) = (
            format!("{target}.items[{index}]"),
            format!("{source}.items[{index}]"),
        );

        self.copy_into(&target, &source, &from_item, &to_item);
        self.close();
    }

    /// A single-value type around `value`, checked against its constraints:
    /// `Score(120)`, or `120` where a `Score` is expected. `given` is the
    /// expression `value` was worked out from, when there is one: a value
    /// `croft check` knows keeps the constraints isn't checked again.
    pub fn wrap_single_value(&mut self, value: String, ty: &Type, given: Option<&Expr>) -> String {
        let temp = self.temp(ty);

        let owner = match ty {
            Type::Named(owner) => Some(owner.clone()),
            _ => None,
        };

        self.write_given_field(owner.as_ref(), &temp, "value", &value, given);
        self.check_made_fields(&temp, ty, &[("value", given)]);

        temp
    }

    /// A C expression that is true when two values of `ty` are equal.
    pub fn equal(&mut self, left: &str, right: &str, ty: &Type) -> String {
        if self.gen.is_scalar(ty) {
            return format!("({left} == {right})");
        }

        if is_string(ty) {
            return format!(
                "croft_string_equal({}, {})",
                self.view_of(left),
                self.view_of(right)
            );
        }

        if is_bytes(ty) {
            return format!(
                "croft_bytes_equal(CROFT_BYTES_VIEW({left}), CROFT_BYTES_VIEW({right}))"
            );
        }

        self.gen.equality_call(left, right, ty)
    }
}

/// Whether `ty` has a type the checker could not know anywhere in it.
fn has_unknown(ty: &Type) -> bool {
    match ty {
        Type::Unknown => true,
        Type::List(item) | Type::SizedList(item, _) | Type::Set(item) | Type::Option(item) => {
            has_unknown(item)
        }
        Type::Map(key, value) => has_unknown(key) || has_unknown(value),
        Type::Result(value, error) => has_unknown(value) || has_unknown(error),
        _ => false,
    }
}

/// What an error about a copy `{ ..base }` makes says to do instead.
pub(super) fn with_advice(base: &Expr) -> String {
    format!(
        "`{{ ..{base} }}` makes a new value. To change `{base}` where it's kept, write `{base} = \
         {{ ..{base}, ... }}`, or give it a smaller `Length`",
        base = base.text()
    )
}
