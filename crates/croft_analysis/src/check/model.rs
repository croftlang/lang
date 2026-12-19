//! A read-only view of a checked program's declarations, for code generation.

use super::operations::Operation;
use super::repository::StorageShape;
use std::collections::HashMap;

use croft_syntax::ast::{ConstraintUse, Expr, Field, Path, TypeExpr};

use super::evaluate::Bindings;
use super::known::Known;
use super::{Checker, Scope};
use crate::facts::Facts;
use crate::program::Program;
use crate::symbols::build_table;
use crate::types::{Resolved, Type};

/// One variant of an enum or error set, with its fields' types.
pub struct VariantInfo {
    pub name: String,
    pub fields: Vec<(String, Type)>,
    /// The error the variant stands for, when it is one.
    pub error: Option<Resolved>,
    /// The enum or error that declares it, which may be one this enum includes.
    pub declared_in: Resolved,
}

/// A checked program's declarations, for code generation to ask about.
pub struct Model<'a> {
    pub(super) checker: Checker<'a>,
    /// The type arguments of every instance made in each context, which
    /// name types written out in full that their own contexts may not export.
    arguments: HashMap<String, Vec<TypeExpr>>,
}

impl<'a> Model<'a> {
    /// The view of a checked program.
    pub fn new(program: &'a Program) -> Model<'a> {
        let mut errors = Vec::new();

        let tables: HashMap<_, _> = program
            .contexts
            .iter()
            .map(|(name, context)| (name.clone(), build_table(context, &mut errors)))
            .collect();

        let mut arguments: HashMap<String, Vec<TypeExpr>> = HashMap::new();

        for request in &program.instances {
            (arguments.entry(request.context.clone()).or_default())
                .extend(request.arguments.iter().cloned());
        }

        Model {
            arguments,
            checker: Checker {
                program,
                tables,
                errors,
                facts: Facts::default(),
                requests: std::cell::RefCell::default(),
                references: std::cell::RefCell::default(),
                contexts: std::cell::RefCell::default(),
                faults: std::cell::RefCell::default(),
                constant_values: std::cell::RefCell::default(),
                settings: HashMap::new(),
                natives: Default::default(),
                faulty: Default::default(),
                next_allowed: false,
                target: None,
                target_constants: HashMap::new(),
                set_by_targets: Default::default(),
                target_reads: std::cell::Cell::new(0),
                left_for_targets: std::cell::Cell::new(false),
            },
        }
    }

    /// Where names are looked up: a context, optionally one of its
    /// aggregates, and the type arguments of the instances made in it.
    fn scope(&self, context: &str, aggregate: Option<&str>) -> Scope<'_> {
        let context = &self.checker.program.contexts[context];
        let owner = aggregate;
        let aggregate =
            aggregate.and_then(|name| context.aggregates.iter().find(|a| a.name.name == name));

        // A service's name in the aggregate's place looks up from inside
        // the service, which sees its named signatures.
        let service = owner.and_then(|name| {
            (context.services.iter())
                .find(|part| part.name.name == name)
                .map(|part| part.name.name.as_str())
        });

        Scope {
            context,
            aggregate: aggregate.map(|a| a.name.name.as_str()),
            service,
            arguments: (self.arguments.get(&context.name.name)).map_or(&[], Vec::as_slice),
            instance: None,
        }
    }

    /// The type a written type stands for, looked up from `context` and `aggregate`.
    pub fn lower_type(&self, context: &str, aggregate: Option<&str>, ty: &TypeExpr) -> Type {
        self.checker.lower_type(&self.scope(context, aggregate), ty)
    }

    /// What a path names, looked up from `context` and `aggregate`.
    pub fn resolve(&self, context: &str, aggregate: Option<&str>, path: &Path) -> Option<Resolved> {
        self.checker.resolve(&self.scope(context, aggregate), path)
    }

    /// The declaration `name` in `context`, if there is one.
    pub fn lookup(&self, context: &str, name: &str) -> Option<Resolved> {
        self.checker.lookup(context, name)
    }

    /// The fields of a value, entity, aggregate, error or event, with their types.
    pub fn fields(&self, named: &Resolved) -> Vec<(String, Type, &'a Field)> {
        let scope = self.checker.scope_of(named);
        let fields = self.checker.fields_of(named).unwrap_or(&[]);

        fields
            .iter()
            .map(|f| {
                (
                    f.name.name.clone(),
                    self.checker.lower_type(&scope, &f.ty),
                    f,
                )
            })
            .collect()
    }

    /// The type a single-value type holds, such as `Int` for `Score`.
    pub fn single_value_inner(&self, ty: &Type) -> Option<Type> {
        self.checker.single_value_inner(ty)
    }

    /// The type an identity is built on, and its constraints.
    pub fn identity_inner(&self, named: &Resolved) -> Option<(Type, &'a [ConstraintUse])> {
        self.checker.identity_inner(named)
    }

    /// What an adapter for `port`, a port or a repository, provides.
    pub fn operations_of(&self, port: &Resolved) -> Vec<Operation<'a>> {
        self.checker.operations_of(port)
    }

    /// The declaration of `function` when a call to it gives back only
    /// what its result's constraints allow, as `croft check` reads them.
    pub fn checked_result(
        &self,
        function: &Resolved,
    ) -> Option<&'a croft_syntax::ast::FunctionDecl> {
        self.checker.checked_result(function)
    }

    /// The constraints on the result of `operation` of `port` that every
    /// call keeps to, as `croft check` reads them.
    pub fn operation_result_constraints(
        &self,
        port: &Resolved,
        operation: &str,
    ) -> Option<&'a [ConstraintUse]> {
        self.checker.operation_result_constraints(port, operation)
    }

    /// The type of an aggregate's identity field.
    pub fn identity_of(&self, aggregate: &Resolved) -> Type {
        self.checker.identity_of(aggregate)
    }

    /// The built-in field or method `name` of `receiver`, for editors to
    /// describe, with what it gives back where used, when known.
    pub fn built_in_member(
        &self,
        receiver: &Type,
        name: &str,
        result: Option<&Type>,
    ) -> Option<crate::BuiltInMember> {
        crate::built_in_member(receiver, name, result, &|entity| self.identity_of(entity))
    }

    /// Whether an aggregate's commands and factories can never fail, so
    /// they give back the aggregate itself with no `Result` around it.
    pub fn never_fails(&self, aggregate: &Resolved) -> bool {
        self.checker.never_fails(aggregate)
    }

    /// The repository that stores an aggregate, if its context has one.
    pub fn repository_for(&self, aggregate: &Resolved) -> Option<Resolved> {
        self.checker.repository_for(aggregate)
    }

    /// The aggregate a repository stores.
    pub fn repository_aggregate(&self, repository: &Resolved) -> Option<Resolved> {
        self.checker.repository_aggregate(repository)
    }

    /// Which shape a repository's operation has, if `Storage` can provide it.
    pub fn storage_shape(&self, repository: &Resolved, operation: &str) -> Option<StorageShape> {
        let aggregate = self.checker.repository_aggregate(repository)?;
        let operations = self.checker.operations_of(repository);
        let operation = operations.iter().find(|op| op.name == operation)?;
        self.checker.storage_shape(&aggregate, operation)
    }

    /// The start of each key a repository kept through `Storage` saves its
    /// aggregates under, such as `rooms` for `rooms12`.
    pub fn storage_key_prefix(&self, repository: &Resolved) -> String {
        self.checker.storage_key_prefix(repository)
    }

    /// Gives the constant `name` of `context` the value `value`, which a
    /// target sets in `croft.toml`, in place of the value written for it.
    pub fn set_constant(&mut self, context: &str, name: &str, value: i64) {
        (self.checker.settings).insert((context.to_string(), name.to_string()), value);
    }

    /// The value a target set for the constant `name` of `context`, if any.
    pub fn constant_setting(&self, context: &str, name: &str) -> Option<i64> {
        (self.checker.settings)
            .get(&(context.to_string(), name.to_string()))
            .copied()
    }

    /// The value of a whole-number expression made of literals, constants
    /// and calls to `Std.Numbers`' functions, such as `max(300, COLUMNS *
    /// 8)`, looked up from `context`.
    pub fn whole_number(&self, context: &str, value: &Expr) -> Option<i64> {
        self.checker
            .folded_whole_number(&self.scope(context, None), value)
    }

    /// Whether `value`, looked up from `context`, is known when the program
    /// is compiled, so `croft check` has checked it against its constraints.
    pub fn is_known(&self, context: &str, value: &Expr) -> bool {
        let scope = self.scope(context, None);
        (self.checker)
            .known_value(&scope, &Bindings::new(), value)
            .is_some()
    }

    /// Whether `croft check` has worked out `value`, looked up from
    /// `context`, and found that it keeps `used`, a constraint written on
    /// `owner`, such as one of its fields'. It reports a value it knows
    /// breaks one, so a value it knows keeps one needs no check while the
    /// program runs.
    pub fn known_to_keep(
        &self,
        context: &str,
        value: &Expr,
        owner: &Resolved,
        used: &ConstraintUse,
    ) -> bool {
        let scope = self.scope(context, None);

        let Some(known) = (self.checker).known_value(&scope, &Bindings::new(), value) else {
            return false;
        };

        let scope = self.checker.scope_of(owner);

        (self.checker).keeps_constraint(&scope, &Bindings::new(), used, &known) == Some(true)
    }

    /// The text of `value`, looked up from `context`, when `croft check` can
    /// work it out, such as `"Ada"` or a constant holding it.
    pub fn known_text(&self, context: &str, value: &Expr) -> Option<String> {
        let scope = self.scope(context, None);

        match (self.checker).known_value(&scope, &Bindings::new(), value)? {
            Known::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The bytes of `value`, looked up from `context`, when `croft check`
    /// can work out every one of them, such as `[128, 129]` or a constant
    /// holding it. Gives `None` when any isn't a whole number from 0 to 255.
    pub fn known_bytes(&self, context: &str, value: &Expr) -> Option<Vec<u8>> {
        let scope = self.scope(context, None);

        let Known::List(items) = (self.checker).known_value(&scope, &Bindings::new(), value)?
        else {
            return None;
        };

        (items.iter())
            .map(|item| match item {
                Known::Number { units, places: 0 } => u8::try_from(*units).ok(),
                _ => None,
            })
            .collect()
    }

    /// The value of `value`, looked up from `context`, as a whole number of
    /// the smallest units of a `Decimal` with `places` places, when it's
    /// known and fits: 2.50 is 250 with two. Whole numbers are worked out
    /// as `croft check` works them out, so `5 / 2` is 250 where a `Decimal`
    /// is expected.
    pub fn decimal_units(&self, context: &str, value: &Expr, places: u32) -> Option<i64> {
        let scope = self.scope(context, None);
        let known = (self.checker).known_value(&scope, &Bindings::new(), value)?;

        i64::try_from(known.units_in(places)?).ok()
    }

    /// The find and save `issue ... on Room(id)` loads and saves through.
    pub fn find_and_save(&self, repository: &Resolved) -> Option<(Operation<'a>, Operation<'a>)> {
        self.checker.find_and_save(repository)
    }
}
