//! Inferred sizes: the most a `let` that `set` changes, or a private
//! function's result or parameter, can hold, worked out from every value it
//! can be given, and the longest string or `Bytes` a literal or a join
//! makes. Each round writes the whole program with the sizes the last round
//! found and notes what every such value was given, until nothing changes.
//! A `Length` written by hand always wins, and anything still growing after
//! a few rounds falls back to the shared size.
//!
//! A private function's whole-number parameter with no `Range` is worked
//! out the same way: when every call passes a number whose range is known,
//! the parameter takes the lowest and highest of them all, so the body's
//! arithmetic on it is worked out in an `int` on the Z80, as it is for a
//! parameter whose `Range` is written. The calls have worked out their
//! ranges from bounds the program checks, so a call can't pass anything
//! outside it. A parameter whose range is still changing after a few
//! rounds, or a program whose sizes never settle, gets none.
//!
//! Such a function's whole-number result with no `Range` gets the lowest
//! and highest of every number its body gives back, so a caller knows them
//! as it would a `Range`: a native given the result needs no check, and a
//! `let` with a `Range` it fits needs none either.

use std::collections::{HashMap, HashSet};

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::{ExprId, FunctionDecl};
use croft_syntax::span::Span;

use crate::function::range::Span as Values;
use crate::types::bounds::{is_bytes, is_string, list_item};
use crate::value_sizes::{SizeSource, SHARED_BYTES, SHARED_STRING};
use crate::{Generator, TargetError};

/// The rounds after which a size still changing falls back to the target's
/// default, so the rest can settle, besides one for each call in the
/// program's longest chain of calls.
const GIVE_UP_AFTER: usize = 10;

/// The most rounds `settle_sizes` writes, besides one for each call in the
/// program's longest chain of calls.
const MOST_ROUNDS: usize = 16;

/// Where a function's inferred result range is kept among its parameters'
/// (`Inferred::ranges`), after any place a parameter can have.
pub const RESULT: usize = usize::MAX;

/// The name the ranges of a port's `operation`'s parameters are kept
/// under among functions' (`Inferred::ranges`): no Croft name has `::`.
pub fn operation_key(port: &Resolved, operation: &str) -> Resolved {
    Resolved {
        context: port.context.clone(),
        name: format!("{}::{operation}", port.name),
        kind: port.kind,
    }
}

/// Why a `let` that `set` changes keeps the shared size.
pub const SET_FROM_ITSELF: &str = "set from itself in a loop";

/// Why a size still growing after `GIVE_UP_AFTER` rounds keeps the
/// target's default.
pub const STILL_GROWING: &str = "its size keeps growing through calls";

/// The sizes worked out so far, which the next round is written with.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Inferred {
    /// Each `let` that `set` changes, by its first value's id: the widest
    /// value it was given.
    pub lets: HashMap<ExprId, Type>,
    /// The value, as written, that gave each tracked `let` its widest.
    pub lets_from: HashMap<ExprId, String>,
    /// Each private string or `Bytes` parameter with no `Length`, by its
    /// function and place: the widest argument any call passes.
    pub parameters: HashMap<(Resolved, usize), Type>,
    /// Each private whole-number parameter with no `Range`, by its
    /// function and place: the lowest and highest number any call passes,
    /// or nothing when a call passes one whose range isn't known.
    pub ranges: HashMap<(Resolved, usize), Option<Values>>,
    /// Each constant with no `Length`, by its name: what its value holds.
    pub constants: HashMap<Resolved, Type>,
    /// The most characters and `Bytes` values a join makes.
    pub longest: (i64, i64),
    /// The most characters and `Bytes` values a literal has.
    pub literals: (i64, i64),
    /// `let`s whose size kept changing, which keep the shared size.
    pub given_up_lets: HashSet<ExprId>,
    /// Parameters whose size kept changing, which keep their declared type.
    pub given_up_parameters: HashSet<(Resolved, usize)>,
    /// Results whose size kept changing, which keep their declared type.
    pub given_up_results: HashSet<Resolved>,
    /// Parameters whose range kept changing, which get none.
    pub given_up_ranges: HashSet<(Resolved, usize)>,
    /// Values the last round found would need more than any string or
    /// `Bytes` can hold.
    pub too_long: Vec<TooLong>,
    /// Values the last round found no size for.
    pub no_size: Vec<Unsized>,
}

/// What one round of writing the program saw.
#[derive(Debug, Default)]
pub struct Seen {
    /// The widest value each tracked `let` was given.
    pub lets: HashMap<ExprId, Type>,
    /// The value, as written, that gave each tracked `let` its widest.
    pub lets_from: HashMap<ExprId, String>,
    /// The widest argument each private parameter was given.
    pub parameters: HashMap<(Resolved, usize), Type>,
    /// The range of the numbers each private whole-number parameter was
    /// given, as `Inferred::ranges` keeps it.
    pub ranges: HashMap<(Resolved, usize), Option<Values>>,
    /// What each function's body gave back.
    pub results: HashMap<Resolved, Type>,
    /// What each constant with no `Length` was given.
    pub constants: HashMap<Resolved, Type>,
    /// Values asked to hold more than any string or `Bytes` can.
    pub too_long: Vec<TooLong>,
    /// Values whose size the compiler can't work out.
    pub no_size: Vec<Unsized>,
}

/// A value with no `Length` whose size the compiler can't work out, such
/// as a string set from itself in a loop: where its name is declared, and
/// the message asking for a `Length`.
#[derive(Debug, Clone, PartialEq)]
pub struct Unsized {
    /// Where its name is declared.
    pub span: Span,
    /// What to tell the user.
    pub message: String,
}

/// A value whose inferred size is more than any string or `Bytes` holds.
#[derive(Debug, Clone, PartialEq)]
pub struct TooLong {
    /// Where its name is declared.
    pub span: Span,
    /// What it is, which decides the message.
    pub place: TooLongPlace,
    /// How many characters or values it was asked to hold.
    pub asked: i64,
    /// Whether it's `Bytes` rather than a string.
    pub bytes: bool,
}

/// The kind of value that's too long, with the names its message uses.
#[derive(Debug, Clone, PartialEq)]
pub enum TooLongPlace {
    /// A `let`, with the text of its first value.
    Let { name: String, first: String },
    /// A function's result, named as `Start.greeting`.
    Result { function: String },
    /// What a call gives a parameter of a function: the argument as
    /// written, and the most the parameter's `Length` allows, if it has one.
    Argument {
        function: String,
        name: String,
        value: String,
        most: Option<i64>,
    },
}

impl<'a> Generator<'a> {
    /// Works out every inferred size, as described at the top of this
    /// file, leaving the generator as it was apart from them.
    pub fn settle_sizes(&self) {
        let saved = self.save_state();
        self.settling.set(true);

        let mut settled = false;

        // A size passed along a chain of calls takes a round for each
        // call, so a long chain still settles before anything is given up.
        let give_up_after = GIVE_UP_AFTER + self.facts.call_depth;
        let most_rounds = MOST_ROUNDS + self.facts.call_depth;

        for round in 0..most_rounds {
            *self.seen.borrow_mut() = Seen::default();
            self.longest_asked.set((0, 0));
            self.literals_asked.set((0, 0));

            self.write_bodies();
            self.restore_state(&saved);

            let seen = self.seen.take();
            let current = self.inferred.borrow().clone();
            let mut next = self.next_sizes(&current, &seen);
            let mut results = seen.results;

            for given_up in &current.given_up_results {
                results.remove(given_up);
            }

            if next == current && results == *self.results.borrow() {
                settled = true;
                break;
            }

            if round + 1 >= give_up_after {
                give_up_changing(&current, &mut next, &mut results, &self.results.borrow());
            }

            *self.inferred.borrow_mut() = next;
            *self.results.borrow_mut() = results;
        }

        // Still changing: the longest string any value can be is no longer
        // known, so it's the most any string holds, and no parameter's
        // range is known either.
        if !settled {
            let mut inferred = self.inferred.borrow_mut();
            inferred.longest = (self.max_length(), self.max_length());
            inferred.ranges.clear();
        }

        self.settling.set(false);
        *self.seen.borrow_mut() = Seen::default();
    }

    /// The sizes the next round is written with, from what this one saw.
    fn next_sizes(&self, current: &Inferred, seen: &Seen) -> Inferred {
        let mut lets = seen.lets.clone();
        let mut parameters = seen.parameters.clone();
        let mut lets_from = seen.lets_from.clone();
        let mut ranges = seen.ranges.clone();

        lets.retain(|key, _| !current.given_up_lets.contains(key));
        lets_from.retain(|key, _| lets.contains_key(key));
        parameters.retain(|key, _| !current.given_up_parameters.contains(key));
        ranges.retain(|key, _| !current.given_up_ranges.contains(key));

        let (text, bytes) = self.longest_asked.get();
        let literals = self.literals_asked.get();

        Inferred {
            lets,
            lets_from,
            parameters,
            ranges,
            constants: seen.constants.clone(),
            longest: (text.min(self.max_length()), bytes.min(self.max_length())),
            literals: (
                literals.0.min(self.max_length()),
                literals.1.min(self.max_length()),
            ),
            given_up_lets: current.given_up_lets.clone(),
            given_up_parameters: current.given_up_parameters.clone(),
            given_up_results: current.given_up_results.clone(),
            given_up_ranges: current.given_up_ranges.clone(),
            too_long: seen.too_long.clone(),
            no_size: seen.no_size.clone(),
        }
    }

    /// The errors for every value whose inferred size is more than any
    /// string or `Bytes` can hold, or that the compiler can't work out,
    /// each at the place it's about and naming the `Length` to give it.
    pub(crate) fn too_long_errors(&self) -> Vec<TargetError> {
        let inferred = self.inferred.borrow();

        let mut found: Vec<(Span, String)> = (inferred.too_long.iter())
            .map(|value| (value.span, too_long_message(value, self.max_length())))
            .chain((inferred.no_size.iter()).map(|value| (value.span, value.message.clone())))
            .chain(self.unsized_results())
            .collect();

        found.sort_by_key(|(span, _)| (span.source.0, span.line, span.column));
        found.dedup_by(|a, b| a.0 == b.0);

        (found.into_iter())
            .map(|(span, message)| TargetError {
                message,
                span: Some(span),
            })
            .collect()
    }

    /// The errors for each function whose string or `Bytes` result kept
    /// growing through calls, so the compiler can't work out its size.
    fn unsized_results(&self) -> Vec<(Span, String)> {
        let inferred = self.inferred.borrow();
        let mut found = Vec::new();

        for function in &inferred.given_up_results {
            let Some(decl) = self.function_decl(function) else {
                continue;
            };

            let Some(written) = &decl.return_type else {
                continue;
            };

            let ty = self.function_result(&function.context, decl);

            if !is_inferable(&ty) || self.has_result_length(function) {
                continue;
            }

            let message = format!(
                "the compiler can't work out how long `{}`'s result gets, since what its body \
                 gives back keeps growing through calls: give it a `Length`, such as `{}`",
                function.name,
                with_length(&written.text(), &ty)
            );

            found.push((decl.name.span, message));
        }

        found
    }

    /// Notes a value whose size the compiler can't work out.
    pub(crate) fn see_unsized(&self, value: Unsized) {
        self.seen.borrow_mut().no_size.push(value);
    }

    /// Notes `given`, a value given to the `let` whose first value is
    /// `key`, written as `from`.
    pub(crate) fn see_let(&self, key: ExprId, given: &Type, from: String) {
        let mut seen = self.seen.borrow_mut();

        let widest = match seen.lets.get(&key) {
            Some(earlier) => self.wider(earlier, given),
            None => given.clone(),
        };

        let wider = match seen.lets.get(&key) {
            Some(earlier) => self.held(given) > self.held(earlier),
            None => true,
        };

        if wider {
            seen.lets_from.insert(key, from);
        }

        seen.lets.insert(key, widest);
    }

    /// The widest value the `let` whose first value is `key` was given so
    /// far this round.
    pub(crate) fn seen_let(&self, key: ExprId) -> Option<Type> {
        self.seen.borrow().lets.get(&key).cloned()
    }

    /// Notes `given`, an argument passed to the parameter at `index` of
    /// `function`.
    pub(crate) fn see_argument(&self, function: &Resolved, index: usize, given: &Type) {
        let mut seen = self.seen.borrow_mut();
        let key = (function.clone(), index);
        let widest = match seen.parameters.get(&key) {
            Some(earlier) => self.wider(earlier, given),
            None => given.clone(),
        };

        seen.parameters.insert(key, widest);
    }

    /// Notes `given`, the range of a whole number passed to the parameter at
    /// `index` of `function` (or given back, at `RESULT`), or nothing when
    /// it isn't known. While sizes
    /// settle, it's kept for the next round. Once they have, every call
    /// must pass a number inside the range the parameter was given, which
    /// `check_inferred_ranges` makes sure of.
    pub(crate) fn see_argument_range(
        &self,
        function: &Resolved,
        index: usize,
        given: Option<Values>,
    ) {
        let key = (function.clone(), index);

        if !self.settling.get() {
            if let Some(range) = self.settled_range(&key) {
                if !given.is_some_and(|given| given.is_inside(range)) {
                    self.ranges_broken.borrow_mut().push(key);
                }
            }

            return;
        }

        let mut seen = self.seen.borrow_mut();

        let widest = match seen.ranges.get(&key) {
            Some(earlier) => earlier.zip(given).map(|(earlier, given)| {
                Values::new(earlier.low.min(given.low), earlier.high.max(given.high))
            }),
            None => given,
        };

        seen.ranges.insert(key, widest);
    }

    /// The error for a call written once sizes settled that passed a
    /// parameter a number outside the range it was given, which would be a
    /// bug in Croft: the body works with the number as if it were inside.
    pub(crate) fn inferred_ranges_broken(&self) -> Option<TargetError> {
        let broken = self.ranges_broken.borrow();
        let (function, index) = broken.first()?;

        if *index == RESULT {
            return Some(TargetError {
                message: format!(
                    "internal error: `{}` gives back a number outside the range Croft worked \
                     out for its result",
                    function.name
                ),
                span: None,
            });
        }

        Some(TargetError {
            message: format!(
                "internal error: a call to `{}` passes its parameter {} a number outside \
                 the range Croft worked out for it",
                function.name.replace("::", "."),
                index + 1
            ),
            span: None,
        })
    }

    /// Whether `function`'s whole-number parameters with no `Range` get one
    /// from every call: one whose sizes are inferred, as every call is in
    /// sight, that never runs as a task and takes no `Next`, since a chain
    /// calls it from where its calls can't be seen.
    pub fn infers_ranges(&self, function: &Resolved) -> bool {
        if !self.infers_sizes(function) {
            return false;
        }

        if self.facts.spawned.contains(function) || self.facts.stepped.contains(function) {
            return false;
        }

        let parameters = self.parameters_of(function);

        !(parameters.iter()).any(|(_, ty)| matches!(ty, Type::Next(_)))
    }

    /// Whether `function`'s whole-number result with no `Range` gets the
    /// range of every number its body can give back: one whose parameters
    /// get ranges from their calls (`infers_ranges`), as every call to it
    /// is in sight. The range is kept as its parameters' are, at `RESULT`.
    pub fn infers_result_range(&self, function: &Resolved) -> bool {
        self.infers_ranges(function)
            && self.declared_result_of(function) == Type::Int
            && self.result_range(function).is_none()
    }

    /// The numbers a call to `function` can give back, worked out from its
    /// body (`infers_result_range`), when they're known and settled.
    pub fn inferred_result_range(&self, function: &Resolved) -> Option<Values> {
        match self.infers_result_range(function) {
            true => self.inferred_range(function, RESULT),
            false => None,
        }
    }

    /// The range every call passes the whole-number parameter at `index` of
    /// `function` a number inside, when it's known and settled.
    pub fn inferred_range(&self, function: &Resolved, index: usize) -> Option<Values> {
        if !self.infers_ranges(function) {
            return None;
        }

        self.settled_range(&(function.clone(), index))
    }

    /// The range every call to `operation` of `port` passes its
    /// whole-number parameter at `index` a number inside, when it's known
    /// and settled. Every call to a port's operation is in sight, so each
    /// one is noted, as `see_operation_range` says.
    pub fn operation_call_range(
        &self,
        port: &Resolved,
        operation: &str,
        index: usize,
    ) -> Option<Values> {
        self.settled_range(&(operation_key(port, operation), index))
    }

    /// The range kept at `key` once sizes settled, unless it kept changing.
    fn settled_range(&self, key: &(Resolved, usize)) -> Option<Values> {
        let inferred = self.inferred.borrow();

        if inferred.given_up_ranges.contains(key) {
            return None;
        }

        inferred.ranges.get(key).copied().flatten()
    }

    /// Notes `returned`, what the body of `function` gave back.
    pub(crate) fn see_result(&self, function: &Resolved, returned: &Type) {
        let mut seen = self.seen.borrow_mut();
        let widest = match seen.results.get(function) {
            Some(earlier) => self.wider(earlier, returned),
            None => returned.clone(),
        };

        seen.results.insert(function.clone(), widest);
    }

    /// Notes `value`, what the constant `constant` holds.
    pub(crate) fn see_constant(&self, constant: &Resolved, value: Type) {
        self.seen
            .borrow_mut()
            .constants
            .insert(constant.clone(), value);
    }

    /// Notes a value that needs more than any string or `Bytes` holds.
    pub(crate) fn see_too_long(&self, too_long: TooLong) {
        self.seen.borrow_mut().too_long.push(too_long);
    }

    /// Starts counting the characters and values literals and joins ask
    /// for, giving back what was counted before, for `asked_since`.
    pub(crate) fn start_asking(&self) -> (i64, i64) {
        self.asked.replace((0, 0))
    }

    /// The most characters and values literals and joins asked for since
    /// `start_asking` gave back `before`, which is counted again.
    pub(crate) fn asked_since(&self, before: (i64, i64)) -> (i64, i64) {
        let asked = self.asked.get();
        self.asked
            .set((before.0.max(asked.0), before.1.max(asked.1)));

        asked
    }

    /// Notes that a join makes `length` characters, or `Bytes` values when
    /// `bytes`.
    pub(crate) fn ask(&self, length: i64, bytes: bool) {
        self.asked.set(longer(self.asked.get(), length, bytes));
        self.longest_asked
            .set(longer(self.longest_asked.get(), length, bytes));
    }

    /// Notes that a literal has `length` characters, or `Bytes` values when
    /// `bytes`.
    pub(crate) fn ask_literal(&self, length: i64, bytes: bool) {
        self.asked.set(longer(self.asked.get(), length, bytes));
        self.literals_asked
            .set(longer(self.literals_asked.get(), length, bytes));
    }

    /// The most characters, values or items any string, `Bytes`, list, map
    /// or set holds on the target: its `max_length`.
    pub fn max_length(&self) -> i64 {
        self.sizes.max_length
    }

    /// Whether the C keeps every length in 32 bits on the target, because
    /// its `max_length` is more than 16 bits count. Each takes 4 bytes then.
    pub fn has_32_bit_lengths(&self) -> bool {
        self.sizes.long_lengths()
    }

    /// The bytes a `croft_length` takes on the target: 2, or 4 when it
    /// has 32-bit lengths.
    pub fn length_bytes(&self) -> i64 {
        match self.has_32_bit_lengths() {
            true => 4,
            false => 2,
        }
    }

    /// The most characters a string worked out only roughly can need, such
    /// as `repeat` with a count of any size: the longest `Length`, the
    /// shared string size, or the longest literal. Joins don't count
    /// here, so a rough string joined to more can't grow its own bound.
    pub fn rough_text(&self) -> i64 {
        (self.sizes.string_largest).max(self.inferred.borrow().literals.0)
    }

    /// The most values `Bytes` worked out only roughly can need, as
    /// `rough_text` for strings.
    pub fn rough_bytes(&self) -> i64 {
        (self.sizes.bytes_largest).max(self.inferred.borrow().literals.1)
    }

    /// The most characters any string in the program can need: the most a
    /// rough one can, or the longest join.
    pub fn longest_text(&self) -> i64 {
        self.rough_text().max(self.inferred.borrow().longest.0)
    }

    /// The most values any `Bytes` in the program can need, as
    /// `longest_text` for strings.
    pub fn longest_bytes(&self) -> i64 {
        self.rough_bytes().max(self.inferred.borrow().longest.1)
    }

    /// Whether every call to `function` is in sight, so its result and
    /// parameters get inferred sizes: a port or adapter function its module
    /// doesn't export, or any function but an `@extern` one, which C
    /// outside the program may call. Calls from other modules to an
    /// exported function are in sight too (decisions 1a and 2a).
    pub fn is_private(&self, function: &Resolved) -> bool {
        // A function held as a value of a signature is called where it
        // can't be seen, so it keeps its declared sizes, as an exported one
        // does.
        if self.function_decl(function).is_none() || self.facts.function_values.contains(function) {
            return false;
        }

        if !self.program.contexts.contains_key(&function.context) {
            return false;
        }

        match function.kind {
            SymbolKind::Operation => !self.is_exported(function),
            SymbolKind::Function => !self.is_extern(function),
            _ => false,
        }
    }

    /// Whether `function` is a context's function its `export` lists, or a
    /// service's operation its service's `export` lists, so code outside the
    /// context may call it, C outside the program too.
    pub fn is_exported(&self, function: &Resolved) -> bool {
        let Some(context) = self.program.contexts.get(&function.context) else {
            return false;
        };

        match function.kind {
            SymbolKind::Function => {
                // A generic's instance is exported when the generic is.
                let name = function.name.split('<').next().unwrap_or(&function.name);

                (context.exports.iter())
                    .any(|path| path.text() == name || path.text() == function.name)
            }
            _ => false,
        }
    }

    /// Whether `function` has `@extern` above it, so C outside the program
    /// may call it, wherever it's declared. `@export` alone only lets other
    /// modules use a function, and every call to it is in sight.
    pub fn is_extern(&self, function: &Resolved) -> bool {
        function.kind == SymbolKind::Function
            && self
                .function_decl(function)
                .is_some_and(|decl| decl.has("extern"))
    }

    /// How many characters or values a string or `Bytes` of `ty` holds,
    /// alone or in an `Option`, or 0 for anything else.
    fn held(&self, ty: &Type) -> i64 {
        match ty {
            Type::Option(item) => self.held(item),
            ty if is_string(ty) || is_bytes(ty) => self.bound(ty),
            _ => 0,
        }
    }

    /// The shared size for a value of `ty`, a string or `Bytes` alone or in
    /// an `Option`, with why inference gave up on it, if it did.
    pub(crate) fn default_source(&self, ty: &Type, reason: Option<&str>) -> SizeSource {
        if let Type::Option(item) = ty {
            return self.default_source(item, reason);
        }

        let reason = reason.map(str::to_string);

        if is_bytes(ty) || is_string(ty) {
            let shared = match is_bytes(ty) {
                true => SHARED_BYTES,
                false => SHARED_STRING,
            };

            return SizeSource::Default {
                shared: shared.to_string(),
                reason,
            };
        }

        // A collection's default is the list size, or the longest `Length`
        // on any of its type; anything else is sized by its type alone.
        match self.source_of(ty, SizeSource::Type) {
            SizeSource::Default { shared, .. } => SizeSource::Default { shared, reason },
            other => other,
        }
    }

    /// Whether `function`'s parameters, and its result when it has no
    /// `Length`, get inferred sizes: a private function or operation.
    pub fn infers_sizes(&self, function: &Resolved) -> bool {
        matches!(function.kind, SymbolKind::Function | SymbolKind::Operation)
            && self.is_private(function)
    }

    /// The declaration of a function or operation.
    pub fn function_decl(&self, function: &Resolved) -> Option<&'a FunctionDecl> {
        (self.program.contexts.get(&function.context))?
            .functions
            .iter()
            .find(|decl| decl.name.name == function.name)
    }

    /// The type the parameter at `index` of `function` is kept in: the
    /// widest argument any call passes, when it's a private string, `Bytes`
    /// or list with no `Length` that every call is known for, or else
    /// `declared`.
    pub(crate) fn inferred_parameter(
        &self,
        function: &Resolved,
        index: usize,
        declared: Type,
    ) -> Type {
        let inferable = matches!(declared, Type::String | Type::Bytes | Type::List(_));

        if !inferable || !self.infers_sizes(function) {
            return declared;
        }

        let has_length = (self.function_decl(function))
            .and_then(|decl| decl.parameters.as_ref()?.get(index))
            .is_some_and(|parameter| {
                (self.length_bound(&function.context, &parameter.constraints)).is_some()
            });

        if has_length {
            return declared;
        }

        let inferred = self.inferred.borrow();
        let key = (function.clone(), index);

        match inferred.parameters.get(&key) {
            // A list has room for as many items as the longest list a call
            // passes, and never fewer than its type gives it. Its items are
            // kept as declared, so a `Length` on them is still checked.
            Some(widest) if !inferred.given_up_parameters.contains(&key) => {
                match list_item(&declared) {
                    Some(item) if self.capacity(widest) > self.capacity(&declared) => {
                        self.list_with_room(item.clone(), self.capacity(widest))
                    }
                    Some(_) => declared,
                    None => self.owned_type(widest),
                }
            }
            _ => declared,
        }
    }
}

/// `asked` with `length` counted, as characters or as `Bytes` values when
/// `bytes`.
fn longer((text, values): (i64, i64), length: i64, bytes: bool) -> (i64, i64) {
    match bytes {
        true => (text, values.max(length)),
        false => (text.max(length), values),
    }
}

/// Moves every size that changed between `current` and `next`, or
/// `results` and `before`, to the sizes given up on, so the rest settle.
fn give_up_changing(
    current: &Inferred,
    next: &mut Inferred,
    results: &mut HashMap<Resolved, Type>,
    before: &HashMap<Resolved, Type>,
) {
    let lets: Vec<ExprId> = (next.lets.iter())
        .filter(|(key, ty)| current.lets.get(key) != Some(ty))
        .map(|(key, _)| *key)
        .collect();

    for key in lets {
        next.lets.remove(&key);
        next.given_up_lets.insert(key);
    }

    let parameters: Vec<(Resolved, usize)> = (next.parameters.iter())
        .filter(|(key, ty)| current.parameters.get(key) != Some(ty))
        .map(|(key, _)| key.clone())
        .collect();

    for key in parameters {
        next.parameters.remove(&key);
        next.given_up_parameters.insert(key);
    }

    let ranges: Vec<(Resolved, usize)> = (next.ranges.iter())
        .filter(|(key, range)| current.ranges.get(key) != Some(range))
        .map(|(key, _)| key.clone())
        .collect();

    for key in ranges {
        next.ranges.remove(&key);
        next.given_up_ranges.insert(key);
    }

    let changed: Vec<Resolved> = (results.iter())
        .filter(|(key, ty)| before.get(key) != Some(ty))
        .map(|(key, _)| key.clone())
        .collect();

    for key in changed {
        results.remove(&key);
        next.given_up_results.insert(key);
    }
}

/// `written`, the type of a value of the checker's type `ty`, with the
/// `Length` it would need, at the size a value with none held before sizes
/// were worked out: `String & Length(0, 32)`, or
/// `Option<String & Length(0, 32)>` for one that may be missing.
pub fn with_length(written: &str, ty: &Type) -> String {
    let most = match is_bytes(ty) || matches!(ty, Type::Option(item) if is_bytes(item)) {
        true => 64,
        false => 32,
    };

    match written
        .strip_prefix("Option<")
        .and_then(|inside| inside.strip_suffix('>'))
    {
        Some(inside) => format!("Option<{inside} & Length(0, {most})>"),
        None => format!("{written} & Length(0, {most})"),
    }
}

/// What a value too long for any string or `Bytes` is told: how much it
/// can hold, the most there is, `most`, and the `Length` that would keep it.
fn too_long_message(value: &TooLong, most: i64) -> String {
    let (unit, kind, written) = match value.bytes {
        true => ("values", "any `Bytes`", "Bytes"),
        false => ("characters", "any string", "String"),
    };

    let asked = value.asked;

    match &value.place {
        TooLongPlace::Let { name, first } => format!(
            "`{name}` can hold {asked} {unit}, more than {kind} can ({most}): give it a \
             `Length`, such as `let {name}: {written} & Length(0, 4000) = {first}`"
        ),
        TooLongPlace::Result { function } => format!(
            "`{function}` can give back {asked} {unit}, more than {kind} can ({most}): \
             give the result a `Length`, such as `: {written} & Length(0, 4000)`"
        ),
        TooLongPlace::Argument {
            function,
            name,
            value,
            most: length,
        } => format!(
            "what this call gives `{name}` in `{function}` can be {asked} {unit}, more than \
             {kind} can ({most}): keep it in a `let` with a `Length` first, such as `let \
             {name}: {written} & Length(0, {}) = {value}`",
            length.unwrap_or(4000)
        ),
    }
}

/// Whether a type is a string or `Bytes`, the values an inferred size is
/// worked out for, alone or as what an `Option` holds.
pub fn is_inferable(ty: &Type) -> bool {
    match ty {
        Type::Option(item) => is_inferable(item),
        Type::String | Type::Text(_) | Type::Borrowed(_) => true,
        ty => is_bytes(ty),
    }
}

/// Tests for sizes the compiler can't work out, and a long chain of calls
/// it can.
#[cfg(test)]
mod tests {
    use croft_syntax::SourceId;

    /// What building `source`, the one file `main.croft` of a program
    /// starting at `grow.run`, gives: its C, or the errors.
    fn build(source: &str) -> Result<(), String> {
        build_with(source, "")
    }

    /// `build`, with `settings` added to the `test` target in croft.toml.
    fn build_with(source: &str, settings: &str) -> Result<(), String> {
        let file = croft_syntax::parse(source, SourceId(0)).expect("valid syntax");
        let toml =
            format!("[package]\nname = \"grow\"\n\n[target.test]\nmain = \"grow.run\"\n{settings}");
        let manifest = croft_analysis::Manifest::parse(&toml, SourceId(999)).expect("valid");

        let mut program = croft_analysis::check(vec![file], Some(manifest))
            .unwrap_or_else(|errors| panic!("{errors:#?}"));
        program.sources = vec!["main.croft".to_string()];

        crate::generate(&program, "test").map(|_| ())
    }

    /// Two `let mut`s set from each other in a loop grow every time round,
    /// and so does a result giving one back.
    #[test]
    fn says_which_sizes_keep_growing() {
        let source = "module grow\n\n\
                      import { print } from std.console\n\n\
                      fn swapped(): String {\n  \
                        let mut a = \"x\"\n  \
                        let mut b = \"y\"\n  \
                        loop (let i: Int & Range(0, 3)) {\n    \
                          a = b + \"x\"\n    \
                          b = a\n  \
                        }\n  \
                        a\n\
                      }\n\n\
                      @io\nfn run() {\n  print(swapped())\n}\n";

        assert_eq!(
            build(source),
            Err(
                "main.croft:5:4: the compiler can't work out how long `swapped`'s result gets, \
                 since what its body gives back keeps growing through calls: give it a \
                 `Length`, such as `String & Length(0, 32)`\n\
                 main.croft:6:11: the compiler can't work out how long `a` gets, since what \
                 it's given keeps growing through calls: give it a `Length`, such as \
                 `let mut a: String & Length(0, 32) = \"x\"`\n\
                 main.croft:7:11: the compiler can't work out how long `b` gets, since what \
                 it's given keeps growing through calls: give it a `Length`, such as \
                 `let mut b: String & Length(0, 32) = \"y\"`"
                    .to_string()
            )
        );
    }

    /// A call whose argument can be longer than any string is an error at
    /// the argument, asking for a `let` with a `Length` there, since the
    /// parameter only borrows it, whatever `Length` the parameter has.
    #[test]
    fn asks_for_a_sized_let_for_an_argument_too_long_for_any_string() {
        let source = "module grow\n\n\
                      import { print } from std.console\n\n\
                      fn wrap(main: String & Length(0, 100)): String & Length(0, 120) {\n  \
                        \"<p>{main}</p>\"\n\
                      }\n\n\
                      fn bare(text: String): String {\n  text\n}\n\n\
                      fn big(): String & Length(0, 40000) {\n  \"x\"\n}\n\n\
                      @io\nfn run() {\n  \
                        print(wrap(\"{big()}{big()}\"))\n  \
                        print(bare(\"{big()}{big()}\"))\n\
                      }\n";

        assert_eq!(
            build_with(source, "max_length = 65535\n"),
            Err(
                "main.croft:19:14: what this call gives `main` in `wrap` can be 80000 \
                 characters, more than any string can (65535): keep it in a `let` with a \
                 `Length` first, such as `let main: String & Length(0, 100) = \
                 \"{big()}{big()}\"`\n\
                 main.croft:20:14: what this call gives `text` in `bare` can be 80000 \
                 characters, more than any string can (65535): keep it in a `let` with a \
                 `Length` first, such as `let text: String & Length(0, 4000) = \
                 \"{big()}{big()}\"`"
                    .to_string()
            )
        );
    }

    /// A result passed along more calls than the rounds the compiler takes
    /// before giving up still settles, a round for each call.
    #[test]
    fn a_long_chain_of_calls_settles() {
        let mut source = String::from(
            "module grow\n\nimport { print } from std.console\n\n\
             fn f0(s: String & Length(0, 4)): String { s + \"x\" }\n",
        );

        for n in 1..=20 {
            source.push_str(&format!(
                "fn f{n}(s: String & Length(0, 4)): String {{ f{}(s) + \"x\" }}\n",
                n - 1
            ));
        }

        source.push_str("\n@io\nfn run() {\n  print(f20(\"ab\"))\n}\n");

        assert_eq!(build(&source), Ok(()));
    }
}
