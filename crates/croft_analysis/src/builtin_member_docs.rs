//! What each built-in field and method is, for editors to show on hover,
//! in completions and while its arguments are typed. The checks in
//! `check/body` decide what each one takes and gives back, and
//! `builtin_members.rs` lists their names; when one is added there, add it
//! here too.

use crate::facts::MemberKind;
use crate::standard::{standard_context_of, ENCODING_CONTEXT, TEXT_CONTEXT};
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

/// A built-in field or method of a type, as it is for that type: on a
/// `List<Room>`, `get` takes an `Int` and gives back an `Option<Room>`.
#[derive(Debug, Clone, PartialEq)]
pub struct BuiltInMember {
    pub name: &'static str,
    pub kind: MemberKind,
    /// The type parameters it is written with, such as `U` in `map<U>`,
    /// when what it gives back isn't known.
    pub generics: Vec<&'static str>,
    /// Each parameter, written `name: Type`.
    pub parameters: Vec<String>,
    /// A field's type, or what a method gives back.
    pub result: String,
    pub doc: &'static str,
    /// The standard context it's imported from, if it needs an import.
    pub from: Option<&'static str>,
}

impl BuiltInMember {
    /// How it's written: `length: Int`, or `fn get(place: Int): Option<Room>`.
    pub fn written(&self) -> String {
        match self.kind {
            MemberKind::Field | MemberKind::Parameter => format!("{}: {}", self.name, self.result),
            MemberKind::Operation => {
                let generics = match self.generics.as_slice() {
                    [] => String::new(),
                    names => format!("<{}>", names.join(", ")),
                };

                format!(
                    "fn {}{generics}({}): {}",
                    self.name,
                    self.parameters.join(", "),
                    self.result
                )
            }
        }
    }
}

/// The standard context a built-in method of `receiver` called `name` is
/// imported from, if it needs an import, such as `Std.Text` for `split` on
/// a `String`.
pub fn method_standard(receiver: &Type, name: &str) -> Option<&'static str> {
    match (receiver, name) {
        (Type::String, _) => standard_context_of(name),
        (Type::Bytes, "to_text") => Some(TEXT_CONTEXT),
        (Type::Bytes, "to_hex" | "to_base64" | "crc16" | "crc32") => Some(ENCODING_CONTEXT),
        (Type::Int, "to_hex") => Some(TEXT_CONTEXT),
        (Type::List(item), "join") if **item == Type::String => Some(TEXT_CONTEXT),
        _ => None,
    }
}

/// The built-in field or method `name` of `receiver`. `result` is what it
/// was found to give back where it's used, when known, which fills in the
/// types a lambda decides: the `U` of `map` and the `A` of `fold`.
/// `identity` gives an entity's identity type, which a list of entities is
/// looked up by (`Model::identity_of`).
pub fn built_in_member(
    receiver: &Type,
    name: &str,
    result: Option<&Type>,
    identity: &dyn Fn(&Resolved) -> Type,
) -> Option<BuiltInMember> {
    if let Type::Named(named) = receiver {
        if named.kind == SymbolKind::Constraint && named.context.is_empty() {
            return constraint_parameter(&named.name, name);
        }
    }

    let known = result.filter(|ty| !ty.is_unknown());

    let found = match receiver {
        Type::String => string_member(name, known),
        Type::Bytes => bytes_member(name),
        Type::List(item) => list_member(item, name, known, identity),
        Type::Map(key, value) => map_member(key, value, name),
        Type::Set(item) => set_member(item, name),
        Type::Option(item) => option_member(item, name, known),
        Type::Result(value, error) => result_member(value, error, name, known),
        Type::Int | Type::Float | Type::Decimal(_) => number_member(receiver, name),
        Type::Named(named) if named.kind == SymbolKind::Event && name == "source" => {
            let identity = known.map_or("Id".to_string(), Type::to_string);

            Some(field(
                identity,
                "The identity of the aggregate that recorded the event.",
            ))
        }
        _ => None,
    };

    let (kind, generics, parameters, result, doc) = found?;
    let name = crate::builtin_members::built_in_members(receiver)
        .into_iter()
        .find(|(n, _)| *n == name)?
        .0;

    Some(BuiltInMember {
        name,
        kind,
        generics,
        parameters,
        result,
        doc,
        from: method_standard(receiver, name),
    })
}

/// A parameter of the built-in constraint `constraint` that a named
/// argument gives a value for: `low` in `Range(low: 0, high: 99)`.
fn constraint_parameter(constraint: &str, name: &str) -> Option<BuiltInMember> {
    let (name, result, doc) = match (constraint, name) {
        ("Range", "low") => ("low", "Number", "The smallest number allowed, itself included."),
        ("Range", "high") => ("high", "Number", "The largest number allowed, itself included."),
        ("Length", "low") => ("low", "Int", "The fewest characters or items allowed."),
        ("Length", "high") => (
            "high",
            "Int",
            "The most characters or items allowed. On a field, it's also how many the field has room for.",
        ),
        _ => return None,
    };

    Some(BuiltInMember {
        name,
        kind: MemberKind::Parameter,
        generics: Vec::new(),
        parameters: Vec::new(),
        result: result.to_string(),
        doc,
        from: None,
    })
}

/// What a lookup gives: its kind, type parameters, parameters, result and doc.
type Found = (
    MemberKind,
    Vec<&'static str>,
    Vec<String>,
    String,
    &'static str,
);

/// A field of type `ty`.
fn field(ty: impl ToString, doc: &'static str) -> Found {
    (
        MemberKind::Field,
        Vec::new(),
        Vec::new(),
        ty.to_string(),
        doc,
    )
}

/// A method taking `parameters`, written `name: Type`, and giving back `result`.
fn method(parameters: &[&dyn ToString], result: impl ToString, doc: &'static str) -> Found {
    let parameters = parameters.iter().map(|p| p.to_string()).collect();
    (
        MemberKind::Operation,
        Vec::new(),
        parameters,
        result.to_string(),
        doc,
    )
}

/// A method with a type parameter its lambda decides, such as `U` in `map<U>`.
fn generic(
    letter: &'static str,
    known: bool,
    parameters: Vec<String>,
    result: String,
    doc: &'static str,
) -> Found {
    let generics = if known { Vec::new() } else { vec![letter] };
    (MemberKind::Operation, generics, parameters, result, doc)
}

fn string_member(name: &str, result: Option<&Type>) -> Option<Found> {
    let text = "text: String";

    Some(match name {
        "length" => method(
            &[],
            "Int",
            "How many bytes it has in UTF-8: `\"café\".length()` is 5.",
        ),
        "is_empty" => method(&[], "Bool", "Whether it has no characters."),
        "contains" => method(&[&text], "Bool", "Whether `text` is somewhere in it."),
        "starts_with" => method(&[&text], "Bool", "Whether it starts with `text`."),
        "ends_with" => method(&[&text], "Bool", "Whether it ends with `text`."),
        "to_upper" => method(&[], "String", "A copy with its letters in capitals."),
        "to_lower" => method(&[], "String", "A copy with its letters in small letters."),
        "trim" => method(
            &[],
            "String",
            "A copy without the spaces, tabs, `\"\\r\"` and `\"\\n\"` at either end.",
        ),
        "slice" => method(
            &[&"start: Int", &"end: Int"],
            "String",
            "The characters from `start` up to, but not including, `end`, counting \
             from 0. Places past either end are taken as the end.",
        ),
        "split" => method(
            &[&"separator: String"],
            "List<String>",
            "The parts between each `separator`, without it: `\"go,look\".split(\",\")` \
             gives `[\"go\", \"look\"]`.",
        ),
        "to_int" => method(
            &[],
            "Option<Int>",
            "Reads digits with an optional `\"-\"` in front. `None` for anything else, \
             or a number past `Int`'s range.",
        ),
        "to_decimal" => {
            let decimal = match result {
                Some(Type::Option(decimal)) => decimal.to_string(),
                _ => "Decimal<N>".to_string(),
            };

            method(
                &[],
                format!("Option<{decimal}>"),
                "Reads a `Decimal`. The number of places comes from where it goes, as in \
                 `let price: Option<Decimal<2>> = text.to_decimal()`.",
            )
        }
        "to_bytes" => method(&[], "Bytes", "Each character as one byte."),
        "code_at" => method(
            &[&"place: Int"],
            "Option<Int>",
            "The code, from 0 to 255, of the character at `place`, counting from 0. \
             `None` past the end.",
        ),
        "index_of" => method(
            &[&text],
            "Option<Int>",
            "Where `text` first starts, counting from 0. `None` when it isn't there.",
        ),
        "replace" => method(
            &[&"from: String", &"to: String"],
            "String",
            "A copy with every `from` changed to `to`. An empty `from` changes nothing.",
        ),
        "lines" => method(
            &[],
            "List<String>",
            "Each line, without its `\"\\n\"` or `\"\\r\\n\"`. There's no empty line after \
             the last.",
        ),
        "repeat" => method(
            &[&"count: Int"],
            "String",
            "Written `count` times, one after another.",
        ),
        "pad_left" => method(
            &[&"width: Int", &"fill: String"],
            "String",
            "Made `width` characters long with `fill`, over and over, before it: \
             `\"7\".pad_left(3, \"0\")` is `\"007\"`. Text already that long is kept as it is.",
        ),
        "pad_right" => method(
            &[&"width: Int", &"fill: String"],
            "String",
            "Made `width` characters long with `fill`, over and over, after it. Text \
             already that long is kept as it is.",
        ),
        "format" => method(
            &[&"codes: String"],
            "String",
            "The text padded or cut as the format codes say, the same codes a string's \
             braces take: `\"ab\".format(\">4\")` is `\"  ab\"`. The codes are written in the call.",
        ),
        "percent_encode" => method(
            &[],
            "String",
            "For a URL: letters, digits and `-._~` stay as they are, and every other \
             byte is written as `%` and two upper-case hex digits.",
        ),
        "percent_decode" => method(
            &[],
            "Option<String>",
            "Reads each `%` and two hex digits back as a byte, and leaves `+` as it is. \
             `None` for a `%` not followed by two hex digits.",
        ),
        _ => return None,
    })
}

fn bytes_member(name: &str) -> Option<Found> {
    let place = "place: Int";

    Some(match name {
        "length" => method(&[], "Int", "How many bytes there are."),
        "is_empty" => method(&[], "Bool", "Whether there are no bytes."),
        "get" => method(
            &[&place],
            "Option<Int>",
            "The byte at `place`, counting from 0. `None` past the end.",
        ),
        "set" => method(
            &[&place, &"byte: Int"],
            "Bytes",
            "A copy with the byte at `place` changed to `byte`.",
        ),
        "add" => method(&[&"byte: Int"], "Bytes", "A copy with `byte` on the end."),
        "slice" => method(
            &[&"start: Int", &"end: Int"],
            "Bytes",
            "The bytes from `start` up to, but not including, `end`, counting from 0.",
        ),
        "get_u16" => method(
            &[&place],
            "Option<Int>",
            "The number from 0 to 65535 in the two bytes at `place`, low byte first, \
             as the Z80 and 6502 keep them. `None` past the end.",
        ),
        "get_u16_be" => method(
            &[&place],
            "Option<Int>",
            "The number from 0 to 65535 in the two bytes at `place`, high byte first, \
             as the 68000 keeps them. `None` past the end.",
        ),
        "add_u16" => method(
            &[&"number: Int"],
            "Bytes",
            "A copy with `number`, from 0 to 65535, on the end in two bytes, low byte \
             first.",
        ),
        "add_u16_be" => method(
            &[&"number: Int"],
            "Bytes",
            "A copy with `number`, from 0 to 65535, on the end in two bytes, high byte \
             first.",
        ),
        "to_text" => method(&[], "String", "Each byte as one character."),
        "to_hex" => method(
            &[],
            "String",
            "Two upper-case hex digits for each byte: `[0x44, 0xFF]` is `\"44FF\"`.",
        ),
        "to_base64" => method(
            &[],
            "String",
            "Base64, in RFC 4648's standard alphabet with `=` padding.",
        ),
        "crc16" => method(
            &[],
            "Int",
            "The CRC-16/CCITT-FALSE checksum: polynomial 0x1021, starting from 0xFFFF.",
        ),
        "crc32" => method(
            &[],
            "Int",
            "The CRC-32 checksum of zip, PNG and Ethernet. Its 32 bits are given as an \
             `Int`, so one with the top bit set is below zero.",
        ),
        _ => return None,
    })
}

fn list_member(
    item: &Type,
    name: &str,
    result: Option<&Type>,
    identity: &dyn Fn(&Resolved) -> Type,
) -> Option<Found> {
    let list = Type::list(item.clone());
    let maybe = Type::option(item.clone());
    let test = format!("test: {item} -> Bool");
    let key = format!("key: {item} -> Int");

    // A list of entities is looked up by identity, not by place.
    let entity = (item.named(&[SymbolKind::Entity])).map(|e| format!("id: {}", identity(e)));

    Some(match (name, &entity) {
        ("length", _) => method(&[], "Int", "How many items it has."),
        ("is_empty", _) => method(&[], "Bool", "Whether it has no items."),
        ("first", _) => method(
            &[],
            &maybe,
            "The first item. `None` when the list is empty.",
        ),
        ("last", _) => method(&[], &maybe, "The last item. `None` when the list is empty."),
        ("contains", Some(id)) => method(
            &[id],
            "Bool",
            "Whether the entity with that identity is in it.",
        ),
        ("contains", None) => method(
            &[&format!("item: {item}")],
            "Bool",
            "Whether `item` is in it.",
        ),
        ("get", Some(id)) => method(
            &[id],
            item,
            "The entity with that identity. Check with `contains` first: one that \
             isn't there comes back with every field at zero or empty.",
        ),
        ("get", None) => method(
            &[&"place: Int"],
            &maybe,
            "The item at `place`, counting from 0. `None` past the end.",
        ),
        ("remove", Some(id)) => method(
            &[id],
            &list,
            "A copy without the entity with that identity.",
        ),
        ("replace", Some(_)) => method(
            &[&format!("entity: {item}")],
            &list,
            "A copy with the entity of the same identity swapped for `entity`.",
        ),
        ("index_of", None) => method(
            &[&format!("item: {item}")],
            "Option<Int>",
            "Where `item` first is, counting from 0. `None` when it isn't there.",
        ),
        ("set", None) => method(
            &[&"place: Int", &format!("item: {item}")],
            &list,
            "A copy with the item at `place` changed to `item`, counting from 0. Written as \
             `set items = items.set(place, item)`, it changes the list where it is.",
        ),
        ("join", _) if *item == Type::String => method(
            &[&"separator: String"],
            "String",
            "The strings one after another, with `separator` between each two: \
             `[\"a\", \"b\"].join(\", \")` is `\"a, b\"`.",
        ),
        ("add", _) => method(
            &[&format!("item: {item}")],
            &list,
            "A copy with `item` on the end.",
        ),
        ("insert", _) => method(
            &[&"place: Int", &format!("item: {item}")],
            &list,
            "A copy with `item` at `place`, from 0 to the list's length, and the items \
             from there on one place later.",
        ),
        ("drop", _) => method(
            &[&"count: Int"],
            &list,
            "A copy without its first `count` items.",
        ),
        ("take", _) => method(&[&"count: Int"], &list, "Its first `count` items."),
        ("reverse", _) => method(&[], &list, "A copy in the opposite order."),
        ("unique", _) => method(
            &[],
            &list,
            "A copy with the first of each item, in order: `[3, 1, 3].unique()` is \
             `[3, 1]`.",
        ),
        ("sort", _) if item.is_number() || *item == Type::String => method(
            &[],
            &list,
            "A copy in order: numbers by size, and strings byte by byte. Equal items \
             keep their order.",
        ),
        ("sort_by", _) => method(
            &[&key],
            &list,
            "A copy in order of the whole number `key` gives for each item. Items with \
             the same key keep their order.",
        ),
        ("filter", _) => method(
            &[&test],
            &list,
            "The items `test` gives back `true` for, in order.",
        ),
        ("split", _) => method(
            &[&format!("at: {item} -> Bool")],
            Type::list(list),
            "Cuts the list into groups at each item `at` gives back `true` for, and \
             drops those items. Every group is kept, empty ones too: \
             `[\"go\", \"and\", \"look\"].split(w -> w == \"and\")` gives \
             `[[\"go\"], [\"look\"]]`.",
        ),
        ("all", _) => method(
            &[&test],
            "Bool",
            "Whether `test` gives back `true` for every item. `true` for an empty list.",
        ),
        ("any", _) => method(
            &[&test],
            "Bool",
            "Whether `test` gives back `true` for at least one item. `false` for an \
             empty list.",
        ),
        ("count", _) => method(
            &[&test],
            "Int",
            "How many items `test` gives back `true` for.",
        ),
        ("find", _) => method(
            &[&test],
            &maybe,
            "The first item `test` gives back `true` for. `None` when there's none.",
        ),
        ("sum", _) => method(
            &[&format!("value: {item} -> Int")],
            "Int",
            "The total of the number `value` gives for each item.",
        ),
        ("min_by", _) => method(
            &[&key],
            &maybe,
            "The item `key` gives the smallest number for. `None` when the list is empty.",
        ),
        ("max_by", _) => method(
            &[&key],
            &maybe,
            "The item `key` gives the largest number for. `None` when the list is empty.",
        ),
        ("map", _) => {
            let mapped = match result {
                Some(Type::List(mapped)) if !mapped.is_unknown() => Some(mapped.to_string()),
                _ => None,
            };

            let u = mapped.clone().unwrap_or_else(|| "U".to_string());

            generic(
                "U",
                mapped.is_some(),
                vec![format!("change: {item} -> {u}")],
                format!("List<{u}>"),
                "Each item changed by `change`, in order.",
            )
        }
        ("fold", _) => {
            let total = result.map(Type::to_string);
            let a = total.clone().unwrap_or_else(|| "A".to_string());

            generic(
                "A",
                total.is_some(),
                vec![format!("start: {a}"), format!("step: ({a}, {item}) -> {a}")],
                a,
                "Builds a total from each item in turn. The total starts as `start`, and \
                 `step` takes the total so far and the item, and gives back the next \
                 total: `items.fold(0, (total, i) -> total + i.points)`.",
            )
        }
        _ => return None,
    })
}

fn map_member(key: &Type, value: &Type, name: &str) -> Option<Found> {
    let map = Type::Map(Box::new(key.clone()), Box::new(value.clone()));
    let k = format!("key: {key}");

    Some(match name {
        "length" => method(&[], "Int", "How many keys it has."),
        "is_empty" => method(&[], "Bool", "Whether it has no keys."),
        "keys" => method(
            &[],
            Type::list(key.clone()),
            "Its keys, in the order they were added.",
        ),
        "values" => method(
            &[],
            Type::list(value.clone()),
            "The value of each key, in the order the keys were added.",
        ),
        "get" => method(
            &[&k],
            Type::option(value.clone()),
            "The value of `key`. `None` when it has no such key.",
        ),
        "set" => method(
            &[&k, &format!("value: {value}")],
            &map,
            "A copy with `key` given `value`.",
        ),
        "remove" => method(
            &[&k],
            &map,
            "A copy without `key`. The other keys keep their order.",
        ),
        "contains" => method(&[&k], "Bool", "Whether it has `key`."),
        _ => return None,
    })
}

fn set_member(item: &Type, name: &str) -> Option<Found> {
    let set = Type::set(item.clone());
    let i = format!("item: {item}");

    Some(match name {
        "length" => method(&[], "Int", "How many items it has."),
        "is_empty" => method(&[], "Bool", "Whether it has no items."),
        "items" => method(
            &[],
            Type::list(item.clone()),
            "Its items, in the order they were added.",
        ),
        "add" => method(
            &[&i],
            &set,
            "A copy with `item` in it. One already there changes nothing.",
        ),
        "remove" => method(&[&i], &set, "A copy without `item`."),
        "contains" => method(&[&i], "Bool", "Whether `item` is in it."),
        _ => return None,
    })
}

fn option_member(item: &Type, name: &str, result: Option<&Type>) -> Option<Found> {
    Some(match name {
        "is_some" => method(&[], "Bool", "Whether it holds a value."),
        "is_none" => method(&[], "Bool", "Whether it's `None`."),
        "map" => {
            let mapped = match result {
                Some(Type::Option(mapped)) if !mapped.is_unknown() => Some(mapped.to_string()),
                _ => None,
            };

            let u = mapped.clone().unwrap_or_else(|| "U".to_string());

            generic(
                "U",
                mapped.is_some(),
                vec![format!("change: {item} -> {u}")],
                format!("Option<{u}>"),
                "The value changed by `change`. `None` stays `None`.",
            )
        }
        "unwrap_or" => method(
            &[&format!("fallback: {item}")],
            item,
            "The value, or `fallback` when it's `None`.",
        ),
        _ => return None,
    })
}

fn result_member(value: &Type, error: &Type, name: &str, result: Option<&Type>) -> Option<Found> {
    Some(match name {
        "is_ok" => method(&[], "Bool", "Whether it succeeded."),
        "is_err" => method(&[], "Bool", "Whether it failed."),
        "map" => {
            let mapped = match result {
                Some(Type::Result(mapped, _)) if !mapped.is_unknown() => Some(mapped.to_string()),
                _ => None,
            };

            let u = mapped.clone().unwrap_or_else(|| "U".to_string());

            generic(
                "U",
                mapped.is_some(),
                vec![format!("change: {value} -> {u}")],
                format!("Result<{u}, {error}>"),
                "The value changed by `change` when it succeeded. A failure stays as it is.",
            )
        }
        "map_err" => {
            let mapped = match result {
                Some(Type::Result(_, mapped)) if !mapped.is_unknown() => Some(mapped.to_string()),
                _ => None,
            };

            let f = mapped.clone().unwrap_or_else(|| "F".to_string());

            generic(
                "F",
                mapped.is_some(),
                vec![format!("change: {error} -> {f}")],
                format!("Result<{value}, {f}>"),
                "The error changed by `change`, which gives back another error, when it \
                 failed. A success stays as it is.",
            )
        }
        "unwrap_or" => method(
            &[&format!("fallback: {value}")],
            value,
            "The value, or `fallback` when it failed.",
        ),
        _ => return None,
    })
}

fn number_member(number: &Type, name: &str) -> Option<Found> {
    Some(match (number, name) {
        (Type::Int, "to_string") => method(
            &[],
            "String",
            "The number in digits, with a `-` in front below zero.",
        ),
        (Type::Int, "to_hex") => method(
            &[],
            "String",
            "The number in upper-case hex, with no prefix: `255.to_hex()` is `\"FF\"`. \
             One below zero is written as its 32 bits.",
        ),
        (Type::Int, "to_float") => method(
            &[],
            "Float",
            "The same number as a `Float`: `3.to_float()` is `3.0`. On z88dk a `Float` \
             has only 32 bits, so a number further from 0 than 16777216 can come out a \
             little nearer 0.",
        ),
        (Type::Float, "round") => method(
            &[],
            "Int",
            "The nearest whole number. A half rounds to the even one, so `2.5` gives 2 \
             and `-1.5` gives -2.",
        ),
        (Type::Float, "floor") => method(
            &[],
            "Int",
            "The largest whole number that isn't above it, so `-2.5` gives -3.",
        ),
        (Type::Float, "to_string") => method(
            &[],
            "String",
            "The number with six significant digits, such as `2.5`, and an exponent \
             past them: `1.23457e+06`.",
        ),
        (Type::Decimal(_), "to_string") => method(
            &[],
            "String",
            "The number with all its places: `4.00` is `\"4.00\"`.",
        ),
        (Type::Int, "format") => method(
            &[&"codes: String"],
            "String",
            "The number written as the format codes say, the same codes a string's braces \
             take: `7.format(\"03\")` is `\"007\"` and `255.format(\"x\")` is `\"ff\"`. The codes are \
             written in the call.",
        ),
        (Type::Float, "format") => method(
            &[&"codes: String"],
            "String",
            "The number written as the format codes say, the same codes a string's braces \
             take: `2.5.format(\".3\")` is `\"2.500\"`. The codes are written in the call.",
        ),
        (Type::Decimal(_), "format") => method(
            &[&"codes: String"],
            "String",
            "The number padded as the format codes say, the same codes a string's braces \
             take: `price.format(\">8\")`. The codes are written in the call.",
        ),
        (Type::Decimal(_), "round") => method(
            &[],
            "Int",
            "The nearest whole number. A half rounds to the even one.",
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The identity of every entity in these tests.
    fn enemy_id(_: &Resolved) -> Type {
        Type::Named(Resolved {
            context: "Dungeon".into(),
            name: "EnemyId".into(),
            kind: SymbolKind::Identity,
        })
    }

    fn member(receiver: &Type, name: &str, result: Option<&Type>) -> Option<BuiltInMember> {
        built_in_member(receiver, name, result, &enemy_id)
    }

    /// One type of each kind that has built-in members.
    fn receivers() -> Vec<Type> {
        let room = Type::Named(Resolved {
            context: "Dungeon".into(),
            name: "Room".into(),
            kind: SymbolKind::Value,
        });

        let enemy = Type::Named(Resolved {
            context: "Dungeon".into(),
            name: "Fight.Enemy".into(),
            kind: SymbolKind::Entity,
        });

        let event = Type::Named(Resolved {
            context: "Dungeon".into(),
            name: "Fight.Won".into(),
            kind: SymbolKind::Event,
        });

        vec![
            Type::String,
            Type::Bytes,
            Type::Int,
            Type::Float,
            Type::Decimal(2),
            Type::list(Type::Int),
            Type::list(Type::String),
            Type::list(room.clone()),
            Type::list(enemy),
            Type::Map(Box::new(Type::String), Box::new(Type::Int)),
            Type::set(Type::Int),
            Type::option(room.clone()),
            Type::result(room, Type::String),
            event,
        ]
    }

    /// Every field and method an editor offers has something to say about it,
    /// and is the kind of member it's offered as.
    #[test]
    fn every_built_in_member_is_described() {
        for receiver in receivers() {
            for (name, kind) in crate::builtin_members::built_in_members(&receiver) {
                let member = member(&receiver, name, None)
                    .unwrap_or_else(|| panic!("`{name}` of `{receiver}` has no description"));

                assert_eq!(member.kind, kind, "`{name}` of `{receiver}`");
                assert!(!member.doc.is_empty(), "`{name}` of `{receiver}`");
            }
        }
    }

    /// Nothing is described that the type doesn't have.
    #[test]
    fn describes_only_members_the_type_has() {
        assert_eq!(member(&Type::list(Type::Int), "join", None), None);
        assert_eq!(member(&Type::list(Type::Int), "remove", None), None);
        assert_eq!(member(&Type::String, "fold", None), None);
    }

    #[test]
    fn fills_in_the_types_of_the_list() {
        let words = Type::list(Type::String);

        let split = member(&words, "split", None).unwrap();
        assert_eq!(
            split.written(),
            "fn split(at: String -> Bool): List<List<String>>"
        );

        let get = member(&words, "get", None).unwrap();
        assert_eq!(get.written(), "fn get(place: Int): Option<String>");
        assert_eq!(
            member(&words, "length", None).unwrap().written(),
            "fn length(): Int"
        );
    }

    /// What a lambda gives back is known once the call is checked; until
    /// then it's a type parameter.
    #[test]
    fn fills_in_what_a_lambda_decides_once_known() {
        let words = Type::list(Type::String);
        let total = Type::list(Type::Int);

        let fold = member(&words, "fold", None).unwrap();
        assert_eq!(
            fold.written(),
            "fn fold<A>(start: A, step: (A, String) -> A): A"
        );

        let fold = member(&words, "fold", Some(&total)).unwrap();
        assert_eq!(
            fold.written(),
            "fn fold(start: List<Int>, step: (List<Int>, String) -> List<Int>): List<Int>"
        );

        let map = member(&words, "map", Some(&total)).unwrap();
        assert_eq!(map.written(), "fn map(change: String -> Int): List<Int>");

        let unknown = member(&words, "map", Some(&Type::Unknown)).unwrap();
        assert_eq!(unknown.written(), "fn map<U>(change: String -> U): List<U>");
    }

    /// A list of entities is looked up by the entities' identity.
    #[test]
    fn looks_up_entities_by_identity() {
        let enemy = Type::Named(Resolved {
            context: "Dungeon".into(),
            name: "Fight.Enemy".into(),
            kind: SymbolKind::Entity,
        });

        let enemies = Type::list(enemy);

        let get = member(&enemies, "get", None).unwrap();
        assert_eq!(get.written(), "fn get(id: EnemyId): Fight.Enemy");

        let remove = member(&enemies, "remove", None).unwrap();
        assert_eq!(
            remove.written(),
            "fn remove(id: EnemyId): List<Fight.Enemy>"
        );
    }

    #[test]
    fn says_which_standard_context_a_method_is_from() {
        let from = |ty: &Type, name| member(ty, name, None).unwrap().from;

        assert_eq!(from(&Type::String, "split"), Some(TEXT_CONTEXT));
        assert_eq!(
            from(&Type::String, "percent_encode"),
            Some(ENCODING_CONTEXT)
        );
        assert_eq!(from(&Type::Bytes, "to_hex"), Some(ENCODING_CONTEXT));
        assert_eq!(from(&Type::Int, "to_hex"), Some(TEXT_CONTEXT));
        assert_eq!(from(&Type::list(Type::String), "join"), Some(TEXT_CONTEXT));
        assert_eq!(from(&Type::list(Type::String), "split"), None);
        assert_eq!(from(&Type::String, "length"), None);
    }
}
