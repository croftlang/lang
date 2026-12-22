//! `Range` checks a function's callers have already made. A function checks
//! each argument against its parameter's constraints when it starts. When
//! every call to it passes whole numbers the caller already knows are inside
//! a parameter's `Range` (a loop counter, a `let` with a `Range`, a
//! constant, another function's checked result), that check can never fail
//! there, so the function leaves it out and checks only the rest. GCC and
//! Clang are still told the `Range` holds (`CROFT_ASSUME` in croft.h), since
//! a check let them use it, and losing that made spectral-norm 5% slower.
//!
//! Which calls prove their arguments is only known once every body is
//! written. So a function with a `Range` a call could prove starts with a
//! marker line, and a call that proves every such `Range` calls it as
//! `croft_proven_` and its C name. Once the whole program is written,
//! `settle_proven_ranges` puts the check back in place of the marker,
//! without those `Range`s when every call proved them, and calls the
//! function by its own name again. A function reached any other way (as a
//! value, from `main`, by a call that doesn't prove them) keeps its whole
//! check, at no cost to the calls that proved theirs.
//!
//! C outside the program may call an `@extern` function with any number,
//! so its C name always checks every argument and takes each whole number
//! as a `croft_int`. When calls could
//! prove some of its checks, that name is a thin entry point and Croft
//! calls a version written as this file says (see `entry_points.rs`).
//!
//! A function every call to which proves a parameter's `Range` also takes
//! that parameter in the narrowest C type the `Range` fits,
//! `croft_ranged_u8` for `Range(0, 100)` (a byte where `int` has 16 bits,
//! see croft.h): each call has checked the whole number already, so passing
//! it narrower never cuts it short, and on the Z80 a byte is cheaper to pass
//! than a 32-bit `croft_int`.
//!
//! An adapter's operation is written the same way, with the `Range`s its
//! port gives its parameters, and a call to the port's operation proves or
//! checks them as a call to a function does. So a service calling a native
//! through the adapter passes it a byte where every call proves the
//! `Range`.
//!
//! A call that can't prove them, but passes plain names, is written as
//! `croft_checked_` and the function's C name, after a marker line. When a
//! function has no more than `MOST_CHECKED_CALLS` of those, every other call
//! proves its `Range`s, and the `Range`s are all it checks, each such call
//! checks its arguments itself, in place of the marker, while they're still
//! whole `croft_int`s. Then the function takes the narrow types and checks
//! nothing. Otherwise the markers are taken out and the function checks
//! its arguments as before.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::ConstraintUse;

use super::constraints::{CheckPlace, Checked};
use crate::function::has_contents_constraint;
use crate::function::range::Span;
use crate::names::c_parameter;
use crate::types::constant::evaluate;
use crate::types::width::{ranged_width, width_for};
use crate::Generator;

/// What a call to a function is renamed to when it proves every `Range`
/// the function could leave out. No Croft name gives a C name starting
/// this way, since every one starts with its context's name.
pub const PROVEN: &str = "croft_proven_";

/// Marks the line a function's argument check goes on, around the check's
/// place in `Generator::proven_ranges`. User text can't hold it: strings
/// reach C with control characters written as octal codes.
const MARK: char = '\u{1}';

/// What a call to a function is renamed to when it can't prove the
/// `Range`s the function could leave out, but could check them itself.
pub const CHECKED: &str = "croft_checked_";

/// What a call to a function is renamed to when it proves every `Range` the
/// function could leave out, as `PROVEN`, and `croft check` has also worked
/// out each argument given for a parameter with other constraints and found
/// it keeps them.
pub const KNOWN: &str = "croft_known_";

/// The most calls that may check a function's `Range`s themselves. On the
/// Z80 (zsdcc) a call checking its own arguments came to 6 bytes more than a
/// call to a function that checks them, while the function's own check and
/// the copy of each argument into its narrow type came to 19 bytes, and
/// each call that passes a byte rather than a 32-bit number saves about 4.
pub const MOST_CHECKED_CALLS: usize = 3;

/// A call that would check a function's `Range`s itself, before calling it.
/// The arguments it would check are written in its marker line, after the
/// marker, so whatever rewrites the function's lines (a task keeps its
/// variables in a frame) rewrites them too.
#[derive(Clone, Debug)]
pub struct CheckedCall {
    /// The function's C name.
    function: String,
    /// The C name of each whole-number parameter whose `Range` the call
    /// would check, in the order its marker line lists the arguments.
    parameters: Vec<String>,
}

/// A function's argument check, written once every call is known.
#[derive(Clone, Debug)]
pub struct ProvenCheck {
    /// The function's C name.
    function: String,
    /// The call to its whole check.
    whole: String,
    /// The call to its check without the `Range`s calls can prove, if it
    /// has anything else to check.
    rest: Option<String>,
    /// Those `Range`s, as conditions the C compiler may take as true when
    /// every call proves them, as it would after a check.
    assumed: Vec<String>,
    /// The function's signature, and the same with the parameters whose
    /// `Range`s every call proves in narrower C types, to put in its place
    /// when they do. `None` when no parameter would be narrower.
    narrowed: Option<(String, String)>,
    /// The call to a check of just those `Range`s, for a call to make
    /// itself, when they're all the function checks.
    ranges: Option<String>,
    /// When the function has constraints only a known argument proves,
    /// the call to its check without those or the `Range`s, if anything's
    /// left, for when every call is named with `KNOWN`.
    known: Option<Option<String>>,
}

/// A function or adapter operation whose calls may prove the `Range`s it
/// checks, as `argument_check_line` needs it.
pub struct Checking<'c> {
    /// Its C name.
    pub function: &'c str,
    /// The context its parameters' constraints are written in: a port's,
    /// for an adapter's operation.
    pub context: &'c str,
    /// Its parameters, under the names its own definition gives them.
    pub parameters: &'c [(String, Type)],
    /// The parameters it takes in a narrower C type whatever its calls
    /// prove, by place, with that type: those with a range from every call.
    pub narrow: &'c [(usize, String)],
    /// The constraints of each parameter.
    pub constraints: &'c [&'c [ConstraintUse]],
    /// What it gives back.
    pub result: &'c Type,
}

impl Checking<'_> {
    /// The C name of each parameter, as a check called from inside the
    /// function passes them.
    fn arguments(&self) -> Vec<String> {
        (self.parameters.iter())
            .map(|(name, _)| c_parameter(name))
            .collect()
    }
}

/// A parameter's place among its function's parameters, and the
/// constraints on it a call proves only by knowing its argument, as
/// `provable_known` gives them.
pub type Knowable = (usize, Vec<ConstraintUse>);

/// What `ProvenCheck::known` holds.
type Known = Option<Option<String>>;

/// The `Range`s in `provable` (from `provable_ranges`) as C conditions on
/// `parameters`, leaving out an end at the edge of what an `Int` holds,
/// which every value is inside anyway.
pub(crate) fn assumed_ranges(
    parameters: &[(String, Type)],
    provable: &[(usize, Vec<Span>)],
) -> Vec<String> {
    (provable.iter())
        .filter_map(|(index, spans)| Some((c_parameter(&parameters.get(*index)?.0), spans)))
        .flat_map(|(name, spans)| {
            spans.iter().filter_map(move |span| {
                let mut ends = Vec::new();

                if span.low > i64::from(i32::MIN) {
                    ends.push(format!("{name} >= {}L", span.low));
                }

                if span.high < i64::from(i32::MAX) {
                    ends.push(format!("{name} <= {}L", span.high));
                }

                (!ends.is_empty()).then(|| ends.join(" && "))
            })
        })
        .collect()
}

/// Whether `called`, the range of the numbers every call passes a
/// parameter, when it's known, is inside each of `spans`, its `Range`s.
fn proven_by_calls(called: Option<Span>, spans: &[Span]) -> bool {
    called.is_some_and(|called| spans.iter().all(|span| called.is_inside(*span)))
}

impl<'a> Generator<'a> {
    /// The constant `Range`s on whole-number parameters of `found` that a
    /// call could prove, by parameter: each one's place among the
    /// parameters and every such `Range` it has. Only plain functions and
    /// operations count: a task's arguments are checked
    /// in steps, and a constraint's where it's used. An `@extern` function
    /// with any gets an entry point that checks them for C outside the
    /// program (see `entry_points.rs`). Those every call is known to keep
    /// are left out (`ranges_proven_by_calls`).
    pub fn provable_ranges(&self, found: &Resolved) -> Vec<(usize, Vec<Span>)> {
        let called = |index| self.inferred_range(found, index);

        (self.parameter_constant_ranges(found).into_iter())
            .filter(|(index, spans)| !proven_by_calls(called(*index), spans))
            .collect()
    }

    /// The constant `Range`s on whole-number parameters of `found` that a
    /// call could prove, as `provable_ranges` gives them, with those that
    /// every call's numbers are known to be inside too.
    pub fn parameter_constant_ranges(&self, found: &Resolved) -> Vec<(usize, Vec<Span>)> {
        let Some(constraints) = self.provable_constraints(found) else {
            return Vec::new();
        };

        let parameters = self.parameters_of(found);

        self.constant_ranges(&found.context, &parameters, &constraints)
    }

    /// The constant `Range`s on whole-number parameters of `found` that no
    /// call can break: every call to it is in sight, and passes each a
    /// number inside its `Range` (`program/inference.rs`). It leaves them out
    /// of its check before any call is written, and takes those parameters
    /// in the narrow C types the `Range`s fit.
    pub fn ranges_proven_by_calls(&self, found: &Resolved) -> Vec<(usize, Vec<Span>)> {
        let called = |index| self.inferred_range(found, index);

        (self.parameter_constant_ranges(found).into_iter())
            .filter(|(index, spans)| proven_by_calls(called(*index), spans))
            .collect()
    }

    /// The constraints on parameters of `found` that a call could know its
    /// arguments keep, by parameter: each one's place among the parameters
    /// and every such constraint it has. Those are the ones without `or`
    /// that `provable_ranges` doesn't give. A function whose every call
    /// passes values `croft check` worked out and found keep them, such as
    /// `load_tile(BRICK)`, leaves them out of its check.
    pub fn provable_known(&self, found: &Resolved) -> Vec<Knowable> {
        let Some(constraints) = self.provable_constraints(found) else {
            return Vec::new();
        };

        let parameters = self.parameters_of(found);

        self.knowable_constraints(&found.context, &parameters, &constraints)
    }

    /// The constraints of each parameter of `found`, when calls to it may
    /// prove them: only plain functions and operations with
    /// bodies, not generic and not tasks, as `provable_ranges` says.
    fn provable_constraints(&self, found: &Resolved) -> Option<Vec<&'a [ConstraintUse]>> {
        let plain = matches!(found.kind, SymbolKind::Function | SymbolKind::Operation);

        let task = self.facts.spawned.contains(found) || self.facts.stepped.contains(found);

        if !plain || task {
            return None;
        }

        let decl = self.function_decl(found)?;

        if decl.body.is_none() || !decl.type_parameters.is_empty() {
            return None;
        }

        let constraints = (decl.parameters.iter().flatten())
            .map(|parameter| parameter.constraints.as_slice())
            .collect();

        Some(constraints)
    }

    /// The constant `Range`s on whole-number parameters of a port's
    /// `operation` that a call could prove, as `provable_ranges` gives a
    /// function's. The adapter bound to the port leaves them out of its
    /// check the same way.
    pub fn operation_ranges(&self, port: &Resolved, operation: &str) -> Vec<(usize, Vec<Span>)> {
        let called = |index| self.operation_call_range(port, operation, index);

        (self.operation_constant_ranges(port, operation).into_iter())
            .filter(|(index, spans)| !proven_by_calls(called(*index), spans))
            .collect()
    }

    /// The constant `Range`s on a port's `operation`'s parameters that no
    /// call can break, as `ranges_proven_by_calls` gives a function's.
    pub fn operation_ranges_proven_by_calls(
        &self,
        port: &Resolved,
        operation: &str,
    ) -> Vec<(usize, Vec<Span>)> {
        let called = |index| self.operation_call_range(port, operation, index);

        (self.operation_constant_ranges(port, operation).into_iter())
            .filter(|(index, spans)| proven_by_calls(called(*index), spans))
            .collect()
    }

    /// The constant `Range`s on whole-number parameters of a port's
    /// `operation`, as `parameter_constant_ranges` gives a function's.
    pub fn operation_constant_ranges(
        &self,
        port: &Resolved,
        operation: &str,
    ) -> Vec<(usize, Vec<Span>)> {
        let operations = self.model.operations_of(port);

        let Some(found) = operations.iter().find(|op| op.name == operation) else {
            return Vec::new();
        };

        let parameters = self.operation_parameters(port, operation);
        let constraints: Vec<&[ConstraintUse]> = (found.parameters.iter())
            .map(|(_, _, constraints)| *constraints)
            .collect();

        self.constant_ranges(&port.context, &parameters, &constraints)
    }

    /// The constraints on parameters of a port's `operation` that a call
    /// could know its arguments keep, as `provable_known` gives a
    /// function's. The adapter bound to the port leaves them out of its
    /// check the same way.
    pub fn operation_known(&self, port: &Resolved, operation: &str) -> Vec<Knowable> {
        let operations = self.model.operations_of(port);

        let Some(found) = operations.iter().find(|op| op.name == operation) else {
            return Vec::new();
        };

        let parameters = self.operation_parameters(port, operation);
        let constraints: Vec<&[ConstraintUse]> = (found.parameters.iter())
            .map(|(_, _, constraints)| *constraints)
            .collect();

        self.knowable_constraints(&port.context, &parameters, &constraints)
    }

    /// Each parameter among `parameters` with constraints, written in
    /// `context`, that only a call knowing its argument can prove: every
    /// one without `or`, other than a whole number's constant `Range`,
    /// which `constant_ranges` gives. Its place among the parameters and
    /// those constraints.
    fn knowable_constraints(
        &self,
        context: &str,
        parameters: &[(String, Type)],
        constraints: &[&[ConstraintUse]],
    ) -> Vec<Knowable> {
        (constraints.iter().zip(parameters).enumerate())
            .filter_map(|(index, (constraints, (_, ty)))| {
                let knowable: Vec<ConstraintUse> = (constraints.iter())
                    .filter(|constraint| constraint.error.is_none())
                    .filter(|constraint| {
                        *ty != Type::Int || self.constant_range(context, constraint).is_none()
                    })
                    .cloned()
                    .collect();

                (!knowable.is_empty()).then_some((index, knowable))
            })
            .collect()
    }

    /// Each whole-number parameter among `parameters` with a constant
    /// `Range` among its `constraints`, written in `context`: its place
    /// among the parameters and every such `Range` it has.
    fn constant_ranges(
        &self,
        context: &str,
        parameters: &[(String, Type)],
        constraints: &[&[ConstraintUse]],
    ) -> Vec<(usize, Vec<Span>)> {
        (constraints.iter().zip(parameters).enumerate())
            .filter(|(_, (_, (_, ty)))| *ty == Type::Int)
            .filter_map(|(index, (constraints, _))| {
                let spans: Vec<Span> = (constraints.iter())
                    .filter_map(|constraint| self.constant_range(context, constraint))
                    .collect();

                (!spans.is_empty()).then_some((index, spans))
            })
            .collect()
    }

    /// The line a function or adapter operation starts with in place of
    /// its argument check, `whole` (which checks `checked`), when calls
    /// could prove some of it: the `Range`s in `provable`, from
    /// `provable_ranges` or `operation_ranges`. See `proven_check_line`.
    pub fn argument_check_line(
        &self,
        checking: &Checking,
        place: &CheckPlace,
        checked: &[Checked],
        whole: String,
        (provable, knowable): (&[(usize, Vec<Span>)], &[Knowable]),
    ) -> String {
        let rest = self.unproven_check(checking, place, checked);
        let ranges = self.range_check(checking, place, checked, rest.as_ref());
        let known =
            (!knowable.is_empty()).then(|| self.unknown_check(checking, place, checked, knowable));
        let assumed = assumed_ranges(checking.parameters, provable);
        let narrow = self.narrowed_by_calls(checking, provable);

        let narrowed = (!narrow.is_empty()).then(|| {
            let signature = self.narrowed_signature(
                checking.function,
                checking.parameters,
                checking.narrow,
                Some(checking.result),
            );
            let both: Vec<(usize, String)> =
                (checking.narrow.iter().cloned()).chain(narrow).collect();
            let narrowed = self.narrowed_signature(
                checking.function,
                checking.parameters,
                &both,
                Some(checking.result),
            );

            (signature, narrowed)
        });

        self.proven_check_line(
            checking.function,
            (whole, rest, ranges, known),
            assumed,
            narrowed,
        )
    }

    /// The parameters that every call proving `provable` (from
    /// `provable_ranges`) lets the function take in a narrower C type, by
    /// place, with that type. Only one whose every constraint is such a
    /// `Range` is narrowed, so nothing else in the function tests it in the
    /// narrow type.
    fn narrowed_by_calls(
        &self,
        checking: &Checking,
        provable: &[(usize, Vec<Span>)],
    ) -> Vec<(usize, String)> {
        (provable.iter())
            .filter(|(index, _)| {
                checking.constraints.get(*index).is_some_and(|constraints| {
                    (constraints.iter()).all(|constraint| {
                        self.constant_range(checking.context, constraint).is_some()
                    })
                })
            })
            .filter_map(|(index, spans)| {
                let low = spans.iter().map(|span| span.low).max()?;
                let high = spans.iter().map(|span| span.high).min()?;
                let width = width_for(low, high);

                (width != "croft_int").then(|| (*index, ranged_width(width)))
            })
            .collect()
    }

    /// The call to a check of the function's arguments without the constant
    /// `Range`s of its whole-number parameters, for when every call proves
    /// them, or `None` when that leaves nothing to check. `checked` is what
    /// its whole check checks.
    fn unproven_check(
        &self,
        checking: &Checking,
        place: &CheckPlace,
        checked: &[Checked],
    ) -> Option<String> {
        let left: Vec<Vec<ConstraintUse>> = (checked.iter())
            .map(|(_, ty, constraints, _)| {
                (constraints.iter())
                    .filter(|constraint| {
                        *ty != Type::Int
                            || self.constant_range(checking.context, constraint).is_none()
                    })
                    .cloned()
                    .collect()
            })
            .collect();

        // Parameters with nothing left to check aren't passed to it.
        let (rest, arguments): (Vec<Checked>, Vec<String>) =
            (checked.iter().zip(&left).zip(checking.arguments()))
                .filter(|(((_, _, _, written), left), _)| {
                    !left.is_empty() || written.is_some_and(has_contents_constraint)
                })
                .map(|(((name, ty, _, written), left), argument)| {
                    (
                        (name.clone(), ty.clone(), left.as_slice(), *written),
                        argument,
                    )
                })
                .unzip();

        let name = format!("rest_{}", checking.function);
        self.operation_check(&name, place, &rest, &arguments)
    }

    /// The call to a check of the function's arguments without the
    /// constant `Range`s of its whole-number parameters or the constraints
    /// in `knowable` (from `provable_known`), for when every call proves
    /// the one and is known to keep the other, or `None` when that leaves
    /// nothing to check. `checked` is what its whole check checks.
    fn unknown_check(
        &self,
        checking: &Checking,
        place: &CheckPlace,
        checked: &[Checked],
        knowable: &[Knowable],
    ) -> Option<String> {
        let left: Vec<Vec<ConstraintUse>> = (checked.iter().enumerate())
            .map(|(index, (_, ty, constraints, _))| {
                let known = (knowable.iter())
                    .find(|(at, _)| *at == index)
                    .map_or(&[][..], |(_, known)| known.as_slice());

                (constraints.iter())
                    .filter(|constraint| {
                        *ty != Type::Int
                            || self.constant_range(checking.context, constraint).is_none()
                    })
                    .filter(|constraint| !known.contains(constraint))
                    .cloned()
                    .collect()
            })
            .collect();

        // Parameters with nothing left to check aren't passed to it.
        let (rest, arguments): (Vec<Checked>, Vec<String>) =
            (checked.iter().zip(&left).zip(checking.arguments()))
                .filter(|(((_, _, _, written), left), _)| {
                    !left.is_empty() || written.is_some_and(has_contents_constraint)
                })
                .map(|(((name, ty, _, written), left), argument)| {
                    (
                        (name.clone(), ty.clone(), left.as_slice(), *written),
                        argument,
                    )
                })
                .unzip();

        let name = format!("known_{}", checking.function);
        self.operation_check(&name, place, &rest, &arguments)
    }

    /// The call to a check of just the constant `Range`s of the function's
    /// whole-number parameters, for a call to make before it calls the
    /// function, when they're all it checks (`rest` is `None`). `checked`
    /// is what its whole check checks.
    fn range_check(
        &self,
        checking: &Checking,
        place: &CheckPlace,
        checked: &[Checked],
        rest: Option<&String>,
    ) -> Option<String> {
        if rest.is_some() {
            return None;
        }

        let ranges: Vec<Vec<ConstraintUse>> = (checked.iter())
            .map(|(_, ty, constraints, _)| {
                (constraints.iter())
                    .filter(|constraint| {
                        *ty == Type::Int
                            && self.constant_range(checking.context, constraint).is_some()
                    })
                    .cloned()
                    .collect()
            })
            .collect();

        let (kept, arguments): (Vec<Checked>, Vec<String>) =
            (checked.iter().zip(&ranges).zip(checking.arguments()))
                .filter(|((_, ranges), _)| !ranges.is_empty())
                .map(|(((name, ty, _, written), ranges), argument)| {
                    (
                        (name.clone(), ty.clone(), ranges.as_slice(), *written),
                        argument,
                    )
                })
                .unzip();

        let name = format!("range_{}", checking.function);
        self.operation_check(&name, place, &kept, &arguments)
    }

    /// The marker line a call to `function` that would check its `Range`s
    /// itself writes before the call, with the C name of each parameter
    /// whose `Range` it would check and the argument it passes.
    pub fn checked_call_line(&self, function: &str, arguments: Vec<(String, String)>) -> String {
        let mut calls = self.checked_calls.borrow_mut();
        let (parameters, passed): (Vec<String>, Vec<String>) = arguments.into_iter().unzip();

        calls.push(CheckedCall {
            function: function.to_string(),
            parameters,
        });

        format!("{MARK}c{}{MARK}{}", calls.len() - 1, passed.join(", "))
    }

    /// The values `constraint`, written in `context`, allows, when it's the
    /// built-in `Range` with constant ends and no `or`.
    pub(crate) fn constant_range(&self, context: &str, constraint: &ConstraintUse) -> Option<Span> {
        let declared = (self.model.resolve(context, None, &constraint.name))
            .is_some_and(|found| found.kind == SymbolKind::Constraint);

        if constraint.each
            || constraint.error.is_some()
            || declared
            || constraint.name.text() != "Range"
        {
            return None;
        }

        let [low, high] = constraint.arguments.as_slice() else {
            return None;
        };

        let low = evaluate(self.program, &self.model, context, low)?;
        let high = evaluate(self.program, &self.model, context, high)?;

        Some(Span::new(low, high))
    }

    /// The line a function starts with in place of its argument check,
    /// `whole`, when some of it is `Range`s its calls could prove; `rest`
    /// is the check without them, if anything's left, and `ranges` the
    /// check of just them (`range_check`). `narrowed` is the function's
    /// signature and the one to put in its place when every call proves or
    /// checks those `Range`s, if that's narrower.
    fn proven_check_line(
        &self,
        function: &str,
        (whole, rest, ranges, known): (String, Option<String>, Option<String>, Known),
        assumed: Vec<String>,
        narrowed: Option<(String, String)>,
    ) -> String {
        let mut checks = self.proven_ranges.borrow_mut();

        checks.push(ProvenCheck {
            function: function.to_string(),
            whole,
            rest,
            assumed,
            narrowed,
            ranges,
            known,
        });

        format!("{MARK}{}{MARK}", checks.len() - 1)
    }

    /// Puts each function's argument check in place of its marker in
    /// `texts`, every function written: without the `Range`s its calls
    /// prove when they all prove them, and otherwise whole. A function
    /// whose calls all prove them, or a few check them themselves, takes
    /// those parameters in narrower C types, in its definition and in its
    /// prototype among `prototypes`. Calls renamed for proving or checking
    /// them call the function by its own name again, and a check function
    /// nothing calls any more isn't written. An `@extern` function's entry
    /// point that gains nothing is taken out, and the version Croft calls
    /// gets the C name back (see `entry_points.rs`).
    pub fn settle_proven_ranges(&self, written: &mut [&mut String], prototypes: &mut Vec<String>) {
        let checks = std::mem::take(&mut *self.proven_ranges.borrow_mut());
        let calls = std::mem::take(&mut *self.checked_calls.borrow_mut());
        let entries = std::mem::take(&mut *self.entry_points.borrow_mut());

        if checks.is_empty() && calls.is_empty() {
            return;
        }

        // A check function can call a function too, working out a
        // constraint's arguments.
        let mut bodies: Vec<String> = (self.checks.borrow().iter())
            .map(|(_, body)| body.clone())
            .collect();

        let mut texts: Vec<&mut String> = written.iter_mut().map(|text| &mut **text).collect();
        texts.extend(bodies.iter_mut());

        let count = |texts: &[&mut String], name: &str| -> usize {
            texts.iter().map(|text| count_name(text, name)).sum()
        };

        let mut dropped = Vec::new();
        let mut merged = Vec::new();

        for (index, check) in checks.iter().enumerate() {
            let proven = count(&texts, &format!("{PROVEN}{}", check.function));
            let known = count(&texts, &format!("{KNOWN}{}", check.function));
            let checking = count(&texts, &format!("{CHECKED}{}", check.function));

            // The function's own definition names it once.
            let others = count(&texts, &check.function).saturating_sub(1);

            let calls_check = checking > 0
                && checking <= MOST_CHECKED_CALLS
                && check.ranges.is_some()
                && check.narrowed.is_some();

            let left_out = others == 0 && ((proven + known > 0 && checking == 0) || calls_check);

            // An `@extern` function's entry point makes one known call. It's
            // worth keeping only when the version Croft calls leaves out
            // checks, and Croft calls it too.
            let entry = entries.iter().find(|entry| entry.inside == check.function);
            let inside = (proven + known + checking + others).saturating_sub(1);
            let merge = entry.filter(|_| !left_out || inside == 0);

            if let Some(entry) = merge {
                merged.push(entry);

                let held = texts.iter_mut().find(|text| text.contains(&entry.text));
                debug_assert!(held.is_some(), "no entry point {}", entry.outside);

                if let Some(text) = held {
                    **text = text.replacen(&entry.text, "", 1);
                }

                prototypes.retain(|prototype| *prototype != entry.prototype);
            }

            let left_out = left_out && merge.is_none();

            // Every call was known to keep the constraints only a known
            // argument proves, as well as proving the `Range`s.
            let all_known = left_out && proven == 0 && checking == 0;
            let unknown = check.known.clone().filter(|_| all_known);

            let lines: Vec<String> = match left_out {
                true => {
                    dropped.push(check_name(&check.whole));

                    if let Some((signature, narrowed)) = &check.narrowed {
                        for text in texts.iter_mut() {
                            if text.contains(signature.as_str()) {
                                **text = text.replace(signature.as_str(), narrowed);
                            }
                        }

                        for prototype in prototypes.iter_mut() {
                            if *prototype == format!("{signature};") {
                                *prototype = format!("{narrowed};");
                            }
                        }
                    }

                    let left = match &unknown {
                        Some(left) => {
                            dropped.extend(check.rest.as_deref().map(check_name));
                            left.clone()
                        }
                        None => check.rest.clone(),
                    };

                    (check.assumed.iter())
                        .map(|condition| format!("CROFT_ASSUME({condition});"))
                        .chain(left)
                        .collect()
                }
                false => {
                    dropped.extend(check.rest.as_deref().map(check_name));
                    vec![check.whole.clone()]
                }
            };

            if unknown.is_none() {
                dropped.extend(check.known.iter().flatten().map(|call| check_name(call)));
            }

            if !(left_out && calls_check) {
                dropped.extend(check.ranges.as_deref().map(check_name));
            }

            let marker = format!("{MARK}{index}{MARK}");

            for text in texts.iter_mut() {
                if text.contains(&marker) {
                    **text = put_lines(text, &marker, &lines);
                }
            }

            // Each call that checks its arguments itself does so now, or
            // leaves it to the function.
            for (at, call) in calls.iter().enumerate() {
                if call.function != check.function {
                    continue;
                }

                let ranges = check.ranges.as_deref().filter(|_| left_out && calls_check);
                let marker = format!("{MARK}c{at}{MARK}");

                for text in texts.iter_mut() {
                    let Some(passed) = marked_arguments(text, &marker) else {
                        continue;
                    };

                    let lines: Vec<String> = (ranges.iter())
                        .map(|ranges| {
                            let arguments: Vec<(String, String)> =
                                (call.parameters.iter().cloned())
                                    .zip(passed.clone())
                                    .collect();

                            with_arguments(ranges, &arguments)
                        })
                        .collect();

                    **text = put_lines(text, &marker, &lines);
                }
            }
        }

        // A call to a function with no argument check left to settle.
        for (at, _) in calls.iter().enumerate() {
            let marker = format!("{MARK}c{at}{MARK}");

            for text in texts.iter_mut() {
                if text.contains(&marker) {
                    **text = put_lines(text, &marker, &[]);
                }
            }
        }

        for text in texts.iter_mut() {
            for renamed in [PROVEN, KNOWN, CHECKED] {
                if text.contains(renamed) {
                    **text = text.replace(renamed, "");
                }
            }
        }

        debug_assert!(texts.iter().all(|text| !text.contains(MARK)));

        for entry in merged {
            for text in texts.iter_mut() {
                **text = renamed(text, &entry.inside, &entry.outside);
            }

            for prototype in prototypes.iter_mut() {
                *prototype = renamed(prototype, &entry.inside, &entry.outside);
            }
        }

        // Each check function's own definition names it once.
        let unused: Vec<String> = (dropped.into_iter())
            .filter(|name| count(&texts, name) <= 1)
            .collect();

        let mut kept = self.checks.borrow_mut();

        for ((_, body), settled) in kept.iter_mut().zip(bodies) {
            *body = settled;
        }

        kept.retain(|(prototype, _)| {
            !unused
                .iter()
                .any(|name| prototype.contains(&format!(" {name}(")))
        });
    }
}

/// The arguments written after `marker` on its line in `text`, if it's
/// there.
fn marked_arguments(text: &str, marker: &str) -> Option<Vec<String>> {
    let at = text.find(marker)? + marker.len();
    let end = text[at..].find('\n').map_or(text.len(), |found| at + found);

    Some(text[at..end].split(", ").map(str::to_string).collect())
}

/// `call`, a call to a check of a function's parameters such as
/// `croft_check_range_A_f(p_a, p_b);`, made with the arguments a call to the
/// function passes instead, from `arguments` (each parameter's C name and
/// the argument for it).
fn with_arguments(call: &str, arguments: &[(String, String)]) -> String {
    let Some((name, list)) = call.split_once('(') else {
        return call.to_string();
    };

    let passed: Vec<String> = (list.trim_end_matches(");").split(", "))
        .map(|parameter| {
            (arguments.iter())
                .find(|(name, _)| name == parameter)
                .map_or(parameter.to_string(), |(_, argument)| argument.clone())
        })
        .collect();

    format!("{name}({});", passed.join(", "))
}

/// The name a check's call calls: `croft_check_X` in `croft_check_X(a, b);`.
fn check_name(call: &str) -> String {
    call.split('(').next().unwrap_or(call).trim().to_string()
}

/// `text` with the line holding `marker` set to `lines`, each at its
/// indent, or taken out when there are none.
fn put_lines(text: &str, marker: &str, lines: &[String]) -> String {
    let Some(at) = text.find(marker) else {
        return text.to_string();
    };

    let start = text[..at].rfind('\n').map_or(0, |found| found + 1);
    let end = text[at..]
        .find('\n')
        .map_or(text.len(), |found| at + found + 1);
    let indent = &text[start..at];

    let written: String = (lines.iter())
        .map(|line| format!("{indent}{line}\n"))
        .collect();

    format!("{}{written}{}", &text[..start], &text[end..])
}

/// Where `name` is written in `text` as a whole C name.
fn whole_names<'t>(text: &'t str, name: &'t str) -> impl Iterator<Item = usize> + 't {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';

    text.match_indices(name)
        .map(|(at, _)| at)
        .filter(move |at| {
            let before = text[..*at].chars().next_back();
            let after = text[at + name.len()..].chars().next();

            !before.is_some_and(is_part) && !after.is_some_and(is_part)
        })
}

/// How many times `name` is written in `text` as a whole C name.
fn count_name(text: &str, name: &str) -> usize {
    whole_names(text, name).count()
}

/// `text` with `name` written as `new` wherever it's a whole C name.
fn renamed(text: &str, name: &str, new: &str) -> String {
    let mut out = String::new();
    let mut last = 0;

    for at in whole_names(text, name) {
        out.push_str(&text[last..at]);
        out.push_str(new);
        last = at + name.len();
    }

    out.push_str(&text[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::{count_name, marked_arguments, put_lines, renamed, with_arguments};

    #[test]
    fn reads_the_arguments_after_a_marker() {
        let text =
            "    f->t_1 = 2;\n    \u{1}c0\u{1}f->t_10, v_kept\n    A_f(f->t_10, v_kept, &t);\n";

        assert_eq!(
            marked_arguments(text, "\u{1}c0\u{1}"),
            Some(vec!["f->t_10".to_string(), "v_kept".to_string()])
        );
        assert_eq!(marked_arguments(text, "\u{1}c1\u{1}"), None);
    }

    #[test]
    fn checks_a_call_s_own_arguments() {
        let arguments = [
            ("p_a".to_string(), "t_7".to_string()),
            ("p_b".to_string(), "v_kept".to_string()),
        ];

        assert_eq!(
            with_arguments("croft_check_range_A_f(p_a, p_b);", &arguments),
            "croft_check_range_A_f(t_7, v_kept);"
        );
    }

    #[test]
    fn counts_whole_names_only() {
        let text = "A_f(1); A_f2(2); croft_proven_A_f(3); x = A_f;";

        assert_eq!(count_name(text, "A_f"), 2);
        assert_eq!(count_name(text, "croft_proven_A_f"), 1);
    }

    #[test]
    fn renames_whole_names_only() {
        let text = "A_f(1); A_f2(2); croft_check_A_f(3); x = A_f;";

        assert_eq!(
            renamed(text, "A_f", "B_g"),
            "B_g(1); A_f2(2); croft_check_A_f(3); x = B_g;"
        );
    }

    #[test]
    fn puts_or_takes_out_the_marked_line() {
        let text = "{\n    \u{1}0\u{1}\n    f();\n}\n";
        let lines = ["a(p_a);".to_string(), "b(p_b);".to_string()];

        assert_eq!(
            put_lines(text, "\u{1}0\u{1}", &lines),
            "{\n    a(p_a);\n    b(p_b);\n    f();\n}\n"
        );
        assert_eq!(put_lines(text, "\u{1}0\u{1}", &[]), "{\n    f();\n}\n");
    }
}
