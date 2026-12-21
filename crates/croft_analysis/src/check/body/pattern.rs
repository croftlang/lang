//! `match`: arms tried in order, each a variant with a binding or a pattern
//! for each of its fields, a struct with patterns for the fields it names
//! in braces, a whole number, or `_` for the rest. Together the
//! arms handle every value, and each arm handles something the arms above
//! it don't. Numbers handle every value of an `Int` only when it has a
//! `Range` of at most `MOST_NUMBERS` numbers and each of them has an arm.

use croft_syntax::ast::{Expr, FieldPattern, Identifier, MatchArm, Path, Pattern};

use super::coverage::Shape;
use super::BodyChecker;
use crate::naming::is_pascal_case;
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// The type of a `match`: its arms give back the same type, and they
    /// handle every value once.
    pub(super) fn check_match(
        &mut self,
        subject: &Expr,
        arms: &[MatchArm],
        expected: Option<&Type>,
    ) -> Type {
        let subject_type = self.expr(subject, None);
        let is_int = subject_type == Type::Int;

        if !is_int && self.match_variants(&subject_type).is_none() {
            let message = format!("can't match on `{subject_type}`");
            self.error(message, subject.span);
            return Type::Unknown;
        }

        let range = is_int.then(|| self.value_range(subject)).flatten();
        let mut result = expected.cloned();
        let mut handled: Vec<Shape> = Vec::new();
        let mut after_wildcard = false;

        for (index, arm) in arms.iter().enumerate() {
            let is_wildcard = arm.pattern.path.last().name == WILDCARD;
            let mut bindings = Vec::new();

            if is_wildcard {
                self.check_wildcard(arm, index + 1 == arms.len(), &subject_type, &handled);
                self.check_wildcard_after_numbers(arm, range, &handled);
            }

            let shape = match is_wildcard {
                true => Some(Shape::Any),
                false => self.pattern_shape(&subject_type, &arm.pattern, &mut bindings),
            };

            let shape = shape.filter(|shape| self.in_range(subject, range, shape, arm));

            if let Some(shape) = shape {
                let reached = self.is_useful(&handled, &shape, &subject_type);

                if !reached && !is_wildcard && !after_wildcard {
                    self.error(
                        format!("`{shape}` is handled more than once"),
                        arm.pattern.path.span(),
                    );
                }

                handled.push(shape);
            }

            after_wildcard |= is_wildcard;

            let found = self.nested(|body| {
                for (binding, ty) in bindings {
                    body.check_hides_module_let(&binding.name, binding.span, "name in the pattern");
                    body.bind(&binding.name, ty, false, Some(binding.span));
                }

                match &result {
                    Some(expected) => body.expect(&arm.value, expected),
                    None => body.expr(&arm.value, None),
                }
            });

            if result.as_ref().is_none_or(Type::is_unknown) {
                result = Some(found);
            }
        }

        if is_int {
            self.check_numbers_handled(subject, range, &handled);
        } else if !subject_type.is_unknown() {
            let missing: Vec<String> = (self.missing(&handled, &subject_type).iter())
                .map(Shape::to_string)
                .collect();

            if !missing.is_empty() {
                self.error(
                    format!("this match doesn't handle {}", quote_all(&missing)),
                    subject.span,
                );
            }
        }

        result.unwrap_or(Type::Unknown)
    }

    /// `_` handles every value no arm above it does, so it comes last,
    /// binds nothing, and has something left to handle.
    fn check_wildcard(&mut self, arm: &MatchArm, is_last: bool, subject: &Type, handled: &[Shape]) {
        let span = arm.pattern.path.span();

        if !is_last {
            self.error(
                "`_` handles everything left, so it must be the last arm",
                span,
            );
        }

        self.check_wildcard_form(&arm.pattern);

        let has_variants = self.match_variants(subject).is_some_and(|v| !v.is_empty());

        if has_variants && !self.is_useful(handled, &Shape::Any, subject) {
            self.error(
                "every variant is already handled, so `_` is never reached",
                span,
            );
        }
    }

    /// On an `Int` whose `Range` is covered by the numbers above it, `_`
    /// has nothing left to handle.
    fn check_wildcard_after_numbers(
        &mut self,
        arm: &MatchArm,
        range: Option<(i128, i128)>,
        handled: &[Shape],
    ) {
        let Some((low, high)) = range else {
            return;
        };

        if covers(handled, low, high) {
            let message = format!(
                "every number from {low} to {high} is already handled, so `_` is never reached"
            );

            self.error(message, arm.pattern.path.span());
        }
    }

    /// Whether `shape`, an arm's on `subject`, can match a value `subject`
    /// can be. A number outside its `range` can't, which is reported.
    fn in_range(
        &mut self,
        subject: &Expr,
        range: Option<(i128, i128)>,
        shape: &Shape,
        arm: &MatchArm,
    ) -> bool {
        let (Some((low, high)), Shape::Number(number)) = (range, shape) else {
            return true;
        };

        if (low..=high).contains(&i128::from(*number)) {
            return true;
        }

        let message = format!(
            "`{}` is only ever {low} to {high}, so `{number}` never matches",
            subject.text()
        );

        self.error(message, arm.pattern.path.span());
        false
    }

    /// The arms of a `match` on an `Int` handle every value: one of them is
    /// `_`, or the value's `Range` is covered. When only a few numbers of
    /// a small `Range` are left, they're named.
    fn check_numbers_handled(
        &mut self,
        subject: &Expr,
        range: Option<(i128, i128)>,
        handled: &[Shape],
    ) {
        if handled.contains(&Shape::Any) {
            return;
        }

        let missing = range
            .filter(|(low, high)| high - low < MOST_NUMBERS)
            .map(|(low, high)| left_out(handled, low, high))
            .unwrap_or_default();

        let message = match missing.len() {
            0 if range.is_some_and(|(low, high)| covers(handled, low, high)) => return,
            1..=MOST_NAMED => format!("this match doesn't handle {}", quote_all(&missing)),
            _ => "this match doesn't handle every number: add a `_` arm for the rest".to_string(),
        };

        self.error(message, subject.span);
    }

    /// `_` is written on its own, at the top of an arm or at any depth
    /// inside one: it stands for every variant left, so it can't name
    /// their fields or have a type in front.
    fn check_wildcard_form(&mut self, pattern: &Pattern) {
        let span = pattern.path.span();

        if !pattern.arguments.is_empty() || pattern.fields.is_some() {
            self.error(
                "`_` stands for several variants, so it can't name their fields",
                span,
            );
        }

        if let Some(front) = front_of(&pattern.path) {
            let message = format!(
                "`_` stands for every variant left, so write it without `{}.` in front",
                front.text()
            );

            self.error(message, span);
        }
    }

    /// What a variant's pattern matches, adding the names it binds and
    /// their types to `bindings`. Nothing when the variant isn't one of
    /// `ty`'s, which is reported. A `_` written wrongly inside brackets is
    /// reported as one and still matches everything, so the arms after it
    /// aren't blamed for what it would have handled.
    fn pattern_shape(
        &mut self,
        ty: &Type,
        pattern: &Pattern,
        bindings: &mut Vec<(Identifier, Type)>,
    ) -> Option<Shape> {
        let written = pattern.path.last();

        if written.name == WILDCARD {
            self.check_wildcard_form(pattern);
            bind_unknown(pattern, bindings);

            return Some(Shape::Any);
        }

        if ty.is_unknown() {
            bind_unknown(pattern, bindings);
            return None;
        }

        if let Some(number) = pattern.number {
            return self.number_shape(ty, pattern, number);
        }

        // A name on its own where a number goes, as in `Zero`. Anything
        // more is reported as any other missing variant.
        if *ty == Type::Int && pattern.plain_name().is_some() {
            let message = format!(
                "`{}` isn't a number: an `Int` is matched with numbers such as `0`, and `_` for the rest",
                pattern.path.text()
            );

            self.error(message, pattern.path.span());
            bind_unknown(pattern, bindings);

            return None;
        }

        self.note_pattern(ty, written);

        // A variant written in full, as in `std.files.FileError.NotFound`,
        // names a standard context in front that must be there.
        if let Some(message) = self.checker.wrong_context_message(&pattern.path.text()) {
            self.error(message, pattern.path.span());
        } else if let Some(message) = self.front_message(ty, &pattern.path) {
            self.error(message, pattern.path.span());
        }

        let variants = self.match_variants(ty).unwrap_or_default();

        let Some((_, fields)) = variants.into_iter().find(|(name, _)| *name == written.name) else {
            self.error(
                format!("`{ty}` has no variant `{}`", written.name),
                pattern.path.span(),
            );

            bind_unknown(pattern, bindings);
            return None;
        };

        if let Some(given) = &pattern.fields {
            return self.named_fields_shape(ty, pattern, given, &fields, bindings);
        }

        let count = pattern.arguments.len();

        if count != 0 && count != fields.len() {
            let message = format!(
                "`{}` has {}, but the pattern names {count}",
                pattern.path.text(),
                crate::naming::counted(fields.len(), "field")
            );

            self.error(message, pattern.path.span());
        }

        let mut shapes = vec![Shape::Any; fields.len()];
        let mut known = true;

        for (index, argument) in pattern.arguments.iter().enumerate() {
            let field = fields.get(index).cloned().unwrap_or(Type::Unknown);

            match self.argument_shape(&field, argument, bindings) {
                Some(shape) if index < shapes.len() => shapes[index] = shape,
                Some(_) => {}
                None => known = false,
            }
        }

        if !known {
            return None;
        }

        Some(Shape::Variant(written.name.clone(), shapes))
    }

    /// What a whole number written as a pattern for a value of `ty`
    /// matches. Only an `Int` is matched with numbers, and only with those
    /// that fit in one.
    fn number_shape(&mut self, ty: &Type, pattern: &Pattern, number: i64) -> Option<Shape> {
        let span = pattern.path.span();

        if *ty != Type::Int {
            let message = match ty {
                Type::Option(item) if **item == Type::Int => format!(
                    "`{number}` can't match `{ty}`, which isn't an `Int`: write `Some({number})`"
                ),
                _ => format!("`{number}` can't match `{ty}`, which isn't an `Int`"),
            };

            self.error(message, span);
            return None;
        }

        if !crate::check::known::fits(i128::from(number)) {
            self.check_int_literal(number, span);
            return None;
        }

        Some(Shape::Number(number))
    }

    /// What a pattern that names its struct's fields in braces matches,
    /// `Blocked { reason, at: when }`, adding the names it binds to
    /// `bindings`. Only a struct is made with braces, so only a struct's
    /// pattern takes them, and it names every field unless `..` ends it.
    fn named_fields_shape(
        &mut self,
        ty: &Type,
        pattern: &Pattern,
        given: &[FieldPattern],
        types: &[Type],
        bindings: &mut Vec<(Identifier, Type)>,
    ) -> Option<Shape> {
        let written = pattern.path.last();
        let (names, error) = self.variant_field_names(ty, &written.name);

        let Some(error) = error else {
            let message = match names.is_empty() {
                true => format!(
                    "`{0}` has no fields, so its pattern is just `{0}`",
                    written.name
                ),
                false => format!(
                    "`{0}` is made with brackets, so its pattern takes them too: `{0}({1})`",
                    written.name,
                    names.join(", ")
                ),
            };

            self.error(message, written.span);

            for field in given {
                bind_unknown_field(field, bindings);
            }

            return Some(Shape::Variant(
                written.name.clone(),
                vec![Shape::Any; names.len()],
            ));
        };

        let error = Type::Named(error);
        let mut shapes = vec![Shape::Any; names.len()];
        let mut named = vec![false; names.len()];
        let mut known = true;

        for field in given {
            let name = &field.name;

            let Some(index) = names.iter().position(|n| *n == name.name) else {
                self.error(
                    format!("`{}` has no field `{}`", written.name, name.name),
                    name.span,
                );

                bind_unknown_field(field, bindings);
                continue;
            };

            if named[index] {
                self.error(
                    format!("`{}` is given more than once", name.name),
                    name.span,
                );
                bind_unknown_field(field, bindings);
                continue;
            }

            named[index] = true;

            let field_type = types.get(index).cloned().unwrap_or(Type::Unknown);
            let defined = self.field_span(&error, &name.name);
            let kind = crate::facts::MemberKind::Field;
            self.note_member(name, &error, &field_type, kind, defined);

            match self.argument_shape(&field_type, &field.pattern, bindings) {
                Some(shape) => shapes[index] = shape,
                None => known = false,
            }
        }

        let left_out: Vec<String> = (names.iter().zip(&named))
            .filter(|(_, named)| !**named)
            .map(|(name, _)| name.clone())
            .collect();

        if !pattern.rest && !left_out.is_empty() {
            let message = format!(
                "this pattern leaves out {}: name every field, end it with `..` to skip the \
                 rest, as in `{} {{ {}, .. }}`, or write `{}` on its own",
                quote_and(&left_out),
                written.name,
                given_names(given, &names),
                written.name
            );

            self.error(message, written.span);
        }

        if !known {
            return None;
        }

        Some(Shape::Variant(written.name.clone(), shapes))
    }

    /// The names of the fields of `ty`'s variant `name`, in the order
    /// they're declared, and the struct the variant stands for, when it's
    /// one: an error, or a struct matched on itself.
    fn variant_field_names(&self, ty: &Type, name: &str) -> (Vec<String>, Option<Resolved>) {
        match ty {
            Type::Named(named) if named.kind == SymbolKind::Value => {
                let names = (self.checker.fields_of(named).unwrap_or_default().iter())
                    .map(|field| field.name.name.clone())
                    .collect();

                (names, Some(named.clone()))
            }
            Type::Option(_) if name == "Some" => (vec!["value".into()], None),
            Type::Result(..) if name == "Ok" => (vec!["value".into()], None),
            Type::Result(..) if name == "Err" => (vec!["error".into()], None),
            Type::Named(named) => {
                let variants = self.checker.variants_of(named);

                let Some(variant) = variants.into_iter().find(|v| v.name == name) else {
                    return (Vec::new(), None);
                };

                let names = (variant.fields.iter())
                    .map(|field| field.name.name.clone())
                    .collect();

                (names, variant.error)
            }
            _ => (Vec::new(), None),
        }
    }

    /// Why the part of a pattern written in front of its variant is wrong,
    /// when it is. Nothing can come in front of `Some`, `None`, `Ok` or `Err`.
    /// In front of any other variant goes the type matched there, written
    /// any way it can be.
    fn front_message(&self, ty: &Type, path: &Path) -> Option<String> {
        let front = front_of(path)?;
        let written = &path.last().name;

        match ty {
            Type::Option(_) | Type::Result(..) => Some(format!(
                "`{written}` is built in, so write it without `{}.` in front",
                front.text()
            )),
            Type::Named(named) if !self.names_variant_of(named, &front, path) => Some(format!(
                "`{}` isn't `{ty}`, the type this arm matches",
                front.text()
            )),
            _ => None,
        }
    }

    /// Whether `path`, with `front` in front of its variant, names a variant
    /// of `named`, as a value written the same way would. `front` can be
    /// `named` itself, or an enum whose values `named` holds
    /// and that has the variant, such as `MoveError` in an enum that
    /// includes it. Or `path` in full can name the error the variant stands
    /// for, such as `Room.Locked`.
    fn names_variant_of(&self, named: &Resolved, front: &Path, path: &Path) -> bool {
        let written = &path.last().name;

        if let Some(found) = self.checker.resolve(&self.scope, front) {
            if found == *named {
                return true;
            }

            let holds = matches!(found.kind, SymbolKind::Enum)
                && (self.checker).accepts(&Type::Named(named.clone()), &Type::Named(found.clone()))
                && (self.checker.variants_of(&found).iter()).any(|v| v.name == *written);

            if holds {
                return true;
            }
        }

        let error = self.checker.find_path(&self.scope, path);
        self.checker.note_context(&self.scope, path);

        (self.checker.variants_of(named).into_iter()).any(|variant| {
            variant.name == *written && variant.error.is_some() && variant.error == error
        })
    }

    /// What the pattern for one field matches. A plain name binds the
    /// field, unless the field's type has a variant by that name.
    fn argument_shape(
        &mut self,
        field: &Type,
        argument: &Pattern,
        bindings: &mut Vec<(Identifier, Type)>,
    ) -> Option<Shape> {
        let Some(name) = argument.plain_name() else {
            return self.pattern_shape(field, argument, bindings);
        };

        let variants = self.match_variants(field).unwrap_or_default();

        if variants.iter().any(|(variant, _)| *variant == name.name) {
            return self.pattern_shape(field, argument, bindings);
        }

        // A capitalised name where a variant could go is a variant that
        // isn't there, not a name to bind.
        if is_pascal_case(&name.name) && !variants.is_empty() {
            self.error(
                format!("`{field}` has no variant `{}`", name.name),
                name.span,
            );

            return None;
        }

        bindings.push((name.clone(), field.clone()));
        Some(Shape::Any)
    }

    /// Notes what a pattern's variant refers to, for editors: the error it
    /// stands for, or the enum that declares it.
    fn note_pattern(&mut self, subject: &Type, written: &Identifier) {
        let built_in = match subject {
            Type::Option(_) => ["Some", "None"].contains(&written.name.as_str()),
            Type::Result(..) => ["Ok", "Err"].contains(&written.name.as_str()),
            _ => false,
        };

        if built_in {
            self.checker.facts.builtins.push(crate::facts::BuiltinName {
                span: written.span,
                name: written.name.clone(),
                from: None,
            });

            return;
        }

        let Type::Named(named) = subject else {
            return;
        };

        let variants = self.checker.variants_of(named);

        let Some(variant) = variants.into_iter().find(|v| v.name == written.name) else {
            return;
        };

        let reference = crate::facts::Reference {
            span: written.span,
            name: written.name.clone(),
            target: variant.error.unwrap_or(variant.declared_in),
        };

        self.checker.references.get_mut().push(reference);
    }

    /// The variants of a type a `match` can take apart, each with its
    /// fields' types. Nothing for a type that has no variants.
    pub(super) fn match_variants(&self, ty: &Type) -> Option<Vec<(String, Vec<Type>)>> {
        match ty {
            Type::Unknown => Some(Vec::new()),
            Type::Option(item) => Some(vec![
                ("Some".into(), vec![(**item).clone()]),
                ("None".into(), Vec::new()),
            ]),
            Type::Result(value, error) => Some(vec![
                ("Ok".into(), vec![(**value).clone()]),
                ("Err".into(), vec![(**error).clone()]),
            ]),
            // A struct matches as its one variant, named as it is.
            Type::Named(named) if self.is_matched_struct(named) => {
                let scope = self.checker.scope_of(named);
                let fields = (self.checker.fields_of(named).unwrap_or_default().iter())
                    .map(|f| self.checker.lower_type(&scope, &f.ty))
                    .collect();

                Some(vec![(named.name.clone(), fields)])
            }
            Type::Named(named) if matches!(named.kind, SymbolKind::Enum | SymbolKind::Error) => {
                let variants = self.checker.variants_of(named).into_iter().map(|variant| {
                    let fields = variant
                        .fields
                        .iter()
                        .map(|f| self.checker.lower_type(&variant.scope, &f.ty))
                        .collect();

                    (variant.name, fields)
                });

                Some(variants.collect())
            }
            _ => None,
        }
    }
}

impl BodyChecker<'_, '_> {
    /// Whether `named` is a struct a `match` takes apart by its fields: one
    /// with fields of its own, not a single-value type.
    fn is_matched_struct(&self, named: &Resolved) -> bool {
        if named.kind != SymbolKind::Value {
            return false;
        }

        let context = &self.checker.program.contexts[&named.context];
        let name = named.name.as_str();

        (context.values.iter()).any(|value| value.name.name == name && !value.single)
    }
}

/// The fields a pattern names, written as they are, or the first field
/// when it names none: `requested` in `Overbooked { requested, .. }`.
fn given_names(given: &[FieldPattern], names: &[String]) -> String {
    if given.is_empty() {
        return names.first().cloned().unwrap_or_default();
    }

    let written: Vec<&str> = given.iter().map(|field| field.name.name.as_str()).collect();
    written.join(", ")
}

/// The pattern that matches every variant not handled above it.
const WILDCARD: &str = "_";

/// The most numbers a `Range` can hold for numbers alone to handle every
/// value of an `Int` with it, so `croft check` never has to try more.
const MOST_NUMBERS: i128 = 256;

/// The most numbers a `match` names when it leaves some out of a `Range`.
const MOST_NAMED: usize = 4;

/// Whether `handled` has an arm for every number from `low` to `high`, a
/// range of at most `MOST_NUMBERS` numbers.
fn covers(handled: &[Shape], low: i128, high: i128) -> bool {
    high - low < MOST_NUMBERS && left_out(handled, low, high).is_empty()
}

/// The numbers from `low` to `high` none of `handled` match, each written
/// out. Only used on a range of at most `MOST_NUMBERS` numbers.
fn left_out(handled: &[Shape], low: i128, high: i128) -> Vec<String> {
    let numbers: Vec<i128> = (handled.iter())
        .filter_map(|shape| match shape {
            Shape::Number(number) => Some(i128::from(*number)),
            _ => None,
        })
        .collect();

    (low..=high)
        .filter(|number| !numbers.contains(number))
        .map(|number| number.to_string())
        .collect()
}

/// Binds every plain name inside `pattern`'s brackets or braces, at any
/// depth, to an unknown type, so an arm whose pattern is wrong reports
/// nothing more.
fn bind_unknown(pattern: &Pattern, bindings: &mut Vec<(Identifier, Type)>) {
    let fields = pattern.fields.iter().flatten().map(|field| &field.pattern);

    for inner in pattern.arguments.iter().chain(fields) {
        match inner.plain_name() {
            Some(name) => bindings.push((name.clone(), Type::Unknown)),
            None => bind_unknown(inner, bindings),
        }
    }
}

/// The part of a path in front of its last name, such as `Shop.Coin` in
/// `Shop.Coin.Copper`. Nothing when the path is one name.
fn front_of(path: &Path) -> Option<Path> {
    let (_, front) = path.segments.split_last()?;

    if front.is_empty() {
        return None;
    }

    Some(Path {
        segments: front.to_vec(),
    })
}

/// Binds the name a field in a pattern's braces binds, or every name inside
/// the pattern after its `:`, to an unknown type.
fn bind_unknown_field(field: &FieldPattern, bindings: &mut Vec<(Identifier, Type)>) {
    match field.pattern.plain_name() {
        Some(name) => bindings.push((name.clone(), Type::Unknown)),
        None => bind_unknown(&field.pattern, bindings),
    }
}

/// Each name in backticks, joined with commas and a last `and`.
fn quote_and(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();

    match quoted.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => quoted.join(""),
    }
}

/// Each name in backticks, joined with commas.
fn quote_all(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    quoted.join(", ")
}
