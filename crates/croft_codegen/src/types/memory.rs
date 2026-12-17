//! How many bytes each C type takes, for `croft size`. Worked out from the
//! target's `pointer_size`, `alignment` and `struct_alignment`, which come
//! from its C compiler unless `croft.toml` sets them. A C compiler may still
//! lay things out its own way, so treat it as a guide.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::Type;

use super::width::int_width;
use crate::Generator;

/// How a C type sits in memory: the bytes it takes, padding included, and
/// the multiple of bytes it has to start at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub size: i64,
    pub align: i64,
}

impl Layout {
    /// `count` of `item` in a row, as a C array holds them. A size too big
    /// to count stops at the largest number, so it's reported as too big
    /// instead of wrapping round.
    pub fn array(item: Layout, count: i64) -> Layout {
        Layout {
            size: item.size.saturating_mul(count),
            align: item.align,
        }
    }
}

/// `value`, a size and so never negative, rounded up to a multiple of `align`.
pub fn round_up(value: i64, align: i64) -> i64 {
    value.saturating_add(align - 1) / align * align
}

impl<'a> Generator<'a> {
    /// The bytes a value of `ty` takes in memory.
    pub fn memory_size(&self, ty: &Type) -> i64 {
        self.memory_layout(ty).size
    }

    /// A number or pointer of `size` bytes: it starts at a multiple of its
    /// size, or of the target's `alignment` if that is less.
    pub fn scalar(&self, size: i64) -> Layout {
        Layout {
            size,
            align: size.min(self.sizes.alignment).max(1),
        }
    }

    /// A C struct of `fields` in order: each starts at a multiple of its
    /// own alignment, and the whole rounds up to the largest of those, or
    /// the target's `struct_alignment` if that is more. A struct with no
    /// fields gets the one-byte placeholder `struct_definition` writes.
    pub fn record(&self, fields: impl IntoIterator<Item = Layout>) -> Layout {
        let mut size = 0;
        let mut align = self.sizes.struct_alignment;
        let mut empty = true;

        for field in fields {
            size = round_up(size, field.align).saturating_add(field.size);
            align = align.max(field.align);
            empty = false;
        }

        if empty {
            size = 1;
        }

        Layout {
            size: round_up(size, align),
            align,
        }
    }

    /// A C union of `members`: as large as the largest, rounded up as a
    /// struct is.
    pub(crate) fn union(&self, members: impl IntoIterator<Item = Layout>) -> Layout {
        let mut size = 0;
        let mut align = self.sizes.struct_alignment;

        for member in members {
            size = size.max(member.size);
            align = align.max(member.align);
        }

        Layout {
            size: round_up(size.max(1), align),
            align,
        }
    }

    /// A length and `count` of `item` after it, as strings, bytes and
    /// lists keep what they hold.
    fn counted(&self, item: Layout, count: i64) -> Layout {
        self.record([self.length_layout(), Layout::array(item, count)])
    }

    /// A `croft_length`: 2 bytes, or 4 on a target with 32-bit lengths.
    fn length_layout(&self) -> Layout {
        self.scalar(self.length_bytes())
    }

    /// A view of a string or `Bytes`: a pointer and a length.
    fn view_layout(&self) -> Layout {
        self.record([self.scalar(self.sizes.pointer_size), self.length_layout()])
    }

    /// The slots of a large map's or set's hash index, or nothing for a
    /// small one.
    fn index_layout(&self, ty: &Type) -> Option<Layout> {
        let index = self.sizes.index(ty)?;
        let entry = match index.entry {
            "croft_u8" => 1,
            "croft_u16" => 2,
            _ => self.length_bytes(),
        };

        Some(Layout::array(self.scalar(entry), index.slots))
    }

    /// How `croft_event` sits in memory, as `event_definition` writes it:
    /// its kind, its aggregate's kind and key, whether it's kept, and room
    /// for the largest event.
    fn event_layout(&self) -> Layout {
        let events = (self.model.all(SymbolKind::Event).into_iter())
            .map(|event| self.memory_layout(&Type::Named(event)))
            .chain([self.scalar(1)]);

        self.record([
            self.scalar(2),
            self.scalar(2),
            self.scalar(4),
            self.scalar(1),
            self.union(events),
        ])
    }

    /// The layout of a C type the generated code uses by name, such as
    /// `croft_u16` or `croft_text_40`, without the program's own types.
    pub fn c_layout(&self, c_type: &str) -> Option<Layout> {
        let layout = match c_type {
            "croft_u8" | "croft_i8" | "croft_bool" | "croft_unit" => self.scalar(1),
            "croft_u16" | "croft_i16" => self.scalar(2),
            // Narrow only where `int` has 16 bits, which is where it's as
            // wide as a pointer (see croft.h).
            "croft_ranged_u8" | "croft_ranged_i8" if self.sizes.pointer_size <= 2 => self.scalar(1),
            "croft_ranged_u16" | "croft_ranged_i16" if self.sizes.pointer_size <= 2 => {
                self.scalar(2)
            }
            "croft_ranged_u8" | "croft_ranged_i8" | "croft_ranged_u16" | "croft_ranged_i16" => {
                self.scalar(4)
            }
            "croft_length" => self.length_layout(),
            "char" | "unsigned char" => self.scalar(1),
            // C's `int` is as wide as a pointer on 8-bit and 16-bit machines,
            // and 32 bits on larger ones.
            "int" | "unsigned int" => self.scalar(self.sizes.pointer_size.min(4)),
            "croft_int" | "croft_i32" | "long" | "unsigned long" => self.scalar(4),
            "double" => self.scalar(8),
            "croft_string_view" | "croft_bytes_view" => self.view_layout(),
            _ => {
                let capacity = (c_type.strip_prefix("croft_text_"))
                    .or_else(|| c_type.strip_prefix("croft_bytes_"))?
                    .parse::<i64>()
                    .ok()?;

                self.counted(self.scalar(1), capacity)
            }
        };

        Some(layout)
    }

    /// How a value of `ty` sits in memory, worked out once for each type.
    pub fn memory_layout(&self, ty: &Type) -> Layout {
        if let Some(layout) = self.layouts.borrow().get(ty) {
            return *layout;
        }

        let layout = self.measure_layout(ty);
        self.layouts.borrow_mut().insert(ty.clone(), layout);

        layout
    }

    /// How a value of `ty` sits in memory, worked out from its parts.
    fn measure_layout(&self, ty: &Type) -> Layout {
        let ty = self.canonical(ty);

        match &ty {
            Type::Int | Type::Decimal(_) => self.scalar(4),
            Type::Float => self.scalar(8),
            Type::Bool | Type::Unit => self.scalar(1),
            Type::String => self.counted(self.scalar(1), self.sizes.string_capacity),
            Type::Text(length) => self.counted(self.scalar(1), i64::from(*length)),
            Type::Borrowed(_) => self.view_layout(),
            Type::Bytes => self.counted(self.scalar(1), self.sizes.bytes_capacity),
            Type::SizedBytes(length) => self.counted(self.scalar(1), i64::from(*length)),
            Type::List(item) | Type::SizedList(item, _) => {
                self.counted(self.memory_layout(item), self.capacity(&ty))
            }
            Type::Map(key, value) => {
                let map = Type::map((**key).clone(), (**value).clone());
                let capacity = self.sizes.map_capacity(&map);

                self.record(
                    [
                        self.length_layout(),
                        Layout::array(self.memory_layout(key), capacity),
                        Layout::array(self.memory_layout(value), capacity),
                    ]
                    .into_iter()
                    .chain(self.index_layout(&map)),
                )
            }
            Type::Set(item) => {
                let capacity = self.sizes.set_capacity(&ty);

                self.record(
                    [
                        self.length_layout(),
                        Layout::array(self.memory_layout(item), capacity),
                    ]
                    .into_iter()
                    .chain(self.index_layout(&ty)),
                )
            }
            Type::Option(item) => self.record([self.scalar(1), self.memory_layout(item)]),
            Type::Result(value, error) => self.record([
                self.scalar(1),
                self.memory_layout(value),
                self.memory_layout(error),
            ]),
            Type::Errors(_) => {
                let all: Vec<Resolved> = (self.errors().into_iter())
                    .map(|(error, _)| error)
                    .collect();

                self.errors_layout(&all)
            }
            Type::Named(named) => match named.kind {
                SymbolKind::Identity => {
                    let scope = &self.program.contexts[&named.context];
                    let identity = scope.identities.iter().find(|i| i.name.name == named.name);
                    let constraints = identity.map_or(&[][..], |i| &i.constraints[..]);

                    self.c_layout(int_width(
                        self.program,
                        &self.model,
                        &named.context,
                        constraints,
                    ))
                    .unwrap_or_else(|| self.scalar(4))
                }
                SymbolKind::Enum if self.is_plain_enum(named) => self.scalar(1),
                SymbolKind::Enum => {
                    let cases: Vec<Layout> = (self.variants(named).into_iter())
                        .filter(|v| !v.fields.is_empty())
                        .map(|v| self.record(v.fields.iter().map(|(_, ty)| self.memory_layout(ty))))
                        .chain([self.scalar(1)])
                        .collect();

                    self.record([self.scalar(1), self.union(cases)])
                }
                _ => {
                    let fields = (self.struct_fields(named).into_iter())
                        .filter(|(name, _, _)| self.flag_bit(named, name).is_none())
                        .map(|(_, ty, c)| {
                            self.c_layout(&c).unwrap_or_else(|| self.memory_layout(&ty))
                        });

                    let flags = self.flag_bytes(named) as i64;
                    let flags = (flags > 0).then(|| Layout::array(self.scalar(1), flags));

                    self.record(fields.chain(flags))
                }
            },
            Type::Signature(signature) if self.is_closing(signature) => {
                self.closing_layout(signature)
            }
            Type::Signature(_) => self.scalar(self.sizes.pointer_size),
            Type::Next(_) => self.record([
                self.scalar(self.sizes.pointer_size),
                self.length_layout(),
                self.length_layout(),
                self.scalar(self.sizes.pointer_size),
                self.scalar(self.sizes.pointer_size),
            ]),
            Type::Port(_) | Type::Repository(_) | Type::Channel(_) | Type::Unknown => {
                self.scalar(1)
            }
        }
    }

    /// The bytes a value of `owner`, a value, entity, aggregate, event or
    /// enum, would take with its field `field`, of variant `variant` for an
    /// enum, laid out as `layout`: what a size hint on the field leaves.
    pub(crate) fn resized(
        &self,
        owner: &Resolved,
        variant: Option<&str>,
        field: &str,
        layout: Layout,
    ) -> i64 {
        let swap = |name: &str, kept: Layout| match name == field {
            true => layout,
            false => kept,
        };

        if let Some(variant) = variant {
            let cases: Vec<Layout> = (self.variants(owner).into_iter())
                .filter(|v| !v.fields.is_empty())
                .map(|v| {
                    self.record(v.fields.iter().map(|(name, ty)| match v.name == variant {
                        true => swap(name, self.memory_layout(ty)),
                        false => self.memory_layout(ty),
                    }))
                })
                .chain([self.scalar(1)])
                .collect();

            return self.record([self.scalar(1), self.union(cases)]).size;
        }

        let fields = (self.struct_fields(owner).into_iter())
            .filter(|(name, _, _)| self.flag_bit(owner, name).is_none())
            .map(|(name, ty, c)| {
                let kept = self.c_layout(&c).unwrap_or_else(|| self.memory_layout(&ty));
                swap(&name, kept)
            });

        let flags = self.flag_bytes(owner) as i64;
        let flags = (flags > 0).then(|| Layout::array(self.scalar(1), flags));

        self.record(fields.chain(flags)).size
    }

    /// The layout of an error that can be any of `members`: its code and a
    /// union with room for the fields of each, as `error_struct` writes it.
    /// A field that holds another error takes only the room its own errors
    /// need.
    fn errors_layout(&self, members: &[Resolved]) -> Layout {
        let cases: Vec<Layout> = (self.errors().into_iter())
            .filter(|(error, fields)| members.contains(error) && !fields.is_empty())
            .map(|(_, fields)| {
                self.record(fields.iter().map(|(_, ty)| match self.kept_error(ty) {
                    Some((_, held)) => self.errors_layout(&held),
                    None => self.memory_layout(ty),
                }))
            })
            .chain([self.scalar(1)])
            .collect();

        self.record([self.scalar(2), self.union(cases)])
    }

    /// The layout of a C type by its name, for any type this program uses.
    pub fn c_type_layout(&self, c_type: &str) -> Option<Layout> {
        if let Some(layout) = self.c_layout(c_type) {
            return Some(layout);
        }

        if c_type == "croft_event" {
            return Some(self.event_layout());
        }

        let used = self.used_types.borrow().0.clone();

        used.iter()
            .find(|ty| self.c_type(ty) == c_type)
            .map(|ty| self.memory_layout(ty))
    }
}
