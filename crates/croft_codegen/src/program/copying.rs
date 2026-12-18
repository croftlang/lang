//! Copies of large values that take only the parts in use: a string's
//! characters up to its length, a list's items up to its length, an
//! option's value when it has one, a result's value or its error, and the
//! fields of the variant an enum value is. Small values are copied whole,
//! as C assigns them, which costs less than working out what's in use.
//!
//! A large value is never cleared past what it uses either, so its unused
//! room holds whatever was there. Nothing reads that room: equality, saves,
//! hashing and `debug` all stop at a collection's length, and only these
//! copies, never C's whole assignment, move a large value.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::Type;

use crate::names::{c_field, c_member_name};
use crate::Generator;

/// The most bytes a value takes and still be copied and cleared whole.
/// Past this, copying only the parts in use pays for working them out.
pub const WHOLE_COPY_BYTES: i64 = 128;

impl<'a> Generator<'a> {
    /// Whether a value of `ty` is large enough to be copied and cleared
    /// only as far as it's in use.
    pub fn copied_in_parts(&self, ty: &Type) -> bool {
        if self.is_scalar(ty) {
            return false;
        }

        let parts = match ty {
            Type::String | Type::Text(_) | Type::Bytes | Type::SizedBytes(_) => true,
            Type::List(_) | Type::SizedList(..) => true,
            // One with a hash index is copied in parts only when it's large,
            // which a program never does, but a large one is never cleared.
            Type::Map(..) | Type::Set(_) => self.sizes.index(ty).is_none() || self.is_large(ty),
            Type::Option(_) | Type::Result(..) => true,
            Type::Named(named) => matches!(
                named.kind,
                SymbolKind::Value
                    | SymbolKind::Entity
                    | SymbolKind::Aggregate
                    | SymbolKind::Event
                    | SymbolKind::Enum
            ),
            _ => false,
        };

        parts && self.memory_size(ty) > WHOLE_COPY_BYTES
    }

    /// A C statement that copies `from` into `to`, two places of `ty`
    /// with the same C type: whole when it's small, else only the parts in
    /// use.
    pub fn copy_statement(&self, to: &str, from: &str, ty: &Type) -> String {
        if !self.copied_in_parts(ty) {
            return format!("{to} = {from};");
        }

        match ty {
            Type::String | Type::Text(_) => format!(
                "{to}.length = {from}.length; croft_copy({to}.text, {from}.text, {from}.length);"
            ),
            Type::Bytes | Type::SizedBytes(_) => format!(
                "{to}.length = {from}.length; croft_copy({to}.items, {from}.items, {from}.length);"
            ),
            Type::List(_) | Type::SizedList(..) | Type::Set(_) => format!(
                "{to}.length = {from}.length; \
                 croft_copy({to}.items, {from}.items, {from}.length * sizeof ({from}.items[0]));{}",
                self.slots_copy(to, from, ty)
            ),
            Type::Map(..) => format!(
                "{to}.length = {from}.length; \
                 croft_copy({to}.keys, {from}.keys, {from}.length * sizeof ({from}.keys[0])); \
                 croft_copy({to}.values, {from}.values, {from}.length * sizeof ({from}.values[0]));{}",
                self.slots_copy(to, from, ty)
            ),
            _ => {
                let name = self.copy_function(ty);
                format!("{name}(&{to}, &{from});")
            }
        }
    }

    /// The copy of the hash index of `from`, a map or set of `ty`, into
    /// `to`, when it has one: whole, as its slots are spread at random.
    fn slots_copy(&self, to: &str, from: &str, ty: &Type) -> String {
        match self.sizes.index(ty) {
            Some(_) => format!(" croft_copy({to}.slots, {from}.slots, sizeof ({from}.slots));"),
            None => String::new(),
        }
    }

    /// The name of the function that copies a value of `ty` in parts,
    /// written later. Every type with the same C type shares one.
    fn copy_function(&self, ty: &Type) -> String {
        let c_type = self.c_type(ty);
        let name = format!("croft_copy_{}", c_type.trim_start_matches("croft_"));
        let mut copies = self.copies.borrow_mut();

        if copies.1.insert(c_type) {
            copies.0.push(ty.clone());
        }

        name
    }

    /// Every copy function asked for, including those they need in turn.
    pub fn copy_functions(&self, prototypes: &mut Vec<String>) -> String {
        let mut out = String::new();
        let mut index = 0;

        loop {
            let next = self.copies.borrow().0.get(index).cloned();
            let Some(ty) = next else { break };

            index += 1;

            let name = self.copy_function(&ty);
            let c_type = self.c_type(&ty);
            let signature = format!("void {name}({c_type} *to, const {c_type} *from)");

            prototypes.push(format!("{signature};"));

            let body = self.copy_body(&ty);
            out.push_str(&format!("{signature}\n{{\n{body}}}\n\n"));
        }

        out
    }

    /// The C statements that copy each field of `from` into `to`, two
    /// records of `named`, apart from the fields in `skip`, which a `with`
    /// is about to set.
    pub fn field_copies(
        &self,
        to: &str,
        from: &str,
        named: &Resolved,
        skip: &[String],
    ) -> Vec<String> {
        let mut copies = Vec::new();

        for (field, field_type, _) in self.struct_fields(named) {
            if self.flag_bit(named, &field).is_some() || skip.contains(&field) {
                continue;
            }

            // A field kept in its own size is copied as that size.
            let kept = self.own_size(named, &field).unwrap_or(field_type);
            let place = c_field(&field);
            copies.push(self.copy_statement(
                &format!("{to}.{place}"),
                &format!("{from}.{place}"),
                &kept,
            ));
        }

        for byte in 0..self.flag_bytes(named) {
            copies.push(format!(
                "{to}.croft_flags[{byte}] = {from}.croft_flags[{byte}];"
            ));
        }

        copies
    }

    /// The body of the function that copies a value of `ty` in parts.
    fn copy_body(&self, ty: &Type) -> String {
        let line = |to: &str, from: &str, ty: &Type| {
            format!("    {}\n", self.copy_statement(to, from, ty))
        };

        match ty {
            Type::Option(item) => format!(
                "    to->some = from->some;\n    if (from->some) {{\n    {}    }}\n",
                line("to->value", "from->value", item)
            ),
            Type::Result(value, error) => format!(
                "    to->ok = from->ok;\n    if (from->ok) {{\n    {}    }}\n    else {{\n    {}    }}\n",
                line("to->value", "from->value", value),
                line("to->error", "from->error", error)
            ),
            Type::Named(named) if named.kind == SymbolKind::Enum => {
                let mut body = String::from("    to->tag = from->tag;\n");

                for variant in self.variants(named) {
                    if variant.fields.is_empty() {
                        continue;
                    }

                    let tag = c_member_name(named, &variant.name);
                    let mut fields = String::new();

                    for (field, field_type) in &variant.fields {
                        let place = format!("as.{}.{}", c_field(&variant.name), c_field(field));
                        let to = format!("to->{place}");
                        let from = format!("from->{place}");
                        fields.push_str(&format!("    {}", line(&to, &from, field_type)));
                    }

                    body.push_str(&format!("    if (from->tag == {tag}) {{\n{fields}    }}\n"));
                }

                body
            }
            Type::Named(named) => (self.field_copies("(*to)", "(*from)", named, &[]).into_iter())
                .map(|copy| format!("    {copy}\n"))
                .collect(),
            _ => "    *to = *from;\n".to_string(),
        }
    }
}
