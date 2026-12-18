//! Names and properties: locals, own fields, constants, errors, variants,
//! and `value.field`.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::Expr;

use super::Writer;
use crate::names::{c_field, c_member_name, c_name, error_code};
use crate::types::bounds::{is_bytes, is_string, list_item};

impl<'g, 'a> Writer<'g, 'a> {
    /// What a name refers to: a constant, an error, a variant, `None`, a
    /// local name or an own field.
    pub fn name(&mut self, value: &Expr, name: &str, ty: &Type) -> String {
        match self.gen.facts.meaning(value.id).cloned() {
            Some(Meaning::Const(constant)) => {
                let kept = self.gen.constant_type(&constant);
                self.typed(c_name(&constant), &kept)
            }
            Some(Meaning::Error(error)) => self.error_value(&error),
            Some(Meaning::Variant(owner, variant, error)) => {
                self.variant_value(&owner, &variant, error.as_ref(), ty)
            }
            Some(Meaning::Unit) => "0".to_string(),
            Some(Meaning::FunctionValue(function, signature)) => {
                if !self.gen.is_closing(&signature) {
                    return c_name(&function);
                }

                let adapter = self.gen.adapter(&function, &signature);
                self.closure_value(&adapter, &signature, &[])
            }
            Some(Meaning::NoneValue) => {
                let none = self.gen.narrowest(ty);
                let temp = self.temp(&none);
                self.line(format!("{temp}.some = 0;"));
                temp
            }
            _ => self.read_name(name),
        }
    }

    /// A local name's value, or an own field's, read as a full string when
    /// it is kept in its own size, or copied when it is a borrowed parameter.
    pub fn read_name(&mut self, name: &str) -> String {
        if let Some((c, ty)) = self.lookup(name) {
            return self.owned(c, &ty);
        }

        let Some(own) = &self.own else {
            return self.local_or_field(name);
        };

        let (prefix, owner) = (
            own.prefix.trim_end_matches('.').to_string(),
            own.owner.clone(),
        );

        self.read_field(owner.as_ref(), &prefix, name)
    }

    /// A local name, or else a field of the command's aggregate or the adapter.
    pub fn local_or_field(&self, name: &str) -> String {
        if let Some((c, _)) = self.lookup(name) {
            return c;
        }

        match &self.own {
            Some(own) => format!("{}{}", own.prefix, c_field(name)),
            None => name.to_string(),
        }
    }

    /// An error with no fields, as a `croft_error` value.
    pub fn error_value(&mut self, error: &Resolved) -> String {
        let temp = self.temp(&Type::Errors(Vec::new()));
        self.line(format!("{temp}.code = {};", error_code(error)));
        temp
    }

    /// Copies the error at `from` to `to` when one of them is kept in an
    /// error's field, in a narrower type than `croft_error`: the code, then
    /// the fields of whichever of `members` it is. `to` is cleared first, so
    /// no part of it is left unset.
    pub fn copy_error(&mut self, to: &str, from: &str, members: &[Resolved]) {
        let with_fields: Vec<&Resolved> = (members.iter())
            .filter(|error| self.gen.has_error_fields(error))
            .collect();

        if !with_fields.is_empty() {
            self.line(format!("croft_clear(&{to}, sizeof ({to}));"));
        }

        self.line(format!("{to}.code = {from}.code;"));

        for error in with_fields {
            let fields = c_name(error);

            self.open(format!("if ({from}.code == {})", error_code(error)));
            self.line(format!("{to}.fields.{fields} = {from}.fields.{fields};"));
            self.close();
        }
    }

    /// The field of an error at `place`, of type `ty`, as a value: an error
    /// kept there in a narrower type is copied out into a `croft_error`.
    pub fn error_field_value(&mut self, place: String, ty: &Type) -> String {
        let Some((_, members)) = self.gen.kept_error(ty) else {
            return place;
        };

        let temp = self.temp(&Type::Errors(Vec::new()));
        self.copy_error(&temp, &place, &members);

        temp
    }

    /// A variant without fields: a number for a plain enum, otherwise a
    /// struct with its tag set, or an error.
    fn variant_value(
        &mut self,
        owner: &Resolved,
        variant: &str,
        error: Option<&Resolved>,
        ty: &Type,
    ) -> String {
        let as_error = error.cloned().or_else(|| {
            let owner_type = Type::Named(owner.clone());

            if !self.gen.model.is_error(&owner_type) {
                return None;
            }

            // A variant of an enum this one includes keeps that enum's error.
            let declared = (self.gen.variants(owner).into_iter()).find(|v| v.name == variant);

            Some(declared.map_or_else(
                || Resolved {
                    context: owner.context.clone(),
                    name: format!("{}.{variant}", owner.name),
                    kind: SymbolKind::Error,
                },
                |declared| self.gen.own_error(owner, &declared),
            ))
        });

        if let Some(error) = as_error {
            return self.error_value(&error);
        }

        let tag = c_member_name(owner, variant);

        if self.gen.is_plain_enum(owner) {
            return tag;
        }

        let temp = self.temp(ty);
        self.line(format!("{temp}.tag = {tag};"));

        temp
    }

    /// `inner.field`: a field, or a built-in method that takes no arguments,
    /// such as `inner.length()`, which `method` hands on here.
    pub fn property(&mut self, inner: &Expr, field: &str) -> String {
        let inner_type = self.type_of(inner, None);

        if is_string(&inner_type) && matches!(field, "length" | "is_empty") {
            let text = self.view(inner);

            return match field {
                "length" => self.length_of(&text, &inner_type),
                _ => format!("({text}.length == 0)"),
            };
        }

        let (c, inner_type) = if is_bytes(&inner_type) {
            self.bytes_place(inner)
        } else {
            self.eval(inner, None)
        };

        let has_length = is_bytes(&inner_type)
            || list_item(&inner_type).is_some()
            || matches!(inner_type, Type::String | Type::Text(_));

        match (&inner_type, field) {
            (_, "length") if has_length => self.length_of(&c, &inner_type),
            (_, "is_empty") if has_length => format!("({c}.length == 0)"),
            (Type::Map(..) | Type::Set(_), "length") => self.length_of(&c, &inner_type),
            (Type::Map(..) | Type::Set(_), "is_empty") => format!("({c}.length == 0)"),
            (Type::Set(item), "items") => self.set_items(&c, &inner_type, item),
            (Type::Map(key, value), "keys" | "values") => {
                let item = if field == "keys" { key } else { value };
                self.map_list(&c, &inner_type, item, field)
            }
            (Type::List(item) | Type::SizedList(item, _), "first" | "last") => {
                let temp = self.temp(&Type::option((**item).clone()));

                let index = if field == "first" {
                    "0".to_string()
                } else {
                    format!("{c}.length - 1")
                };

                self.line(format!("{temp}.some = {c}.length > 0;"));
                self.open(format!("if ({temp}.some)"));
                self.line(format!("{temp}.value = {c}.items[{index}];"));
                self.close();

                temp
            }
            (Type::Option(_), "is_some") => format!("{c}.some"),
            (Type::Option(_), "is_none") => format!("(!{c}.some)"),
            (Type::Result(..), "is_ok") => format!("{c}.ok"),
            (Type::Result(..), "is_err") => format!("(!{c}.ok)"),
            (Type::Named(_), _) if self.gen.model.is_error(&inner_type) => {
                // Only one error has fields of its own to read; the checker
                // has an enum of errors matched first.
                let Some(fields) = self.gen.error_fields(&c, &inner_type) else {
                    return format!("{c}.{}", c_field(field));
                };

                let Type::Named(error) = &inner_type else {
                    return format!("{c}.{}", c_field(field));
                };

                let field_type = (self.field_types(error).into_iter())
                    .find(|(name, _)| name == field)
                    .map_or(Type::Unknown, |(_, ty)| ty);

                let place = self.read_field(None, &fields, field);
                self.error_field_value(place, &field_type)
            }
            // An identity is kept as the value it's built on.
            (Type::Named(owner), "value") if owner.kind == SymbolKind::Identity => c,
            (Type::Named(owner), _) => {
                let owner = owner.clone();
                self.read_field(Some(&owner), &c, field)
            }
            _ => format!("{c}.{}", c_field(field)),
        }
    }
}
