//! Blocks and their statements: `let`, `set`, guards and loops.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::Type;
use croft_syntax::ast::{ConstraintUse, Expr, ExprKind, Statement};

use super::{usage, LetLength, Returns, Writer};
use crate::names::c_string;
use crate::types::bounds::unbounded;
use crate::types::constant::evaluate;
use crate::types::width::width_for;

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

        // A block inside a value keeps the `Length` of the `let` that value
        // is for, until a statement of its own gives a `let` its value.
        let outer = self.growing.clone();

        for (index, statement) in statements.iter().enumerate() {
            let is_last = index + 1 == statements.len();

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
                Statement::Set(name, _) => self.set_let_length(&name.name),
                Statement::Expr(_) => outer.clone(),
            };

            match statement {
                Statement::Let {
                    name,
                    constraints,
                    value,
                    ..
                } => {
                    let ty = self.gen.facts.kept_as(value.id).clone();

                    self.let_constraints
                        .insert(name.name.clone(), constraints.clone());

                    if constraints.is_empty()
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
                    // smallest C type that holds every value it can be.
                    let range = (!set_later && ty == Type::Int)
                        .then(|| self.range_of(value))
                        .flatten();

                    if let Some(range) = range {
                        let c = self.value(value, &ty);
                        let width = width_for(range.low, range.high);
                        let variable = self.raw_variable(&format!("v_{}", name.name), width);

                        self.line(format!("{variable} = {c};"));
                        self.note_range(&variable, range);
                        self.bind(&name.name, variable, ty);
                        self.check_let(&name.name);
                        continue;
                    }

                    let (c, ty) = if set_later {
                        let c = self.value(value, &ty);

                        // What it holds changes, so nothing may borrow from it.
                        self.stable.remove(&c);

                        (c, ty)
                    } else {
                        let (c, bounded) = self.eval(value, Some(&ty));
                        let kept = self.gen.keep_bound(&bounded, &ty);
                        (self.convert(c, &bounded, &kept), kept)
                    };

                    // A temporary made just now for this value becomes the
                    // name itself, rather than being copied into another.
                    let fresh = self.handed_since(handed, &c);

                    if fresh {
                        self.bind(&name.name, c, ty);
                        self.check_let(&name.name);
                        continue;
                    }

                    let variable = self.variable(&format!("v_{}", name.name), &ty);
                    self.line(format!("{variable} = {c};"));
                    self.bind(&name.name, variable, ty);
                    self.check_let(&name.name);
                }
                Statement::Set(name, value) => {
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

                    // Adding to the list being set needs no copy of it.
                    let place_type = match &kept_in_own_size {
                        Some(kept @ Type::SizedList(..)) => kept.clone(),
                        _ => ty.clone(),
                    };

                    // A `let` added to in place is still checked against its constraints.
                    if self.append_in_place(&target, &place_type, &name.name, value) {
                        if own.is_none() {
                            self.check_let(&name.name);
                        }

                        continue;
                    }

                    // Any string or `Bytes` can be written into a field of its own size.
                    let c = match &kept_in_own_size {
                        Some(Type::SizedBytes(_)) => self.eval(value, None).0,
                        Some(kept @ Type::SizedList(..)) => self.value(value, kept),
                        Some(_) => self.view(value),
                        None => self.value(value, &ty),
                    };

                    match own {
                        Some((prefix, owner)) => {
                            self.write_field(owner.as_ref(), &prefix, &name.name, &c)
                        }
                        None => {
                            self.line(format!("{target} = {c};"));
                            self.check_let(&name.name);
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

    /// Checks a `let` name against the constraints its `let` wrote, once it
    /// has its first value and after each `set`, when checks are on.
    fn check_let(&mut self, name: &str) {
        let Some(constraints) = self.let_constraints.get(name).cloned() else {
            return;
        };

        let Some((value, ty)) = self.lookup(name) else {
            return;
        };

        let what = self.let_label(name);

        for constraint in &constraints {
            self.check_constraint(&value, &ty, constraint, &what);
        }
    }

    /// How a message names the `let` name `name`: `Build: let items`.
    fn let_label(&self, name: &str) -> String {
        if self.label.is_empty() {
            return format!("let {name}");
        }

        format!("{}: let {name}", self.label)
    }

    /// The `Length` of the `let` name that `set name` changes, when it is
    /// one and not an own field.
    fn set_let_length(&self, name: &str) -> Option<LetLength> {
        let (_, ty) = self.lookup(name)?;
        let constraints = self.let_constraints.get(name)?;

        self.let_length(name, constraints, &ty)
    }

    /// The built-in `Length` among the constraints a `let` name of type
    /// `ty` wrote, when it is on the name itself and its most is known now.
    fn let_length(
        &self,
        name: &str,
        constraints: &[ConstraintUse],
        ty: &Type,
    ) -> Option<LetLength> {
        let aggregate = self.aggregate.as_deref();

        let length = constraints.iter().find(|constraint| {
            let declared = (self.gen.model)
                .resolve(&self.context, aggregate, &constraint.name)
                .is_some_and(|found| found.kind == SymbolKind::Constraint);

            !constraint.each && !declared && constraint.name.text() == "Length"
        })?;

        let (program, model) = (self.gen.program, &self.gen.model);
        let most = evaluate(program, model, &self.context, length.arguments.last()?)?;

        let message = format!("{} must satisfy {}", self.let_label(name), length.text());

        Some(LetLength {
            ty: ty.clone(),
            most,
            message: c_string(&message),
        })
    }

    /// The C string a list, set or map of type `ty` with room for
    /// `capacity` items stops a checked build with when it is full and
    /// grows: the `Length` of the `let` being given it as its value, when
    /// that is broken by one item more, or `plain`.
    pub fn full_message(&self, ty: &Type, capacity: i64, plain: &str) -> String {
        let broken = (self.growing.as_ref())
            .filter(|length| unbounded(&length.ty) == unbounded(ty) && length.most <= capacity);

        match broken {
            Some(length) => length.message.clone(),
            None => c_string(plain),
        }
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
            self.line("return;");
            self.release_since(mark);
        } else {
            let value = self.block(statements, &Type::Unit);
            self.give_back(value);
        }

        self.close();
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
