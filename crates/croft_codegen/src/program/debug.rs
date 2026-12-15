//! `debug` and `debug_stop`: writing a value out as it would be written in
//! Croft. Numbers, strings and the like are written by the runtime; a value
//! made of parts gets a function of its own, written on demand, one for
//! each C type.

use croft_analysis::symbols::{name_parts, SymbolKind};
use croft_analysis::types::Resolved;
use croft_analysis::Type;

use crate::names::{c_field, c_member_name, c_name, error_code};
use crate::Generator;

impl<'a> Generator<'a> {
    /// The C statements that write `place`, a value of `ty`, for `debug`,
    /// with `debug` the `croft_debug *` it's written through. `place` is a
    /// value for a number and a place in memory for anything else.
    pub fn debug_write(&self, place: &str, ty: &Type, debug: &str) -> Vec<String> {
        let ty = match ty {
            Type::Errors(_) => self.canonical(ty),
            Type::Named(_) if self.model.is_error(ty) => self.canonical(ty),
            _ => ty.clone(),
        };

        let one = |line: String| vec![line];

        match &ty {
            Type::Int => one(format!("croft_debug_int((croft_int) {place}, {debug});")),
            Type::Float => one(format!("croft_debug_float((double) {place}, {debug});")),
            Type::Decimal(places) => one(format!(
                "croft_debug_decimal((croft_int) {place}, {places}, {debug});"
            )),
            Type::Bool => one(format!("croft_debug_bool({place}, {debug});")),
            Type::Unit => one(format!("croft_debug_text({debug}, \"Unit\");")),
            Type::String | Type::Text(_) => {
                one(format!("croft_debug_string(CROFT_VIEW({place}), {debug});"))
            }
            Type::Borrowed(_) => one(format!("croft_debug_string({place}, {debug});")),
            Type::Bytes | Type::SizedBytes(_) => one(format!(
                "croft_debug_bytes(CROFT_BYTES_VIEW({place}), {debug});"
            )),
            Type::Named(named) if named.kind == SymbolKind::Identity => vec![
                format!(
                    "croft_debug_text({debug}, {});",
                    self.c_text(&format!("{}(", named.name))
                ),
                format!("croft_debug_int((croft_int) {place}, {debug});"),
                format!("croft_debug_text({debug}, \")\");"),
            ],
            Type::List(_)
            | Type::SizedList(..)
            | Type::Map(..)
            | Type::Set(_)
            | Type::Option(_)
            | Type::Result(..)
            | Type::Errors(_)
            | Type::Named(_) => one(format!("{}(&{place}, {debug});", self.debug_for(&ty))),
            Type::Signature(signature) => one(format!(
                "croft_debug_text({debug}, {});",
                self.c_text(&format!("<{}>", signature.name))
            )),
            Type::Unknown
            | Type::Port(_)
            | Type::Repository(_)
            | Type::Channel(_)
            | Type::Next(_) => one(format!("croft_debug_text({debug}, \"?\");")),
        }
    }

    /// The name of the function that writes a value of `ty`, written later.
    /// Values of the same C type share one.
    fn debug_for(&self, ty: &Type) -> String {
        let name = debug_name(&self.c_type(ty));
        let mut debugged = self.debugged.borrow_mut();

        if debugged.1.insert(name.clone()) {
            debugged.0.push(ty.clone());
        }

        name
    }

    /// Every function that writes a value for `debug`, including those they
    /// need in turn.
    pub fn debug_functions(&self, prototypes: &mut Vec<String>) -> String {
        let mut out = String::new();
        let mut index = 0;

        loop {
            let next = self.debugged.borrow().0.get(index).cloned();
            let Some(ty) = next else { break };

            index += 1;

            let c_type = self.c_type(&ty);
            let name = debug_name(&c_type);
            let signature = format!("void {name}(const void *value, croft_debug *debug)");

            prototypes.push(format!("{signature};"));

            let body = self.debug_body(&ty, &name);

            out.push_str(&format!(
                "{signature}\n{{\n    const {c_type} *v = (const {c_type} *) value;\n{body}}}\n\n"
            ));
        }

        out
    }

    /// The body of the function `name`, which writes `*v`, a value of `ty`.
    fn debug_body(&self, ty: &Type, name: &str) -> String {
        match ty {
            Type::List(item) | Type::SizedList(item, _) | Type::Set(item) => {
                let item = self.debug_write("v->items[index]", item, "debug");

                parts(name, "", &format!("{}\n", indented(&item, 2)))
            }
            Type::Map(key, value) => {
                let key = self.debug_write("v->keys[index]", key, "debug");
                let value = self.debug_write("v->values[index]", value, "debug");

                let each = format!(
                    "{}\n        croft_debug_chars(debug, \": \", 2);\n{}\n",
                    indented(&key, 2),
                    indented(&value, 2)
                );

                let empty = "    if (v->length == 0) {\n        croft_debug_text(debug, \"[:]\");\n        return;\n    }\n";

                parts(name, empty, &each)
            }
            Type::Option(item) => {
                let item = self.debug_write("v->value", item, "debug");

                format!(
                    "    croft_u8 layout;\n\n    if (!v->some) {{\n        croft_debug_text(debug, \"None\");\n        return;\n    }}\n{}",
                    one_part(name, "\"Some(\"", &item)
                )
            }
            Type::Result(value, error) => {
                let value = self.debug_write("v->value", value, "debug");
                let error = self.debug_write("v->error", error, "debug");

                format!(
                    "    croft_u8 layout;\n\n    if (v->ok) {{\n{}    }} else {{\n{}    }}\n",
                    indent(&one_part(name, "\"Ok(\"", &value)),
                    indent(&one_part(name, "\"Err(\"", &error))
                )
            }
            Type::Errors(_) => self.debug_errors(name),
            Type::Named(named) if named.kind == SymbolKind::Enum => self.debug_enum(named, name),
            Type::Named(named) => self.debug_record(named, ty, name),
            _ => "    (void) v;\n    croft_debug_text(debug, \"?\");\n".to_string(),
        }
    }

    /// Writes an enum's variant, `Remedy.Pills(count: 2, note: "after food")`,
    /// or `Side.North` when it holds nothing.
    fn debug_enum(&self, named: &Resolved, name: &str) -> String {
        let tag = if self.is_plain_enum(named) {
            "*v"
        } else {
            "v->tag"
        };

        let mut out = String::from("    croft_u8 layout;\n\n");

        for variant in self.variants(named) {
            let written = format!("{}.{}", named.name, variant.name);
            let test = format!("{tag} == {}", c_member_name(named, &variant.name));

            if variant.fields.is_empty() {
                out.push_str(&format!(
                    "    if ({test}) {{\n        croft_debug_text(debug, {});\n        return;\n    }}\n",
                    self.c_text(&written)
                ));
                continue;
            }

            let fields: Vec<(String, String, Type)> = (variant.fields.iter())
                .map(|(field, ty)| {
                    let place = format!("v->as.{}.{}", c_field(&variant.name), c_field(field));
                    (field.clone(), place, ty.clone())
                })
                .collect();

            let open = self.c_text(&format!("{written}("));
            let body = self.named_parts(name, &open, "\")\"", false, &fields);

            out.push_str(&format!(
                "    if ({test}) {{\n{}        return;\n    }}\n",
                indent(&body)
            ));
        }

        out.push_str("    (void) layout;\n    croft_debug_text(debug, \"?\");\n");

        out
    }

    /// Writes a value, entity, aggregate or event, `Dose { mg: 250 }`, or
    /// a single value, `Score(5)`.
    fn debug_record(&self, named: &Resolved, ty: &Type, name: &str) -> String {
        let fields: Vec<(String, String, Type)> = (self.struct_fields(named).into_iter())
            .map(|(field, field_type, _)| {
                let place = match self.flag_bit(named, &field) {
                    Some((byte, mask)) => format!("((v->croft_flags[{byte}] & {mask}) != 0)"),
                    None => format!("v->{}", c_field(&field)),
                };

                (field, place, field_type)
            })
            .collect();

        if self.model.single_value_inner(ty).is_some() {
            if let Some((_, place, field_type)) = fields.first() {
                let write = self.debug_write(place, field_type, "debug");
                let open = self.c_text(&format!("{}(", named.name));

                return format!("    croft_u8 layout;\n\n{}", one_part(name, &open, &write));
            }
        }

        if fields.is_empty() {
            return format!(
                "    (void) v;\n    croft_debug_text(debug, {});\n",
                self.c_text(&format!("{} {{}}", named.name))
            );
        }

        let open = self.c_text(&format!("{} {{", named.name));
        let body = self.named_parts(name, &open, "\"}\"", true, &fields);

        format!("    croft_u8 layout;\n\n{body}")
    }

    /// Writes an error by its code: `Overdosed`, `Overdosed { mg: 9000 }`,
    /// or `GameError.Locked(door: 2)` for one an enum declares. Every error
    /// shares `croft_error`; one held in another error's field is kept in
    /// a narrower struct that starts as `croft_error` does, so it is read
    /// through it too.
    fn debug_errors(&self, name: &str) -> String {
        let mut out = String::from("    croft_u8 layout;\n\n");

        for (error, fields) in self.errors() {
            let test = format!("v->code == {}", error_code(&error));

            if fields.is_empty() {
                out.push_str(&format!(
                    "    if ({test}) {{\n        croft_debug_text(debug, {});\n        return;\n    }}\n",
                    self.c_text(&error.name)
                ));
                continue;
            }

            let held = format!("v->fields.{}", c_name(&error));

            let fields: Vec<(String, String, Type)> = (fields.into_iter())
                .map(|(field, field_type)| {
                    let place = match self.kept_error(&field_type) {
                        Some(_) => format!("(*(const croft_error *) &{held}.{})", c_field(&field)),
                        None => format!("{held}.{}", c_field(&field)),
                    };

                    (field, place, field_type)
                })
                .collect();

            let (open, close, record) = match self.declared_by_enum(&error) {
                true => (self.c_text(&format!("{}(", error.name)), "\")\"", false),
                false => (self.c_text(&format!("{} {{", error.name)), "\"}\"", true),
            };

            let body = self.named_parts(name, &open, close, record, &fields);

            out.push_str(&format!(
                "    if ({test}) {{\n{}        return;\n    }}\n",
                indent(&body)
            ));
        }

        out.push_str("    (void) layout;\n    croft_debug_text(debug, \"?\");\n");

        out
    }

    /// Whether `error` is the variant of an error enum, `GameError.Locked`,
    /// written with brackets, rather than an error of its own.
    fn declared_by_enum(&self, error: &Resolved) -> bool {
        let parts = name_parts(&error.name);

        parts.len() > 1
            && (self.model.lookup(&error.context, parts[0]))
                .is_some_and(|owner| owner.kind == SymbolKind::Enum)
    }

    /// Opens a value with `open`, writes each of its fields as `name: value`
    /// and closes it with `close`. The body declares `layout`.
    fn named_parts(
        &self,
        name: &str,
        open: &str,
        close: &str,
        record: bool,
        fields: &[(String, String, Type)],
    ) -> String {
        let record_flag = u8::from(record);

        let mut out = format!(
            "    layout = croft_debug_open(debug, {open}, {name}, value, {});\n",
            fields.len()
        );

        for (index, (field, place, ty)) in fields.iter().enumerate() {
            let write = self.debug_write(place, ty, "debug");

            out.push_str(&format!(
                "    croft_debug_part(debug, layout, {index}, {record_flag});\n    croft_debug_text(debug, {});\n{}\n",
                self.c_text(&format!("{field}: ")),
                indented(&write, 1)
            ));
        }

        out.push_str(&format!(
            "    croft_debug_close(debug, layout, {close}, {record_flag});\n"
        ));

        out
    }
}

/// The name of the function that writes a value of C type `c_type`.
fn debug_name(c_type: &str) -> String {
    format!(
        "croft_debug_value_{}",
        c_type.strip_prefix("croft_").unwrap_or(c_type)
    )
}

/// A body that writes a list, set or map: `[`, `each` for the part at
/// `index`, and `]`. `first` comes before anything is written.
fn parts(name: &str, first: &str, each: &str) -> String {
    format!(
        "    croft_length index;\n    croft_u8 layout;\n\n{first}    \
         layout = croft_debug_open(debug, \"[\", {name}, value, v->length);\n\n    \
         for (index = 0; index < v->length && CROFT_DEBUG_GOING(debug); index++) {{\n        \
         croft_debug_part(debug, layout, index, 0);\n{each}    }}\n    \
         croft_debug_close(debug, layout, \"]\", 0);\n"
    )
}

/// Statements that open a value with `open`, such as `Some(`, write its one
/// part with `write`, and close it with `)`. The body declares `layout`.
fn one_part(name: &str, open: &str, write: &[String]) -> String {
    format!(
        "    layout = croft_debug_open(debug, {open}, {name}, value, 1);\n    \
         croft_debug_part(debug, layout, 0, 0);\n{}\n    \
         croft_debug_close(debug, layout, \")\", 0);\n",
        indented(write, 1)
    )
}

/// `lines`, each indented by `depth` levels of four spaces.
fn indented(lines: &[String], depth: usize) -> String {
    let space = "    ".repeat(depth);

    (lines.iter())
        .map(|line| format!("{space}{line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every line of `text` indented by one more level.
fn indent(text: &str) -> String {
    text.lines().map(|line| format!("    {line}\n")).collect()
}
