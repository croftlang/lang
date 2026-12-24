//! Records, `with` and enum variants with data: setting fields on a temporary.

use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Argument, Expr, ExprKind, FieldValue};

use super::{Into, Writer};
use crate::names::{c_field, c_member_name, c_name, error_code};
use crate::types::fields::is_text_or_bytes;

impl<'g, 'a> Writer<'g, 'a> {
    /// `Position { x: 10, y: 20 }`, or an error with fields. A field left out
    /// holds its starting value.
    pub fn record(&mut self, ty: &Type, fields: &[FieldValue]) -> String {
        if self.gen.model.is_error(ty) {
            let Type::Named(error) = ty else {
                return "0".to_string();
            };

            let temp = self.error_value(error);
            let prefix = format!("{temp}.fields.{}", c_name(error));
            let types = self.field_types(error);
            self.set_named_fields(&prefix, None, &types, fields);

            let starting = self.starting_values(error, fields);

            self.in_context(&error.context, |writer| {
                writer.set_named_fields(&prefix, None, &types, &starting)
            });

            self.check_fields(&temp, ty);

            return temp;
        }

        let temp = self.temp(ty);

        if let Type::Named(named) = ty {
            for byte in 0..self.gen.flag_bytes(named) {
                self.line(format!("{temp}.croft_flags[{byte}] = 0;"));
            }
        }

        self.set_fields(&temp, ty, fields);
        self.check_made_fields(&temp, ty, &given_values(fields));

        temp
    }

    /// Sets each given field of `target`, a value of type `ty`, and the
    /// starting value of each field left out.
    pub fn set_fields(&mut self, target: &str, ty: &Type, fields: &[FieldValue]) {
        let Type::Named(named) = ty else { return };
        self.set_given_fields(target, ty, fields);

        let types = self.field_types(named);
        let starting = self.starting_values(named, fields);

        self.in_context(&named.context, |writer| {
            writer.set_named_fields(target, Some(named), &types, &starting)
        });
    }

    /// Sets only the given fields of `target`, a value of type `ty`, as
    /// `with` does: a field it leaves out keeps the value it was copied with.
    pub fn set_given_fields(&mut self, target: &str, ty: &Type, fields: &[FieldValue]) {
        let Type::Named(named) = ty else { return };
        let types = self.field_types(named);

        // An error's fields are kept in its own part of `croft_error`.
        if let Some(error_fields) = self.gen.error_fields(target, ty) {
            self.set_named_fields(&error_fields, None, &types, fields);
            return;
        }

        self.set_named_fields(target, Some(named), &types, fields);
    }

    /// The fields of `named` that `given` leaves out and that have a
    /// starting value, as field values holding it.
    pub fn starting_values(&self, named: &Resolved, given: &[FieldValue]) -> Vec<FieldValue> {
        (self.gen.model.fields(named).into_iter())
            .filter(|(name, _, _)| !given.iter().any(|g| &g.name.name == name))
            .filter_map(|(_, _, field)| {
                Some(FieldValue {
                    name: field.name.clone(),
                    value: Some(field.value.clone()?),
                })
            })
            .collect()
    }

    /// Runs `write` with names looked up in `context`, such as a starting
    /// value written where its type is declared, then goes back.
    pub fn in_context<T>(&mut self, context: &str, write: impl FnOnce(&mut Self) -> T) -> T {
        let previous = std::mem::replace(&mut self.context, context.to_string());
        self.forget_ranges();
        let result = write(self);

        self.context = previous;
        self.forget_ranges();
        result
    }

    /// The fields of a value, with their types.
    pub fn field_types(&self, named: &Resolved) -> Vec<(String, Type)> {
        self.gen
            .struct_fields(named)
            .into_iter()
            .map(|(name, ty, _)| (name, ty))
            .collect()
    }

    /// Sets each given field of `target` from `types`, the owner's fields.
    fn set_named_fields(
        &mut self,
        target: &str,
        owner: Option<&Resolved>,
        types: &[(String, Type)],
        fields: &[FieldValue],
    ) {
        for given in fields {
            let name = &given.name.name;

            let field_type = types
                .iter()
                .find(|(f, _)| f == name)
                .map_or(Type::Unknown, |(_, ty)| ty.clone());

            // A list kept in a size of its own already has that size in
            // `field_type`, so only strings and `Bytes` are written apart.
            let kept_in_own_size = owner
                .and_then(|owner| self.gen.own_size(owner, name))
                .filter(is_text_or_bytes);

            // A list given to a field with a `Length` that runs out of room
            // says which field's `Length` it breaks.
            let length = owner.and_then(|owner| self.field_length(owner, name));

            let place = format!("{target}.{}", c_field(name));

            // A copy into the field says how to make the value there instead.
            let outer_advice = self.copy_advice.clone();

            if let Some(owner) = owner {
                self.copy_advice = Some(format!(
                    "A `{owner}` holds its own `{name}`. Make the value right where the \
                     `{owner}` is made, or give it a smaller `Length`",
                    owner = owner.name
                ));
            }

            // The room of the field, which a native's string or `Bytes`
            // is made in.
            let sized = kept_in_own_size
                .clone()
                .unwrap_or_else(|| field_type.clone());

            let value = self.growing_into(length, |writer| match &given.value {
                // What a native gives back is written straight into the
                // field, cut at the room it has.
                Some(value) if writer.native_room(value, &sized).is_some() => {
                    let c = writer.native_in(&place, value, &sized);
                    c.filter(|c| c != &place)
                }
                // Text turned into bytes no longer than the field holds is
                // written straight into it.
                Some(value)
                    if writer.bytes_straight_into(&place, value, kept_in_own_size.as_ref()) =>
                {
                    None
                }
                // Any string or `Bytes` can be written into a field of its own size.
                Some(value) if matches!(kept_in_own_size, Some(Type::SizedBytes(_))) => {
                    Some(writer.eval(value, None).0)
                }
                // A large string or `Bytes` from a call is written straight
                // into the field, so it's never copied there.
                Some(value)
                    if matches!(value.kind, ExprKind::Call(..))
                        && (kept_in_own_size.as_ref())
                            .is_some_and(|kept| writer.gen.is_large(kept)) =>
                {
                    let kept = kept_in_own_size.clone().unwrap_or(Type::Unknown);
                    writer.value_into(&place, value, &kept);
                    None
                }
                Some(value) if kept_in_own_size.is_some() => Some(writer.view(value)),
                // A large value is made straight in the field, and one read
                // from a name is copied there, which is an error.
                Some(value)
                    if writer.gen.is_large(&field_type)
                        && writer.gen.kept_error(&field_type).is_none() =>
                {
                    writer.value_into(&place, value, &field_type);
                    None
                }
                Some(value) if owner.is_none() || writer.gen.is_scalar(&field_type) => {
                    Some(writer.value(value, &field_type))
                }
                // A call writes its result straight into the field, and a
                // record is made in it, since the record being made is new
                // and nothing reads it yet.
                Some(value) if matches!(value.kind, ExprKind::Call(..)) => {
                    writer.value_into(&place, value, &field_type);
                    None
                }
                Some(value) if writer.record_in_place(&place, value, &field_type) => None,
                Some(value) => {
                    writer.assign(&place, value, &field_type);
                    None
                }
                None if kept_in_own_size.is_some() => Some(writer.read_name(name)),
                None => {
                    let c = writer.read_name(name);
                    let from = writer.bounded_type(&c, &field_type);
                    Some(writer.convert(c, &from, &field_type))
                }
            });

            if let Some(owner) = owner {
                let site = given.value.as_ref();
                self.observe_field(owner, name, &field_type, site, given.name.span);
            }

            // A value assigned in place is already in its field.
            let Some(value) = value else {
                self.copy_advice = outer_advice;
                continue;
            };

            // Only an error has no owner here, and its field that holds an
            // error keeps it in a narrower type.
            let kept = match owner {
                Some(_) => None,
                None => self.gen.kept_error(&field_type),
            };

            if let Some((_, members)) = kept {
                self.copy_error(&format!("{target}.{}", c_field(name)), &value, &members);
                self.copy_advice = outer_advice;
                continue;
            }

            self.write_given_field(owner, target, name, &value, given.value.as_ref());
            self.copy_advice = outer_advice;
        }
    }

    /// Makes `value`, when it's a record of `ty` (not an error), straight in
    /// `place`, which nothing reads yet. Gives back whether it did.
    pub(super) fn record_in_place(&mut self, place: &str, value: &Expr, ty: &Type) -> bool {
        let ExprKind::Record(_, fields) = &value.kind else {
            return false;
        };

        let made = self.type_of(value, Some(ty));

        if self.gen.model.is_error(&made) || self.gen.c_type(&made) != self.gen.c_type(ty) {
            return false;
        }

        if let Type::Named(named) = &made {
            for byte in 0..self.gen.flag_bytes(named) {
                self.line(format!("{place}.croft_flags[{byte}] = 0;"));
            }
        }

        self.set_fields(place, &made, fields);
        self.check_made_fields(place, &made, &given_values(fields));
        true
    }

    /// Writes `value` straight into `place`, a field of `kept`'s size, when
    /// it's `text.to_bytes()` and the text can't be longer than the field
    /// holds, so the field's own check could never fail. Gives back whether
    /// it did.
    fn bytes_straight_into(&mut self, place: &str, value: &Expr, kept: Option<&Type>) -> bool {
        let Some(Type::SizedBytes(room)) = kept else {
            return false;
        };

        let ExprKind::Call(callee, arguments) = &value.kind else {
            return false;
        };

        let ExprKind::Field(text, method) = &callee.kind else {
            return false;
        };

        let is_method = matches!(self.gen.facts.meaning(value.id), Some(Meaning::Method));

        if !is_method || method.name != "to_bytes" || !arguments.is_empty() {
            return false;
        }

        if !matches!(self.type_of(text, None), Type::String) {
            return false;
        }

        let (view, bounded) = self.bounded_view(text);

        if self.gen.bound(&bounded) > i64::from(*room) {
            return false;
        }

        self.line(format!(
            "croft_string_to_bytes({view}, CROFT_BYTES_OUT({place}));"
        ));
        true
    }

    /// `TreasureKind.Coins(count: 20)`: a variant with data, or an error enum's own variant.
    pub fn variant_call(
        &mut self,
        owner: &Resolved,
        variant: &str,
        error: Option<&Resolved>,
        arguments: &[Argument],
        ty: &Type,
        into: Into<'_>,
    ) -> String {
        let info = self
            .gen
            .variants(owner)
            .into_iter()
            .find(|v| v.name == variant);

        let Some(info) = info else {
            return "0".to_string();
        };

        let names: Vec<String> = info.fields.iter().map(|(name, _)| name.clone()).collect();
        let values = self.ordered(arguments, &names);
        let owner_is_error = self.gen.model.is_error(&Type::Named(owner.clone()));
        let is_error = error.is_some() || owner_is_error;

        let (temp, prefix) = if is_error {
            let error = error
                .cloned()
                .unwrap_or_else(|| self.gen.own_error(owner, &info));

            let temp = self.temp(&Type::Errors(Vec::new()));
            self.line(format!("{temp}.code = {};", error_code(&error)));

            let prefix = format!("{temp}.fields.{}", c_name(&error));

            (temp, prefix)
        } else {
            let temp = self.place_for(ty, into);
            self.line(format!("{temp}.tag = {};", c_member_name(owner, variant)));

            let prefix = format!("{temp}.as.{}", c_field(variant));
            (temp, prefix)
        };

        for ((name, field_type), value) in info.fields.iter().zip(values) {
            let Some(value) = value else { continue };
            let place = format!("{prefix}.{}", c_field(name));

            // What a native gives back is written straight into a string
            // or `Bytes` field with a size of its own, cut at the room it has.
            if self.native_room(value, field_type).is_some() {
                self.native_in(&place, value, field_type);

                if !is_error {
                    self.observe_field(owner, name, field_type, Some(value), value.span);
                }

                continue;
            }

            // A string kept in its own size is checked, by name, to fit.
            if let Type::Text(capacity) = field_type {
                let c = self.view(value);
                let label = format!("{}.{variant}: {name}", owner.name);
                self.store_text(&place, &c, i64::from(*capacity), &label);
                if !is_error {
                    self.observe_field(owner, name, field_type, Some(value), value.span);
                }

                continue;
            }

            // An error's field that holds an error keeps it in a narrower type.
            let kept = if is_error {
                self.gen.kept_error(field_type)
            } else {
                None
            };

            if let Some((_, members)) = kept {
                let value = self.value(value, field_type);
                self.copy_error(&place, &value, &members);
                continue;
            }

            self.assign(&place, value, field_type);

            if !is_error {
                self.observe_field(owner, name, field_type, Some(value), value.span);
            }
        }

        self.check_variant(&temp, owner, &info, ty);

        temp
    }
}

/// Each field given in a record and the expression written for it, which
/// is `None` for shorthand, `{ day }`.
fn given_values(fields: &[FieldValue]) -> Vec<(&str, Option<&Expr>)> {
    (fields.iter())
        .map(|given| (given.name.name.as_str(), given.value.as_ref()))
        .collect()
}
