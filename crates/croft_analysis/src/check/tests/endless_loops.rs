//! Code after a `loop` that never ends: one with no counter and no `break`
//! of its own. Nothing after it can run, so it's an error.

use super::{assert_error, errors};

/// A game with a `clear` port to call in loops, and `extra` beside it.
fn game(extra: &str) -> String {
    format!(
        "module game\n\
         @port\nfn clear(): Unit\n\
         {extra}\n"
    )
}

const NEVER_REACHED: &str = "this line is never reached, since the `loop` before it never ends: \
                             give the loop a `break`, or take this line out";

#[test]
fn code_after_a_loop_that_never_ends_is_an_error() {
    let service = "@io\nfn run(): Unit {\nloop {\nclear()\n}\nclear()\n}";
    assert_error(&game(service), NEVER_REACHED);

    let service = "@io\nfn run(): Unit {\nloop {\nclear()\n}\nlet done = 1\n}";
    assert_error(&game(service), NEVER_REACHED);
}

#[test]
fn reports_only_the_first_line_after_the_loop() {
    let service = "@io\nfn run(): Unit {\nloop {\nclear()\n}\nclear()\nclear()\n}";
    assert_error(&game(service), NEVER_REACHED);
}

#[test]
fn a_loop_that_can_end_may_have_code_after_it() {
    let service = "@io\nfn run(): Unit {\nlet mut n = 0\nloop {\nn = n + 1\nif n > 3 {\nbreak\n}\n}\nclear()\n}";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service = "@io\nfn run(n: Int): Unit {\nloop {\nmatch n {\n1 -> break\n_ -> clear()\n}\n}\nclear()\n}";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let counted =
        "@io\nfn run(): Unit {\nloop (let row: Int & Range(0, 3)) {\nclear()\n}\nclear()\n}";
    assert_eq!(errors(&game(counted)), Vec::<String>::new());
}

#[test]
fn a_break_in_an_inner_loop_ends_only_that_loop() {
    let service = "@io\nfn run(): Unit {\nloop {\nloop {\nbreak\n}\n}\nclear()\n}";
    assert_error(&game(service), NEVER_REACHED);
}

#[test]
fn code_after_a_guard_holding_a_loop_that_never_ends_still_runs() {
    let service = "@io\nfn run(go: Bool): Unit {\nif go {\nloop {\nclear()\n}\n}\nclear()\n}";
    assert_eq!(errors(&game(service)), Vec::<String>::new());
}

#[test]
fn a_loop_that_never_ends_can_end_a_body_with_any_result() {
    let service = "@io\nfn run(): Int {\nloop {\nclear()\n}\n}";
    assert_eq!(errors(&game(service)), Vec::<String>::new());

    let service = "@io\nfn run(go: Bool): Int {\nif go {\nloop {\nclear()\n}\n}\n3\n}";
    assert_eq!(errors(&game(service)), Vec::<String>::new());
}
