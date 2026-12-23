//! `match`, written as a chain of `if`s so a `break` inside an arm still
//! ends the loop around it. A last arm of `_` is the final `else`. A
//! pattern inside another's brackets or braces adds its own test with `&&`.
//! A whole number is tested with `==`, and a struct only by the patterns
//! for its fields. Arms that each give back a constant may be written as a
//! table instead (`lookup.rs`).

use croft_analysis::symbols::SymbolKind;
use croft_analysis::Type;
use croft_syntax::ast::{Expr, MatchArm, Pattern};

use super::range::c_number;
use super::Writer;
use crate::names::{c_field, c_member_name, c_name, error_code};
use crate::types::bounds::{is_string, list_item};

/// A name a pattern binds, the C it refers to and its type.
struct Binding {
    /// The name, as the pattern writes it.
    name: String,
    /// Where its value is.
    c: String,
    /// Its type.
    ty: Type,
    /// Whether it's a field of an error, where an error is kept in a
    /// narrower type than `croft_error`.
    in_error: bool,
}

impl<'g, 'a> Writer<'g, 'a> {
    /// A `match`, giving back its value in a temporary, or nothing when it
    /// gives back `Unit`.
    pub fn check_match(&mut self, subject: &Expr, arms: &[MatchArm], ty: &Type) -> String {
        if *ty == Type::Unit {
            self.arms(subject, arms, ty, None);
            return "0".to_string();
        }

        // An arm giving back a literal longer than the type holds keeps it
        // whole: the value is kept in room for the longest literal.
        let ty = &self.room_for_literals(arms.iter().map(|arm| &arm.value), ty);

        let result = self.temp(ty);
        self.arms(subject, arms, ty, Some(&result));

        result
    }

    /// `ty`, a string's type, alone or in an `Option`, with room for the
    /// longest string literal among `values` when that's longer than it
    /// holds. Any other type is `ty`.
    pub(super) fn room_for_literals<'e>(
        &self,
        values: impl Iterator<Item = &'e Expr>,
        ty: &Type,
    ) -> Type {
        let longest = values
            .filter_map(|value| match &value.kind {
                croft_syntax::ast::ExprKind::String(text) => Some(text.len() as i64),
                _ => None,
            })
            .max();

        let Some(longest) = longest else {
            return ty.clone();
        };

        match ty {
            Type::Option(item) => Type::option(self.room_for_literals_in(item, longest)),
            ty => self.room_for_literals_in(ty, longest),
        }
    }

    /// `item`, the type of each of `items`, with room for the string
    /// literals in them, those written in list and map literals among them
    /// included: `[["a line of 40 characters"]]` has room for 40 in its
    /// inner list's strings. Lists keep the room `item` gives them.
    pub(super) fn room_for_items<'e>(
        &self,
        items: impl Iterator<Item = &'e Expr> + Clone,
        item: &Type,
    ) -> Type {
        let room = self.room_for_literals(items.clone(), item);

        items.fold(room, |room, value| self.room_for_parts(value, &room))
    }

    /// `ty`, the type of `value`, with room for the string literals in it
    /// when it's a list or map literal. Any other value keeps `ty`.
    fn room_for_parts(&self, value: &Expr, ty: &Type) -> Type {
        match (&value.kind, ty) {
            (croft_syntax::ast::ExprKind::List(items), _) => match list_item(ty) {
                Some(item) => {
                    let room = self.room_for_items(items.iter(), item);

                    match &room == item {
                        true => ty.clone(),
                        false => self.gen.list_with_room(room, self.gen.capacity(ty)),
                    }
                }
                None => ty.clone(),
            },
            (croft_syntax::ast::ExprKind::Map(entries), Type::Map(key, item)) => {
                let (keys, values) = self.room_for_entries(entries, key, item);
                Type::map(keys, values)
            }
            _ => ty.clone(),
        }
    }

    /// The types of the keys and values of a map literal's `entries`, `key`
    /// and `value`, with room for the string literals in them.
    pub(super) fn room_for_entries(
        &self,
        entries: &[(Expr, Expr)],
        key: &Type,
        value: &Type,
    ) -> (Type, Type) {
        (
            self.room_for_items(entries.iter().map(|(k, _)| k), key),
            self.room_for_items(entries.iter().map(|(_, v)| v), value),
        )
    }

    /// `ty` with room for a literal of `longest` characters, when it's a
    /// string that holds fewer.
    fn room_for_literals_in(&self, ty: &Type, longest: i64) -> Type {
        if !is_string(ty) || longest <= self.gen.bound(ty) {
            return ty.clone();
        }

        self.gen.wider(ty, &self.gen.exact_text_type(longest))
    }

    /// A `match` whose arms each write their value straight into `target`.
    pub fn match_into(&mut self, subject: &Expr, arms: &[MatchArm], ty: &Type, target: &str) {
        self.arms(subject, arms, ty, Some(target));
    }

    /// Writes each arm's test and body, each body's value into `result`
    /// when given.
    fn arms(&mut self, subject: &Expr, arms: &[MatchArm], ty: &Type, result: Option<&str>) {
        let range = self.range_of(subject);
        let (subject, subject_type) = self.eval(subject, None);

        // A number worked out, such as `n * 2`, is worked out once, when
        // more than one arm tests it.
        let subject = match subject_type == Type::Int && arms.len() > 2 && !is_place(&subject) {
            true => {
                let kept = self.temp(&subject_type);
                self.line(format!("{kept} = {subject};"));
                kept
            }
            false => subject,
        };

        // Arms that each give back a constant can be a table instead.
        if let Some(result) = result {
            if self.match_table(&subject, &subject_type, range, arms, ty, result) {
                return;
            }
        }

        for (index, arm) in arms.iter().enumerate() {
            let (test, bindings) = self.arm_test(&subject, &subject_type, &arm.pattern);

            // The checker has every case handled, so a lone arm always runs,
            // as on one error: `match error { Blocked(at) -> at }`.
            let test = if arms.len() == 1 {
                "1".to_string()
            } else {
                test
            };

            if index == 0 {
                self.open(format!("if ({test})"));
            } else {
                self.close();

                let header = if index + 1 == arms.len() {
                    "else".to_string()
                } else {
                    format!("else if ({test})")
                };

                self.open(header);
            }

            self.push_scope();

            // Only one arm runs, so the next can use this one's temporaries.
            let mark = self.temps_mark();

            for binding in bindings {
                // An error kept in an error's field is copied out to be used.
                let c = if binding.in_error {
                    self.error_field_value(binding.c, &binding.ty)
                } else {
                    binding.c
                };

                self.bind(&binding.name, c, binding.ty);
            }

            match result {
                Some(result) => {
                    self.value_into(result, &arm.value, ty);
                }
                None => {
                    self.value(&arm.value, ty);
                }
            }

            self.release_since(mark);
            self.pop_scope();
        }

        if !arms.is_empty() {
            self.close();
        }
    }

    /// The test for one arm, and each name it binds with the C it refers
    /// to and its type.
    fn arm_test(&mut self, subject: &str, ty: &Type, pattern: &Pattern) -> (String, Vec<Binding>) {
        if pattern.path.last().name == "_" {
            return ("1".to_string(), Vec::new());
        }

        let mut tests = Vec::new();
        let mut bindings = Vec::new();

        self.pattern_test(subject, ty, pattern, &mut tests, &mut bindings);

        let test = match tests.is_empty() {
            true => "1".to_string(),
            false => tests.join(" && "),
        };

        (test, bindings)
    }

    /// Adds the tests that `subject`, of type `ty`, is the number or the
    /// variant `pattern` names, and those for the patterns inside its brackets, and
    /// what each name it binds refers to.
    fn pattern_test(
        &mut self,
        subject: &str,
        ty: &Type,
        pattern: &Pattern,
        tests: &mut Vec<String>,
        bindings: &mut Vec<Binding>,
    ) {
        if let Some(number) = pattern.number {
            tests.push(format!("{subject} == {}", c_number(number)));
            return;
        }

        let (test, fields) = self.variant_test(subject, ty, &pattern.path.last().name);
        tests.push(test);

        let in_error = self.gen.model.is_error(ty);

        // Patterns in brackets go by place, and those in braces by name.
        let inner: Vec<(&Pattern, (String, Type))> = match &pattern.fields {
            Some(given) => (given.iter())
                .filter_map(|field| {
                    let (_, c, ty) = fields.iter().find(|(name, ..)| *name == field.name.name)?;
                    Some((&field.pattern, (c.clone(), ty.clone())))
                })
                .collect(),
            None => (pattern.arguments.iter())
                .zip(fields.into_iter().map(|(_, c, ty)| (c, ty)))
                .collect(),
        };

        for (argument, (c, field_type)) in inner {
            match argument.plain_name() {
                Some(name) if !self.has_variant(&field_type, &name.name) => {
                    bindings.push(Binding {
                        name: name.name.clone(),
                        c,
                        ty: field_type,
                        in_error,
                    });
                }
                _ => self.pattern_test(&c, &field_type, argument, tests, bindings),
            }
        }
    }

    /// Whether `ty` has a variant called `name`, so a plain name in a
    /// pattern for a field of that type names it instead of binding.
    fn has_variant(&self, ty: &Type, name: &str) -> bool {
        match ty {
            Type::Option(_) => ["Some", "None"].contains(&name),
            Type::Result(..) => ["Ok", "Err"].contains(&name),
            Type::Named(owner) if matches!(owner.kind, SymbolKind::Enum | SymbolKind::Error) => {
                self.gen.variants(owner).iter().any(|v| v.name == name)
            }
            _ => false,
        }
    }

    /// The test that `subject`, of type `ty`, is its variant `name`, and
    /// the name, C and type of each of that variant's fields.
    fn variant_test(
        &mut self,
        subject: &str,
        ty: &Type,
        name: &str,
    ) -> (String, Vec<(String, String, Type)>) {
        match ty {
            Type::Option(item) if name == "Some" => (
                format!("{subject}.some"),
                vec![("value".into(), format!("{subject}.value"), (**item).clone())],
            ),
            Type::Option(_) => (format!("!{subject}.some"), Vec::new()),
            Type::Result(value, _) if name == "Ok" => (
                format!("{subject}.ok"),
                vec![(
                    "value".into(),
                    format!("{subject}.value"),
                    (**value).clone(),
                )],
            ),
            Type::Result(_, error) => (
                format!("!{subject}.ok"),
                vec![(
                    "error".into(),
                    format!("{subject}.error"),
                    (**error).clone(),
                )],
            ),
            // A struct is matched on its fields alone.
            Type::Named(owner) if owner.kind == SymbolKind::Value => {
                let owner = owner.clone();

                let fields = (self.field_types(&owner).into_iter())
                    .map(|(f, t)| {
                        let c = self.read_field(Some(&owner), subject, &f);
                        (f, c, t)
                    })
                    .collect();

                ("1".to_string(), fields)
            }
            Type::Named(owner) => {
                let variants = self.gen.variants(owner);

                let Some(variant) = variants.into_iter().find(|v| v.name == name) else {
                    return ("0".to_string(), Vec::new());
                };

                if self.gen.model.is_error(ty) {
                    let error = self.gen.own_error(owner, &variant);
                    let prefix = format!("{subject}.fields.{}", c_name(&error));

                    let bindings = variant
                        .fields
                        .into_iter()
                        .map(|(f, t)| {
                            let c = format!("{prefix}.{}", c_field(&f));
                            (f, c, t)
                        })
                        .collect();

                    return (
                        format!("{subject}.code == {}", error_code(&error)),
                        bindings,
                    );
                }

                let tag = c_member_name(owner, name);

                if self.gen.is_plain_enum(owner) {
                    return (format!("{subject} == {tag}"), Vec::new());
                }

                let bindings = variant
                    .fields
                    .into_iter()
                    .map(|(f, t)| {
                        let c = format!("{subject}.as.{}.{}", c_field(name), c_field(&f));
                        (f, c, t)
                    })
                    .collect();

                (format!("{subject}.tag == {tag}"), bindings)
            }
            _ => ("0".to_string(), Vec::new()),
        }
    }
}

/// Whether `c` is a name or a place, such as `v_bay` or `t.value`, which
/// costs nothing to read again.
fn is_place(c: &str) -> bool {
    c.chars()
        .all(|ch| ch.is_ascii_alphanumeric() || "_.[]".contains(ch))
}
