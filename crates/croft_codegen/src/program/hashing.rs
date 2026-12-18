//! Hash indexes for large maps and sets: a function for each type that
//! fills its index from the entries it holds, and hash functions, written on
//! demand, that give equal keys the same hash.

use std::collections::HashSet;

use croft_analysis::symbols::SymbolKind;
use croft_analysis::Type;

use crate::names::{c_field, c_member_name};
use crate::types::bounds::list_item;
use crate::Generator;

impl<'a> Generator<'a> {
    /// A C expression giving the hash of `a`, a value of `ty` that can be
    /// read in place, as an `unsigned long`. Values that are equal by `==`
    /// always get the same hash.
    pub fn hash_call(&self, a: &str, ty: &Type) -> String {
        if matches!(self.canonical(ty), Type::Float) {
            return format!("croft_float_hash({a})");
        }

        if self.is_scalar(ty) {
            return format!("((unsigned long) ({a}))");
        }

        if matches!(ty, Type::String | Type::Text(_)) {
            return format!("croft_string_hash(CROFT_VIEW({a}))");
        }

        if matches!(ty, Type::Bytes | Type::SizedBytes(_)) {
            return format!("croft_bytes_hash(CROFT_BYTES_VIEW({a}))");
        }

        let name = self.hash_for(ty);

        if list_item(ty).is_some() {
            return format!("{name}({a}.items, {a}.length)");
        }

        format!("{name}(&{a})")
    }

    /// The name of the function that hashes a value of `ty`, generated
    /// later. Every list of the same items shares one.
    fn hash_for(&self, ty: &Type) -> String {
        let ty = match list_item(ty) {
            Some(item) => Type::list(self.canonical(item)),
            None => self.canonical(ty),
        };

        let name = match &ty {
            Type::List(item) => format!("croft_hash_list_{}", self.short(item)),
            _ => format!(
                "croft_hash_{}",
                self.c_type(&ty).trim_start_matches("croft_")
            ),
        };

        let mut hashes = self.hashes.borrow_mut();

        if hashes.1.insert(ty.clone()) {
            hashes.0.push(ty);
        }

        name
    }

    /// The name of the function that empties a large map or set of `ty`,
    /// clearing only the slots its entries fill.
    pub fn empty_function(&self, ty: &Type) -> String {
        format!(
            "croft_empty_{}",
            self.c_type(ty).trim_start_matches("croft_")
        )
    }

    /// The name of the function that fills the hash index of a map or set
    /// of `ty` from the entries it holds.
    pub fn index_function(&self, ty: &Type) -> String {
        format!(
            "croft_index_{}",
            self.c_type(ty).trim_start_matches("croft_")
        )
    }

    /// The function that fills the hash index of each large map and set
    /// type the program uses, for the types whose function the `written` C
    /// calls: after a `remove`, a load from `Storage` or a copy entry by
    /// entry, or, through its `CROFT_INDEX_` macro, from a standard
    /// adapter's C that fills such a map itself. Each one's prototype and
    /// macro go in `prototypes`. Then every hash function those need.
    pub fn index_functions(&self, written: &[&String], prototypes: &mut Vec<String>) -> String {
        let mut out = String::new();
        let mut done = HashSet::new();
        let mut at = 0;

        loop {
            let next = self.used_types.borrow().0.get(at).cloned();
            let Some(ty) = next else { break };

            at += 1;

            let ty = self.canonical(&ty);

            let (Some(index), Some(entries)) = (self.sizes.index(&ty), entries(&ty)) else {
                continue;
            };

            let c_type = self.c_type(&ty);

            if !done.insert(c_type.clone()) {
                continue;
            }

            let name = self.index_function(&ty);
            let call = format!("{name}(");
            let macro_name = format!("CROFT_INDEX_{c_type}");

            // Std.Http's adapters fill their header maps through the name
            // `program.h` gives that type, whatever the target sizes it at.
            let headers = self.program.contexts.contains_key("Std.Http")
                && self.canonical(&self.http_headers()) == ty;
            let alias = headers.then_some("CROFT_INDEX_croft_http_headers");

            let called = (written.iter()).any(|c| {
                c.contains(&call)
                    || c.contains(&macro_name)
                    || alias.is_some_and(|alias| c.contains(alias))
            });

            let hash = format!("value->{}[index]", entries.0);
            let (shift, mask, entry) = (index.shift, index.slots - 1, index.entry);

            // A large one emptied clears only the slots its entries fill.
            let empty = self.empty_function(&ty);

            if (written.iter()).any(|c| c.contains(&format!("{empty}("))) {
                let signature = format!("void {empty}({c_type} *value)");
                let hash = self.hash_call(&hash, entries.1);

                prototypes.push(format!("{signature};"));

                out.push_str(&format!(
                    "/* Empties a large map or set, clearing only the slots of the index its\n   \
                     entries fill, so the pages of the rest are never touched. */\n\
                     {signature}\n{{\n    croft_length index;\n    croft_length slot;\n\n    \
                     for (index = 0; index < value->length; index++) {{\n        \
                     slot = CROFT_SLOT({hash}, {shift});\n        \
                     while (value->slots[slot] != ({entry}) (index + 1)) {{\n            \
                     slot = (croft_length) ((slot + 1) & {mask}U);\n        }}\n        \
                     value->slots[slot] = 0;\n    }}\n\n    value->length = 0;\n}}\n\n"
                ));
            }

            if !called {
                continue;
            }

            let signature = format!("void {name}({c_type} *value)");
            let hash = self.hash_call(&hash, entries.1);

            prototypes.push(format!(
                "{signature};\n#define {macro_name}(value) {name}(value)"
            ));

            out.push_str(&format!(
                "/* Fills the hash index from the entries, each in the first empty slot\n   from the one its hash points to. */\n\
                 {signature}\n{{\n    croft_length index;\n    croft_length slot;\n\n    \
                 croft_clear(value->slots, sizeof (value->slots));\n    \
                 for (index = 0; index < value->length; index++) {{\n        \
                 slot = CROFT_SLOT({hash}, {shift});\n        \
                 while (value->slots[slot] != 0) {{\n            slot = (croft_length) ((slot + 1) & {mask}U);\n        }}\n        \
                 value->slots[slot] = ({entry}) (index + 1);\n    }}\n}}\n\n"
            ));
        }

        out + &self.hash_functions(prototypes)
    }

    /// Every hash function asked for, including those they need in turn.
    fn hash_functions(&self, prototypes: &mut Vec<String>) -> String {
        let mut out = String::new();
        let mut at = 0;

        loop {
            let next = self.hashes.borrow().0.get(at).cloned();
            let Some(ty) = next else { break };

            at += 1;

            let name = self.hash_for(&ty);

            let signature = match list_item(&ty) {
                Some(item) => format!(
                    "unsigned long {name}(const {} *items, croft_length length)",
                    self.c_type(item)
                ),
                None => format!("unsigned long {name}(const {} *a)", self.c_type(&ty)),
            };

            prototypes.push(format!("{signature};"));

            let body = self.hash_body(&ty);
            out.push_str(&format!("{signature}\n{{\n{body}}}\n\n"));
        }

        out
    }

    /// The body of the function that hashes a value of `ty`, reading the
    /// same parts its equality function compares.
    fn hash_body(&self, ty: &Type) -> String {
        match ty {
            Type::List(item) | Type::SizedList(item, _) => {
                let item = self.hash_call("items[index]", item);

                format!(
                    "    unsigned long hash = length;\n    croft_length index;\n\n    \
                     for (index = 0; index < length; index++) {{\n        hash = hash * 31 + {item};\n    }}\n    return hash;\n"
                )
            }
            // Equal maps can hold their keys in any order, so each entry's
            // hash is added, which gives the same in any order.
            Type::Map(key, value) => {
                let key = self.hash_call("a->keys[index]", key);
                let value = self.hash_call("a->values[index]", value);

                format!(
                    "    unsigned long hash = a->length;\n    croft_length index;\n\n    \
                     for (index = 0; index < a->length; index++) {{\n        hash += {key} * 31 + {value};\n    }}\n    return hash;\n"
                )
            }
            Type::Set(item) => {
                let item = self.hash_call("a->items[index]", item);

                format!(
                    "    unsigned long hash = a->length;\n    croft_length index;\n\n    \
                     for (index = 0; index < a->length; index++) {{\n        hash += {item};\n    }}\n    return hash;\n"
                )
            }
            Type::Option(item) => {
                let item = self.hash_call("a->value", item);
                format!("    if (!a->some) {{\n        return 0;\n    }}\n    return {item} * 31 + 1;\n")
            }
            Type::Result(value, error) => {
                let value = self.hash_call("a->value", value);
                let error = self.hash_call("a->error", error);
                format!(
                    "    if (!a->ok) {{\n        return {error} * 31 + 2;\n    }}\n    return {value} * 31 + 1;\n"
                )
            }
            Type::Errors(_) => "    return (unsigned long) a->code;\n".to_string(),
            Type::Named(named) if named.kind == SymbolKind::Enum => {
                let mut body = String::from("    unsigned long hash = (unsigned long) a->tag;\n\n");

                for variant in self.variants(named) {
                    let tag = c_member_name(named, &variant.name);

                    for (field, field_type) in &variant.fields {
                        let part = self.hash_call(
                            &format!("a->as.{}.{}", c_field(&variant.name), c_field(field)),
                            field_type,
                        );

                        body.push_str(&format!(
                            "    if (a->tag == {tag}) {{\n        hash = hash * 31 + {part};\n    }}\n"
                        ));
                    }
                }

                body.push_str("    return hash;\n");

                body
            }
            Type::Named(named) => {
                let flags = (0..self.flag_bytes(named))
                    .map(|byte| format!("(unsigned long) a->croft_flags[{byte}]"));

                let parts: Vec<String> = (self.struct_fields(named).into_iter())
                    .filter(|(field, _, _)| self.flag_bit(named, field).is_none())
                    .map(
                        |(field, field_type, _)| match self.text_capacity(named, &field) {
                            Some(_) => {
                                format!("croft_string_hash(CROFT_VIEW(a->{}))", c_field(&field))
                            }
                            None => self.hash_call(&format!("a->{}", c_field(&field)), &field_type),
                        },
                    )
                    .chain(flags)
                    .collect();

                if parts.is_empty() {
                    return "    (void) a;\n    return 0;\n".to_string();
                }

                let mut body = String::from("    unsigned long hash = 0;\n\n");

                for part in parts {
                    body.push_str(&format!("    hash = hash * 31 + {part};\n"));
                }

                body.push_str("    return hash;\n");

                body
            }
            _ => "    (void) a;\n    return 0;\n".to_string(),
        }
    }
}

/// The array a map's or set's index points into, and the type of what it
/// holds: a map's `keys` or a set's `items`.
fn entries(ty: &Type) -> Option<(&'static str, &Type)> {
    match ty {
        Type::Map(key, _) => Some(("keys", key)),
        Type::Set(item) => Some(("items", item)),
        _ => None,
    }
}
