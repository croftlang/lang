//! Enums: a number when no variant carries data, otherwise a tag and a union.

use croft_analysis::types::Resolved;

use super::define::struct_definition;
use crate::names::{c_field, c_member_name, c_name};
use crate::Generator;

impl<'a> Generator<'a> {
    /// The C definition of an enum and a `#define` for each variant's tag.
    pub(super) fn enum_definition(&self, named: &Resolved) -> String {
        let name = c_name(named);
        let variants = self.variants(named);

        let tags: String = (variants.iter().enumerate())
            .map(|(index, variant)| {
                format!("#define {} {index}\n", c_member_name(named, &variant.name))
            })
            .collect();

        if self.is_plain_enum(named) {
            return format!("typedef croft_u8 {name};\n{tags}\n");
        }

        let mut cases = String::new();

        for variant in variants.iter().filter(|v| !v.fields.is_empty()) {
            let fields: String = variant
                .fields
                .iter()
                .map(|(f, ty)| format!("            {} {};\n", self.c_type(ty), c_field(f)))
                .collect();

            cases.push_str(&format!(
                "        struct {{\n{fields}        }} {};\n",
                c_field(&variant.name)
            ));
        }

        let body =
            format!("    croft_u8 tag;\n    union {{\n{cases}        croft_u8 none;\n    }} as;\n");

        format!("{tags}{}", struct_definition(&name, &body))
    }
}
