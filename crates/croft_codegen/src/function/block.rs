//! Blocks and their statements: `let`, `set`, guards and loops.

use std::collections::{HashMap, HashSet};

use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Argument, ConstraintUse, Expr, ExprKind, Statement, TypeExpr};

use super::range::{narrowed, Span};
use super::{has_contents_constraint, usage, Returns, Writer};
use crate::names::{c_local, c_name};
use crate::types::bounds::is_bytes;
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
                    ..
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

                    // One whose `Length` names the parameter the function's
                    // own result `Length` names is kept in the result's room.
                    let room = self.result_room(constraints, &ty);

                    // A string or `Bytes` a native gives back has no size of
                    // its own, so it's kept in the room its `Length` gives it.
                    let native_room = (room.is_none())
                        .then(|| self.native_let_room(value, constraints, &ty))
                        .flatten();

                    let ty = room.clone().or(native_room.clone()).unwrap_or(ty);

                    // Its constraints' arguments are worked out once, here,
                    // and each later check reads them as they were.
                    let held_arguments: Vec<Vec<Option<String>>> = (constraints.iter())
                        .map(|constraint| self.hold_arguments(&ty, constraint))
                        .collect();

                    // A native writing those `Bytes` is given no more room
                    // than the `Length` allows, so its count keeps to it.
                    self.bytes_room = room
                        .as_ref()
                        .filter(|_| matches!(value.kind, ExprKind::Native(..)) && is_bytes(&ty))
                        .and_then(|_| length_from_zero(constraints))
                        .and_then(|index| held_arguments[index].get(1).cloned().flatten());

                    if self.bytes_room.is_some() {
                        self.room_kept.insert(name.name.clone());
                    }

                    // What a native writes is held in the C type it's given,
                    // which can't hold more than that type's room.
                    match matches!(value.kind, ExprKind::Native(..)) {
                        true => self.native_lets.insert(name.name.clone()),
                        false => self.native_lets.remove(&name.name),
                    };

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
                                self.line(format!("{variable} = {};", narrowed(&c, width)));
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
                            self.check_let_given(&name.name, given);

                            let variable = self.raw_variable(&c_local(&name.name), width);
                            self.line(format!("{variable} = {};", narrowed(&whole, width)));
                            self.gen.note_number_size(name.span, width);
                            self.bind(&name.name, variable.clone(), ty);
                            self.note_written_range(&variable, declared);
                            self.note_range(&variable, checked);
                            continue;
                        }
                    }

                    // One that's `set` later is kept in the narrow type
                    // its `Range` gives it too, when that's narrower than a
                    // `croft_int`. Each value it's given is checked while
                    // it's still a whole `croft_int`, and only then narrowed.
                    let narrow = (set_later && ty == Type::Int && !self.task)
                        .then_some(declared)
                        .flatten()
                        .filter(|_| result_let != Some(index))
                        .map(|declared| (declared, width_for(declared.low, declared.high)))
                        .filter(|(_, width)| *width != "croft_int");

                    if let Some((declared, width)) = narrow {
                        let variable = self.raw_variable(&c_local(&name.name), width);
                        self.narrow_lets.insert(variable.clone(), width);
                        self.give_narrow_let(&name.name, &variable, value, first);
                        self.gen.note_number_size(name.span, width);
                        self.bind(&name.name, variable.clone(), ty);
                        self.note_written_range(&variable, Some(declared));
                        self.note_range(&variable, declared);
                        continue;
                    }

                    // One given back only as the result's value is made in
                    // the result itself.
                    let in_result = (!set_later)
                        .then(|| {
                            self.kept_in_result(is_body, &name.name, &ty, &statements[index + 1..])
                        })
                        .flatten();

                    let (c, ty) = if set_later {
                        // Kept in its inferred size, the widest value `set`
                        // gives it, or in what its `Length` gives it.
                        let rest = &statements[index + 1..];
                        let ty = match &room {
                            Some(room) => room.clone(),
                            None => self.set_let_type(name, value, rest, &ty, constraints),
                        };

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
                        if let Some(place) = in_result.clone() {
                            // Given back only as the result's value, it's
                            // made there and never copied.
                            self.value_into(&place, value, &ty);
                            self.kept_value = Some(place.clone());
                            (place, ty.clone())
                        } else if written.is_some() || room.is_some() || native_room.is_some() {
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
                    let fresh = in_result.is_some()
                        || self.handed_since(handed, &c)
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
                    // A module's `let mut` is a global, set whole and
                    // checked against its constraints each time.
                    if let Some(found) = self.gen.facts.module_sets.get(&value.id).cloned() {
                        self.set_module_let(&found, value);
                        continue;
                    }

                    if self.measured_set(&name.name, value) {
                        continue;
                    }

                    let (target, ty) = self.set_target(&name.name);

                    if self.narrow_lets.contains_key(&target) {
                        let given = self.range_of(value);
                        self.give_narrow_let(&name.name, &target, value, given);
                        continue;
                    }

                    // A list, set, map, string or `Bytes` changed in place is still
                    // checked against its constraints.
                    let in_place = self.append_in_place(&target, &ty, &name.name, value)
                        || self.add_item_in_place(&target, &ty, &name.name, value)
                        || self.set_key_in_place(&target, &ty, &name.name, value)
                        || self.set_item_in_place(&target, &ty, &name.name, value)
                        || self.join_in_place(&target, &ty, &name.name, value);

                    if in_place {
                        self.check_let(&name.name);
                        continue;
                    }

                    // A `with` or a call that may write over the `let` it reads
                    // writes straight into it, and is checked the same.
                    if self.writes_straight_into(&target, &name.name, value, &ty) {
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

                    let c = self.value(value, &ty);

                    self.copy_whole(&target, &c, &ty);
                    self.check_let_given(&name.name, given);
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

            // Its `set`s aren't followed, so the numbers it can be aren't known.
            if matches!(self.returns, Returns::Value(Type::Int)) {
                self.given_back = Some(None);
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
        let Some((value, ty)) = self.lookup(name) else {
            return;
        };

        self.check_let_value(name, &value, &ty, given);
    }

    /// Gives `variable`, the narrow C variable of the whole-number `let`
    /// `name`, the value `value`, which can only be one of `given` when
    /// that's known. A value its `Range` may not hold is worked out into a
    /// whole `croft_int` and checked there first, since narrowing it before
    /// its check would cut it down to a number that looks inside the
    /// `Range`. One its `Range` holds goes straight in.
    fn give_narrow_let(&mut self, name: &str, variable: &str, value: &Expr, given: Option<Span>) {
        let width = self
            .narrow_lets
            .get(variable)
            .copied()
            .unwrap_or("croft_int");
        let declared = self.let_constraints.get(name).cloned().unwrap_or_default();
        let declared = self.declared_let_range(&declared);
        let c = self.value(value, &Type::Int);

        let fits = given
            .zip(declared)
            .is_some_and(|(given, declared)| given.is_inside(declared));

        if fits {
            self.check_let_value(name, &c, &Type::Int, given);
            self.line(format!("{variable} = {};", narrowed(&c, width)));
            return;
        }

        let whole = match is_plain_read(&c) {
            true => c,
            false => {
                let temp = self.temp(&Type::Int);
                self.line(format!("{temp} = {c};"));
                temp
            }
        };

        self.check_let_value(name, &whole, &Type::Int, given);
        self.line(format!("{variable} = {};", narrowed(&whole, width)));
    }

    /// `check_let_given` for `value`, the C of the value the `let` `name`
    /// of type `ty` is being given.
    fn check_let_value(&mut self, name: &str, value: &str, ty: &Type, given: Option<Span>) {
        let Some(constraints) = self.let_constraints.get(name).cloned() else {
            return;
        };

        let (value, ty) = (value.to_string(), ty.clone());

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

            // A native's room kept it to its `Length` already, or the C
            // type a native wrote it in can't hold more.
            let kept = (self.room_kept.contains(name)
                && length_from_zero(&constraints) == Some(index))
                || (self.native_lets.contains(name) && self.type_keeps(&ty, constraint));

            if holds || kept {
                continue;
            }

            let arguments = held.get(index).map_or(&[][..], Vec::as_slice);

            // What's known of the value lets the check leave out an end it
            // can't break, and compare in an `int` when it fits one.
            self.checking_range = given.filter(|_| ty == Type::Int);
            self.check_constraint_with(&value, &ty, constraint, arguments, &what);
            self.checking_range = None;
        }

        if let Some(written) = self.let_types.get(name).cloned() {
            let native = self.native_lets.contains(name);
            self.check_contents_of(&value, &ty, &written, &what, native);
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

    /// `name = value` for the module `let mut` `found`: its global gets the
    /// value, which is then checked against its constraints.
    fn set_module_let(&mut self, found: &Resolved, value: &Expr) {
        let context = &self.gen.program.contexts[&found.context];

        let Some(decl) = (context.consts.iter()).find(|c| c.name.name == found.name) else {
            return;
        };

        let ty = self.gen.constant_type(found);
        let target = c_name(found);
        let written = self.gen.model.lower_type(&found.context, None, &decl.ty);

        // Named as its starting value's check names it: `shelf.items`.
        let label = format!("{}.{}", found.context, found.name);
        let length = self.place_length(&label, &decl.constraints, &written);
        let assigned = self.growing_into(length, |writer| writer.value(value, &ty));

        self.line(format!("{target} = {assigned};"));

        let target = self.typed(target, &ty);

        for constraint in &decl.constraints {
            self.check_constraint(&target, &ty, constraint, &label);
        }
    }

    /// What `name = ...` changes: a `let mut` name.
    fn set_target(&self, name: &str) -> (String, Type) {
        self.lookup(name)
            .unwrap_or_else(|| (name.to_string(), Type::Unknown))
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
            self.check_result("(*out)", &result, last_value(statements));
            self.line("return;");
            self.release_since(mark);
        } else {
            let value = self.block(statements, &Type::Unit);
            self.give_back(value);
        }

        self.close();
    }

    /// Checks `value`, the value of type `ty` the function gives back,
    /// against its result's constraints, when it has any. `given` is the
    /// expression it was worked out from, when there's one: a value
    /// `croft check` worked out and found keeps them all, such as `WIDTH -
    /// 8` for `Range(0, 255)`, needs no check while the program runs.
    pub fn check_result(&mut self, value: &str, ty: &Type, given: Option<&Expr>) {
        let Some(check) = self.result_check.clone() else {
            return;
        };

        if given.is_some_and(|given| self.keeps_result(given)) {
            return;
        }

        let passed = self.pass(value.to_string(), ty);

        // When every constraint is a `Range` with constant ends and the
        // numbers given back so far are known, the result is checked here
        // against just the ends they can go past, as an `int` when they all
        // fit one, and not at all when they're all inside.
        if let (Some(ranges), Some(Some(known))) = (self.result_ranges(ty), self.given_back) {
            let what = self.result_what.clone();

            for (range, written) in ranges {
                if known.is_inside(range) {
                    continue;
                }

                self.check_known_range(&passed, range, known, &written, &what);
            }

            return;
        }

        self.line(format!("{check}({passed});"));
    }

    /// Each of the result's constraints as the values it allows, with how
    /// it's written, when the result is a whole number and every one is the
    /// built-in `Range` with constant ends.
    fn result_ranges(&self, ty: &Type) -> Option<Vec<(Span, String)>> {
        let (owner, constraints) = self.result_kept.as_ref()?;

        if *ty != Type::Int {
            return None;
        }

        (constraints.iter())
            .map(|constraint| {
                let range = self.gen.constant_range(&owner.context, constraint)?;

                Some((range, constraint.text()))
            })
            .collect()
    }

    /// Whether `croft check` worked out `given`, a value the function gives
    /// back, and found it keeps every constraint on the result.
    fn keeps_result(&self, given: &Expr) -> bool {
        let Some((owner, constraints)) = &self.result_kept else {
            return false;
        };

        (constraints.iter())
            .all(|used| (self.gen.model).known_to_keep(&self.context, given, owner, used))
    }

    /// Whether a block ends in a step, such as an `if` or a loop,
    /// rather than a value.
    fn is_steps(&self, statements: &[Statement]) -> bool {
        match statements.last() {
            Some(Statement::Expr(value)) => {
                matches!(
                    value.kind,
                    ExprKind::If(..) | ExprKind::Loop(..) | ExprKind::Break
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

/// The result's constraints, written on `owner`, that a value given back
/// can be known to keep, for `Writer::result_kept`: none when there are
/// none, or when the result's type has constraints of its own inside, such
/// as `List<Int & Range(0, 9)>`, which are always checked.
pub fn kept_result(
    owner: &Resolved,
    constraints: &[ConstraintUse],
    written: Option<&TypeExpr>,
) -> Option<(Resolved, Vec<ConstraintUse>)> {
    if constraints.is_empty() || written.is_some_and(has_contents_constraint) {
        return None;
    }

    Some((owner.clone(), constraints.to_vec()))
}

/// The value a body or block gives back, as written: its last line, inside
/// any blocks it's in. A block ending in a step, a `let` or a guard gives
/// none.
pub fn given_back(value: &Expr) -> Option<&Expr> {
    match &value.kind {
        ExprKind::Block(statements) => last_value(statements),
        ExprKind::If(..) | ExprKind::Loop(..) | ExprKind::Break => None,
        _ => Some(value),
    }
}

/// The value the block of `statements` gives back, as `given_back` says.
fn last_value(statements: &[Statement]) -> Option<&Expr> {
    match statements.last() {
        Some(Statement::Expr(value)) => given_back(value),
        _ => None,
    }
}

/// Where `statement` is written, for an error about a copy it makes.
fn statement_span(statement: &Statement) -> croft_syntax::Span {
    match statement {
        Statement::Let { name, .. } | Statement::Set(name, _) => name.span,
        Statement::Expr(value) => value.span,
    }
}

/// Where `constraints` has a `Length` from 0, such as `Length(0, most)`,
/// the place of that `Length` among them.
fn length_from_zero(constraints: &[ConstraintUse]) -> Option<usize> {
    constraints.iter().position(|constraint| {
        !constraint.each
            && constraint.name.text() == "Length"
            && constraint.arguments.len() == 2
            && matches!(constraint.arguments[0].kind, ExprKind::Int(0))
    })
}
