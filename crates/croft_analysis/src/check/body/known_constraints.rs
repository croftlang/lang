//! Checking values known when the program is compiled against the
//! constraints they must keep, so a broken one is found by `croft check`.

use croft_syntax::ast::{
    Argument, ConstDecl, ConstraintUse, Expr, ExprId, ExprKind, Field, FieldValue, FunctionDecl,
    InterpolatedPart, Parameter, Statement, TypeExpr,
};

use super::BodyChecker;
use std::collections::HashSet;

use crate::check::evaluate::Bindings;
use crate::check::known::Known;
use crate::check::target_constants::TargetConstant;
use crate::check::Scope;
use crate::manifest::SettingValue;
use crate::types::{Resolved, Type};
use croft_syntax::Span;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// Checks each argument whose value is known against the constraints of
    /// the parameter it is given for. Arguments are matched to parameters as
    /// `check_arguments` matches them; mistakes there are reported there. A
    /// constraint that names another parameter, `high: Int where AtLeast(low)`,
    /// reads the value given for it, when that is known.
    pub(super) fn check_known_arguments(
        &mut self,
        arguments: &[Argument],
        parameters: &[Constrained<'_>],
        owner: &Scope<'a>,
        callee: &str,
    ) {
        let mut position = 0;

        let matched: Vec<(&Argument, Option<usize>)> = (arguments.iter())
            .map(|argument| {
                let index = match &argument.name {
                    Some(name) => {
                        (parameters.iter()).position(|(parameter, _, _)| *parameter == name.name)
                    }
                    None => {
                        position += 1;
                        Some(position - 1)
                    }
                };

                (argument, index)
            })
            .collect();

        let given: Bindings = (matched.iter())
            .filter_map(|(argument, index)| {
                let (name, _, _) = parameters.get((*index)?)?;
                Some((name.to_string(), self.known_local_value(&argument.value)?))
            })
            .collect();

        for (argument, index) in matched {
            let Some((name, constraints, written)) = index.and_then(|index| parameters.get(index))
            else {
                continue;
            };

            let place = KnownPlace {
                owner,
                given: &format!("`{callee}` is given"),
                name,
                part: "",
                bindings: &given,
            };

            self.check_known_value_with(&argument.value, constraints, &place);

            if let Some(written) = written {
                self.check_known_contents(&argument.value, written, &place);
            }
        }
    }

    /// The name, constraints and written type of each parameter, in order.
    pub(super) fn parameter_constraints(parameters: &[Parameter]) -> Vec<Constrained<'_>> {
        (parameters.iter())
            .map(|p| {
                (
                    p.name.name.as_str(),
                    p.constraints.as_slice(),
                    p.types.first(),
                )
            })
            .collect()
    }

    /// The name, constraints and written type of each field, in order, as a
    /// variant's or a single value's arguments are matched to them.
    pub(super) fn field_constraints(fields: &[Field]) -> Vec<Constrained<'_>> {
        (fields.iter())
            .map(|f| (f.name.name.as_str(), f.constraints.as_slice(), Some(&f.ty)))
            .collect()
    }

    /// Checks a field value given in a record or `with`, when it is known,
    /// against the constraints of the field it names in `named`. Shorthand,
    /// `{ lives }`, is the local name of the same name.
    pub(super) fn check_known_field(&mut self, named: &Resolved, given: &FieldValue) {
        let Some(field) = (self.checker.fields_of(named).unwrap_or(&[]).iter())
            .find(|field| field.name.name == given.name.name)
        else {
            return;
        };

        let shorthand;

        let value = match &given.value {
            Some(value) => value,
            None => {
                shorthand = Expr {
                    kind: ExprKind::Name(given.name.name.clone()),
                    span: given.name.span,
                    id: ExprId {
                        source: given.name.span.source,
                        index: u32::MAX,
                    },
                };

                &shorthand
            }
        };

        let owner = self.checker.scope_of(named);
        let given = format!("`{}` is given", named.name);

        self.check_known_value(value, &field.constraints, &owner, &given, &field.name.name);
        self.check_known_field_contents(value, field, &owner, &given);
        self.check_field_room(named, field, value);
    }

    /// Checks what a known value given to `field` holds against the
    /// constraints of the field's type arguments.
    pub(super) fn check_known_field_contents(
        &mut self,
        value: &Expr,
        field: &Field,
        owner: &Scope<'a>,
        given: &str,
    ) {
        let place = KnownPlace {
            owner,
            given,
            name: &field.name.name,
            part: "",
            bindings: &Bindings::new(),
        };

        self.check_known_contents(value, &field.ty, &place);
    }

    /// Checks what a `let`'s first value holds against the constraints of
    /// its written type's arguments: `let words: List<String where
    /// Length(0, 2)> = ["ab", "cde"]` breaks it with `"cde"`.
    pub(super) fn check_known_let_contents(
        &mut self,
        name: &str,
        written: &TypeExpr,
        value: &Expr,
    ) {
        let owner = self.scope;
        let bindings = self.known_locals();
        let given = "the `let` is given".to_string();

        let place = KnownPlace {
            owner: &owner,
            given: &given,
            name,
            part: "",
            bindings: &bindings,
        };

        self.check_known_contents(value, written, &place);
    }

    /// Checks each item, key or value written in `value`, a list or map
    /// literal, `Some(...)` or `Ok(...)`, against the constraint `written`
    /// gives its type argument, however deep: `["mast", "sails"]` for a
    /// `List<String where Length(0, 4)>` breaks it with `"sails"`.
    pub(super) fn check_known_contents(
        &mut self,
        value: &Expr,
        written: &TypeExpr,
        place: &KnownPlace<'_, 'a>,
    ) {
        if !written.arguments.iter().any(has_constraint) {
            return;
        }

        // Each part written in the literal, with the type argument it's of
        // and how a message names it.
        let parts: Vec<(&Expr, usize, &str)> = match (&value.kind, written.path.text().as_str()) {
            (ExprKind::List(items), "List" | "Set") => {
                items.iter().map(|item| (item, 0, "an item of ")).collect()
            }
            (ExprKind::Map(entries), "Map") => (entries.iter())
                .flat_map(|(key, item)| [(key, 0, "a key of "), (item, 1, "a value of ")])
                .collect(),
            (ExprKind::Call(callee, arguments), "Option" | "Result") => {
                let wraps = match &callee.kind {
                    ExprKind::Name(name) => name == "Some" || name == "Ok",
                    _ => false,
                };

                match arguments.as_slice() {
                    [argument] if wraps => vec![(&argument.value, 0, "the value of ")],
                    _ => Vec::new(),
                }
            }
            _ => Vec::new(),
        };

        for (part, index, named) in parts {
            let Some(argument) = written.arguments.get(index) else {
                continue;
            };

            let inner = KnownPlace {
                part: named,
                ..*place
            };

            if let Some(constraint) = &argument.constraint {
                self.check_known_value_with(
                    part,
                    std::slice::from_ref(constraint.as_ref()),
                    &inner,
                );
            }

            self.check_known_contents(part, argument, &inner);
        }
    }

    /// Reports a string field with no `Length` given known text longer than
    /// a string with no `Length` holds on some target, so it would always
    /// be cut short there or stop the program. The target named is the one
    /// whose strings are shortest.
    fn check_field_room(&mut self, named: &Resolved, field: &Field, value: &Expr) {
        let has_length = (field.constraints.iter())
            .any(|constraint| !constraint.each && constraint.name.text() == "Length");

        if has_length || field.ty.path.text() != "String" || !field.ty.arguments.is_empty() {
            return;
        }

        let Some(Known::Text(text)) = self.known_local_value(value) else {
            return;
        };

        let (room, target) = self.checker.shortest_strings();
        let length = text.len();

        if length <= room {
            return;
        }

        let on = match target {
            Some(target) => format!(" on `{target}`"),
            None => String::new(),
        };

        let message = format!(
            "`{}` is given {} for `{}`, more than the {room} a `String` \
             holds{on}, so it would always be cut short: give the field a `Length`, such as \
             `{}: String where Length(0, {length})`",
            named.name,
            crate::naming::counted(length, "character"),
            field.name.name,
            field.name.name
        );

        self.error(message, value.span);
    }

    /// Checks a constant's constraints: each on the type it checks, with
    /// arguments of the types it takes, and kept by the constant's value
    /// when that's known, as it nearly always is. A known string, `Bytes`
    /// or list with no `Length` must fit the room one without a `Length` has.
    pub(super) fn check_constant_constraints(&mut self, constant: &ConstDecl, ty: &Type) {
        for constraint in &constant.constraints {
            self.check_arguments_of(constraint, ty);
        }

        let Some(known) =
            (self.checker).known_value(&self.scope, &Bindings::new(), &constant.value)
        else {
            return;
        };

        self.check_constant_room(constant, ty, &known);

        // `check_constraints` reports one with `or`, which can't fail here.
        for constraint in constant.constraints.iter().filter(|c| c.error.is_none()) {
            let keeps =
                (self.checker).keeps_constraint(&self.scope, &Bindings::new(), constraint, &known);

            if keeps != Some(false) {
                continue;
            }

            let message = format!(
                "`{}` is `{}`, which breaks `{}`",
                constant.name.name,
                known.describe(),
                constraint.text()
            );

            self.error(message, constant.value.span);
        }
    }

    /// Checks the value a target gives `constant` in croft.toml against the
    /// constant's type and constraints, reporting where croft.toml sets it.
    /// Only `Int`, `Bool` and `String` constants can be set for now.
    pub(super) fn check_constant_setting(
        &mut self,
        constant: &ConstDecl,
        ty: &Type,
        set: &TargetConstant,
    ) {
        let sets = set.sets();
        let value = &set.setting.value;
        let at = set.setting.value_span;
        let name = &constant.name.name;

        let fits = matches!(
            (ty, value),
            (Type::Int, SettingValue::Int(_))
                | (Type::Bool, SettingValue::Bool(_))
                | (Type::String, SettingValue::Text(_))
        );

        if !matches!(ty, Type::Int | Type::Bool | Type::String) {
            let message = format!(
                "{sets}, but `{name}` is {}, and croft.toml can only set `Int`, `Bool` and `String` constants for now",
                crate::check::constraints::with_article(&ty.to_string())
            );

            self.error(message, at);
            return;
        }

        if !fits {
            let message = format!(
                "{sets} to {}, but `{name}` is {}",
                value.written(),
                crate::check::constraints::with_article(&ty.to_string())
            );

            self.error(message, at);
            return;
        }

        self.expect(&constant.value, ty);

        for constraint in &constant.constraints {
            self.check_arguments_of(constraint, ty);
        }

        let Some(known) =
            (self.checker).known_value(&self.scope, &Bindings::new(), &constant.value)
        else {
            return;
        };

        self.check_constant_room(constant, ty, &known);

        for constraint in constant.constraints.iter().filter(|c| c.error.is_none()) {
            let keeps =
                (self.checker).keeps_constraint(&self.scope, &Bindings::new(), constraint, &known);

            if keeps != Some(false) {
                continue;
            }

            let message = format!(
                "{sets} to {}, but `{name}` must satisfy `{}`",
                known.describe(),
                constraint.text()
            );

            self.error(message, at);
        }
    }

    /// For a program checked for a target that sets constants of its own,
    /// what each constant the constraint reads is on that target, when the
    /// target changes it: "`LAST_COLUMN` is 31 there". It's empty when the
    /// program is checked with the values in the code.
    fn target_values_read(&self, constraint: &ConstraintUse, place: &KnownPlace<'_, 'a>) -> String {
        if self.checker.target.is_none() {
            return String::new();
        }

        let mut names = Vec::new();

        for argument in &constraint.arguments {
            names_in(argument, &mut names);
        }

        let mut seen = HashSet::new();
        let mut said = Vec::new();

        for name in names.into_iter().filter(|name| seen.insert(name.clone())) {
            if place.bindings.contains_key(&name) {
                continue;
            }

            let path = croft_syntax::ast::Path {
                segments: vec![croft_syntax::ast::Identifier {
                    name: name.clone(),
                    span: Span::default(),
                }],
            };

            let Some(found) = (self.checker.find_path(place.owner, &path))
                .filter(|found| found.kind == crate::symbols::SymbolKind::Const)
            else {
                continue;
            };

            if !self.checker.follows_target(&found, &mut HashSet::new()) {
                continue;
            }

            let Some(known) = self.checker.known_value(
                place.owner,
                &Bindings::new(),
                &Expr {
                    kind: ExprKind::Name(name.clone()),
                    span: Span::default(),
                    id: ExprId {
                        source: croft_syntax::SourceId(u32::MAX),
                        index: u32::MAX,
                    },
                },
            ) else {
                continue;
            };

            said.push(format!("`{name}` is {}", known.describe()));
        }

        match said.is_empty() {
            true => String::new(),
            false => format!(", and {} there", said.join(" and ")),
        }
    }

    /// Reports a string, `Bytes` or list constant with no `Length` whose
    /// known value is longer than one without a `Length` holds, which would
    /// stop the program as it starts. A string or `Bytes` is measured
    /// against the target where they're shortest, named when its setting
    /// isn't the default. A list is measured against `DEFAULT_LIST_LENGTH`,
    /// even when a `Length` on another list of the same items makes room for
    /// more, since that room goes when the other `Length` changes.
    fn check_constant_room(&mut self, constant: &ConstDecl, ty: &Type, known: &Known) {
        use crate::manifest::{DEFAULT_BYTES_LENGTH, DEFAULT_LIST_LENGTH, DEFAULT_STRINGS_LENGTH};
        use crate::naming::counted;

        let has_length = (constant.constraints.iter())
            .any(|constraint| !constraint.each && constraint.name.text() == "Length");

        if has_length {
            return;
        }

        let (length, size, kind, (room, target), default) = match (ty, known) {
            (Type::String, Known::Text(text)) => (
                text.len(),
                format!("is {} long", counted(text.len(), "character")),
                "a string constant",
                self.checker.shortest_strings(),
                DEFAULT_STRINGS_LENGTH,
            ),
            (Type::Bytes, Known::List(items)) => (
                items.len(),
                format!("is {} long", counted(items.len(), "byte")),
                "a `Bytes` constant",
                self.checker.shortest_bytes(),
                DEFAULT_BYTES_LENGTH,
            ),
            (Type::List(_), Known::List(items)) => (
                items.len(),
                format!("has {}", counted(items.len(), "item")),
                "a list constant",
                (DEFAULT_LIST_LENGTH as usize, None),
                DEFAULT_LIST_LENGTH,
            ),
            _ => return,
        };

        if length <= room {
            return;
        }

        let on = match target {
            Some(target) if room != default as usize => format!(" on the `{target}` target"),
            _ => String::new(),
        };

        let message = format!(
            "`{}` {size}, but {kind} without a `Length` holds up to {room}{on}. Add one that \
             fits it, such as `where Length(0, {length})`.",
            constant.name.name
        );

        self.error(message, constant.value.span);
    }

    /// Reports each invariant of the value `ty` that `value`, a record or
    /// `with` making one, is known to break.
    pub(super) fn check_known_invariants(&mut self, ty: &Type, value: &Expr) {
        let Type::Named(named) = ty else { return };
        let invariants = self.checker.value_invariants(named);

        if invariants.is_empty() {
            return;
        }

        let Some(known) = self.known_local_value(value) else {
            return;
        };

        let owner = self.checker.scope_of(named);

        for invariant in invariants {
            let constraint = &invariant.constraint;

            let keeps =
                (self.checker).keeps_constraint(&owner, &Bindings::new(), constraint, &known);

            if keeps != Some(false) {
                continue;
            }

            let message = format!(
                "`{}` breaks `{}`'s invariant `{}`",
                known.describe(),
                named.name,
                constraint.text()
            );

            self.error(message, value.span);
        }
    }

    /// Reports each constraint in `constraints`, written in `owner`, that
    /// `value` is known to break. `given` and `name` say where the value went:
    /// "`give` is given" and "mg".
    pub(super) fn check_known_value(
        &mut self,
        value: &Expr,
        constraints: &[ConstraintUse],
        owner: &Scope<'a>,
        given: &str,
        name: &str,
    ) {
        let place = KnownPlace {
            owner,
            given,
            name,
            part: "",
            bindings: &Bindings::new(),
        };

        self.check_known_value_with(value, constraints, &place);
    }

    /// `check_known_value`, with the known values of the other parameters
    /// a constraint can name. A constraint that names one says what it was
    /// given: "which breaks `AtLeast(low)`, with `low` given `5`".
    fn check_known_value_with(
        &mut self,
        value: &Expr,
        constraints: &[ConstraintUse],
        place: &KnownPlace<'_, 'a>,
    ) {
        if constraints.is_empty() {
            return;
        }

        let before = self.checker.target_reads.get();

        let Some(known) = self.known_local_value(value) else {
            return;
        };

        // One with `or` is a failure the caller handles, not a mistake.
        for constraint in constraints.iter().filter(|c| c.error.is_none()) {
            let keeps =
                (self.checker).keeps_constraint(place.owner, place.bindings, constraint, &known);

            // A value worked out from a constant a target sets is checked
            // for each target, with its own value.
            if keeps != Some(false) || self.checker.reads_target_constants(before) {
                continue;
            }

            let mut message = format!(
                "{} `{}` for {}`{}`, which breaks `{}`",
                place.given,
                known.describe(),
                place.part,
                place.name,
                constraint.text()
            );

            let named = named_values(constraint, place.bindings, "given");

            if !named.is_empty() {
                message.push_str(&format!(", with {}", named.join(" and ")));
            }

            message.push_str(&self.target_values_read(constraint, place));

            self.error(message, value.span);
        }
    }

    /// Checks what a call to `found`, a function or translation, gives back
    /// against its result's constraints, when the arguments are known.
    pub(super) fn check_known_result(
        &mut self,
        found: &Resolved,
        arguments: &[Argument],
        span: Span,
    ) {
        let owner = self.checker.scope_of(found);

        let Some(function) = (owner.context.functions.iter()).find(|f| f.name.name == found.name)
        else {
            return;
        };

        if function.return_constraints.is_empty() {
            return;
        }

        let bindings = self.known_locals();

        let Some(result) = self
            .checker
            .known_call(&self.scope, &bindings, found, arguments)
        else {
            return;
        };

        let written = self.written_arguments(arguments);

        for constraint in &function.return_constraints {
            let keeps =
                (self.checker).keeps_constraint(&owner, &Bindings::new(), constraint, &result);

            if keeps != Some(false) {
                continue;
            }

            let message = format!(
                "`{}({written})` gives back `{}`, which breaks `{}`",
                found.name,
                result.describe(),
                constraint.text()
            );

            self.error(message, span);
        }
    }

    /// Checks each constraint written as a line of `function`'s contract,
    /// such as `!numbers.is_empty()`, against the arguments that are known. One
    /// with an error, `mg > 0 or Refused`, is a failure the caller handles, so
    /// it is left to the program.
    pub(super) fn check_known_contract(
        &mut self,
        function: &FunctionDecl,
        owner: &Scope<'a>,
        arguments: &[Argument],
        callee: &str,
        span: Span,
    ) {
        let must_hold: Vec<&Expr> = (function.preconditions.iter())
            .filter(|line| !matches!(line.kind, ExprKind::OrElse(..)))
            .collect();

        if must_hold.is_empty() {
            return;
        }

        let parameters = function.parameters.as_deref().unwrap_or(&[]);
        let mut bindings = Bindings::new();

        for (position, argument) in arguments.iter().enumerate() {
            let parameter = match &argument.name {
                Some(name) => parameters.iter().find(|p| p.name.name == name.name),
                None => parameters.get(position),
            };

            let known = self.known_local_value(&argument.value);

            if let (Some(parameter), Some(known)) = (parameter, known) {
                bindings.insert(parameter.name.name.clone(), known);
            }
        }

        for line in must_hold {
            if self.checker.known_value(owner, &bindings, line) != Some(Known::Bool(false)) {
                continue;
            }

            let message = format!(
                "`{callee}({})` breaks `{}`",
                self.written_arguments(arguments),
                line.text()
            );

            self.error(message, span);
        }
    }

    /// The arguments of a call as their known values, `...` where one is not
    /// known, for messages: `move_bed(3, ...)`.
    pub(super) fn written_arguments(&self, arguments: &[Argument]) -> String {
        let written: Vec<String> = (arguments.iter())
            .map(|argument| {
                let value = (self.known_local_value(&argument.value))
                    .map_or("...".to_string(), |known| known.describe());

                match &argument.name {
                    Some(name) => format!("{}: {value}", name.name),
                    None => value,
                }
            })
            .collect();

        written.join(", ")
    }

    /// The value of `value` in this body, when it is known: literals,
    /// constants, and `let` names whose values are known.
    pub(super) fn known_local_value(&self, value: &Expr) -> Option<Known> {
        self.checker
            .known_value(&self.scope, &self.known_locals(), value)
    }

    /// The local names in scope whose values are known.
    pub(super) fn known_locals(&self) -> Bindings {
        (self.locals.iter())
            .flat_map(|scope| scope.iter())
            .filter_map(|(name, local)| Some((name.clone(), local.known.clone()?)))
            .collect()
    }
}

impl<'a> crate::check::Checker<'a> {
    /// Whether the constant `found` has a value of its own on the target
    /// the program is checked for: the target sets it, or it's worked out
    /// from one that does. `seen` keeps a constant that reads itself from
    /// being followed for ever.
    pub(in crate::check) fn follows_target(
        &self,
        found: &Resolved,
        seen: &mut HashSet<(String, String)>,
    ) -> bool {
        let key = (found.context.clone(), found.name.clone());

        if self.target_constants.contains_key(&key) {
            return true;
        }

        if !seen.insert(key) {
            return false;
        }

        let owner = self.scope_of(found);

        let Some(constant) = (owner.context.consts.iter()).find(|c| c.name.name == found.name)
        else {
            return false;
        };

        let mut names = Vec::new();
        names_in(&constant.value, &mut names);

        names.into_iter().any(|name| {
            let path = croft_syntax::ast::Path {
                segments: vec![croft_syntax::ast::Identifier {
                    name,
                    span: Span::default(),
                }],
            };

            (self.find_path(&owner, &path))
                .filter(|read| read.kind == crate::symbols::SymbolKind::Const)
                .is_some_and(|read| self.follows_target(&read, seen))
        })
    }
}

/// A parameter's or field's name, its constraints and its written type,
/// when it has one: an identity's value has none.
pub(super) type Constrained<'d> = (&'d str, &'d [ConstraintUse], Option<&'d TypeExpr>);

/// Where a known value goes: the scope its constraints are written in, how
/// messages say it was given, the part of the place it is, such as "an item
/// of ", and the known values of the names they can read.
#[derive(Clone, Copy)]
pub(super) struct KnownPlace<'p, 'a> {
    owner: &'p Scope<'a>,
    given: &'p str,
    name: &'p str,
    part: &'p str,
    bindings: &'p Bindings,
}

/// Whether `ty`'s own constraint, or one on any type argument inside it,
/// is there to check.
fn has_constraint(ty: &TypeExpr) -> bool {
    ty.constraint.is_some() || ty.arguments.iter().any(has_constraint)
}

/// "`low` given `5`", with `said` as the word between, for each name in
/// `bindings` that the constraint's arguments read, in the order they are
/// written.
pub(super) fn named_values(
    constraint: &ConstraintUse,
    bindings: &Bindings,
    said: &str,
) -> Vec<String> {
    let mut names = Vec::new();

    for argument in &constraint.arguments {
        names_in(argument, &mut names);
    }

    let mut seen = HashSet::new();

    (names.into_iter())
        .filter(|name| seen.insert(name.clone()))
        .filter_map(|name| {
            let known = bindings.get(&name)?;
            Some(format!("`{name}` {said} `{}`", known.describe()))
        })
        .collect()
}

/// Adds each bare name `value` reads to `names`, in the order written.
pub(super) fn names_in(value: &Expr, names: &mut Vec<String>) {
    match &value.kind {
        ExprKind::Name(name) => names.push(name.clone()),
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

/// Adds every name a `set` anywhere in `statements` changes, including in
/// nested blocks, loops and guards, to `changed`.
pub(super) fn changed_names(statements: &[Statement], changed: &mut HashSet<String>) {
    for statement in statements {
        match statement {
            Statement::Set(name, value) => {
                changed.insert(name.name.clone());
                changed_in(value, changed);
            }
            Statement::Let { value, .. } | Statement::Expr(value) => changed_in(value, changed),
        }
    }
}

/// Adds every name a `set` inside `value` changes to `changed`.
fn changed_in(value: &Expr, changed: &mut HashSet<String>) {
    let mut each = |inner: &Expr| changed_in(inner, changed);

    match &value.kind {
        ExprKind::Block(statements) => changed_names(statements, changed),
        ExprKind::Loop(_, body)
        | ExprKind::Lambda(_, body)
        | ExprKind::Try(body)
        | ExprKind::Spawn(body) => each(body),
        ExprKind::Unary(_, inner) | ExprKind::Field(inner, _) => each(inner),
        ExprKind::If(condition, body) => {
            each(condition);
            each(body);
        }
        ExprKind::Binary(_, left, right) | ExprKind::OrElse(left, right) => {
            each(left);
            each(right);
        }
        ExprKind::Match(subject, arms) => {
            each(subject);
            arms.iter().for_each(|arm| changed_in(&arm.value, changed));
        }
        ExprKind::Call(callee, arguments) => {
            each(callee);
            arguments.iter().for_each(|a| changed_in(&a.value, changed));
        }
        ExprKind::Native(_, arguments) => {
            arguments.iter().for_each(|a| changed_in(&a.value, changed))
        }
        ExprKind::Issue(issue) => {
            changed_in(&issue.target, changed);
            issue
                .arguments
                .iter()
                .for_each(|a| changed_in(&a.value, changed));
        }
        ExprKind::List(items) => items.iter().for_each(|item| changed_in(item, changed)),
        ExprKind::Interpolated(parts) => (parts.iter())
            .filter_map(InterpolatedPart::value)
            .for_each(|value| changed_in(value, changed)),
        ExprKind::Map(entries) => entries.iter().for_each(|(key, item)| {
            changed_in(key, changed);
            changed_in(item, changed);
        }),
        ExprKind::Record(_, fields) | ExprKind::Emit(_, fields) => (fields.iter())
            .filter_map(|f| f.value.as_ref())
            .for_each(|v| changed_in(v, changed)),
        ExprKind::With(base, fields) => {
            changed_in(base, changed);
            (fields.iter())
                .filter_map(|f| f.value.as_ref())
                .for_each(|v| changed_in(v, changed))
        }
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::String(_)
        | ExprKind::Bool(_)
        | ExprKind::Name(_)
        | ExprKind::Break => {}
    }
}
