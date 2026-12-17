//! Testing a value against a `where` constraint, and a value read back from
//! `Storage` against the constraints it was saved with.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{
    Argument, ConstraintUse, Expr, ExprKind, InterpolatedPart, TypeExpr, UnaryOp,
};

use super::range::c_number;
use super::{Into, Writer};
use crate::program::constraints::Checked;
use crate::types::bounds::list_item;
use crate::types::constant::{decimal_bound, evaluate};

impl<'g, 'a> Writer<'g, 'a> {
    /// Writes a check that stops the program when `value` breaks `constraint`.
    /// `what` names the value in the message, such as `heal: amount`.
    pub fn check_constraint(
        &mut self,
        value: &str,
        ty: &Type,
        constraint: &ConstraintUse,
        what: &str,
    ) {
        self.check_constraint_with(value, ty, constraint, &[], what);
    }

    /// Writes a check of what `value`, of type `ty`, holds against the
    /// constraints its written type, `written`, gives its type arguments:
    /// each item of `List<String where Length(0, 8)>`, each key or value of
    /// a map, an option's value or a result's success, however deep.
    pub fn check_contents(&mut self, value: &str, ty: &Type, written: &TypeExpr, what: &str) {
        let contents: Vec<(&str, &str, Type)> = match ty {
            Type::List(item) | Type::SizedList(item, _) | Type::Set(item) => {
                vec![("items", "each item", (**item).clone())]
            }
            Type::Map(key, item) => vec![
                ("keys", "each key", (**key).clone()),
                ("values", "each value", (**item).clone()),
            ],
            Type::Option(item) => vec![("some", "its value", (**item).clone())],
            Type::Result(item, _) => vec![("ok", "its value", (**item).clone())],
            _ => return,
        };

        for ((part, named, inner), argument) in contents.into_iter().zip(&written.arguments) {
            if !has_constraint(argument) {
                continue;
            }

            // An option's value and a result's success are there only
            // when it has one; the items of a list, set or map are each
            // checked in turn.
            let inner_value = match part {
                "some" | "ok" => {
                    self.open(format!("if ({value}.{part})"));
                    format!("{value}.value")
                }
                _ => {
                    let index = self.index_variable();
                    self.open(format!(
                        "for ({index} = 0; {index} < {value}.length; {index}++)"
                    ));
                    format!("{value}.{part}[{index}]")
                }
            };

            // `Holds: names: each value must satisfy Range(0, 5)`.
            let what = format!("{what}: {named}");

            if let Some(constraint) = &argument.constraint {
                self.check_constraint(&inner_value, &inner, constraint, &what);
            }

            self.check_contents(&inner_value, &inner, argument, &what);
            self.close();
        }
    }

    /// Writes a check that stops the program when `value` breaks
    /// `constraint`, whose arguments `hold_arguments` worked out into `held`.
    pub fn check_constraint_with(
        &mut self,
        value: &str,
        ty: &Type,
        constraint: &ConstraintUse,
        held: &[Option<String>],
        what: &str,
    ) {
        let message = self
            .gen
            .c_text(&format!("{what} must satisfy {}", constraint.text()));

        self.when_broken(value, ty, constraint, held, |writer, test| {
            writer.line(format!("CROFT_CHECK({test}, {message});"));
        });
    }

    /// Writes a test that makes the function give back 0 when `value`
    /// breaks `constraint`, as reading a saved value does: what is read is
    /// outside the program, so this is written whatever the target's
    /// `checks` setting.
    pub fn require_constraint(&mut self, value: &str, ty: &Type, constraint: &ConstraintUse) {
        self.when_broken(value, ty, constraint, &[], |writer, test| {
            writer.open(format!("if (!{test})"));
            writer.line("return 0;");
            writer.close();
        });
    }

    /// Calls `broken` with the C test of `value` against `constraint`, or of
    /// each of its items in a loop for an `each` constraint, so it can write
    /// what happens when the test is false. `held` has the C variables any
    /// of its arguments were worked out into already.
    fn when_broken(
        &mut self,
        value: &str,
        ty: &Type,
        constraint: &ConstraintUse,
        held: &[Option<String>],
        broken: impl Fn(&mut Self, &str),
    ) {
        if constraint.each {
            let Some(item) = list_item(ty) else { return };
            let index = self.index_variable();
            self.open(format!(
                "for ({index} = 0; {index} < {value}.length; {index}++)"
            ));

            let item_value = format!("{value}.items[{index}]");

            if let Some(test) = self.constraint_test(&item_value, item, constraint, held) {
                broken(self, &test);
            }

            self.close();
            return;
        }

        if let Some(test) = self.constraint_test(value, ty, constraint, held) {
            broken(self, &test);
        }
    }

    /// Writes, for each parameter constraint with `or`, a test that fails the
    /// call with its error when the constraint is broken. These are what the
    /// program does, not checks, so they are written whatever the target's
    /// `checks` setting.
    pub fn constraint_failures(&mut self, parameters: &[Checked]) {
        for (parameter, ty, constraints, _) in parameters {
            for constraint in constraints.iter() {
                let Some(error) = &constraint.error else {
                    continue;
                };

                let Some((value, _)) = self.lookup(parameter) else {
                    continue;
                };

                if !constraint.each {
                    let Some(test) = self.constraint_test(&value, ty, constraint, &[]) else {
                        continue;
                    };

                    self.fail_unless(&test, error);
                    continue;
                }

                let Some(item) = list_item(ty) else { continue };
                let index = self.index_variable();
                self.open(format!(
                    "for ({index} = 0; {index} < {value}.length; {index}++)"
                ));

                let item_value = format!("{value}.items[{index}]");

                if let Some(test) = self.constraint_test(&item_value, item, constraint, &[]) {
                    self.fail_unless(&test, error);
                }

                self.close();
            }
        }
    }

    /// `if (!test)`, failing with `error`.
    fn fail_unless(&mut self, test: &str, error: &Expr) {
        self.open(format!("if (!{test})"));

        let error = self.value(error, &Type::Errors(Vec::new()));
        self.fail(&error);
        self.close();
    }

    /// A C expression that is true when `value` keeps the constraint, or `None`
    /// when its arguments can't be worked out now. An argument is a constant,
    /// reads the other parameters bound here, `AtLeast(low)`, or was worked
    /// out already into the C variable `held` has for it.
    pub fn constraint_test(
        &mut self,
        value: &str,
        ty: &Type,
        constraint: &ConstraintUse,
        held: &[Option<String>],
    ) -> Option<String> {
        let found = self.find_constraint(constraint);
        let numbers = self.known_arguments(ty, constraint, found.is_some());
        let held_at = |index: usize| held.get(index).cloned().flatten();

        let readable: Vec<bool> = (constraint.arguments.iter())
            .map(|argument| self.reads_parameters(argument))
            .collect();

        let known = |index: usize| {
            numbers[index].is_some()
                || held_at(index).is_some()
                || readable[index]
                || (*ty == Type::Float && written_number(&constraint.arguments[index]))
        };

        if !(0..numbers.len()).all(known) {
            return None;
        }

        match found {
            Some(found) => {
                let parameters = self.gen.parameters_of(&found);
                let rest = parameters.get(1..).unwrap_or_default();
                let mut passed = vec![(self.pass(value.to_string(), ty), ty.clone())];

                for (index, (parameter, original)) in
                    rest.iter().zip(&constraint.arguments).enumerate()
                {
                    let argument = Argument {
                        name: None,
                        value: match numbers[index] {
                            Some(number) => literal(number, original),
                            None => original.clone(),
                        },
                    };

                    let one = match held_at(index) {
                        Some(c) => {
                            let given = self.bounded_type(&c, &parameter.1);

                            (self.pass(c, &parameter.1), given)
                        }
                        None => self
                            .pass_to_constraint(&[argument], std::slice::from_ref(parameter))
                            .remove(0),
                    };

                    passed.push(one);
                }

                Some(self.call_constraint(&found, passed, None))
            }
            None => {
                let bound = builtin_argument_type(ty, constraint);

                let bounds: Vec<Bound> = (numbers.iter().zip(&constraint.arguments).enumerate())
                    .map(
                        |(index, (number, argument))| match (number, held_at(index)) {
                            (Some(number), _) => Bound::Known(*number),
                            (None, Some(c)) => Bound::Read(c),
                            (None, None) => Bound::Read(self.value(argument, &bound)),
                        },
                    )
                    .collect();

                match (constraint.name.text().as_str(), bounds.as_slice()) {
                    ("Range", [low, high]) => int_range_test(value, ty, low, high),
                    ("Length", [exact]) => Some(format!("({value}.length == {})", exact.c())),
                    // A length is never below zero, so that end needs no test.
                    ("Length", [Bound::Known(0), high]) => {
                        Some(format!("({value}.length <= {})", high.c()))
                    }
                    ("Length", [low, high]) => Some(format!(
                        "({value}.length >= {} && {value}.length <= {})",
                        low.c(),
                        high.c()
                    )),
                    _ => None,
                }
            }
        }
    }

    /// Calls `constraint` with `passed`, each argument's C and the type of
    /// what it passes, giving back its result in `into` or a temporary. A
    /// constraint reads a string or `Bytes` where it is, so one longer than
    /// its parameter's size goes to a copy of the constraint written for
    /// that length.
    pub fn call_constraint(
        &mut self,
        constraint: &Resolved,
        passed: Vec<(String, Type)>,
        into: Into<'_>,
    ) -> String {
        let given: Vec<Type> = passed.iter().map(|(_, ty)| ty.clone()).collect();
        let function = self.gen.constraint_function(constraint, &given);
        let passed = passed.into_iter().map(|(c, _)| c).collect();

        self.call_to(&function, passed, &Type::Bool, into)
    }

    /// The constraint declared with `constraint`'s name, or `None` for a
    /// built-in one such as `Range`.
    pub(super) fn find_constraint(&self, constraint: &ConstraintUse) -> Option<Resolved> {
        let aggregate = self.aggregate.clone();

        self.gen
            .model
            .resolve(&self.context, aggregate.as_deref(), &constraint.name)
            .filter(|found| found.kind == SymbolKind::Constraint)
    }

    /// Each argument of `constraint`, on a value of type `ty`, as a number
    /// when it's known now: in hundredths and the like for a built-in's
    /// bound on a `Decimal`.
    fn known_arguments(
        &self,
        ty: &Type,
        constraint: &ConstraintUse,
        named: bool,
    ) -> Vec<Option<i64>> {
        let (program, model, context) = (self.gen.program, &self.gen.model, &self.context);

        (constraint.arguments.iter())
            .map(|argument| match ty {
                Type::Decimal(places) if !named => {
                    decimal_bound(program, model, context, argument, *places)
                }
                _ => evaluate(program, model, context, argument),
            })
            .collect()
    }

    /// Works out each argument of `constraint`, on a value of type `ty`, that
    /// isn't known now into a C variable, so later checks read what it was
    /// here: a `let`'s constraints are checked against the arguments as they
    /// were when it was named, and a loop counter's against those it had when
    /// the loop began. `None` stands for an argument known now.
    pub fn hold_arguments(&mut self, ty: &Type, constraint: &ConstraintUse) -> Vec<Option<String>> {
        let checked = match (constraint.each, list_item(ty)) {
            (true, Some(item)) => item.clone(),
            _ => ty.clone(),
        };

        let found = self.find_constraint(constraint);
        let numbers = self.known_arguments(&checked, constraint, found.is_some());

        let types: Vec<Type> = match &found {
            Some(found) => (self.gen.parameters_of(found).into_iter().skip(1))
                .map(|(_, ty)| ty)
                .collect(),
            None => vec![builtin_argument_type(&checked, constraint); constraint.arguments.len()],
        };

        let mut held = Vec::new();

        for ((argument, number), wanted) in constraint.arguments.iter().zip(numbers).zip(types) {
            // The checker gave a type to every argument it can read.
            let typed = !matches!(self.gen.facts.type_of(argument.id), Type::Unknown);

            if number.is_some() || !typed {
                held.push(None);
                continue;
            }

            let (c, given) = self.eval(argument, Some(&wanted));
            let kept = self.gen.keep_bound(&given, &wanted);
            let c = self.convert(c, &given, &kept);

            let variable = self.variable("argument", &kept);
            self.line(format!("{variable} = {c};"));
            held.push(Some(variable));
        }

        held
    }

    /// Whether `argument` reads a name bound here, such as another parameter,
    /// or a constant, and every name it reads is one, so it can be worked out
    /// in C. The checker gave it a type only then.
    fn reads_parameters(&self, argument: &Expr) -> bool {
        let mut names = Vec::new();
        names_in(argument, &mut names);

        let typed = !matches!(self.gen.facts.type_of(argument.id), Type::Unknown);

        let readable = |name: &&Expr| match &name.kind {
            ExprKind::Name(text) => {
                self.lookup(text).is_some()
                    || matches!(self.gen.facts.meaning(name.id), Some(Meaning::Const(_)))
            }
            _ => false,
        };

        typed && !names.is_empty() && names.iter().all(readable)
    }
}

/// Whether `argument` is a number written out, such as the `60.5` of a
/// `Float`'s `Range(0, 60.5)`: only whole numbers are worked out now, and
/// C reads the rest as they're written.
fn written_number(argument: &Expr) -> bool {
    match &argument.kind {
        ExprKind::Int(_) | ExprKind::Float(_) => true,
        ExprKind::Unary(UnaryOp::Negate, operand) => written_number(operand),
        _ => false,
    }
}

/// One end of a `Range` or `Length`: a number known now, or C that reads it
/// while the program runs.
enum Bound {
    Known(i64),
    Read(String),
}

impl Bound {
    /// The bound as C, compared with a whole number of any size.
    fn long(&self) -> String {
        match self {
            Bound::Known(number) => format!("{number}L"),
            Bound::Read(c) => c.clone(),
        }
    }

    /// The bound as C, compared with a length.
    fn c(&self) -> String {
        match self {
            Bound::Known(number) => c_number(*number),
            Bound::Read(c) => c.clone(),
        }
    }
}

/// Adds each bare name `value` reads to `names`, as `names_in` does for the
/// checker: the parameters and constants a constraint's argument reads.
fn names_in<'e>(value: &'e Expr, names: &mut Vec<&'e Expr>) {
    match &value.kind {
        ExprKind::Name(_) => names.push(value),
        ExprKind::Field(receiver, _) => names_in(receiver, names),
        ExprKind::Unary(_, operand) => names_in(operand, names),
        ExprKind::Binary(_, left, right) => {
            names_in(left, names);
            names_in(right, names);
        }
        ExprKind::Call(callee, arguments) => {
            // A function's own name is not a value it reads.
            if let ExprKind::Field(receiver, _) = &callee.kind {
                names_in(receiver, names);
            }

            for argument in arguments {
                names_in(&argument.value, names);
            }
        }
        ExprKind::List(items) => {
            for item in items {
                names_in(item, names);
            }
        }
        ExprKind::Interpolated(parts) => {
            for value in parts.iter().filter_map(InterpolatedPart::value) {
                names_in(value, names);
            }
        }
        _ => {}
    }
}

/// The type a built-in constraint takes its arguments in, on a value of
/// type `ty`: the `Float` or `Decimal` itself for a `Range` on one, and else
/// `Int`.
fn builtin_argument_type(ty: &Type, constraint: &ConstraintUse) -> Type {
    match ty {
        Type::Float | Type::Decimal(_) if constraint.name.text() == "Range" => ty.clone(),
        _ => Type::Int,
    }
}

/// The C test of `value` against `Range(low, high)`. An `Int` can't go past
/// its own 32 bits, so an end known to be the lowest or highest `Int` needs
/// no test, and C compilers warn that one is always true; `None` when
/// neither end does.
fn int_range_test(value: &str, ty: &Type, low: &Bound, high: &Bound) -> Option<String> {
    let int = matches!(ty, Type::Int);
    let low_test = !(int && matches!(low, Bound::Known(low) if *low <= i64::from(i32::MIN)));
    let high_test = !(int && matches!(high, Bound::Known(high) if *high >= i64::from(i32::MAX)));

    let (low, high) = (low.long(), high.long());

    match (low_test, high_test) {
        (true, true) => Some(format!("({value} >= {low} && {value} <= {high})")),
        (true, false) => Some(format!("({value} >= {low})")),
        (false, true) => Some(format!("({value} <= {high})")),
        (false, false) => None,
    }
}

/// A constant argument as a literal, so the checker's notes aren't needed.
fn literal(number: i64, original: &croft_syntax::ast::Expr) -> croft_syntax::ast::Expr {
    croft_syntax::ast::Expr {
        kind: croft_syntax::ast::ExprKind::Int(number),
        span: original.span,
        id: original.id,
    }
}

/// Whether `ty`'s own constraint, or one on any type argument inside it,
/// is there to check.
pub fn has_constraint(ty: &TypeExpr) -> bool {
    ty.constraint.is_some() || ty.arguments.iter().any(has_constraint)
}

/// Whether any type argument inside `ty` has a constraint of its own.
pub fn has_contents_constraint(ty: &TypeExpr) -> bool {
    ty.arguments.iter().any(has_constraint)
}
