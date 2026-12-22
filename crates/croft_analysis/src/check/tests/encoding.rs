//! `Std.Encoding`: hex, base64 and percent-encoding, and checksums.

use super::{assert_error, errors};

/// A context that imports every name of `Std.Encoding` and uses each.
const CODES: &str = "module codes\n\
     import { to_hex, from_hex, to_base64, from_base64, percent_encode, percent_decode, crc16, crc32 } from std.encoding\n\
     fn hex(data: Bytes): String { data.to_hex() }\n\
     fn bytes(text: String): Option<Bytes> { from_hex(text) }\n\
     fn base64(data: Bytes): String { data.to_base64() }\n\
     fn unbase64(text: String): Option<Bytes> { from_base64(text) }\n\
     fn query(text: String): String { text.percent_encode() }\n\
     fn unquery(text: String): Option<String> { text.percent_decode() }\n\
     fn short_sum(data: Bytes): Int { data.crc16() }\n\
     fn sum(data: Bytes): Int { data.crc32() }\n\
     ";

#[test]
fn gives_each_name_its_type() {
    assert_eq!(errors(CODES), Vec::<String>::new());
}

#[test]
fn names_the_import_each_one_needs() {
    let source = CODES.replace(
        "import { to_hex, from_hex, to_base64, from_base64, percent_encode, percent_decode, crc16, crc32 } from std.encoding",
        "",
    );

    let expected: Vec<String> = [
        "to_hex",
        "from_hex",
        "to_base64",
        "from_base64",
        "percent_encode",
        "percent_decode",
        "crc16",
        "crc32",
    ]
    .iter()
    .map(|name| format!("`{name}` needs `import {{ {name} }} from std.encoding`"))
    .collect();

    assert_eq!(errors(&source), expected);
}

#[test]
fn checks_bytes_methods_against_their_own_context() {
    // `to_text` comes from Std.Text, so importing it from Std.Encoding
    // isn't enough, and `to_hex` on Bytes needs Std.Encoding.
    assert_error(
        "module codes\nimport { to_text } from std.encoding\n",
        "`std.encoding` doesn't provide `to_text`",
    );

    assert_error(
        "module codes\nimport { to_text } from std.text\nfn f(data: Bytes): String { data.to_text() + data.to_hex() }\n",
        "`to_hex` needs `import { to_hex } from std.encoding`",
    );
}

#[test]
fn takes_text_to_decode_and_nothing_to_encode() {
    let source = "module codes\nimport { from_hex, to_hex } from std.encoding\nfn f(data: Bytes): Option<Bytes> { from_hex(data) }\nfn g(data: Bytes): String { data.to_hex(2) }\n";

    assert_eq!(
        errors(source),
        [
            "expected `String`, found `Bytes`",
            "`to_hex` takes no arguments, not 1",
        ]
    );
}

#[test]
fn renames_an_encoding_function_on_import() {
    let source = "module codes\nimport { from_hex as unhex } from std.encoding\n\
                  fn f(text: String): Option<Bytes> { unhex(text) }\n";
    assert!(errors(source).is_empty(), "{:?}", errors(source));
}

#[test]
fn gives_checksums_as_whole_numbers() {
    assert_error(
        "module codes\nimport { crc32 } from std.encoding\nfn f(data: Bytes): String { data.crc32() }\n",
        "expected `String`, found `Int`",
    );
}

/// `from_hex` reads bytes when imported from Std.Encoding and a whole number
/// when imported from Std.Text: the import decides.
#[test]
fn reads_hex_as_the_import_says() {
    assert_eq!(
        errors(
            "module codes\nimport { from_hex } from std.encoding\nfn f(text: String): Option<Bytes> { from_hex(text) }\n\n\
             module numbers\nimport { from_hex } from std.text\nfn f(text: String): Option<Int> { from_hex(text) }\n"
        ),
        Vec::<String>::new()
    );

    assert_error(
        "module codes\nimport { from_hex } from std.encoding\nfn f(text: String): Option<Int> { from_hex(text) }\n",
        "expected `Option<Int>`, found `Option<Bytes>`",
    );

    assert_error(
        "module numbers\nimport { from_hex } from std.text\nfn f(text: String): Option<Bytes> { from_hex(text) }\n",
        "expected `Option<Bytes>`, found `Option<Int>`",
    );
}

/// One context can't have `from_hex` from both, since nothing in a call
/// says which it means.
#[test]
fn reports_from_hex_imported_from_both() {
    let expected = "`from_hex` can't come from both `std.text` and `std.encoding`: \
                    they mean different things, so import it from one";

    assert_error(
        "module codes\nimport { from_hex } from std.text\nimport { from_hex } from std.encoding\n",
        expected,
    );

    assert_error(
        "module codes\nimport { from_hex } from std.encoding\nimport { trim } from std.text\nimport { from_hex } from std.text\n",
        "`from_hex` can't come from both `std.encoding` and `std.text`: \
         they mean different things, so import it from one",
    );
}

/// `to_hex` is a method, so the receiver picks: both imports are fine
/// together, and each type needs its own.
#[test]
fn picks_to_hex_by_the_receiver() {
    assert_eq!(
        errors(
            "module codes\nimport { to_hex } from std.text\nimport { to_hex } from std.encoding\n\
             fn f(data: Bytes, number: Int): String { data.to_hex() + number.to_hex() }\n"
        ),
        Vec::<String>::new()
    );

    assert_error(
        "module codes\nimport { to_hex } from std.encoding\nfn f(number: Int): String { number.to_hex() }\n",
        "`to_hex` needs `import { to_hex } from std.text`",
    );
}

/// With no import and nothing to say which is meant, both are named.
#[test]
fn names_both_imports_from_hex_could_need() {
    assert_error(
        "module codes\nfn f(text: String): Bool { from_hex(text) == None }\n",
        "`from_hex` needs `import { from_hex } from std.text` or `import { from_hex } from std.encoding`",
    );
}
