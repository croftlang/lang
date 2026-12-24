//! Testing a value against a `where` constraint.
//!
//! A constraint declared in Croft is a function the test calls, unless its
//! body is one line of arithmetic and comparisons a C `int` holds, such as
//! `area.column + area.width <= COLUMNS`. That line is written straight into
//! the test instead, which is smaller on the Z80 than the call, and the
//! constraint's function is then left out of the program.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{
    Argument, ConstraintUse, Expr, ExprKind, InterpolatedPart, TypeExpr, UnaryOp,
};

use super::range::{c_number, is_atom, Span};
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
    /// each item of `List<String & Length(0, 8)>`, each key or value of
    /// a map, an option's value or a result's success, however deep.
    pub fn check_contents(&mut self, value: &str, ty: &Type, written: &TypeExpr, what: &str) {
        self.check_contents_of(value, ty, written, what, false);
    }

    /// `check_contents`, leaving out, when `native` is set, a `Length` the
    /// C type a native wrote can't break.
    pub fn check_contents_of(
        &mut self,
        value: &str,
        ty: &Type,
        written: &TypeExpr,
        what: &str,
        native: bool,
    ) {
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
            let checked: Vec<&ConstraintUse> = (argument.constraints.iter())
                .filter(|constraint| !(native && self.type_keeps(&inner, constraint)))
                .collect();

            if checked.is_empty() && !has_contents_constraint(argument) {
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

            for constraint in checked {
                self.check_constraint(&inner_value, &inner, constraint, &what);
            }

            self.check_contents_of(&inner_value, &inner, argument, &what, native);
            self.close();
        }
    }

    /// Checks `value`, of type `ty`, that a native wrote, against every
    /// constraint the fields of each record in it have, as any value from
    /// outside is checked: C can write anything its C type holds. A record
    /// on its own, inside another, or in a list, set, map or option, is
    /// checked by its own function (see `Generator::native_check`), and a
    /// plain enum is checked to be one of its variants (see
    /// `check_one_of_variants`). `gave` starts the message of that check, as
    /// `lamp: \`native lamp_light\` gave back`.
    pub fn check_from_native(&mut self, value: &str, ty: &Type, gave: &str) {
        match self.gen.canonical(ty) {
            Type::Named(named) if self.gen.is_scalar(ty) => {
                self.check_one_of_variants(value, &named, gave);
            }
            Type::Named(named) => {
                if let Some(check) = self.gen.native_check(&named) {
                    self.line(format!("{check}(&{value});"));
                }
            }
            Type::List(item) | Type::SizedList(item, _) | Type::Set(item) => {
                self.check_items_from_native(value, "items", &item, gave);
            }
            Type::Map(key, item) => {
                self.check_items_from_native(value, "keys", &key, gave);
                self.check_items_from_native(value, "values", &item, gave);
            }
            Type::Option(item) if self.gen.has_native_check(&item) => {
                self.open(format!("if ({value}.some)"));
                self.check_from_native(&format!("{value}.value"), &item, gave);
                self.close();
            }
            _ => {}
        }
    }

    /// Checks `value`, a plain enum `named` C gave back, is one of its
    /// variants: C can give back any number its C type holds, and a `match`
    /// on it can look it up in a table with a row for each variant. Its C
    /// type is unsigned, so that's one comparison with how many there are.
    pub fn check_one_of_variants(&mut self, value: &str, named: &Resolved, gave: &str) {
        let Some(count) = self.gen.variants_to_check(named) else {
            return;
        };

        let message = (self.gen).c_text(&format!("{gave} a number that isn't a `{}`", named.name));

        self.line(format!("CROFT_CHECK({value} < {count}, {message});"));
    }

    /// Checks each of the `part` of `value`, a list, set or map, of type
    /// `item`, as `check_from_native` does, when that tests anything.
    fn check_items_from_native(&mut self, value: &str, part: &str, item: &Type, gave: &str) {
        if !self.gen.has_native_check(item) {
            return;
        }

        let index = self.index_variable();
        self.open(format!(
            "for ({index} = 0; {index} < {value}.length; {index}++)"
        ));
        self.check_from_native(&format!("{value}.{part}[{index}]"), item, gave);
        self.close();
    }

    /// Whether `constraint` is the built-in `Length` from 0, or less, to at
    /// least the most a value of `ty` holds, which no value of `ty` breaks.
    pub(crate) fn type_keeps(&self, ty: &Type, constraint: &ConstraintUse) -> bool {
        let declared = (self
            .gen
            .model
            .resolve(&self.context, None, &constraint.name))
        .is_some_and(|found| found.kind == SymbolKind::Constraint);

        if constraint.each
            || constraint.error.is_some()
            || declared
            || constraint.name.text() != "Length"
        {
            return false;
        }

        let [low, high] = constraint.arguments.as_slice() else {
            return false;
        };

        let known =
            |value: &Expr| evaluate(self.gen.program, &self.gen.model, &self.context, value);

        match (known(low), known(high), self.most_held(ty)) {
            (Some(low), Some(high), Some(most)) => low <= 0 && most <= high,
            _ => false,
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

    /// Writes a check that stops the program when `value`, a whole number
    /// that can only be one of `known`, is outside `range`, the `Range`
    /// written as `written`. An end `known` can't go past isn't tested, and
    /// the value is compared as an `int` when `known` fits one.
    pub fn check_known_range(
        &mut self,
        value: &str,
        range: Span,
        known: Span,
        written: &str,
        what: &str,
    ) {
        let (low, high) = (Bound::Known(range.low), Bound::Known(range.high));

        let Some(test) = int_range_test(value, &Type::Int, (&low, &high), Some(known)) else {
            return;
        };

        let message = self.gen.c_text(&format!("{what} must satisfy {written}"));
        self.line(format!("CROFT_CHECK({test}, {message});"));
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

                let known = self.checking_range.filter(|_| *ty == Type::Int);

                match (constraint.name.text().as_str(), bounds.as_slice()) {
                    ("Range", [low, high]) => int_range_test(value, ty, (low, high), known),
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
        if into.is_none() {
            if let Some(test) = self.constraint_here(constraint, &passed) {
                return test;
            }
        }

        let given: Vec<Type> = passed.iter().map(|(_, ty)| ty.clone()).collect();
        let function = self.gen.constraint_function(constraint, &given);
        let passed = passed.into_iter().map(|(c, _)| c).collect();

        self.call_to(&function, passed, &Type::Bool, into)
    }

    /// The test `constraint` makes of `passed`, written here as one C
    /// expression rather than as a call to the constraint's own function,
    /// when its body is one line that only reads its parameters, their
    /// fields and constants, with arithmetic, comparisons and logic on them,
    /// and every whole number in it fits a C `int`. Its parameters then read
    /// what's passed in place, so each argument must be a number or other
    /// plain value, or a value passed by pointer, and only read places. On
    /// the Z80 this saves the call and the pointers it passes, and once no
    /// test calls the constraint, its function too. `None` when it's
    /// written as a call.
    fn constraint_here(
        &mut self,
        constraint: &Resolved,
        passed: &[(String, Type)],
    ) -> Option<String> {
        let context = self.gen.program.contexts.get(&constraint.context)?;
        let decl = (context.constraints.iter()).find(|c| c.name.name == constraint.name)?;

        // A constraint's own parameter constraints are checked where it's
        // used, so the first time it's written is kept as it was.
        if !self.is_one_line(&decl.body)
            || decl.parameters.len() != passed.len()
            || decl.parameters.iter().any(|p| !p.constraints.is_empty())
        {
            return None;
        }

        let parameters = self.gen.parameters_of(constraint);
        let mut bound = Vec::new();

        for ((name, ty), (c, _)) in parameters.iter().zip(passed) {
            let value = match self.gen.is_scalar(ty) {
                true => c.clone(),
                false if matches!(ty, Type::Named(_)) => match c.strip_prefix('&') {
                    Some(place) => pointed_at(place),
                    None => format!("(*{c})"),
                },
                false => return None,
            };

            if !only_reads(&value) {
                return None;
            }

            bound.push((name.clone(), value, ty.clone()));
        }

        // The body's names are looked up where it's written.
        let context = std::mem::replace(&mut self.context, constraint.context.clone());
        let label = std::mem::replace(&mut self.label, constraint.name.clone());

        self.push_scope();

        for (name, c, ty) in bound {
            self.bind(&name, c, ty);
        }

        // Only arithmetic and comparisons a C `int` holds are short enough
        // to write again at each use. Anything wider is worked out by a
        // runtime function or in 32 bits, which costs more each time than
        // calling the constraint does.
        let written = self.fits_int_throughout(&decl.body).then(|| {
            let lines = self.lines.len();
            let test = self.value(&decl.body, &Type::Bool);

            (test, lines == self.lines.len())
        });

        self.pop_scope();
        self.context = context;
        self.label = label;

        // Nothing was written for it but the test itself, so a test that
        // calls a function is left for the constraint's own function.
        let test = match written? {
            (test, true) if calls_a_function(&test) => return None,
            (test, _) => test,
        };

        match is_atom(&test) {
            true => Some(test),
            false => Some(format!("({test})")),
        }
    }

    /// Whether every whole number in `body` is known to fit a C `int`.
    fn fits_int_throughout(&self, body: &Expr) -> bool {
        let fits = match self.gen.facts.type_of(body.id) {
            Type::Int => self.range_of(body).is_some_and(|range| range.fits_int()),
            _ => true,
        };

        fits && match &body.kind {
            ExprKind::Field(receiver, _) => self.fits_int_throughout(receiver),
            ExprKind::Unary(_, operand) => self.fits_int_throughout(operand),
            ExprKind::Binary(_, left, right) => {
                self.fits_int_throughout(left) && self.fits_int_throughout(right)
            }
            _ => true,
        }
    }

    /// The constraint declared with `constraint`'s name, or `None` for a
    /// built-in one such as `Range`.
    pub(super) fn find_constraint(&self, constraint: &ConstraintUse) -> Option<Resolved> {
        self.gen
            .model
            .resolve(&self.context, None, &constraint.name)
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

    /// Whether `body`, a constraint's, is one line that reads only names,
    /// their fields and literals, with arithmetic, comparisons and logic on
    /// numbers, `Bool`s and other values C holds plainly, so it's one short C
    /// expression wherever the constraint is used. Comparing strings or
    /// records calls a function, which would be written again at each use,
    /// so a constraint that does stays a function of its own.
    fn is_one_line(&self, body: &Expr) -> bool {
        let plain = |value: &Expr| self.gen.is_scalar(self.gen.facts.type_of(value.id));

        match &body.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Name(_) => true,
            ExprKind::Field(receiver, _) => self.is_one_line(receiver),
            ExprKind::Unary(_, operand) => plain(operand) && self.is_one_line(operand),
            ExprKind::Binary(_, left, right) => {
                plain(left) && plain(right) && self.is_one_line(left) && self.is_one_line(right)
            }
            _ => false,
        }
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

/// Whether `c` calls a function: a name followed by `(`.
fn calls_a_function(c: &str) -> bool {
    (c.char_indices()).any(|(at, ch)| {
        ch == '('
            && (c[..at].trim_end().chars().last())
                .is_some_and(|before| before.is_ascii_alphanumeric() || before == '_')
    })
}

/// `place`, or what it points to when it's written `(*(&x))`, which is `x`.
fn pointed_at(place: &str) -> String {
    let inner = (place.strip_prefix("(*(&")).and_then(|rest| rest.strip_suffix("))"));

    match inner {
        Some(inner) if is_atom(inner) => inner.to_string(),
        _ => place.to_string(),
    }
}

/// Whether `c` only reads: a name, a number, a field or an item of one,
/// or what a pointer points to, with no call that could work something out
/// or change anything, so reading it more than once is the same as once.
fn only_reads(c: &str) -> bool {
    let allowed = (c.chars()).all(|ch| ch.is_ascii_alphanumeric() || "_.[]()*->& ".contains(ch));

    allowed && !calls_a_function(c)
}

/// One end of a `Range` or `Length`: a number known now, or C that reads it
/// while the program runs.
enum Bound {
    Known(i64),
    Read(String),
}

impl Bound {
    /// The bound as C, compared with a whole number of any size, or with
    /// an `int` when `in_int`: then it's an `int` too if it fits one.
    fn compared(&self, in_int: bool) -> String {
        match self {
            Bound::Known(number) if in_int => c_number(*number),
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
/// neither end does. Nor does an end `known`, the values `value` can be,
/// stays inside. When those all fit an `int`, the value is compared as one,
/// which an 8-bit machine does without 32-bit arithmetic. A whole number
/// checked in 32 bits against both of two constant ends is compared once,
/// as `one_comparison` says.
fn int_range_test(
    value: &str,
    ty: &Type,
    (low, high): (&Bound, &Bound),
    known: Option<Span>,
) -> Option<String> {
    let int = matches!(ty, Type::Int);
    let low_kept =
        |at: i64| at <= i64::from(i32::MIN) || known.is_some_and(|known| at <= known.low);
    let high_kept =
        |at: i64| at >= i64::from(i32::MAX) || known.is_some_and(|known| at >= known.high);
    let low_test = !(int && matches!(low, Bound::Known(low) if low_kept(*low)));
    let high_test = !(int && matches!(high, Bound::Known(high) if high_kept(*high)));

    let in_int = known.is_some_and(Span::fits_int);

    if let (true, true, true, false, Bound::Known(low), Bound::Known(high)) =
        (int, low_test, high_test, in_int, low, high)
    {
        if low <= high {
            return Some(one_comparison(value, *low, *high));
        }
    }

    let value = match in_int {
        true => format!("((int) {value})"),
        false => value.to_string(),
    };
    let (low, high) = (low.compared(in_int), high.compared(in_int));

    match (low_test, high_test) {
        (true, true) => Some(format!("({value} >= {low} && {value} <= {high})")),
        (true, false) => Some(format!("({value} >= {low})")),
        (false, true) => Some(format!("({value} <= {high})")),
        (false, false) => None,
    }
}

/// The C test of `value`, a whole number of any size, against `Range(low,
/// high)` as one comparison: moved down by `low` as an unsigned number, it's
/// inside when it's at most `high - low`, and a number below `low` wraps
/// round past that. An 8-bit machine works out a 32-bit comparison in a
/// runtime call, so this does it in one call where `>=` and `<=` took two.
pub(super) fn one_comparison(value: &str, low: i64, high: i64) -> String {
    let unsigned = match is_atom(value) {
        true => format!("(unsigned long) {value}"),
        false => format!("(unsigned long) ({value})"),
    };

    let moved = match low {
        0 => unsigned,
        low if low > 0 => format!("{unsigned} - {low}UL"),
        low => format!("{unsigned} + {}UL", low.unsigned_abs()),
    };

    format!("({moved} <= {}UL)", high - low)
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
    !ty.constraints.is_empty() || ty.arguments.iter().any(has_constraint)
}

/// Whether any type argument inside `ty` has a constraint of its own.
pub fn has_contents_constraint(ty: &TypeExpr) -> bool {
    ty.arguments.iter().any(has_constraint)
}
