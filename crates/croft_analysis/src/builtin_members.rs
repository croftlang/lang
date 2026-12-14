//! The fields and methods the language gives its own types, by name, for
//! editors to offer. The checks in `check/body` (`property.rs`,
//! `method.rs`, `string.rs`, `list.rs`, `map.rs`, `set.rs`, `option.rs`,
//! `result.rs` and `bytes.rs`) decide what each one takes and gives back;
//! when one is added there, add it here too.

use crate::facts::MemberKind;
use crate::symbols::SymbolKind;
use crate::types::Type;

/// What the built-in method `name` of `ty` gives back when it takes no
/// arguments, such as `Int` for `text.length()` or `List<K>` for
/// `map.keys()`. These are methods, so they're written with brackets.
/// Strings, bytes and lists code generation keeps in their own size count as
/// the type they hold.
pub fn zero_argument_method(ty: &Type, name: &str) -> Option<Type> {
    let found = match (ty, name) {
        (
            Type::String
            | Type::Text(_)
            | Type::Borrowed(_)
            | Type::Bytes
            | Type::SizedBytes(_)
            | Type::List(_)
            | Type::SizedList(..)
            | Type::Map(..)
            | Type::Set(_),
            "length",
        ) => Type::Int,
        (
            Type::String
            | Type::Text(_)
            | Type::Borrowed(_)
            | Type::Bytes
            | Type::SizedBytes(_)
            | Type::List(_)
            | Type::SizedList(..)
            | Type::Map(..)
            | Type::Set(_),
            "is_empty",
        ) => Type::Bool,
        (Type::List(item) | Type::SizedList(item, _), "first" | "last") => {
            Type::option((**item).clone())
        }
        (Type::Set(item), "items") => Type::list((**item).clone()),
        (Type::Map(key, _), "keys") => Type::list((**key).clone()),
        (Type::Map(_, value), "values") => Type::list((**value).clone()),
        (Type::Option(_), "is_some" | "is_none") => Type::Bool,
        (Type::Result(..), "is_ok" | "is_err") => Type::Bool,
        _ => return None,
    };

    Some(found)
}

/// The built-in fields and methods of a type.
pub fn built_in_members(ty: &Type) -> Vec<(&'static str, MemberKind)> {
    use MemberKind::{Field, Operation};

    let fields = |names: &[&'static str]| names.iter().map(|n| (*n, Field)).collect::<Vec<_>>();
    let methods =
        |names: &[&'static str]| names.iter().map(|n| (*n, Operation)).collect::<Vec<_>>();

    let mut members = match ty {
        Type::String => methods(&[
            "length",
            "is_empty",
            "contains",
            "starts_with",
            "ends_with",
            "to_upper",
            "to_lower",
            "trim",
            "slice",
            "split",
            "to_int",
            "to_decimal",
            "to_bytes",
            "code_at",
            "index_of",
            "replace",
            "lines",
            "repeat",
            "pad_left",
            "pad_right",
            "percent_encode",
            "percent_decode",
            "format",
        ]),
        Type::Bytes => methods(&[
            "length",
            "is_empty",
            "get",
            "set",
            "add",
            "slice",
            "get_u16",
            "get_u16_be",
            "add_u16",
            "add_u16_be",
            "to_text",
            "to_hex",
            "to_base64",
            "crc16",
            "crc32",
        ]),
        Type::List(item) => {
            let mut members = methods(&[
                "length", "is_empty", "first", "last", "contains", "get", "add", "drop", "take",
                "filter", "all", "any", "count", "find", "sum", "min_by", "max_by", "map",
                "reverse", "sort_by", "unique", "insert", "fold", "split",
            ]);

            if item.named(&[SymbolKind::Entity]).is_some() {
                members.extend(methods(&["remove", "replace"]));
            } else {
                members.extend(methods(&["index_of", "set"]));
            }

            if item.is_number() || **item == Type::String {
                members.push(("sort", Operation));
            }

            if **item == Type::String {
                members.push(("join", Operation));
            }

            members
        }
        Type::Map(..) => methods(&[
            "length", "is_empty", "keys", "values", "get", "set", "remove", "contains",
        ]),
        Type::Set(_) => methods(&["length", "is_empty", "items", "add", "remove", "contains"]),
        Type::Option(_) => methods(&["is_some", "is_none", "map", "unwrap_or"]),
        Type::Result(..) => methods(&["is_ok", "is_err", "map", "map_err", "unwrap_or"]),
        Type::Int => methods(&["to_string", "to_hex", "to_float", "format"]),
        Type::Float => methods(&["to_string", "round", "floor", "format"]),
        Type::Decimal(_) => methods(&["to_string", "round", "format"]),
        Type::Named(named) if named.kind == SymbolKind::Event => fields(&["source"]),
        _ => Vec::new(),
    };

    members.dedup();

    members
}
