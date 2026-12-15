//! C definitions for every type the program uses, each after the types it contains.

use std::collections::HashSet;

use croft_analysis::symbols::SymbolKind;
use croft_analysis::Type;

use super::width::int_width;
use crate::names::{c_field, c_name};
use crate::Generator;

impl<'a> Generator<'a> {
    /// The C definitions of every type used so far, each after the types
    /// it contains.
    pub fn type_definitions(&self) -> String {
        let mut done = HashSet::new();
        let mut out = String::new();
        let mut index = 0;

        loop {
            let next = self.used_types.borrow().0.get(index).cloned();
            let Some(ty) = next else { break };
            self.define(&ty, &mut done, &mut out);
            index += 1;
        }

        let texts: String = (self.texts.borrow().iter())
            .map(|n| {
                format!(
                    "typedef struct {{\n    croft_length length;\n    char text[{n}];\n}} croft_text_{n};\n\n"
                )
            })
            .collect();

        let byte_sizes: String = (self.byte_sizes.borrow().iter())
            .map(|n| {
                format!(
                    "typedef struct {{\n    croft_length length;\n    unsigned char items[{n}];\n}} croft_bytes_{n};\n\n"
                )
            })
            .collect();

        texts + &byte_sizes + &out
    }

    /// Adds the definition of one type to `out`, after its dependencies,
    /// unless it is already there.
    fn define(&self, ty: &Type, done: &mut HashSet<Type>, out: &mut String) {
        let ty = self.canonical(ty);

        if !done.insert(ty.clone()) {
            return;
        }

        for dependency in self.dependencies(&ty) {
            self.define(&dependency, done, out);
        }

        out.push_str(&self.definition(&ty));
    }

    /// The types a type's definition contains.
    fn dependencies(&self, ty: &Type) -> Vec<Type> {
        match ty {
            Type::List(item) | Type::SizedList(item, _) | Type::Set(item) | Type::Option(item) => {
                vec![(**item).clone()]
            }
            Type::Map(key, value) => vec![(**key).clone(), (**value).clone()],
            Type::Result(value, error) => vec![(**value).clone(), (**error).clone()],
            Type::Signature(signature) => {
                let mut types = self.signature_types(signature);
                types.extend(self.closure_types(signature));
                types
            }
            Type::Errors(_) => self
                .errors()
                .into_iter()
                .flat_map(|(_, fields)| fields)
                .map(|(_, ty)| ty)
                .collect(),
            Type::Named(named) => match named.kind {
                SymbolKind::Enum => self
                    .variants(named)
                    .into_iter()
                    .flat_map(|v| v.fields)
                    .map(|(_, ty)| ty)
                    .collect(),
                SymbolKind::Identity => Vec::new(),
                _ => self
                    .struct_fields(named)
                    .into_iter()
                    .map(|(_, ty, _)| ty)
                    .collect(),
            },
            _ => Vec::new(),
        }
    }

    /// The C definition of one type.
    fn definition(&self, ty: &Type) -> String {
        match ty {
            Type::Errors(_) => self.error_definition(),
            Type::Signature(signature) => self.signature_definition(signature),
            Type::Next(_) => NEXT_DEFINITION.to_string(),
            Type::List(_)
            | Type::SizedList(..)
            | Type::Map(..)
            | Type::Set(_)
            | Type::Option(_)
            | Type::Result(..) => self.generic_definition(ty),
            Type::Named(named) => match named.kind {
                SymbolKind::Identity => {
                    let scope = &self.program.contexts[&named.context];
                    let identity = scope.identities.iter().find(|i| i.name.name == named.name);
                    let constraints = identity.map_or(&[][..], |i| &i.constraints[..]);

                    format!(
                        "typedef {} {};\n\n",
                        int_width(self.program, &self.model, &named.context, constraints),
                        c_name(named)
                    )
                }
                SymbolKind::Enum => self.enum_definition(named),
                _ => {
                    let mut fields: Vec<String> = (self.struct_fields(named).into_iter())
                        .filter(|(name, _, _)| self.flag_bit(named, name).is_none())
                        .map(|(name, _, c)| format!("    {c} {};\n", c_field(&name)))
                        .collect();

                    let flags = self.flag_bytes(named);

                    if flags > 0 {
                        fields.push(format!("    croft_u8 croft_flags[{flags}];\n"));
                    }

                    struct_definition(&c_name(named), &fields.concat())
                }
            },
            _ => String::new(),
        }
    }
}

/// `typedef struct { ... } Name;`, with a placeholder field when there are none.
pub fn struct_definition(name: &str, fields: &str) -> String {
    let fields = if fields.is_empty() {
        "    croft_u8 unused;\n"
    } else {
        fields
    };

    format!("typedef struct {{\n{fields}}} {name};\n\n")
}

/// The C type of a `Next`: the items of the list a chain runs, how many
/// there are, the one calling `next` runs, the value that ends the chain,
/// and the function that runs the rest, which knows the types of the items
/// and the end and turns them back into them.
const NEXT_DEFINITION: &str = "typedef struct croft_next {
    const void *items;
    croft_length length;
    croft_length at;
    const void *last;
    void (*run)(void);
} croft_next;

";
