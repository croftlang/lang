//! Functions, operations and the rest that call themselves, directly or
//! through others. Each call needs room on the stack, and a call that can
//! come back round to itself needs room no one can work out, so every
//! program's stack has a known size only when nothing does.

use super::{assert_error, dungeon, errors};

#[test]
fn reports_a_function_that_calls_itself() {
    assert_error(
        &dungeon("fn down(n: Int): Int = {\n  if n <= 0 {\n    0\n  }\n  1 + down(n - 1)\n}"),
        "function `down` calls itself, so the stack it needs has no known size, \
         and every program's stack needs one; use a loop instead",
    );
}

#[test]
fn reports_functions_that_call_each_other_once() {
    assert_error(
        &dungeon("fn odd(n: Int): Bool = n != 0 && even(n - 1)\nfn even(n: Int): Bool = n == 0 || odd(n - 1)"),
        "function `odd` goes round in a circle: `odd` calls `even`, which calls `odd`, \
         so the stack they need has no known size, and every program's stack needs one; \
         use a loop in one of them instead",
    );
}

#[test]
fn reports_only_the_circle_and_not_what_calls_it() {
    let source = dungeon(
        "fn start(n: Int): Bool = odd(n)\n\
         fn odd(n: Int): Bool = n != 0 && even(n - 1)\n\
         fn even(n: Int): Bool = n == 0 || odd(n - 1)",
    );

    assert_error(
        &source,
        "function `odd` goes round in a circle: `odd` calls `even`, which calls `odd`, \
         so the stack they need has no known size, and every program's stack needs one; \
         use a loop in one of them instead",
    );
}

#[test]
fn accepts_functions_that_share_what_they_call() {
    let source = dungeon(
        "fn twice(n: Int): Int = double(n) + double(n)\n\
         fn double(n: Int): Int = add(n, n)\n\
         fn add(a: Int, b: Int): Int = a + b",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn reports_an_operation_that_calls_itself() {
    let source = dungeon(
        "service Count {\n\
         fn down(n: Int): Int = {\n  if n <= 0 {\n    0\n  }\n  down(n - 1)\n}\n\
         }",
    );

    assert_error(
        &source,
        "operation `Count.down` calls itself, so the stack it needs has no known size, \
         and every program's stack needs one; use a loop instead",
    );
}

#[test]
fn finds_a_call_inside_a_lambda() {
    let source = dungeon("fn total(items: List<Int>): Int = items.count(i -> total([i]) > 0)");

    assert_error(
        &source,
        "function `total` calls itself, so the stack it needs has no known size, \
         and every program's stack needs one; use a loop instead",
    );
}

#[test]
fn reports_a_circle_through_a_parameter_constraint() {
    let source = dungeon(
        "fn halve(n: Int where Halves): Int = n / 2\n\
         constraint Halves(n: Int) = halve(n) >= 0",
    );

    assert_error(
        &source,
        "function `halve` goes round in a circle: `halve` uses `Halves`, which calls `halve`, \
         so the stack they need has no known size, and every program's stack needs one; \
         use a loop in one of them instead",
    );
}

#[test]
fn reports_a_circle_through_a_value_made_with_a_field_constraint() {
    let source = dungeon(
        "fn spot(x: Int): Spot = Spot { x }\n\
         value Spot { x: Int where Near }\n\
         constraint Near(x: Int) = spot(x - 1).x < 10",
    );

    assert_error(
        &source,
        "function `spot` goes round in a circle: `spot` makes `Spot`, which uses `Near`, \
         which calls `spot`, so the stack they need has no known size, \
         and every program's stack needs one; use a loop in one of them instead",
    );
}

#[test]
fn reports_a_circle_through_a_variant_made_with_a_field_constraint() {
    let source = dungeon(
        "enum Shape {\n  Dot(x: Int where Fine)\n  Empty\n}\n\
         constraint Fine(x: Int) = x < 3 || make(x - 1) == Shape.Empty\n\
         fn make(x: Int): Shape = Shape.Dot(x: x)",
    );

    assert_error(
        &source,
        "constraint `Fine` goes round in a circle: `Fine` calls `make`, \
         which makes `Shape.Dot`, which uses `Fine`, so the stack they need has no known size, \
         and every program's stack needs one; use a loop in one of them instead",
    );
}

#[test]
fn reports_a_command_that_calls_a_function_that_issues_it() {
    let source = dungeon(
        "aggregate Room {\n  id: RoomId\n  lit: Int\n  command Light = {\n    set lit = glow(lit)\n  }\n  factory Open(id: RoomId) = Room { id, lit: 0 }\n}\n\
         fn glow(level: Int): Int = match Room.Open(id: 1) {\n  Ok(room) -> match issue Light on room {\n    Ok(lit) -> lit.lit\n    Err(error) -> level\n  }\n  Err(error) -> level\n}",
    );

    assert_error(
        &source,
        "command `Room.Light` goes round in a circle: `Room.Light` calls `glow`, \
         which issues `Room.Light`, so the stack they need has no known size, \
         and every program's stack needs one; use a loop in one of them instead",
    );
}

#[test]
fn reports_a_generic_function_that_calls_itself_once() {
    let source = dungeon(
        "fn last<T>(items: List<T>): Option<T> = last(items)\n\
         fn a(): Option<Int> = last([1])\n\
         fn b(): Option<String> = last([\"x\"])",
    );

    assert_error(
        &source,
        "function `last<Int>` calls itself, so the stack it needs has no known size, \
         and every program's stack needs one; use a loop instead",
    );
}

#[test]
fn reports_a_constant_that_calls_a_function_that_uses_it() {
    let source = dungeon("const START: Int = next(1)\nfn next(x: Int): Int = x + START");

    assert_error(
        &source,
        "constant `START` goes round in a circle: `START` calls `next`, which uses `START`, \
         so it has no value; write one of them without the one it uses",
    );
}

#[test]
fn reports_a_function_without_end_that_a_constant_calls_at_the_function() {
    let source = dungeon("const A: Int = f(1)\nfn f(x: Int): Int = f(x + 1)");

    assert_error(
        &source,
        "function `f` calls itself, so the stack it needs has no known size, \
         and every program's stack needs one; use a loop instead",
    );
}

#[test]
fn names_a_function_from_another_context_in_full() {
    let source = "context Front {\n\
                  export { ping }\n\
                  import { pong } from Back\n\
                  fn ping(n: Int): Int = pong(n)\n\
                  }\n\
                  context Back {\n\
                  export { pong }\n\
                  import { ping } from Front\n\
                  fn pong(n: Int): Int = ping(n)\n\
                  }";

    assert_error(
        source,
        "function `ping` goes round in a circle: `ping` calls `Back.pong`, which calls `ping`, \
         so the stack they need has no known size, and every program's stack needs one; \
         use a loop in one of them instead",
    );
}
