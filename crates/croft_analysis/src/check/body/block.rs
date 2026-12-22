//! Blocks and their statements: `let`, `set`, guards, loops and `break`.

use croft_syntax::ast::{ConstraintUse, Expr, ExprKind, Identifier, Statement, TypeExpr};

use super::let_constraints::only_adds_to;
use super::repeat::{never_ends, statement_span};
use super::BodyChecker;
use crate::check::known::Known;
use crate::facts::Meaning;
use crate::types::{Resolved, Type};

/// What's said about the first line after a `loop` that never ends.
const NEVER_REACHED: &str = "this line is never reached, since the `loop` before it never ends: \
                             give the loop a `break`, or take this line out";

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// A block's type is its last line's, or `Unit` when that line is a step.
    pub(super) fn block(&mut self, statements: &[Statement], expected: Option<&Type>) -> Type {
        super::known_constraints::changed_names(statements, &mut self.changed);

        self.nested(|body| {
            let mut result = Type::Unit;
            let mut after_endless_loop = false;

            for (index, statement) in statements.iter().enumerate() {
                let is_last = index + 1 == statements.len();

                // Only the first line after a `loop` that never ends is
                // reported, since the rest goes with it.
                if after_endless_loop {
                    body.error(NEVER_REACHED, statement_span(statement));
                    after_endless_loop = false;
                }

                if let Statement::Expr(value) = statement {
                    after_endless_loop = !is_last && never_ends(value);
                }

                result = match statement {
                    Statement::Let {
                        mutable,
                        name,
                        ty,
                        constraints,
                        value,
                    } => {
                        let rest = &statements[index + 1..];
                        body.check_let((name, *mutable), ty.as_ref(), constraints, value, rest)
                    }
                    Statement::Set(name, value) => body.check_set(name, value),
                    Statement::Expr(value) => body.check_line(value, is_last, expected),
                };
            }

            result
        })
    }

    /// `let`: names a value, with the type written or the value's own, and
    /// the constraints it must keep. Only a `let mut` can be assigned; `rest`
    /// is the block after it, where those assignments are.
    pub(super) fn check_let(
        &mut self,
        (name, mutable): (&Identifier, bool),
        written: Option<&TypeExpr>,
        constraints: &[ConstraintUse],
        value: &Expr,
        rest: &[Statement],
    ) -> Type {
        if self.local(&name.name).is_some() {
            self.error(
                format!("`{}` is already named in this body", name.name),
                name.span,
            );
        }

        let ty = match written {
            Some(written) => {
                let wanted = self.lower_written(written);
                let found = self.expect(value, &wanted);

                if found != wanted {
                    self.checker.facts.wanted.insert(value.id, wanted.clone());
                }

                wanted
            }
            None => self.expr(value, None),
        };

        let settable = mutable;
        let changed = settable && self.changed.contains(&name.name);
        let known = self.known_local_value(value);
        let range = (!changed && ty == Type::Int)
            .then(|| self.let_range(value, constraints))
            .flatten();

        self.check_let_constraints(name, &ty, constraints, value, known.as_ref());

        if let Some(written) = written {
            self.check_known_let_contents(&name.name, written, value);
        }

        if changed {
            self.require_empty_type(name, written, value);
            self.require_length(name, written, &ty, constraints);
        }

        // A set doesn't grow when it is given an item it already holds.
        let grows_from = (changed && matches!(ty, Type::List(_)) && only_adds_to(rest, &name.name))
            .then(|| known.as_ref().and_then(Known::length))
            .flatten()
            .and_then(|length| match length {
                Known::Number { units, .. } => Some(units),
                _ => None,
            });

        self.check_hides_module_let(&name.name, name.span, "`let`");
        self.bind(&name.name, ty, settable, Some(name.span));

        let Some(local) = self
            .locals
            .last_mut()
            .and_then(|scope| scope.get_mut(&name.name))
        else {
            return Type::Unit;
        };

        local.constraints = constraints.to_vec();
        local.grows_from = grows_from;

        // A service's `let` can be changed with `set`, so its value is only
        // known when nothing in the body changes it.
        if !changed {
            local.known = known;
            local.range = range;
        }

        Type::Unit
    }

    /// `name = value` changes a `let mut` name or a module's `let mut`, and
    /// nothing else.
    pub(super) fn check_set(&mut self, name: &Identifier, value: &Expr) -> Type {
        let target = match self.local(&name.name) {
            Some(local) if local.settable => {
                let (ty, defined) = (local.ty.clone(), local.defined);
                self.note_local(&name.name, &ty, name.span, defined);
                Ok(ty)
            }
            Some(_) => Err(format!(
                "`{}` is a `let`, so it can't be assigned: write `let mut {}` where it's named",
                name.name, name.name
            )),
            None => self.module_let(name).map(|(found, ty)| {
                self.checker.facts.module_sets.insert(value.id, found);
                ty
            }),
        };

        match target {
            Ok(ty) => {
                self.expect(value, &ty);
                self.check_set_constraints(name, value);
            }
            Err(message) => {
                self.error(message, name.span);
                self.expr(value, None);
            }
        }

        Type::Unit
    }

    /// The type of the module `let mut` that `name` names, for assigning to
    /// it, or what to say when it names something that can't be assigned.
    fn module_let(&mut self, name: &Identifier) -> Result<(Resolved, Type), String> {
        let path = croft_syntax::ast::Path {
            segments: vec![name.clone()],
        };

        let Some(found) = self.checker.resolve(&self.scope, &path) else {
            return Err(format!("can't find `{}` here", name.name));
        };

        let scope = self.checker.scope_of(&found);
        let constant = (scope.context.consts.iter()).find(|c| c.name.name == found.name);

        match constant {
            Some(constant) if constant.mutable => {
                let ty = self.checker.lower_type(&scope, &constant.ty);
                Ok((found, ty))
            }
            _ => Err(format!(
                "`{}` is {}, so it can't be assigned: only a `let mut` can",
                name.name,
                found.kind.describe()
            )),
        }
    }

    /// One line of a block. A `Result` must be handled unless it is the result.
    pub(super) fn check_line(
        &mut self,
        value: &Expr,
        is_last: bool,
        expected: Option<&Type>,
    ) -> Type {
        if let ExprKind::If(condition, block) = &value.kind {
            self.check_guard(condition, block);
            return Type::Unit;
        }

        let ty = self.expr(value, if is_last { expected } else { None });
        if matches!(ty, Type::Result(..)) && !is_last && !self.is_debug(value) {
            let message = "this `Result` isn't handled: add `?`, or `or` and an error";
            self.error(message, value.span);
        }

        ty
    }

    /// A guard whose block gives back a value ends the body with it. One that
    /// only takes steps runs them and the body carries on.
    pub(super) fn check_guard(&mut self, condition: &Expr, block: &Expr) {
        self.expect(condition, &Type::Bool);

        let ExprKind::Block(statements) = &block.kind else {
            return;
        };

        let result = self.result.clone();
        let expected = (!result.is_unknown()).then_some(&result);
        let found = self.block(statements, expected);

        if found == Type::Unit || result.is_unknown() {
            return;
        }

        let inner = match &result {
            Type::Result(inner, _) => (**inner).clone(),
            other => other.clone(),
        };

        if self.checker.accepts(&result, &found) || self.checker.accepts(&inner, &found) {
            return;
        }

        let message =
            format!("this guard gives back `{found}`, but the body gives back `{result}`");
        self.error(message, block.span);
    }

    /// A type written in a body, such as on a `let`, reported if it is wrong.
    /// Its type arguments' constraints can read the body's names, as in
    /// `let low: List<Int & AtLeast(number)> = [1, 2]`.
    fn lower_written(&mut self, written: &TypeExpr) -> Type {
        self.checker
            .check_type_reading(&self.scope, written, false, true);

        self.check_argument_constraints(written);
        self.checker.lower_type(&self.scope, written)
    }

    /// The arguments of each constraint on `written`'s type arguments,
    /// however deep, which can read the body's names.
    fn check_argument_constraints(&mut self, written: &TypeExpr) {
        for argument in &written.arguments {
            self.check_argument_constraints(argument);

            if argument.constraints.is_empty() {
                continue;
            }

            let ty = self.checker.lower_type(&self.scope, argument);

            for constraint in &argument.constraints {
                self.check_arguments_of(constraint, &ty);
            }
        }
    }

    /// Whether `value`, already checked, calls the built-in `debug` or
    /// `debug_stop`, which only looks at the value it's given.
    fn is_debug(&self, value: &Expr) -> bool {
        matches!(
            self.checker.facts.meaning(value.id),
            Some(Meaning::Builtin(name)) if name == "debug" || name == "debug_stop"
        )
    }
}
