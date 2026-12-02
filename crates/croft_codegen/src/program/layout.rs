//! How big a saved value can be, and a description of its layout whose
//! hash marks every saved file, so a change of layout is noticed on loading.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::Type;

use crate::Generator;

impl<'a> Generator<'a> {
    /// The most bytes a save of `aggregate` takes: the hash of its layout,
    /// then its fields.
    pub fn saved_size(&self, aggregate: &Resolved) -> i64 {
        4 + self.serialized_size(&Type::Named(aggregate.clone()))
    }

    /// `Bytes` with room for a save of `aggregate`, and no more.
    pub fn saved_bytes(&self, aggregate: &Resolved) -> Type {
        self.bytes_type(self.saved_size(aggregate))
    }

    /// The most bytes a value of the type can take once written.
    pub fn serialized_size(&self, ty: &Type) -> i64 {
        let ty = self.canonical(ty);

        if self.is_scalar(&ty) {
            return 4;
        }

        match &ty {
            Type::String => 2 + self.sizes.string_capacity,
            Type::Text(length) => 2 + i64::from(*length),
            Type::Bytes => 2 + self.sizes.bytes_capacity,
            Type::SizedBytes(length) => 2 + i64::from(*length),
            Type::List(item) | Type::SizedList(item, _) => {
                2 + self.capacity(&ty) * self.serialized_size(item)
            }
            Type::Set(item) => 2 + self.sizes.set_capacity(&ty) * self.serialized_size(item),
            Type::Option(item) => 4 + self.serialized_size(item),
            Type::Map(key, value) => {
                2 + self.sizes.map_capacity(&ty)
                    * (self.serialized_size(key) + self.serialized_size(value))
            }
            Type::Named(named) if named.kind == SymbolKind::Enum => {
                let variants = self.variants(named).into_iter().map(|variant| {
                    (variant.fields.iter())
                        .map(|(_, ty)| self.serialized_size(ty))
                        .sum::<i64>()
                });

                4 + variants.max().unwrap_or(0)
            }
            Type::Named(named) => {
                let fields: i64 = (self.struct_fields(named).into_iter())
                    .filter(|(field, _, _)| self.flag_bit(named, field).is_none())
                    .map(|(field, ty, _)| match self.own_size(named, &field) {
                        Some(Type::SizedList(..)) | None => self.serialized_size(&ty),
                        Some(kept) => 2 + self.bound(&kept),
                    })
                    .sum();

                fields + self.flag_bytes(named) as i64
            }
            Type::Errors(_) => {
                let all: Vec<Resolved> = (self.errors().into_iter())
                    .map(|(error, _)| error)
                    .collect();

                self.serialized_error_size(&all)
            }
            _ => 0,
        }
    }

    /// The most bytes an error that's one of `members` takes once written:
    /// its code, then the fields of the largest.
    fn serialized_error_size(&self, members: &[Resolved]) -> i64 {
        let largest = (self.errors().into_iter())
            .filter(|(error, _)| members.contains(error))
            .map(|(_, fields)| {
                (fields.iter())
                    .map(|(_, ty)| match self.kept_error(ty) {
                        Some((_, held)) => self.serialized_error_size(&held),
                        None => self.serialized_size(ty),
                    })
                    .sum::<i64>()
            })
            .max()
            .unwrap_or(0);

        4 + largest
    }

    /// A description of how a type is laid out, which changes whenever its
    /// saved form would. Its hash goes at the start of every saved file.
    pub fn layout(&self, ty: &Type) -> String {
        let ty = self.canonical(ty);

        match &ty {
            Type::List(item) => format!("List<{}>", self.layout(item)),
            Type::SizedList(item, length) => format!("List<{},{length}>", self.layout(item)),
            Type::Option(item) => format!("Option<{}>", self.layout(item)),
            Type::Map(key, value) => format!("Map<{},{}>", self.layout(key), self.layout(value)),
            Type::Set(item) => format!("Set<{}>", self.layout(item)),
            Type::Named(named) if named.kind == SymbolKind::Enum && !self.is_scalar(&ty) => {
                let variants: Vec<String> = (self.variants(named).into_iter())
                    .map(|variant| {
                        let fields: Vec<String> = (variant.fields.iter())
                            .map(|(name, ty)| format!("{name}:{}", self.layout(ty)))
                            .collect();

                        format!("{}({})", variant.name, fields.join(","))
                    })
                    .collect();

                format!("{}{{{}}}", named.name, variants.join("|"))
            }
            Type::Named(named) if !self.is_scalar(&ty) => {
                let fields: Vec<String> = (self.struct_fields(named).into_iter())
                    .map(|(name, ty, _)| match self.own_size(named, &name) {
                        Some(Type::SizedBytes(capacity)) => format!("{name}:Bytes<{capacity}>"),
                        Some(Type::SizedList(..)) => format!("{name}:{}", self.layout(&ty)),
                        Some(kept) => format!("{name}:String<{}>", self.bound(&kept)),
                        None if self.flag_bit(named, &name).is_some() => format!("{name}:Flag"),
                        None => format!("{name}:{}", self.layout(&ty)),
                    })
                    .collect();

                format!("{}{{{}}}", named.name, fields.join(","))
            }
            // A saved error is its code, which counts every error in the
            // program, so the layout names them all, in order, with their fields.
            Type::Errors(_) => {
                let errors: Vec<String> = (self.errors().into_iter())
                    .map(|(error, fields)| {
                        let fields: Vec<String> = (fields.iter())
                            .map(|(name, ty)| match self.kept_error(ty) {
                                Some((_, held)) => {
                                    let held: Vec<String> = (held.iter())
                                        .map(|error| format!("{}.{}", error.context, error.name))
                                        .collect();

                                    format!("{name}:Errors{{{}}}", held.join("|"))
                                }
                                None => format!("{name}:{}", self.layout(ty)),
                            })
                            .collect();

                        format!("{}.{}({})", error.context, error.name, fields.join(","))
                    })
                    .collect();

                format!("Errors{{{}}}", errors.join("|"))
            }
            other => other.to_string(),
        }
    }
}

/// A 16-bit FNV-1a hash, small enough to check on an 8-bit machine.
pub fn layout_hash(layout: &str) -> u16 {
    let mut hash: u32 = 0x811c_9dc5;

    for byte in layout.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }

    ((hash >> 16) ^ (hash & 0xffff)) as u16
}
