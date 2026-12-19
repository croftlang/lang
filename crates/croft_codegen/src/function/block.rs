//! Blocks and their statements: `let`, `set`, guards and loops.

use std::collections::{HashMap, HashSet};

use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Argument, Expr, ExprKind, Statement};

use super::range::Span;
use super::{has_contents_constraint, usage, Returns, Writer};
use crate::names::c_local;
use crate::types::fields::is_text_or_bytes;
use crate::types::width::{width_for, width_holds};

impl<'g, 'a> Writer<'g, 'a> {
    /// Writes a block's statements and gives back its last line's value.
    pub fn block(&mut self, statements: &[Statement], want: &Type) -> String {
        self.block_to(statements, want, None)
    }

    /// Writes a block's statements, its last line's value straight into
    /// `target`, a place of type `want`, and gives back `target`.
    pub fn block_into(&mut self, statements: &[Statement], target: &str, want: &Type) -> String {
        self.block_to(statements, want, Some(target))
    }

    /// Writes a block's statements, its last line's value into `into` when
    /// given, and gives back that value.
    fn block_to(&mut self, statements: &[Statement], want: &Type, into: Option<&str>) -> String {
        self.push_scope();

        let mut result = "0".to_string();

        // The `let` the function's body gives back may be made straight in
        // the function's result.
        let is_body = std::mem::take(&mut self.body_block) && into == Some("(*out)");
        let result_let = is_body.then(|| self.result_let_at(statements)).flatten();

        // Errors about copies name the statement they're in.
        let outer_at = (self.at, self.copy_advice.take(), self.copy_what.take());

        // A block inside a value keeps the `Length` of the `let`, result or
        // field that value is for, until a statement of its own gives a
        // `let` or field its value.
        let outer = self.growing.clone();

        // Nothing around a block keeps its value when it's a step, such as
        // a loop's body, or when it's copied out as the function's result:
        // every `let` in it is gone before the code around it carries on.
        let keeps_nothing = *want == Type::Unit || into == Some("(*out)");

        let around = match keeps_nothing {
            true => std::mem::take(&mut self.changing),
            false => Vec::new(),
        };

        let changing = usage::set_from_each(statements);
        self.changing.push(HashSet::new());

        // The names a `let` holds still while it's written, let go again
        // once it's done.
        let mut held = Vec::new();

        for (index, statement) in statements.iter().enumerate() {
            let is_last = index + 1 == statements.len();

            for c in held.drain(..) {
                self.stable.remove(&c);
            }

            if let Some(names) = self.changing.last_mut() {
                *names = changing[index].clone();
            }

            self.at = Some(statement_span(statement));
            self.copy_advice = None;
            self.copy_what = None;

            self.growing = match statement {
                Statement::Let {
                    name,
                    constraints,
                    value,
                    ..
                } => {
                    let ty = self.gen.facts.kept_as(value.id).clone();
                    self.let_length(&name.name, constraints, &ty)
                }
                Statement::Set(name, _) => self.set_length(&name.name),
                Statement::Expr(_) => outer.clone(),
            };

            match statement {
                Statement::Let {
                    name,
                    ty: written,
                    constraints,
                    value,
                } => {
                    let ty = self.gen.facts.kept_as(value.id).clone();

                    self.let_constraints
                        .insert(name.name.clone(), constraints.clone());

                    // A type whose arguments have constraints, `List<String
                    // where Length(0, 8)>`, keeps what it holds in their sizes.
                    let written = written.as_ref().filter(|w| has_contents_constraint(w));
                    let ty = match written {
                        Some(written) => {
                            self.let_types.insert(name.name.clone(), written.clone());
                            self.gen
                                .sized_contents(&self.context, &ty, written, constraints)
                        }
                        None => {
                            self.let_types.remove(&name.name);
                            ty
                        }
                    };

                    // Its constraints' arguments are worked out once, here,
                    // and each later check reads them as they were.
                    let held_arguments = (constraints.iter())
                        .map(|constraint| self.hold_arguments(&ty, constraint))
                        .collect();

                    self.let_arguments.insert(name.name.clone(), held_arguments);
                    held = self.hold_still(value);

                    if constraints.is_empty()
                        && written.is_none()
                        && !usage::statements_use(&statements[index + 1..], &name.name)
                    {
                        // Never read: work it out for its effects, with no variable.
                        self.eval(value, None);
                        continue;
                    }

                    let handed = self.temps_mark();
                    // A name `set` later needs room for whatever it is set to.
                    let set_later = usage::statements_set(&statements[index + 1..], &name.name);

                    // A whole number that is never changed is kept in the
                    // smallest C type that holds every value it can be: any
                    // its value can be, and once its check has run, only
                    // those its `Range` allows too.
                    let never_set = !set_later && ty == Type::Int;
                    let first = (ty == Type::Int).then(|| self.range_of(value)).flatten();
                    let given = first.filter(|_| never_set);
                    let declared = (ty == Type::Int)
                        .then(|| self.declared_let_range(constraints))
                        .flatten();

                    let checked = match (given, declared) {
                        (Some(given), Some(declared)) => given.within(declared).or(Some(given)),
                        (given, declared) => given.or(declared),
                    };

                    // One that's set is kept as a `croft_int`, and holds
                    // what its `Range` allows once each check has run.
                    let width = (never_set)
                        .then(|| checked.map(|checked| width_for(checked.low, checked.high)))
                        .flatten();

                    // Every value it can be before its check fits that type.
                    let fits = given.zip(width).is_some_and(|(given, width)| {
                        let (low, high) = width_holds(width);
                        given.is_inside(Span::new(low, high))
                    });

                    if let (Some(checked), Some(width), true) = (checked, width, fits) {
                        let c = self.value(value, &ty);

                        // A whole `croft_int` made just now in a temporary,
                        // such as a call's result, becomes the name itself.
                        let variable = match width == "croft_int" && self.handed_since(handed, &c) {
                            true => c,
                            false => {
                                let variable = self.raw_variable(&c_local(&name.name), width);
                                self.line(format!("{variable} = {c};"));
                                variable
                            }
                        };

                        self.gen.note_number_size(name.span, width);
                        self.bind(&name.name, variable.clone(), ty);
                        self.note_written_range(&variable, declared);
                        self.note_range(&variable, given.unwrap_or(checked));
                        self.check_let_given(&name.name, given);
                        self.note_range(&variable, checked);
                        continue;
                    }

                    // One that may be wider before its check is checked
                    // while it's still a whole `croft_int`, and only then
                    // kept in its narrower type.
                    if let (Some(checked), Some(width)) = (checked, width) {
                        if width != "croft_int" {
                            let c = self.value(value, &ty);
                            let whole = match is_plain_read(&c) {
                                true => c,
                                false => {
                                    let temp = self.temp(&ty);
                                    self.line(format!("{temp} = {c};"));
                                    temp
                                }
                            };

                            self.bind(&name.name, whole.clone(), ty.clone());
                            self.check_let(&name.name);

                            let variable = self.raw_variable(&c_local(&name.name), width);
                            self.line(format!("{variable} = {whole};"));
                            self.gen.note_number_size(name.span, width);
                            self.bind(&name.name, variable.clone(), ty);
                            self.note_written_range(&variable, declared);
                            self.note_range(&variable, checked);
                            continue;
                        }
                    }

                    let (c, ty) = if set_later {
                        // Kept in its inferred size, the widest value `set`
                        // gives it, or in what its `Length` gives it.
                        let rest = &statements[index + 1..];
                        let ty = self.set_let_type(name, value, rest, &ty, constraints);

                        // The `let` the body gives back is made straight in
                        // the function's result, when it has its C type.
                        if result_let == Some(index) && self.fits_result(&ty) {
                            self.result_let = Some(name.name.clone());
                            self.value_into("(*out)", value, &ty);
                            (self.gen).note_let_size(
                                &self.context,
                                name.span,
                                &ty,
                                constraints,
                                true,
                            );
                            self.bind(&name.name, "(*out)".to_string(), ty);
                            self.note_let_fewest(&name.name, value, constraints, rest);
                            self.check_let(&name.name);
                            continue;
                        }

                        let c = match self.gen.settling.get() {
                            true => self.measured_first(&name.name, value, &ty),
                            false => self.value(value, &ty),
                        };

                        // What it holds changes, so nothing may borrow from it.
                        self.stable.remove(&c);

                        (c, ty)
                    } else {
                        // One whose written type sizes what it holds is made
                        // in that type, as a field is.
                        if written.is_some() {
                            (self.value(value, &ty), ty.clone())
                        } else {
                            let (c, bounded) = self.eval(value, Some(&ty));
                            let kept = self.gen.keep_bound(&bounded, &ty);
                            let kept = self.within_written_length(kept, &ty, constraints);
                            (self.convert(c, &bounded, &kept), kept)
                        }
                    };

                    (self.gen).note_let_size(&self.context, name.span, &ty, constraints, set_later);

                    // A temporary made just now for this value becomes the
                    // name itself, rather than being copied into another, and
                    // a large value that stays as it is shares its place.
                    let fresh = self.handed_since(handed, &c)
                        || (!set_later && self.shares_place(value, &c, &ty));

                    let held = match fresh {
                        true => c,
                        false => {
                            let variable = self.variable(&c_local(&name.name), &ty);
                            let advice = format!(
                                "Use `{}` itself, or give it a smaller `Length`",
                                value.text()
                            );

                            self.advising(None, advice, |writer| {
                                writer.copy_whole(&variable, &c, &ty)
                            });

                            variable
                        }
                    };

                    self.note_static_let(&held, &name.name, name.span);
                    self.bind(&name.name, held, ty);

                    let rest = &statements[index + 1..];
                    self.note_let_fewest(&name.name, value, constraints, rest);
                    self.check_let_given(&name.name, first);

                    // A whole `croft_int` may hold only what its `Range`
                    // allows once it's checked. One that's set is checked
                    // again straight after each `set`, before anything
                    // reads it, so its `Range` holds wherever it's read.
                    let kept = self.lookup(&name.name).map(|(c, _)| c);

                    // The function's own result is left out: an early return
                    // writes other values into it.
                    let kept = kept.filter(|c| c != "(*out)" && is_plain_read(c));

                    if let Some(c) = &kept {
                        self.note_written_range(c, declared);
                    }

                    if let (Some(checked), Some(c)) = (checked, kept) {
                        self.note_range(&c, checked);
                    }
                }
                Statement::Set(name, value) => {
                    if self.measured_set(&name.name, value) {
                        continue;
                    }

                    let (target, ty) = self.set_target(&name.name);

                    let own = self
                        .own
                        .as_ref()
                        .filter(|_| self.lookup(&name.name).is_none())
                        .map(|own| {
                            (
                                own.prefix.trim_end_matches('.').to_string(),
                                own.owner.clone(),
                            )
                        });

                    let kept_in_own_size = (own.as_ref())
                        .and_then(|(_, owner)| owner.as_ref())
                        .and_then(|owner| self.gen.own_size(owner, &name.name));

                    // Adding to the list, set, map, string or `Bytes` being set needs no copy of it.
                    let place_type = match &kept_in_own_size {
                        Some(kept) if !is_text_or_bytes(kept) => kept.clone(),
                        _ => ty.clone(),
                    };

                    // An aggregate's fields are checked once its command ends, and
                    // an adapter's each time they're set.
                    let is_adapter_field = own.as_ref().is_some_and(|(_, owner)| owner.is_none());

                    // A list, set, map, string or `Bytes` changed in place is still
                    // checked against its constraints.
                    let in_place = self.append_in_place(&target, &place_type, &name.name, value)
                        || self.add_item_in_place(&target, &place_type, &name.name, value)
                        || self.set_key_in_place(&target, &place_type, &name.name, value)
                        || self.set_item_in_place(&target, &place_type, &name.name, value)
                        || self.join_in_place(
                            &target,
                            (&ty, kept_in_own_size.as_ref()),
                            &name.name,
                            value,
                        );

                    if in_place {
                        if let Some((_, Some(owner))) = &own {
                            self.observe_unknown_field(owner, &name.name, value.span);
                        }

                        if own.is_none() {
                            self.check_let(&name.name);
                        }

                        if is_adapter_field {
                            self.check_adapter_field(&name.name, &target, &ty);
                        }

                        continue;
                    }

                    // A `with` or a call that may write over the `let` it reads
                    // writes straight into it, and is checked the same.
                    if own.is_none() && self.writes_straight_into(&target, &name.name, value, &ty) {
                        self.value_into(&target, value, &ty);
                        self.check_let(&name.name);
                        continue;
                    }

                    // A call that reads the `let` while it makes its result
                    // makes it apart, and it's copied over the `let`.
                    if let Some((what, advice)) = self.made_apart(&name.name, value) {
                        self.copy_what = Some(what);
                        self.copy_advice = Some(advice);
                    }

                    // The values a whole number can be given, worked out
                    // before it's changed.
                    let given = (ty == Type::Int).then(|| self.range_of(value)).flatten();

                    // Any string or `Bytes` can be written into a field of its own size.
                    let c = match &kept_in_own_size {
                        Some(Type::SizedBytes(_)) => self.eval(value, None).0,
                        Some(kept @ Type::SizedList(..)) => self.value(value, kept),
                        Some(_) => self.view(value),
                        None => self.value(value, &ty),
                    };

                    match own {
                        Some((prefix, owner)) => {
                            self.write_field(owner.as_ref(), &prefix, &name.name, &c);

                            if let Some(owner) = &owner {
                                self.observe_field(owner, &name.name, &ty, Some(value), value.span);
                            }

                            if is_adapter_field {
                                self.check_adapter_field(&name.name, &target, &ty);
                            }
                        }
                        None => {
                            self.copy_whole(&target, &c, &ty);
                            self.check_let_given(&name.name, given);
                        }
                    }
                }
                Statement::Expr(value) => match &value.kind {
                    ExprKind::If(condition, block) => self.guard(condition, block),
                    _ if is_last => {
                        result = match into {
                            Some(target) => self.value_into(target, value, want),
                            None => self.bounded_value(value, want),
                        }
                    }
                    _ => {
                        self.eval(value, None);
                    }
                },
            }
        }

        for c in held {
            self.stable.remove(&c);
        }

        // What the `let` kept in the result holds is what the function
        // gives back.
        if let Some(name) = result_let.and_then(|_| self.result_let.take()) {
            if let Some((_, ty)) = self.lookup(&name) {
                self.note_result("(*out)", &ty);
            }
        }

        (self.at, self.copy_advice, self.copy_what) = outer_at;
        self.changing.pop();

        if keeps_nothing {
            self.changing = around;
        }

        self.growing = outer;
        self.pop_scope();

        // A block that ends in a step, not a value, gives back `Unit`: as a
        // successful result, when one is wanted.
        if let Some(target) = into {
            if result != target {
                self.store(target, result, &Type::Unit, want);
            }

            return target.to_string();
        }

        result
    }

    /// Marks each `let` name `value` reads, which nothing from here to the
    /// end of this block or any block around it `set`s, as staying put, and
    /// gives back their C names. A `let` made from `value` is kept no longer
    /// than that, so parts split or sliced from their strings borrow from
    /// them rather than being copied.
    fn hold_still(&mut self, value: &Expr) -> Vec<String> {
        let mut names: Vec<&String> = self.scopes.iter().flat_map(HashMap::keys).collect();
        names.sort();
        names.dedup();

        let read: Vec<String> = (names.into_iter())
            .filter(|name| usage::uses(value, name))
            .filter(|name| !self.changing.iter().any(|set| set.contains(*name)))
            .cloned()
            .collect();

        let mut held = Vec::new();

        for name in read {
            let Some((c, _)) = self.lookup(&name) else {
                continue;
            };

            let is_variable = c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_');

            if is_variable && self.stable.insert(c.clone()) {
                held.push(c);
            }
        }

        held
    }

    /// Checks a `let` name against the constraints its `let` wrote, once it
    /// has its first value and after each `set`, with the arguments worked
    /// out when it was named.
    fn check_let(&mut self, name: &str) {
        self.check_let_given(name, None);
    }

    /// `check_let`, for a whole number just given a value that can only be
    /// one of `given`, when that's known: a `Range` with constant ends that
    /// holds every one of them can't fail, so it isn't checked.
    fn check_let_given(&mut self, name: &str, given: Option<Span>) {
        let Some(constraints) = self.let_constraints.get(name).cloned() else {
            return;
        };

        let Some((value, ty)) = self.lookup(name) else {
            return;
        };

        let held = self.let_arguments.get(name).cloned().unwrap_or_default();
        let what = self.let_label(name);

        for (index, constraint) in constraints.iter().enumerate() {
            let holds = given.is_some_and(|given| {
                let plain = !constraint.each
                    && constraint.error.is_none()
                    && self.find_constraint(constraint).is_none();

                (plain && ty == Type::Int)
                    .then(|| self.declared_let_range(std::slice::from_ref(constraint)))
                    .flatten()
                    .is_some_and(|range| given.is_inside(range))
            });

            if holds {
                continue;
            }

            let arguments = held.get(index).map_or(&[][..], Vec::as_slice);
            self.check_constraint_with(&value, &ty, constraint, arguments, &what);
        }

        if let Some(written) = self.let_types.get(name).cloned() {
            self.check_contents(&value, &ty, &written, &what);
        }
    }

    /// Checks an adapter's field `name`, just given `value` of type `ty`,
    /// against the constraints it was declared with.
    fn check_adapter_field(&mut self, name: &str, value: &str, ty: &Type) {
        let Some(own) = self.own.as_ref() else { return };
        let Some(constraints) = own.constraints.get(name).cloned() else {
            return;
        };

        let what = format!("{}: {name}", own.label);

        for constraint in &constraints {
            self.check_constraint(value, ty, constraint, &what);
        }
    }

    /// What the checks of the result call the function: `grow`, or
    /// `Screen.fill` for an adapter's operation.
    pub(super) fn result_label(&self) -> &str {
        self.result_label.as_deref().unwrap_or(&self.label)
    }

    /// How a message names the `let` name `name`: `Build: let items`.
    pub(super) fn let_label(&self, name: &str) -> String {
        if self.label.is_empty() {
            return format!("let {name}");
        }

        format!("{}: let {name}", self.label)
    }

    /// What `set name` changes: an own field, or a service's `let` name.
    fn set_target(&self, name: &str) -> (String, Type) {
        if let Some((c, ty)) = self.lookup(name) {
            return (c, ty);
        }

        let own = self.own.as_ref();

        let ty = own
            .and_then(|own| own.fields.iter().find(|(f, _)| f == name))
            .map_or(Type::Unknown, |(_, ty)| ty.clone());

        (self.local_or_field(name), ty)
    }

    /// The arguments of `value` when it calls the built-in method `method` on
    /// `name`, the name being set, read as a whole value of type `ty`.
    pub(super) fn method_on_itself<'e>(
        &self,
        value: &'e Expr,
        name: &str,
        method: &str,
        ty: &Type,
    ) -> Option<&'e [Argument]> {
        let ExprKind::Call(callee, arguments) = &value.kind else {
            return None;
        };

        let ExprKind::Field(receiver, called) = &callee.kind else {
            return None;
        };

        let is_method = matches!(self.gen.facts.meaning(value.id), Some(Meaning::Method));
        let is_itself = matches!(&receiver.kind, ExprKind::Name(read) if read == name);

        if !is_method || called.name != method || !is_itself {
            return None;
        }

        if self.type_of(receiver, None) != *ty {
            return None;
        }

        Some(arguments)
    }

    /// A guard: when the block gives back a value, the function returns it;
    /// when it only takes steps, the function carries on after it.
    pub fn guard(&mut self, condition: &Expr, block: &Expr) {
        let condition = self.value(condition, &Type::Bool);

        let ExprKind::Block(statements) = &block.kind else {
            return;
        };

        self.open(format!("if ({condition})"));

        if self.is_steps(statements) {
            self.block(statements, &Type::Unit);
        } else if let Returns::Value(result) = &self.returns {
            // The value is written straight into the result, and once the
            // function has returned, its temporaries can be used again.
            let result = result.clone();
            let mark = self.temps_mark();
            self.block_into(statements, "(*out)", &result);
            self.check_result("(*out)", &result);
            self.line("return;");
            self.release_since(mark);
        } else if self.factory {
            // A factory makes the aggregate it gives back early where it
            // makes the one at the end, and ends the same way.
            let made = Type::Named(croft_analysis::types::Resolved {
                context: self.context.clone(),
                name: self.aggregate.clone().unwrap_or_default(),
                kind: croft_analysis::symbols::SymbolKind::Aggregate,
            });

            let mark = self.temps_mark();
            self.block_into(statements, "(*p_made)", &made);
            self.give_back_this_made();
            self.line("return;");
            self.release_since(mark);
        } else {
            let value = self.block(statements, &Type::Unit);
            self.give_back(value);
        }

        self.close();
    }

    /// Checks `value`, the value of type `ty` the function gives back,
    /// against its result's constraints, when it has any.
    pub fn check_result(&mut self, value: &str, ty: &Type) {
        let Some(check) = self.result_check.clone() else {
            return;
        };

        let passed = self.pass(value.to_string(), ty);
        self.line(format!("{check}({passed});"));
    }

    /// Whether a block ends in a step, such as an `if`, a loop or an `emit`,
    /// rather than a value.
    fn is_steps(&self, statements: &[Statement]) -> bool {
        match statements.last() {
            Some(Statement::Expr(value)) => {
                matches!(
                    value.kind,
                    ExprKind::If(..) | ExprKind::Loop(..) | ExprKind::Break | ExprKind::Emit(..)
                ) || self.type_of(value, None) == Type::Unit
            }
            _ => true,
        }
    }

    /// The value of `value` for a place of type `want`, keeping the bounds
    /// of its strings: whoever takes it copies it to the size it needs.
    pub fn bounded_value(&mut self, value: &Expr, want: &Type) -> String {
        let (c, ty) = self.eval(value, Some(want));
        let kept = self.gen.keep_bound(&ty, want);

        self.convert(c, &ty, &kept)
    }

    /// Ends the function with a value of its result type, or one that
    /// differs only in the bounds of its strings.
    pub fn give_back(&mut self, value: String) {
        if let Returns::Value(result) = &self.returns {
            let result = result.clone();
            let from = self.bounded_type(&value, &result);
            self.copy_into("(*out)", &value, &from, &result);
        }

        self.line("return;");
    }
}

/// Whether `c` only reads a C variable or a field of one, such as `p_count`
/// or `(*p_connection).id`, so reading it twice works nothing out again.
pub(super) fn is_plain_read(c: &str) -> bool {
    let is_name = |part: &str| {
        part.starts_with(|ch: char| ch.is_ascii_alphabetic() || ch == '_')
            && part
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    };

    let (first, fields) = match c.strip_prefix("(*") {
        Some(rest) => match rest.split_once(')') {
            Some((pointer, fields)) => (pointer, fields),
            None => return false,
        },
        None => {
            let first = c.split('.').next().unwrap_or(c);
            (first, &c[first.len()..])
        }
    };

    if !is_name(first) {
        return false;
    }

    match fields.strip_prefix('.') {
        Some(fields) => fields.split('.').all(is_name),
        None => fields.is_empty(),
    }
}

/// Where `statement` is written, for an error about a copy it makes.
fn statement_span(statement: &Statement) -> croft_syntax::Span {
    match statement {
        Statement::Let { name, .. } | Statement::Set(name, _) => name.span,
        Statement::Expr(value) => value.span,
    }
}
