//! Parser tests for expressions.

use super::{function_block, function_body, parse_error, statements};
use crate::ast::{BinaryOp, ExprKind, Statement};

#[test]
fn binds_multiplication_tighter_than_addition() {
    let ExprKind::Binary(BinaryOp::Add, _, right) = function_body("fn f(): Int { 1 + 2 * 3 }").kind
    else {
        panic!("expected an addition");
    };

    assert!(matches!(
        right.kind,
        ExprKind::Binary(BinaryOp::Multiply, _, _)
    ));
}

#[test]
fn ends_an_expression_at_a_new_line() {
    let body = statements("let a = 1\n-2");
    assert_eq!(body.len(), 2);
}

#[test]
fn continues_a_chain_of_calls_across_lines() {
    let body = function_body(
        "fn f(): Int {\n  enemies\n      .min_by(e -> e.hit_points)\n      .map(e -> e.id)\n}",
    );

    let ExprKind::Call(callee, _) = body.kind else {
        panic!("expected a call")
    };

    assert!(matches!(callee.kind, ExprKind::Field(_, ref name) if name.name == "map"));
}

#[test]
fn reads_a_method_without_arguments_as_a_call_with_empty_brackets() {
    let body = function_body("fn f(names: List<String>): Int { names.length() }");

    let ExprKind::Call(callee, arguments) = body.kind else {
        panic!("expected a call")
    };

    assert!(arguments.is_empty());
    assert!(matches!(callee.kind, ExprKind::Field(_, ref name) if name.name == "length"));
    assert_eq!(callee.text(), "names.length");

    let body =
        function_body("fn f(stock: Map<String, Int>): Bool { stock.keys().first().is_none() }");
    assert_eq!(body.text(), "stock.keys().first().is_none()");
}

#[test]
fn reads_a_lambda_with_two_parameters() {
    let body = function_body("fn f(): Int { [1, 2].fold(0, (total, item) -> total + item) }");

    let ExprKind::Call(_, arguments) = body.kind else {
        panic!("expected a call")
    };

    let ExprKind::Lambda(parameters, lambda_body) = &arguments[1].value.kind else {
        panic!("expected a lambda")
    };

    let names: Vec<&str> = parameters.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["total", "item"]);
    assert!(matches!(
        lambda_body.kind,
        ExprKind::Binary(BinaryOp::Add, _, _)
    ));
}

#[test]
fn rejects_one_lambda_parameter_in_brackets() {
    assert_eq!(
        parse_error("module test\nfn f(): List<Int> { [1, 2].map((item) -> item * 2) }\n"),
        "a lambda with one parameter is written without brackets: `item -> ...`"
    );
}

#[test]
fn reads_an_expression_in_brackets_that_is_not_a_lambda() {
    let body = function_body("fn f(): Int { (a + b) * 2 }");
    assert!(matches!(
        body.kind,
        ExprKind::Binary(BinaryOp::Multiply, _, _)
    ));
}

#[test]
fn reads_records_and_with() {
    let body = statements("let start = Position { x: 10, y: 20 }\n{ ..start, x: 11 }");

    let Statement::Let { value, .. } = &body[0] else {
        panic!("expected let")
    };

    assert!(matches!(value.kind, ExprKind::Record(_, ref fields) if fields.len() == 2));
    assert!(matches!(&body[1], Statement::Expr(e) if matches!(e.kind, ExprKind::With(_, _))));
}

/// A bare name is named as itself in struct literals and copies, and in a
/// call only when the call names other arguments.
#[test]
fn reads_a_bare_name_as_named_only_beside_named_arguments() {
    let body = statements(
        "let ship = 1\nlet made = Sailing { ship }\nlet copied = { ..made, ship }\nplace(ship, row: 0)\nmove(ship)",
    );

    let Statement::Let { value, .. } = &body[1] else {
        panic!("expected let")
    };

    assert!(matches!(&value.kind, ExprKind::Record(_, fields) if fields[0].value.is_none()));

    let Statement::Let { value, .. } = &body[2] else {
        panic!("expected let")
    };

    assert!(matches!(&value.kind, ExprKind::With(_, fields) if fields[0].value.is_none()));

    let names = |statement: &Statement| match statement {
        Statement::Expr(call) => match &call.kind {
            ExprKind::Call(_, arguments) => (arguments.iter())
                .map(|argument| argument.name.as_ref().map(|name| name.name.clone()))
                .collect::<Vec<_>>(),
            other => panic!("expected a call, found {other:?}"),
        },
        other => panic!("expected a call, found {other:?}"),
    };

    assert_eq!(
        names(&body[3]),
        vec![Some("ship".to_string()), Some("row".to_string())]
    );
    assert_eq!(names(&body[4]), vec![None]);
}

#[test]
fn reads_the_block_after_an_if_condition() {
    let body = statements("if Ready {\n    start()\n}\nStopped");

    let Statement::Expr(guard) = &body[0] else {
        panic!("expected an if")
    };

    let ExprKind::If(condition, _) = &guard.kind else {
        panic!("expected an if")
    };

    assert!(matches!(condition.kind, ExprKind::Name(ref name) if name == "Ready"));
}

#[test]
fn reads_or_as_a_replacement_error() {
    let body = statements("find(MAIN) or GameError.ScoreboardUnavailable");

    let Statement::Expr(value) = &body[0] else {
        panic!("expected an expression")
    };

    assert!(matches!(value.kind, ExprKind::OrElse(_, _)));
}

#[test]
fn reads_match_arms_with_bindings() {
    let body = function_body(
        "fn f(): Int {\n  match kind {\n      Coins(count) -> count * 10\n      Flask -> 50\n  }\n}",
    );

    let ExprKind::Match(_, arms) = body.kind else {
        panic!("expected a match")
    };

    assert_eq!(arms.len(), 2);
    assert_eq!(arms[0].pattern.arguments[0].path.text(), "count");
}

#[test]
fn reads_a_pattern_inside_a_patterns_brackets() {
    let body = function_body(
        "fn f(): Int {\n  match found {\n      Err(FileError.Blocked(reason, at)) -> at\n      Err(other) -> 0\n  }\n}",
    );

    let ExprKind::Match(_, arms) = body.kind else {
        panic!("expected a match")
    };

    let inner = &arms[0].pattern.arguments[0];

    assert_eq!(inner.path.text(), "FileError.Blocked");
    assert_eq!(
        inner.arguments[1].plain_name().map(|n| n.name.as_str()),
        Some("at")
    );
    assert_eq!(arms[1].pattern.arguments[0].path.text(), "other");
}

#[test]
fn reads_a_pattern_that_names_fields_in_braces() {
    let body = function_body(
        "fn f(): Int {\n  match found {\n      Err(Blocked { at, reason: why }) -> at\n      Blocked {} -> 0\n  }\n}",
    );

    let ExprKind::Match(_, arms) = body.kind else {
        panic!("expected a match")
    };

    let inner = &arms[0].pattern.arguments[0];
    let fields = inner.fields.as_ref().expect("fields in braces");
    let named: Vec<(&str, &str)> = (fields.iter())
        .map(|field| {
            (
                field.name.name.as_str(),
                field.pattern.path.last().name.as_str(),
            )
        })
        .collect();

    assert_eq!(named, vec![("at", "at"), ("reason", "why")]);
    assert!(inner.plain_name().is_none());
    assert_eq!(arms[1].pattern.fields.as_ref().map(Vec::len), Some(0));
    assert!(arms[0].pattern.fields.is_none());
}

#[test]
fn reads_whole_numbers_as_patterns() {
    let body = function_body(
        "fn f(): Int {\n  match n {\n      0 -> 1\n      -1 -> 2\n      0x4F -> 3\n      1_000 -> 4\n      _ -> 5\n  }\n}",
    );

    let ExprKind::Match(_, arms) = body.kind else {
        panic!("expected a match")
    };

    let numbers: Vec<Option<i64>> = arms.iter().map(|arm| arm.pattern.number).collect();

    assert_eq!(numbers, vec![Some(0), Some(-1), Some(79), Some(1000), None]);
    assert_eq!(arms[1].pattern.path.text(), "-1");
    assert!(arms[0].pattern.plain_name().is_none());
}

#[test]
fn reads_a_whole_number_inside_a_patterns_brackets() {
    let body = function_body(
        "fn f(): Int {\n  match found {\n      Some(-3) -> 1\n      Err(Blocked { at: 0 }) -> 2\n      _ -> 0\n  }\n}",
    );

    let ExprKind::Match(_, arms) = body.kind else {
        panic!("expected a match")
    };

    assert_eq!(arms[0].pattern.arguments[0].number, Some(-3));

    let fields = arms[1].pattern.arguments[0]
        .fields
        .as_ref()
        .expect("fields in braces");
    assert_eq!(fields[0].pattern.number, Some(0));
}

#[test]
fn needs_a_comma_between_fields_of_a_pattern_on_the_same_line() {
    let message = parse_error(
        "module test\nfn f(): Int {\n  match found {\n      Blocked { at  reason } -> at\n  }\n}\n",
    );

    assert_eq!(
        message,
        "fields on the same line are separated by commas: `Blocked { at, reason } -> at`"
    );
}

#[test]
fn reads_a_body_holding_one_value_as_that_value() {
    let one = function_block("fn add(a: Int, b: Int): Int {\n  a + b\n}");
    assert!(matches!(one.kind, ExprKind::Binary(..)), "{one:?}");

    let guarded = function_block("fn f(done: Bool): Int {\n  if done {\n    1\n  }\n}");
    assert!(matches!(guarded.kind, ExprKind::Block(_)), "{guarded:?}");
}

#[test]
fn reads_event_as_a_name() {
    let body = statements("drop_treasure(event.at, event.source)");
    assert_eq!(body.len(), 1);
}

#[test]
fn reads_a_loop_that_runs_until_break() {
    let body = statements("loop {\n    if done {\n        break\n    }\n    turns = turns + 1\n}");

    let Statement::Expr(value) = &body[0] else {
        panic!("expected a loop")
    };

    assert!(matches!(value.kind, ExprKind::Loop(None, _)));
}

#[test]
fn reads_a_counted_loop() {
    let body = statements("loop (let i: Int & Range(0, 99)) {\n    Screen.draw(i)\n}");

    let Statement::Expr(value) = &body[0] else {
        panic!("expected a loop")
    };

    let ExprKind::Loop(Some(counter), _) = &value.kind else {
        panic!("expected a counter")
    };

    assert_eq!(counter.name.name, "i");
    assert_eq!(counter.constraints.len(), 1);
}

#[test]
fn reads_the_constraints_of_a_let() {
    let body = statements("let items: List<Int & Positive> & Length(0, 200) = []");

    let Statement::Let {
        name,
        ty,
        constraints,
        value,
        ..
    } = &body[0]
    else {
        panic!("expected let")
    };

    assert_eq!(name.name, "items");
    assert_eq!(
        ty.as_ref().map(|ty| ty.text()),
        Some("List<Int & Positive>".to_string())
    );
    assert_eq!(constraints.len(), 1);
    assert_eq!(constraints[0].text(), "Length(0, 200)");
    assert!(matches!(value.kind, ExprKind::List(ref items) if items.is_empty()));

    let body = statements("let left & Range(0, 9) = 3");
    assert!(
        matches!(&body[0], Statement::Let { ty: None, constraints, .. } if constraints.len() == 1)
    );
}

#[test]
fn reads_list_literals() {
    let body = statements("let empty = []\nlet three = [1, 2,\n    3]");

    let Statement::Let { value: empty, .. } = &body[0] else {
        panic!("expected let")
    };

    assert!(matches!(empty.kind, ExprKind::List(ref items) if items.is_empty()));

    let Statement::Let { value: three, .. } = &body[1] else {
        panic!("expected let")
    };

    assert!(matches!(three.kind, ExprKind::List(ref items) if items.len() == 3));
}

#[test]
fn binds_bit_operators_tighter_than_comparisons() {
    let body = function_body("fn f(bits: Int): Bool { bits & 4 != 0 }");

    let ExprKind::Binary(BinaryOp::NotEqual, left, _) = body.kind else {
        panic!("expected !=")
    };

    assert!(matches!(
        left.kind,
        ExprKind::Binary(BinaryOp::BitAnd, _, _)
    ));

    let body = function_body("fn f(a: Int): Int { a | 1 << 3 + 1 }");

    let ExprKind::Binary(BinaryOp::BitOr, _, right) = body.kind else {
        panic!("expected |")
    };

    let ExprKind::Binary(BinaryOp::ShiftLeft, _, shift) = right.kind else {
        panic!("expected <<")
    };

    assert!(matches!(shift.kind, ExprKind::Binary(BinaryOp::Add, _, _)));
}

#[test]
fn reads_nested_type_arguments_ending_in_two_brackets() {
    let body = function_body("fn f(rows: List<List<Int>>): Int { ~rows.length() >> 1 }");

    assert!(matches!(
        body.kind,
        ExprKind::Binary(BinaryOp::ShiftRight, _, _)
    ));
}

#[test]
fn reads_map_literals() {
    let body = function_body("fn f(): Int { [\"a\": 1, \"b\": 2] }");

    let ExprKind::Map(entries) = body.kind else {
        panic!("expected a map")
    };

    assert_eq!(entries.len(), 2);

    let body = function_body("fn f(): Int { [:] }");
    assert!(matches!(body.kind, ExprKind::Map(entries) if entries.is_empty()));

    let body = function_body("fn f(): Int { [] }");
    assert!(matches!(body.kind, ExprKind::List(items) if items.is_empty()));
}

#[test]
fn prints_expressions_with_the_brackets_they_need() {
    let cases = [
        ("n % (2 - 2)", "n % (2 - 2)"),
        ("(n % 2) - 2", "n % 2 - 2"),
        ("a - (b - c)", "a - (b - c)"),
        ("(a - b) - c", "a - b - c"),
        ("(a + b) * c", "(a + b) * c"),
        ("a + b * c", "a + b * c"),
        ("-(a + b)", "-(a + b)"),
        ("!(ready && done)", "!(ready && done)"),
        ("(a + b).abs()", "(a + b).abs()"),
        ("(-a).abs()", "(-a).abs()"),
        ("(bits & FIRE) != 0", "bits & FIRE != 0"),
        ("bits & (FIRE != 0)", "bits & (FIRE != 0)"),
        ("Range(n, 0, (MAX - 1) * 2)", "Range(n, 0, (MAX - 1) * 2)"),
    ];

    for (written, printed) in cases {
        let body = function_body(&format!("fn f(): Int {{ {written} }}"));
        assert_eq!(body.text(), printed, "printing `{written}`");
    }
}

/// Records, `with` and maps are printed as written, so `debug` can show the
/// expression it was given.
#[test]
fn prints_records_and_maps() {
    let cases = [
        (
            "Dose { mg: 250, name: \"aspirin\" }",
            "Dose { mg: 250, name: \"aspirin\" }",
        ),
        ("Dose { mg }", "Dose { mg }"),
        ("Spot {}", "Spot {}"),
        ("{ ..dose, mg: 500 }", "{ ..dose, mg: 500 }"),
        (
            "[\"sword\": 1, \"shield\": 2]",
            "[\"sword\": 1, \"shield\": 2]",
        ),
        ("[:]", "[:]"),
    ];

    for (written, printed) in cases {
        let body = function_body(&format!("fn f(): Int {{ {written} }}"));
        assert_eq!(body.text(), printed, "printing `{written}`");
    }
}
