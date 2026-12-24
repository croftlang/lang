//! The fields of the structs for values and errors. A
//! string field with a `Length` other than the shared string size is
//! kept in a `croft_text_N` of just that many characters, a `Bytes` field
//! with one other than the shared `Bytes` size in a `croft_bytes_N`, and a list
//! field with one shorter than the longest list of its items in a
//! `croft_listN_...`. When a value has two or more `Bool`
//! fields, each is one bit of `croft_flags`, eight to a byte.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Type, VariantInfo};
use croft_syntax::ast::{ConstraintUse, TypeExpr};

use super::bounds::list_item;
use super::constant::evaluate;
use super::width::{declared_range, int_width, width_for};
use crate::function::has_contents_constraint;
use crate::Generator;

/// Whether a field's own size is a string's or `Bytes`', kept in a
/// `croft_text_N` or `croft_bytes_N` while its type stays `String` or
/// `Bytes`. Any other own size, a list's, map's, set's, option's or
/// result's, is the field's whole type.
pub fn is_text_or_bytes(kept: &Type) -> bool {
    matches!(kept, Type::Text(_) | Type::SizedBytes(_))
}

impl<'a> Generator<'a> {
    /// A struct's fields: name, Croft type and C type. Whole numbers with a
    /// `Range` get the smallest C type that fits, and a list kept in its own
    /// size has that size in its type.
    pub fn struct_fields(&self, named: &Resolved) -> Vec<(String, Type, String)> {
        (self.model.fields(named).into_iter())
            .map(|(name, ty, field)| {
                let kept = self.own_size(named, &name);

                let c = match &kept {
                    Some(kept) => self.c_type(kept),
                    None => match ty {
                        Type::Int => int_width(
                            self.program,
                            &self.model,
                            &named.context,
                            &field.constraints,
                        )
                        .to_string(),
                        _ => self.c_type(&ty),
                    },
                };

                let ty = match kept {
                    Some(kept) if !is_text_or_bytes(&kept) => kept,
                    _ => ty,
                };

                (name, ty, c)
            })
            .collect()
    }

    /// How many characters a string field keeps, when that is more or fewer
    /// than a string with no `Length` holds: its own `Length`. Errors and
    /// adapters keep full strings.
    pub fn text_capacity(&self, owner: &Resolved, field: &str) -> Option<i64> {
        self.kept_capacity(owner, field, &Type::String)
    }

    /// How many values a `Bytes` field keeps, when that is more or fewer
    /// than a `Bytes` with no `Length` holds: its own `Length`.
    pub fn bytes_field_capacity(&self, owner: &Resolved, field: &str) -> Option<i64> {
        self.kept_capacity(owner, field, &Type::Bytes)
    }

    /// The `Range` that keeps whole-number field `field` of `named` in a
    /// narrower C type than `croft_int`, such as `croft_u8`, when it's kept
    /// in one. A value given to the field is checked against it before it's
    /// cut down to fit.
    pub fn narrowing_range(&self, named: &Resolved, field: &str) -> Option<ConstraintUse> {
        // An error keeps its whole numbers in `croft_int`, in `croft_error`.
        if self.model.is_error(&Type::Named(named.clone())) {
            return None;
        }

        let fields = self.model.fields(named);
        let (_, ty, declared) = fields.into_iter().find(|(name, _, _)| name == field)?;

        if ty != Type::Int || self.own_size(named, field).is_some() {
            return None;
        }

        // The first `Range` with constant ends decides the C type.
        let constraint = declared.constraints.iter().find(|constraint| {
            self.range_of_constraint(&named.context, constraint)
                .is_some()
        })?;

        let (low, high) = self.range_of_constraint(&named.context, constraint)?;

        if width_for(low, high) == "croft_int" {
            return None;
        }

        Some(constraint.clone())
    }

    /// The C type narrower than `croft_int` that whole-number field `field`
    /// of `named` is kept in, such as `croft_u8`, when it's kept in one.
    pub fn narrow_field_type(&self, named: &Resolved, field: &str) -> Option<String> {
        self.narrowing_range(named, field)?;

        (self.struct_fields(named).into_iter())
            .find(|(name, _, _)| name == field)
            .map(|(_, _, c_type)| c_type)
    }

    /// The lowest and highest values `constraint` allows, when it's a
    /// `Range` with constant ends.
    pub fn range_of_constraint(
        &self,
        context: &str,
        constraint: &ConstraintUse,
    ) -> Option<(i64, i64)> {
        declared_range(
            self.program,
            &self.model,
            context,
            std::slice::from_ref(constraint),
        )
    }

    /// The type a field is kept in when it has a size of its own: a
    /// `croft_text_N`, a `croft_bytes_N` or a `croft_listN_...`.
    pub fn own_size(&self, owner: &Resolved, field: &str) -> Option<Type> {
        if let Some(capacity) = self.text_capacity(owner, field) {
            return Some(self.text_type(capacity));
        }

        if let Some(capacity) = self.bytes_field_capacity(owner, field) {
            return Some(self.bytes_type(capacity));
        }

        self.list_field_type(owner, field)
            .or_else(|| self.contents_field_type(owner, field))
    }

    /// The type a field is kept in when what it holds has sizes of its own:
    /// the items, keys, values or contents its written type's arguments give
    /// a `Length`, as in `Map<String & Length(0, 64), String where
    /// Length(0, 256)>`, or a list's items an `each Length`.
    fn contents_field_type(&self, owner: &Resolved, field: &str) -> Option<Type> {
        if !self.keeps_own_sizes(owner) {
            return None;
        }

        let fields = self.model.fields(owner);
        let (_, ty, declared) = fields.into_iter().find(|(name, _, _)| name == field)?;
        let sized = self.sized_contents(&owner.context, &ty, &declared.ty, &declared.constraints);

        (sized != ty).then_some(sized)
    }

    /// `ty` with what it holds kept in the sizes `written` gives its type
    /// arguments, however deep, and a list's items in the size an `each
    /// Length` among `constraints` gives them.
    pub fn sized_contents(
        &self,
        context: &str,
        ty: &Type,
        written: &TypeExpr,
        constraints: &[ConstraintUse],
    ) -> Type {
        let argument = |index: usize, inner: &Type| match written.arguments.get(index) {
            Some(written) => self.sized_argument(context, inner, written),
            None => inner.clone(),
        };

        match ty {
            Type::List(item) => {
                let mut item = argument(0, item);

                if let Some(length) = self.each_length(context, constraints) {
                    item = self.sized_to(item, length);
                }

                Type::List(Box::new(item))
            }
            Type::SizedList(item, capacity) => {
                let item = argument(0, item);

                Type::SizedList(Box::new(item), *capacity)
            }
            Type::Set(item) => Type::Set(Box::new(argument(0, item))),
            Type::Option(item) => Type::Option(Box::new(argument(0, item))),
            Type::Map(key, value) => Type::map(argument(0, key), argument(1, value)),
            Type::Result(value, error) => Type::result(argument(0, value), argument(1, error)),
            _ => ty.clone(),
        }
    }

    /// A type argument's type, `inner`, kept in the size its own `Length`
    /// gives it, with what it holds sized too.
    fn sized_argument(&self, context: &str, inner: &Type, written: &TypeExpr) -> Type {
        let sized = self.sized_contents(context, inner, written, &[]);

        match self.length_bound(context, &written.constraints) {
            Some(length) => self.sized_to(sized, length),
            None => sized,
        }
    }

    /// `ty` kept in room for `length`: characters for a string, values for
    /// `Bytes` and items for a list. Other types keep their size.
    fn sized_to(&self, ty: Type, length: i64) -> Type {
        match ty {
            Type::String => self.text_type(length.max(1)),
            Type::Bytes => self.bytes_type(length.max(1)),
            Type::List(item) => self.list_type(*item, length),
            ty => ty,
        }
    }

    /// The most an `each Length` among `constraints` allows each item.
    fn each_length(&self, context: &str, constraints: &[ConstraintUse]) -> Option<i64> {
        let length = constraints
            .iter()
            .find(|c| c.each && c.name.text() == "Length")?;

        evaluate(self.program, &self.model, context, length.arguments.last()?)
    }

    /// The type a string or `Bytes` field of `owner`, of type `ty`, is kept
    /// in: its own size when it has one, so a constraint on it knows how
    /// long it can be. Any other field's type is `ty`.
    pub fn kept_type(&self, owner: &Resolved, field: &str, ty: &Type) -> Type {
        if !matches!(ty, Type::String | Type::Bytes) {
            return ty.clone();
        }

        self.own_size(owner, field).unwrap_or_else(|| ty.clone())
    }

    /// The type a list field is kept in when its `Length` allows fewer items
    /// than every other list of its items holds.
    fn list_field_type(&self, owner: &Resolved, field: &str) -> Option<Type> {
        if !self.keeps_own_sizes(owner) {
            return None;
        }

        let fields = self.model.fields(owner);
        let (_, ty, declared) = fields.into_iter().find(|(name, _, _)| name == field)?;
        let item = list_item(&ty)?.clone();
        let capacity = self.length_bound(&owner.context, &declared.constraints)?;
        let item =
            match self.sized_contents(&owner.context, &ty, &declared.ty, &declared.constraints) {
                Type::List(sized) => *sized,
                _ => item,
            };

        match self.list_type(item, capacity) {
            sized @ Type::SizedList(..) => Some(sized),
            _ => None,
        }
    }

    /// Whether `owner` keeps fields in sizes of their own: values do, but
    /// errors and adapters keep full ones.
    fn keeps_own_sizes(&self, owner: &Resolved) -> bool {
        owner.kind == SymbolKind::Value && !self.model.is_error(&Type::Named(owner.clone()))
    }

    /// The `Length` of a field of type `kind`, `String` or `Bytes`, when it
    /// differs from the shared size for that type, the target's
    /// shared string or `Bytes` size, shorter or longer.
    fn kept_capacity(&self, owner: &Resolved, field: &str, kind: &Type) -> Option<i64> {
        if !self.keeps_own_sizes(owner) {
            return None;
        }

        let fields = self.model.fields(owner);
        let (_, ty, declared) = fields.into_iter().find(|(name, _, _)| name == field)?;

        if ty != *kind {
            return None;
        }

        let capacity = self
            .length_bound(&owner.context, &declared.constraints)?
            .max(1);

        match kind {
            Type::String => (capacity != self.sizes.string_capacity).then_some(capacity),
            _ => (capacity != self.sizes.bytes_capacity).then_some(capacity),
        }
    }

    /// The most a `Length` among `constraints` allows, when there is one.
    pub fn length_bound(&self, context: &str, constraints: &[ConstraintUse]) -> Option<i64> {
        let length = constraints
            .iter()
            .find(|c| !c.each && c.name.text() == "Length")?;

        let high = length.arguments.last()?;

        evaluate(self.program, &self.model, context, high)
    }

    /// The variants of an enum. A string, `Bytes` or list field with a
    /// `Length` is kept in its own size, as on a value, and so are the
    /// items, keys and values its written type gives a `Length`. Errors
    /// keep full strings.
    pub fn variants(&self, named: &Resolved) -> Vec<VariantInfo> {
        let mut variants = self.model.variants(named);

        if self.model.is_error(&Type::Named(named.clone())) {
            return variants;
        }

        for variant in &mut variants {
            let declared = &variant.declared_in;

            if variant.error.is_some() || declared.kind != SymbolKind::Enum {
                continue;
            }

            let record = (self.program.contexts.get(&declared.context))
                .and_then(|context| context.enums.iter().find(|e| e.name.name == declared.name))
                .and_then(|decl| decl.variants.iter().find(|v| v.name.name == variant.name));

            let Some(record) = record else { continue };

            for (name, ty) in &mut variant.fields {
                let Some(field) = record.fields.iter().find(|f| f.name.name == *name) else {
                    continue;
                };

                *ty = self.written_parameter_type(
                    &declared.context,
                    ty.clone(),
                    &field.constraints,
                    Some(&field.ty),
                );
            }
        }

        variants
    }

    /// A string, `Bytes` or list parameter's type: bounded by its `Length`,
    /// when it has one.
    pub fn parameter_type(&self, context: &str, ty: Type, constraints: &[ConstraintUse]) -> Type {
        match (ty, self.length_bound(context, constraints)) {
            (Type::String, Some(length)) => self.text_type(length),
            (Type::Bytes, Some(length)) => self.bytes_type(length),
            (Type::List(item), Some(length)) => self.list_type(*item, length),
            (ty, _) => ty,
        }
    }

    /// `parameter_type`, with what it holds kept in the sizes its written
    /// type, `written`, gives its type arguments: a parameter's or result's
    /// `Map<String & Length(0, 64), String>` keeps its keys in 64
    /// characters.
    pub fn written_parameter_type(
        &self,
        context: &str,
        ty: Type,
        constraints: &[ConstraintUse],
        written: Option<&TypeExpr>,
    ) -> Type {
        let sized = self.parameter_type(context, ty, constraints);

        match written {
            Some(written) if has_contents_constraint(written) => {
                self.sized_contents(context, &sized, written, constraints)
            }
            _ => sized,
        }
    }

    /// The type a port's result, of type `ty`, is kept in: like
    /// `written_parameter_type`, but each list, however deep, has the room
    /// its own `Length` gives it, more or less than other lists of its
    /// items. `Sizes::measure` doesn't count those `Length`s, so a port
    /// giving back up to 16 arguments doesn't make every list of strings
    /// hold 16.
    pub fn port_result_type(
        &self,
        context: &str,
        ty: Type,
        constraints: &[ConstraintUse],
        written: Option<&TypeExpr>,
    ) -> Type {
        let argument =
            |index: usize, inner: Type| match written.and_then(|w| w.arguments.get(index)) {
                Some(written) => {
                    self.port_result_type(context, inner, &written.constraints, Some(written))
                }
                None => inner,
            };

        let ty = match ty {
            Type::List(item) => Type::List(Box::new(argument(0, *item))),
            Type::Option(item) => Type::Option(Box::new(argument(0, *item))),
            Type::Set(item) => Type::Set(Box::new(argument(0, *item))),
            Type::Map(key, value) => Type::map(argument(0, *key), argument(1, *value)),
            Type::Result(value, error) => Type::result(argument(0, *value), *error),
            ty => ty,
        };

        match (ty, self.length_bound(context, constraints)) {
            (Type::List(item), Some(length)) => self.list_with_room(*item, length),
            (ty, _) => self.parameter_type(context, ty, constraints),
        }
    }

    /// Where a `Bool` field is kept when its owner's flags are packed: the
    /// byte of `croft_flags`, and the mask for its bit.
    pub fn flag_bit(&self, owner: &Resolved, field: &str) -> Option<(usize, u8)> {
        let flags = self.flag_fields(owner);
        let index = flags.iter().position(|name| name == field)?;
        Some((index / 8, 1 << (index % 8)))
    }

    /// How many bytes of `croft_flags` an owner has: none unless it packs.
    pub fn flag_bytes(&self, owner: &Resolved) -> usize {
        self.flag_fields(owner).len().div_ceil(8)
    }

    /// The `Bool` fields packed into bits, in order: those of a value with
    /// at least two of them.
    fn flag_fields(&self, owner: &Resolved) -> Vec<String> {
        if owner.kind != SymbolKind::Value || self.model.is_error(&Type::Named(owner.clone())) {
            return Vec::new();
        }

        let flags: Vec<String> = (self.model.fields(owner).into_iter())
            .filter(|(_, ty, _)| *ty == Type::Bool)
            .map(|(name, _, _)| name)
            .collect();

        if flags.len() < 2 {
            return Vec::new();
        }

        flags
    }
}
