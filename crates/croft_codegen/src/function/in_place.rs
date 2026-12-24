//! Writing a record straight into the place it's kept, rather than building
//! it in a temporary and copying that over: `with` changes the fields where
//! they are, and `state = step(state)` hands `step` the `let` itself for
//! its result. Each path reads everything it needs before it writes, so the
//! value it reads may be the place it writes, and every check the copying
//! way makes still runs.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Expr, ExprKind, FieldValue, Statement};

use super::arguments::pointer_of;
use super::{usage, Returns, Writer};
use crate::types::fields::is_text_or_bytes;
use crate::Generator;

impl<'g, 'a> Writer<'g, 'a> {
    /// Whether `value`, a `with`, can change its fields in place when it's
    /// written into a place of type `ty`.
    pub fn changes_in_place(&self, value: &Expr, ty: &Type) -> bool {
        let made = self.type_of(value, Some(ty));

        self.gen.record_kept_whole(&made).is_some() && self.gen.c_type(&made) == self.gen.c_type(ty)
    }

    /// Writes `base with { ... }`, a value of type `ty`, straight into
    /// `target`. Each new field value is worked out in full first, then the
    /// base is copied in, unless it's the target itself, and then the fields
    /// are written. So the base and the values may read the target, or
    /// through `out` a parameter that is the target, and still read it as it
    /// was before the `with`.
    pub fn with_into(&mut self, target: &str, base: &Expr, fields: &[FieldValue], ty: &Type) {
        let Some(named) = self.gen.record_kept_whole(ty) else {
            return;
        };

        self.with_advice = Some(super::expression::with_advice(base));

        let base = self.value(base, ty);
        let types = self.field_types(&named);

        let ready: Vec<(String, String, Option<&Expr>)> = (fields.iter())
            .map(|given| {
                let name = given.name.name.clone();

                let field_type = (types.iter())
                    .find(|(field, _)| *field == name)
                    .map_or(Type::Unknown, |(_, ty)| ty.clone());

                let value = self.ready_field(&named, &name, given.value.as_ref(), &field_type);
                let site = given.value.as_ref();
                self.observe_field(&named, &name, &field_type, site, given.name.span);
                (name, value, site)
            })
            .collect();

        self.copy_base(target, &base, ty);
        self.with_advice = None;

        // A field given a value whose range is known needs no check that
        // it fits, as when the record is made.
        for (name, value, given) in ready {
            match self.gen.own_size(&named, &name) {
                // Already checked to fit, in a temporary of the field's own type.
                Some(Type::Text(_) | Type::SizedBytes(_)) => {
                    self.line(format!("{target}.{name} = {value};"));
                }
                _ => self.write_given_field(Some(&named), target, &name, &value, given),
            }
        }

        self.check_fields(target, ty);
        self.note_result(target, ty);
    }

    /// The new value of field `name` of `owner`, of type `field_type`, as
    /// `with` gives it, worked out into a temporary of its own, so nothing
    /// written after it can change it. It's checked as the copying way
    /// checks it: a string or `Bytes` kept in its own size, to fit, and a
    /// list, to fit the field's `Length`. A number written as it is needs no
    /// temporary.
    fn ready_field(
        &mut self,
        owner: &Resolved,
        name: &str,
        value: Option<&Expr>,
        field_type: &Type,
    ) -> String {
        let kept = (self.gen.own_size(owner, name)).filter(is_text_or_bytes);
        let label = format!("{}: {name}", owner.name);
        let length = self.field_length(owner, name);

        self.growing_into(length, |writer| {
            // What a native gives back is made in the field's own room.
            if let (Some(value), Some(room)) = (value, kept.as_ref()) {
                if writer.native_room(value, room).is_some() {
                    let temp = writer.temp(room);
                    writer.native_in(&temp, value, room);
                    return temp;
                }
            }

            if let Some(Type::SizedBytes(capacity)) = kept {
                let c = match value {
                    Some(value) => writer.eval(value, None).0,
                    None => writer.read_name(name),
                };

                let temp = writer.temp(&Type::SizedBytes(capacity));
                writer.store_bytes(&temp, &c, i64::from(capacity), &label);
                return temp;
            }

            if let Some(kept) = kept {
                let c = match value {
                    Some(value) => writer.view(value),
                    None => writer.read_name(name),
                };

                let temp = writer.temp(&kept);
                let capacity = writer.gen.bound(&kept);
                writer.store_text(&temp, &c, capacity, &label);
                return temp;
            }

            match value {
                Some(value) if writer.gen.is_scalar(field_type) => {
                    let mark = writer.temps_mark();
                    let c = writer.value(value, field_type);

                    if is_number(&c) || writer.handed_since(mark, &c) {
                        return c;
                    }

                    let temp = writer.temp(field_type);

                    if let Some(range) = writer.ranges.get(&c).copied() {
                        writer.note_range(&temp, range);
                    }

                    writer.line(format!("{temp} = {c};"));
                    temp
                }
                Some(value) => {
                    let temp = writer.temp(field_type);
                    writer.value_into(&temp, value, field_type);
                    temp
                }
                None => {
                    let c = writer.read_name(name);
                    let from = writer.bounded_type(&c, field_type);
                    let temp = writer.temp(field_type);
                    writer.store(&temp, c, &from, field_type);
                    temp
                }
            }
        })
    }

    /// Copies `base` into `target` for a `with`, unless they're the same
    /// place. Two places reached through pointers, such as `(*out)` and a
    /// parameter, are compared when the program runs.
    fn copy_base(&mut self, target: &str, base: &str, ty: &Type) {
        if base == target {
            return;
        }

        let advice = self.with_advice.clone().unwrap_or_else(|| {
            "A copy `{ ..value }` makes a new value. To change a value where it's kept, assign \
             the copy back to it, or give it a smaller `Length`"
                .to_string()
        });

        if let (Some(to), Some(from)) = (pointer_of(target), pointer_of(base)) {
            self.open(format!("if ({to} != {from})"));
            self.advising(None, advice, |writer| writer.copy_whole(target, base, ty));
            self.close();
            return;
        }

        self.advising(None, advice, |writer| writer.copy_whole(target, base, ty));
    }

    /// Whether `name = value` can write `value` straight into `target`,
    /// the `let` it changes, of type `ty`, rather than into a temporary
    /// copied over it: a `with` that changes its fields in place, or a call
    /// to a function that either isn't given the `let` or reads all it's
    /// given before it writes its result.
    pub fn writes_straight_into(&self, target: &str, name: &str, value: &Expr, ty: &Type) -> bool {
        // A parameter is never changed. The `let` kept in the function's
        // result is, as any other `let`.
        if pointer_of(target).is_some() && self.result_let.as_deref() != Some(name) {
            return false;
        }

        match &value.kind {
            ExprKind::With(..) => self.changes_in_place(value, ty),
            ExprKind::Try(_) => false,
            // A large value given by a function that can share its result
            // with its arguments, or isn't given the `let`, is written
            // straight into it, so it's never copied.
            ExprKind::Call(_, arguments) if self.gen.is_large(ty) => {
                // A method makes its value in the `let` when it doesn't read
                // it; otherwise it's made apart.
                let found = match self.gen.facts.meaning(value.id) {
                    Some(Meaning::Method) => return !usage::uses(value, name),
                    Some(Meaning::Declared(found)) => found,
                    _ => return false,
                };

                let is_declared =
                    matches!(found.kind, SymbolKind::Function | SymbolKind::Operation);

                let given = (arguments.iter()).any(|argument| usage::uses(&argument.value, name));

                is_declared && (!given || !self.gen.made_in_parts(found))
            }
            ExprKind::Call(_, arguments) => {
                let Some(Meaning::Declared(found)) = self.gen.facts.meaning(value.id) else {
                    return false;
                };

                let is_function = matches!(found.kind, SymbolKind::Function);

                if !is_function || self.gen.record_kept_whole(ty).is_none() {
                    return false;
                }

                let given = (arguments.iter()).any(|argument| usage::uses(&argument.value, name));

                !given || self.gen.writes_result_last(found)
            }
            _ => false,
        }
    }
}

impl Writer<'_, '_> {
    /// The place among `statements`, the body of the function being
    /// written, of a large `let` the body gives back, which is made
    /// straight in the function's result rather than in a place of its own
    /// copied over it at the end. A caller then never gives the function a
    /// place one of its arguments reads from, unless the function reads
    /// them all before the `let` starts (`Generator::made_in_parts`).
    /// Adapters, and functions a task pauses in, keep their `let`s where
    /// they were.
    pub(super) fn result_let_at(&self, statements: &[Statement]) -> Option<usize> {
        if self.gen.settling.get() || self.adapter.is_some() || self.task {
            return None;
        }

        let Returns::Value(result) = &self.returns else {
            return None;
        };

        if !self.gen.is_large(result) {
            return None;
        }

        self.gen.result_let_index(statements)
    }

    /// Whether a `let` of `ty` can be kept in the function's result: they
    /// have the same C type.
    /// Where a `let` named `name`, of type `ty`, in the function's body is
    /// made when it's given back only as the value of the function's
    /// `Result` or `Option`, in its C type,
    /// as `Ok(data)`, in every statement after it: the result's own value,
    /// so it's never copied there. Anything else that reads it needs it in
    /// a place of its own.
    ///
    /// Only an adapter's `let`s are: a call to a port operation is never
    /// given a result one of its arguments reads from, so writing the result
    /// before the rest of its body runs reads nothing it wrote.
    pub(super) fn kept_in_result(
        &self,
        is_body: bool,
        name: &str,
        ty: &Type,
        rest: &[Statement],
    ) -> Option<String> {
        let value = match &self.returns {
            Returns::Value(Type::Result(value, _) | Type::Option(value)) => value,
            _ => return None,
        };

        if !is_body || self.adapter.is_none() || self.gen.c_type(value) != self.gen.c_type(ty) {
            return None;
        }

        let (mut read, mut given_back) = (0, 0);

        for value in usage::statement_values(rest) {
            usage::any_expr(value, &mut |expr| {
                match &expr.kind {
                    ExprKind::Name(named) if named == name => read += 1,
                    ExprKind::Call(callee, arguments) => {
                        let wrapped = matches!(&callee.kind, ExprKind::Name(c) if c == "Ok" || c == "Some")
                            && matches!(arguments.as_slice(), [argument] if matches!(&argument.value.kind, ExprKind::Name(n) if n == name));

                        if wrapped {
                            given_back += 1;
                        }
                    }
                    _ => {}
                }

                false
            });
        }

        (read > 0 && read == given_back).then(|| "(*out).value".to_string())
    }

    pub(super) fn fits_result(&self, ty: &Type) -> bool {
        let Returns::Value(result) = &self.returns else {
            return false;
        };

        self.gen.c_type(ty) == self.gen.c_type(result)
    }
}

impl<'a> Generator<'a> {
    /// The value `ty` names, kept as one C
    /// struct whose fields `with` can change where they are: not an error,
    /// kept inside `croft_error`, nor a single-value type.
    pub fn record_kept_whole(&self, ty: &Type) -> Option<Resolved> {
        let Type::Named(named) = ty else {
            return None;
        };

        let record = matches!(named.kind, SymbolKind::Value);

        if !record || self.model.single_value_inner(ty).is_some() {
            return None;
        }

        Some(named.clone())
    }

    /// Whether a function writes its result only after it has read every
    /// argument: its body, after any `let`s, ends in a `with` or a record,
    /// and it has no guard, which would write its value early. Its caller
    /// may then have it write its result over a value it also passes it.
    pub fn writes_result_last(&self, found: &Resolved) -> bool {
        let decl = (self.program.contexts.get(&found.context))
            .and_then(|context| context.functions.iter().find(|f| f.name.name == found.name));

        let Some(body) = decl.and_then(|decl| decl.body.as_ref()) else {
            return false;
        };

        let Some(last) = last_value(body) else {
            return false;
        };

        let made = self.facts.type_of(last.id);

        self.record_kept_whole(made).is_some() && !usage::has_guard(body)
    }
}

/// The `with` or record a body ends in, after any `let`s.
fn last_value(body: &Expr) -> Option<&Expr> {
    match &body.kind {
        ExprKind::With(..) | ExprKind::Record(..) => Some(body),
        ExprKind::Block(statements) => {
            let (last, before) = statements.split_last()?;

            if !before
                .iter()
                .all(|step| matches!(step, Statement::Let { .. }))
            {
                return None;
            }

            match last {
                Statement::Expr(value) => last_value(value),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether `c` is a whole number written as it is, such as `3` or `100L`.
fn is_number(c: &str) -> bool {
    c.trim_end_matches('L').parse::<i64>().is_ok()
}
