//! `croft size`: how much memory a program's types and functions take on
//! one target, worked out from the C it generates, and where to shrink it.
//! The report is data; the command line lays it out.

use std::collections::{BTreeMap, BTreeSet};

use croft_analysis::symbols::SymbolKind;
use croft_analysis::{Program, Type};

use crate::types::memory::{round_up, Layout};
use crate::Generator;

/// How many of the largest function frames the report lists.
const FRAMES_SHOWN: usize = 10;

/// What `croft size` reports for one target, in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeReport {
    pub target: String,
    /// The bytes a pointer takes, from the target's `pointer_size`.
    pub pointer_size: i64,
    /// The most bytes a value is aligned to, from the target's `alignment`.
    pub alignment: i64,
    /// The least bytes a struct is aligned to, from `struct_alignment`.
    pub struct_alignment: i64,
    /// Each aggregate, entity and value, largest first.
    pub types: Vec<TypeSize>,
    /// The functions whose own variables take the most stack, largest first.
    pub frames: Vec<FrameSize>,
    /// How many characters strings hold.
    pub strings: Capacities,
    /// How many values a `Bytes` holds, if the program uses any.
    pub bytes: Option<Capacities>,
    /// How many items lists of each item type hold, by list type.
    pub lists: Vec<(String, Capacities)>,
    /// Whole-number fields with no `Range`, each kept in four bytes, as
    /// `Type.field`.
    pub unranged_numbers: Vec<String>,
}

/// The bytes one aggregate, entity or value takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeSize {
    /// The type with its context, such as `Shop.Shelf`.
    pub name: String,
    pub in_memory: i64,
    /// The bytes a repository's aggregate takes when saved, for one that
    /// has a repository.
    pub stored: Option<i64>,
}

/// The bytes the variables at the top of one generated C function take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameSize {
    pub function: String,
    pub bytes: i64,
}

/// How much one kind of string, `Bytes` or list holds: the target's default
/// for one with no `Length`, and each size a `Length` asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capacities {
    /// What one with no `Length` holds.
    pub default: i64,
    /// The bytes one with no `Length` takes.
    pub default_bytes: i64,
    /// What those with a `Length` of their own hold, smallest first.
    pub sized: Vec<i64>,
}

/// The report for one target.
pub fn size_report(program: &Program, target: &str) -> Result<SizeReport, String> {
    let generator = Generator::new(program, target)?;
    let files = generator.generate()?;

    let c = files
        .iter()
        .find(|file| file.name == "program.c")
        .map_or("", |file| file.contents.as_str());

    Ok(SizeReport {
        target: target.to_string(),
        pointer_size: generator.sizes.pointer_size,
        alignment: generator.sizes.alignment,
        struct_alignment: generator.sizes.struct_alignment,
        types: generator.type_sizes(),
        frames: generator.frame_sizes(c),
        strings: generator.string_capacities(),
        bytes: generator.bytes_capacities(),
        lists: generator.list_capacities(),
        unranged_numbers: generator.unranged_numbers(),
    })
}

impl<'a> Generator<'a> {
    /// Each aggregate, entity and value, in memory and, for a repository's
    /// aggregate, saved.
    fn type_sizes(&self) -> Vec<TypeSize> {
        let mut types = Vec::new();

        for kind in [SymbolKind::Aggregate, SymbolKind::Entity, SymbolKind::Value] {
            for named in self.model.all(kind) {
                if named.context.starts_with("Std.") {
                    continue;
                }

                let ty = Type::Named(named.clone());
                let stored = (kind == SymbolKind::Aggregate
                    && self
                        .storages
                        .keys()
                        .any(|r| self.model.repository_aggregate(r).as_ref() == Some(&named)))
                .then(|| 4 + self.serialized_size(&ty));

                types.push(TypeSize {
                    name: format!("{}.{}", named.context, named.name),
                    in_memory: self.memory_size(&ty),
                    stored,
                });
            }
        }

        types.sort_by(|a, b| b.in_memory.cmp(&a.in_memory).then(a.name.cmp(&b.name)));

        types
    }

    /// The functions whose own variables take the most stack, leaving out
    /// those with none.
    fn frame_sizes(&self, c: &str) -> Vec<FrameSize> {
        let pointer = self.scalar(self.sizes.pointer_size);
        let mut frames = frames(c, pointer, |c_type| self.c_type_layout(c_type));
        frames.retain(|frame| frame.bytes > 0);
        frames.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.function.cmp(&b.function)));
        frames.truncate(FRAMES_SHOWN);

        frames
    }

    /// How many characters strings hold: one with nothing to bound it, and
    /// those kept in sizes of their own.
    fn string_capacities(&self) -> Capacities {
        Capacities {
            default: self.sizes.string_capacity,
            default_bytes: self.memory_size(&Type::String),
            sized: self.texts.borrow().iter().copied().collect(),
        }
    }

    /// How many values each `Bytes` holds, as for strings, or nothing for a
    /// program that uses no `Bytes`.
    fn bytes_capacities(&self) -> Option<Capacities> {
        let sized: Vec<i64> = self.byte_sizes.borrow().iter().copied().collect();
        let full = self.used_types.borrow().0.contains(&Type::Bytes);

        if sized.is_empty() && !full {
            return None;
        }

        Some(Capacities {
            default: self.sizes.bytes_capacity,
            default_bytes: self.memory_size(&Type::Bytes),
            sized,
        })
    }

    /// How many items the lists of each item type hold: one with nothing
    /// to bound it, and those kept in sizes of their own.
    fn list_capacities(&self) -> Vec<(String, Capacities)> {
        let mut lists: BTreeMap<String, (Type, BTreeSet<i64>)> = BTreeMap::new();

        for ty in self.used_types.borrow().0.iter() {
            let (item, sized) = match ty {
                Type::List(item) => (item, None),
                Type::SizedList(item, length) => (item, Some(i64::from(*length))),
                _ => continue,
            };

            let entry = (lists.entry(format!("List<{item}>")))
                .or_insert_with(|| (Type::list((**item).clone()), BTreeSet::new()));

            entry.1.extend(sized);
        }

        (lists.into_iter())
            .map(|(name, (list, sized))| {
                let Type::List(item) = &list else {
                    unreachable!("made as a list above");
                };

                let capacities = Capacities {
                    default: self.sizes.list_capacity(item),
                    default_bytes: self.memory_size(&list),
                    sized: sized.into_iter().collect(),
                };

                (name, capacities)
            })
            .collect()
    }

    /// Whole-number fields with no `Range`, each kept in four bytes.
    fn unranged_numbers(&self) -> Vec<String> {
        let mut fields = Vec::new();

        for kind in [SymbolKind::Aggregate, SymbolKind::Entity, SymbolKind::Value] {
            for named in self.model.all(kind) {
                if named.context.starts_with("Std.") {
                    continue;
                }

                for (field, ty, c) in self.struct_fields(&named) {
                    if ty == Type::Int && c == "croft_int" {
                        fields.push(format!("{}.{field}", named.name));
                    }
                }
            }
        }

        fields
    }
}

/// Each function in generated C with the bytes of the variables it
/// declares at its top, using `layout` for each C type: a variable such as
/// `*from` takes a `pointer`, and an array such as `croft_u16 order[500]`
/// as many items as it holds. Each variable starts at a multiple of its
/// alignment, as a compiler lays out a frame.
fn frames(c: &str, pointer: Layout, layout: impl Fn(&str) -> Option<Layout>) -> Vec<FrameSize> {
    let lines: Vec<&str> = c.lines().collect();
    let mut frames = Vec::new();

    for (index, line) in lines.iter().enumerate() {
        let is_start = (line.starts_with("void ") || line.starts_with("static "))
            && lines.get(index + 1) == Some(&"{");

        if !is_start {
            continue;
        }

        let Some(name) = line
            .split('(')
            .next()
            .and_then(|head| head.split_whitespace().last())
        else {
            continue;
        };

        let mut total = 0;

        for declaration in &lines[index + 2..] {
            let Some(declaration) = declaration
                .strip_prefix("    ")
                .and_then(|d| d.strip_suffix(';'))
            else {
                break;
            };

            let parts: Vec<&str> = declaration.split_whitespace().collect();

            let [c_type, variable] = parts.as_slice() else {
                break;
            };

            if variable.contains(['(', '=']) {
                break;
            }

            let item = layout(c_type).unwrap_or(Layout { size: 0, align: 1 });
            let variable = variable_layout(variable, item, pointer);

            total = round_up(total, variable.align) + variable.size;
        }

        frames.push(FrameSize {
            function: name.trim_start_matches('*').to_string(),
            bytes: total,
        });
    }

    frames
}

/// How a variable declared as `variable`, such as `t`, `*from` or
/// `order[500]`, sits in memory when one of its C type is laid out as
/// `item`.
fn variable_layout(variable: &str, item: Layout, pointer: Layout) -> Layout {
    if variable.starts_with('*') {
        return pointer;
    }

    let Some((_, length)) = variable.split_once('[') else {
        return item;
    };

    let count = length
        .strip_suffix(']')
        .and_then(|count| count.parse::<i64>().ok())
        .unwrap_or(1);

    Layout::array(item, count)
}

/// Tests for working out function frame sizes.
#[cfg(test)]
mod tests {
    use super::{frames, FrameSize, Layout};

    /// A two-byte pointer with no padding, as on the Z80 and 6502.
    const POINTER: Layout = Layout { size: 2, align: 1 };

    /// Lays out the C types the tests use as an 8-bit compiler does: each
    /// takes its own size, with no padding.
    fn packed(c_type: &str) -> Option<Layout> {
        let size = match c_type {
            "croft_int" => 4,
            "croft_u16" => 2,
            "croft_u8" => 1,
            _ => return None,
        };

        Some(Layout { size, align: 1 })
    }

    /// A frame for `function` taking `bytes`.
    fn frame(function: &str, bytes: i64) -> FrameSize {
        FrameSize {
            function: function.to_string(),
            bytes,
        }
    }

    /// Each function's frame is the sum of the variables declared at its top.
    #[test]
    fn adds_up_the_variables_at_the_top_of_each_function() {
        let c = "void Shop_open(croft_u8 p_day, croft_bool *out)\n{\n    croft_int t;\n    croft_u8 t_2;\n\n    t = 1;\n}\n\n\
                 static croft_bool croft_check(void)\n{\n    return 1;\n}\n";

        assert_eq!(
            frames(c, POINTER, packed),
            vec![frame("Shop_open", 5), frame("croft_check", 0)]
        );
    }

    /// An array counts each item it holds, and a pointer its own size
    /// whatever it points to, as a sort's index arrays and its places do.
    #[test]
    fn counts_each_item_of_an_array_and_a_pointer_as_a_pointer() {
        let c = "void Shop_sort(croft_list_int *out)\n{\n    croft_u16 index;\n    \
                 croft_u16 order[500];\n    croft_int keys[500];\n    croft_int *from;\n\n    index = 0;\n}\n";

        assert_eq!(
            frames(c, POINTER, packed),
            vec![frame("Shop_sort", 2 + 1000 + 2000 + 2)]
        );
    }

    /// On a machine that aligns values, each variable starts at a multiple
    /// of its alignment, as on the 68000, where a byte before a number
    /// leaves a byte of padding.
    #[test]
    fn pads_each_variable_to_its_alignment() {
        let c = "void Shop_open(void)\n{\n    croft_u8 day;\n    croft_int t;\n    croft_int *from;\n\n    t = 1;\n}\n";

        let aligned = |c_type: &str| {
            packed(c_type).map(|layout| Layout {
                align: layout.size.min(2),
                ..layout
            })
        };

        let pointer = Layout { size: 4, align: 2 };

        assert_eq!(
            frames(c, pointer, aligned),
            vec![frame("Shop_open", 1 + 1 + 4 + 4)]
        );
    }
}
