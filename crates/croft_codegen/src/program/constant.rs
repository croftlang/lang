//! Constants: a `#define` when the value is a number known now, a global
//! with a C initialiser when C can fill in its whole value before the
//! program starts, otherwise a global set once by `croft_init` when the
//! program starts, each after the constants it reads. `croft_init` then
//! gives adapters' fields their starting values, which may read any constant.

use std::collections::HashSet;

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{ConstDecl, Expr, ExprKind};

use super::lookup::holds_shared_text_inside;
use crate::function::range::c_number;
use crate::function::{Returns, Writer};
use crate::names::{c_character, c_member_name, c_name, c_string, LONGEST_C_STRING};
use crate::types::bounds::unbounded;
use crate::types::constant::evaluate;
use crate::types::fields::is_text_or_bytes;
use crate::Generator;

/// How many bytes of a string's or `Bytes`' initialiser go on each line.
const BYTES_PER_LINE: usize = 16;

/// How many constants deep an initialiser follows one constant naming
/// another, as a guard: `croft check` reports constants that go round in a
/// circle.
const MOST_NAMED: u32 = 32;

/// The start of the name of the function that sets a module's `let mut` in
/// a module of adapters the target doesn't list, `croft_start_<name>`.
/// `croft_init` calls it only when a kept function names the `let mut`.
pub const START: &str = "croft_start_";

impl<'a> Generator<'a> {
    /// The `#define`s for the header, the globals, and `croft_init`, which
    /// sets each global after the constants it reads.
    pub fn constants(&self) -> (String, String, String) {
        let (mut defines, mut globals) = (String::new(), String::new());
        let (mut set, mut unlisted_set) = (Vec::new(), Vec::new());

        for found in self.model.all(SymbolKind::Const) {
            let context = &self.program.contexts[&found.context];

            let Some(constant) = context.consts.iter().find(|c| c.name.name == found.name) else {
                continue;
            };

            // A module of adapters the target doesn't list isn't started by
            // the program it builds, but its other functions can still be
            // kept, such as an `@extern` one reading its `let mut`. So that
            // `let mut` is a `static` the unused C is trimmed of, unless a
            // kept function names it, and it's set by a function of its own,
            // which `croft_init` calls only when it's kept.
            let unlisted = constant.mutable && !self.module_is_used(&found.context);

            // Nothing the program keeps can name a `let mut` of a module of
            // adapters the target doesn't list unless C outside may call
            // one of its functions, so it isn't written at all.
            if unlisted && !self.has_extern_function(&found.context) {
                continue;
            }

            if self.settling.get() {
                self.see_constant_value(&found, constant);
            }

            let ty = self.constant_type(&found);
            let name = c_name(&found);

            // A module's `let mut` is a global its functions change.
            if self.is_scalar(&ty) && !constant.mutable {
                if let Some(value) = (self.model.constant_setting(&found.context, &found.name))
                    .or_else(|| self.known_constant(&found.context, &constant.value, &ty))
                {
                    defines.push_str(&format!(
                        "#define {name} ({})\n",
                        defined_number(value, &ty)
                    ));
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
                let storage = if unlisted { "static " } else { "" };
                let c_type = self.c_type(&ty);

                globals.push_str(&format!("{storage}{c_type} {name} = {initialiser};\n"));
                continue;
            }

            if unlisted {
                globals.push_str(&format!("static {} {name};\n", self.c_type(&ty)));
                unlisted_set.push((found, constant, ty));
                continue;
            }

            globals.push_str(&format!("{} {name};\n", self.c_type(&ty)));
            set.push((found, constant, ty));
        }

        for (found, constant, ty) in unlisted_set {
            let mut writer = Writer::new(self, "", Returns::Nothing);
            self.write_setting(&mut writer, &found, constant, &ty);

            let signature = format!("static void {START}{}(void)", c_name(&found));
            globals.push_str(&writer.finish(&signature));
        }

        // In the order checking worked out: a value reads only constants set before it.
        let order = &self.facts.constant_order;
        set.sort_by_key(|(found, _, _)| order.iter().position(|placed| placed == found));

        let mut writer = Writer::new(self, "", Returns::Nothing);

        for (found, constant, ty) in set {
            self.write_setting(&mut writer, &found, constant, &ty);
        }

        if !defines.is_empty() {
            defines.push('\n');
        }

        (defines, globals, writer.finish("void croft_init(void)"))
    }

    /// Writes into `writer` the setting of `found`, a constant or a module's
    /// `let mut` that C can't fill in before the program starts, with the
    /// checks of its constraints `croft check` couldn't make.
    fn write_setting(
        &self,
        writer: &mut Writer,
        found: &Resolved,
        constant: &ConstDecl,
        ty: &Type,
    ) {
        let name = c_name(found);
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
        let value = writer.growing_into(length, |writer| writer.value(&constant.value, ty));

        writer.line(format!("{name} = {value};"));

        // `croft check` has checked a value it could work out.
        if self.model.is_known(&found.context, &constant.value) {
            return;
        }

        let target = writer.typed(name, ty);

        for constraint in &constant.constraints {
            writer.check_constraint(&target, ty, constraint, &what);
        }
    }

    /// Whether `context` is part of the program the target builds: any
    /// module but one of adapters the target takes no adapter from.
    fn module_is_used(&self, context: &str) -> bool {
        let declared = &self.program.contexts[context];

        declared.adapters.is_empty()
            || (self.bindings.values()).any(|adapter| adapter.context == context)
    }

    /// Whether `context` declares a function C outside the program may
    /// call, `@extern`, which the program keeps whatever the target lists.
    fn has_extern_function(&self, context: &str) -> bool {
        let declared = &self.program.contexts[context];

        (declared.functions.iter()).any(|function| function.has("extern"))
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

        if !constant.mutable {
            if let Some(held) = self.inferred.borrow().constants.get(found) {
                return held.clone();
            }
        }

        self.parameter_type(&found.context, ty, &constant.constraints)
    }

    /// Whether `constant` is sized from its value: a `const` with no
    /// `Length` on it. A module's `let mut` is set again, so it keeps the
    /// size its type gives it.
    fn sizes_from_value(&self, constant: &ConstDecl) -> bool {
        !constant.mutable
            && !constant
                .constraints
                .iter()
                .any(|c| c.name.text() == "Length")
    }

    /// Notes what the value of `constant`, declared as `found`, holds, so
    /// it's kept with room for that when it has no `Length` of its own: a
    /// string joined from literals as long as they are together, and a list
    /// of strings with room for its longest. A `Length` on a list or map
    /// says how many items it holds, and the strings in it with no `Length`
    /// of their own have room for the longest its value holds (decision Q).
    fn see_constant_value(&self, found: &Resolved, constant: &ConstDecl) {
        if constant.mutable {
            return;
        }

        let declared = self.model.lower_type(&found.context, None, &constant.ty);

        if !self.sizes_from_value(constant) {
            let sized =
                self.parameter_type(&found.context, declared.clone(), &constant.constraints);

            if !holds_shared_text_inside(&sized) {
                return;
            }

            let mut writer = Writer::new(self, &found.context, Returns::Nothing);
            let (_, held) = writer.eval(&constant.value, Some(&declared));

            if unbounded(&held) == unbounded(&declared) {
                let within = self.within_declared(&sized, &self.owned_type(&held));

                if within != sized {
                    self.see_constant(found, within);
                }
            }

            return;
        }

        if !holds_sized_parts(&declared) {
            return;
        }

        let mut writer = Writer::new(self, &found.context, Returns::Nothing);
        let (_, held) = writer.eval(&constant.value, Some(&declared));

        // It never has less room than its type gives a value with no
        // `Length`, so a short one is kept as it was.
        if unbounded(&held) == unbounded(&declared) {
            let declared = self.parameter_type(&found.context, declared, &[]);
            self.see_constant(found, self.wider(&declared, &self.owned_type(&held)));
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

/// The function setting each module's `let mut` that `source` starts with
/// `START`, whose `let mut` a kept function names: one that isn't among the
/// names `left_out`.
pub fn kept_starts(source: &str, left_out: &HashSet<String>) -> Vec<String> {
    let mut starts = Vec::new();

    for line in source.lines() {
        let Some(rest) = line.strip_prefix("static void ") else {
            continue;
        };

        let Some(start) = rest.strip_suffix("(void)") else {
            continue;
        };

        let Some(name) = start.strip_prefix(START) else {
            continue;
        };

        if !left_out.contains(name) {
            starts.push(start.to_string());
        }
    }

    starts
}

/// `source` with `croft_init` calling each of `starts` at its end.
pub fn with_starts(source: &str, starts: &[String]) -> String {
    let Some(init) = source.find("void croft_init(void)\n{") else {
        return source.to_string();
    };

    let Some(end) = source[init..].find("\n}\n").map(|end| init + end + 1) else {
        return source.to_string();
    };

    let calls: String = (starts.iter())
        .map(|start| format!("    {start}();\n"))
        .collect();

    format!("{}{calls}{}", &source[..end], &source[end..])
}

/// `croft_init` when it has nothing to set.
const EMPTY_INIT: &str = "void croft_init(void)\n{\n}\n\n";

/// The call to `croft_init` in the C `main`.
pub const INIT_CALL: &str = "    croft_init();\n";

/// `source` without `croft_init` and its call in `main` when it has
/// nothing to set, and whether it was left out. Its body is only known
/// once the starts of kept `let mut`s are added and checks are inlined.
pub fn without_empty_init(source: String) -> (String, bool) {
    match source.contains(EMPTY_INIT) {
        true => (
            source
                .replacen(EMPTY_INIT, "", 1)
                .replacen(INIT_CALL, "", 1),
            true,
        ),
        false => (source, false),
    }
}

/// Whether a value of `ty` holds a string, `Bytes` or list, alone or
/// inside a list, option, map, set or result, whose size its value gives.
fn holds_sized_parts(ty: &Type) -> bool {
    match ty {
        Type::String | Type::Bytes | Type::List(_) | Type::Map(..) | Type::Set(_) => true,
        Type::Option(item) => holds_sized_parts(item),
        Type::Result(value, error) => holds_sized_parts(value) || holds_sized_parts(error),
        _ => false,
    }
}

/// A constant's known value as the number its `#define` gives. A whole
/// number that fits a C `int` is written as one, as a literal in the code
/// is, so on an 8-bit machine `x * STEP` with a narrow `x` is worked out
/// in an `int` rather than a 32-bit `long`. Codegen widens arithmetic whose
/// result may not fit an `int` from the constant's value, the same as
/// for a literal. A `Decimal` is its smallest units, which are always
/// worked out as a `croft_int`, so it stays a `long`.
fn defined_number(value: i64, ty: &Type) -> String {
    match ty {
        Type::Int => c_number(value),
        _ => format!("{value}L"),
    }
}

#[cfg(test)]
mod tests {
    use croft_analysis::{check, Manifest};
    use croft_syntax::{parse, SourceId};

    /// The `program.c` the `desktop` target builds from a root module and
    /// a module of adapters, `recording`, which only the `test` target
    /// takes an adapter from, with `written` in the adapters' module.
    fn desktop_c(written: &str) -> String {
        let root = "import { print } from std.console\n\
                    fn main() {\n  print(\"hi\")\n}\n";

        let recording = format!(
            "module recording\n\
             let mut printed: Int = 0\n\
             @adapter(std.console.print)\n\
             fn print(text: String) {{\n  printed = printed + 1\n}}\n\
             {written}"
        );

        let files = vec![
            parse(root, SourceId(0)).expect("valid syntax"),
            parse(&recording, SourceId(1)).expect("valid syntax"),
        ];

        let toml = "[package]\nname = \"probe\"\nversion = \"0.1.0\"\n\n\
                    [target.desktop]\n\n\
                    [target.test.adapters]\nstd.console.print = \"recording.print\"\n";

        let manifest = Manifest::parse(toml, SourceId(9)).expect("a valid croft.toml");
        let program = check(files, Some(manifest)).unwrap_or_else(|e| panic!("{e:#?}"));

        let files = crate::generate(&program, "desktop").expect("C");

        (files.into_iter())
            .find(|file| file.name == "program.c")
            .expect("program.c")
            .contents
    }

    /// A module's `let mut` is kept when a kept function reads it, even in
    /// a module of adapters the target doesn't list.
    #[test]
    fn keeps_a_let_mut_an_extern_function_reads() {
        let c = desktop_c("@extern\n@io\nfn count(): Int {\n  printed\n}\n");

        assert!(c.contains("static croft_"), "{c}");
        assert!(c.contains("recording_printed ="), "{c}");
        assert!(
            c.contains("return recording_printed;") || c.contains("= recording_printed;"),
            "{c}"
        );
    }

    /// A `let mut` C can't fill in before the program starts is set by its
    /// own function, which `croft_init` calls only when it's kept.
    #[test]
    fn starts_a_kept_let_mut_that_croft_init_sets() {
        let kept = desktop_c(
            "let mut seen: List<Int> & Length(0, 4) = [1, 2]\n\
             @extern\n@io\nfn first(): Int {\n  seen.length()\n}\n",
        );

        assert!(
            kept.contains("static void croft_start_recording_seen(void)"),
            "{kept}"
        );
        assert!(
            kept.contains("    croft_start_recording_seen();\n}"),
            "{kept}"
        );

        let unused = desktop_c("let mut seen: List<Int> & Length(0, 4) = [1, 2]\n");

        assert!(!unused.contains("recording_seen"), "{unused}");
    }

    /// Nothing kept reads it, so it's left out.
    #[test]
    fn leaves_out_a_let_mut_nothing_kept_reads() {
        let c = desktop_c("");

        assert!(!c.contains("recording_printed"), "{c}");
    }
}
