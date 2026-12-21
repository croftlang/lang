//! Tests for the lexer.

use super::{tokenize, tokenize_with_comments};
use crate::keyword::Keyword;
use crate::span::SourceId;
use crate::token::{CommentKind, InterpolatedPiece, Token, TokenKind};

/// The tokens of `source`, which must tokenize.
fn tokens(source: &str) -> Vec<Token> {
    tokenize(source, SourceId(0)).expect("source should tokenize")
}

/// The kinds of the tokens of `source`.
fn token_kinds(source: &str) -> Vec<TokenKind> {
    tokens(source).into_iter().map(|token| token.kind).collect()
}

#[test]
fn reads_keywords_and_identifiers() {
    assert_eq!(
        token_kinds("struct Room on"),
        vec![
            TokenKind::Keyword(Keyword::Struct),
            TokenKind::Identifier("Room".into()),
            TokenKind::Identifier("on".into()),
            TokenKind::EndOfFile,
        ]
    );
}

#[test]
fn reads_numbers() {
    assert_eq!(
        token_kinds("999_999 0x4F 2.5 list.length()"),
        vec![
            TokenKind::Int(999_999),
            TokenKind::Int(0x4F),
            TokenKind::Float("2.5".into()),
            TokenKind::Identifier("list".into()),
            TokenKind::Dot,
            TokenKind::Identifier("length".into()),
            TokenKind::LeftParen,
            TokenKind::RightParen,
            TokenKind::EndOfFile,
        ]
    );
}

#[test]
fn reads_floats_with_exponents() {
    assert_eq!(
        token_kinds("1.5e-3 6.02E23 1e9 2.5e+00 1_000.5e1_0"),
        vec![
            TokenKind::Float("1.5e-3".into()),
            TokenKind::Float("6.02E23".into()),
            TokenKind::Float("1e9".into()),
            TokenKind::Float("2.5e+00".into()),
            TokenKind::Float("1000.5e10".into()),
            TokenKind::EndOfFile,
        ]
    );
}

#[test]
fn keeps_hex_and_fields_called_e_apart_from_exponents() {
    assert_eq!(
        token_kinds("0x1e5 1.e5 point.e5"),
        vec![
            TokenKind::Int(0x1e5),
            TokenKind::Int(1),
            TokenKind::Dot,
            TokenKind::Identifier("e5".into()),
            TokenKind::Identifier("point".into()),
            TokenKind::Dot,
            TokenKind::Identifier("e5".into()),
            TokenKind::EndOfFile,
        ]
    );
}

#[test]
fn reports_an_exponent_with_no_digits() {
    let cases = [
        (
            "1.5e",
            "`1.5e` needs digits after the `e`, as in `1.5e3` or `1.5e-3`",
        ),
        (
            "1.5e+ 2",
            "`1.5e+` needs digits after the `e+`, as in `1.5e3` or `1.5e-3`",
        ),
        (
            "1E-x",
            "`1E-` needs digits after the `E-`, as in `1e3` or `1e-3`",
        ),
    ];

    for (source, expected) in cases {
        let error = tokenize(source, SourceId(0)).expect_err(source);
        assert_eq!(error.message, expected);
    }
}

#[test]
fn reads_operators() {
    assert_eq!(
        token_kinds("-> != ? <="),
        vec![
            TokenKind::Arrow,
            TokenKind::NotEqual,
            TokenKind::Question,
            TokenKind::LessEqual,
            TokenKind::EndOfFile,
        ]
    );
}

#[test]
fn records_line_breaks() {
    let found = tokens("a b\nc");
    assert!(!found[1].newline_before);
    assert!(found[2].newline_before);
}

#[test]
fn attaches_comments_directly_above_as_doc() {
    let found = tokens("// first\n// second\ncommand Reset");
    assert_eq!(found[0].doc, vec!["first", "second"]);
}

#[test]
fn ignores_comments_separated_by_a_blank_line() {
    let found = tokens("// note\n\ncommand Reset");
    assert!(found[0].doc.is_empty());
}

#[test]
fn keeps_every_comment_as_written() {
    let source = "// note\n\nlet x = 0x4F //  trailing  \n";
    let tokenized = tokenize_with_comments(source, SourceId(0)).expect("source should tokenize");

    let comments: Vec<(&str, u32, u32)> = tokenized
        .comments
        .iter()
        .map(|comment| {
            (
                comment.text.as_str(),
                comment.span.line,
                comment.span.column,
            )
        })
        .collect();

    assert_eq!(comments, vec![(" note", 1, 1), ("  trailing", 3, 14)]);

    let texts: Vec<&str> = tokenized
        .ranges
        .iter()
        .map(|range| &source[range.clone()])
        .collect();

    assert_eq!(texts, vec!["let", "x", "=", "0x4F", ""]);
}

#[test]
fn reports_unterminated_strings() {
    let error = tokenize("\"open", SourceId(0)).unwrap_err();
    assert!(error.message.contains("unterminated"));
}

#[test]
fn reads_binary_numbers_and_bit_operators() {
    assert_eq!(
        token_kinds("0b1010_0001 a & b | c ^ ~d << 2 >> 1"),
        vec![
            TokenKind::Int(0b1010_0001),
            TokenKind::Identifier("a".to_string()),
            TokenKind::Ampersand,
            TokenKind::Identifier("b".to_string()),
            TokenKind::Pipe,
            TokenKind::Identifier("c".to_string()),
            TokenKind::Caret,
            TokenKind::Tilde,
            TokenKind::Identifier("d".to_string()),
            TokenKind::ShiftLeft,
            TokenKind::Int(2),
            TokenKind::ShiftRight,
            TokenKind::Int(1),
            TokenKind::EndOfFile,
        ]
    );
}

/// The kinds of the tokens of each value put in the string `source` is, and
/// its text between them.
fn interpolated_pieces(source: &str) -> Vec<String> {
    let [token, _] = <[Token; 2]>::try_from(tokens(source)).expect("one string");

    let TokenKind::Interpolated(pieces) = token.kind else {
        panic!("expected an interpolated string, found {:?}", token.kind);
    };

    (pieces.into_iter())
        .map(|piece| match piece {
            InterpolatedPiece::Text(text) => format!("text {text:?}"),
            InterpolatedPiece::Value(tokens, codes) => {
                let kinds: Vec<String> =
                    (tokens.iter()).map(|token| token.kind.describe()).collect();

                match codes {
                    Some(codes) => format!("value {} codes {:?}", kinds.join(" "), codes.text),
                    None => format!("value {}", kinds.join(" ")),
                }
            }
        })
        .collect()
}

#[test]
fn reads_values_put_in_a_string() {
    assert_eq!(
        interpolated_pieces(r#""Hello, {user.name}! {count + 1}""#),
        vec![
            "text \"Hello, \"",
            "value `user` `.` `name` the end of the file",
            "text \"! \"",
            "value `count` `+` `1` the end of the file",
        ]
    );
}

#[test]
fn pairs_braces_and_strings_inside_a_value() {
    assert_eq!(
        interpolated_pieces(r#""{Point { x: 1 }.x} {f("a } {b}")}""#),
        vec![
            "value `Point` `{` `x` `:` `1` `}` `.` `x` the end of the file",
            "text \" \"",
            "value `f` `(` a string `)` the end of the file",
        ]
    );
}

#[test]
fn reads_format_codes_after_a_colon_outside_brackets() {
    assert_eq!(
        interpolated_pieces(r#""{energy:.9} {bay:03}{name:*^9}""#),
        vec![
            "value `energy` the end of the file codes \".9\"",
            "text \" \"",
            "value `bay` the end of the file codes \"03\"",
            "value `name` the end of the file codes \"*^9\"",
        ]
    );
}

#[test]
fn keeps_a_colon_inside_brackets_in_the_value() {
    assert_eq!(
        interpolated_pieces(
            r#""{f(a: 1)} {Position { latitude: 1 }.latitude:>8} {[1: 2].length()}""#
        ),
        vec![
            "value `f` `(` `a` `:` `1` `)` the end of the file",
            "text \" \"",
            "value `Position` `{` `latitude` `:` `1` `}` `.` `latitude` the end of the file codes \">8\"",
            "text \" \"",
            "value `[` `1` `:` `2` `]` `.` `length` `(` `)` the end of the file",
        ]
    );
}

#[test]
fn gives_format_codes_where_they_were_written() {
    let found = tokens("\"ab {n:>8}\"");

    let TokenKind::Interpolated(pieces) = &found[0].kind else {
        panic!("expected an interpolated string, found {:?}", found[0].kind);
    };

    let InterpolatedPiece::Value(_, Some(codes)) = &pieces[1] else {
        panic!("expected a value with codes, found {:?}", pieces[1]);
    };

    assert_eq!((codes.span.line, codes.span.column), (1, 8));
}

#[test]
fn reports_format_codes_with_no_close() {
    for source in ["\"a {n:>8\nb}\"", "\"a {n:>8"] {
        let error = tokenize(source, SourceId(0)).unwrap_err();

        assert_eq!(
            error.message,
            "This string's `{` has no closing `}`. To write a `{` itself, write `\\{`.",
            "{source}"
        );
    }

    let error = tokenize("\"a {n:\"^8}\"", SourceId(0)).unwrap_err();

    assert_eq!(
        error.message,
        "Format codes can't hold a `\"`, which ends the string. Close the value with `}` first."
    );
}

#[test]
fn keeps_a_string_without_values_plain() {
    assert_eq!(
        token_kinds(r#""a \{b\} c } \"d\"""#),
        vec![
            TokenKind::String("a {b} c } \"d\"".into()),
            TokenKind::EndOfFile,
        ]
    );
}

#[test]
fn keeps_a_string_across_lines_as_written() {
    let found = tokens("\"one {n}\n  two\n\"\nnext");

    let TokenKind::Interpolated(pieces) = &found[0].kind else {
        panic!("expected an interpolated string, found {:?}", found[0].kind);
    };

    assert_eq!(pieces[0], InterpolatedPiece::Text("one ".into()));
    assert_eq!(pieces[2], InterpolatedPiece::Text("\n  two\n".into()));
    assert!(found[1].newline_before);
    assert_eq!(found[1].span.line, 4);
}

#[test]
fn gives_values_in_a_string_where_they_were_written() {
    let found = tokens("  \"ab {name}\"");

    let TokenKind::Interpolated(pieces) = &found[0].kind else {
        panic!("expected an interpolated string, found {:?}", found[0].kind);
    };

    let InterpolatedPiece::Value(value, _) = &pieces[1] else {
        panic!("expected a value, found {:?}", pieces[1]);
    };

    assert_eq!((value[0].span.line, value[0].span.column), (1, 8));
}

#[test]
fn reports_a_brace_with_no_close_at_the_brace() {
    for source in [
        "\"Hello {name\"",
        "\"Hello { name\"\n}\n\nfn other() {\n  let b = \"x {1}\"\n}",
        "\"Hello {name\" + x\nlet y = \"{z}\"",
    ] {
        let error = tokenize(source, SourceId(0)).unwrap_err();

        assert_eq!(
            error.message,
            "This string's `{` has no closing `}`. To write a `{` itself, write `\\{`.",
            "{source}"
        );
        assert_eq!((error.span.line, error.span.column), (1, 8), "{source}");
    }
}

#[test]
fn reports_a_brace_with_no_close() {
    for source in [
        "\"Hello {name\"",
        "\"Hello {name\" + x\nlet y = \"}\"",
        "\"a {b\nc}\"",
    ] {
        let error = tokenize(source, SourceId(0)).unwrap_err();

        assert_eq!(
            error.message,
            "This string's `{` has no closing `}`. To write a `{` itself, write `\\{`.",
            "{source}"
        );
    }
}

#[test]
fn reports_braces_with_nothing_in_them() {
    let error = tokenize("\"Hello { }\"", SourceId(0)).unwrap_err();

    assert_eq!(
        error.message,
        "This string's `{}` has nothing in it. To write a `{` itself, write `\\{`."
    );
    assert_eq!(error.span.column, 8);
}

#[test]
fn reports_unterminated_strings_across_lines() {
    let error = tokenize("\"open\nstill open", SourceId(0)).unwrap_err();
    assert_eq!(error.message, "unterminated string");
    assert_eq!((error.span.line, error.span.column), (1, 1));
}

#[test]
fn rejects_a_backtick() {
    for source in ["`text`", "\"a\" + `b`"] {
        let error = tokenize(source, SourceId(0)).unwrap_err();
        assert_eq!(
            error.message,
            "Croft writes strings in double quotes, and a string can run over several lines \
             and take values such as `\"Hello, {name}\"`",
            "{source}"
        );
    }

    let error = tokenize(r#""a \` b""#, SourceId(0)).unwrap_err();
    assert_eq!(error.message, "unknown escape `\\``");
}

#[test]
fn skips_a_block_comment_like_a_space() {
    let found = tokens("a /* note */ b");

    assert_eq!(found[1].kind, TokenKind::Identifier("b".into()));
    assert!(!found[1].newline_before);
    assert_eq!(found.len(), 3);
}

#[test]
fn a_block_comment_over_several_lines_is_a_line_break() {
    let found = tokens("a /* one\ntwo */ b");

    assert_eq!(found[1].kind, TokenKind::Identifier("b".into()));
    assert!(found[1].newline_before);
}

#[test]
fn block_comments_end_at_the_first_close() {
    assert_eq!(
        token_kinds("/* a /* b */ c"),
        vec![TokenKind::Identifier("c".into()), TokenKind::EndOfFile]
    );
}

#[test]
fn a_block_comment_start_inside_a_string_is_text() {
    assert_eq!(
        token_kinds("\"/* not a comment */\""),
        vec![
            TokenKind::String("/* not a comment */".into()),
            TokenKind::EndOfFile
        ]
    );
}

#[test]
fn takes_a_block_comment_directly_above_as_doc() {
    let found = tokens("/* Resets the score. */\ncommand Reset");
    assert_eq!(found[0].doc, vec!["Resets the score."]);
}

#[test]
fn takes_a_starred_block_comment_as_doc_without_its_stars() {
    let source = "/**\n * Resets the score.\n *\n * Keeps the high score.\n */\ncommand Reset";
    let found = tokens(source);

    assert_eq!(
        found[0].doc,
        vec!["Resets the score.", "", "Keeps the high score."]
    );
}

#[test]
fn takes_a_plain_block_comment_over_several_lines_as_doc() {
    let found = tokens("/* Resets\n   the score. */\ncommand Reset");
    assert_eq!(found[0].doc, vec!["Resets", "the score."]);
}

#[test]
fn joins_line_and_block_comments_above_into_one_doc() {
    let found = tokens("// First.\n/* Second. */\ncommand Reset");
    assert_eq!(found[0].doc, vec!["First.", "Second."]);
}

#[test]
fn a_block_comment_on_the_same_line_is_not_doc() {
    let found = tokens("// Above.\nfn f(/* note */ x: Int)");

    assert_eq!(found[0].doc, vec!["Above."]);
    assert!(found[3].doc.is_empty());
}

#[test]
fn a_line_comment_after_code_is_not_the_next_lines_doc() {
    let found = tokens("let x = 1 // note\nlet y = 2");

    assert!(found[4].doc.is_empty());
}

#[test]
fn a_block_comment_after_code_is_not_the_next_lines_doc() {
    let found = tokens("let x = 1 /* note */\nlet y = 2");

    assert!(found[4].doc.is_empty());
}

#[test]
fn a_block_comment_after_code_over_several_lines_is_not_doc() {
    let found = tokens("let x = 1 /* one\n   two */\nlet y = 2");

    assert!(found[4].doc.is_empty());
}

#[test]
fn a_comment_after_code_is_left_out_of_the_doc_below_it() {
    let found = tokens("let x = 1 // note\n// The second.\nlet y = 2");

    assert_eq!(found[4].doc, vec!["The second."]);
}

#[test]
fn keeps_every_block_comment_as_written() {
    let source = "a /*  one  */ b\n/* two\n  three */\nc";
    let tokenized = tokenize_with_comments(source, SourceId(0)).expect("source should tokenize");

    let comments: Vec<(&str, CommentKind, u32, u32, u32)> = tokenized
        .comments
        .iter()
        .map(|comment| {
            (
                comment.text.as_str(),
                comment.kind,
                comment.span.line,
                comment.span.column,
                comment.end_line(),
            )
        })
        .collect();

    assert_eq!(
        comments,
        vec![
            ("  one  ", CommentKind::Block, 1, 3, 1),
            (" two\n  three ", CommentKind::Block, 2, 1, 3),
        ]
    );

    let ranges: Vec<&str> = tokenized
        .comments
        .iter()
        .map(|comment| &source[comment.range.clone()])
        .collect();

    assert_eq!(ranges, vec!["/*  one  */", "/* two\n  three */"]);
}

#[test]
fn reports_a_block_comment_that_never_ends_where_it_starts() {
    let error = tokenize("a\n  /* open\nb", SourceId(0)).unwrap_err();

    assert_eq!(
        error.message,
        "this comment starts here and never ends: close it with `*/`"
    );
    assert_eq!((error.span.line, error.span.column), (2, 3));
}

#[test]
fn reports_a_comment_close_with_no_comment_open() {
    let error = tokenize("a */ b", SourceId(0)).unwrap_err();

    assert_eq!(
        error.message,
        "this `*/` doesn't close anything, since no `/*` comment is open here"
    );
    assert_eq!((error.span.line, error.span.column), (1, 3));
}
