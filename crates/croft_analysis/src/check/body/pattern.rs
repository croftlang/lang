//! `match`: arms tried in order, each a variant with a binding or a pattern
//! for each of its fields, or `_` for the rest. Together the arms handle
//! every value, and each arm handles something the arms above it don't.

use croft_syntax::ast::{Expr, Identifier, MatchArm, Path, Pattern};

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

        if self.match_variants(&subject_type).is_none() {
            self.error(format!("can't match on `{subject_type}`"), subject.span);
            return Type::Unknown;
        }

        let mut result = expected.cloned();
        let mut handled: Vec<Shape> = Vec::new();
        let mut after_wildcard = false;

        for (index, arm) in arms.iter().enumerate() {
            let is_wildcard = arm.pattern.path.last().name == WILDCARD;
            let mut bindings = Vec::new();

            if is_wildcard {
                self.check_wildcard(arm, index + 1 == arms.len(), &subject_type, &handled);
            }

            let shape = match is_wildcard {
                true => Some(Shape::Any),
                false => self.pattern_shape(&subject_type, &arm.pattern, &mut bindings),
            };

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

        if !subject_type.is_unknown() {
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

        if !arm.pattern.arguments.is_empty() {
            self.error(
                "`_` stands for several variants, so it can't name their fields",
                span,
            );
        }

        if let Some(front) = front_of(&arm.pattern.path) {
            let message = format!(
                "`_` stands for every variant left, so write it without `{}.` in front",
                front.text()
            );

            self.error(message, span);
        }

        let has_variants = self.match_variants(subject).is_some_and(|v| !v.is_empty());

        if has_variants && !self.is_useful(handled, &Shape::Any, subject) {
            self.error(
                "every variant is already handled, so `_` is never reached",
                span,
            );
        }
    }

    /// What a variant's pattern matches, adding the names it binds and
    /// their types to `bindings`. Nothing when the variant isn't one of
    /// `ty`'s, which is reported.
    fn pattern_shape(
        &mut self,
        ty: &Type,
        pattern: &Pattern,
        bindings: &mut Vec<(Identifier, Type)>,
    ) -> Option<Shape> {
        let written = pattern.path.last();

        if ty.is_unknown() {
            bind_unknown(&pattern.arguments, bindings);
            return None;
        }

        self.note_pattern(ty, written);

        // A variant written in full, as in `Std.Files.FileError.NotFound`,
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

            bind_unknown(&pattern.arguments, bindings);
            return None;
        };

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
    /// `named` itself, or an enum or error set whose values `named` holds
    /// and that has the variant, such as `Room.Error` in an enum that
    /// includes it. Or `path` in full can name the error the variant stands
    /// for, such as `Room.Locked`.
    fn names_variant_of(&self, named: &Resolved, front: &Path, path: &Path) -> bool {
        let written = &path.last().name;

        if let Some(found) = self.checker.resolve(&self.scope, front) {
            if found == *named {
                return true;
            }

            let holds = matches!(found.kind, SymbolKind::Enum | SymbolKind::ErrorSet)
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
            Type::Named(named)
                if matches!(
                    named.kind,
                    SymbolKind::Enum | SymbolKind::ErrorSet | SymbolKind::Error
                ) =>
            {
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

/// The pattern that matches every variant not handled above it.
const WILDCARD: &str = "_";

/// Binds every plain name among `arguments`, and inside them, to an
/// unknown type, so an arm whose pattern is wrong reports nothing more.
fn bind_unknown(arguments: &[Pattern], bindings: &mut Vec<(Identifier, Type)>) {
    for argument in arguments {
        match argument.plain_name() {
            Some(name) => bindings.push((name.clone(), Type::Unknown)),
            None => bind_unknown(&argument.arguments, bindings),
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

/// Each name in backticks, joined with commas.
fn quote_all(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    quoted.join(", ")
}
