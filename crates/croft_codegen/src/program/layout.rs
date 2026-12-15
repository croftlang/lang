//! How big a saved value can be, and a description of its layout whose
//! hash marks every saved file, so a change of layout is noticed on loading.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::Type;

use crate::types::bounds::is_bytes;
use crate::types::fields::is_text_or_bytes;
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
        let ty = self.saved_type(ty);

        // How many items a list, set or map holds goes by its C type.
        let kept = self.canonical(&ty);

        if self.is_scalar(&ty) {
            return 4;
        }

        match &ty {
            Type::String => 2 + self.sizes.string_capacity,
            Type::Text(length) => 2 + i64::from(*length),
            Type::Bytes => 2 + self.sizes.bytes_capacity,
            Type::SizedBytes(length) => 2 + i64::from(*length),
            Type::List(item) | Type::SizedList(item, _) => {
                2 + self.capacity(&kept) * self.serialized_size(item)
            }
            Type::Set(item) => 2 + self.sizes.set_capacity(&kept) * self.serialized_size(item),
            Type::Option(item) => 4 + self.serialized_size(item),
            Type::Map(key, value) => {
                2 + self.sizes.map_capacity(&kept)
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
                        Some(kept) if !is_text_or_bytes(&kept) => self.serialized_size(&ty),
                        None => self.serialized_size(&ty),
                        Some(kept) => 2 + self.bound(&kept),
                    })
                    .sum();

                fields + self.flag_bytes(named) as i64
            }
            Type::Errors(members) => {
                let members = saved_errors(members);

                let largest = (self.errors().into_iter())
                    .filter(|(error, _)| members.contains(error))
                    .map(|(_, fields)| {
                        (fields.iter())
                            .map(|(_, ty)| self.serialized_size(ty))
                            .sum::<i64>()
                    })
                    .max()
                    .unwrap_or(0);

                4 + largest
            }
            _ => 0,
        }
    }

    /// Where a value of `ty`, called `path`, has room for more than a save
    /// counts: a string, `Bytes`, list, map or set in it with room past
    /// 65535, as a save writes each length in two bytes. Gives the path to
    /// it, its room, and what it holds, or `None` when everything fits.
    pub(crate) fn past_saved_room(
        &self,
        ty: &Type,
        path: &str,
    ) -> Option<(String, i64, &'static str)> {
        let ty = self.saved_type(ty);
        let kept = self.canonical(&ty);

        if self.is_scalar(&ty) {
            return None;
        }

        let most = i64::from(croft_analysis::MAX_LENGTH_IN_16_BITS);
        let too_much = |room: i64, holds| (room > most).then(|| (path.to_string(), room, holds));

        match &ty {
            Type::String => too_much(self.sizes.string_capacity, "characters"),
            Type::Text(length) => too_much(i64::from(*length), "characters"),
            Type::Bytes => too_much(self.sizes.bytes_capacity, "values"),
            Type::SizedBytes(length) => too_much(i64::from(*length), "values"),
            Type::List(item) | Type::SizedList(item, _) => {
                (too_much(self.capacity(&kept), "items"))
                    .or_else(|| self.past_saved_room(item, path))
            }
            Type::Set(item) => (too_much(self.sizes.set_capacity(&kept), "items"))
                .or_else(|| self.past_saved_room(item, path)),
            Type::Option(item) => self.past_saved_room(item, path),
            Type::Map(key, value) => (too_much(self.sizes.map_capacity(&kept), "entries"))
                .or_else(|| self.past_saved_room(key, path))
                .or_else(|| self.past_saved_room(value, path)),
            Type::Named(named) if named.kind == SymbolKind::Enum => {
                (self.variants(named).into_iter()).find_map(|variant| {
                    (variant.fields.iter()).find_map(|(field, ty)| {
                        self.past_saved_room(ty, &format!("{path}.{}.{field}", variant.name))
                    })
                })
            }
            Type::Named(named) => (self.struct_fields(named).into_iter())
                .filter(|(field, _, _)| self.flag_bit(named, field).is_none())
                .find_map(|(field, ty, _)| {
                    let path = format!("{path}.{field}");

                    match self.own_size(named, &field) {
                        Some(kept) if is_text_or_bytes(&kept) => {
                            let holds = match is_bytes(&kept) {
                                true => "values",
                                false => "characters",
                            };

                            (self.bound(&kept) > most).then(|| (path, self.bound(&kept), holds))
                        }
                        _ => self.past_saved_room(&ty, &path),
                    }
                }),
            Type::Errors(members) => {
                let members = saved_errors(members);

                (self.errors().into_iter())
                    .filter(|(error, _)| members.contains(error))
                    .find_map(|(error, fields)| {
                        (fields.iter()).find_map(|(field, ty)| {
                            self.past_saved_room(ty, &format!("{path}.{}.{field}", error.name))
                        })
                    })
            }
            _ => None,
        }
    }

    /// A description of how a type is laid out, which changes whenever its
    /// saved form would. Its hash goes at the start of every saved file.
    pub fn layout(&self, ty: &Type) -> String {
        let ty = self.saved_type(ty);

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
                        Some(kept) if !is_text_or_bytes(&kept) => {
                            format!("{name}:{}", self.layout(&ty))
                        }
                        Some(kept) => format!("{name}:String<{}>", self.bound(&kept)),
                        None if self.flag_bit(named, &name).is_some() => format!("{name}:Flag"),
                        None => format!("{name}:{}", self.layout(&ty)),
                    })
                    .collect();

                format!("{}{{{}}}", named.name, fields.join(","))
            }
            // A saved error is its place among the errors it can be, so the
            // layout names just those, in order, with their fields.
            Type::Errors(members) => {
                let members: Vec<String> = (saved_errors(members).iter())
                    .map(|error| {
                        let fields: Vec<String> = (self.errors().into_iter())
                            .filter(|(found, _)| found == error)
                            .flat_map(|(_, fields)| fields)
                            .map(|(name, ty)| format!("{name}:{}", self.layout(&ty)))
                            .collect();

                        format!("{}.{}({})", error.context, error.name, fields.join(","))
                    })
                    .collect();

                format!("Errors{{{}}}", members.join("|"))
            }
            other => other.to_string(),
        }
    }

    /// `ty` as it's saved: as `canonical` gives it, but with each error,
    /// which `canonical` makes any error at all, kept as the errors it can be,
    /// such as `Errors([Shop.Torn])`, since only those are saved. An
    /// `Errors` is taken as saved already.
    pub(crate) fn saved_type(&self, ty: &Type) -> Type {
        if let Type::Errors(_) = ty {
            return ty.clone();
        }

        if let Some((_, members)) = self.kept_error(ty) {
            return Type::Errors(members.into_iter().map(Type::Named).collect());
        }

        match ty {
            Type::List(item) => Type::list(self.saved_type(item)),
            Type::SizedList(item, length) => {
                self.list_type(self.saved_type(item), i64::from(*length))
            }
            Type::Map(key, value) => Type::map(self.saved_type(key), self.saved_type(value)),
            Type::Set(item) => Type::set(self.saved_type(item)),
            Type::Option(item) => Type::option(self.saved_type(item)),
            Type::Result(value, error) => {
                Type::result(self.saved_type(value), self.saved_type(error))
            }
            other => self.canonical(other),
        }
    }
}

/// The errors a saved `Errors` holds, in its order.
pub(crate) fn saved_errors(members: &[Type]) -> Vec<Resolved> {
    (members.iter())
        .filter_map(|member| match member {
            Type::Named(error) => Some(error.clone()),
            _ => None,
        })
        .collect()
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
