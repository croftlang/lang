//! Constants: a `#define` when the value is a number known now, a global
//! with a C initialiser when C can fill in its whole value before the
//! program starts, otherwise a global set once by `croft_init` when the
//! program starts, each after the constants it reads. `croft_init` then
//! gives adapters' fields their starting values, which may read any constant.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Expr, ExprKind};

use crate::function::range::c_number;
use crate::function::{Returns, Writer};
use crate::names::{c_character, c_field, c_member_name, c_name, c_string, LONGEST_C_STRING};
use crate::types::constant::evaluate;
use crate::types::fields::is_text_or_bytes;
use crate::Generator;

/// How many bytes of a string's or `Bytes`' initialiser go on each line.
const BYTES_PER_LINE: usize = 16;

/// How many constants deep an initialiser follows one constant naming
/// another, as a guard: `croft check` reports constants that go round in a
/// circle.
const MOST_NAMED: u32 = 32;

impl<'a> Generator<'a> {
    /// The `#define`s for the header, the globals, and `croft_init`, which
    /// sets each global after the constants it reads.
    pub fn constants(&self) -> (String, String, String) {
        let (mut defines, mut globals) = (String::new(), String::new());
        let mut set = Vec::new();

        for found in self.model.all(SymbolKind::Const) {
            let context = &self.program.contexts[&found.context];

            let Some(constant) = context.consts.iter().find(|c| c.name.name == found.name) else {
                continue;
            };

            // A module of adapters the target doesn't list isn't part of
            // the program it builds, so its `let mut` has no starting value.
            if constant.mutable && !self.module_is_used(&found.context) {
                continue;
            }

            let ty = self.constant_type(&found);
            let name = c_name(&found);

            // A module's `let mut` is a global its functions change.
            if self.is_scalar(&ty) && !constant.mutable {
                if let Some(value) = (self.model.constant_setting(&found.context, &found.name))
                    .or_else(|| self.known_constant(&found.context, &constant.value, &ty))
                {
                    defines.push_str(&format!("#define {name} ({value}L)\n"));
                    continue;
                }
            }

            // `croft check` checked the constant's own constraints when
            // it could work its value out, and otherwise `croft_init` does.
            let checked = constant.constraints.is_empty()
                || self.model.is_known(&found.context, &constant.value);

            let initialiser = checked
                .then(|| self.initialiser(&found.context, &constant.value, &ty, 0))
                .flatten();

            if let Some(initialiser) = initialiser {
                globals.push_str(&format!("{} {name} = {initialiser};\n", self.c_type(&ty)));
                continue;
            }

            globals.push_str(&format!("{} {name};\n", self.c_type(&ty)));
            set.push((found, constant, ty));
        }

        // In the order checking worked out: a value reads only constants set before it.
        let order = &self.facts.constant_order;
        set.sort_by_key(|(found, _, _)| order.iter().position(|placed| placed == found));

        let mut writer = Writer::new(self, "", Returns::Nothing);

        for (found, constant, ty) in set {
            let name = c_name(&found);
            writer.context = found.context.clone();

            // A module's `let mut` is named with its module, as
            // `big_shelf.size` is.
            let what = match constant.mutable {
                true => format!("{}.{}", found.context, found.name),
                false => found.name.clone(),
            };

            // A value longer than the constant's `Length` is reported as breaking it.
            let written = self.model.lower_type(&found.context, None, &constant.ty);
            let length = writer.place_length(&what, &constant.constraints, &written);
            let value = writer.growing_into(length, |writer| writer.value(&constant.value, &ty));

            writer.line(format!("{name} = {value};"));

            // `croft check` has checked a value it could work out.
            if self.model.is_known(&found.context, &constant.value) {
                continue;
            }

            let target = writer.typed(name, &ty);

            for constraint in &constant.constraints {
                writer.check_constraint(&target, &ty, constraint, &what);
            }
        }

        self.adapter_starting_values(&mut writer);

        if !defines.is_empty() {
            defines.push('\n');
        }

        (defines, globals, writer.finish("void croft_init(void)"))
    }

    /// Whether `context` is part of the program the target builds: any
    /// module but one of adapters the target doesn't list.
    fn module_is_used(&self, context: &str) -> bool {
        let declared = &self.program.contexts[context];

        declared.adapters.is_empty()
            || (self.bindings.values()).any(|adapter| adapter.context == context)
    }

    /// The value of a constant of type `ty` as the whole number its C holds,
    /// when it's known: a `Decimal` as its smallest units, so `const HALF:
    /// Decimal<2> = 5 / 2` is 250, as `croft check` works it out.
    fn known_constant(&self, context: &str, value: &Expr, ty: &Type) -> Option<i64> {
        match ty {
            Type::Decimal(places) => self.model.decimal_units(context, value, *places),
            _ => evaluate(self.program, &self.model, context, value),
        }
    }

    /// The C initialiser for `value`, of type `ty` and looked up from
    /// `context`, when C can fill it in before the program starts and
    /// nothing about it is left to check while the program runs: a whole
    /// number or `Decimal` that's known, `true` or `false`, a variant of a
    /// plain enum, or a value whose fields are all of those, such as
    /// `Paint { ink: Colour.Red, paper: Colour.Blue }` or `Tile(SPACE)`,
    /// or a string or `Bytes` whose every byte is known and fits its room.
    /// Gives `None` for anything else, which `croft_init` sets instead.
    fn initialiser(&self, context: &str, value: &Expr, ty: &Type, depth: u32) -> Option<String> {
        if depth > MOST_NAMED {
            return None;
        }

        // Another constant is filled in from its own value, since C89 can't
        // start one global from another.
        if let Some(Meaning::Const(other)) = self.facts.meaning(value.id) {
            let declared = self.program.contexts.get(&other.context)?;
            let constant = declared.consts.iter().find(|c| c.name.name == other.name)?;

            if !constant.constraints.is_empty()
                && !self.model.is_known(&other.context, &constant.value)
            {
                return None;
            }

            return self.initialiser(&other.context, &constant.value, ty, depth + 1);
        }

        match ty {
            Type::Int | Type::Decimal(_) => {
                Some(c_number(self.known_constant(context, value, ty)?))
            }
            Type::Bool => match value.kind {
                ExprKind::Bool(true) => Some("1".to_string()),
                ExprKind::Bool(false) => Some("0".to_string()),
                _ => None,
            },
            Type::Named(named) if named.kind == SymbolKind::Enum => {
                match self.facts.meaning(value.id) {
                    Some(Meaning::Variant(owner, variant, None))
                        if owner == named && self.is_plain_enum(named) =>
                    {
                        Some(c_member_name(named, variant))
                    }
                    _ => None,
                }
            }
            Type::Named(named) if named.kind == SymbolKind::Value => {
                self.value_initialiser(context, value, named, depth)
            }
            Type::String | Type::Text(_) => {
                let text = self.model.known_text(context, value)?;
                text_initialiser(text.as_bytes(), self.room(ty)?)
            }
            Type::Bytes | Type::SizedBytes(_) => {
                let bytes = self.model.known_bytes(context, value)?;
                bytes_initialiser(&bytes, self.room(ty)?)
            }
            _ => None,
        }
    }

    /// How many bytes a string or `Bytes` of type `ty` has room for.
    fn room(&self, ty: &Type) -> Option<usize> {
        let room = match ty {
            Type::String => self.sizes.string_capacity,
            Type::Bytes => self.sizes.bytes_capacity,
            Type::Text(length) | Type::SizedBytes(length) => i64::from(*length),
            _ => return None,
        };

        usize::try_from(room).ok()
    }

    /// The C initialiser for `value`, a value of the type `named` made with
    /// `Name { ... }` or, for a single-value type, `Name(...)`: its fields in
    /// the order its C struct keeps them, with its `Bool`s packed into
    /// `croft_flags` when it packs them. A value with checks of its own is
    /// filled in only when `croft check` has worked out the whole value,
    /// since it has then checked each one.
    fn value_initialiser(
        &self,
        context: &str,
        value: &Expr,
        named: &Resolved,
        depth: u32,
    ) -> Option<String> {
        if self.model.is_error(&Type::Named(named.clone())) {
            return None;
        }

        if self.has_field_checks(named) && !self.model.is_known(context, value) {
            return None;
        }

        let given: Vec<(String, &Expr)> = match &value.kind {
            ExprKind::Record(_, fields) => (fields.iter())
                .map(|field| Some((field.name.name.clone(), field.value.as_ref()?)))
                .collect::<Option<_>>()?,
            ExprKind::Call(_, arguments) if arguments.len() == 1 => {
                let Some(Meaning::Declared(made)) = self.facts.meaning(value.id) else {
                    return None;
                };

                if made != named
                    || self
                        .model
                        .single_value_inner(&Type::Named(made.clone()))
                        .is_none()
                {
                    return None;
                }

                vec![("value".to_string(), &arguments[0].value)]
            }
            // A single value written as the value it holds, `const BRICK:
            // Tile = 128`, holds that.
            _ if (self.model)
                .single_value_inner(&Type::Named(named.clone()))
                .is_some() =>
            {
                vec![("value".to_string(), value)]
            }
            _ => return None,
        };

        let declared = self.model.fields(named);
        let mut parts = Vec::new();
        let mut flags = vec![0u8; self.flag_bytes(named)];

        for (field, field_type, _) in self.struct_fields(named) {
            // A field left out is filled in from its starting value, which
            // is written where the type is declared.
            let (from, written) = match given.iter().find(|(name, _)| *name == field) {
                Some((_, written)) => (context, *written),
                None => {
                    let (_, _, decl) = declared.iter().find(|(name, _, _)| *name == field)?;
                    (named.context.as_str(), decl.value.as_ref()?)
                }
            };

            // A string or `Bytes` field has room for its own `Length`.
            let field_type = match self.own_size(named, &field) {
                Some(kept) if is_text_or_bytes(&kept) => kept,
                _ => field_type,
            };

            let part = self.initialiser(from, written, &field_type, depth + 1)?;

            // A number kept in a narrower C type than a `croft_int` must be
            // inside the `Range` that narrows it.
            if let Some(range) = self.field_range(named, &field) {
                let number = self.known_constant(from, written, &field_type)?;

                if number < range.low || number > range.high {
                    return None;
                }
            }

            if let Some((byte, mask)) = self.flag_bit(named, &field) {
                if part == "1" {
                    flags[byte] |= mask;
                }

                continue;
            }

            parts.push(part);
        }

        if !flags.is_empty() {
            let bytes: Vec<String> = flags.iter().map(|byte| byte.to_string()).collect();
            parts.push(format!("{{ {} }}", bytes.join(", ")));
        }

        // A value with no fields keeps a placeholder, as its C struct does.
        if parts.is_empty() {
            parts.push("0".to_string());
        }

        Some(format!("{{ {} }}", parts.join(", ")))
    }

    /// The type a constant is kept in: its written type, sized by its
    /// `Length` when it's a string, `Bytes` or list.
    pub fn constant_type(&self, found: &Resolved) -> Type {
        let context = &self.program.contexts[&found.context];

        let Some(constant) = context.consts.iter().find(|c| c.name.name == found.name) else {
            return Type::Unknown;
        };

        let ty = self.model.lower_type(&found.context, None, &constant.ty);
        self.parameter_type(&found.context, ty, &constant.constraints)
    }

    /// Sets the fields of each adapter the target binds to a port to their
    /// starting values, and checks each against its field's constraints.
    fn adapter_starting_values(&self, writer: &mut Writer) {
        let mut adapters: Vec<_> = self.bindings.values().collect();

        adapters.sort_by_key(|adapter| c_name(adapter));
        adapters.dedup();

        for adapter in adapters {
            let context = &self.program.contexts[&adapter.context];

            let Some(decl) = context
                .adapters
                .iter()
                .find(|a| a.name.name == adapter.name)
            else {
                continue;
            };

            writer.context = adapter.context.clone();

            for field in &decl.fields {
                let Some(value) = &field.value else { continue };
                let ty = self.model.lower_type(&adapter.context, None, &field.ty);
                let target = format!("{}_state.{}", c_name(adapter), c_field(&field.name.name));
                let what = format!("{}: {}", adapter.name, field.name.name);

                let length = writer.place_length(&what, &field.constraints, &ty);
                let value = writer.growing_into(length, |writer| writer.value(value, &ty));

                writer.line(format!("{target} = {value};"));

                for constraint in &field.constraints {
                    writer.check_constraint(&target, &ty, constraint, &what);
                }
            }
        }
    }
}

/// The C initialiser for a string holding `text`, in a struct with room for
/// `room` bytes: its length, then its text as a string literal. Text that
/// fills its room, or is longer than one literal can hold, is written as
/// character constants instead, since the literal would need a byte more
/// for the 0 that ends it. Gives `None` when the text doesn't fit.
fn text_initialiser(text: &[u8], room: usize) -> Option<String> {
    if text.len() > room {
        return None;
    }

    if text.is_empty() {
        return Some("{ 0, { 0 } }".to_string());
    }

    if text.len() < room && text.len() <= LONGEST_C_STRING {
        let literal = c_string(std::str::from_utf8(text).ok()?);
        return Some(format!("{{ {}, {literal} }}", text.len()));
    }

    let characters: Vec<String> = text.iter().map(|byte| c_character(*byte)).collect();
    Some(format!("{{ {}, {} }}", text.len(), in_lines(&characters)))
}

/// The C initialiser for `Bytes` holding `bytes`, in a struct with room for
/// `room` of them: its length, then its bytes. Gives `None` when they don't
/// fit.
fn bytes_initialiser(bytes: &[u8], room: usize) -> Option<String> {
    if bytes.len() > room {
        return None;
    }

    if bytes.is_empty() {
        return Some("{ 0, { 0 } }".to_string());
    }

    let numbers: Vec<String> = bytes.iter().map(|byte| byte.to_string()).collect();
    Some(format!("{{ {}, {} }}", bytes.len(), in_lines(&numbers)))
}

/// Items in braces, all on one line when there are few, or else
/// `BYTES_PER_LINE` to a line, so a long map stays readable.
fn in_lines(items: &[String]) -> String {
    if items.len() <= BYTES_PER_LINE {
        return format!("{{ {} }}", items.join(", "));
    }

    let lines: Vec<String> = (items.chunks(BYTES_PER_LINE))
        .map(|line| line.join(", "))
        .collect();

    format!("{{\n    {}\n}}", lines.join(",\n    "))
}
