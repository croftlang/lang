//! Sizes taken from constraints and the target: how long strings and lists can be, and how many
//! bytes a whole number needs.

use std::collections::HashMap;

use croft_analysis::standard::type_name;
use croft_analysis::{Model, Program, TargetConfig, Type};
use croft_syntax::ast::{ConstraintUse, Expr, ExprKind, TypeExpr};

use super::bounds::unbounded;
use super::constant::evaluate;
use crate::generator::Defaults;

/// How many characters the shared string type holds: `croft.h`'s own
/// `CROFT_STRING_CAPACITY`, which the runtime and the standard modules' C
/// fill. A string sized any other way is kept in a size of its own.
pub const SHARED_TEXT: i64 = 32;

/// How many values the shared `Bytes` type holds: `croft.h`'s own
/// `CROFT_BYTES_CAPACITY`, as `SHARED_TEXT` is for strings.
pub const SHARED_BYTES: i64 = 64;

/// Maps and sets with room for more than this many entries find a key
/// through a hash index. Smaller ones go through their keys in order, which
/// is quicker at that size and takes no more memory or code on an 8-bit
/// machine.
pub const INDEXED_ABOVE: i64 = 32;

/// The most slots a hash index has where lengths have 16 bits: a slot's
/// place is a `croft_length`, so it can't count past 65535.
const MOST_SLOTS_IN_16_BITS: u64 = 65536;

/// The hash index of a map or set with room for more than `INDEXED_ABOVE`
/// entries: `slots` places, each holding an entry's place + 1, or 0 when
/// it's empty. It's kept beside the entries, which stay in the order they
/// were added, and it's never saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Index {
    /// How many slots: a power of two, at least twice the room for entries,
    /// so the index is at most half full and a key looked for is soon found
    /// or an empty slot is reached. Where lengths have 16 bits, there are
    /// never more than 65536.
    pub slots: i64,
    /// How far `CROFT_SLOT` shifts a 32-bit hash down to give a slot.
    pub shift: u32,
    /// The C type of each slot, the smallest every place + 1 fits:
    /// `croft_u8`, `croft_u16`, or past 65535 entries a `croft_length`,
    /// which has 32 bits on any target with room for that many.
    pub entry: &'static str,
}

impl Index {
    /// The index for a map or set with room for `capacity` entries, or
    /// `None` when it's small enough to go through its keys in order.
    /// `long_lengths` says whether the target keeps lengths in 32 bits.
    pub fn for_capacity(capacity: i64, long_lengths: bool) -> Option<Index> {
        if capacity <= INDEXED_ABOVE {
            return None;
        }

        let most = match long_lengths {
            true => u64::MAX,
            false => MOST_SLOTS_IN_16_BITS,
        };

        let slots = (capacity as u64 * 2).next_power_of_two().min(most);

        let entry = match capacity {
            0..=255 => "croft_u8",
            256..=65535 => "croft_u16",
            _ => "croft_length",
        };

        Some(Index {
            slots: slots as i64,
            shift: 32 - slots.trailing_zeros(),
            entry,
        })
    }
}

/// The capacities of strings, bytes, lists, sets and maps for one program.
pub struct Sizes {
    /// How many characters the shared string type holds: `SHARED_TEXT`,
    /// unless size hints moved it to see which sizes come from it. A string
    /// with any other size is kept in a size of its own.
    pub string_capacity: i64,
    /// The most characters a string can need, from the program's `Length`s:
    /// the longest `Length` on one, or `string_capacity` if that is more.
    /// Literals and joins can be longer (`Generator::longest_text`).
    pub string_largest: i64,
    /// How many values the shared `Bytes` type holds: `SHARED_BYTES`, as
    /// `string_capacity` is for strings.
    pub bytes_capacity: i64,
    /// The most values a `Bytes` can need, from the program's `Length`s:
    /// the longest `Length` on one, or `bytes_capacity` if that is more.
    /// Literals and joins can be longer (`Generator::longest_bytes`).
    pub bytes_largest: i64,
    /// The bytes a pointer takes on the target, for `croft size`.
    pub pointer_size: i64,
    /// The most bytes a value is aligned to on the target, for `croft size`.
    pub alignment: i64,
    /// The least bytes a struct is aligned to on the target, for `croft size`.
    pub struct_alignment: i64,
    /// How many items a list, set or map holds when no `Length` in the
    /// program is on one of its type: the most a literal of its type, or a
    /// list of its items a port gives back, holds. Lists by their item
    /// type, maps and sets by their own. A value built up past that, by
    /// `fold` or `set`, is an error asking for a `Length` (`built_up`).
    from_values: HashMap<Type, i64>,
    /// The most a string, `Bytes`, list, map or set holds on the target:
    /// its `max_length`. No size worked out here is more.
    pub max_length: i64,
    /// The longest list of each item type any constraint allows.
    list_capacity: HashMap<Type, i64>,
    /// The most entries each type of map can hold.
    map_capacity: HashMap<Type, i64>,
    /// The most items each type of set can hold.
    set_capacity: HashMap<Type, i64>,
}

impl Sizes {
    /// Reads every `Length` and list literal in the program to work out its
    /// sizes. A list with no `Length` of its own is sized from what the
    /// program's values hold, never from a setting.
    pub fn measure(
        program: &Program,
        model: &Model,
        target: &TargetConfig,
        defaults: &Defaults,
    ) -> Sizes {
        let mut sizes = Sizes {
            string_capacity: 0,
            string_largest: 0,
            bytes_capacity: 0,
            bytes_largest: 0,
            pointer_size: i64::from(target.pointer_size),
            alignment: i64::from(target.alignment),
            struct_alignment: i64::from(target.struct_alignment),
            from_values: HashMap::new(),
            max_length: i64::from(target.max_length),
            list_capacity: HashMap::new(),
            map_capacity: HashMap::new(),
            set_capacity: HashMap::new(),
        };

        for (name, context) in &program.contexts {
            // A module of adapters the target doesn't list isn't part of
            // the program it builds, so it sizes nothing there.
            if !builds_module(program, &target.name.name, name) {
                continue;
            }

            let mut fields: Vec<(&TypeExpr, &[ConstraintUse])> = Vec::new();

            let records = (context.values.iter())
                .map(|v| &v.fields)
                .chain(context.errors.iter().map(|e| &e.fields))
                .chain((context.enums.iter()).flat_map(|e| e.variants.iter().map(|v| &v.fields)));

            for list in records {
                fields.extend(list.iter().map(|f| (&f.ty, f.constraints.as_slice())));
            }

            // A `Length` on a parameter or on the result counts as much as
            // one on a field does, an adapter's included. An adapter's
            // result is its port's, though, so it counts as a port's does,
            // below.
            let adapters = (context.adapters.iter()).flat_map(|a| a.operations.iter());
            let mut results: Vec<(&TypeExpr, &[ConstraintUse])> = Vec::new();

            for function in context.functions.iter().chain(adapters) {
                for parameter in function.parameters.iter().flatten() {
                    if let Some(ty) = parameter.types.first() {
                        fields.push((ty, &parameter.constraints));
                    }
                }

                let Some(ty) = &function.return_type else {
                    continue;
                };

                match function.adapted_port().is_some() {
                    true => results.push((ty, &function.return_constraints)),
                    false => fields.push((ty, &function.return_constraints)),
                }
            }

            // A port's results count too, but not its parameters: those
            // only say how much its callers may pass, and the parameters of
            // the adapter that fills it say what it keeps. A list it gives
            // back is kept in the room its own `Length` gives
            // (`Generator::operation_result`), so it doesn't grow every
            // other list of its items, as `std.console`'s `arguments` would.
            // It still counts for lists with no `Length` on their type.

            for operation in context.ports.iter().flat_map(|p| p.operations.iter()) {
                if let Some(ty) = &operation.return_type {
                    results.push((ty, &operation.return_constraints));
                }
            }

            for (ty, constraints) in results {
                sizes.add(program, model, name, ty, constraints, false);
            }

            // So does one on a constant.
            for constant in &context.consts {
                fields.push((&constant.ty, &constant.constraints));
            }

            // And one on a channel's messages, `Channel<String & Length(0,
            // 80)>`, as each is kept in that size.
            for channel in &context.channels {
                fields.push((&channel.item, &channel.item.constraints));
            }

            for (ty, constraints) in fields {
                sizes.add(program, model, name, ty, constraints, true);
            }
        }

        // A `Length` on a `let` counts as much as one on a field does.
        for (_, ty, longest) in &program.facts.let_lengths {
            sizes.grow(ty, *longest);
        }

        // A port operation whose result's `Length` names a parameter, such
        // as `Files.read`, gives back as many as its calls ask for.
        for asked in program.facts.result_lengths.values() {
            sizes.bytes_largest = sizes.bytes_largest.max(*asked);
        }

        // A list, map or set with no `Length` on any of its type holds the
        // most a literal of its type does.
        for (ty, items) in Literals::measure(program, &target.name.name) {
            let most = sizes.from_values.entry(ty).or_insert(0);
            *most = (*most).max(items);
        }

        sizes.string_capacity = (defaults.string).map(i64::from).unwrap_or(SHARED_TEXT);
        sizes.bytes_capacity = (defaults.bytes).map(i64::from).unwrap_or(SHARED_BYTES);

        sizes.string_largest = sizes.string_largest.max(sizes.string_capacity);
        sizes.bytes_largest = sizes.bytes_largest.max(sizes.bytes_capacity);

        // No length is more than the target's `max_length`. `croft check`
        // reports a longer `Length`, so this only keeps a size worked out
        // some other way from wrapping.
        let most = sizes.max_length;

        sizes.bytes_largest = sizes.bytes_largest.min(most);
        sizes.string_largest = sizes.string_largest.min(most);
        sizes.bytes_capacity = sizes.bytes_capacity.min(most);
        sizes.string_capacity = sizes.string_capacity.min(most);
        let collections = (sizes.list_capacity.values_mut())
            .chain(sizes.map_capacity.values_mut())
            .chain(sizes.set_capacity.values_mut())
            .chain(sizes.from_values.values_mut());

        for capacity in collections {
            *capacity = (*capacity).min(most);
        }

        sizes
    }

    /// Grows the capacity for one field, parameter or result by its `Length`.
    /// Without `lists`, a `Length` on a list, at any depth, grows nothing,
    /// since that list is kept in a size of its own.
    fn add(
        &mut self,
        program: &Program,
        model: &Model,
        context: &str,
        ty: &TypeExpr,
        constraints: &[ConstraintUse],
        lists: bool,
    ) {
        // A type argument's own `Length`, as in `List<String & Length(0,
        // 8)>`, counts as much as one on a field does, and so does an `each
        // Length` on a list's items. Each argument is visited once, with
        // both, so nested lists take as many steps as they have levels.
        let is_list = type_name(&ty.path) == "List" && ty.arguments.len() == 1;

        for argument in &ty.arguments {
            let mut own: Vec<ConstraintUse> = argument.constraints.clone();

            if is_list {
                own.extend(
                    constraints
                        .iter()
                        .filter(|c| c.each)
                        .map(|c| ConstraintUse {
                            each: false,
                            ..c.clone()
                        }),
                );
            }

            self.add(program, model, context, argument, &own, lists);
        }

        let Some(longest) = constraints
            .iter()
            .filter(|r| !r.each && r.name.text() == "Length")
            .find_map(|constraint| {
                let high = constraint.arguments.last()?;
                evaluate(program, model, context, high)
            })
        else {
            return;
        };

        let lowered = match (type_name(&ty.path).as_str(), ty.arguments.as_slice()) {
            ("String", _) => Type::String,
            ("Bytes", _) => Type::Bytes,
            ("List", [item]) if !lists => {
                let item = unbounded(&model.lower_type(context, None, item));
                let most = self.from_values.entry(item).or_insert(0);
                *most = (*most).max(longest);
                return;
            }
            ("List", [item]) => Type::list(model.lower_type(context, None, item)),
            ("Map", [key, value]) => Type::map(
                model.lower_type(context, None, key),
                model.lower_type(context, None, value),
            ),
            ("Set", [item]) => Type::set(model.lower_type(context, None, item)),
            _ => return,
        };

        self.grow(&lowered, longest);
    }

    /// Grows the capacity for strings, bytes, lists, sets or maps of `ty` so it
    /// holds `longest`, as a `Length` asks.
    fn grow(&mut self, ty: &Type, longest: i64) {
        match ty {
            Type::String => self.string_largest = self.string_largest.max(longest),
            Type::Bytes => self.bytes_largest = self.bytes_largest.max(longest),
            Type::List(item) => {
                let capacity = self.list_capacity.entry((**item).clone()).or_insert(0);
                *capacity = (*capacity).max(longest);
            }
            Type::Map(key, value) => {
                let capacity = self.map_capacity.entry(ty.clone()).or_insert(0);
                *capacity = (*capacity).max(longest);

                // `keys` and `values` give lists, which need room for every entry.
                for item in [key, value] {
                    let list = self.list_capacity.entry((**item).clone()).or_insert(0);

                    *list = (*list).max(longest);
                }
            }
            Type::Set(item) => {
                let capacity = self.set_capacity.entry(ty.clone()).or_insert(0);
                *capacity = (*capacity).max(longest);

                // `items` gives a list, which needs room for every item.
                let list = self.list_capacity.entry((**item).clone()).or_insert(0);

                *list = (*list).max(longest);
            }
            _ => {}
        }
    }

    /// The most entries a map of this type can hold.
    pub fn map_capacity(&self, map: &Type) -> i64 {
        let map = unbounded(map);
        (self.map_capacity.get(&map).copied()).unwrap_or_else(|| self.most_given(&map))
    }

    /// The most items a set of this type can hold.
    pub fn set_capacity(&self, set: &Type) -> i64 {
        let set = unbounded(set);
        (self.set_capacity.get(&set).copied()).unwrap_or_else(|| self.most_given(&set))
    }

    /// The most items a list, map or set no `Length` sizes holds: the most
    /// any of its values does, and at least one. `key` is a list's item
    /// type, or a map's or set's own type.
    fn most_given(&self, key: &Type) -> i64 {
        (self.from_values.get(key).copied()).unwrap_or(1).max(1)
    }

    /// Whether the target keeps lengths in 32 bits, as its `max_length` is
    /// more than 16 bits count.
    pub fn long_lengths(&self) -> bool {
        self.max_length > i64::from(croft_analysis::MAX_LENGTH_IN_16_BITS)
    }

    /// The hash index a map or set of this type keeps, or `None` for a small
    /// one, or any other type.
    pub fn index(&self, ty: &Type) -> Option<Index> {
        match ty {
            Type::Map(..) => Index::for_capacity(self.map_capacity(ty), self.long_lengths()),
            Type::Set(_) => Index::for_capacity(self.set_capacity(ty), self.long_lengths()),
            _ => None,
        }
    }

    /// Whether some `Length` sizes every list of this item type with none
    /// of its own, rather than the default.
    pub fn has_list_length(&self, item: &Type) -> bool {
        self.list_capacity.contains_key(&unbounded(item))
    }

    /// Whether some `Length` sizes every map or set of this type with none
    /// of its own, rather than the default.
    pub fn has_length(&self, ty: &Type) -> bool {
        let ty = unbounded(ty);
        self.map_capacity.contains_key(&ty) || self.set_capacity.contains_key(&ty)
    }

    /// The most items a list of this item type can hold.
    pub fn list_capacity(&self, item: &Type) -> i64 {
        let item = unbounded(item);
        (self.list_capacity.get(&item).copied()).unwrap_or_else(|| self.most_given(&item))
    }
}

/// Whether the program `target` builds has the module `context` in it:
/// any module but one of adapters the target takes no adapter from.
pub(crate) fn builds_module(program: &Program, target: &str, context: &str) -> bool {
    let Some(declared) = program.contexts.get(context) else {
        return false;
    };

    let bound = program.facts.bindings.get(target);

    declared.adapters.is_empty()
        || bound.is_some_and(|bound| bound.iter().any(|(_, adapter)| adapter.context == context))
}

/// The longest list, map and set literal of each type a program writes:
/// lists by their item type, maps and sets by their own.
struct Literals<'p> {
    /// The program, whose facts give each literal's type.
    program: &'p Program,
    /// The most items a literal of each type has.
    items: HashMap<Type, i64>,
}

impl<'p> Literals<'p> {
    /// Reads every constant's value and every function's body, but for
    /// those of a module of adapters `target` doesn't list.
    fn measure(program: &'p Program, target: &str) -> HashMap<Type, i64> {
        let mut literals = Literals {
            program,
            items: HashMap::new(),
        };

        for (name, context) in &program.contexts {
            if !builds_module(program, target, name) {
                continue;
            }

            for constant in &context.consts {
                literals.read(&constant.value);
            }

            for function in &context.functions {
                if let Some(body) = &function.body {
                    literals.read(body);
                }
            }

            let operations = (context.adapters.iter()).flat_map(|a| a.operations.iter());

            for body in operations.filter_map(|operation| operation.body.as_ref()) {
                literals.read(body);
            }
        }

        literals.items
    }

    /// Reads `expr` and everything inside it.
    fn read(&mut self, expr: &Expr) {
        let mut waiting = vec![expr];

        while let Some(expr) = waiting.pop() {
            waiting.extend(expr.children());

            let items = match &expr.kind {
                ExprKind::List(items) => items.len() as i64,
                ExprKind::Map(entries) => entries.len() as i64,
                _ => continue,
            };

            let key = match self.program.facts.types.get(&expr.id).map(unbounded) {
                Some(Type::List(item)) => *item,
                Some(ty @ (Type::Map(..) | Type::Set(_))) => ty,
                _ => continue,
            };

            let most = self.items.entry(key).or_insert(0);
            *most = (*most).max(items);
        }
    }
}

/// Tests for the hash index of large maps and sets.
#[cfg(test)]
mod tests {
    use super::Index;

    /// The slots, shift and slot type for `capacity` entries.
    fn index(capacity: i64, long_lengths: bool) -> Option<(i64, u32, &'static str)> {
        Index::for_capacity(capacity, long_lengths)
            .map(|index| (index.slots, index.shift, index.entry))
    }

    /// A small map or set has no index, and a larger one has twice as many
    /// slots as entries, rounded up to a power of two, each the smallest
    /// type that counts them.
    #[test]
    fn an_index_has_twice_the_slots_of_its_entries() {
        assert_eq!(index(32, false), None);
        assert_eq!(index(33, false), Some((128, 25, "croft_u8")));
        assert_eq!(index(255, false), Some((512, 23, "croft_u8")));
        assert_eq!(index(256, false), Some((512, 23, "croft_u16")));
        assert_eq!(index(1000, true), Some((2048, 21, "croft_u16")));
    }

    /// Where lengths have 16 bits, a slot's place can't pass 65535, so an
    /// index stops at 65536 slots. Where they have 32, it keeps growing, so
    /// it's never more than half full, and past 65535 entries each slot is
    /// a 32-bit `croft_length`.
    #[test]
    fn only_32_bit_lengths_take_an_index_past_65536_slots() {
        assert_eq!(index(40000, false), Some((65536, 16, "croft_u16")));
        assert_eq!(index(65535, false), Some((65536, 16, "croft_u16")));
        assert_eq!(index(40000, true), Some((131072, 15, "croft_u16")));
        assert_eq!(index(65535, true), Some((131072, 15, "croft_u16")));
        assert_eq!(index(65536, true), Some((131072, 15, "croft_length")));
        assert_eq!(index(70000, true), Some((262144, 14, "croft_length")));
        assert_eq!(index(262144, true), Some((524288, 13, "croft_length")));
    }
}
