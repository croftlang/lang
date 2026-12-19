//! Declaration checks: every name resolves, and every declaration has the
//! parts its kind needs. Bodies are checked in a later pass.

mod adapter;
mod aggregate;
mod assign;
mod behaviour;
mod body;
mod boundary;
mod call_results;
mod calls;
mod channel;
mod constraint_names;
mod constraints;
mod cycles;
mod data;
mod declared;
mod domain;
mod evaluate;
mod export;
mod find;
mod generics;
mod held_errors;
mod identity;
mod known;
mod leaks;
mod manifest;
mod model;
mod model_types;
mod names;
mod numbers;
mod operations;
mod ports;
mod recursion;
mod repository;
mod resolve;
mod room;
mod rounds;
mod saved_fields;
mod services;
mod signatures;
mod storage_key;
mod target_constants;
mod tasks;
#[cfg(test)]
mod tests;
mod through;
mod type_arguments;
mod type_cycles;
mod types;
mod variant;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use croft_syntax::{Diagnostic, Span};

use crate::facts::{Facts, Meaning};
use crate::generics::Request;
use crate::program::{Context, Program};
use crate::symbols::SymbolTable;
use constraints::ConstraintPlace;

pub use model::{Model, VariantInfo};
pub use operations::Operation;
pub use repository::StorageShape;
pub(crate) use resolve::{Resolved, Scope};
pub use storage_key::{whole_binary, whole_unary, KEY_LENGTH};

pub use rounds::{analyze, analyze_target, check, Analysis};
pub use target_constants::target_values;

/// A constant's context and name.
type ConstantName = (String, String);

/// Checks a program's declarations and bodies, collecting errors and what it learns.
pub(crate) struct Checker<'a> {
    program: &'a Program,
    tables: HashMap<String, SymbolTable>,
    errors: Vec<Diagnostic>,
    facts: Facts,
    /// Instances of generic templates this round needs but doesn't have yet.
    requests: RefCell<Vec<Request>>,
    /// Names resolved so far, with where each was written. `resolve` takes
    /// `&self`, so they are kept here until checking ends.
    references: RefCell<Vec<crate::facts::Reference>>,
    /// Contexts named in front of names written in full, kept as
    /// `references` are.
    contexts: RefCell<Vec<crate::facts::ContextName>>,
    /// Arithmetic with no 32-bit answer, found in bodies and through calls.
    faults: RefCell<evaluate::Faults>,
    /// The value of each constant worked out so far, by context and name,
    /// and whether calls to `Std.Numbers` were worked out too, so one read
    /// many times is worked out once.
    constant_values: RefCell<HashMap<(ConstantName, bool), Option<i64>>>,
    /// Constants whose value a target sets in `croft.toml`, by context and
    /// name, such as `Std.Http`'s `BODY_LENGTH` from `body_length`. Codegen
    /// sets them for the target it writes; `croft check` reads the values
    /// written in the source.
    settings: HashMap<(String, String), i64>,
    /// The declarations with a mistake of their own, by context and full
    /// name: a function, an aggregate or a port. Their bodies aren't checked
    /// and a call to one gives back an unknown type, so the mistake isn't
    /// reported again wherever it's used.
    /// Each native function an adapter calls, with the prefix of the package
    /// whose adapter called it first, or `None` for the program's own. Two
    /// packages can't share one, since each brings its own C for it.
    natives: HashMap<String, Option<String>>,
    faulty: std::collections::HashSet<(String, String)>,
    /// Whether the type being checked is the last parameter of a function
    /// or named signature, the one place a `Next` can be written.
    next_allowed: bool,
    /// The target the program is checked for when croft.toml gives that
    /// target constants of its own, or `None` when the program is checked
    /// with the values written in the code.
    target: Option<String>,
    /// The constants that target sets, by context and name. Their values
    /// are already in the program in place of the ones in the code.
    target_constants: HashMap<(String, String), target_constants::TargetConstant>,
    /// When the program is checked with the values in the code, the
    /// constants any target sets, by context and name. A constraint that
    /// reads one, or a value worked out from one, is checked again for each
    /// target with that target's values, so it isn't reported here.
    set_by_targets: std::collections::HashSet<(String, String)>,
    /// How many times working out a value has read a constant in
    /// `set_by_targets`, so a check can tell whether its answer did.
    target_reads: Cell<u32>,
    /// Whether a check was left to each target, because its answer read a
    /// constant a target sets and it failed with the code's values.
    left_for_targets: Cell<bool>,
}

impl<'a> Checker<'a> {
    /// A checker for `program`, with each context's names and the errors
    /// found while listing them.
    fn new(
        program: &'a Program,
        tables: HashMap<String, SymbolTable>,
        errors: Vec<Diagnostic>,
    ) -> Checker<'a> {
        Checker {
            program,
            tables,
            errors,
            facts: Facts::default(),
            requests: RefCell::default(),
            references: RefCell::default(),
            contexts: RefCell::default(),
            faults: RefCell::default(),
            constant_values: RefCell::default(),
            settings: HashMap::new(),
            natives: Default::default(),
            faulty: Default::default(),
            next_allowed: false,
            target: None,
            target_constants: HashMap::new(),
            set_by_targets: Default::default(),
            target_reads: Cell::new(0),
            left_for_targets: Cell::new(false),
        }
    }

    /// Records what an expression refers to, for code generation.
    fn record(&mut self, id: croft_syntax::ast::ExprId, meaning: Meaning) {
        self.facts.meanings.insert(id, meaning);
    }

    /// Reports an error at `span`.
    fn error(&mut self, message: impl Into<String>, span: Span) {
        self.errors.push(Diagnostic::new(message, span));
    }

    /// The fewest characters a string with no `Length` holds on any
    /// target, and that target's name: its `strings_length`, or 12 when it
    /// keeps aggregates in storage, as each file name needs. With no
    /// targets, a string's default.
    fn shortest_strings(&self) -> (usize, Option<String>) {
        let stored =
            (self.program.contexts.values()).any(|context| !context.repositories.is_empty());
        let room = |strings: u32| match stored {
            true => strings.max(12) as usize,
            false => strings as usize,
        };

        let targets = (self.program.manifest.iter()).flat_map(|manifest| &manifest.targets);
        let shortest = targets.min_by_key(|target| target.strings_length);

        match shortest {
            Some(target) => (room(target.strings_length), Some(target.name.name.clone())),
            None => (room(crate::manifest::DEFAULT_STRINGS_LENGTH), None),
        }
    }

    /// The fewest values a `Bytes` with no `Length` holds on any target, and
    /// that target's name: its `bytes_length`. With no targets, a `Bytes`'s
    /// default.
    fn shortest_bytes(&self) -> (usize, Option<String>) {
        let targets = (self.program.manifest.iter()).flat_map(|manifest| &manifest.targets);
        let shortest = targets.min_by_key(|target| target.bytes_length);

        match shortest {
            Some(target) => (target.bytes_length as usize, Some(target.name.name.clone())),
            None => (crate::manifest::DEFAULT_BYTES_LENGTH as usize, None),
        }
    }

    /// Notes `name` in `context` as faulty when checking it reported
    /// anything since there were `before` errors.
    fn note_faulty(&mut self, context: &Context, name: &str, before: usize) {
        if self.errors.len() > before {
            self.faulty
                .insert((context.name.name.clone(), name.to_string()));
        }
    }

    /// Whether a declaration had a mistake of its own: it's faulty, it's
    /// declared more than once, or it belongs to a faulty aggregate or port,
    /// as `Room.Reset` belongs to `Room`.
    fn is_faulty(&self, context: &str, name: &str) -> bool {
        let owner = crate::symbols::split_name(name).map(|(owner, _)| owner);

        let faulty = |name: &str| {
            self.faulty
                .contains(&(context.to_string(), name.to_string()))
        };

        let repeated =
            (self.tables.get(context)).is_some_and(|table| table.repeated.contains(name));

        repeated || faulty(name) || owner.is_some_and(faulty)
    }

    /// Checks every declaration in a context. Generic templates are checked
    /// only through their instances.
    fn check_context(&mut self, context: &'a Context) {
        let scope = Scope {
            context,
            aggregate: None,
            service: None,
            arguments: &[],
            instance: None,
        };

        self.check_names(context);
        self.check_exports(context);
        self.check_imports(context);

        for value in &context.values {
            if value.type_parameters.is_empty() {
                let scope = self.instance_scope(context, &value.name.name);
                self.check_value(&scope, value);
            } else {
                self.check_type_parameters(&value.type_parameters);
            }
        }

        for enum_decl in &context.enums {
            self.check_enum(&scope, enum_decl);
        }

        for error in &context.errors {
            self.check_fields(&scope, &error.fields);
            self.check_held_errors(&scope, &error.name.name, &error.fields);

            let owner = format!("error `{}`", error.name.name);
            self.check_no_signature_fields(&scope, &owner, &error.fields);
        }

        for constant in &context.consts {
            self.check_type(&scope, &constant.ty, false);

            let place = ConstraintPlace::Constant;
            self.check_constraints(&scope, &constant.constraints, Some(&constant.ty), place);
        }

        for identity in &context.identities {
            let before = self.errors.len();
            self.check_identity(&scope, identity);
            self.note_faulty(context, &identity.name.name, before);
        }

        for constraint in &context.constraints {
            self.check_constraint(&scope, constraint);
        }

        for aggregate in &context.aggregates {
            let before = self.errors.len();
            self.check_aggregate(context, aggregate);
            self.note_faulty(context, &aggregate.name.name, before);
        }

        for function in &context.functions {
            let before = self.errors.len();

            if function.type_parameters.is_empty() {
                let scope = self.instance_scope(context, &function.name.name);
                self.check_function(&scope, function);
            } else {
                self.check_type_parameters(&function.type_parameters);
            }

            self.note_faulty(context, &function.name.name, before);
        }

        self.check_services(context);
        self.check_service_exports(context);

        for policy in &context.policies {
            self.check_policy(&scope, policy);
        }

        for port in &context.ports {
            let before = self.errors.len();
            self.check_port(&scope, port);
            self.note_faulty(context, &port.name.name, before);
        }

        for adapter in &context.adapters {
            self.check_adapter(&scope, adapter);
        }

        for repository in &context.repositories {
            self.check_repository(&scope, repository);
        }

        for channel in &context.channels {
            self.check_channel(&scope, channel);
        }

        for signature in &context.signatures {
            let before = self.errors.len();
            let service =
                crate::symbols::split_name(&signature.name.name).map(|(service, _)| service);
            let scope = Scope { service, ..scope };
            self.check_signature(&scope, signature);
            self.note_faulty(context, &signature.name.name, before);
        }
    }
}
