//! Run-time checks of `where` constraints: on a function's arguments when it
//! starts, but for any `Range` every call proved (see `proven_ranges.rs`),
//! on a port operation's arguments when it is called, on its
//! result before it returns, on a value's fields when it is built and
//! against its invariants, on a variant's fields when it is built, and of a
//! port's contract when an adapter's operation starts. Each check is written
//! as a function of its own, and later into the one place that calls it when
//! only one does (see `inline_checks.rs`).

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Type, VariantInfo};
use croft_syntax::ast::{ConstraintUse, Expr, Invariant, TypeExpr};

use crate::function::{has_contents_constraint, Returns, Writer};
use crate::names::{c_field, c_member_name, c_name, c_parameter};
use crate::Generator;

/// A parameter checked when a call starts: its name, its type, the
/// constraints it was declared with and its type as written, when there is
/// one, for the constraints its type arguments have.
pub type Checked<'c> = (String, Type, &'c [ConstraintUse], Option<&'c TypeExpr>);

/// Where a check's constraints are looked up, and how its messages name things.
pub struct CheckPlace<'r> {
    pub context: &'r str,
    pub label: &'r str,
}

impl<'a> Generator<'a> {
    /// A function that checks each argument against its constraints, and the call
    /// to it, when any argument has constraints.
    pub fn argument_check(
        &self,
        function: &str,
        place: &CheckPlace,
        parameters: &[Checked],
    ) -> Option<String> {
        let arguments: Vec<String> = (parameters.iter())
            .map(|(name, _, _, _)| c_parameter(name))
            .collect();

        self.operation_check(function, place, parameters, &arguments)
    }

    /// A function that checks each argument of a port operation
    /// against the constraints of its parameters, and the call to it with
    /// `arguments`, when any parameter has constraints. The messages name the
    /// port's operation and its parameters, whatever an adapter calls them.
    /// Each operation's function is written once, however many places call it.
    pub fn operation_check(
        &self,
        function: &str,
        place: &CheckPlace,
        parameters: &[Checked],
        arguments: &[String],
    ) -> Option<String> {
        // A constraint with `or` fails the call instead; `constraint_failures` writes it.
        let must_hold =
            |constraints: &[ConstraintUse]| constraints.iter().any(|c| c.error.is_none());

        if !parameters.iter().any(|(_, _, constraints, written)| {
            must_hold(constraints) || written.is_some_and(has_contents_constraint)
        }) {
            return None;
        }

        let name = format!("croft_check_{function}");

        let typed: Vec<(String, Type)> = parameters
            .iter()
            .map(|(n, t, _, _)| (n.clone(), t.clone()))
            .collect();

        let signature = self.signature(&name, &[], &typed, None);
        let call = format!("{name}({});", arguments.join(", "));

        let written = (self.checks.borrow().iter())
            .any(|(prototype, _)| prototype.strip_suffix(';') == Some(signature.as_str()));

        if written {
            return Some(call);
        }

        let mut writer = self.check_writer(place);
        writer.bind_parameters(&typed);

        for (parameter, ty, constraints, written) in parameters {
            let (value, _) = writer.lookup(parameter).expect("a bound parameter");
            let what = format!("{}: {parameter}", place.label);

            for constraint in constraints.iter().filter(|c| c.error.is_none()) {
                writer.check_constraint(&value, ty, constraint, &what);
            }

            if let Some(written) = written {
                writer.check_contents(&value, ty, written, &what);
            }
        }

        self.add_check(writer, &signature, &typed);

        Some(call)
    }

    /// A function that checks a result against its constraints, when it has any.
    pub fn result_check(
        &self,
        function: &str,
        place: &CheckPlace,
        ty: &Type,
        constraints: &[ConstraintUse],
        written: Option<&TypeExpr>,
    ) -> Option<String> {
        let contents = written.filter(|written| has_contents_constraint(written));

        if (constraints.is_empty() && contents.is_none()) || matches!(ty, Type::Result(..)) {
            return None;
        }

        let name = format!("croft_check_result_{function}");
        let parameters = [("result".to_string(), ty.clone())];
        let signature = self.signature(&name, &[], &parameters, None);

        // Every lambda given as a value of one signature shares its check.
        let written = (self.checks.borrow().iter())
            .any(|(prototype, _)| prototype.strip_suffix(';') == Some(signature.as_str()));

        if written {
            return Some(name);
        }

        let mut writer = self.check_writer(place);
        writer.bind_parameters(&parameters);

        let (value, _) = writer.lookup("result").expect("a bound parameter");

        let what = format!("{}: the result", place.label);

        for constraint in constraints {
            writer.check_constraint(&value, ty, constraint, &what);
        }

        if let Some(written) = contents {
            writer.check_contents(&value, ty, written, &what);
        }

        self.add_check(writer, &signature, &parameters);

        Some(name)
    }

    /// Whether making a value of `named` tests anything: a field's
    /// constraint, or an invariant.
    pub fn has_field_checks(&self, named: &Resolved) -> bool {
        let fields = self.model.fields(named);
        let invariants = self.value_invariants(named);

        // The `Range` that keeps a field in a narrower C type was checked
        // before the value was cut down to fit, and the field can't hold
        // anything past it.
        let narrowing: Vec<Option<ConstraintUse>> = (fields.iter())
            .map(|(field, _, _)| self.narrowing_range(named, field))
            .collect();

        let checked = |index: usize, constraint: &ConstraintUse| {
            narrowing[index].as_ref() != Some(constraint)
        };

        !invariants.is_empty()
            || (fields.iter().enumerate()).any(|(index, (_, _, field))| {
                field.constraints.iter().any(|c| checked(index, c))
                    || has_contents_constraint(&field.ty)
            })
    }

    /// The function that checks a value's fields against their constraints,
    /// and a value against its invariants, when it has any. Generated once
    /// for each type.
    pub fn field_check(&self, named: &Resolved) -> Option<String> {
        if !self.has_field_checks(named) {
            return None;
        }

        let fields = self.model.fields(named);
        let invariants = self.value_invariants(named);
        let checked = |index: usize, constraint: &ConstraintUse| {
            self.narrowing_range(named, &fields[index].0).as_ref() != Some(constraint)
        };

        let name = format!("croft_check_{}", c_name(named));

        if !self.checked_types.borrow_mut().insert(named.clone()) {
            return Some(name);
        }

        let place = CheckPlace {
            context: &named.context,
            label: &named.name,
        };

        let mut writer = self.check_writer(&place);
        let ty = Type::Named(named.clone());
        writer.bind_parameters(&[("value".to_string(), ty.clone())]);

        // An error's fields are kept in its own part of `croft_error`.
        let holder = match self.error_fields("(*p_value)", &ty) {
            Some(fields) => format!("{fields}."),
            None => "p_value->".to_string(),
        };

        for (index, (field, field_type, decl)) in fields.iter().enumerate() {
            let mut place = format!("{holder}{}", c_field(field));

            if let Some((byte, mask)) = self.flag_bit(named, field) {
                place = format!("((p_value->croft_flags[{byte}] & {mask}) != 0)");
            }

            let field_type = self.kept_type(named, field, field_type);

            let what = format!("{}: {field}", named.name);

            for constraint in decl.constraints.iter().filter(|c| checked(index, c)) {
                writer.check_constraint(&place, &field_type, constraint, &what);
            }

            writer.check_contents(&place, &field_type, &decl.ty, &what);
        }

        // The fields are checked first, so an invariant only reads ones that keep theirs.
        for invariant in &invariants {
            let Some(holds) = writer.invariant_holds(named, invariant, "(*p_value)") else {
                continue;
            };

            let message = format!(
                "{} must satisfy {}",
                named.name,
                invariant.constraint.text()
            );
            writer.line(format!("CROFT_CHECK({holds}, {});", self.c_text(&message)));
        }

        let parameters = [("value".to_string(), ty)];
        self.add_check(
            writer,
            &self.signature(&name, &[], &parameters, None),
            &parameters,
        );

        Some(name)
    }

    /// The function that checks a value of `named` a native wrote against
    /// its fields' constraints and its invariants, when it has any to
    /// check: unlike `field_check`, it checks the `Range` that keeps a whole
    /// number in a narrower C type too, unless that C type holds nothing
    /// past it, and the records inside it, since C can write anything its C
    /// types hold. A `Length` the C type of a string, list or map field
    /// can't break isn't checked. Generated once for each type.
    pub fn native_check(&self, named: &Resolved) -> Option<String> {
        let ty = Type::Named(named.clone());

        // A plain enum is checked as `check_one_of_variants` does, an enum
        // with data is left to its own C type, and an error never comes
        // back from a native.
        if named.kind == SymbolKind::Enum || self.model.is_error(&ty) {
            return None;
        }

        let name = format!("croft_check_native_{}", c_name(named));
        let parameters = [("value".to_string(), ty)];
        let signature = self.signature(&name, &[], &parameters, None);

        let written = (self.checks.borrow().iter())
            .any(|(prototype, _)| prototype.strip_suffix(';') == Some(signature.as_str()));

        if written {
            return Some(name);
        }

        let place = CheckPlace {
            context: &named.context,
            label: &named.name,
        };

        let mut writer = self.check_writer(&place);
        writer.bind_parameters(&parameters);

        for (field, field_type, decl) in self.model.fields(named) {
            // A flag is kept in a bit, which holds nothing but true or false.
            if self.flag_bit(named, &field).is_some() {
                continue;
            }

            let place = format!("p_value->{}", c_field(&field));
            let field_type = self.kept_type(named, &field, &field_type);
            let narrowing = self.narrowing_range(named, &field);
            let what = format!("{}: {field}", named.name);

            for constraint in &decl.constraints {
                let kept = match &narrowing {
                    Some(range) if range == constraint => {
                        self.narrow_type_keeps(named, &field, constraint)
                    }
                    _ => writer.type_keeps(&field_type, constraint),
                };

                if !kept {
                    writer.check_constraint(&place, &field_type, constraint, &what);
                }
            }

            writer.check_contents_of(&place, &field_type, &decl.ty, &what, true);
            writer.check_from_native(&place, &field_type, &format!("{what} holds"));
        }

        // The fields are checked first, so an invariant only reads ones that keep theirs.
        for invariant in &self.value_invariants(named) {
            let Some(holds) = writer.invariant_holds(named, invariant, "(*p_value)") else {
                continue;
            };

            let message = format!(
                "{} must satisfy {}",
                named.name,
                invariant.constraint.text()
            );
            writer.line(format!("CROFT_CHECK({holds}, {});", self.c_text(&message)));
        }

        if writer.mark() == 0 {
            return None;
        }

        self.add_check(writer, &signature, &parameters);

        Some(name)
    }

    /// Whether `ty`, a value a native wrote, has anything `check_from_native`
    /// checks: a record with a `native_check` or a plain enum with a
    /// `variants_to_check`, or one inside it.
    pub fn has_native_check(&self, ty: &Type) -> bool {
        match self.canonical(ty) {
            Type::Named(named) if self.is_scalar(ty) => self.variants_to_check(&named).is_some(),
            Type::Named(named) => self.native_check(&named).is_some(),
            Type::List(item) | Type::SizedList(item, _) | Type::Set(item) | Type::Option(item) => {
                self.has_native_check(&item)
            }
            Type::Map(key, item) => self.has_native_check(&key) || self.has_native_check(&item),
            _ => false,
        }
    }

    /// How many variants `named`, a plain enum C gave back, has, when its C
    /// type can hold a number that isn't one of them, so it's checked.
    pub fn variants_to_check(&self, named: &Resolved) -> Option<usize> {
        let count = self.variants(named).len();

        // A plain enum is kept in a `croft_u8`.
        (count < 256).then_some(count)
    }

    /// Whether the narrower C type field `field` of `named` is kept in holds
    /// nothing past `range`, the `Range` that decides it, so C can't break it:
    /// `Range(0, 255)` in a `croft_u8`.
    fn narrow_type_keeps(&self, named: &Resolved, field: &str, range: &ConstraintUse) -> bool {
        let Some((low, high)) = self.range_of_constraint(&named.context, range) else {
            return false;
        };

        let held = match self.narrow_field_type(named, field).as_deref() {
            Some("croft_u8") => (0, 255),
            Some("croft_i8") => (-128, 127),
            Some("croft_i16") => (-32768, 32767),
            Some("croft_u16") => (0, 65535),
            _ => return false,
        };

        low <= held.0 && held.1 <= high
    }

    /// The function that checks a whole number given to field `field` of
    /// `named`, before it's cut down to the narrower C type the field is
    /// kept in, against the `Range` that decides that type: cut down, 356
    /// given to a `croft_u8` would be 100. Generated once for each field.
    pub fn narrow_field_check(&self, named: &Resolved, field: &str) -> Option<String> {
        let range = self.narrowing_range(named, field)?;
        let name = format!("croft_check_field_{}_{}", c_name(named), c_field(field));
        let parameters = [("value".to_string(), Type::Int)];
        let signature = self.signature(&name, &[], &parameters, None);

        let written = (self.checks.borrow().iter())
            .any(|(prototype, _)| prototype.strip_suffix(';') == Some(signature.as_str()));

        if written {
            return Some(name);
        }

        let place = CheckPlace {
            context: &named.context,
            label: &named.name,
        };

        let mut writer = self.check_writer(&place);
        writer.bind_parameters(&parameters);

        let (value, _) = writer.lookup("value").expect("a bound parameter");
        let what = format!("{}: {field}", named.name);
        writer.check_constraint(&value, &Type::Int, &range, &what);

        self.add_check(writer, &signature, &parameters);

        Some(name)
    }

    /// The function that checks the fields of an enum's own variant, such as
    /// `Treasure.Coins`, against their constraints, and the call to it with
    /// `value`, which holds the variant, when any field has constraints.
    /// An error enum's own variant is kept in `croft_error`, as an error is.
    /// Generated once for each variant.
    pub fn variant_check(
        &self,
        owner: &Resolved,
        variant: &VariantInfo,
        value: &str,
        ty: &Type,
    ) -> Option<String> {
        let declared = &variant.declared_in;

        let record = (self.program.contexts.get(&declared.context))
            .and_then(|context| context.enums.iter().find(|e| e.name.name == declared.name))
            .and_then(|decl| decl.variants.iter().find(|v| v.name.name == variant.name))?;

        // A constraint with `or` only fails a call; a variant's never does.
        type Constrained<'c> = (&'c String, &'c Type, Vec<&'c ConstraintUse>, &'c TypeExpr);

        let constrained: Vec<Constrained> = (variant.fields.iter())
            .filter_map(|(field, field_type)| {
                let decl = record.fields.iter().find(|f| f.name.name == *field)?;
                let constraints = (decl.constraints.iter())
                    .filter(|c| c.error.is_none())
                    .collect();

                Some((field, field_type, constraints, &decl.ty))
            })
            .filter(|(_, _, constraints, written): &Constrained| {
                !constraints.is_empty() || has_contents_constraint(written)
            })
            .collect();

        if constrained.is_empty() {
            return None;
        }

        let is_error = self.model.is_error(&Type::Named(owner.clone()));

        let (held, holder) = if is_error {
            let error = c_name(&self.own_error(owner, variant));
            (
                Type::Errors(Vec::new()),
                format!("p_value->fields.{error}."),
            )
        } else {
            (
                ty.clone(),
                format!("p_value->as.{}.", c_field(&variant.name)),
            )
        };

        let name = format!("croft_check_{}", c_member_name(owner, &variant.name));
        let parameters = [("value".to_string(), held)];
        let signature = self.signature(&name, &[], &parameters, None);
        let call = format!("{name}(&{value});");

        let written = (self.checks.borrow().iter())
            .any(|(prototype, _)| prototype.strip_suffix(';') == Some(signature.as_str()));

        if written {
            return Some(call);
        }

        let label = format!("{}.{}", owner.name, variant.name);

        let place = CheckPlace {
            context: &declared.context,
            label: &label,
        };

        let mut writer = self.check_writer(&place);
        writer.bind_parameters(&parameters);

        for (field, field_type, constraints, written) in constrained {
            let place = format!("{holder}{}", c_field(field));
            let what = format!("{label}: {field}");

            for constraint in constraints {
                writer.check_constraint(&place, field_type, constraint, &what);
            }

            writer.check_contents(&place, field_type, written, &what);
        }

        self.add_check(writer, &signature, &parameters);

        Some(call)
    }

    /// The invariants of a value declared in its context, which every one
    /// the program makes keeps. Other types have none.
    pub(crate) fn value_invariants(&self, named: &Resolved) -> Vec<Invariant> {
        if named.kind != SymbolKind::Value {
            return Vec::new();
        }

        (self.program.contexts.get(&named.context))
            .and_then(|context| context.values.iter().find(|v| v.name.name == named.name))
            .map_or(Vec::new(), |value| value.invariants.clone())
    }

    /// A writer for the body of a check function at `place`.
    fn check_writer(&self, place: &CheckPlace) -> Writer<'_, 'a> {
        let writer = Writer::new(self, place.context, Returns::Nothing);
        writer
    }

    /// Keeps a finished check function and its prototype, and how its
    /// `parameters` are passed.
    fn add_check(&self, writer: Writer, signature: &str, parameters: &[(String, Type)]) {
        if let Some(name) = signature
            .split('(')
            .next()
            .and_then(|s| s.rsplit(' ').next())
        {
            self.note_check_parameters(name, parameters);
        }

        self.checks
            .borrow_mut()
            .push((format!("{signature};"), writer.finish(signature)));
    }

    /// Every check function: their prototypes, then their definitions.
    pub fn check_functions(&self) -> (String, String) {
        let checks = self.checks.borrow();

        if checks.is_empty() {
            return (String::new(), String::new());
        }

        let prototypes: Vec<&str> = checks.iter().map(|(p, _)| p.as_str()).collect();
        let definitions: String = checks.iter().map(|(_, d)| d.as_str()).collect();

        (
            format!("{}\n\n", prototypes.join("\n")),
            format!("{definitions}\n"),
        )
    }
}

impl<'g, 'a> Writer<'g, 'a> {
    /// A C expression that's true when `value`, a value of `found`, keeps
    /// `invariant`, or `None` when it names no constraint.
    pub(crate) fn invariant_holds(
        &mut self,
        found: &Resolved,
        invariant: &Invariant,
        value: &str,
    ) -> Option<String> {
        let constraint = self
            .gen
            .model
            .resolve(&found.context, None, &invariant.constraint.name);
        let constraint = constraint.filter(|c| c.kind == SymbolKind::Constraint)?;

        let rest: Vec<(String, Type)> = (self.gen.parameters_of(&constraint).into_iter())
            .skip(1)
            .collect();

        let arguments: Vec<croft_syntax::ast::Argument> = (invariant.constraint.arguments.iter())
            .map(|value| croft_syntax::ast::Argument {
                name: None,
                value: value.clone(),
            })
            .collect();

        let mut passed = vec![(format!("&{value}"), Type::Named(found.clone()))];
        passed.extend(self.pass_to_constraint(&arguments, &rest));

        Some(self.call_constraint(&constraint, passed, None))
    }

    /// Checks a value just built against its type's field constraints.
    pub fn check_fields(&mut self, value: &str, ty: &Type) {
        let Type::Named(named) = ty else { return };

        if let Some(check) = self.gen.field_check(named) {
            self.line(format!("{check}(&{value});"));
        }
    }

    /// Checks a value just made in `value` from `given`, the value of each
    /// field it was given, as `check_fields` does. When `croft check` has
    /// worked out every field that has a constraint and found it keeps
    /// them all, there's nothing left to check while the program runs, so
    /// `Tile(SPACE)` or `Area { width: COLUMNS, ... }` writes no check.
    pub fn check_made_fields(&mut self, value: &str, ty: &Type, given: &[(&str, Option<&Expr>)]) {
        if self.keeps_known_constraints(ty, given) {
            return;
        }

        self.check_fields(value, ty);
    }

    /// Whether every constraint on the fields of `ty` is one `croft check`
    /// worked out and found kept by the value `given` for that field, or
    /// by its starting value when it's left out. A value with invariants,
    /// or with constraints inside a field's type, is always checked.
    fn keeps_known_constraints(&self, ty: &Type, given: &[(&str, Option<&Expr>)]) -> bool {
        let Type::Named(named) = ty else {
            return false;
        };

        if !self.gen.value_invariants(named).is_empty() {
            return false;
        }

        for (name, _, field) in self.gen.model.fields(named) {
            if has_contents_constraint(&field.ty) {
                return false;
            }

            if field.constraints.is_empty() {
                continue;
            }

            // A starting value is written where the type is declared.
            let (context, value) = match given.iter().find(|(field, _)| *field == name) {
                Some((_, value)) => (self.context.as_str(), *value),
                None => (named.context.as_str(), field.value.as_ref()),
            };

            let Some(value) = value else {
                return false;
            };

            let model = &self.gen.model;

            if !(field.constraints.iter())
                .all(|used| model.known_to_keep(context, value, named, used))
            {
                return false;
            }
        }

        true
    }

    /// Checks a variant just built in `value` against the constraints of its
    /// fields. A variant that stands for an error
    /// declared on its own keeps that error's constraints.
    pub fn check_variant(
        &mut self,
        value: &str,
        owner: &Resolved,
        variant: &VariantInfo,
        ty: &Type,
    ) {
        if let Some(error) = &variant.error {
            let Some(check) = self.gen.field_check(error) else {
                return;
            };

            self.line(format!("{check}(&{value});"));
            return;
        }

        if let Some(call) = self.gen.variant_check(owner, variant, value, ty) {
            self.line(&call);
        }
    }
}
