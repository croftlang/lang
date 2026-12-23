//! Constraints on a `let`, `let items: List<Int> where Length(0, 200) = []`,
//! and the `Length` a list or map needs when `set` changes it.

use super::{assert_error, errors};

/// A context with a service whose body is `body`.
fn service(body: &str) -> String {
    format!(
        "module counting\n\
         import {{ Map }} from std.collections\n\
         error Missing {{}}\n\
          fn run(extra: Int): Int {{\n\
         {body}\n\
         }} \n"
    )
}

#[test]
fn a_list_that_set_changes_needs_a_length() {
    let body = "let mut items: List<Int> = []\n\
                loop (let i: Int & Range(0, 199)) {\n items = items.add(i)\n }\n\
                items.length()";

    assert_error(
        &service(body),
        "`items` is assigned again later, so say how many items it can hold with a `Length`, \
         such as `let mut items: List<Int> & Length(0, 100) = ...`",
    );
}

#[test]
fn a_list_without_a_written_type_needs_a_length_too() {
    let body = "let mut items = [1]\nitems = items.add(extra)\nitems.length()";

    assert_error(
        &service(body),
        "`items` is assigned again later, so say how many items it can hold with a `Length`, \
         such as `let mut items: List<Int> & Length(0, 100) = ...`",
    );
}

#[test]
fn an_empty_list_that_set_changes_needs_a_type() {
    let body = "let mut items = []\nitems = items.add(extra)\nitems.length()";

    assert_eq!(
        errors(&service(body)),
        vec![
            "`items` starts empty, so say what it holds and how many with a type, such as \
             `let mut items: List<Int> & Length(0, 100) = []`"
                .to_string()
        ]
    );
}

#[test]
fn a_map_that_set_changes_needs_a_length() {
    let body =
        "let mut counts: Map<Int, Int> = [1: 1]\ncounts = counts.set(extra, 1)\ncounts.length()";

    assert_error(
        &service(body),
        "`counts` is assigned again later, so say how many entries it can hold with a `Length`, \
         such as `let mut counts: Map<Int, Int> & Length(0, 100) = ...`",
    );
}

#[test]
fn a_list_with_a_length_or_never_set_is_accepted() {
    let body = "let mut items: List<Int> & Length(0, 200) = []\n\
                loop (let i: Int & Range(0, 199)) {\n items = items.add(i)\n }\n\
                let fixed = [1, 2]\n\
                items.length() + fixed.length()";

    assert_eq!(errors(&service(body)), Vec::<String>::new());
}

#[test]
fn a_first_value_that_breaks_a_constraint_is_an_error() {
    let body = "let mut items: List<Int> & Length(1, 3) = []\nitems = items.add(1)\nitems.length()";

    assert_error(
        &service(body),
        "`items` starts as `[]`, which breaks `Length(1, 3)`",
    );
}

#[test]
fn a_known_value_set_that_breaks_a_constraint_is_an_error() {
    let body = "let mut items: List<Int> & Length(0, 3) = []\nitems = [1, 2, 3, 4]\nitems.length()";

    assert_error(
        &service(body),
        "`items` is set to `[1, 2, 3, 4]`, which breaks `Length(0, 3)`",
    );
}

#[test]
fn a_range_on_a_number_is_checked_too() {
    let body = "let left: Int & Range(0, 9) = 12\nleft";

    assert_error(
        &service(body),
        "`left` starts as `12`, which breaks `Range(0, 9)`",
    );
}

#[test]
fn a_loop_that_adds_more_than_the_length_allows_is_an_error() {
    let body = "let mut items: List<Int> & Length(0, 100) = [7]\n\
                loop (let i: Int & Range(1, 100)) {\n items = items.add(i)\n }\n\
                items.length()";

    assert_error(
        &service(body),
        "this loop runs 100 times and adds to `items` each time, so it ends up with at least \
         101 items, more than `Length(0, 100)` allows",
    );
}

#[test]
fn a_loop_that_can_stop_early_is_left_to_the_program() {
    let guarded = "let mut items: List<Int> & Length(0, 10) = []\n\
                   loop (let i: Int & Range(1, 100)) {\n if i > extra {\n break\n }\n items = items.add(i)\n }\n\
                   items.length()";

    assert_eq!(errors(&service(guarded)), Vec::<String>::new());

    // Emptied somewhere else, so how long it gets depends on the order.
    let emptied = "let mut items: List<Int> & Length(0, 10) = []\n\
                   loop (let i: Int & Range(1, 100)) {\n items = items.add(i)\n }\n\
                   items = []\n\
                   items.length()";

    assert_eq!(errors(&service(emptied)), Vec::<String>::new());
}

#[test]
fn a_let_constraint_cannot_have_an_error() {
    let body = "let items: List<Int> & Length(0, 3) or Missing = []\nitems.length()";

    assert_error(
        &service(body),
        "only a parameter's constraint can fail with an error: a `let` name has nowhere to \
         fail, so `Length(0, 3)` must hold",
    );
}

#[test]
fn a_let_length_must_be_known_when_compiling() {
    let body =
        "let mut items: List<Int> & Length(0, extra) = []\nitems = items.add(1)\nitems.length()";

    assert_error(
        &service(body),
        "the `Length` of `items` must be known when the program is compiled, since it says \
         how much room to keep: use a number or a constant. It can name the parameter `extra` \
         only in an adapter whose result has `Length(0, extra)` too, and then `items` gets as \
         much room as the result",
    );
}

/// A `Length` naming a value only known while running, and no parameter,
/// gets the message with nothing about parameters.
#[test]
fn a_let_length_naming_a_value_says_nothing_of_parameters() {
    let body = "let most = extra + 1\nlet items: List<Int> & Length(0, most) = []\nitems.length()";

    assert_error(
        &service(body),
        "the `Length` of `items` must be known when the program is compiled, since it says \
         how much room to keep: use a number or a constant",
    );
}

/// A port reading up to `most` bytes, with an adapter whose `let` takes
/// `length`, a `Length` written on it: `{length}`.
fn reading(length: &str) -> String {
    format!(
        "module files\n\
         @export\n@port\n\
         fn read(most: Int & Range(1, 512), skip: Int & Range(0, 9)): Bytes & Length(0, most)\n\
         module native_files\n\
         @adapter(files.read, native: \"files.c\")\n\
         fn read(most: Int & Range(1, 512), skip: Int & Range(0, 9)): Bytes & Length(0, most) {{\n\
         let data: Bytes & Length(0, {length}) = native files_read(most, skip)\n\
         data\n\
         }}\n"
    )
}

/// A `let` may take its `Length` from the parameter the adapter's own
/// result `Length` names, and is kept in the result's room.
#[test]
fn a_let_length_may_name_the_parameter_the_result_names() {
    assert_eq!(errors(&reading("most")), Vec::<String>::new());
}

/// Any other parameter is still an error, which says when one is allowed.
#[test]
fn a_let_length_may_name_no_other_parameter() {
    assert_error(
        &reading("skip"),
        "the `Length` of `data` must be known when the program is compiled, since it says \
         how much room to keep: use a number or a constant. It can name the parameter `skip` \
         only in an adapter whose result has `Length(0, skip)` too, and then `data` gets as \
         much room as the result",
    );
}

#[test]
fn a_let_constraint_argument_must_name_something() {
    let body = "let left: Int & Range(0, missing) = 1\nleft";

    assert_error(&service(body), "can't find `missing` here");
}

#[test]
fn a_let_constraint_argument_must_have_the_type_it_takes() {
    let body = "let left: Int & Range(0, \"nine\") = 1\nleft";

    assert_error(&service(body), "expected `Int`, found `String`");
}

#[test]
fn a_let_constraint_can_read_a_value_only_known_while_running() {
    let body = "let low = extra + 1\n\
                let mut left: Int & Range(low, 9) = 1\n\
                left = extra\n\
                left";

    assert_eq!(errors(&service(body)), Vec::<String>::new());
}

#[test]
fn a_let_constraint_reads_the_known_values_of_names_before_it() {
    let body = "let low = 3\nlet left: Int & Range(low, 9) = 1\nleft";

    assert_error(
        &service(body),
        "`left` starts as `1`, which breaks `Range(low, 9)`, with `low` as `3`",
    );

    let set = "let low = 3\nlet mut left: Int & Range(low, 9) = 5\nleft = 12\nleft";

    assert_error(
        &service(set),
        "`left` is set to `12`, which breaks `Range(low, 9)`, with `low` as `3`",
    );
}

/// An item's constraint on a `let`'s list can read the body's names.
#[test]
fn an_item_constraint_on_a_let_reads_a_local() {
    let source = "module counting\n\
                  @constraint\nfn AtLeast(value: Int, low: Int): Bool { value >= low }\n\
                  fn count(number: Int): Int {\n  let low: List<Int & AtLeast(number)> = [1, 2]\n  low.length()\n}\n";

    assert_eq!(errors(source), Vec::<String>::new());

    assert_error(
        "module counting\n\
         @constraint\nfn AtLeast(value: Int, low: Int): Bool { value >= low }\n\
         struct Kept { all: List<Int & AtLeast(number)> & Length(0, 4) }\n",
        "can't find `number` here",
    );
}
