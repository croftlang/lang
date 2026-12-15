//! Turning values into bytes and back, for repositories that keep their
//! aggregates through `Storage`. Every number is
//! four bytes, least significant first, whatever width it has in memory, so
//! a save means the same on every machine. Strings, bytes and lists start
//! with their length in two bytes; an option starts with whether it is set.
//! Reading checks what it reads: a number that doesn't fit its field, a tag
//! that names no variant, a flag that is neither 0 nor 1, a map key or set
//! item read twice or a broken constraint makes it fail, so the repository gives back
//! `StorageDamaged` rather than a value the program could never have made.
//! An error is its place among the errors it can be, counted from 0 in the
//! order its narrower type keeps them, then the fields of whichever error
//! it is; a place past the last is damage too. Only those errors are
//! saved, so another error elsewhere in the program leaves a save alone.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::Type;

use super::layout::saved_errors;
use crate::names::{c_field, c_member_name, c_name, error_code};
use crate::Generator;

/// A struct field a number is read into: the C type it is kept in, and
/// the `Range` it must be in, when it has one.
struct Field<'f> {
    c_type: &'f str,
    range: Option<(i64, i64)>,
}

/// Which way a serializer goes: `croft_write_X` turns a value into bytes,
/// and `croft_read_X` turns them back. Each is written only when something
/// calls it, since a strict build rejects a static function nobody calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Direction {
    /// From a value into bytes, for a save.
    Write,
    /// From bytes back into a value, for a find.
    Read,
}

/// A serializer asked for: the type it works on and which way it goes.
pub(crate) type Serializer = (Type, Direction);

impl<'a> Generator<'a> {
    /// The name part of `croft_write_X` and `croft_read_X` for a type,
    /// asking for the function that goes `direction` to be written.
    pub(crate) fn serializer_for(&self, ty: &Type, direction: Direction) -> String {
        let ty = self.saved_type(ty);
        let name = self.serializer_name(&ty);
        let mut serialized = self.serialized.borrow_mut();
        let wanted = (ty, direction);

        if serialized.1.insert(wanted.clone()) {
            serialized.0.push(wanted);
        }

        name
    }

    /// The name part of `croft_write_X` and `croft_read_X` for a saved
    /// type: its C type, then the errors it holds, as two lists of
    /// `croft_error` that hold different errors are saved differently.
    fn serializer_name(&self, ty: &Type) -> String {
        let name = self.c_type(ty).trim_start_matches("croft_").to_string();

        format!("{name}{}", held_names(ty))
    }

    /// Every serializer asked for, including those they call in turn. A
    /// read also tests what it read with `croft_kept_X`, when the type has
    /// constraints or invariants.
    pub fn serializer_functions(&self) -> String {
        let (mut prototypes, mut bodies) = (String::new(), String::new());
        let mut index = 0;

        loop {
            let next = self.serialized.borrow().0.get(index).cloned();

            let Some((ty, direction)) = next else {
                break;
            };

            index += 1;

            let name = self.serializer_name(&ty);
            let c = self.c_type(&ty);
            let (write_body, mut read_body) = self.serializer_bodies(&ty, direction);

            if direction == Direction::Write {
                let write = format!(
                    "static croft_bool croft_write_{name}(const {c} *value, croft_bytes_writer *out)"
                );

                prototypes.push_str(&format!("{write};\n"));
                bodies.push_str(&format!("{write}\n{{\n{write_body}    return 1;\n}}\n\n"));

                continue;
            }

            let read =
                format!("static croft_bool croft_read_{name}(croft_bytes_view in, croft_length *at, {c} *value)");
            prototypes.push_str(&format!("{read};\n"));

            if let Type::Named(named) = &ty {
                if let Some((prototype, check)) = self.load_check(named, &name) {
                    prototypes.push_str(&prototype);
                    bodies.push_str(&check);
                    read_body.push_str(&format!(
                        "    if (!croft_kept_{name}(value)) {{\n        return 0;\n    }}\n"
                    ));
                }
            }

            // A large map's or set's index isn't saved: it's filled again
            // from the entries read, so saves made before there was one
            // still load.
            if self.sizes.index(&ty).is_some() {
                read_body.push_str(&format!("    {}(value);\n", self.index_function(&ty)));
            }

            bodies.push_str(&format!(
                "{read}\n{{\n    croft_int number = 0;\n\n{read_body}    (void) number;\n    return 1;\n}}\n\n"
            ));
        }

        if prototypes.is_empty() {
            return String::new();
        }

        format!("{prototypes}\n{bodies}")
    }

    /// The bodies of the functions that write a value of `ty` and read it
    /// back, asking only for the serializers the one going `direction` calls.
    fn serializer_bodies(&self, ty: &Type, direction: Direction) -> (String, String) {
        match ty {
            Type::List(item) | Type::SizedList(item, _) => {
                let capacity = self.capacity(&self.canonical(ty));
                let (write, read) =
                    self.serialize_value("value->items[index]", item, None, "        ", direction);

                (
                    format!(
                        "    croft_length index;\n\n    if (!croft_bytes_put_length(out, value->length)) {{\n        return 0;\n    }}\n    \
                         for (index = 0; index < value->length; index++) {{\n{write}    }}\n"
                    ),
                    format!(
                        "    croft_length index;\n\n    if (!croft_bytes_take_length(in, at, &value->length) || value->length > {capacity}) {{\n        return 0;\n    }}\n    \
                         for (index = 0; index < value->length; index++) {{\n{read}    }}\n"
                    ),
                )
            }
            Type::Map(key, value) => {
                let capacity = self.sizes.map_capacity(&self.canonical(ty));
                let same = self.same_key("value->keys[index]", "value->keys[other]", key);
                let (key_write, key_read) =
                    self.serialize_value("value->keys[index]", key, None, "        ", direction);
                let (value_write, value_read) = self.serialize_value(
                    "value->values[index]",
                    value,
                    None,
                    "        ",
                    direction,
                );

                (
                    format!(
                        "    croft_length index;\n\n    if (!croft_bytes_put_length(out, value->length)) {{\n        return 0;\n    }}\n    \
                         for (index = 0; index < value->length; index++) {{\n{key_write}{value_write}    }}\n"
                    ),
                    format!(
                        "    croft_length index;\n    croft_length other;\n\n    if (!croft_bytes_take_length(in, at, &value->length) || value->length > {capacity}) {{\n        return 0;\n    }}\n    \
                         for (index = 0; index < value->length; index++) {{\n{key_read}{value_read}        \
                         for (other = 0; other < index; other++) {{\n            if ({same}) {{\n                return 0;\n            }}\n        }}\n    }}\n"
                    ),
                )
            }
            Type::Set(item) => {
                let capacity = self.sizes.set_capacity(&self.canonical(ty));
                let same = self.same_key("value->items[index]", "value->items[other]", item);
                let (write, read) =
                    self.serialize_value("value->items[index]", item, None, "        ", direction);

                (
                    format!(
                        "    croft_length index;\n\n    if (!croft_bytes_put_length(out, value->length)) {{\n        return 0;\n    }}\n    \
                         for (index = 0; index < value->length; index++) {{\n{write}    }}\n"
                    ),
                    format!(
                        "    croft_length index;\n    croft_length other;\n\n    if (!croft_bytes_take_length(in, at, &value->length) || value->length > {capacity}) {{\n        return 0;\n    }}\n    \
                         for (index = 0; index < value->length; index++) {{\n{read}        \
                         for (other = 0; other < index; other++) {{\n            if ({same}) {{\n                return 0;\n            }}\n        }}\n    }}\n"
                    ),
                )
            }
            Type::Option(item) => {
                let (write, read) =
                    self.serialize_value("value->value", item, None, "        ", direction);

                (
                    format!(
                        "    if (!croft_bytes_put_int(out, value->some)) {{\n        return 0;\n    }}\n    if (value->some) {{\n{write}    }}\n"
                    ),
                    format!(
                        "    if (!croft_bytes_take_int(in, at, &number) || (number != 0 && number != 1)) {{\n        return 0;\n    }}\n    value->some = number != 0;\n    \
                         if (value->some) {{\n{read}    }}\n"
                    ),
                )
            }
            Type::Named(named) if named.kind == SymbolKind::Enum => {
                let tag_test = self.tag_test("number", named);

                let (mut write, mut read) = (
                    "    if (!croft_bytes_put_int(out, value->tag)) {\n        return 0;\n    }\n".to_string(),
                    format!("    if (!croft_bytes_take_int(in, at, &number) || !({tag_test})) {{\n        return 0;\n    }}\n    value->tag = (croft_u8) number;\n"),
                );

                for variant in self.variants(named) {
                    let tag = c_member_name(named, &variant.name);
                    let (mut fields_write, mut fields_read) = (String::new(), String::new());

                    for (field, field_type) in &variant.fields {
                        let place =
                            format!("value->as.{}.{}", c_field(&variant.name), c_field(field));
                        let (w, r) =
                            self.serialize_value(&place, field_type, None, "        ", direction);
                        fields_write.push_str(&w);
                        fields_read.push_str(&r);
                    }

                    if !fields_write.is_empty() {
                        write.push_str(&format!(
                            "    if (value->tag == {tag}) {{\n{fields_write}    }}\n"
                        ));

                        read.push_str(&format!(
                            "    if (value->tag == {tag}) {{\n{fields_read}    }}\n"
                        ));
                    }
                }

                (write, read)
            }
            Type::Named(named) => {
                let (mut write, mut read) = (String::new(), String::new());

                let fields = self.struct_fields(named);

                let flags = (fields.iter())
                    .filter(|(field, _, _)| self.flag_bit(named, field).is_some())
                    .count();

                for byte in 0..self.flag_bytes(named) {
                    let place = format!("value->croft_flags[{byte}]");

                    write.push_str(&format!(
                        "    if (!croft_bytes_put_byte(out, {place})) {{\n        return 0;\n    }}\n"
                    ));

                    // Bits past the last flag are always clear.
                    let used = (flags - byte * 8).min(8);
                    let unused = 0xFFu32 & !((1u32 << used) - 1);
                    let clear = if unused == 0 {
                        String::new()
                    } else {
                        format!(" || ({place} & {unused}) != 0")
                    };

                    read.push_str(&format!(
                        "    if (!croft_bytes_take_byte(in, at, &{place}){clear}) {{\n        return 0;\n    }}\n"
                    ));
                }

                for (field, field_type, c_type) in fields {
                    if self.flag_bit(named, &field).is_some() {
                        continue;
                    }
                    let place = format!("value->{}", c_field(&field));

                    if self.text_capacity(named, &field).is_some() {
                        write.push_str(&format!(
                            "    if (!croft_bytes_put_string(out, CROFT_VIEW({place}))) {{\n        return 0;\n    }}\n"
                        ));

                        read.push_str(&format!(
                            "    if (!croft_bytes_take_string(in, at, CROFT_OUT({place}))) {{\n        return 0;\n    }}\n"
                        ));

                        continue;
                    }

                    let kept = Field {
                        c_type: &c_type,
                        range: (self.field_range(named, &field)).map(|span| (span.low, span.high)),
                    };

                    let (w, r) =
                        self.serialize_value(&place, &field_type, Some(kept), "    ", direction);
                    write.push_str(&w);
                    read.push_str(&r);
                }

                (write, read)
            }
            _ => (String::new(), String::new()),
        }
    }

    /// Statements that write the error at `place`, which is one of
    /// `members`, and read it back: its place among them, then the fields
    /// of whichever error it is. Reading turns the place back into the
    /// error's code, and fails on a place past the last.
    fn serialize_error(
        &self,
        place: &str,
        members: &[Resolved],
        indent: &str,
        direction: Direction,
    ) -> (String, String) {
        let fail = format!(" {{\n{indent}    return 0;\n{indent}}}\n");

        // `index` gives the place of the error held, and `codes` sets the
        // code of the error read back from its place.
        let mut index = String::new();
        let mut codes = String::new();

        for (at, error) in members.iter().enumerate() {
            let code = error_code(error);

            if at + 1 < members.len() {
                index.push_str(&format!("{place}.code == {code} ? {at} : "));
            }

            let start = if at == 0 { indent } else { " else " };

            codes.push_str(&format!(
                "{start}if (number == {at}) {{\n{indent}    {place}.code = {code};\n{indent}}}"
            ));
        }

        // An error that's none of the others is the last.
        index.push_str(&members.len().saturating_sub(1).to_string());

        let codes = if members.is_empty() {
            format!("{indent}return 0;\n")
        } else {
            format!("{codes} else{fail}")
        };

        let mut write =
            format!("{indent}if (!croft_bytes_put_int(out, (croft_int) ({index}))){fail}");

        let mut read = format!("{indent}if (!croft_bytes_take_int(in, at, &number)){fail}{codes}");

        let inner = format!("{indent}    ");

        for (error, fields) in self.errors() {
            if fields.is_empty() || !members.contains(&error) {
                continue;
            }

            let (mut fields_write, mut fields_read) = (String::new(), String::new());

            for (field, ty) in &fields {
                let field_place = format!("{place}.fields.{}.{}", c_name(&error), c_field(field));
                let c_type = self.c_type(ty);

                let kept = Field {
                    c_type: &c_type,
                    range: (self.field_range(&error, field)).map(|span| (span.low, span.high)),
                };

                let (w, r) = self.serialize_value(&field_place, ty, Some(kept), &inner, direction);

                fields_write.push_str(&w);
                fields_read.push_str(&r);
            }

            let test = format!("{indent}if ({place}.code == {}) {{\n", error_code(&error));
            write.push_str(&format!("{test}{fields_write}{indent}}}\n"));
            read.push_str(&format!("{test}{fields_read}{indent}}}\n"));
        }

        (write, read)
    }

    /// Statements that write the value at `place`, and read it back,
    /// asking only for the serializer going `direction`. A struct `field`
    /// says what C type a number read into it is kept in, and the `Range`
    /// it must be in.
    fn serialize_value(
        &self,
        place: &str,
        ty: &Type,
        field: Option<Field>,
        indent: &str,
        direction: Direction,
    ) -> (String, String) {
        let fail = format!(" {{\n{indent}    return 0;\n{indent}}}\n");

        if let Type::Errors(members) = self.saved_type(ty) {
            return self.serialize_error(place, &saved_errors(&members), indent, direction);
        }

        if self.is_scalar(ty) {
            let range = field.as_ref().and_then(|field| field.range);

            let test = self
                .number_test("number", ty, range)
                .map_or(String::new(), |test| format!(" || !({test})"));

            let c = field.map_or_else(|| self.c_type(ty), |field| field.c_type.to_string());

            let number = if c == "croft_int" {
                "number".to_string()
            } else {
                format!("({c}) number")
            };

            return (
                format!("{indent}if (!croft_bytes_put_int(out, (croft_int) {place})){fail}"),
                format!("{indent}if (!croft_bytes_take_int(in, at, &number){test}){fail}{indent}{place} = {number};\n"),
            );
        }

        let name = match ty {
            Type::String | Type::Text(_) => "string".to_string(),
            Type::Bytes | Type::SizedBytes(_) => "bytes".to_string(),
            _ => self.serializer_for(ty, direction),
        };

        let (write, read) = match ty {
            Type::String | Type::Text(_) => (
                format!("croft_bytes_put_string(out, CROFT_VIEW({place}))"),
                format!("croft_bytes_take_string(in, at, CROFT_OUT({place}))"),
            ),
            Type::Bytes | Type::SizedBytes(_) => (
                format!("croft_bytes_put_bytes(out, CROFT_BYTES_VIEW({place}))"),
                format!("croft_bytes_take_bytes(in, at, CROFT_BYTES_OUT({place}))"),
            ),
            _ => (
                format!("croft_write_{name}(&{place}, out)"),
                format!("croft_read_{name}(in, at, &{place})"),
            ),
        };

        (
            format!("{indent}if (!{write}){fail}"),
            format!("{indent}if (!{read}){fail}"),
        )
    }
}

/// The part of a serializer's name for the errors a saved type holds, such
/// as `_of_Shop_Torn` for a list of them; nothing for a type with no errors.
fn held_names(ty: &Type) -> String {
    match ty {
        Type::Errors(members) => {
            let names: Vec<String> = (saved_errors(members).iter()).map(c_name).collect();

            format!("_of_{}", names.join("_"))
        }
        Type::List(item) | Type::SizedList(item, _) | Type::Set(item) | Type::Option(item) => {
            held_names(item)
        }
        Type::Map(key, value) | Type::Result(key, value) => {
            format!("{}{}", held_names(key), held_names(value))
        }
        _ => String::new(),
    }
}
